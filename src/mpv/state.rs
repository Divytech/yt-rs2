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
    pub user_paused: bool,
    pub switching_quality: bool,
    pub recovering: bool,
    pub recovery_attempts: u32,
    pub recovery_due: Option<Instant>,
    pub recovery_pos: Option<f64>,
    pub recovery_in_flight: bool,
    pub hwdec_fallbacks: u32,
    pub restore: Option<PendingRestore>,
}

pub const MAX_RECOVERIES: u32 = 3;

impl PlaybackState {
    pub fn begin_resolving(&mut self) {
        self.expected_uri = None;
        self.active_entry_id = None;
        self.file_loaded = false;
        self.user_paused = false;
        self.switching_quality = false;
        self.clear_recovery();
        self.restore = None;
        self.phase = PlaybackPhase::Resolving;
    }

    pub fn mark_stop(&mut self) {
        self.expected_uri = None;
        self.active_entry_id = None;
        self.file_loaded = false;
        self.user_paused = false;
        self.switching_quality = false;
        self.clear_recovery();
        self.restore = None;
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
        self.phase = if is_recovery {
            PlaybackPhase::Recovering
        } else if is_quality_switch {
            PlaybackPhase::SwitchingQuality
        } else {
            PlaybackPhase::Loading
        };
    }

    pub fn mark_error(&mut self) {
        self.expected_uri = None;
        self.active_entry_id = None;
        self.file_loaded = false;
        self.switching_quality = false;
        self.clear_recovery();
        self.restore = None;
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
        } else if st.seeking {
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
                    self.switching_quality = false;
                    self.clear_recovery();
                    self.sync_from_mpv(st);
                }
                TransitionOutcome::None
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
}
