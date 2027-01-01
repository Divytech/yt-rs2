use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::glow::{self, HasContext};
use tokio::runtime::Handle;

use crate::render::gl_video::{
    GlVideoSurface, ProcAddrBox, gl_get_proc_address, on_mpv_render_update,
};
use crate::streams::chunked::{StreamFailure, StreamRegistry, ytchunk_open};
use crate::streams::net::{BufferProfile, NetTelemetry};

use super::ffi::{
    MPV_END_FILE_REASON_EOF, MPV_END_FILE_REASON_ERROR, MPV_END_FILE_REASON_QUIT,
    MPV_END_FILE_REASON_REDIRECT, MPV_END_FILE_REASON_STOP, MPV_EVENT_COMMAND_REPLY,
    MPV_EVENT_END_FILE, MPV_EVENT_FILE_LOADED, MPV_EVENT_LOG_MESSAGE, MPV_EVENT_NONE,
    MPV_EVENT_PLAYBACK_RESTART, MPV_EVENT_PROPERTY_CHANGE, MPV_EVENT_SEEK, MPV_EVENT_SHUTDOWN,
    MPV_EVENT_START_FILE, MPV_FORMAT_DOUBLE, MPV_FORMAT_FLAG, MPV_FORMAT_INT64, MPV_FORMAT_NODE,
    MPV_FORMAT_NODE_ARRAY, MPV_FORMAT_NODE_MAP, MPV_FORMAT_STRING, MPV_RENDER_PARAM_API_TYPE,
    MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, MPV_RENDER_PARAM_FLIP_Y, MPV_RENDER_PARAM_INVALID,
    MPV_RENDER_PARAM_OPENGL_FBO, MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, MPV_RENDER_UPDATE_FRAME,
    MpvApi, MpvEventEndFile, MpvEventLogMessage, MpvEventProperty, MpvEventStartFile, MpvNode,
    MpvNodeList, MpvNodeValue, MpvOpenglInitParams, MpvRenderParam,
};
use super::state::{
    AudioDeviceEntry, BufferedRange, EndReason, MpvSignal, PendingSeek, PlaybackStatus,
    SeekDecision, ToneMapping, evaluate_seek, observed_timeline_value, presentation_hold_released,
    reload_timeline,
};

const OBS_PAUSE: u64 = 1;
const OBS_MUTE: u64 = 2;
const OBS_VOLUME: u64 = 3;
const OBS_SPEED: u64 = 4;
const OBS_BUFFERING: u64 = 5;
const OBS_SEEKING: u64 = 6;
const OBS_SEEKABLE: u64 = 7;
const OBS_TIME_POS: u64 = 8;
const OBS_DURATION: u64 = 9;
const OBS_CACHE_SECS: u64 = 10;
const OBS_CACHE_SPEED: u64 = 11;
const OBS_DROP_FRAMES: u64 = 12;
const OBS_DECODER_DROPS: u64 = 13;
const OBS_AVSYNC: u64 = 14;
const OBS_FPS: u64 = 15;
const OBS_WIDTH: u64 = 16;
const OBS_HEIGHT: u64 = 17;
const OBS_HWDEC: u64 = 18;
const OBS_VCODEC: u64 = 19;
const OBS_AO: u64 = 20;
const OBS_ACODEC: u64 = 21;
const OBS_AID: u64 = 22;
const OBS_PRIMARIES: u64 = 23;
const OBS_GAMMA: u64 = 24;
const OBS_COLORMATRIX: u64 = 25;
const OBS_COLORLEVELS: u64 = 26;
const OBS_SIG_PEAK: u64 = 27;
const OBS_PIXFMT: u64 = 28;
const OBS_EOF_REACHED: u64 = 29;

/// FP4.1: bounded safety release for the presentation hold so a pathological load (no
/// `PLAYBACK_RESTART`, no end-of-file) can never freeze frame presentation forever. Normal
/// releases happen via [`presentation_hold_released`] on the event drain.
const PRESENTATION_HOLD_TIMEOUT: Duration = Duration::from_secs(10);

struct WakeupState {
    egui_ctx: egui::Context,
    active: Arc<AtomicBool>,
}

unsafe extern "C" fn on_mpv_wakeup(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `ctx` points to an immutable `WakeupState` kept alive until after
        // `mpv_set_wakeup_callback(..., None, null)` and `mpv_terminate_destroy`.
        let state = unsafe { &*(ctx as *const WakeupState) };
        if state.active.load(Ordering::Acquire) {
            state.egui_ctx.request_repaint();
        }
    }));
}

struct NodeGuard<'a> {
    api: &'a MpvApi,
    node: MpvNode,
}

impl Drop for NodeGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: `self.node` was populated by `mpv_get_property(..., MPV_FORMAT_NODE, ...)`.
        unsafe { (self.api.free_node_contents)(&raw mut self.node) };
    }
}

/// Safe RAII guard ensuring `mpv` / `render` / callback contexts are destroyed in strict reverse
/// dependency order even on early initialization failure.
struct MpvCore {
    api: MpvApi,
    mpv: *mut c_void,
    render: *mut c_void,
    wakeup_ctx: Option<*mut WakeupState>,
    stream_ctx: Option<*mut Arc<StreamRegistry>>,
    surface: Option<GlVideoSurface>,
    cleaned: bool,
}

impl MpvCore {
    fn shutdown(&mut self, gl: Option<&glow::Context>) {
        if self.cleaned {
            return;
        }
        self.cleaned = true;
        // SAFETY: Teardown order is mandatory:
        // 1. Detach render update callback and free render context while `gl` (if supplied) is current.
        // 2. Detach wakeup callback and terminate mpv instance (stops demuxer/stream threads).
        // 3. Reclaim `wakeup_ctx` after `terminate_destroy` guarantees no more wakeups fire.
        // 4. Destroy GL framebuffer & raw GL callback boxes.
        // 5. Reclaim `stream_ctx` `Arc` pointer.
        unsafe {
            if !self.render.is_null() {
                (self.api.render_context_set_update_callback)(self.render, None, null_mut());
                (self.api.render_context_free)(self.render);
                self.render = null_mut();
            }
            if !self.mpv.is_null() {
                (self.api.set_wakeup_callback)(self.mpv, None, null_mut());
                (self.api.terminate_destroy)(self.mpv);
                self.mpv = null_mut();
            }
            if let Some(ctx) = self.wakeup_ctx.take() {
                drop(Box::from_raw(ctx));
            }
            if let Some(surface) = &mut self.surface {
                surface.destroy(gl);
            }
            if let Some(ctx) = self.stream_ctx.take() {
                drop(Box::from_raw(ctx));
            }
        }
    }
}

impl Drop for MpvCore {
    fn drop(&mut self) {
        self.shutdown(None);
    }
}

pub struct MpvPlayer {
    core: MpvCore,
    streams: Arc<StreamRegistry>,
    observed: PlaybackStatus,
    observed_dirty: bool,
    observed_meta_dirty: bool,
    observed_ranges_dirty: bool,
    wakeup_active: Arc<AtomicBool>,
    has_video_frame: bool,
    retained_video_size: (i64, i64),
    /// WIN-FP1-001: latest user seek target awaiting confirmation, re-issued when lost.
    pending_seek: Option<PendingSeek>,
    seek_last_attempt: Option<Instant>,
    next_seek_reply_id: u64,
    active_seek_reply_id: Option<u64>,
    seek_abandoned: bool,
    /// FP4.1: while armed, `render_if_needed` skips `mpv_render_context_render` so the GL FBO
    /// retains the last valid frame (recovery/seek) or stays untouched behind the loading
    /// presentation (video switch) until the frame at the intended position is presentable.
    presentation_hold: bool,
    /// FP4.1: a `PLAYBACK_RESTART` was observed since the hold was armed.
    hold_saw_restart: bool,
    /// FP4.1: when the hold was armed, for the bounded safety release.
    hold_armed_at: Instant,
    /// D4D Task A: last `time-pos` sample observed strictly inside the file while EOF was
    /// not latched — the trustworthy "where playback actually was" reference for
    /// `sanitize_recovery_position` when a stream read error makes libmpv latch EOF and
    /// jump `time-pos` to the file end.
    last_sane_time_pos: Option<f64>,
    /// D4D Task A: a replacement `loadfile` has been issued and the new file has not reached
    /// `FILE_LOADED` yet — observed timeline/EOF property updates in this window belong to
    /// the outgoing file (its trailing `time-pos` samples or the read-error EOF overshoot)
    /// and must not overwrite the timeline the reload just retained.
    replacement_pending: bool,
    pub last_render_ms: f32,
}

