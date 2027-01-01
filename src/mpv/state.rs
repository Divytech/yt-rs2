use std::time::{Duration, Instant};

use serde::Deserialize;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackPhase {
    #[default]
    Idle,
    Resolving,
    Loading,
    Playing,
    Paused,
    Buffering,
    Seeking,
    SwitchingQuality,
    Recovering,
    Ended,
    Error,
}

impl PlaybackPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Resolving => "Resolving",
            Self::Loading => "Loading",
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Buffering => "Buffering",
            Self::Seeking => "Seeking",
            Self::SwitchingQuality => "Switching quality",
            Self::Recovering => "Recovering",
            Self::Ended => "Ended",
            Self::Error => "Error",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Resolving
                | Self::Loading
                | Self::Playing
                | Self::Buffering
                | Self::Seeking
                | Self::SwitchingQuality
                | Self::Recovering
        )
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ToneMapping {
    #[default]
    Hable,
    Bt2390,
    Mobius,
    Reinhard,
    Clip,
    Auto,
}

impl ToneMapping {
    pub const ALL: [Self; 6] = [
        Self::Hable,
        Self::Bt2390,
        Self::Mobius,
        Self::Reinhard,
        Self::Clip,
        Self::Auto,
    ];

    pub fn as_mpv(self) -> &'static str {
        match self {
            Self::Hable => "hable",
            Self::Bt2390 => "bt.2390",
            Self::Mobius => "mobius",
            Self::Reinhard => "reinhard",
            Self::Clip => "clip",
            Self::Auto => "auto",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Hable => "Hable",
            Self::Bt2390 => "BT.2390",
            Self::Mobius => "Mobius",
            Self::Reinhard => "Reinhard",
            Self::Clip => "Clip",
            Self::Auto => "Auto",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AudioDeviceEntry {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BufferedRange {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone)]
pub struct PlaybackStatus {
    pub phase: PlaybackPhase,
    pub paused: bool,
    pub muted: bool,
    pub volume: f64,
    pub speed: f64,
    pub buffering: bool,
    pub seeking: bool,
    pub seekable: bool,
    pub time_pos: f64,
    pub duration: f64,
    pub buffered_ranges: Vec<BufferedRange>,
    pub cache_secs: f64,
    pub cache_kbps: f64,
    pub drop_frames: i64,
    pub decoder_drops: i64,
    pub avsync_ms: f64,
    pub hwdec_current: String,
    pub hwdec_fallbacks: u32,
    pub video_codec: String,
    pub ao: String,
    pub audio_codec: String,
    pub aid: i64,
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub primaries: String,
    pub gamma: String,
    pub colormatrix: String,
    pub colorlevels: String,
    pub sig_peak: f64,
    pub pixel_format: String,
    pub eof_reached: bool,
}

impl Default for PlaybackStatus {
    fn default() -> Self {
        Self {
            phase: PlaybackPhase::Idle,
            paused: false,
            muted: false,
            volume: 100.0,
            speed: 1.0,
            buffering: false,
            seeking: false,
            seekable: true,
            time_pos: 0.0,
            duration: 0.0,
            buffered_ranges: Vec::new(),
            cache_secs: 0.0,
            cache_kbps: 0.0,
            drop_frames: 0,
            decoder_drops: 0,
            avsync_ms: 0.0,
            hwdec_current: String::new(),
            hwdec_fallbacks: 0,
            video_codec: String::new(),
            ao: String::new(),
            audio_codec: String::new(),
            aid: 0,
            width: 0,
            height: 0,
            fps: 0.0,
            primaries: String::new(),
            gamma: String::new(),
            colormatrix: String::new(),
            colorlevels: String::new(),
            sig_peak: 0.0,
            pixel_format: String::new(),
            eof_reached: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    Eof,
    Stop,
    Quit,
    Error,
    Redirect,
}

#[derive(Debug, Clone)]
pub enum MpvSignal {
    StartFile {
        playlist_entry_id: i64,
        path: String,
    },
    FileLoaded {
        path: String,
    },
    PlaybackRestart,
    EofReached(bool),
    EndFile {
        playlist_entry_id: i64,
        reason: EndReason,
        error_code: i32,
        error_text: String,
    },
    HwdecError(String),
    Shutdown,
}

#[derive(Debug, Clone)]
pub struct PendingRestore {
    pub seek_pos: Option<f64>,
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionOutcome {
    None,
    ApplyRestore,
    EndedEof,
    /// WIN-FP4-LIVE-001: EOF was observed while the loaded stream is an *active live*
    /// broadcast. Live EOF is a temporary interruption (live-edge stall, HLS playlist gap,
    /// brief network drop) until fresh stream information proves the broadcast ended, so the
    /// supervisor must recover the same stream instead of completing (autoplay/Ended).
    LiveEof,
    RecoverableError(String),
    FatalError(String),
}

/// Deterministic playback state coordinator keeping user intent separate from transient
/// buffering/seeking/switching states and ignoring stale libmpv events from superseded loads.
#[derive(Debug, Default)]
pub struct PlaybackState {
    pub phase: PlaybackPhase,
    pub expected_uri: Option<String>,
    pub active_entry_id: Option<i64>,
    pub file_loaded: bool,
    pub stream_epoch: u64,
    /// WIN-FP4-LIVE-001: the loaded stream is an active live broadcast (set by the app from
    /// `PlayerStreams.is_active_live` on every load). While set, EOF signals are reported as
    /// [`TransitionOutcome::LiveEof`] instead of completion — the caller runs bounded
    /// same-stream recovery with fresh information and decides completion from the fresh
    /// `is_active_live`, never from the EOF alone.
    pub live_stream: bool,
    pub user_paused: bool,
    pub switching_quality: bool,
    pub recovering: bool,
    pub recovery_attempts: u32,
    pub recovery_due: Option<Instant>,
    pub recovery_pos: Option<f64>,
    pub recovery_in_flight: bool,
    pub hwdec_fallbacks: u32,
    pub restore: Option<PendingRestore>,
    pub pending_seek: Option<PendingSeek>,
}

pub const MAX_RECOVERIES: u32 = 3;

/// WIN-FP1-001: the pending user seek that must survive recoverable connection failures. When the
/// CDN refuses connections, `libmpv`'s demuxer read fails, the in-flight seek is dropped, and
/// playback continues at the stale cached position; this tracker re-issues the latest target
/// until playback reaches it or the bounded re-issue budget is exhausted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PendingSeek {
    /// Requested absolute position in seconds (always >= 0).
    pub target: f64,
    /// Playback position when the seek was issued (enables direction-aware validation).
    pub origin: f64,
    /// `true` for `absolute+exact` seeks; keyframe/relative seeks land up to a GOP early and use
    /// a wider reached-tolerance.
    pub exact: bool,
    /// Re-issues performed so far (bounded by [`MAX_SEEK_REISSUES`]).
    pub reissues: u32,
}

/// Bounded re-issue budget. The backoff schedule below spans ~22 s, comfortably covering the
/// observed 13 s outage while remaining cancellable (any newer seek, stop, or load replaces it).
pub const MAX_SEEK_REISSUES: u32 = 10;

/// Brief hold before confirming a seek on `libmpv` so tentative `time-pos` jumps that fail inside
/// `ytchunk` retries cannot prematurely clear the pending target.
pub const SEEK_SETTLE_HOLD: Duration = Duration::from_millis(600);

/// WIN-FP1-005: end-of-file zone in which a pending seek target is considered satisfied by
/// genuinely reaching the end. Aligned with `seek_reached`'s EOF-overshoot boundary
/// (`duration - 1.5`): a seek landing this close to the end cannot pass the settle hold
/// before `eof-reached` latches, so completion settles the target instead of treating it
/// as evidence that the stream was interrupted before reaching the user's target.
pub const EOF_SEEK_TAIL_SECS: f64 = 1.5;

/// Backoff before re-issuing a lost seek, indexed by the re-issue count so far.
const SEEK_RETRY_BACKOFF_MS: [u64; 10] = [350, 700, 1400, 2800, 2800, 2800, 2800, 2800, 2800, 2800];

/// FP4.3: bound on how long the supervisor keeps waiting while `libmpv` reports an in-flight
/// seek (`seeking` = true) before treating the seek as stalled and re-issuing the latest
/// target under the same bounded budget. Healthy seeks — including slow 4K keyframe fetches
/// on poor connectivity — complete well inside this window, while the observed rapid-seek
/// freeze held `seeking` for 19.6 s+ with the clock already at the target and no frames
/// decoding (Windows FP4.1-corrective case 4b; user manual round 2026-12-20, ~4/10 attempts).
/// Re-issuing the same target is exactly the manual remedy users applied to unstick the
/// freeze ("another seek"), and mpv coalesces it with the in-flight seek to the same target
/// without restarting a covering range fetch, so alive seeks are not disturbed.
pub const SEEK_IN_FLIGHT_STALL: Duration = Duration::from_secs(8);

/// Direction-aware seek confirmation: rejects EOF overshoot (e.g. jump to video duration during
/// read error) and unexecuted backward seeks still at `origin`, while allowing moderate forward
/// playback advancement past the target after stalled-connection recovery.
pub fn seek_reached(p: &PendingSeek, time_pos: f64, duration: f64, eof_reached: bool) -> bool {
    if !time_pos.is_finite() || eof_reached {
        return false;
    }
    let early_tol = if p.exact { 2.0 } else { 12.0 };
    if duration > 0.0 && p.target + 5.0 < duration && time_pos >= duration - 1.5 {
        return false;
    }
    if p.target + 1.0 < p.origin {
        let upper_tol = ((p.origin - p.target) * 0.5).clamp(2.0, 15.0);
        time_pos >= p.target - early_tol && time_pos <= p.target + upper_tol
    } else {
        time_pos >= p.target - early_tol && time_pos <= p.target + 30.0
    }
}

/// Supervisor decision for a pending seek given `libmpv`'s observed state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeekDecision {
    /// `libmpv` is still working on the seek or the backoff has not elapsed: keep waiting.
    Hold,
    /// Playback reached the target: clear the pending seek.
    Reached,
    /// The seek was lost and `libmpv` is idle: re-issue it now.
    Retry,
    /// Bounded budget exhausted: drop the pending seek.
    Abandon,
}

/// Pure supervisor decision for a pending seek. `since_attempt` is the time elapsed since the
/// seek was last issued or re-issued.
pub fn evaluate_seek(
    p: &PendingSeek,
    seeking: bool,
    eof_reached: bool,
    time_pos: f64,
    duration: f64,
    since_attempt: Duration,
) -> SeekDecision {
    if eof_reached {
        return SeekDecision::Hold;
    }
    if seeking {
        // FP4.3: `seeking` alone is no longer an unbounded hold — a seek stuck in flight past
        // `SEEK_IN_FLIGHT_STALL` is re-issued under the same bounded budget. A seek whose
        // position already reports the target while `seeking` stays latched (no
        // PLAYBACK_RESTART, no decoded frames) is the observed freeze, not a completed seek,
        // so the stalled path never confirms `Reached`.
        if since_attempt < SEEK_IN_FLIGHT_STALL {
            return SeekDecision::Hold;
        }
        if p.reissues >= MAX_SEEK_REISSUES {
            return SeekDecision::Abandon;
        }
        return SeekDecision::Retry;
    }
    if seek_reached(p, time_pos, duration, eof_reached) {
        if since_attempt < SEEK_SETTLE_HOLD {
            return SeekDecision::Hold;
        }
        return SeekDecision::Reached;
    }
    if p.reissues >= MAX_SEEK_REISSUES {
        return SeekDecision::Abandon;
    }
    let backoff = Duration::from_millis(
        SEEK_RETRY_BACKOFF_MS[(p.reissues as usize).min(SEEK_RETRY_BACKOFF_MS.len() - 1)],
    );
    if since_attempt >= backoff {
        SeekDecision::Retry
    } else {
        SeekDecision::Hold
    }
}

/// FP4.4: same-position tolerance for [`restore_seek_skippable`] — a restore target this
/// close to the position the stream was opened at is served by the `loadfile` `start=`
/// option itself, so a confirm seek would only re-run mpv's seek machinery.
pub const RESTORE_SKIP_EPSILON_SECS: f64 = 0.5;

/// FP4.4 (quality-switch interruption): decide whether the post-`FileLoaded` restore seek
/// is redundant because the replacement stream was already opened at the restore target via
/// the per-file `loadfile` `start=<pos>` option ([`crate::mpv::player`] `load`). While a
/// load opened at the target plays its first decoded frame at that position, re-issuing the
/// exact restore seek forces a demuxer flush plus a keyframe/exact seek and a full
/// `SEEK` -> `PLAYBACK_RESTART` cycle, which keeps the presentation hold and the
/// `SwitchingQuality` phase armed for a second restart. Skipped loads instead arm the
/// WIN-FP1-001 pending-seek tracker without a command; the first restart at the target
/// satisfies it, and a failure mid-load still recovers to the recorded target.
pub fn restore_seek_skippable(loaded_start: Option<f64>, target: f64) -> bool {
    loaded_start.is_some_and(|opened| {
        opened.is_finite()
            && target.is_finite()
            && (opened - target).abs() <= RESTORE_SKIP_EPSILON_SECS
    })
}

/// WIN-FP1-001 restore policy: a recovery reload must not drag playback back to the stale
/// position captured when the failure was scheduled; the pending-seek target (latest user
/// intent) wins over the older recovery position, then the current position.
pub fn recovery_restore_position(
    pending_seek: Option<f64>,
    recovery_pos: Option<f64>,
    current_pos: f64,
) -> Option<f64> {
    pending_seek
        .or(recovery_pos)
        .or((current_pos.is_finite() && current_pos > 0.5).then_some(current_pos))
}

/// D4D Task A: how far the "last observed in-file position" may sit from the end and still be
/// trusted as the real playback position when the current sample sits in the EOF tail zone.
/// Aligned with the premature-EOF rule in `PlaybackState::on_signal`
/// (`st.time_pos < st.duration - 5.0`): a last sample within this gap of the end is
/// indistinguishable from genuine near-end playback, so the current sample is kept.
pub const RECOVERY_EOF_GAP_SECS: f64 = 5.0;

/// D4D Task A: sanitize a possibly contaminated mpv position sample before it is captured as
/// a recovery restore position. A stream read error (the HTTP 403 family) can make libmpv
/// latch `eof-reached` and jump `time-pos` to the file end — the documented "jump to video
/// duration during read error" that `seek_reached` already guards the pending seek against.
/// When the current sample sits in the EOF tail zone while the last position observed before
/// the latch was far from the end, the sample is that overshoot, not where playback actually
/// was (the `?t=120` recovery on `M7lc1UVf-VE` landing at the 1343.6 s end); the recovery must
/// restore the last observed in-file position instead. Genuine near-end samples (the last
/// observation is also close to the end) and missing history are returned unchanged so
/// legitimate near-end playback and seeking keep working.
pub fn sanitize_recovery_position(current_pos: f64, duration: f64, last_sane: Option<f64>) -> f64 {
    if duration > 0.0
        && current_pos.is_finite()
        && current_pos >= duration - EOF_SEEK_TAIL_SECS
        && let Some(sane) = last_sane
            .filter(|p| p.is_finite() && *p >= 0.0 && *p < duration - RECOVERY_EOF_GAP_SECS)
    {
        return sane;
    }
    current_pos
}

/// FP4.3: timeline values `MpvPlayer::load` should keep while a reload is in flight so the
/// seek bar does not reset during buffering, recovery or quality switching. A same-video
/// reload (`retain_frame`) holds the intended position — the restore/seek target
/// when one is known (mpv opens the file at `start=<pos>`, so that is where playback will
/// resume), otherwise the last observed position — and the last known duration. Any other
/// load is a different file and resets the timeline to zero exactly as before.
pub fn reload_timeline(
    start_pos: Option<f64>,
    retain_frame: bool,
    prev_pos: f64,
    prev_dur: f64,
) -> (f64, f64) {
    if retain_frame {
        (
            start_pos
                .filter(|p| p.is_finite() && *p >= 0.0)
                .unwrap_or(prev_pos),
            prev_dur,
        )
    } else {
        (0.0, 0.0)
    }
}

/// FP4.3: `time-pos`/`duration` observed-property policy. `libmpv` emits property changes
/// with no payload (the property is unavailable) while a file is reloading or transiently
/// unset; "unavailable" must preserve the last known timeline value instead of resetting it
/// to 0 (the seek-bar reset observed during buffering and recovery reloads). A genuine
/// payload (finite and non-negative) always applies.
pub fn observed_timeline_value(prev: f64, update: Option<f64>) -> f64 {
    update
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(prev)
}

/// FP4.1 (stale/premature frame presentation): decide whether the presentation hold armed by
/// `MpvPlayer::load` may release so the frame at the intended position can be rendered into
/// the shared GL FBO. While the hold is armed, rendering is skipped, so the FBO retains the
/// last valid frame (recovery/seek) or the loading presentation stays untouched (video
/// switch) instead of flashing the newly loaded file's start frame before the restore or
/// resume seek has landed. Release requires `libmpv` to be initialized at a position
/// consistent with the latest intent: a playback restart (or genuine end-of-file) must have
/// been observed, no seek may be in flight, and any pending seek target must be confirmed
/// reached — or genuinely settled at the end (WIN-FP1-005 tail semantics) so completion
/// still presents the final frame. The caller enforces a bounded safety timeout.
pub fn presentation_hold_released(
    saw_restart: bool,
    seeking: bool,
    eof_reached: bool,
    time_pos: f64,
    duration: f64,
    pending: Option<&PendingSeek>,
) -> bool {
    if !saw_restart && !eof_reached {
        // Playback is not initialized at the intended position yet.
        return false;
    }
    if seeking {
        // A seek is converging; the retained frame stays until it lands.
        return false;
    }
    let Some(p) = pending else {
        // No target pending: the frame at the initialized position is the correct one.
        return true;
    };
    seek_reached(p, time_pos, duration, eof_reached)
        || (eof_reached
            && duration > 0.0
            && time_pos >= duration - EOF_SEEK_TAIL_SECS
            && p.target >= duration - EOF_SEEK_TAIL_SECS)
}

impl PlaybackState {
    pub fn begin_resolving(&mut self) {
        self.expected_uri = None;
        self.active_entry_id = None;
        self.file_loaded = false;
        self.live_stream = false;
        self.user_paused = false;
        self.switching_quality = false;
        self.clear_recovery();
        self.restore = None;
        self.pending_seek = None;
        self.phase = PlaybackPhase::Resolving;
    }

    pub fn mark_stop(&mut self) {
        self.expected_uri = None;
        self.active_entry_id = None;
        self.file_loaded = false;
        self.live_stream = false;
        self.user_paused = false;
        self.switching_quality = false;
        self.clear_recovery();
        self.restore = None;
        self.pending_seek = None;
        self.phase = PlaybackPhase::Idle;
    }

    pub fn clear_recovery(&mut self) {
        self.recovering = false;
        self.recovery_attempts = 0;
        self.recovery_due = None;
        self.recovery_pos = None;
        self.recovery_in_flight = false;
    }

    pub fn begin_recovery(&mut self, current_pos: f64) -> Option<Duration> {
        if self.recovery_attempts >= MAX_RECOVERIES {
            self.mark_error();
            return None;
        }
        let delay = match self.recovery_attempts {
            0 => Duration::from_millis(400),
            1 => Duration::from_millis(1200),
            _ => Duration::from_millis(3000),
        };
        self.recovery_attempts += 1;
        self.recovering = true;
        self.recovery_in_flight = false;
        self.recovery_pos = (current_pos.is_finite() && current_pos > 0.5).then_some(current_pos);
        self.recovery_due = Some(Instant::now() + delay);
        self.phase = PlaybackPhase::Recovering;
        Some(delay)
    }

    pub fn begin_load(
        &mut self,
        uri: String,
        stream_epoch: u64,
        restore: PendingRestore,
        is_quality_switch: bool,
        is_recovery: bool,
    ) {
        self.expected_uri = Some(uri);
        self.active_entry_id = None;
        self.file_loaded = false;
        self.stream_epoch = stream_epoch;
        self.user_paused = restore.paused;
        self.switching_quality = is_quality_switch;
        self.recovering = is_recovery;
        self.recovery_due = None;
        self.recovery_in_flight = false;
        self.restore = Some(restore);
        if !is_quality_switch && !is_recovery {
            self.pending_seek = None;
        }
        self.phase = if is_recovery {
            PlaybackPhase::Recovering
        } else if is_quality_switch {
            PlaybackPhase::SwitchingQuality
        } else {
            PlaybackPhase::Loading
        };
    }

    pub fn note_seek_requested(&mut self, target: f64, origin: f64, exact: bool) {
        if !target.is_finite() {
            return;
        }
        let clamped = target.max(0.0);
        let safe_origin = if origin.is_finite() && origin >= 0.0 {
            origin
        } else {
            clamped
        };
        self.pending_seek = Some(PendingSeek {
            target: clamped,
            origin: safe_origin,
            exact,
            reissues: 0,
        });
        if let Some(restore) = &mut self.restore {
            restore.seek_pos = Some(clamped);
        }
        if self.file_loaded && !self.recovering && !self.switching_quality {
            self.phase = PlaybackPhase::Seeking;
        }
    }

    pub fn has_unsettled_seek(&self) -> bool {
        self.pending_seek.is_some() || self.restore.as_ref().is_some_and(|r| r.seek_pos.is_some())
    }

    /// WIN-FP1-005: a pending seek (or recovery restore) whose target lies in the file's
    /// final moments is satisfied by genuinely reaching the end: settle it so completion
    /// is classified as `Ended` instead of "stream interrupted before reaching target",
    /// which previously self-sustained a recovery loop (reload -> tail seek -> immediate
    /// EOF -> unsettled again -> ... -> Error). Mid-file targets are preserved for
    /// recovery, and an EOF far from the current position still counts as premature
    /// through the position rule in the callers.
    fn settle_eof_satisfied_seek(&mut self, st: &PlaybackStatus) {
        let at_end = st.duration > 0.0 && st.time_pos >= st.duration - EOF_SEEK_TAIL_SECS;
        if !at_end {
            return;
        }
        let tail = st.duration - EOF_SEEK_TAIL_SECS;
        if self.pending_seek.is_some_and(|p| p.target >= tail) {
            self.pending_seek = None;
        }
        if let Some(restore) = &mut self.restore
            && restore.seek_pos.is_some_and(|pos| pos >= tail)
        {
            restore.seek_pos = None;
        }
    }

    pub fn effective_recovery_pos(&self, current_pos: f64) -> f64 {
        recovery_restore_position(
            self.pending_seek
                .map(|p| p.target)
                .or_else(|| self.restore.as_ref().and_then(|r| r.seek_pos)),
            self.recovery_pos,
            current_pos,
        )
        .unwrap_or(0.0)
    }

    pub fn mark_error(&mut self) {
        self.expected_uri = None;
        self.active_entry_id = None;
        self.file_loaded = false;
        self.live_stream = false;
        self.switching_quality = false;
        self.clear_recovery();
        self.restore = None;
        self.pending_seek = None;
        self.phase = PlaybackPhase::Error;
    }

    pub fn sync_from_mpv(&mut self, st: &PlaybackStatus) {
        if matches!(
            self.phase,
            PlaybackPhase::Idle
                | PlaybackPhase::Resolving
                | PlaybackPhase::Ended
                | PlaybackPhase::Error
        ) {
            return;
        }
        self.phase = if self.recovering {
            PlaybackPhase::Recovering
        } else if self.switching_quality {
            PlaybackPhase::SwitchingQuality
        } else if self.active_entry_id.is_none() || !self.file_loaded {
            PlaybackPhase::Loading
        } else if st.seeking || (self.pending_seek.is_some() && !st.eof_reached) {
            PlaybackPhase::Seeking
        } else if st.buffering && !self.user_paused {
            PlaybackPhase::Buffering
        } else if self.user_paused || st.paused {
            PlaybackPhase::Paused
        } else {
            PlaybackPhase::Playing
        };
    }

    pub fn on_signal(&mut self, sig: &MpvSignal, st: &PlaybackStatus) -> TransitionOutcome {
        match sig {
            MpvSignal::StartFile {
                playlist_entry_id,
                path,
            } => {
                if self.expected_uri.as_deref() == Some(path.as_str()) {
                    self.active_entry_id = Some(*playlist_entry_id);
                    if !self.switching_quality && !self.recovering {
                        self.phase = PlaybackPhase::Loading;
                    }
                }
                TransitionOutcome::None
            }
            MpvSignal::FileLoaded { path } => {
                if self.expected_uri.as_deref() != Some(path.as_str())
                    || self.active_entry_id.is_none()
                {
                    return TransitionOutcome::None;
                }
                self.file_loaded = true;
                if self.restore.is_some() {
                    return TransitionOutcome::ApplyRestore;
                }
                self.sync_from_mpv(st);
                TransitionOutcome::None
            }
            MpvSignal::PlaybackRestart => {
                if self.active_entry_id.is_some() {
                    self.file_loaded = true;
                    if let Some(p) = self.pending_seek
                        && !st.seeking
                        && seek_reached(&p, st.time_pos, st.duration, st.eof_reached)
                    {
                        self.pending_seek = None;
                    }
                    if !st.eof_reached && self.pending_seek.is_none() {
                        self.switching_quality = false;
                        self.clear_recovery();
                    }
                    self.sync_from_mpv(st);
                }
                TransitionOutcome::None
            }
            MpvSignal::EofReached(reached) => {
                if !reached || self.active_entry_id.is_none() || !self.file_loaded {
                    return TransitionOutcome::None;
                }
                // WIN-FP4-LIVE-001: an active live broadcast never completes on its own EOF —
                // the demuxer reached the resolve-time/live edge, which is a temporary
                // interruption until fresh stream information proves the broadcast ended.
                // This is not an event suppression: the signal is fully consumed and
                // reported as `LiveEof` so the supervisor runs bounded same-stream recovery.
                if self.live_stream {
                    return TransitionOutcome::LiveEof;
                }
                self.settle_eof_satisfied_seek(st);
                let premature = self.has_unsettled_seek()
                    || (st.duration > 5.0 && st.time_pos < st.duration - 5.0);
                if premature {
                    return TransitionOutcome::RecoverableError(
                        "stream interrupted before reaching target".to_owned(),
                    );
                }
                self.switching_quality = false;
                self.recovering = false;
                self.phase = PlaybackPhase::Ended;
                TransitionOutcome::EndedEof
            }
            MpvSignal::EndFile {
                playlist_entry_id,
                reason,
                error_code,
                error_text,
            } => {
                if self.active_entry_id != Some(*playlist_entry_id) {
                    return TransitionOutcome::None;
                }
                self.active_entry_id = None;
                self.file_loaded = false;
                match reason {
                    EndReason::Stop | EndReason::Quit | EndReason::Redirect => {
                        TransitionOutcome::None
                    }
                    EndReason::Eof => {
                        // WIN-FP4-LIVE-001: same live rule as `EofReached` — an unloaded live
                        // file (demuxer gave up, keep-open off, or the file ended while the
                        // next load is pending) is an interruption, not a completion.
                        if self.live_stream {
                            return TransitionOutcome::LiveEof;
                        }
                        self.settle_eof_satisfied_seek(st);
                        if self.has_unsettled_seek()
                            || (st.duration > 5.0 && st.time_pos < st.duration - 5.0)
                        {
                            return TransitionOutcome::RecoverableError(
                                "stream ended prematurely during playback".to_owned(),
                            );
                        }
                        self.switching_quality = false;
                        self.recovering = false;
                        self.phase = PlaybackPhase::Ended;
                        TransitionOutcome::EndedEof
                    }
                    EndReason::Error => {
                        let msg = if error_text.is_empty() {
                            format!("playback failed (code {error_code})")
                        } else {
                            error_text.clone()
                        };
                        TransitionOutcome::RecoverableError(msg)
                    }
                }
            }
            MpvSignal::HwdecError(_) => TransitionOutcome::None,
            MpvSignal::Shutdown => {
                self.mark_error();
                TransitionOutcome::FatalError("mpv playback core shut down".to_owned())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_stale_playlist_entry_end_file_after_video_switch() {
        let mut sm = PlaybackState::default();
        sm.begin_load(
            "ytchunk://1".into(),
            1,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        sm.on_signal(
            &MpvSignal::StartFile {
                playlist_entry_id: 10,
                path: "ytchunk://1".into(),
            },
            &PlaybackStatus::default(),
        );
        assert_eq!(sm.active_entry_id, Some(10));

        // Switch immediately to ytchunk://3 -> stale end-file on 10 must be ignored.
        sm.begin_load(
            "ytchunk://3".into(),
            2,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        assert_eq!(sm.phase, PlaybackPhase::Loading);

        let out = sm.on_signal(
            &MpvSignal::EndFile {
                playlist_entry_id: 10,
                reason: EndReason::Error,
                error_code: -13,
                error_text: "old error".into(),
            },
            &PlaybackStatus::default(),
        );
        assert_eq!(out, TransitionOutcome::None);
        assert_eq!(sm.phase, PlaybackPhase::Loading);

        sm.on_signal(
            &MpvSignal::StartFile {
                playlist_entry_id: 11,
                path: "ytchunk://3".into(),
            },
            &PlaybackStatus::default(),
        );
        let out2 = sm.on_signal(
            &MpvSignal::FileLoaded {
                path: "ytchunk://3".into(),
            },
            &PlaybackStatus::default(),
        );
        assert_eq!(out2, TransitionOutcome::ApplyRestore);
    }

    #[test]
    fn preserves_quality_switch_and_user_pause_intent() {
        let mut sm = PlaybackState::default();
        sm.begin_load(
            "ytchunk://5".into(),
            3,
            PendingRestore {
                seek_pos: Some(42.5),
                paused: true,
            },
            true,
            false,
        );
        assert_eq!(sm.phase, PlaybackPhase::SwitchingQuality);
        assert!(sm.user_paused);

        let st = PlaybackStatus {
            paused: true,
            buffering: true,
            ..Default::default()
        };
        sm.sync_from_mpv(&st);
        assert_eq!(sm.phase, PlaybackPhase::SwitchingQuality);

        sm.on_signal(
            &MpvSignal::StartFile {
                playlist_entry_id: 22,
                path: "ytchunk://5".into(),
            },
            &st,
        );
        sm.on_signal(&MpvSignal::PlaybackRestart, &st);
        assert!(!sm.switching_quality);
        assert_eq!(sm.phase, PlaybackPhase::Paused);

        // Fresh load stays in Loading on StartFile until FileLoaded/PlaybackRestart arrives.
        sm.begin_load(
            "ytchunk://6".into(),
            4,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        sm.on_signal(
            &MpvSignal::StartFile {
                playlist_entry_id: 23,
                path: "ytchunk://6".into(),
            },
            &PlaybackStatus::default(),
        );
        sm.sync_from_mpv(&PlaybackStatus::default());
        assert_eq!(sm.phase, PlaybackPhase::Loading);
        let out = sm.on_signal(
            &MpvSignal::FileLoaded {
                path: "ytchunk://6".into(),
            },
            &PlaybackStatus::default(),
        );
        assert_eq!(out, TransitionOutcome::ApplyRestore);
        sm.on_signal(&MpvSignal::PlaybackRestart, &PlaybackStatus::default());
        assert_eq!(sm.phase, PlaybackPhase::Playing);
    }

    #[test]
    fn bounded_recovery_stops_after_max_attempts_and_resets_on_restart() {
        let mut sm = PlaybackState::default();
        assert_eq!(sm.begin_recovery(12.5), Some(Duration::from_millis(400)));
        assert_eq!(sm.phase, PlaybackPhase::Recovering);
        assert_eq!(sm.recovery_pos, Some(12.5));
        assert_eq!(sm.begin_recovery(12.5), Some(Duration::from_millis(1200)));
        assert_eq!(sm.begin_recovery(12.5), Some(Duration::from_millis(3000)));
        // 4th attempt exceeds MAX_RECOVERIES -> stops loop cleanly in Error phase.
        assert_eq!(sm.begin_recovery(12.5), None);
        assert_eq!(sm.phase, PlaybackPhase::Error);

        // Fresh load + PlaybackRestart resets attempt budget.
        sm.begin_load(
            "ytchunk://9".into(),
            9,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            true,
        );
        sm.on_signal(
            &MpvSignal::StartFile {
                playlist_entry_id: 30,
                path: "ytchunk://9".into(),
            },
            &PlaybackStatus::default(),
        );
        sm.on_signal(&MpvSignal::PlaybackRestart, &PlaybackStatus::default());
        assert_eq!(sm.recovery_attempts, 0);
        assert_eq!(sm.phase, PlaybackPhase::Playing);
    }

    // WIN-FP1-001: pending-seek supervisor regressions (fast refusal, stalled connection,
    // repeated seeking, bounded budget, stale-recovery ordering).

    #[test]
    fn seek_reached_clears_pending_when_position_lands() {
        let p = PendingSeek {
            target: 440.0,
            origin: 48.0,
            exact: true,
            reissues: 0,
        };
        assert_eq!(
            evaluate_seek(&p, false, false, 440.2, 596.0, Duration::from_secs(5)),
            SeekDecision::Reached
        );
        // Tentative jump inside SEEK_SETTLE_HOLD must wait for stability.
        assert_eq!(
            evaluate_seek(&p, false, false, 440.0, 596.0, Duration::from_millis(200)),
            SeekDecision::Hold
        );
        // Keyframe seeks land up to a GOP early.
        let keyframe = PendingSeek {
            target: 440.0,
            origin: 48.0,
            exact: false,
            reissues: 0,
        };
        assert_eq!(
            evaluate_seek(
                &keyframe,
                false,
                false,
                431.0,
                596.0,
                Duration::from_secs(5)
            ),
            SeekDecision::Reached
        );
    }

    #[test]
    fn stalled_connection_recovery_past_target_is_not_dragged_backwards() {
        // FP1-W08: the stalled variant recovered to 445.05 s for a 440 s target. The supervisor
        // must treat "played past the target" as reached rather than re-seeking backwards.
        let p = PendingSeek {
            target: 440.0,
            origin: 15.0,
            exact: true,
            reissues: 0,
        };
        assert_eq!(
            evaluate_seek(&p, false, false, 445.05, 596.0, Duration::from_secs(2)),
            SeekDecision::Reached
        );
    }

    #[test]
    fn eof_overshoot_and_unexecuted_backward_seek_are_not_marked_reached() {
        // WIN-FP1-005: a 75 s seek jumping to duration 634.57 s on EOF error must never settle.
        let fwd = PendingSeek {
            target: 75.0,
            origin: 2.17,
            exact: true,
            reissues: 0,
        };
        assert!(!seek_reached(&fwd, 634.57, 634.57, false));
        assert!(!seek_reached(&fwd, 75.0, 634.57, true));
        assert_eq!(
            evaluate_seek(&fwd, false, true, 634.57, 634.57, Duration::from_secs(5)),
            SeekDecision::Hold
        );
        assert_eq!(
            evaluate_seek(&fwd, false, false, 634.57, 634.57, Duration::from_secs(5)),
            SeekDecision::Retry
        );

        // Backward seek 300 s -> 75 s still sitting at 300 s must not confirm as reached.
        let bwd = PendingSeek {
            target: 75.0,
            origin: 300.0,
            exact: true,
            reissues: 0,
        };
        assert!(!seek_reached(&bwd, 300.0, 596.0, false));
        assert_eq!(
            evaluate_seek(&bwd, false, false, 300.0, 596.0, Duration::from_secs(5)),
            SeekDecision::Retry
        );
        assert!(seek_reached(&bwd, 75.02, 596.0, false));
        assert!(seek_reached(&bwd, 74.5, 596.0, false));
    }

    #[test]
    fn lost_seek_from_fast_refusal_is_reissued_after_backoff() {
        // FP1-W07: during fast connection refusal mpv dropped the 440 s seek and playback sat at
        // 48.05 s with seeking=false. Once the backoff elapses the seek must be re-issued.
        let p = PendingSeek {
            target: 440.0,
            origin: 48.05,
            exact: true,
            reissues: 0,
        };
        // Backoff not yet elapsed -> keep waiting.
        assert_eq!(
            evaluate_seek(&p, false, false, 48.05, 596.0, Duration::from_millis(100)),
            SeekDecision::Hold
        );
        // First backoff is 350 ms.
        assert_eq!(
            evaluate_seek(&p, false, false, 48.05, 596.0, Duration::from_millis(400)),
            SeekDecision::Retry
        );
        // FP4.3: while mpv is actively seeking, hold only up to the bounded in-flight stall
        // window (previously this held forever — the rapid-seek freeze).
        assert_eq!(
            evaluate_seek(&p, true, false, 48.05, 596.0, Duration::from_secs(2)),
            SeekDecision::Hold
        );
        assert_eq!(
            evaluate_seek(&p, true, false, 48.05, 596.0, Duration::from_secs(10)),
            SeekDecision::Retry
        );
    }

    #[test]
    fn stalled_in_flight_seek_is_reissued_under_the_bounded_budget() {
        // FP4.3 repro (Windows FP4.1-corrective 4b / user manual 2026-12-20): playback buffered
        // at 59 s, a rapid seek to 320 s was followed ~0.4 s later by a seek to 200 s. mpv
        // reported the seek in flight (`seeking` = true) with the clock already at 200 s and no
        // frames decoding for 19.6 s+. The supervisor must re-issue the latest target after the
        // bounded stall window and finally abandon within the existing budget.
        let mut p = PendingSeek {
            target: 200.0,
            origin: 320.0,
            exact: true,
            reissues: 0,
        };
        // Inside the stall window: wait while the seek is converging.
        assert_eq!(
            evaluate_seek(
                &p,
                true,
                false,
                200.0,
                596.0,
                SEEK_IN_FLIGHT_STALL - Duration::from_millis(1)
            ),
            SeekDecision::Hold
        );
        // Past the stall window with the position already at the target: this is the frozen
        // clock symptom, not a completed seek — re-issue instead of confirming Reached.
        assert_eq!(
            evaluate_seek(
                &p,
                true,
                false,
                200.0,
                596.0,
                SEEK_IN_FLIGHT_STALL + Duration::from_millis(1)
            ),
            SeekDecision::Retry
        );
        // Each stall re-issue consumes the shared bounded budget.
        p.reissues = MAX_SEEK_REISSUES;
        assert_eq!(
            evaluate_seek(&p, true, false, 200.0, 596.0, Duration::from_secs(30)),
            SeekDecision::Abandon
        );
    }

    #[test]
    fn eof_hold_semantics_are_unchanged_for_stalled_in_flight_seeks() {
        // WIN-FP1-005 guard: eof-reached still holds unconditionally (the tail-seek settlement
        // runs in the EOF signal handlers, not here), even when the seek is also in flight.
        let p = PendingSeek {
            target: 200.0,
            origin: 59.0,
            exact: true,
            reissues: 0,
        };
        assert_eq!(
            evaluate_seek(&p, true, true, 200.0, 596.0, Duration::from_secs(30)),
            SeekDecision::Hold
        );
        assert_eq!(
            evaluate_seek(&p, false, true, 200.0, 596.0, Duration::from_secs(30)),
            SeekDecision::Hold
        );
    }

    // FP4.3: timeline stability through recovery reloads and unavailable property updates.

    #[test]
    fn recovery_reload_keeps_intended_timeline_instead_of_resetting_to_zero() {
        // Repro (Windows FP4.1-corrective case 6a): during a recovery reload the window
        // retained the last frame but the clock briefly showed 00:00. A recovery reload of
        // the same video must hold the intended position and duration.
        assert_eq!(
            reload_timeline(Some(440.0), true, 440.05, 596.0),
            (440.0, 596.0)
        );
        // Without a known target the last observed position is the intended one.
        assert_eq!(reload_timeline(None, true, 96.4, 635.0), (96.4, 635.0));
        // A pending seek target further from the current position still wins: mpv opens the
        // replacement at start=<target>, so that is where the timeline should sit.
        assert_eq!(
            reload_timeline(Some(200.0), true, 59.0, 596.0),
            (200.0, 596.0)
        );
        // Invalid targets fall back to the last observed position, never below it.
        assert_eq!(
            reload_timeline(Some(f64::NAN), true, 96.4, 635.0),
            (96.4, 635.0)
        );
        assert_eq!(
            reload_timeline(Some(-3.0), true, 96.4, 635.0),
            (96.4, 635.0)
        );
        // A fresh video (or quality switch) still resets the timeline as before.
        assert_eq!(
            reload_timeline(Some(35.0), false, 440.05, 596.0),
            (0.0, 0.0)
        );
        assert_eq!(reload_timeline(None, false, 440.05, 596.0), (0.0, 0.0));
    }

    #[test]
    fn unavailable_timeline_property_updates_preserve_last_known_value() {
        // Repro: during buffering/recovery `libmpv` emits time-pos/duration property changes
        // with no payload while the file reloads; the old `unwrap_or(0.0)` reset the seek bar
        // to 00:00 until the intended timestamp returned. "Unavailable" must keep the last
        // known value.
        assert_eq!(observed_timeline_value(96.4, None), 96.4);
        assert_eq!(observed_timeline_value(635.0, None), 635.0);
        // Non-finite / negative payloads are equally unavailable.
        assert_eq!(observed_timeline_value(96.4, Some(f64::NAN)), 96.4);
        assert_eq!(observed_timeline_value(96.4, Some(-1.0)), 96.4);
        // Genuine payloads always apply, including a legitimate zero duration.
        assert_eq!(observed_timeline_value(96.4, Some(200.2)), 200.2);
        assert_eq!(observed_timeline_value(635.0, Some(0.0)), 0.0);
    }

    #[test]
    fn seek_reissue_budget_is_bounded_and_backoff_grows() {
        // Each re-issue increases the count and the backoff; the budget is capped so recovery
        // cannot loop forever (bounded, cancellable by any newer seek).
        let mut p = PendingSeek {
            target: 440.0,
            origin: 48.05,
            exact: true,
            reissues: 0,
        };
        let mut last_backoff = Duration::ZERO;
        let mut elapsed = Duration::ZERO;
        let mut attempts = 0u32;
        while p.reissues < MAX_SEEK_REISSUES {
            let backoff = Duration::from_millis(350 * (1 << p.reissues.min(3)) as u64);
            elapsed += backoff;
            assert_eq!(
                evaluate_seek(&p, false, false, 48.05, 596.0, elapsed),
                SeekDecision::Retry,
                "attempt {} should retry once backoff elapsed",
                p.reissues
            );
            assert!(backoff >= last_backoff);
            last_backoff = backoff;
            p.reissues += 1;
            attempts += 1;
        }
        assert_eq!(attempts, MAX_SEEK_REISSUES);
        // Budget exhausted -> abandon instead of retrying forever.
        assert_eq!(
            evaluate_seek(&p, false, false, 48.05, 596.0, Duration::from_secs(600)),
            SeekDecision::Abandon
        );
    }

    #[test]
    fn newer_seek_target_supersedes_older_pending_intent() {
        // Repeated seeking during recovery: the latest target wins. A stale 48 s pending seek is
        // replaced by a 440 s request; the old position no longer counts as reached.
        let mut p = PendingSeek {
            target: 48.0,
            origin: 15.0,
            exact: true,
            reissues: 3,
        };
        assert_eq!(
            evaluate_seek(&p, false, false, 48.05, 596.0, Duration::from_secs(30)),
            SeekDecision::Reached
        );
        // A newer 440 s seek replaces it (player re-arms with reissues = 0).
        p = PendingSeek {
            target: 440.0,
            origin: 48.05,
            exact: true,
            reissues: 0,
        };
        assert_eq!(
            evaluate_seek(&p, false, false, 48.05, 596.0, Duration::from_millis(50)),
            SeekDecision::Hold
        );
        assert_eq!(
            evaluate_seek(&p, false, false, 48.05, 596.0, Duration::from_millis(400)),
            SeekDecision::Retry
        );
    }

    #[test]
    fn stale_recovery_position_cannot_override_newer_pending_seek() {
        // The user seeks to 440 s after a recovery was scheduled with recovery_pos 48 s: the
        // reload must restore to 440 s (pending target), not drag playback back to 48 s.
        assert_eq!(
            recovery_restore_position(Some(440.0), Some(48.05), 48.05),
            Some(440.0)
        );
        // No pending seek -> keep the scheduled recovery position.
        assert_eq!(
            recovery_restore_position(None, Some(48.05), 48.05),
            Some(48.05)
        );
        // Neither -> current position when it is meaningful.
        assert_eq!(recovery_restore_position(None, None, 79.48), Some(79.48));
        // Fresh start / near-zero position -> no restore seek at all.
        assert_eq!(recovery_restore_position(None, None, 0.0), None);
        assert_eq!(recovery_restore_position(None, None, f64::NAN), None);
    }

    #[test]
    fn d4d_eof_overshoot_sample_is_replaced_by_last_sane_position() {
        // D4D Task A repro (M7lc1UVf-VE, duration 1343.6 s): the stream read error
        // makes libmpv latch EOF and report time-pos at the file end. The capture
        // must not trust that sample when the last in-file position (120.5 s,
        // right where the `?t=120` open was playing) was far from the end.
        assert_eq!(
            sanitize_recovery_position(1343.6, 1343.6, Some(120.5)),
            120.5
        );
        // Exact duration, slightly past it, and just inside the EOF tail zone all
        // count as the overshoot sample.
        assert_eq!(
            sanitize_recovery_position(1344.0, 1343.6, Some(120.5)),
            120.5
        );
        assert_eq!(
            sanitize_recovery_position(1342.2, 1343.6, Some(120.5)),
            120.5
        );
    }

    #[test]
    fn d4d_genuine_near_end_samples_are_preserved() {
        // A5: genuine near-end playback keeps its sample — the last observation
        // also sits close to the end (inside the 5 s gap), so the current
        // near-end sample is trusted exactly as before.
        assert_eq!(
            sanitize_recovery_position(1343.6, 1343.6, Some(1339.5)),
            1343.6
        );
        assert_eq!(
            sanitize_recovery_position(1343.0, 1343.6, Some(1339.0)),
            1343.0
        );
        // A last sample just below the gap boundary still counts as far from the
        // end (1338.0 < 1343.6 - 5.0), so the overshoot is replaced by it.
        assert_eq!(
            sanitize_recovery_position(1343.0, 1343.6, Some(1338.0)),
            1338.0
        );
        // Missing history (no sane sample observed): keep the sample unchanged.
        assert_eq!(sanitize_recovery_position(1343.6, 1343.6, None), 1343.6);
        // A last sample at/past the end itself is not a usable fallback.
        assert_eq!(
            sanitize_recovery_position(1343.6, 1343.6, Some(1343.6)),
            1343.6
        );
        // Negative/NaN samples never leak through the fallback.
        assert_eq!(
            sanitize_recovery_position(1343.6, 1343.6, Some(-4.0)),
            1343.6
        );
        assert_eq!(
            sanitize_recovery_position(1343.6, 1343.6, Some(f64::NAN)),
            1343.6
        );
        // Degenerate duration knowledge: nothing to compare against, keep the sample.
        assert_eq!(sanitize_recovery_position(120.5, 0.0, Some(120.5)), 120.5);
        // A NaN current sample is returned unchanged (callers treat NaN via the
        // existing `is_finite()` gates downstream).
        assert!(sanitize_recovery_position(f64::NAN, 1343.6, Some(120.5)).is_nan());
    }

    #[test]
    fn d4d_in_file_samples_pass_through_unchanged() {
        // Samples outside the EOF tail zone are genuine mid-file positions.
        assert_eq!(
            sanitize_recovery_position(120.5, 1343.6, Some(300.0)),
            120.5
        );
        assert_eq!(sanitize_recovery_position(600.0, 1343.6, None), 600.0);
    }

    #[test]
    fn restore_seek_skippable_only_for_the_position_the_stream_opened_at() {
        // FP4.4: a load opened at the restore target (`loadfile start=`) does not need the
        // post-FileLoaded confirm seek — issuing it would flush the freshly primed demuxer
        // and re-run a keyframe/exact seek cycle for a second PLAYBACK_RESTART.
        assert!(restore_seek_skippable(Some(35.0), 35.0));
        assert!(restore_seek_skippable(Some(35.0), 35.25));
        assert!(restore_seek_skippable(Some(35.0), 34.55));
        // Just outside the same-position tolerance: the file opened elsewhere, so the
        // restore seek is genuinely needed to reach the target.
        assert!(!restore_seek_skippable(Some(35.0), 35.6));
        assert!(!restore_seek_skippable(Some(35.0), 120.0));
        assert!(!restore_seek_skippable(Some(200.0), 35.0));
        // No recorded start position (fresh load, audio-only, or start= filtered out at
        // position 0): keep the explicit restore seek.
        assert!(!restore_seek_skippable(None, 35.0));
        // Degenerate positions never skip.
        assert!(!restore_seek_skippable(Some(f64::NAN), 35.0));
        assert!(!restore_seek_skippable(Some(35.0), f64::NAN));
        // A near-EOF restore target clamped to the duration still matches the open
        // position within tolerance (mpv clamps `start=` the same way).
        assert!(restore_seek_skippable(Some(148.58), 148.58));
    }

    #[test]
    fn restore_seek_skippable_requires_both_positions_finite_and_within_half_second() {
        // Boundary of the documented RESTORE_SKIP_EPSILON_SECS tolerance.
        assert!(restore_seek_skippable(
            Some(10.0),
            10.0 + RESTORE_SKIP_EPSILON_SECS
        ));
        assert!(!restore_seek_skippable(
            Some(10.0),
            10.0 + RESTORE_SKIP_EPSILON_SECS + 0.001
        ));
    }

    #[test]
    fn genuine_eof_settles_tail_seeks_but_preserves_mid_file_targets() {
        // WIN-FP1-005: a pending seek whose target lies in the file's final moments is
        // satisfied by genuinely reaching the end, so completion is Ended (Windows:
        // 5C_HPTJg5ek at ~148.60s on a 148.58s video retried recovery instead).
        let mut sm = PlaybackState::default();
        sm.begin_load(
            "ytchunk://1".into(),
            1,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        sm.on_signal(
            &MpvSignal::StartFile {
                playlist_entry_id: 7,
                path: "ytchunk://1".into(),
            },
            &PlaybackStatus::default(),
        );
        sm.on_signal(
            &MpvSignal::FileLoaded {
                path: "ytchunk://1".into(),
            },
            &PlaybackStatus::default(),
        );
        sm.note_seek_requested(148.2, 148.0, true);
        assert!(sm.has_unsettled_seek());

        let at_end = PlaybackStatus {
            duration: 148.58,
            time_pos: 148.6,
            eof_reached: true,
            ..Default::default()
        };
        let out = sm.on_signal(&MpvSignal::EofReached(true), &at_end);
        assert_eq!(out, TransitionOutcome::EndedEof);
        assert_eq!(sm.phase, PlaybackPhase::Ended);
        assert!(!sm.has_unsettled_seek());

        // Mid-file target at genuine end position stays unsettled (recovery must
        // preserve the user's target: WIN-FP1-001 semantics unchanged).
        let mut sm2 = PlaybackState::default();
        sm2.begin_load(
            "ytchunk://2".into(),
            2,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        sm2.on_signal(
            &MpvSignal::StartFile {
                playlist_entry_id: 8,
                path: "ytchunk://2".into(),
            },
            &PlaybackStatus::default(),
        );
        sm2.on_signal(
            &MpvSignal::FileLoaded {
                path: "ytchunk://2".into(),
            },
            &PlaybackStatus::default(),
        );
        sm2.note_seek_requested(440.0, 48.05, true);
        let eof_overshoot = PlaybackStatus {
            duration: 596.0,
            time_pos: 596.0,
            eof_reached: true,
            ..Default::default()
        };
        let out2 = sm2.on_signal(&MpvSignal::EofReached(true), &eof_overshoot);
        assert_eq!(
            out2,
            TransitionOutcome::RecoverableError(
                "stream interrupted before reaching target".to_owned()
            )
        );
        assert!(sm2.pending_seek.is_some());

        // Premature EOF far from the duration with a tail target still recovers via
        // the position rule (truncated stream), and the target survives the reload.
        let mut sm3 = PlaybackState::default();
        sm3.begin_load(
            "ytchunk://3".into(),
            3,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        sm3.on_signal(
            &MpvSignal::StartFile {
                playlist_entry_id: 9,
                path: "ytchunk://3".into(),
            },
            &PlaybackStatus::default(),
        );
        sm3.on_signal(
            &MpvSignal::FileLoaded {
                path: "ytchunk://3".into(),
            },
            &PlaybackStatus::default(),
        );
        sm3.note_seek_requested(148.2, 147.5, true);
        let truncated = PlaybackStatus {
            duration: 148.58,
            time_pos: 120.0,
            eof_reached: true,
            ..Default::default()
        };
        let out3 = sm3.on_signal(&MpvSignal::EofReached(true), &truncated);
        assert_eq!(
            out3,
            TransitionOutcome::RecoverableError(
                "stream interrupted before reaching target".to_owned()
            )
        );
        assert!(sm3.pending_seek.is_some());
    }

    fn seek(target: f64, origin: f64) -> PendingSeek {
        PendingSeek {
            target,
            origin,
            exact: true,
            reissues: 0,
        }
    }

    #[test]
    fn presentation_hold_waits_for_restart_and_latest_target() {
        // FP4.1: a freshly loaded file must not present its start frame while playback is
        // still initializing (the loading presentation / retained frame stays up).
        assert!(!presentation_hold_released(
            false, false, false, 0.0, 600.0, None
        ));
        // Playback initialized with no pending intent: the frame at the start position is
        // the correct one, so present as soon as it is ready.
        assert!(presentation_hold_released(
            true, false, false, 0.0, 600.0, None
        ));

        let pending = seek(440.0, 48.05);
        // A seek (restore/resume/user) in flight keeps the hold even after a restart.
        assert!(!presentation_hold_released(
            true,
            true,
            false,
            44.0,
            600.0,
            Some(&pending)
        ));
        // Restart at the file start while the 440s target is pending: the premature
        // first frame must stay held back (the observed defect).
        assert!(!presentation_hold_released(
            true,
            false,
            false,
            0.5,
            600.0,
            Some(&pending)
        ));
        // Restart at the target: release so the correct frame presents immediately.
        assert!(presentation_hold_released(
            true,
            false,
            false,
            440.25,
            600.0,
            Some(&pending)
        ));
        // Newer user intent wins: a later target replaces the restore target and keeps
        // holding until playback reaches it (WIN-FP1-001 latest-target semantics).
        let newer = seek(200.0, 44.0);
        assert!(!presentation_hold_released(
            true,
            false,
            false,
            440.25,
            600.0,
            Some(&newer)
        ));
        assert!(presentation_hold_released(
            true,
            false,
            false,
            201.5,
            600.0,
            Some(&newer)
        ));
    }

    #[test]
    fn presentation_hold_settles_only_at_genuine_completion() {
        let tail = seek(633.5, 600.0);
        // WIN-FP1-005 tail target: genuine completion settles the hold so the final frame
        // can present (no frozen presentation at the end of the video).
        assert!(presentation_hold_released(
            true,
            false,
            true,
            633.8,
            634.57,
            Some(&tail)
        ));
        // EOF overshoot far from a mid-file target is an interrupted stream: keep holding
        // (bounded safety timeout / recovery re-arm handles it).
        let mid = seek(440.0, 48.05);
        assert!(!presentation_hold_released(
            true,
            false,
            true,
            48.0,
            634.57,
            Some(&mid)
        ));
        // Genuine completion without pending intent presents the final frame.
        assert!(presentation_hold_released(
            true, false, true, 634.5, 634.57, None
        ));
        // Truncated stream (EOF with a tail target but position far from the end) stays
        // held: the end was not genuinely reached.
        let tail_far = seek(633.5, 100.0);
        assert!(!presentation_hold_released(
            true,
            false,
            true,
            120.0,
            634.57,
            Some(&tail_far)
        ));
    }
}

#[cfg(test)]
mod win_fp4_live_tests {
    use super::*;

    fn live_loaded(dur: f64, pos: f64) -> (PlaybackState, PlaybackStatus) {
        let mut sm = PlaybackState::default();
        sm.begin_load(
            "https://manifest.googlevideo.com/hls.m3u8".into(),
            7,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        sm.live_stream = true;
        let st = PlaybackStatus {
            duration: dur,
            time_pos: pos,
            eof_reached: true,
            ..PlaybackStatus::default()
        };
        sm.on_signal(
            &MpvSignal::StartFile {
                playlist_entry_id: 7,
                path: "https://manifest.googlevideo.com/hls.m3u8".into(),
            },
            &st,
        );
        sm.on_signal(
            &MpvSignal::FileLoaded {
                path: "https://manifest.googlevideo.com/hls.m3u8".into(),
            },
            &st,
        );
        (sm, st)
    }

    #[test]
    fn live_eof_is_interruption_not_completion() {
        // WIN-FP4-LIVE-001: a live stream reports no usable duration (or a tiny DVR
        // window), which slipped past the VOD premature-EOF heuristic and classified a
        // mid-broadcast interruption as EndedEof -> autoplay advanced / Ended latch.
        let (mut sm, st) = live_loaded(0.0, 12.0);
        assert_eq!(
            sm.on_signal(&MpvSignal::EofReached(true), &st),
            TransitionOutcome::LiveEof
        );
        assert_ne!(sm.phase, PlaybackPhase::Ended);
        assert_eq!(
            sm.recovery_attempts, 0,
            "classification only; recovery is the app's"
        );
    }

    #[test]
    fn live_eof_near_reported_window_end_still_interrupts() {
        // Even a live-edge position near the reported window end (the old VOD exemption
        // zone: time_pos >= duration - 5.0) is an interruption while the broadcast is
        // active — the demuxer simply ran out of currently available segments.
        let (mut sm, st) = live_loaded(600.0, 598.5);
        assert_eq!(
            sm.on_signal(&MpvSignal::EofReached(true), &st),
            TransitionOutcome::LiveEof
        );
    }

    #[test]
    fn live_end_file_eof_is_interruption() {
        // Same rule when the file is unloaded (demuxer gave up) instead of parked by
        // keep-open: EndFile(Eof) on an active live broadcast is not a completion.
        let (mut sm, st) = live_loaded(30.0, 30.0);
        assert_eq!(
            sm.on_signal(
                &MpvSignal::EndFile {
                    playlist_entry_id: 7,
                    reason: EndReason::Eof,
                    error_code: 0,
                    error_text: String::new(),
                },
                &st
            ),
            TransitionOutcome::LiveEof
        );
        assert_ne!(sm.phase, PlaybackPhase::Ended);
    }

    #[test]
    fn vod_eof_near_end_still_completes() {
        // Regression guard: the identical status on a non-live stream must keep the
        // normal VOD completion semantics (no duration / near-end position).
        let (mut sm, st) = live_loaded(0.0, 12.0);
        sm.live_stream = false;
        assert_eq!(
            sm.on_signal(&MpvSignal::EofReached(true), &st),
            TransitionOutcome::EndedEof
        );
        assert_eq!(sm.phase, PlaybackPhase::Ended);
    }

    #[test]
    fn live_flag_resets_on_resolving_stop_and_error() {
        let (mut sm, _) = live_loaded(0.0, 0.0);
        sm.begin_resolving();
        assert!(!sm.live_stream);
        let (mut sm2, _) = live_loaded(0.0, 0.0);
        sm2.mark_stop();
        assert!(!sm2.live_stream);
        let (mut sm3, _) = live_loaded(0.0, 0.0);
        sm3.mark_error();
        assert!(!sm3.live_stream);
    }
}
