use std::ffi::{CStr, c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::glow::{self, HasContext};

use crate::mpv::ffi::MpvOpenglFbo;

pub(crate) type ProcAddrBox = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

pub(crate) struct UpdateState {
    egui_ctx: egui::Context,
    pending: Arc<AtomicBool>,
    render_active: Arc<AtomicBool>,
}

/// C-ABI OpenGL symbol lookup trampoline passed to `mpv_render_context_create`.
///
/// # Safety
/// - `ctx` must be null or a valid pointer produced by `GlVideoSurface::proc_ctx_ptr()` whose
///   owning `GlVideoSurface` has not yet been `destroy`ed.
/// - `name`, if non-null, must point to a valid NUL-terminated C string for the call duration.
pub(crate) unsafe extern "C" fn gl_get_proc_address(
    ctx: *mut c_void,
    name: *const c_char,
) -> *const c_void {
    if ctx.is_null() || name.is_null() {
        return null();
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `ctx` is an immutable `ProcAddrBox` kept alive until after `mpv_render_context_free`.
        let loader = unsafe { &*(ctx as *const ProcAddrBox) };
        // SAFETY: Non-null C string provided by libmpv for the duration of the lookup.
        let cname = unsafe { CStr::from_ptr(name) };
        loader(cname)
    }))
    .unwrap_or(null())
}

/// C-ABI render wake callback invoked from `libmpv` internal threads when a new frame is ready.
///
/// # Safety
/// - `ctx` must be null or a valid pointer produced by `GlVideoSurface::update_ctx_ptr()`, kept
///   alive until after `mpv_render_context_set_update_callback(..., None, null)` and
///   `mpv_render_context_free`.
pub(crate) unsafe extern "C" fn on_mpv_render_update(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `ctx` points to an immutable `UpdateState` (`AtomicBool` + thread-safe `egui::Context`)
        // valid until after the callback is cleared and render context freed.
        let state = unsafe { &*(ctx as *const UpdateState) };
        state.pending.store(true, Ordering::Release);
        if state.render_active.load(Ordering::Acquire) {
            state.egui_ctx.request_repaint();
        }
    }));
}

struct GpuTimer {
    queries: [[glow::Query; 2]; 3],
    pending: [bool; 3],
    active_slot: Option<usize>,
    next_slot: usize,
    last_ms: Option<f32>,
}

impl GpuTimer {
    fn new(gl: &glow::Context) -> Option<Self> {
        let ver = gl.version();
        let supported = ver.major > 3
            || (ver.major == 3 && ver.minor >= 3)
            || gl.supported_extensions().contains("GL_ARB_timer_query");
        if !supported {
            return None;
        }
        // SAFETY: Runs on active Glow >=3.3 / ARB_timer_query context; cleans up partial query
        // allocations if any creation fails. Uses `GL_TIMESTAMP` pairs (not `GL_TIME_ELAPSED`)
        // so it never collides with libplacebo's internal `GL_TIME_ELAPSED` active query slot.
        unsafe {
            let mut allocated = Vec::with_capacity(6);
            for _ in 0..6 {
                match gl.create_query() {
                    Ok(q) => allocated.push(q),
                    Err(_) => {
                        for q in allocated {
                            gl.delete_query(q);
                        }
                        return None;
                    }
                }
            }
            Some(Self {
                queries: [
                    [allocated[0], allocated[1]],
                    [allocated[2], allocated[3]],
                    [allocated[4], allocated[5]],
                ],
                pending: [false; 3],
                active_slot: None,
                next_slot: 0,
                last_ms: None,
            })
        }
    }