impl MpvPlayer {
    pub fn new(
        gl: &Arc<glow::Context>,
        proc_loader: ProcAddrBox,
        egui_ctx: egui::Context,
        user_agent: &str,
        rt: Handle,
        http: reqwest::Client,
    ) -> Result<Self, String> {
        let streams = Arc::new(StreamRegistry::new(rt, http, user_agent));
        let api = MpvApi::load()?;
        // SAFETY: `mpv_create` allocates an uninitialized `mpv_handle`.
        let mpv = unsafe { (api.create)() };
        if mpv.is_null() {
            return Err("mpv_create failed".to_owned());
        }

        let mut core = MpvCore {
            api,
            mpv,
            render: null_mut(),
            wakeup_ctx: None,
            stream_ctx: None,
            surface: None,
            cleaned: false,
        };

        for (k, v) in [
            ("vo", "libmpv"),
            ("hwdec", "auto-safe"),
            // Keep 4K60 OpenGL rendering under 2 ms/frame without dynamic HDR compute passes,
            // while hable tone-mapping avoids clipping bright HDR highlights on 8-bit SDR FBOs.
            ("profile", "fast"),
            ("hdr-compute-peak", "no"),
            ("tone-mapping", "hable"),
            ("audio-pitch-correction", "yes"),
            ("keep-open", "yes"),
            ("idle", "yes"),
            ("ytdl", "no"),
            ("cache", "yes"),
            ("cache-secs", "30"),
            ("demuxer-max-bytes", "64MiB"),
            ("demuxer-max-back-bytes", "16MiB"),
            ("user-agent", user_agent),
        ] {
            let ck = CString::new(k).map_err(|e| e.to_string())?;
            let cv = CString::new(v).map_err(|e| e.to_string())?;
            // SAFETY: `core.mpv` is non-null and NUL-terminated option strings are valid for the call.
            let rc = unsafe { (core.api.set_option_string)(core.mpv, ck.as_ptr(), cv.as_ptr()) };
            if rc < 0 {
                return Err(format!("mpv option {k}={v}: {}", core.api.err(rc)));
            }
        }

        // SAFETY: `core.mpv` is configured and ready for `mpv_initialize`.
        let rc = unsafe { (core.api.initialize)(core.mpv) };
        if rc < 0 {
            return Err(format!("mpv_initialize failed: {}", core.api.err(rc)));
        }

        let wakeup_active = Arc::new(AtomicBool::new(true));
        let wakeup_ctx = Box::into_raw(Box::new(WakeupState {
            egui_ctx: egui_ctx.clone(),
            active: Arc::clone(&wakeup_active),
        }));
        core.wakeup_ctx = Some(wakeup_ctx);
        // SAFETY: `wakeup_ctx` lives in `core` until after `set_wakeup_callback(..., None, null)`
        // and `mpv_terminate_destroy`.
        unsafe {
            (core.api.set_wakeup_callback)(core.mpv, Some(on_mpv_wakeup), wakeup_ctx.cast());
        }

        for (id, prop, fmt) in [
            (OBS_PAUSE, c"pause", MPV_FORMAT_FLAG),
            (OBS_MUTE, c"mute", MPV_FORMAT_FLAG),
            (OBS_VOLUME, c"volume", MPV_FORMAT_DOUBLE),
            (OBS_SPEED, c"speed", MPV_FORMAT_DOUBLE),
            (OBS_BUFFERING, c"paused-for-cache", MPV_FORMAT_FLAG),
            (OBS_SEEKING, c"seeking", MPV_FORMAT_FLAG),
            (OBS_SEEKABLE, c"seekable", MPV_FORMAT_FLAG),
            (OBS_TIME_POS, c"time-pos", MPV_FORMAT_DOUBLE),
            (OBS_DURATION, c"duration", MPV_FORMAT_DOUBLE),
            (OBS_CACHE_SECS, c"demuxer-cache-duration", MPV_FORMAT_DOUBLE),
            (OBS_CACHE_SPEED, c"cache-speed", MPV_FORMAT_DOUBLE),
            (OBS_DROP_FRAMES, c"frame-drop-count", MPV_FORMAT_INT64),
            (
                OBS_DECODER_DROPS,
                c"decoder-frame-drop-count",
                MPV_FORMAT_INT64,
            ),
            (OBS_AVSYNC, c"avsync", MPV_FORMAT_DOUBLE),
            (OBS_FPS, c"estimated-vf-fps", MPV_FORMAT_DOUBLE),
            (OBS_WIDTH, c"video-params/w", MPV_FORMAT_INT64),
            (OBS_HEIGHT, c"video-params/h", MPV_FORMAT_INT64),
            (OBS_HWDEC, c"hwdec-current", MPV_FORMAT_STRING),
            (OBS_VCODEC, c"video-format", MPV_FORMAT_STRING),
            (OBS_AO, c"current-ao", MPV_FORMAT_STRING),
            (OBS_ACODEC, c"audio-codec-name", MPV_FORMAT_STRING),
            (OBS_AID, c"aid", MPV_FORMAT_INT64),
            (OBS_PRIMARIES, c"video-params/primaries", MPV_FORMAT_STRING),
            (OBS_GAMMA, c"video-params/gamma", MPV_FORMAT_STRING),
            (
                OBS_COLORMATRIX,
                c"video-params/colormatrix",
                MPV_FORMAT_STRING,
            ),
            (
                OBS_COLORLEVELS,
                c"video-params/colorlevels",
                MPV_FORMAT_STRING,
            ),
            (OBS_SIG_PEAK, c"video-params/sig-peak", MPV_FORMAT_DOUBLE),
            (OBS_PIXFMT, c"video-params/pixelformat", MPV_FORMAT_STRING),
            (OBS_EOF_REACHED, c"eof-reached", MPV_FORMAT_FLAG),
        ] {
            // SAFETY: Static NUL-terminated property names and valid format constants on initialized `mpv`.
            let rc = unsafe { (core.api.observe_property)(core.mpv, id, prop.as_ptr(), fmt) };
            if rc < 0 {
                return Err(format!(
                    "observe {}: {}",
                    prop.to_string_lossy(),
                    core.api.err(rc)
                ));
            }
        }

        let log_level = if crate::diagnostics::trace_enabled() {
            c"v"
        } else {
            c"warn"
        };
        // SAFETY: `core.mpv` is initialized; `log_level` is a static NUL-terminated C string.
        unsafe { (core.api.request_log_messages)(core.mpv, log_level.as_ptr()) };

        let stream_ctx = Box::into_raw(Box::new(Arc::clone(&streams)));
        core.stream_ctx = Some(stream_ctx);
        // SAFETY: `stream_ctx` stays valid inside `core` until after `mpv_terminate_destroy`.
        let rc = unsafe {
            (core.api.stream_cb_add_ro)(
                core.mpv,
                c"ytchunk".as_ptr(),
                stream_ctx.cast(),
                ytchunk_open,
            )
        };
        if rc < 0 {
            return Err(format!("mpv_stream_cb_add_ro failed: {}", core.api.err(rc)));
        }

        let surface = GlVideoSurface::new(gl, proc_loader, egui_ctx)?;
        let proc_ptr = surface.proc_ctx_ptr();
        let update_ptr = surface.update_ctx_ptr();
        core.surface = Some(surface);

        let mut opengl_init = MpvOpenglInitParams {
            get_proc_address: Some(gl_get_proc_address),
            get_proc_address_ctx: proc_ptr,
        };
        let api_type = c"opengl";
        let mut params = [
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_API_TYPE,
                data: api_type.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (&raw mut opengl_init).cast(),
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_INVALID,
                data: null_mut(),
            },
        ];
        let mut render: *mut c_void = null_mut();
        // SAFETY: Current GL context is active, `proc_ptr` is alive in `core.surface`, and `params`
        // is properly NUL/INVALID-terminated.
        let rc = unsafe {
            (core.api.render_context_create)(&raw mut render, core.mpv, params.as_mut_ptr())
        };
        if rc < 0 || render.is_null() {
            let msg = core.api.err(rc);
            core.shutdown(Some(gl.as_ref()));
            return Err(format!("mpv_render_context_create failed: {msg}"));
        }
        core.render = render;

        // SAFETY: `update_ptr` lives inside `core.surface` and is reclaimed only after clearing
        // this callback and calling `mpv_render_context_free`.
        unsafe {
            (core.api.render_context_set_update_callback)(
                core.render,
                Some(on_mpv_render_update),
                update_ptr,
            )
        };

