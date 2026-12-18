use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use crate::platform::discord::{DiscordPresence, PresenceActivity};
use crate::platform::instance::{InstanceServer, IpcCommand};
use crate::platform::power::{AwakeMode, PowerKeepAwake};
use crate::platform::win_shell::{ShellCommand, WinShellHandle, WinTaskbarProgress};
use crate::storage::DesktopConfig;

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum PlatformEvent {
    MediaPlay,
    MediaPause,
    MediaPlayPause,
    MediaStop,
    MediaNext,
    MediaPrev,
    TrayRestore,
    TrayTogglePip,
    TrayToggleAlwaysOnTop,
    TrayQuit,
    GlobalHotkey(String),
    Ipc(IpcCommand),
    SystemSuspend,
    SystemResume,
    SessionLocked,
    SessionUnlocked,
    DisplayChanged,
    NotificationClicked(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationCategory {
    NewUpload,
    LivePremiere,
    BackgroundError,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalHotkeySpec {
    pub action_id: String,
    pub win_mods: u32,
    pub win_vk: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MediaSnapshot {
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub playing: bool,
    pub loading: bool,
    pub paused: bool,
    /// Genuine playback completion (EOF reached with the watch window still open).
    /// Terminal for the taskbar indicator: clears progress (TBPF_NOPROGRESS) instead
    /// of letting the keep-open paused state pin a full determinate bar.
    pub ended: bool,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub can_next: bool,
    pub can_prev: bool,
    pub has_media: bool,
    pub is_live: bool,
    pub private_mode: bool,
    pub pip_active: bool,
    pub always_on_top: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformCapabilities {
    pub windows_shell: bool,
    pub smtc: bool,
    pub tray: bool,
    pub taskbar: bool,
    pub keep_awake: bool,
    pub global_hotkeys: bool,
    pub notifications: bool,
    pub startup: bool,
    pub protocol: bool,
    pub discord_ipc: bool,
}

impl PlatformCapabilities {
    pub fn detect() -> Self {
        let win = cfg!(windows);
        Self {
            windows_shell: win,
            smtc: win,
            tray: win,
            taskbar: win,
            keep_awake: win,
            global_hotkeys: win,
            notifications: win,
            startup: win,
            protocol: win,
            discord_ipc: cfg!(any(windows, unix)),
        }
    }
}

#[derive(PartialEq, Eq)]
struct MediaSyncKey {
    video_id: String,
    has_media: bool,
    playing: bool,
    paused: bool,
    loading: bool,
    can_next: bool,
    can_prev: bool,
    private_mode: bool,
    pip_active: bool,
    always_on_top: bool,
    prog_bucket: i64,
}

/// Coordinates all native desktop integrations behind a single event-driven bridge.
/// Background threads wake the UI only on actual OS events (`0 Hz` idle).
pub struct DesktopBridge {
    pub caps: PlatformCapabilities,
    rx: Receiver<PlatformEvent>,
    _tx: Sender<PlatformEvent>,
    shell: Option<WinShellHandle>,
    taskbar: WinTaskbarProgress,
    awake: PowerKeepAwake,
    ipc: Option<InstanceServer>,
    discord: DiscordPresence,
    last_media_key: Option<MediaSyncKey>,
    last_tray: Option<bool>,
    last_smtc: Option<bool>,
    last_taskbar: Option<bool>,
}

impl DesktopBridge {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>, start_ipc: bool, cfg: &DesktopConfig) -> Self {
        let caps = PlatformCapabilities::detect();
        let (tx, rx) = mpsc::channel::<PlatformEvent>();
        let shell = WinShellHandle::start(tx.clone(), Arc::clone(&wake));
        let taskbar = WinTaskbarProgress::new();
        let ipc = if start_ipc {
            InstanceServer::start(tx.clone(), wake)
        } else {
            None
        };
        let mut bridge = Self {
            caps,
            rx,
            _tx: tx,
            shell,
            taskbar,
            awake: PowerKeepAwake::new(),
            ipc,
            discord: DiscordPresence::new(),
            last_media_key: None,
            last_tray: None,
            last_smtc: None,
            last_taskbar: None,
        };
        bridge.apply_config(cfg);
        bridge
    }

    #[cfg(test)]
    pub fn new_headless() -> Self {
        let (tx, rx) = mpsc::channel::<PlatformEvent>();
        Self {
            caps: PlatformCapabilities::detect(),
            rx,
            _tx: tx,
            shell: None,
            taskbar: WinTaskbarProgress::new_headless(),
            awake: PowerKeepAwake::default(),
            ipc: None,
            discord: DiscordPresence::new(),
            last_media_key: None,
            last_tray: None,
            last_smtc: None,
            last_taskbar: None,
        }
    }

    pub fn drain_events(&self) -> Vec<PlatformEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }

    /// Test hook: delivers a platform event into the bridge channel exactly as the
    /// native shell observers would, so the lock/unlock and suspend/resume state
    /// machine can be regression-tested OS-independently (WIN-DESKTOP-001/002).
    #[cfg(test)]
    pub fn inject_event(&mut self, ev: PlatformEvent) {
        let _ = self._tx.send(ev);
    }

    /// Last snapshot delivered to the taskbar progress sink (test-only).
    /// App-level regression tests use this to assert the playback phase →
    /// taskbar state mapping end to end through `sync_media`.
    #[cfg(test)]
    pub fn taskbar_last_media(&self) -> Option<&MediaSnapshot> {
        self.taskbar.last_media()
    }

    pub fn apply_config(&mut self, cfg: &DesktopConfig) {
        if let Some(shell) = &self.shell {
            if self.last_tray != Some(cfg.tray_enabled) {
                self.last_tray = Some(cfg.tray_enabled);
                shell.send(ShellCommand::SetTrayEnabled(cfg.tray_enabled));
            }
            if self.last_smtc != Some(cfg.smtc_enabled) {
                self.last_smtc = Some(cfg.smtc_enabled);
                shell.send(ShellCommand::SetSmtcEnabled(cfg.smtc_enabled));
            }
        }
        if self.last_taskbar != Some(cfg.taskbar_progress) {
            self.last_taskbar = Some(cfg.taskbar_progress);
            self.taskbar.set_enabled(cfg.taskbar_progress);
        }
        self.discord.set_enabled(cfg.discord_rpc_enabled);
    }

    pub fn sync_global_hotkeys(&self, specs: Vec<GlobalHotkeySpec>) {
        if let Some(shell) = &self.shell {
            shell.send(ShellCommand::SetGlobalHotkeys(specs));
        }
    }

    pub fn sync_media(&mut self, snap: &MediaSnapshot, cfg: &DesktopConfig) {
        self.taskbar.update_media(snap);
        let prog_bucket = if snap.duration_secs > 1.0 && !snap.is_live {
            ((snap.position_secs / snap.duration_secs).clamp(0.0, 1.0) * 100.0).round() as i64
        } else {
            -1
        };
        let key = MediaSyncKey {
            video_id: snap.video_id.clone(),
            has_media: snap.has_media,
            playing: snap.playing,
            paused: snap.paused,
            loading: snap.loading,
            can_next: snap.can_next,
            can_prev: snap.can_prev,
            private_mode: snap.private_mode,
            pip_active: snap.pip_active,
            always_on_top: snap.always_on_top,
            prog_bucket,
        };
        if self.last_media_key.as_ref() != Some(&key) {
            self.last_media_key = Some(key);
            if let Some(shell) = &self.shell {
                shell.send(ShellCommand::UpdateMedia(snap.clone()));
            }
        }

        // Discord presence is strictly opt-in and suppressed/cleared in Private Session.
        if cfg.discord_rpc_enabled {
            let act = if snap.has_media && !snap.private_mode && !snap.title.is_empty() {
                let rem = (!snap.is_live && snap.duration_secs > snap.position_secs)
                    .then(|| (snap.duration_secs - snap.position_secs).round() as u64);
                Some(PresenceActivity {
                    title: snap.title.clone(),
                    channel: snap.channel.clone(),
                    playing: snap.playing && !snap.paused,
                    is_live: snap.is_live,
                    remaining_secs: rem,
                })
            } else {
                None
            };
            self.discord.update(act);
        }
    }

    pub fn set_keep_awake(&mut self, mode: AwakeMode) {
        self.awake.set_mode(mode);
    }

    pub fn notify(
        &self,
        title: &str,
        body: &str,
        route: &str,
        cat: NotificationCategory,
        cfg: &DesktopConfig,
        private_mode: bool,
    ) -> bool {
        if private_mode || !cfg.notifications_enabled {
            return false;
        }
        let allowed = match cat {
            NotificationCategory::NewUpload => cfg.notify_new_uploads,
            NotificationCategory::LivePremiere => cfg.notify_live_premieres,
            NotificationCategory::BackgroundError => cfg.notify_background_errors,
        };
        if !allowed {
            return false;
        }
        if let Some(shell) = &self.shell {
            shell.send(ShellCommand::ShowNotification {
                title: title.chars().take(60).collect(),
                body: body.chars().take(220).collect(),
                route: route.to_owned(),
            });
            return true;
        }
        false
    }

    pub fn shutdown(&mut self) {
        self.taskbar.shutdown();
        self.awake.shutdown();
        self.discord.shutdown();
        if let Some(mut ipc) = self.ipc.take() {
            ipc.shutdown();
        }
        if let Some(mut shell) = self.shell.take() {
            shell.shutdown();
        }
    }
}

impl Drop for DesktopBridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notifications_respect_opt_in_and_private_mode() {
        let bridge = DesktopBridge::new_headless();
        let mut cfg = DesktopConfig::default();
        assert!(!bridge.notify(
            "Title",
            "Body",
            "watch:5C_HPTJg5ek",
            NotificationCategory::NewUpload,
            &cfg,
            false,
        ));
        cfg.notifications_enabled = true;
        // Suppressed in Private Session even when enabled.
        assert!(!bridge.notify(
            "Title",
            "Body",
            "watch:5C_HPTJg5ek",
            NotificationCategory::NewUpload,
            &cfg,
            true,
        ));
    }

    #[test]
    fn taskbar_receives_every_media_sync_even_when_smtc_key_is_unchanged() {
        // Taskbar progress needs permille resolution, finer than the deduplicated
        // `MediaSyncKey` (percent bucket) that gates SMTC shell updates: a position
        // advance inside the same bucket must still reach the taskbar on every tick.
        let mut bridge = DesktopBridge::new_headless();
        let cfg = DesktopConfig::default();
        bridge.apply_config(&cfg);
        let base = MediaSnapshot {
            video_id: "aqz-KE-bpKQ".to_owned(),
            title: "Big Buck Bunny".to_owned(),
            channel: "Blender".to_owned(),
            playing: true,
            duration_secs: 200.0,
            position_secs: 40.0,
            has_media: true,
            ..Default::default()
        };
        bridge.sync_media(&base, &cfg);
        // 40.0s -> 40.4s keeps the 20% SMTC bucket but advances the taskbar permille.
        let advanced = MediaSnapshot {
            position_secs: 40.4,
            ..base.clone()
        };
        bridge.sync_media(&advanced, &cfg);
        assert_eq!(
            bridge.taskbar.last_media().map(|m| m.position_secs),
            Some(40.4)
        );
    }
}