    fn begin(&mut self, gl: &glow::Context) {
        for i in 0..3 {
            if self.pending[i] {
                // SAFETY: Non-blocking availability poll on completed timestamp pair avoids GPU stalls.
                unsafe {
                    let end_q = self.queries[i][1];
                    if gl.get_query_parameter_u32(end_q, glow::QUERY_RESULT_AVAILABLE) != 0 {
                        let start_ns =
                            gl.get_query_parameter_u64(self.queries[i][0], glow::QUERY_RESULT);
                        let end_ns = gl.get_query_parameter_u64(end_q, glow::QUERY_RESULT);
                        if end_ns >= start_ns {
                            self.last_ms = Some(((end_ns - start_ns) as f64 / 1_000_000.0) as f32);
                        }
                        self.pending[i] = false;
                    }
                }
            }
        }
        self.active_slot = (0..3)
            .map(|offset| (self.next_slot + offset) % 3)
            .find(|&slot| !self.pending[slot]);
        if let Some(slot) = self.active_slot {
            // SAFETY: Idle timestamp query slot; zero interference with `libplacebo` queries.
            unsafe { gl.query_counter(self.queries[slot][0], glow::TIMESTAMP) };
        }
    }

    fn end(&mut self, gl: &glow::Context) {
        if let Some(slot) = self.active_slot.take() {
            // SAFETY: Paired end timestamp query on active GL context.
            unsafe { gl.query_counter(self.queries[slot][1], glow::TIMESTAMP) };
            self.pending[slot] = true;
            self.next_slot = (slot + 1) % 3;
        }
    }

    unsafe fn destroy(self, gl: &glow::Context) {
        for pair in self.queries {
            for q in pair {
                // SAFETY: Caller guarantees active GL context during surface teardown.
                unsafe { gl.delete_query(q) };
            }
        }
    }
}

pub(crate) struct GlVideoSurface {
    proc_ctx: Option<*mut ProcAddrBox>,
    update_ctx: Option<*mut UpdateState>,
    update_pending: Arc<AtomicBool>,
    render_active: Arc<AtomicBool>,
    fbo: Option<glow::Framebuffer>,
    texture: Option<glow::Texture>,
    gpu_timer: Option<GpuTimer>,
    pub(crate) texture_id: Option<egui::TextureId>,
    fbo_size: [i32; 2],
    pending_resize: Option<([i32; 2], Instant)>,
}