        Ok(Self {
            core,
            streams,
            observed: PlaybackStatus::default(),
            observed_dirty: false,
            observed_meta_dirty: false,
            observed_ranges_dirty: false,
            wakeup_active,
            has_video_frame: false,
            retained_video_size: (0, 0),
            pending_seek: None,
            seek_last_attempt: None,
            next_seek_reply_id: 1,
            active_seek_reply_id: None,
            seek_abandoned: false,
            presentation_hold: false,
            hold_saw_restart: false,
            hold_armed_at: Instant::now(),
            last_sane_time_pos: None,
            replacement_pending: false,
            last_render_ms: 0.0,
        })
    }

    pub fn has_video_frame(&self) -> bool {
        self.has_video_frame
    }

    pub fn retained_video_size(&self) -> (i64, i64) {
        self.retained_video_size
    }

    pub fn ensure_texture_id(&mut self, frame: &mut eframe::Frame) -> Option<egui::TextureId> {
        self.core
            .surface
            .as_mut()
            .and_then(|s| s.ensure_texture_id(frame))
    }

    fn resolve_uri(
        &self,
        url: &str,
        size: Option<u64>,
        is_video: bool,
        bitrate_bps: u64,
        is_live: bool,
    ) -> String {
        if is_live || crate::diagnostics::no_chunk_env() {
            return url.to_owned();
        }
        match size.filter(|&s| s > 0 && i64::try_from(s).is_ok()) {
            Some(s) => self
                .streams
                .register_media(url.to_owned(), s, is_video, bitrate_bps, None),
            None => url.to_owned(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn load(
        &mut self,
        video_url: &str,
        video_size: Option<u64>,
        video_bitrate: u64,
        audio_url: Option<&str>,
        audio_size: Option<u64>,
        audio_bitrate: u64,
        is_live: bool,
        start_pos: Option<f64>,
        retain_frame: bool,
        keep_timeline: bool,
    ) -> Result<(String, u64), String> {
        let stream_epoch = self.streams.bump_epoch();
        // FP4.1: a recovery reload of the same video keeps presenting the last valid frame
        // (the render hold below keeps it in the FBO); any other load returns to the loading
        // presentation until the frame at the intended position renders.
        // FP4.4: a same-video quality switch also retains the last frame (the replacement is
        // the same video), so the viewport briefly freezes on the old quality instead of
        // tearing down to the loading thumbnail; only a genuinely new video resets it.
        if !retain_frame {
            self.has_video_frame = false;
            self.retained_video_size = (0, 0);
        }
        // A new stream supersedes any pending seek; the restore path re-arms the tracker with
        // its own position once the file loads.
        self.clear_pending_seek();
        // D4D Task A: from here until the replacement's `FILE_LOADED`, observed timeline and
        // EOF property updates belong to the outgoing file (trailing `time-pos` samples, or
        // the read-error EOF overshoot that jumps `time-pos` to the duration) — they must not
        // overwrite the timeline this reload just retained. `last_sane_time_pos` is reset with
        // it: the new file's own in-file samples rebuild the reference, and a mid-load
        // failure recovers through the armed restore/pending-seek targets instead.
        self.replacement_pending = true;
        self.last_sane_time_pos = None;
        // FP4.1: arm the presentation hold — no frame from the newly loaded file may reach the
        // FBO until playback is initialized at the intended position (see
        // `presentation_hold_released`). Bounded by `PRESENTATION_HOLD_TIMEOUT`.
        self.presentation_hold = true;
        self.hold_saw_restart = false;
        self.hold_armed_at = Instant::now();
        self.observed.buffered_ranges.clear();
        // FP4.3/FP4.4: same-video recovery and quality switches keep the intended
        // timeline (the restore target when known, otherwise the last position).
        // Fresh videos reset it. Quality switches additionally retain the dimensions
        // so the existing video presentation does not change aspect during reload.
        let (keep_pos, keep_dur) = reload_timeline(
            start_pos,
            retain_frame || keep_timeline,
            self.observed.time_pos,
            self.observed.duration,
        );
        self.observed.time_pos = keep_pos;
        self.observed.duration = keep_dur;
        if !keep_timeline {
            self.observed.width = 0;
            self.observed.height = 0;
        }
        self.observed.eof_reached = false;
        self.active_seek_reply_id = None;
        self.seek_abandoned = false;
        self.observed_ranges_dirty = true;
        self.observed_dirty = true;
        let video_uri = self.resolve_uri(video_url, video_size, true, video_bitrate, is_live);
        let audio_uri =
            audio_url.map(|u| self.resolve_uri(u, audio_size, false, audio_bitrate, is_live));

        // Set audio-files via a node array before loadfile so colons/commas inside URLs
        // are never split as list separators.
        let mut c_audio = audio_uri
            .map(|u| CString::new(u).map_err(|e| e.to_string()))
            .transpose()?;
        if let Some(ref mut ca) = c_audio {
            let mut elem = MpvNode {
                u: MpvNodeValue {
                    string: ca.as_ptr() as *mut c_char,
                },
                format: MPV_FORMAT_STRING,
            };
            let mut list = MpvNodeList {
                num: 1,
                values: &raw mut elem,
                keys: null_mut(),
            };
            let mut arr = MpvNode {
                u: MpvNodeValue {
                    list: &raw mut list,
                },
                format: MPV_FORMAT_NODE_ARRAY,
            };
            // SAFETY: `mpv_set_property` synchronously copies the node-array string before returning;
            // `ca` remains pinned for the entire FFI call.
            let rc = unsafe {
                (self.core.api.set_property)(
                    self.core.mpv,
                    c"audio-files".as_ptr(),
                    MPV_FORMAT_NODE,
                    (&raw mut arr).cast(),
                )
            };
            if rc < 0 {
                return Err(format!("set audio-files: {}", self.core.api.err(rc)));
            }
        } else {
            let mut list = MpvNodeList {
                num: 0,
                values: null_mut(),
                keys: null_mut(),
            };
            let mut arr = MpvNode {
                u: MpvNodeValue {
                    list: &raw mut list,
                },
                format: MPV_FORMAT_NODE_ARRAY,
            };
            // SAFETY: Empty node array (`num = 0`, `values = null`) clears previous `audio-files`.
            let _ = unsafe {
                (self.core.api.set_property)(
                    self.core.mpv,
                    c"audio-files".as_ptr(),
                    MPV_FORMAT_NODE,
                    (&raw mut arr).cast(),
                )
            };
        }

        let c_url = CString::new(video_uri.as_str()).map_err(|e| e.to_string())?;
        // WIN-FP4.5A-006: reset sticky `vid=no` left by Audio-Only both globally and via the
        // per-file `loadfile` option so mpv 0.33+/0.42 always re-selects the video track.
        self.set_video_enabled(true);
        // FP4.1: open the file directly at the intended position so the first decoded frame
        // is the correct one and the post-load restore seek (`ApplyRestore`) confirms the
        // same target instead of re-buffering from the file start. WIN-FP4.1-002: the
        // per-file options are the fourth argument (see `loadfile_args_with_vid`).
        let (args, _opts) = Self::loadfile_args_with_vid(&c_url, start_pos, Some("auto"));
        // SAFETY: `args` is NULL-terminated and valid for the duration of `mpv_command`;
        // `_opts` keeps the per-file option string alive for that call.
        let rc = unsafe { (self.core.api.command)(self.core.mpv, args.as_ptr()) };
        if rc < 0 {
            Err(format!("mpv loadfile: {}", self.core.api.err(rc)))
        } else {
            let _ = self.streams.current_epoch();
            Ok((video_uri, stream_epoch))
        }
    }

    /// Enables or disables video decoding in libmpv (`vid=auto` vs `vid=no`).
    pub fn set_video_enabled(&self, enabled: bool) {
        let val = if enabled { c"auto" } else { c"no" };
        // SAFETY: Static NUL-terminated property strings copied synchronously by mpv.
        let rc = unsafe {
            (self.core.api.set_property_string)(self.core.mpv, c"vid".as_ptr(), val.as_ptr())
        };
        if rc < 0 {
            crate::diagnostics::log_mpv_message(
                "vid",
                "warn",
                &format!(
                    "set vid={} failed: {}",
                    if enabled { "auto" } else { "no" },
                    self.core.api.err(rc)
                ),
            );
        }
    }

    /// Loads only an audio stream with video decoding disabled (`vid=no`) so no video bytes are
    /// downloaded or decoded in dedicated Audio-Only mode.
    pub fn load_audio_only(
        &mut self,
        audio_url: &str,
        audio_size: Option<u64>,
        audio_bitrate: u64,
        is_live: bool,
        start_pos: Option<f64>,
        keep_timeline: bool,
    ) -> Result<(String, u64), String> {
        let stream_epoch = self.streams.bump_epoch();
        // Preserve a valid retained video frame across same-video Audio-Only toggles so
        // returning to Video keeps that frame instead of flashing a thumbnail while loading;
        // fresh video loads in Audio-Only still clear it so a prior video's frame never leaks.
        if !keep_timeline {
            self.has_video_frame = false;
            self.retained_video_size = (0, 0);
        }
        self.clear_pending_seek();
        // D4D Task A: same replacement window as `load` — the outgoing file's trailing
        // timeline/EOF samples must not overwrite the retained timeline while the
        // audio-only replacement opens, and the sane-position reference restarts with
        // the new file's own samples.
        self.replacement_pending = true;
        self.last_sane_time_pos = None;
        self.observed.buffered_ranges.clear();
        // FP4.5A.1: keep the intended timeline during same-video mode toggles and recovery
        // reloads instead of flashing 00:00 while the audio stream opens.
        let (keep_pos, keep_dur) = reload_timeline(
            start_pos,
            keep_timeline,
            self.observed.time_pos,
            self.observed.duration,
        );
        self.observed.time_pos = keep_pos;
        self.observed.duration = keep_dur;
        self.observed.width = 0;
        self.observed.height = 0;
        self.observed.eof_reached = false;
        self.active_seek_reply_id = None;
        self.seek_abandoned = false;
        self.observed_ranges_dirty = true;
        self.observed_dirty = true;
        self.set_video_enabled(false);

        let mut list = MpvNodeList {
            num: 0,
            values: null_mut(),
            keys: null_mut(),
        };
        let mut arr = MpvNode {
            u: MpvNodeValue {
                list: &raw mut list,
            },
            format: MPV_FORMAT_NODE_ARRAY,
        };
        // SAFETY: Empty node array clears any previous external `audio-files` list.
        let _ = unsafe {
            (self.core.api.set_property)(
                self.core.mpv,
                c"audio-files".as_ptr(),
                MPV_FORMAT_NODE,
                (&raw mut arr).cast(),
            )
        };

        let audio_uri = self.resolve_uri(audio_url, audio_size, false, audio_bitrate, is_live);
        let c_url = CString::new(audio_uri.as_str()).map_err(|e| e.to_string())?;
        let (args, _opts) = Self::loadfile_args_with_vid(&c_url, start_pos, Some("no"));
        // SAFETY: `args` is NULL-terminated and valid for the duration of `mpv_command`;
        // `_opts` keeps the per-file option string alive for that call.
        let rc = unsafe { (self.core.api.command)(self.core.mpv, args.as_ptr()) };
        if rc < 0 {
            Err(format!(
                "mpv audio-only loadfile: {}",
                self.core.api.err(rc)
            ))
        } else {
            Ok((audio_uri, stream_epoch))
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.streams.set_paused(paused);
        let mut flag: c_int = i32::from(paused);
        // SAFETY: Valid `c_int` pointer for `MPV_FORMAT_FLAG`.
        unsafe {
            (self.core.api.set_property)(
                self.core.mpv,
                c"pause".as_ptr(),
                MPV_FORMAT_FLAG,
                (&raw mut flag).cast(),
            )
        };
    }

    pub fn set_buffer_profile(&self, profile: BufferProfile) {
        self.streams.set_buffer_profile(profile);
        let b = profile.budgets();
        if let (Ok(max_c), Ok(back_c)) = (
            CString::new(b.mpv_demuxer_max_bytes),
            CString::new(b.mpv_demuxer_back_bytes),
        ) {
            // SAFETY: Valid NUL-terminated size strings copied synchronously by mpv.
            unsafe {
                (self.core.api.set_property_string)(
                    self.core.mpv,
                    c"demuxer-max-bytes".as_ptr(),
                    max_c.as_ptr(),
                );
                (self.core.api.set_property_string)(
                    self.core.mpv,
                    c"demuxer-max-back-bytes".as_ptr(),
                    back_c.as_ptr(),
                );
            }
        }
    }

    pub fn net_telemetry(&self) -> NetTelemetry {
        self.streams.telemetry()
    }

    pub fn set_muted(&self, muted: bool) {
        let mut flag: c_int = i32::from(muted);
        // SAFETY: Valid `c_int` pointer for `MPV_FORMAT_FLAG`.
        unsafe {
            (self.core.api.set_property)(
                self.core.mpv,
                c"mute".as_ptr(),
                MPV_FORMAT_FLAG,
                (&raw mut flag).cast(),
            )
        };
    }

    fn alloc_seek_reply_id(&mut self) -> u64 {
        let id = self.next_seek_reply_id.max(1);
        self.next_seek_reply_id = id.checked_add(1).unwrap_or(1);
        self.active_seek_reply_id = Some(id);
        id
    }

    /// Raw `libmpv` seek command without tracker side effects.
    fn issue_seek_command(&mut self, secs: f64, exact: bool) {
        let pos = CString::new(format!("{secs:.3}")).unwrap_or_default();
        let mode = if exact {
            c"absolute+exact"
        } else {
            c"absolute+keyframes"
        };
        let reply_id = self.alloc_seek_reply_id();
        let args = [c"seek".as_ptr(), pos.as_ptr(), mode.as_ptr(), null()];
        // SAFETY: `mpv_command_async` copies strings synchronously before returning so scrubbing never blocks UI.
        let rc = unsafe { (self.core.api.command_async)(self.core.mpv, reply_id, args.as_ptr()) };
        if rc < 0 {
            self.active_seek_reply_id = None;
        }
    }

    /// Arms the WIN-FP1-001 pending-seek tracker: the latest target wins, so any older pending
    /// seek or stale recovery position is superseded immediately.
    fn arm_pending_seek(&mut self, target: f64, origin: f64, exact: bool) {
        let safe_origin = if origin.is_finite() && origin >= 0.0 {
            origin
        } else {
            target
        };
        self.pending_seek = Some(PendingSeek {
            target,
            origin: safe_origin,
            exact,
            reissues: 0,
        });
        self.seek_last_attempt = Some(Instant::now());
        self.seek_abandoned = false;
    }

    pub fn seek_mode(&mut self, secs: f64, exact: bool) {
        if !secs.is_finite() {
            return;
        }
        let clamped = secs.max(0.0);
        let origin = self.observed.time_pos;
        self.issue_seek_command(clamped, exact);
        self.arm_pending_seek(clamped, origin, exact);
    }

    pub fn seek_relative(&mut self, delta: f64) {
        if !delta.is_finite() {
            return;
        }
        let d = CString::new(format!("{delta:.3}")).unwrap_or_default();
        let reply_id = self.alloc_seek_reply_id();
        let args = [c"seek".as_ptr(), d.as_ptr(), c"relative".as_ptr(), null()];
        // SAFETY: `mpv_command_async` copies argument strings synchronously.
        let rc = unsafe { (self.core.api.command_async)(self.core.mpv, reply_id, args.as_ptr()) };
        if rc < 0 {
            self.active_seek_reply_id = None;
        }
        // Track the equivalent absolute target so a lost relative skip is also re-issued.
        let origin = self.observed.time_pos;
        let target = (origin + delta).max(0.0);
        let target = if self.observed.duration > 0.0 {
            target.min(self.observed.duration)
        } else {
            target
        };
        self.arm_pending_seek(target, origin, false);
    }

    /// Latest user seek target awaiting confirmation, if any (used by recovery so a stale
    /// scheduled position never overrides newer intent).
    pub fn pending_seek_target(&self) -> Option<f64> {
        self.pending_seek.map(|p| p.target)
    }

    /// `true` while a seek is awaiting confirmation and needs periodic supervision.
    pub fn pending_seek_active(&self) -> bool {
        self.pending_seek.is_some()
    }

    /// D4D Task A: the last `time-pos` sample observed strictly inside the file while EOF
    /// was not latched — `None` until the loaded file reports an in-file position. Used by
    /// the app's recovery-position capture to reject the read-error EOF overshoot sample.
    pub fn last_sane_time_pos(&self) -> Option<f64> {
        self.last_sane_time_pos
    }

    pub fn sync_pending_seek(&self) -> Option<PendingSeek> {
        self.pending_seek
    }

    pub fn take_abandoned_seek(&mut self) -> bool {
        std::mem::take(&mut self.seek_abandoned)
    }

    fn clear_pending_seek(&mut self) {
        self.pending_seek = None;
        self.seek_last_attempt = None;
    }

    /// WIN-FP1-001 supervisor: runs on every event drain (UI frames keep flowing while a seek is
    /// pending). While `libmpv` reports `seeking` or `eof_reached`, wait; once settled past the
    /// hold window, confirm or re-issue after bounded backoff until reached or abandoned.
    fn supervise_pending_seek(&mut self) {
        let Some(mut pending) = self.pending_seek else {
            return;
        };
        let since_attempt = self
            .seek_last_attempt
            .map_or(Duration::ZERO, |t| t.elapsed());
        match evaluate_seek(
            &pending,
            self.observed.seeking,
            self.observed.eof_reached,
            self.observed.time_pos,
            self.observed.duration,
            since_attempt,
        ) {
            SeekDecision::Hold => {}
            SeekDecision::Reached => {
                if crate::diagnostics::trace_enabled() {
                    println!(
                        "TRACE_SEEK action=reached target={:.2} pos={:.2} dur={:.2} reissues={}",
                        pending.target,
                        self.observed.time_pos,
                        self.observed.duration,
                        pending.reissues
                    );
                }
                self.clear_pending_seek();
            }
            SeekDecision::Abandon => {
                crate::diagnostics::log_mpv_message(
                    "seek",
                    "warn",
                    "pending seek re-issue budget exhausted; playback stays at the current position",
                );
                if crate::diagnostics::trace_enabled() {
                    println!(
                        "TRACE_SEEK action=abandon target={:.2} pos={:.2} dur={:.2} reissues={}",
                        pending.target,
                        self.observed.time_pos,
                        self.observed.duration,
                        pending.reissues
                    );
                }
                self.seek_abandoned = true;
                self.clear_pending_seek();
                // FP4.1: the target was dropped by policy; the frame at the current position
                // is now the intended presentation, so stop holding it back.
                self.presentation_hold = false;
            }
            SeekDecision::Retry => {
                pending.reissues += 1;
                let (target, exact) = (pending.target, pending.exact);
                if crate::diagnostics::trace_enabled() {
                    println!(
                        "TRACE_SEEK action=retry target={:.2} pos={:.2} dur={:.2} reissues={}",
                        target, self.observed.time_pos, self.observed.duration, pending.reissues
                    );
                }
                self.issue_seek_command(target, exact);
                self.pending_seek = Some(pending);
                self.seek_last_attempt = Some(Instant::now());
            }
        }
    }

    pub fn stop(&mut self) {
        let _ = self.streams.bump_epoch();
        self.streams.set_paused(true);
        self.has_video_frame = false;
        self.retained_video_size = (0, 0);
        // D4D Task A: an explicit stop leaves no replacement in flight and no
        // sane-position history for a file that is no longer loaded.
        self.replacement_pending = false;
        self.last_sane_time_pos = None;
        // FP4.1: stopping presents nothing further; drop any armed presentation hold.
        self.presentation_hold = false;
        self.hold_saw_restart = false;
        self.clear_pending_seek();
        self.observed.buffered_ranges.clear();
        self.observed.time_pos = 0.0;
        self.observed.duration = 0.0;
        self.observed.width = 0;
        self.observed.height = 0;
        self.observed.eof_reached = false;
        self.active_seek_reply_id = None;
        self.seek_abandoned = false;
        self.observed_ranges_dirty = true;
        self.observed_dirty = true;
        let args = [c"stop".as_ptr(), null()];
        // SAFETY: NULL-terminated command array valid for the synchronous queue call.
        unsafe { (self.core.api.command)(self.core.mpv, args.as_ptr()) };
    }

    pub fn set_volume(&self, vol: f64) {
        if !vol.is_finite() {
            return;
        }
        let mut clamped = vol.clamp(0.0, 100.0);
        // SAFETY: Valid `f64` pointer for `MPV_FORMAT_DOUBLE`.
        unsafe {
            (self.core.api.set_property)(
                self.core.mpv,
                c"volume".as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&raw mut clamped).cast(),
            )
        };
    }

    pub fn set_speed(&self, speed: f64) {
        if !speed.is_finite() {
            return;
        }
        let clamped = speed.clamp(0.25, 2.0);
        self.streams.set_speed(clamped);
        let mut val = clamped;
        // SAFETY: Valid `f64` pointer for `MPV_FORMAT_DOUBLE`; `audio-pitch-correction=yes` stays active.
        unsafe {
            (self.core.api.set_property)(
                self.core.mpv,
                c"speed".as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&raw mut val).cast(),
            )
        };
    }

    pub fn set_loudnorm(&self, enabled: bool) {
        let val = if enabled {
            c"loudnorm=I=-16:TP=-1.5:LRA=11"
        } else {
            c""
        };
        // SAFETY: Static NUL-terminated audio filter string.
        unsafe { (self.core.api.set_property_string)(self.core.mpv, c"af".as_ptr(), val.as_ptr()) };
    }

    pub fn set_loop_file(&self, enabled: bool) {
        let val = if enabled { c"inf" } else { c"no" };
        // SAFETY: Static NUL-terminated string.
        unsafe {
            (self.core.api.set_property_string)(self.core.mpv, c"loop-file".as_ptr(), val.as_ptr())
        };
    }

    pub fn set_tone_mapping(&self, tm: ToneMapping) {
        if let Ok(c_tm) = CString::new(tm.as_mpv()) {
            // SAFETY: Valid NUL-terminated string copied synchronously.
            unsafe {
                (self.core.api.set_property_string)(
                    self.core.mpv,
                    c"tone-mapping".as_ptr(),
                    c_tm.as_ptr(),
                )
            };
        }
    }

    pub fn set_interpolation(&self, enabled: bool) {
        let (interp, vsync) = if enabled {
            (c"yes", c"display-resample")
        } else {
            (c"no", c"audio")
        };
        // SAFETY: Static NUL-terminated option strings.
        unsafe {
            (self.core.api.set_property_string)(
                self.core.mpv,
                c"video-sync".as_ptr(),
                vsync.as_ptr(),
            );
            (self.core.api.set_property_string)(
                self.core.mpv,
                c"interpolation".as_ptr(),
                interp.as_ptr(),
            );
        }
    }

    pub fn audio_devices(&self) -> Vec<AudioDeviceEntry> {
        let raw = self.get_string(c"audio-device-list");
        serde_json::from_str::<Vec<AudioDeviceEntry>>(&raw).unwrap_or_default()
    }

    pub fn set_audio_device(&self, name: &str) {
        if let Ok(c_name) = CString::new(name) {
            // SAFETY: Valid NUL-terminated string copied synchronously.
            unsafe {
                (self.core.api.set_property_string)(
                    self.core.mpv,
                    c"audio-device".as_ptr(),
                    c_name.as_ptr(),
                )
            };
        }
    }

    pub fn frame_step(&self, forward: bool) {
        let cmd = if forward {
            c"frame-step"
        } else {
            c"frame-back-step"
        };
        let args = [cmd.as_ptr(), null()];
        // SAFETY: NULL-terminated command array copied synchronously by `mpv_command_async`.
        unsafe { (self.core.api.command_async)(self.core.mpv, 0, args.as_ptr()) };
    }

    pub fn screenshot_to_file(&self, path: &Path) -> Result<(), String> {
        let s = path
            .to_str()
            .ok_or_else(|| "invalid screenshot file path".to_owned())?;
        let c_path = CString::new(s).map_err(|e| e.to_string())?;
        let args = [
            c"screenshot-to-file".as_ptr(),
            c_path.as_ptr(),
            c"subtitles".as_ptr(),
            null(),
        ];
        // SAFETY: `mpv_command_async` copies argument strings synchronously.
        let rc = unsafe { (self.core.api.command_async)(self.core.mpv, 0, args.as_ptr()) };
        if rc < 0 {
            Err(format!("screenshot failed: {}", self.core.api.err(rc)))
        } else {
            Ok(())
        }
    }

    pub fn last_gpu_ms(&self) -> Option<f32> {
        self.core.surface.as_ref().and_then(|s| s.last_gpu_ms())
    }

    pub(crate) fn take_stream_failure(&self, epoch: u64) -> Option<StreamFailure> {
        self.streams.take_failure(epoch)
    }

    pub(crate) fn has_stream_failure(&self, epoch: u64) -> bool {
        self.streams.has_failure(epoch)
    }

    pub fn set_user_agent(&self, ua: &str) {
        self.streams.set_ua(ua);
        if let Ok(c_ua) = CString::new(ua) {
            // SAFETY: Valid NUL-terminated string pointer copied synchronously by mpv.
            unsafe {
                (self.core.api.set_property_string)(
                    self.core.mpv,
                    c"user-agent".as_ptr(),
                    c_ua.as_ptr(),
                )
            };
        }
    }

    pub fn set_hwdec(&self, mode: &str) {
        if let Ok(cmode) = CString::new(mode) {
            // SAFETY: Valid NUL-terminated string pointer copied synchronously by mpv.
            unsafe {
                (self.core.api.set_property_string)(
                    self.core.mpv,
                    c"hwdec".as_ptr(),
                    cmode.as_ptr(),
                )
            };
        }
    }

    fn get_string(&self, name: &CStr) -> String {
        // SAFETY: `mpv_get_property_string` returns a heap C string owned by caller and freed via `mpv_free`.
        unsafe {
            let ptr = (self.core.api.get_property_string)(self.core.mpv, name.as_ptr());
            if ptr.is_null() {
                return String::new();
            }
            let out = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            (self.core.api.free)(ptr.cast());
            out
        }
    }

    pub fn refresh_buffered_ranges(&mut self) {
        let mut node = MpvNode::default();
        // SAFETY: Writes an `MpvNode` tree owned until `NodeGuard` calls `mpv_free_node_contents`.
        let rc = unsafe {
            (self.core.api.get_property)(
                self.core.mpv,
                c"demuxer-cache-state".as_ptr(),
                MPV_FORMAT_NODE,
                (&raw mut node).cast(),
            )
        };
        if rc < 0 {
            return;
        }
        let guard = NodeGuard {
            api: &self.core.api,
            node,
        };
        // SAFETY: Traverses validated `MPV_FORMAT_NODE_MAP` -> `seekable-ranges` `MPV_FORMAT_NODE_ARRAY`.
        let ranges = unsafe { parse_seekable_ranges(&guard.node) };
        if self.observed.buffered_ranges != ranges {
            self.observed.buffered_ranges = ranges;
            self.observed_ranges_dirty = true;
            self.observed_dirty = true;
        }
    }

    /// Synchronizes changed `libmpv` fields into `dst` without cloning Codec/Color strings or
    /// buffered ranges on every UI frame.
    pub fn sync_status_into(&mut self, dst: &mut PlaybackStatus) -> bool {
        if !self.observed_dirty {
            return false;
        }
        self.observed_dirty = false;
        let s = &self.observed;
        dst.paused = s.paused;
        dst.muted = s.muted;
        dst.volume = s.volume;
        dst.speed = s.speed;
        dst.buffering = s.buffering;
        dst.seeking = s.seeking;
        dst.seekable = s.seekable;
        dst.time_pos = s.time_pos;
        dst.duration = s.duration;
        dst.cache_secs = s.cache_secs;
        dst.cache_kbps = s.cache_kbps;
        dst.drop_frames = s.drop_frames;
        dst.decoder_drops = s.decoder_drops;
        dst.avsync_ms = s.avsync_ms;
        dst.aid = s.aid;
        dst.width = s.width;
        dst.height = s.height;
        dst.fps = s.fps;
        dst.sig_peak = s.sig_peak;
        dst.eof_reached = s.eof_reached;
        if self.observed_ranges_dirty {
            self.observed_ranges_dirty = false;
            dst.buffered_ranges.clone_from(&s.buffered_ranges);
        }
        if self.observed_meta_dirty {
            self.observed_meta_dirty = false;
            dst.hwdec_current.clone_from(&s.hwdec_current);
            dst.video_codec.clone_from(&s.video_codec);
            dst.ao.clone_from(&s.ao);
            dst.audio_codec.clone_from(&s.audio_codec);
            dst.primaries.clone_from(&s.primaries);
            dst.gamma.clone_from(&s.gamma);
            dst.colormatrix.clone_from(&s.colormatrix);
            dst.colorlevels.clone_from(&s.colorlevels);
            dst.pixel_format.clone_from(&s.pixel_format);
        }
        true
    }

    fn apply_observed_property(&mut self, id: u64, prop: &MpvEventProperty) -> Option<MpvSignal> {
        let flag = || -> Option<bool> {
            (prop.format == MPV_FORMAT_FLAG && !prop.data.is_null())
                .then(|| unsafe { *(prop.data as *const c_int) != 0 })
        };
        let int64 = || -> Option<i64> {
            (prop.format == MPV_FORMAT_INT64 && !prop.data.is_null())
                .then(|| unsafe { *(prop.data as *const i64) })
        };
        let f64_val = || -> Option<f64> {
            (prop.format == MPV_FORMAT_DOUBLE && !prop.data.is_null())
                .then(|| unsafe { *(prop.data as *const f64) })
                .filter(|v| v.is_finite())
        };
        let str_val = || -> String {
            if prop.format == MPV_FORMAT_STRING && !prop.data.is_null() {
                let cptr = unsafe { *(prop.data as *const *const c_char) };
                if !cptr.is_null() {
                    return unsafe { CStr::from_ptr(cptr) }
                        .to_string_lossy()
                        .into_owned();
                }
            }
            String::new()
        };

        match id {
            // D4D Task A: while a replacement `loadfile` is in flight (up to the new file's
            // `FILE_LOADED`), the outgoing file still emits observed updates. Its timeline
            // samples (a late `time-pos` or the read-error EOF overshoot to the duration)
            // must not overwrite the timeline the reload retained, and its EOF latch must
            // not fabricate an end-state for the replacement. All other observed properties
            // are stateless flags/counters and keep applying.
            OBS_TIME_POS if self.replacement_pending => {}
            OBS_DURATION if self.replacement_pending => {}
            OBS_EOF_REACHED if self.replacement_pending => {}
            OBS_PAUSE => {
                if let Some(v) = flag() {
                    self.observed.paused = v;
                }
            }
            OBS_MUTE => {
                if let Some(v) = flag() {
                    self.observed.muted = v;
                }
            }
            OBS_VOLUME => {
                if let Some(v) = f64_val() {
                    self.observed.volume = v;
                }
            }
            OBS_SPEED => {
                if let Some(v) = f64_val() {
                    self.observed.speed = v;
                }
            }
            OBS_BUFFERING => self.observed.buffering = flag().unwrap_or(false),
            OBS_SEEKING => self.observed.seeking = flag().unwrap_or(false),
            OBS_SEEKABLE => {
                if let Some(v) = flag() {
                    self.observed.seekable = v;
                }
            }
            OBS_TIME_POS => {
                // FP4.3: `time-pos` becomes unavailable (null payload) while a file reloads;
                // keep the last known position instead of resetting the timeline to 0.
                let next = observed_timeline_value(self.observed.time_pos, f64_val());
                // D4D Task A: remember the last sample strictly inside the file observed
                // while EOF was not latched. When a stream read error later makes libmpv
                // latch EOF and jump `time-pos` to the file end, this reference is what
                // `sanitize_recovery_position` restores instead of the overshoot sample.
                if !self.observed.eof_reached
                    && next.is_finite()
                    && next >= 0.0
                    && (self.observed.duration <= 0.0
                        || next < self.observed.duration - crate::mpv::state::EOF_SEEK_TAIL_SECS)
                {
                    self.last_sane_time_pos = Some(next);
                }
                self.observed.time_pos = next;
            }
            OBS_DURATION => {
                // FP4.3: same policy for `duration` — an unavailable update keeps the last
                // known value so the seek bar stays seekable through recovery reloads.
                self.observed.duration = observed_timeline_value(self.observed.duration, f64_val());
            }
            OBS_CACHE_SECS => {
                self.observed.cache_secs = f64_val().unwrap_or(0.0);
            }
            OBS_CACHE_SPEED => {
                self.observed.cache_kbps = f64_val().map_or(0.0, |bps| (bps * 8.0) / 1000.0);
            }
            OBS_DROP_FRAMES => self.observed.drop_frames = int64().unwrap_or(0),
            OBS_DECODER_DROPS => self.observed.decoder_drops = int64().unwrap_or(0),
            OBS_AVSYNC => self.observed.avsync_ms = f64_val().map_or(0.0, |s| s * 1000.0),
            OBS_FPS => self.observed.fps = f64_val().unwrap_or(0.0),
            OBS_WIDTH => self.observed.width = int64().unwrap_or(0),
            OBS_HEIGHT => self.observed.height = int64().unwrap_or(0),
            OBS_HWDEC => {
                self.observed.hwdec_current = str_val();
                self.observed_meta_dirty = true;
            }
            OBS_VCODEC => {
                self.observed.video_codec = str_val();
                self.observed_meta_dirty = true;
            }
            OBS_AO => {
                self.observed.ao = str_val();
                self.observed_meta_dirty = true;
            }
            OBS_ACODEC => {
                self.observed.audio_codec = str_val();
                self.observed_meta_dirty = true;
            }
            OBS_AID => self.observed.aid = int64().unwrap_or(0),
            OBS_PRIMARIES => {
                self.observed.primaries = str_val();
                self.observed_meta_dirty = true;
            }
            OBS_GAMMA => {
                self.observed.gamma = str_val();
                self.observed_meta_dirty = true;
            }
            OBS_COLORMATRIX => {
                self.observed.colormatrix = str_val();
                self.observed_meta_dirty = true;
            }
            OBS_COLORLEVELS => {
                self.observed.colorlevels = str_val();
                self.observed_meta_dirty = true;
            }
            OBS_SIG_PEAK => self.observed.sig_peak = f64_val().unwrap_or(0.0),
            OBS_PIXFMT => {
                self.observed.pixel_format = str_val();
                self.observed_meta_dirty = true;
            }
            OBS_EOF_REACHED => {
                let next = flag().unwrap_or(false);
                let prev = self.observed.eof_reached;
                self.observed.eof_reached = next;
                self.observed_dirty = true;
                if next && !prev {
                    return Some(MpvSignal::EofReached(true));
                }
                return None;
            }
            _ => return None,
        }
        self.observed_dirty = true;
        None
    }

    pub fn drain_events(&mut self) -> Vec<MpvSignal> {
        let trace = crate::diagnostics::trace_enabled();
        let mut signals = Vec::new();
        loop {
            // SAFETY: Non-blocking `wait_event(..., 0.0)` returns an internal event pointer valid
            // until the next `wait_event` call.
            let ev = unsafe { (self.core.api.wait_event)(self.core.mpv, 0.0) };
            if ev.is_null() {
                break;
            }
            // SAFETY: `ev` checked non-null.
            let (event_id, error_code, reply_userdata, data) = unsafe {
                (
                    (*ev).event_id,
                    (*ev).error,
                    (*ev).reply_userdata,
                    (*ev).data,
                )
            };
            match event_id {
                MPV_EVENT_NONE => break,
                MPV_EVENT_SHUTDOWN => {
                    signals.push(MpvSignal::Shutdown);
                    break;
                }
                MPV_EVENT_COMMAND_REPLY => {
                    if reply_userdata != 0 && self.active_seek_reply_id == Some(reply_userdata) {
                        self.active_seek_reply_id = None;
                        if error_code < 0 {
                            self.observed.seeking = false;
                            self.observed_dirty = true;
                            if trace {
                                println!(
                                    "TRACE_SEEK action=cmd_reply_err id={} err={} pos={:.2} dur={:.2}",
                                    reply_userdata,
                                    error_code,
                                    self.observed.time_pos,
                                    self.observed.duration
                                );
                            }
                        }
                    }
                }
                MPV_EVENT_PROPERTY_CHANGE if !data.is_null() => {
                    // SAFETY: For `MPV_EVENT_PROPERTY_CHANGE`, `data` points to `MpvEventProperty`.
                    let prop = unsafe { &*(data as *const MpvEventProperty) };
                    if let Some(sig) = self.apply_observed_property(reply_userdata, prop) {
                        signals.push(sig);
                    }
                }
                MPV_EVENT_START_FILE if !data.is_null() => {
                    // SAFETY: For `MPV_EVENT_START_FILE`, `data` points to `MpvEventStartFile`.
                    let sf = unsafe { &*(data as *const MpvEventStartFile) };
                    self.observed.eof_reached = false;
                    self.observed_dirty = true;
                    self.active_seek_reply_id = None;
                    self.seek_abandoned = false;
                    let path = self.get_string(c"path");
                    signals.push(MpvSignal::StartFile {
                        playlist_entry_id: sf.playlist_entry_id,
                        path,
                    });
                }
                MPV_EVENT_FILE_LOADED => {
                    // D4D Task A: the new file now owns the observed timeline — the
                    // outgoing-file gate ends here, before any further property events.
                    self.replacement_pending = false;
                    let path = self.get_string(c"path");
                    signals.push(MpvSignal::FileLoaded { path });
                }
                MPV_EVENT_SEEK => {
                    self.observed.seeking = true;
                    self.observed_dirty = true;
                }
                MPV_EVENT_PLAYBACK_RESTART => {
                    self.observed.seeking = false;
                    self.observed_dirty = true;
                    // FP4.1: playback is initialized at a position; latch it so the
                    // presentation hold can release once the pending intent is confirmed.
                    self.hold_saw_restart = true;
                    signals.push(MpvSignal::PlaybackRestart);
                }
                MPV_EVENT_END_FILE if !data.is_null() => {
                    // SAFETY: For `MPV_EVENT_END_FILE`, `data` points to `MpvEventEndFile`.
                    let ef = unsafe { &*(data as *const MpvEventEndFile) };
                    let reason = match ef.reason {
                        MPV_END_FILE_REASON_EOF => EndReason::Eof,
                        MPV_END_FILE_REASON_STOP => EndReason::Stop,
                        MPV_END_FILE_REASON_QUIT => EndReason::Quit,
                        MPV_END_FILE_REASON_ERROR => EndReason::Error,
                        MPV_END_FILE_REASON_REDIRECT => EndReason::Redirect,
                        _ => EndReason::Error,
                    };
                    // A pending seek is only moot on explicit stop/quit/redirect. Both errors and
                    // premature EOFs (WIN-FP1-001/005) keep the target alive for recovery reload.
                    if matches!(
                        reason,
                        EndReason::Stop | EndReason::Quit | EndReason::Redirect
                    ) {
                        self.clear_pending_seek();
                    }
                    let error_text = if ef.error < 0 {
                        self.core.api.err(ef.error)
                    } else {
                        String::new()
                    };
                    signals.push(MpvSignal::EndFile {
                        playlist_entry_id: ef.playlist_entry_id,
                        reason,
                        error_code: ef.error,
                        error_text,
                    });
                }
                MPV_EVENT_LOG_MESSAGE if !data.is_null() => {
                    // SAFETY: For `MPV_EVENT_LOG_MESSAGE`, `data` points to `MpvEventLogMessage`; all
                    // nested `*const c_char` fields are null-checked before `CStr::from_ptr`.
                    let msg = unsafe { &*(data as *const MpvEventLogMessage) };
                    let read_c = |p: *const c_char| -> std::borrow::Cow<'_, str> {
                        if p.is_null() {
                            std::borrow::Cow::Borrowed("")
                        } else {
                            unsafe { CStr::from_ptr(p) }.to_string_lossy()
                        }
                    };
                    let prefix = read_c(msg.prefix);
                    let level = read_c(msg.level);
                    let text = read_c(msg.text);
                    if trace {
                        crate::diagnostics::log_mpv_message(&prefix, &level, &text);
                    }
                    if matches!(level.as_ref(), "error" | "fatal")
                        && (prefix.contains("hwdec")
                            || prefix.contains("d3d11")
                            || text.contains("Hardware decoding")
                            || text.contains("hwdec"))
                    {
                        signals.push(MpvSignal::HwdecError(text.trim().to_owned()));
                    }
                }
                _ => {}
            }
        }
        self.supervise_pending_seek();
        self.evaluate_presentation_hold();
        signals
    }

    /// FP4.1: release the armed presentation hold when the frame `libmpv` currently holds is
    /// the correct one to present (see [`presentation_hold_released`]), or when the bounded
    /// safety timeout expires so presentation can never freeze. Runs on every event drain.
    fn evaluate_presentation_hold(&mut self) {
        if !self.presentation_hold {
            return;
        }
        let released = presentation_hold_released(
            self.hold_saw_restart,
            self.observed.seeking,
            self.observed.eof_reached,
            self.observed.time_pos,
            self.observed.duration,
            self.pending_seek.as_ref(),
        );
        if released || self.hold_armed_at.elapsed() >= PRESENTATION_HOLD_TIMEOUT {
            if crate::diagnostics::trace_enabled() {
                println!(
                    "TRACE_FRAME_HOLD action=release restart_seen={} timeout={} pos={:.2} target={:?}",
                    self.hold_saw_restart,
                    self.hold_armed_at.elapsed() >= PRESENTATION_HOLD_TIMEOUT,
                    self.observed.time_pos,
                    self.pending_seek.map(|p| p.target)
                );
            }
            self.presentation_hold = false;
        }
    }

    pub fn set_visibility(&self, ui_visible: bool, video_visible: bool) {
        self.wakeup_active
            .store(ui_visible && video_visible, Ordering::Release);
        if let Some(surface) = &self.core.surface {
            surface.set_render_active(ui_visible && video_visible);
        }
    }

    pub fn render_if_needed(
        &mut self,
        gl: &Arc<glow::Context>,
        size_px: [i32; 2],
        video_visible: bool,
    ) -> bool {
        if !video_visible {
            return false;
        }
        if self.presentation_hold {
            // FP4.1: hold the last valid frame in the FBO (or keep the loading presentation
            // for a fresh load) until the frame at the intended position is presentable.
            // Returns before `prepare_fbo` so pending render-update flags and resize state
            // are not consumed and the held frame renders immediately after release.
            return false;
        }
        let Some(surface) = &mut self.core.surface else {
            return false;
        };
        let Some((mut target, need_update, resized)) = surface.prepare_fbo(gl, size_px) else {
            return false;
        };

        let flags = if need_update || resized {
            // SAFETY: Valid initialized render context on current OpenGL thread.
            unsafe { (self.core.api.render_context_update)(self.core.render) }
        } else {
            0
        };
        if (flags & MPV_RENDER_UPDATE_FRAME) == 0 && !resized {
            return false;
        }

        // Default framebuffer needs flip_y=1, whereas an offscreen GL texture sampled by egui
        // (v=0 top) is already upright with flip_y=0.
        let mut flip_y: c_int = 0;
        let mut block: c_int = 0;
        let mut params = [
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&raw mut target).cast(),
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_FLIP_Y,
                data: (&raw mut flip_y).cast(),
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&raw mut block).cast(),
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_INVALID,
                data: null_mut(),
            },
        ];
        let t0 = std::time::Instant::now();
        // SAFETY: Current GL context is active, `params` is properly terminated, and default FBO
        // is restored immediately afterward so `eframe` UI passes paint onto the screen framebuffer.
        unsafe {
            if let Some(surface) = &mut self.core.surface {
                surface.begin_gpu_timing(gl);
            }
            (self.core.api.render_context_render)(self.core.render, params.as_mut_ptr());
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            if let Some(surface) = &mut self.core.surface {
                surface.end_gpu_timing(gl);
            }
        }
        if self.observed.width > 0 && self.observed.height > 0 {
            self.has_video_frame = true;
            self.retained_video_size = (self.observed.width, self.observed.height);
        }
        self.last_render_ms = t0.elapsed().as_secs_f32() * 1000.0;
        true
    }

    pub fn shutdown(&mut self, gl: Option<&glow::Context>) {
        self.core.shutdown(gl);
    }

    /// FP4.4: the effective `loadfile` per-file `start=` position for this load — the
    /// caller records it so the post-load restore logic can recognize a stream that was
    /// already opened at the restore target ([`crate::mpv::state::restore_seek_skippable`]).
    /// Mirrors the validity filter of [`Self::loadfile_args_with_vid`].
    pub fn effective_start_pos(start_pos: Option<f64>) -> Option<f64> {
        start_pos.filter(|p| p.is_finite() && *p > 0.0)
    }

    /// Builds the NULL-terminated `mpv_command` argv for `loadfile`.
    ///
    /// WIN-FP4.1-002: since mpv 0.38.0 the third argument is the playlist insertion
    /// index (used only by `insert-at`), so per-file options must be passed as the
    /// **fourth** argument with `-1` as a placeholder index:
    /// `loadfile <url> <flags> <index> <options>`. The pinned DLL (mpv 0.42) rejected the
    /// FP4.1 form that passed `start=<pos>` in the index slot with `-4` (invalid
    /// parameter). <https://mpv.io/manual/stable/#command-interface-loadfile>
    /// The returned `CString` (when present) owns the comma-separated per-file option string
    /// that the argv points into and must outlive the `mpv_command` call.
    fn loadfile_args_with_vid(
        url: &CStr,
        start_pos: Option<f64>,
        vid: Option<&str>,
    ) -> ([*const c_char; 6], Option<CString>) {
        let mut parts = String::new();
        if let Some(p) = start_pos.filter(|p| p.is_finite() && *p > 0.0) {
            use std::fmt::Write;
            let _ = write!(parts, "start={p:.3}");
        }
        if let Some(v) = vid {
            if !parts.is_empty() {
                parts.push(',');
            }
            parts.push_str("vid=");
            parts.push_str(v);
        }
        let opts =
            (!parts.is_empty()).then(|| CString::new(parts).expect("loadfile options have no NUL"));
        // SAFETY: `url` is a valid NUL-terminated C string outliving the returned argv.
        let args = match opts {
            Some(ref o) => [
                c"loadfile".as_ptr(),
                url.as_ptr(),
                c"replace".as_ptr(),
                c"-1".as_ptr(),
                o.as_ptr(),
                null(),
            ],
            None => [
                c"loadfile".as_ptr(),
                url.as_ptr(),
                c"replace".as_ptr(),
                null(),
                null(),
                null(),
            ],
        };
        (args, opts)
    }
}