impl GlVideoSurface {
    pub(crate) fn new(
        gl: &glow::Context,
        proc_loader: ProcAddrBox,
        egui_ctx: egui::Context,
    ) -> Result<Self, String> {
        // SAFETY: Runs on the current eframe Glow OpenGL thread during initialization; any early
        // framebuffer failure cleans up `tex` via `delete_texture` before returning.
        let (fbo, texture) = unsafe {
            let tex = gl
                .create_texture()
                .map_err(|e| format!("gl create_texture: {e}"))?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_S,
                glow::CLAMP_TO_EDGE as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_T,
                glow::CLAMP_TO_EDGE as i32,
            );
            let blank = [0u8; 64 * 64 * 4];
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                64,
                64,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&blank)),
            );

            let fbo = match gl.create_framebuffer() {
                Ok(fbo) => fbo,
                Err(e) => {
                    gl.bind_texture(glow::TEXTURE_2D, None);
                    gl.delete_texture(tex);
                    return Err(format!("gl create_framebuffer: {e}"));
                }
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            (fbo, tex)
        };

        let update_pending = Arc::new(AtomicBool::new(true));
        let render_active = Arc::new(AtomicBool::new(true));
        let proc_ctx = Box::into_raw(Box::new(proc_loader));
        let update_ctx = Box::into_raw(Box::new(UpdateState {
            egui_ctx,
            pending: Arc::clone(&update_pending),
            render_active: Arc::clone(&render_active),
        }));

        let gpu_timer = GpuTimer::new(gl);
        Ok(Self {
            proc_ctx: Some(proc_ctx),
            update_ctx: Some(update_ctx),
            update_pending,
            render_active,
            fbo: Some(fbo),
            texture: Some(texture),
            gpu_timer,
            texture_id: None,
            fbo_size: [64, 64],
            pending_resize: None,
        })
    }

    pub(crate) fn proc_ctx_ptr(&self) -> *mut c_void {
        self.proc_ctx.map_or(std::ptr::null_mut(), |p| p.cast())
    }

    pub(crate) fn update_ctx_ptr(&self) -> *mut c_void {
        self.update_ctx.map_or(std::ptr::null_mut(), |p| p.cast())
    }

    pub(crate) fn ensure_texture_id(
        &mut self,
        frame: &mut eframe::Frame,
    ) -> Option<egui::TextureId> {
        if self.texture_id.is_none()
            && let Some(tex) = self.texture
        {
            self.texture_id = Some(frame.register_native_glow_texture(tex));
        }
        self.texture_id
    }

    pub(crate) fn set_render_active(&self, active: bool) {
        self.render_active.store(active, Ordering::Release);
    }

    pub(crate) fn prepare_fbo(
        &mut self,
        gl: &glow::Context,
        size_px: [i32; 2],
    ) -> Option<(MpvOpenglFbo, bool, bool)> {
        let (fbo, tex) = (self.fbo?, self.texture?);
        let req_w = size_px[0].clamp(64, 3840);
        let req_h = size_px[1].clamp(64, 2160);
        let mut resized = false;
        if self.fbo_size != [req_w, req_h] {
            let big_jump = self.fbo_size == [64, 64]
                || (req_w - self.fbo_size[0]).abs() >= 160
                || (req_h - self.fbo_size[1]).abs() >= 160;
            let settled = self.pending_resize.is_some_and(|(sz, t)| {
                sz == [req_w, req_h] && t.elapsed() >= Duration::from_millis(80)
            });
            if big_jump || settled {
                // SAFETY: Runs on the current UI GL thread; reallocates the bound RGBA8 backing store
                // after initial setup, fullscreen jumps, or debounced window-drag settle.
                unsafe {
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA8 as i32,
                        req_w,
                        req_h,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(None),
                    );
                    gl.bind_texture(glow::TEXTURE_2D, None);
                }
                self.fbo_size = [req_w, req_h];
                self.pending_resize = None;
                resized = true;
            } else if self
                .pending_resize
                .is_none_or(|(sz, _)| sz != [req_w, req_h])
            {
                self.pending_resize = Some(([req_w, req_h], Instant::now()));
            }
        } else {
            self.pending_resize = None;
        }
        let need_update = self.update_pending.swap(false, Ordering::AcqRel);
        let target = MpvOpenglFbo {
            fbo: fbo.0.get() as c_int,
            w: self.fbo_size[0],
            h: self.fbo_size[1],
            internal_format: glow::RGBA8 as c_int,
        };
        Some((target, need_update, resized))
    }

    pub(crate) fn begin_gpu_timing(&mut self, gl: &glow::Context) {
        if let Some(t) = &mut self.gpu_timer {
            t.begin(gl);
        }
    }

    pub(crate) fn end_gpu_timing(&mut self, gl: &glow::Context) {
        if let Some(t) = &mut self.gpu_timer {
            t.end(gl);
        }
    }

    pub(crate) fn last_gpu_ms(&self) -> Option<f32> {
        self.gpu_timer.as_ref().and_then(|t| t.last_ms)
    }

    /// Frees the FBO (if `gl` is current) and FFI callback boxes exactly once.
    ///
    /// Note: if `texture` was not yet registered with `eframe` (`texture_id.is_none()`), we also
    /// delete the GL texture; once registered, `eframe` owns `texture`.
    ///
    /// # Safety
    /// Caller MUST ensure `mpv_render_context_set_update_callback(..., None, null)` and
    /// `mpv_render_context_free` have already completed so no background `libmpv` thread retains
    /// `proc_ctx` or `update_ctx`.
    pub(crate) unsafe fn destroy(&mut self, gl: Option<&glow::Context>) {
        // SAFETY: Caller guarantees `libmpv` render context is already freed; `Option::take()`
        // makes cleanup idempotent against both explicit `on_exit` and `Drop`.
        unsafe {
            if let Some(gl) = gl {
                if let Some(timer) = self.gpu_timer.take() {
                    timer.destroy(gl);
                }
                if let Some(fbo) = self.fbo.take() {
                    gl.delete_framebuffer(fbo);
                }
                if self.texture_id.is_none()
                    && let Some(tex) = self.texture.take()
                {
                    gl.delete_texture(tex);
                }
            }
            if let Some(p) = self.update_ctx.take() {
                drop(Box::from_raw(p));
            }
            if let Some(p) = self.proc_ctx.take() {
                drop(Box::from_raw(p));
            }
        }
    }
}