/// # Safety
/// `root` must point to a valid `MpvNode` returned by `mpv_get_property`.
unsafe fn parse_seekable_ranges(root: &MpvNode) -> Vec<BufferedRange> {
    if root.format != MPV_FORMAT_NODE_MAP {
        return Vec::new();
    }
    let map = unsafe { root.u.list };
    if map.is_null() {
        return Vec::new();
    }
    let map_ref = unsafe { &*map };
    if map_ref.num <= 0 || map_ref.values.is_null() || map_ref.keys.is_null() {
        return Vec::new();
    }
    let mut arr_node: Option<&MpvNode> = None;
    for i in 0..map_ref.num as usize {
        let kptr = unsafe { *map_ref.keys.add(i) };
        if !kptr.is_null() && unsafe { CStr::from_ptr(kptr) }.to_bytes() == b"seekable-ranges" {
            arr_node = Some(unsafe { &*map_ref.values.add(i) });
            break;
        }
    }
    let Some(arr) = arr_node.filter(|n| n.format == MPV_FORMAT_NODE_ARRAY) else {
        return Vec::new();
    };
    let alist = unsafe { arr.u.list };
    if alist.is_null() {
        return Vec::new();
    }
    let alist_ref = unsafe { &*alist };
    if alist_ref.num <= 0 || alist_ref.values.is_null() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity((alist_ref.num as usize).min(16));
    for i in 0..alist_ref.num as usize {
        let entry = unsafe { &*alist_ref.values.add(i) };
        if entry.format != MPV_FORMAT_NODE_MAP {
            continue;
        }
        let emap = unsafe { entry.u.list };
        if emap.is_null() {
            continue;
        }
        let emap_ref = unsafe { &*emap };
        if emap_ref.num <= 0 || emap_ref.values.is_null() || emap_ref.keys.is_null() {
            continue;
        }
        let (mut start, mut end) = (None, None);
        for j in 0..emap_ref.num as usize {
            let kptr = unsafe { *emap_ref.keys.add(j) };
            let v = unsafe { &*emap_ref.values.add(j) };
            if kptr.is_null() || v.format != MPV_FORMAT_DOUBLE {
                continue;
            }
            let key = unsafe { CStr::from_ptr(kptr) }.to_bytes();
            let val = unsafe { v.u.double_ };
            if val.is_finite() {
                if key == b"start" {
                    start = Some(val);
                } else if key == b"end" {
                    end = Some(val);
                }
            }
        }
        if let (Some(s), Some(e)) = (start, end)
            && e > s
        {
            out.push(BufferedRange { start: s, end: e });
        }
    }
    out
}

#[cfg(test)]
mod loadfile_tests {
    use super::*;

    fn argv(url: &CStr, start_pos: Option<f64>, vid: Option<&str>) -> Vec<String> {
        let (args, _opts) = MpvPlayer::loadfile_args_with_vid(url, start_pos, vid);
        args.iter()
            // Stop at the NULL terminator; the unused trailing slots are also NULL.
            .take_while(|p| !p.is_null())
            .map(|p| unsafe { CStr::from_ptr(*p) }.to_string_lossy().into_owned())
            .collect()
    }

    fn url() -> CString {
        CString::new("ytchunk://1/video").unwrap()
    }

    /// Regression for WIN-FP4.1-002: the exact tested command form returned
    /// `mpv loadfile: invalid parameter` (-4) on the pinned mpv 0.42 DLL because
    /// `start=` occupied the insertion-index slot.
    #[test]
    fn loadfile_with_start_passes_index_placeholder_then_options() {
        assert_eq!(
            argv(&url(), Some(35.0), None),
            [
                "loadfile",
                "ytchunk://1/video",
                "replace",
                "-1",
                "start=35.000"
            ]
        );
    }

    #[test]
    fn loadfile_without_start_keeps_legacy_three_argument_form() {
        assert_eq!(
            argv(&url(), None, None),
            ["loadfile", "ytchunk://1/video", "replace"]
        );
        assert_eq!(
            argv(&url(), Some(0.0), None),
            ["loadfile", "ytchunk://1/video", "replace"]
        );
        assert_eq!(
            argv(&url(), Some(f64::NAN), None),
            ["loadfile", "ytchunk://1/video", "replace"]
        );
        assert_eq!(
            argv(&url(), Some(f64::INFINITY), None),
            ["loadfile", "ytchunk://1/video", "replace"]
        );
        assert_eq!(
            argv(&url(), Some(-3.0), None),
            ["loadfile", "ytchunk://1/video", "replace"]
        );
    }

    #[test]
    fn loadfile_start_value_is_a_bounded_decimal() {
        assert_eq!(
            argv(&url(), Some(96.1234), None),
            [
                "loadfile",
                "ytchunk://1/video",
                "replace",
                "-1",
                "start=96.123"
            ]
        );
    }

    #[test]
    fn loadfile_vid_option_combines_with_start_for_mode_switches() {
        assert_eq!(
            argv(&url(), Some(42.5), Some("no")),
            [
                "loadfile",
                "ytchunk://1/video",
                "replace",
                "-1",
                "start=42.500,vid=no"
            ]
        );
        assert_eq!(
            argv(&url(), Some(42.5), Some("auto")),
            [
                "loadfile",
                "ytchunk://1/video",
                "replace",
                "-1",
                "start=42.500,vid=auto"
            ]
        );
        assert_eq!(
            argv(&url(), None, Some("auto")),
            ["loadfile", "ytchunk://1/video", "replace", "-1", "vid=auto"]
        );
    }
}
