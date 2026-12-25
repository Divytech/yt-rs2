use std::collections::HashSet;
use std::sync::Arc;

use eframe::egui::{self, Color32, Key, PointerButton, RichText, Sense, ViewportId, vec2};

use crate::api::{YouTubeLink, is_video_id, parse_youtube_link};
use crate::backend::BrowseTab;
use crate::mpv::state::PlaybackPhase;
use crate::platform::autostart;
use crate::platform::cli::{CliLaunch, is_allowed_drop_file};
use crate::platform::deeplink::{
    DeepLinkTarget, is_protocol_registered, parse_deep_link, register_protocol, unregister_protocol,
};
use crate::platform::events::{DesktopBridge, MediaSnapshot, NotificationCategory, PlatformEvent};
use crate::platform::instance::IpcCommand;
use crate::platform::power::AwakeMode;
use crate::platform::window::{clamp_rect_to_monitors, visible_monitors};
use crate::storage::{CloseBehavior, DesktopConfig};
use crate::ui::{UiAction, fit_aspect, fmt_time};

use super::shortcuts::{KeyCombo, REBINDABLE_KEYS, ShortcutAction, ShortcutMap};
use super::state::{Route, YtApp};

/// Authoritative playback presentation mode guaranteeing a single video surface at any moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationMode {
    Main,
    MiniPlayer,
    MiniVideo,
    PictureInPicture,
    BackgroundAudio,
    Fullscreen,
}

impl PresentationMode {
    /// Whether the main window watch viewport should present video frames.
    pub fn shows_main_video(self) -> bool {
        matches!(self, Self::Main | Self::Fullscreen | Self::MiniVideo)
    }

    /// Whether the dedicated PiP OS window should present video frames.
    pub fn shows_pip_video(self) -> bool {
        matches!(self, Self::PictureInPicture)
    }

    /// Whether any visible video surface requires mpv GL frame rendering.
    pub fn renders_video(self) -> bool {
        self.shows_main_video() || self.shows_pip_video()
    }
}

pub fn resolve_presentation_mode(
    on_watch: bool,
    fullscreen: bool,
    pip_open: bool,
    audio_only: bool,
    minimized: bool,
    hidden_to_tray: bool,
) -> PresentationMode {
    if audio_only {
        return PresentationMode::BackgroundAudio;
    }
    if pip_open {
        return PresentationMode::PictureInPicture;
    }
    if minimized || hidden_to_tray {
        return PresentationMode::BackgroundAudio;
    }
    if fullscreen && on_watch {
        return PresentationMode::Fullscreen;
    }
    if on_watch {
        PresentationMode::Main
    } else {
        PresentationMode::MiniPlayer
    }
}

pub fn desired_awake_mode(
    mode: PresentationMode,
    actively_playing: bool,
    keep_display_awake: bool,
    background_playback: bool,
) -> AwakeMode {
    if !actively_playing {
        return AwakeMode::Off;
    }
    if mode.renders_video() && keep_display_awake {
        AwakeMode::Display
    } else if matches!(
        mode,
        PresentationMode::BackgroundAudio | PresentationMode::MiniPlayer
    ) && background_playback
    {
        AwakeMode::System
    } else {
        AwakeMode::Off
    }
}

pub(super) struct DesktopState {
    pub bridge: DesktopBridge,
    pub shortcuts: ShortcutMap,
    pub pip_open: bool,
    pub audio_only: bool,
    pub always_on_top: bool,
    pub hidden_to_tray: bool,
    pub close_dialog_open: bool,
    pub allow_exit: bool,
    pub focus_search_requested: bool,
    pub paused_by_lock: bool,
    pub paused_by_suspend: bool,
    pub pending_profile_arg: Option<String>,
    pub seen_sub_videos: HashSet<String>,
    pub rebind_action: Option<ShortcutAction>,
    pub last_window_title: String,
    pub last_pip_on_top: Option<bool>,
    pub startup_os_enabled: bool,
    pub protocol_os_registered: bool,
}

impl DesktopState {
    pub fn new(cfg: &DesktopConfig, ctx: &egui::Context) -> Self {
        let wake_ctx = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || wake_ctx.request_repaint());
        let bridge = DesktopBridge::start(wake, cfg.single_instance, cfg);
        let shortcuts = ShortcutMap::from_overrides(&cfg.custom_shortcuts);
        bridge.sync_global_hotkeys(shortcuts.global_hotkey_specs(cfg.global_hotkeys_enabled));
        Self {
            bridge,
            shortcuts,
            pip_open: false,
            audio_only: false,
            always_on_top: cfg.always_on_top,
            hidden_to_tray: false,
            close_dialog_open: false,
            allow_exit: false,
            focus_search_requested: false,
            paused_by_lock: false,
            paused_by_suspend: false,
            pending_profile_arg: None,
            seen_sub_videos: HashSet::new(),
            rebind_action: None,
            last_window_title: String::new(),
            last_pip_on_top: None,
            startup_os_enabled: autostart::is_launch_at_startup_enabled(),
            protocol_os_registered: is_protocol_registered(),
        }
    }

    #[cfg(test)]
    pub fn new_headless(cfg: &DesktopConfig) -> Self {
        Self {
            bridge: DesktopBridge::new_headless(),
            shortcuts: ShortcutMap::from_overrides(&cfg.custom_shortcuts),
            pip_open: false,
            audio_only: false,
            always_on_top: cfg.always_on_top,
            hidden_to_tray: false,
            close_dialog_open: false,
            allow_exit: false,
            focus_search_requested: false,
            paused_by_lock: false,
            paused_by_suspend: false,
            pending_profile_arg: None,
            seen_sub_videos: HashSet::new(),
            rebind_action: None,
            last_window_title: String::new(),
            last_pip_on_top: None,
            startup_os_enabled: false,
            protocol_os_registered: false,
        }
    }
}

fn link_to_route(link: YouTubeLink) -> Route {
    match link {
        YouTubeLink::Video(v) if v.start.is_none() && v.playlist.is_none() => Route::Watch(v.id),
        YouTubeLink::Video(v) => Route::WatchLink(v),
        YouTubeLink::Remote(target) => Route::Remote(target, None),
    }
}

impl YtApp {
    pub(super) fn presentation_mode(&self, minimized: bool) -> PresentationMode {
        let mode = resolve_presentation_mode(
            self.current_route().watch_id().is_some(),
            self.fullscreen,
            self.desktop.pip_open,
            self.desktop.audio_only,
            minimized,
            self.desktop.hidden_to_tray,
        );
        if mode == PresentationMode::MiniPlayer && self.watch.is_some() {
            // FP4.5A: browsing with a loaded watch always presents the live
            // video through the floating mini-player (the old opt-in
            // `mini_video` preference is superseded by the new component).
            PresentationMode::MiniVideo
        } else {
            mode
        }
    }

    pub(super) fn apply_cli_launch(&mut self, launch: CliLaunch, ctx: &egui::Context) {
        if launch.private {
            self.lib.launch_private.get_or_insert(self.lib.private_mode);
            self.lib.private_mode = true;
            self.sync_privacy_and_global();
        }
        if let Some(prof) = launch.profile {
            self.desktop.pending_profile_arg = Some(prof);
        }
        if launch.pip && !self.desktop.audio_only {
            self.desktop.pip_open = true;
        }
        if !self.safe_mode
            && (launch.minimized || (launch.autostart && self.global_cfg.desktop.start_minimized))
            && self.global_cfg.desktop.tray_enabled
        {
            self.hide_to_tray(ctx);
        } else if launch.minimized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if launch.enqueue
            && let Some(target) = &launch.target
        {
            if let Some(DeepLinkTarget::EnqueueVideo(vid)) = parse_deep_link(target) {
                self.enqueue(vid, false);
            } else if let Some(YouTubeLink::Video(v)) = parse_youtube_link(target) {
                self.enqueue(v.id, false);
            }
        }
        if !self.safe_mode && self.global_cfg.desktop.always_on_top {
            self.apply_always_on_top(true, ctx);
        }
    }

    pub(super) fn maybe_apply_pending_profile_cli(&mut self) {
        let Some(wanted) = self.desktop.pending_profile_arg.clone() else {
            return;
        };
        if !self.lib.snapshot_ready || self.lib.profiles.is_empty() {
            return;
        }
        self.desktop.pending_profile_arg = None;
        let target_id = wanted
            .parse::<i64>()
            .ok()
            .filter(|id| self.lib.profiles.iter().any(|p| p.id == *id))
            .or_else(|| {
                self.lib
                    .profiles
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(&wanted))
                    .map(|p| p.id)
            });
        if let Some(id) = target_id
            && id != self.lib.active_profile_id
        {
            self.switch_profile(id);
        }
    }

    pub(super) fn save_global_config_now(&self) {
        if let Some(st) = &self.storage {
            let _ = self.global_cfg.save(&st.paths().global_config_path());
        }
    }

    pub(super) fn restore_main_window(&mut self, ctx: &egui::Context) {
        self.desktop.hidden_to_tray = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    pub(super) fn hide_to_tray(&mut self, ctx: &egui::Context) {
        if !self.global_cfg.desktop.tray_enabled {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            return;
        }
        self.desktop.hidden_to_tray = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    pub(super) fn apply_always_on_top(&mut self, on: bool, ctx: &egui::Context) {
        self.desktop.always_on_top = on;
        self.global_cfg.desktop.always_on_top = on;
        let level = if on {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        self.save_global_config_now();
    }

    pub(super) fn toggle_pip(&mut self, ctx: &egui::Context) {
        if self.desktop.pip_open {
            self.desktop.pip_open = false;
            ctx.request_repaint();
            return;
        }
        if self.watch.is_none() {
            self.status_note = Some("Open a video first to use Picture-in-Picture.".into());
            return;
        }
        if self.desktop.audio_only {
            self.toggle_audio_only();
        }
        if self.fullscreen {
            self.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        self.desktop.pip_open = true;
        ctx.request_repaint();
    }

    /// FP4.5A: toggle between Watch and the floating mini-player. From Watch
    /// (or fullscreen) it leaves fullscreen and restores the previous
    /// browsing page with its discovery snapshot (search results, filters,
    /// scroll position); from a browsing page it expands Watch without
    /// reloading the video or resetting playback settings.
    pub(super) fn toggle_mini_player(&mut self, ctx: &egui::Context) {
        if self.watch.is_none() {
            return;
        }
        if self.current_route().watch_id().is_some() {
            if !self.global_cfg.desktop.reduced_motion && !self.desktop.pip_open {
                // If interrupting an incoming morph mid-flight, start from its live rect/radius.
                let interrupted = self.morph_seed.take().and_then(|m| {
                    let elapsed = m.started.elapsed().as_secs_f32();
                    if elapsed >= m.duration {
                        return None;
                    }
                    let (_, t) = crate::ui::morph_progress(elapsed, m.duration);
                    let watch_rect = ctx.data(|d| {
                        d.get_temp::<egui::Rect>(egui::Id::unique("last-watch-stage-rect"))
                    })?;
                    let cur = egui::Rect::from_min_max(
                        egui::pos2(
                            m.from.min.x + (watch_rect.min.x - m.from.min.x) * t,
                            m.from.min.y + (watch_rect.min.y - m.from.min.y) * t,
                        ),
                        egui::pos2(
                            m.from.max.x + (watch_rect.max.x - m.from.max.x) * t,
                            m.from.max.y + (watch_rect.max.y - m.from.max.y) * t,
                        ),
                    );
                    Some((cur, m.start_radius * (1.0 - t)))
                });
                let from_pair = interrupted.or_else(|| {
                    ctx.data(|d| {
                        d.get_temp::<egui::Rect>(egui::Id::unique("last-watch-stage-rect"))
                    })
                    .map(|r| (r, 0.0))
                });
                let browse_bounds =
                    ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("last-browse-bounds")));
                let dest = browse_bounds.and_then(|bounds| {
                    if self.desktop.audio_only {
                        crate::ui::audio_mini_card_rect(ctx, bounds).map(|(_, cd)| {
                            (super::state::ExitMorphTarget::AudioMini { cd }, 32.0, false)
                        })
                    } else {
                        crate::ui::video_mini_card_rect(
                            ctx,
                            bounds,
                            self.status.width,
                            self.status.height,
                        )
                        .map(|(_, stage)| {
                            (
                                super::state::ExitMorphTarget::VideoMini { stage },
                                12.0,
                                true,
                            )
                        })
                    }
                });
                if let (Some((from, start_radius)), Some((target, end_radius, top_corners_only))) =
                    (from_pair, dest)
                {
                    let thumb_url = self
                        .watch
                        .as_ref()
                        .map(|w| w.streams.video_id.as_str())
                        .filter(|vid| is_video_id(vid))
                        .map(|vid| format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg"))
                        .unwrap_or_default();
                    self.exit_morph = Some(super::state::ExitMorph {
                        from,
                        target,
                        thumb_url,
                        start_radius,
                        end_radius,
                        top_corners_only,
                        started: std::time::Instant::now(),
                        duration: crate::ui::MORPH_SECS,
                    });
                } else {
                    self.exit_morph = None;
                }
            } else {
                self.morph_seed = None;
                self.exit_morph = None;
            }
            if self.fullscreen {
                self.fullscreen = false;
                self.fullscreen_seq = self.fullscreen_seq.wrapping_add(1);
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            self.enter_mini_player(ctx);
        } else {
            if !self.global_cfg.desktop.reduced_motion
                && let Some(vid) = self.watch.as_ref().map(|w| w.streams.video_id.clone())
            {
                let bounds =
                    ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("last-browse-bounds")));
                // Interrupt an active Watch -> Mini morph seamlessly from its current rect.
                let interrupted = self.exit_morph.take().and_then(|em| {
                    let elapsed = em.started.elapsed().as_secs_f32();
                    if elapsed >= em.duration {
                        return None;
                    }
                    let (_, t) = crate::ui::morph_progress(elapsed, em.duration);
                    let to = match &em.target {
                        super::state::ExitMorphTarget::VideoMini { stage } => *stage,
                        super::state::ExitMorphTarget::AudioMini { cd } => *cd,
                        super::state::ExitMorphTarget::Card { .. } => return None,
                    };
                    let cur = egui::Rect::from_min_max(
                        egui::pos2(
                            em.from.min.x + (to.min.x - em.from.min.x) * t,
                            em.from.min.y + (to.min.y - em.from.min.y) * t,
                        ),
                        egui::pos2(
                            em.from.max.x + (to.max.x - em.from.max.x) * t,
                            em.from.max.y + (to.max.y - em.from.max.y) * t,
                        ),
                    );
                    let cur_r = em.start_radius + (em.end_radius - em.start_radius) * t;
                    Some((
                        cur,
                        cur_r,
                        em.top_corners_only,
                        matches!(em.target, super::state::ExitMorphTarget::AudioMini { .. }),
                    ))
                });
                let start = interrupted.or_else(|| {
                    if self.desktop.audio_only {
                        ctx.data(|d| {
                            d.get_temp::<egui::Rect>(egui::Id::unique("audio-mini-last-cd-rect"))
                        })
                        .or_else(|| {
                            bounds.and_then(|b| {
                                crate::ui::audio_mini_card_rect(ctx, b).map(|(_, cd)| cd)
                            })
                        })
                        .map(|r| (r, 32.0, false, true))
                    } else {
                        ctx.data(|d| {
                            d.get_temp::<egui::Rect>(egui::Id::unique(
                                "mini-player-last-stage-rect",
                            ))
                        })
                        .or_else(|| {
                            bounds.and_then(|b| {
                                crate::ui::video_mini_card_rect(
                                    ctx,
                                    b,
                                    self.status.width,
                                    self.status.height,
                                )
                                .map(|(_, stage)| stage)
                            })
                        })
                        .map(|r| (r, 12.0, true, false))
                    }
                });
                if let Some((from, start_radius, top_corners_only, is_audio_mini)) = start {
                    let thumb_url = if is_audio_mini && is_video_id(&vid) {
                        format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg")
                    } else {
                        String::new()
                    };
                    self.morph_seed = Some(super::state::MorphSeed {
                        video_id: vid.clone(),
                        thumb_url,
                        from,
                        start_radius,
                        top_corners_only,
                        is_audio_mini,
                        started: std::time::Instant::now(),
                        duration: crate::ui::MORPH_SECS,
                    });
                }
            } else {
                self.morph_seed = None;
                self.exit_morph = None;
            }
            self.desktop.pip_open = false;
            self.restore_main_window(ctx);
            if let Some(vid) = self.watch.as_ref().map(|w| w.streams.video_id.clone()) {
                self.navigate(Route::Watch(vid), ctx);
            }
        }
    }

    /// FP4.5A: return to the most recent browsing page in the history stack
    /// (skipping any intervening Watch entries); falls back to the Home feed
    /// when no browsing page exists (e.g. a deep-link launch straight into a
    /// video).
    fn enter_mini_player(&mut self, ctx: &egui::Context) {
        let target = self.history[..self.hist_idx]
            .iter()
            .rposition(|r| r.watch_id().is_none());
        match target {
            Some(idx) => {
                self.hist_idx = idx;
                let route = self.history[idx].clone();
                self.activate_route(route, ctx);
            }
            None => self.navigate(Route::Feed(BrowseTab::Home), ctx),
        }
    }

    pub(super) fn toggle_audio_only(&mut self) {
        let prev_audio_only = self.desktop.audio_only;
        let next_audio_only = !prev_audio_only;
        self.desktop.audio_only = next_audio_only;
        if next_audio_only {
            self.desktop.pip_open = false;
        }
        let prev_neutral_video_load = self.neutral_video_load;
        if prev_audio_only && !next_audio_only && self.watch.is_some() {
            self.neutral_video_load = true;
        }
        let keep_pos = (self.status.time_pos > 1.0).then_some(self.status.time_pos);
        let started = if self.watch.is_some() {
            self.load_stream_quality(self.quality, keep_pos, true, false)
        } else {
            if let Some(mpv) = &self.mpv {
                mpv.set_video_enabled(!next_audio_only);
            }
            true
        };
        if !started {
            self.desktop.audio_only = prev_audio_only;
            self.neutral_video_load = prev_neutral_video_load;
            return;
        }
        if self.status_note.is_none() {
            self.status_note = Some(if next_audio_only {
                "Audio-Only mode enabled (video stream stopped).".into()
            } else {
                "Video mode restored.".into()
            });
        }
    }

    pub(super) fn request_clean_exit(&mut self, ctx: &egui::Context) {
        self.desktop.allow_exit = true;
        self.desktop.close_dialog_open = false;
        self.desktop.pip_open = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub(super) fn handle_close_request(&mut self, ctx: &egui::Context) {
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if !close_requested || self.desktop.allow_exit {
            return;
        }
        match self.global_cfg.desktop.close_behavior {
            CloseBehavior::Exit => {
                self.desktop.allow_exit = true;
            }
            CloseBehavior::MinimizeToTray => {
                if self.global_cfg.desktop.tray_enabled && self.desktop.bridge.caps.tray {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.hide_to_tray(ctx);
                } else {
                    self.desktop.allow_exit = true;
                }
            }
            CloseBehavior::Ask => {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.desktop.close_dialog_open = true;
            }
        }
    }

    pub(super) fn open_target_string(
        &mut self,
        raw: &str,
        start_secs: Option<u64>,
        pip: bool,
        ctx: &egui::Context,
    ) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(dl) = parse_deep_link(trimmed) {
            match dl {
                DeepLinkTarget::Open(mut link) => {
                    if let (Some(secs), YouTubeLink::Video(v)) = (start_secs, &mut link) {
                        v.start = Some(secs);
                    }
                    self.navigate(link_to_route(link), ctx);
                    if pip {
                        self.desktop.pip_open = true;
                        self.desktop.audio_only = false;
                    }
                }
                DeepLinkTarget::EnqueueVideo(vid) => {
                    self.enqueue(vid, false);
                    self.status_note = Some("Added video to queue via yt-rs:// link.".into());
                }
            }
            return;
        }
        if let Some(mut link) = parse_youtube_link(trimmed) {
            if let (Some(secs), YouTubeLink::Video(v)) = (start_secs, &mut link) {
                v.start = Some(secs);
            }
            self.navigate(link_to_route(link), ctx);
            if pip {
                self.desktop.pip_open = true;
                self.desktop.audio_only = false;
            }
        } else if !trimmed.contains("://") {
            self.navigate(Route::Search(trimmed.to_owned()), ctx);
        } else {
            self.record_error(crate::error::AppError::Parse(
                "Unsupported or invalid link.".into(),
            ));
        }
    }

    /// Drives actual decoding to a new pause state and synchronously re-aligns the
    /// observed pause status, the phase machine and — for suspend pauses, which must
    /// wait for an explicit Play after wake — the user pause intent, mirroring
    /// `UiAction::TogglePause`'s optimistic sync. OS power/session pauses previously
    /// relied on the later mpv `pause` property event to move the phase, but the
    /// per-frame resync in `runner.rs` is gated on `PlaybackPhase::is_active()`,
    /// which excludes `Paused`, so after unlock decoding resumed while the app kept
    /// `phase=Paused`, SMTC reported "Stopped" (`playing=false, paused=false`) and the
    /// next lock's `phase==Playing` guard never fired (WIN-DESKTOP-001/002).
    pub(super) fn set_playback_paused_synced(&mut self, paused: bool, as_user_intent: bool) {
        if let Some(mpv) = &self.mpv {
            mpv.set_paused(paused);
        }
        if as_user_intent {
            self.playback.user_paused = paused;
            if let Some(restore) = &mut self.playback.restore {
                restore.paused = paused;
            }
        }
        self.status.paused = paused;
        self.playback.sync_from_mpv(&self.status);
        self.status.phase = self.playback.phase;
    }

    pub(super) fn drain_platform_events(&mut self, ctx: &egui::Context) {
        let events = self.desktop.bridge.drain_events();
        if events.is_empty() {
            return;
        }
        let mut acts = Vec::new();
        for ev in events {
            match ev {
                PlatformEvent::MediaPlay => {
                    if self.watch.is_some() && self.playback.user_paused {
                        acts.push(UiAction::TogglePause);
                    }
                }
                PlatformEvent::MediaPause => {
                    if self.watch.is_some() && !self.playback.user_paused {
                        acts.push(UiAction::TogglePause);
                    }
                }
                PlatformEvent::MediaPlayPause => {
                    if self.watch.is_some() {
                        acts.push(UiAction::TogglePause);
                    }
                }
                PlatformEvent::MediaStop => {
                    if self.watch.is_some() {
                        self.playback.user_paused = true;
                        if let Some(mpv) = &mut self.mpv {
                            mpv.stop();
                        }
                        self.desktop.pip_open = false;
                    }
                }
                PlatformEvent::MediaNext => acts.push(UiAction::NextQueue),
                PlatformEvent::MediaPrev => acts.push(UiAction::PrevQueue),
                PlatformEvent::TrayRestore => self.restore_main_window(ctx),
                PlatformEvent::TrayTogglePip => self.toggle_pip(ctx),
                PlatformEvent::TrayToggleAlwaysOnTop => {
                    self.apply_always_on_top(!self.desktop.always_on_top, ctx);
                }
                PlatformEvent::TrayQuit => self.request_clean_exit(ctx),
                PlatformEvent::GlobalHotkey(id) => {
                    if let Some(action) = ShortcutAction::from_id(&id) {
                        self.push_shortcut_action(action, &mut acts);
                    }
                }
                PlatformEvent::Ipc(cmd) => match cmd {
                    IpcCommand::Activate => self.restore_main_window(ctx),
                    IpcCommand::OpenTarget {
                        target,
                        start_secs,
                        pip,
                    } => {
                        self.restore_main_window(ctx);
                        self.open_target_string(&target, start_secs, pip, ctx);
                    }
                    IpcCommand::EnqueueVideo { video_id } => {
                        if is_video_id(&video_id) {
                            self.enqueue(video_id, false);
                            self.status_note = Some("Enqueued video from second instance.".into());
                        }
                    }
                    IpcCommand::TogglePip => self.toggle_pip(ctx),
                },
                PlatformEvent::SystemSuspend => {
                    if self.watch.is_some()
                        && !self.playback.user_paused
                        && self.playback.phase == PlaybackPhase::Playing
                    {
                        // A suspend pause must survive wake until an explicit Play, so it
                        // adopts user pause intent: MediaPlay/TogglePause would otherwise
                        // treat the paused player as still playing and fail to resume it
                        // (WIN-DESKTOP-002).
                        self.set_playback_paused_synced(true, true);
                        self.desktop.paused_by_suspend = true;
                    }
                }
                PlatformEvent::SystemResume => {
                    if self.desktop.paused_by_suspend {
                        self.desktop.paused_by_suspend = false;
                        // Keep paused after suspend so audio never blares unexpectedly; refresh audio devices.
                        if let Some(mpv) = &self.mpv {
                            self.audio_devices = mpv.audio_devices();
                        }
                        self.ensure_valid_audio_device();
                    }
                }
                PlatformEvent::SessionLocked => {
                    if self.global_cfg.desktop.pause_on_screen_lock
                        && !self.desktop.audio_only
                        && !self.lib.background_playback
                        && self.watch.is_some()
                        && !self.playback.user_paused
                        && self.playback.phase == PlaybackPhase::Playing
                    {
                        // Lock pause is not user intent (unlock auto-resumes), but the
                        // phase/SMTC state must track the real paused decoding (WIN-DESKTOP-001).
                        self.set_playback_paused_synced(true, false);
                        self.desktop.paused_by_lock = true;
                    }
                }
                PlatformEvent::SessionUnlocked => {
                    if self.desktop.paused_by_lock && !self.playback.user_paused {
                        // Resume decoding AND re-enter `Playing` so SMTC reports Playing
                        // (not Stopped) and a following lock can pause again (WIN-DESKTOP-001).
                        self.set_playback_paused_synced(false, false);
                    }
                    self.desktop.paused_by_lock = false;
                }
                PlatformEvent::DisplayChanged => {
                    let mons = visible_monitors();
                    let w = &mut self.global_cfg.window;
                    let (nx, ny, nw, nh) =
                        clamp_rect_to_monitors(w.x, w.y, w.width, w.height, 480.0, 360.0, &mons);
                    w.x = nx;
                    w.y = ny;
                    w.width = nw;
                    w.height = nh;
                    let p = &mut self.global_cfg.desktop.pip_geometry;
                    let (px, py, pw, ph) =
                        clamp_rect_to_monitors(p.x, p.y, p.width, p.height, 260.0, 160.0, &mons);
                    p.x = px;
                    p.y = py;
                    p.width = pw;
                    p.height = ph;
                }
                PlatformEvent::NotificationClicked(route) => {
                    self.restore_main_window(ctx);
                    if let Some(vid) = route.strip_prefix("watch:")
                        && is_video_id(vid)
                    {
                        self.navigate(Route::Watch(vid.to_owned()), ctx);
                    }
                }
            }
        }
        if !acts.is_empty() {
            self.apply_actions(acts, ctx);
        }
        ctx.request_repaint();
    }

    pub(super) fn ensure_valid_audio_device(&mut self) {
        if self.selected_audio_device == "auto" {
            return;
        }
        if !self.audio_devices.is_empty()
            && !self
                .audio_devices
                .iter()
                .any(|d| d.name == self.selected_audio_device)
        {
            self.selected_audio_device = "auto".to_owned();
            self.global_cfg.desktop.preferred_audio_device = "auto".to_owned();
            if let Some(mpv) = &self.mpv {
                mpv.set_audio_device("auto");
            }
            self.status_note =
                Some("Previous audio device unavailable; switched to Autoselect.".into());
        }
    }

    pub(super) fn maybe_notify_new_sub_uploads(&mut self) {
        if self.safe_mode || self.lib.private_mode || !self.global_cfg.desktop.notifications_enabled
        {
            return;
        }
        if self.desktop.seen_sub_videos.is_empty() {
            for item in &self.lib.sub_feed {
                self.desktop.seen_sub_videos.insert(item.video_id.clone());
            }
            return;
        }
        let mut notified = 0usize;
        for item in &self.lib.sub_feed {
            if self.desktop.seen_sub_videos.insert(item.video_id.clone()) && notified < 2 {
                let route = format!("watch:{}", item.video_id);
                let is_live_or_premiere = item.duration.eq_ignore_ascii_case("LIVE")
                    || item.duration.eq_ignore_ascii_case("PREMIERE")
                    || item.duration.eq_ignore_ascii_case("UPCOMING");
                let (prefix, cat) = if is_live_or_premiere {
                    ("Live / Premiere", NotificationCategory::LivePremiere)
                } else {
                    ("New upload", NotificationCategory::NewUpload)
                };
                let _ = self.desktop.bridge.notify(
                    &format!("{prefix}: {}", item.channel_name),
                    &item.title,
                    &route,
                    cat,
                    &self.global_cfg.desktop,
                    self.lib.private_mode,
                );
                notified += 1;
            }
        }
    }

    pub(super) fn sync_desktop_outputs(&mut self, ctx: &egui::Context, minimized: bool) {
        let mode = self.presentation_mode(minimized);
        let title = if self.lib.private_mode {
            "yt-rs (Private Session)".to_owned()
        } else if let Some(w) = &self.watch {
            let prefix = if self.desktop.audio_only {
                "[Audio] "
            } else {
                ""
            };
            format!("{prefix}{} — yt-rs", w.details.title)
        } else {
            "yt-rs".to_owned()
        };
        if title != self.desktop.last_window_title {
            self.desktop.last_window_title.clone_from(&title);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }

        let actively_playing = self.playback.phase == PlaybackPhase::Playing && !self.status.paused;
        let awake = desired_awake_mode(
            mode,
            actively_playing,
            self.global_cfg.desktop.keep_display_awake,
            self.lib.background_playback || self.desktop.audio_only,
        );
        self.desktop.bridge.set_keep_awake(awake);

        let snap = if let Some(w) = &self.watch {
            MediaSnapshot {
                video_id: w.streams.video_id.clone(),
                title: w.details.title.clone(),
                channel: w.details.channel.clone(),
                playing: self.playback.phase == PlaybackPhase::Playing,
                loading: matches!(
                    self.playback.phase,
                    PlaybackPhase::Resolving
                        | PlaybackPhase::Loading
                        | PlaybackPhase::Buffering
                        | PlaybackPhase::Recovering
                ),
                // Genuine completion (mpv keep-open holds the last frame with the core
                // paused) must reach the taskbar as an explicit terminal signal; the
                // ordinary paused flag would otherwise pin a full determinate bar.
                ended: self.playback.phase == PlaybackPhase::Ended,
                paused: self.status.paused || self.playback.user_paused,
                duration_secs: self.status.duration,
                position_secs: self.status.time_pos,
                can_next: self.can_go_next_video(),
                can_prev: self.can_go_prev_video(),
                has_media: true,
                is_live: w.streams.is_live || w.details.is_live,
                private_mode: self.lib.private_mode,
                pip_active: self.desktop.pip_open,
                always_on_top: self.desktop.always_on_top,
            }
        } else {
            MediaSnapshot {
                private_mode: self.lib.private_mode,
                pip_active: self.desktop.pip_open,
                always_on_top: self.desktop.always_on_top,
                ..Default::default()
            }
        };
        self.desktop
            .bridge
            .sync_media(&snap, &self.global_cfg.desktop);
    }

    pub(super) fn handle_mouse_and_drops(&mut self, ctx: &egui::Context, acts: &mut Vec<UiAction>) {
        // Mouse Back / Forward buttons (Extra1 / Extra2) navigate routes cleanly.
        ctx.input(|i| {
            if i.pointer.button_pressed(PointerButton::Extra1) && self.hist_idx > 0 {
                acts.push(UiAction::Back);
            }
            if i.pointer.button_pressed(PointerButton::Extra2)
                && self.hist_idx + 1 < self.history.len()
            {
                acts.push(UiAction::Forward);
            }
        });

        // Drag-and-drop file handling with strict allowlist (never executes unknown files).
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            let path = file.path();
            if is_allowed_drop_file(path) {
                if let Some(s) = path.to_str() {
                    acts.push(UiAction::ImportLibraryFile(s.to_owned()));
                    self.status_note = Some(format!("Importing dropped file: {}", path.display()));
                }
            } else {
                self.record_error(crate::error::AppError::Parse(
                    "Rejected unsupported dropped file type (allowed: .json, .csv, .db, .ytdb)."
                        .into(),
                ));
            }
        }
    }

    pub(super) fn push_shortcut_action(&self, action: ShortcutAction, acts: &mut Vec<UiAction>) {
        let has_watch = self.watch.is_some();
        match action {
            ShortcutAction::NavBack => acts.push(UiAction::Back),
            ShortcutAction::NavForward => acts.push(UiAction::Forward),
            ShortcutAction::NextQueue => acts.push(UiAction::NextQueue),
            ShortcutAction::PrevQueue => acts.push(UiAction::PrevQueue),
            ShortcutAction::FocusSearch => acts.push(UiAction::FocusSearchBar),
            ShortcutAction::TogglePip => acts.push(UiAction::TogglePip),
            ShortcutAction::ToggleMiniPlayer => acts.push(UiAction::ToggleMiniPlayer),
            ShortcutAction::ToggleAudioOnly => acts.push(UiAction::ToggleAudioOnly),
            ShortcutAction::ToggleAlwaysOnTop => acts.push(UiAction::ToggleAlwaysOnTop),
            ShortcutAction::ToggleFullscreen => {
                if self.current_route().watch_id().is_some() {
                    acts.push(UiAction::ToggleFullscreen);
                }
            }
            ShortcutAction::PlayPause if has_watch => acts.push(UiAction::TogglePause),
            ShortcutAction::SeekBack5 if has_watch => acts.push(UiAction::SeekRelative(-5.0)),
            ShortcutAction::SeekForward5 if has_watch => acts.push(UiAction::SeekRelative(5.0)),
            ShortcutAction::SeekBack10 if has_watch => acts.push(UiAction::SeekRelative(-10.0)),
            ShortcutAction::SeekForward10 if has_watch => acts.push(UiAction::SeekRelative(10.0)),
            ShortcutAction::SeekStart if has_watch && self.status.seekable => {
                acts.push(UiAction::Seek(0.0));
            }
            ShortcutAction::SeekEnd
                if has_watch && self.status.seekable && self.status.duration > 5.0 =>
            {
                acts.push(UiAction::Seek((self.status.duration - 2.0).max(0.0)));
            }
            ShortcutAction::VolumeUp if has_watch => {
                acts.push(UiAction::SetVolume((self.volume + 5.0).min(100.0)));
            }
            ShortcutAction::VolumeDown if has_watch => {
                acts.push(UiAction::SetVolume((self.volume - 5.0).max(0.0)));
            }
            ShortcutAction::ToggleMute if has_watch => acts.push(UiAction::ToggleMute),
            ShortcutAction::ToggleCaptions => {
                if let Some(w) = &self.watch
                    && !w.streams.captions.is_empty()
                {
                    let next = if self.caption_track.is_some() {
                        None
                    } else {
                        Some(0)
                    };
                    acts.push(UiAction::SelectCaption(next));
                }
            }
            ShortcutAction::SpeedDown if has_watch => {
                acts.push(UiAction::SetSpeed((self.speed - 0.25).max(0.25)));
            }
            ShortcutAction::SpeedUp if has_watch => {
                acts.push(UiAction::SetSpeed((self.speed + 0.25).min(2.0)));
            }
            ShortcutAction::FrameBack if has_watch => acts.push(UiAction::FrameStep(false)),
            ShortcutAction::FrameForward if has_watch => acts.push(UiAction::FrameStep(true)),
            ShortcutAction::Screenshot if has_watch => acts.push(UiAction::TakeScreenshot),
            ShortcutAction::PrevChapter if has_watch => acts.push(UiAction::ChapterStep(false)),
            ShortcutAction::NextChapter if has_watch => acts.push(UiAction::ChapterStep(true)),
            _ => {}
        }
    }

    pub(super) fn capture_shortcut_rebind(&mut self, ctx: &egui::Context) -> bool {
        let Some(action) = self.desktop.rebind_action else {
            return false;
        };
        let mut captured = None;
        let mut cancel = false;
        ctx.input(|i| {
            if i.key_pressed(Key::Escape) {
                cancel = true;
                return;
            }
            for &key in REBINDABLE_KEYS {
                if i.key_pressed(key) {
                    captured = Some(KeyCombo {
                        key,
                        ctrl: i.modifiers.ctrl || i.modifiers.command,
                        alt: i.modifiers.alt,
                        shift: i.modifiers.shift,
                    });
                    break;
                }
            }
        });
        if cancel {
            self.desktop.rebind_action = None;
            return true;
        }
        if let Some(combo) = captured {
            self.desktop.shortcuts.set(action, combo);
            self.global_cfg.desktop.custom_shortcuts = self.desktop.shortcuts.to_overrides();
            self.desktop.bridge.sync_global_hotkeys(
                self.desktop
                    .shortcuts
                    .global_hotkey_specs(self.global_cfg.desktop.global_hotkeys_enabled),
            );
            self.save_global_config_now();
            self.desktop.rebind_action = None;
        }
        true
    }

    pub(super) fn draw_pip_viewport(
        &mut self,
        ctx: &egui::Context,
        tex_id: Option<egui::TextureId>,
        acts: &mut Vec<UiAction>,
    ) {
        if !self.desktop.pip_open || self.desktop.audio_only {
            self.desktop.last_pip_on_top = None;
            return;
        }
        let title = self
            .watch
            .as_ref()
            .filter(|_| !self.lib.private_mode)
            .map_or_else(
                || "yt-rs PiP".to_owned(),
                |w| format!("PiP — {}", w.details.title),
            );
        let overlay_title = self
            .watch
            .as_ref()
            .filter(|_| !self.lib.private_mode)
            .map_or_else(|| "yt-rs".to_owned(), |w| w.details.title.clone());
        let active_vid = self
            .current_route()
            .watch_id()
            .map(str::to_owned)
            .or_else(|| self.watch.as_ref().map(|w| w.streams.video_id.clone()));
        // Prefer an already-cached thumbnail (morph seed / queue entry) over a
        // fresh `hqdefault.jpg` fetch so the PiP placeholder is instant.
        let pip_placeholder = self
            .morph_seed
            .as_ref()
            .filter(|m| Some(&m.video_id) == active_vid.as_ref())
            .map(|m| m.thumb_url.clone())
            .filter(|u| !u.is_empty())
            .or_else(|| {
                self.lib
                    .queue_idx
                    .and_then(|idx| self.lib.queue.get(idx))
                    .map(|e| e.thumb_url.clone())
                    .filter(|u| !u.is_empty())
            });
        let mons = visible_monitors();
        let geom = &self.global_cfg.desktop.pip_geometry;
        let (cx, cy, cw, ch) =
            clamp_rect_to_monitors(geom.x, geom.y, geom.width, geom.height, 260.0, 160.0, &mons);
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_decorations(false)
            .with_inner_size([cw, ch])
            .with_min_inner_size([260.0, 160.0])
            .with_resizable(true);
        if self.global_cfg.desktop.pip_always_on_top {
            builder = builder.with_always_on_top();
        }
        if let (Some(x), Some(y)) = (cx, cy) {
            builder = builder.with_position([x, y]);
        }

        let pip_id = ViewportId::from_hash_of("yt-rs-pip-window");
        ctx.show_viewport_immediate(pip_id, builder, |pip_ui, _| {
            let pip_ctx = pip_ui.ctx().clone();
            let want_top = self.global_cfg.desktop.pip_always_on_top;
            if self.desktop.last_pip_on_top != Some(want_top) {
                self.desktop.last_pip_on_top = Some(want_top);
                let pip_level = if want_top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                };
                pip_ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(pip_level));
            }
            let pointer_inside = pip_ctx.input(|i| {
                let v = i.viewport();
                if v.close_requested() {
                    self.desktop.pip_open = false;
                }
                if let Some(r) = v.inner_rect {
                    self.global_cfg.desktop.pip_geometry.width = r.width();
                    self.global_cfg.desktop.pip_geometry.height = r.height();
                }
                if let Some(o) = v.outer_rect {
                    self.global_cfg.desktop.pip_geometry.x = Some(o.min.x);
                    self.global_cfg.desktop.pip_geometry.y = Some(o.min.y);
                }
                i.pointer.hover_pos().is_some() || i.pointer.any_down()
            });

            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::BLACK))
                .show(pip_ui, |ui| {
                    let full_rect = ui.available_rect_before_wrap();
                    let size = fit_aspect(full_rect.size(), self.status.width, self.status.height);
                    let video_rect = egui::Rect::from_center_size(full_rect.center(), size);
                    let ppp = ui.ctx().pixels_per_point();
                    let px = [(size.x * ppp).round() as i32, (size.y * ppp).round() as i32];
                    if px[0] > 0 && px[1] > 0 {
                        self.video_size_px = px;
                    }

                    let resp = ui.allocate_rect(full_rect, Sense::click_and_drag());
                    ui.painter().rect_filled(full_rect, 0.0, Color32::BLACK);
                    if let Some(id) = tex_id {
                        let uv =
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        ui.painter().image(id, video_rect, uv, Color32::WHITE);
                    } else if let Some(vid) = active_vid.as_deref().filter(|v| is_video_id(v))
                        && !self.neutral_video_load
                        && !self.playback.switching_quality
                        && !self.playback.recovering
                    {
                        let url = pip_placeholder.clone().unwrap_or_else(|| {
                            format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg")
                        });
                        self.thumbs.paint(ui, video_rect, &url, 0.0);
                    }

                    if resp.drag_started_by(PointerButton::Primary) {
                        pip_ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    } else if resp.double_clicked() {
                        acts.push(UiAction::ReturnToWatch);
                    } else if resp.clicked() {
                        acts.push(UiAction::TogglePause);
                    }
                    if self.global_cfg.desktop.scroll_wheel_volume && resp.hovered() {
                        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
                        if scroll_y.abs() >= 1.0 {
                            let step = if scroll_y > 0.0 { 5.0 } else { -5.0 };
                            acts.push(UiAction::SetVolume((self.volume + step).clamp(0.0, 100.0)));
                        }
                    }

                    let show = pointer_inside
                        || pip_ctx.egui_wants_keyboard_input()
                        || pip_ctx.input(|i| i.key_pressed(egui::Key::Tab));
                    let alpha = crate::ui::motion(ui, ui.scope_id().with("pip-controls"), show);
                    if alpha > 0.0 {
                        ui.set_style(pip_ctx.style_of(egui::Theme::Dark));
                        ui.set_opacity(alpha);
                        ui.spacing_mut().button_padding = vec2(5.0, 2.0);
                        ui.spacing_mut().interact_size.y = 22.0;
                        let bg = Color32::from_rgba_unmultiplied(12, 14, 18, 195);
                        let top_h = 30.0_f32.min(full_rect.height() * 0.35);
                        let bot_h = 36.0_f32.min(full_rect.height() * 0.35);
                        let top_rect = egui::Rect::from_min_max(
                            full_rect.min,
                            egui::pos2(full_rect.max.x, full_rect.min.y + top_h),
                        );
                        let bot_rect = egui::Rect::from_min_max(
                            egui::pos2(full_rect.min.x, full_rect.max.y - bot_h),
                            full_rect.max,
                        );
                        ui.painter().rect_filled(top_rect, 0.0, bg);
                        ui.painter().rect_filled(bot_rect, 0.0, bg);

                        let top_inner = top_rect.shrink2(vec2(6.0, 3.0));
                        let mut top_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(top_inner)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        top_ui.set_clip_rect(top_rect);
                        let drag_w = (top_inner.width() - 122.0).max(40.0);
                        let (drag_rect, drag_resp) = top_ui.allocate_exact_size(
                            vec2(drag_w, top_inner.height()),
                            Sense::click_and_drag(),
                        );
                        if drag_resp.drag_started_by(PointerButton::Primary) {
                            pip_ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }
                        let mut title_ui = top_ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(drag_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        title_ui.set_clip_rect(drag_rect);
                        title_ui.add(
                            egui::Label::new(
                                RichText::new(&overlay_title)
                                    .size(11.5)
                                    .color(Color32::from_gray(235)),
                            )
                            .truncate(),
                        );
                        if top_ui
                            .selectable_label(self.global_cfg.desktop.pip_always_on_top, "Pin")
                            .on_hover_text("Keep PiP window always on top")
                            .clicked()
                        {
                            acts.push(UiAction::SetPipAlwaysOnTop(
                                !self.global_cfg.desktop.pip_always_on_top,
                            ));
                        }
                        if top_ui
                            .small_button("Return")
                            .on_hover_text("Return to main window")
                            .clicked()
                        {
                            acts.push(UiAction::ReturnToWatch);
                        }
                        if top_ui
                            .small_button("X")
                            .on_hover_text("Close PiP")
                            .clicked()
                        {
                            acts.push(UiAction::TogglePip);
                        }

                        let bot_inner = bot_rect.shrink2(vec2(6.0, 4.0));
                        let mut bot_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(bot_inner)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        bot_ui.set_clip_rect(bot_rect);
                        if bot_ui
                            .small_button(if self.status.paused { "Play" } else { "Pause" })
                            .clicked()
                        {
                            acts.push(UiAction::TogglePause);
                        }
                        if bot_ui
                            .small_button(if self.status.muted { "Unmute" } else { "Mute" })
                            .clicked()
                        {
                            acts.push(UiAction::ToggleMute);
                        }
                        if self.status.duration > 1.0 && self.status.seekable {
                            let slider_w = (bot_inner.width() - 210.0).clamp(48.0, 260.0);
                            bot_ui.spacing_mut().slider_width = slider_w;
                            let mut pos = self.status.time_pos.clamp(0.0, self.status.duration);
                            let slider = bot_ui.add(
                                egui::Slider::new(&mut pos, 0.0..=self.status.duration)
                                    .show_value(false),
                            );
                            if slider.changed() {
                                acts.push(UiAction::ScrubSeek(pos));
                            }
                            if slider.drag_stopped() {
                                acts.push(UiAction::Seek(pos));
                            }
                        }
                        bot_ui.label(
                            RichText::new(format!(
                                "{}/{}",
                                fmt_time(self.status.time_pos),
                                fmt_time(self.status.duration)
                            ))
                            .size(10.5)
                            .color(Color32::from_gray(225)),
                        );

                        let grip_rect = egui::Rect::from_min_max(
                            full_rect.max - vec2(16.0, 16.0),
                            full_rect.max,
                        );
                        let grip_resp = ui.allocate_rect(grip_rect, Sense::click_and_drag());
                        if grip_resp.hovered() {
                            pip_ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                        }
                        if grip_resp.drag_started_by(PointerButton::Primary) {
                            pip_ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(
                                egui::ResizeDirection::SouthEast,
                            ));
                        }
                        let grip_stroke = egui::Stroke::new(1.2, Color32::from_gray(190));
                        ui.painter().line_segment(
                            [
                                egui::pos2(grip_rect.max.x - 10.0, grip_rect.max.y - 3.0),
                                egui::pos2(grip_rect.max.x - 3.0, grip_rect.max.y - 10.0),
                            ],
                            grip_stroke,
                        );
                        ui.painter().line_segment(
                            [
                                egui::pos2(grip_rect.max.x - 6.0, grip_rect.max.y - 3.0),
                                egui::pos2(grip_rect.max.x - 3.0, grip_rect.max.y - 6.0),
                            ],
                            grip_stroke,
                        );
                    }
                });
        });
    }

    pub(super) fn draw_close_dialog(&mut self, ctx: &egui::Context, acts: &mut Vec<UiAction>) {
        if !self.desktop.close_dialog_open {
            return;
        }
        egui::Window::new("Close yt-rs?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label("Choose whether to minimize yt-rs to the system tray or exit completely.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if self.global_cfg.desktop.tray_enabled
                        && ui.button("Minimize to Tray").clicked()
                    {
                        self.desktop.close_dialog_open = false;
                        self.hide_to_tray(ctx);
                    }
                    if ui
                        .button(RichText::new("Exit Completely").color(Color32::LIGHT_RED))
                        .clicked()
                    {
                        acts.push(UiAction::ConfirmExitApp);
                    }
                    if ui.button("Cancel").clicked() {
                        self.desktop.close_dialog_open = false;
                    }
                });
            });
    }

    pub(super) fn handle_desktop_action(
        &mut self,
        act: UiAction,
        ctx: &egui::Context,
    ) -> Option<UiAction> {
        match act {
            UiAction::TogglePip => self.toggle_pip(ctx),
            UiAction::ToggleMiniPlayer => self.toggle_mini_player(ctx),
            UiAction::ReturnToWatch | UiAction::ReturnToWatchMorph { .. } => {
                if let UiAction::ReturnToWatchMorph { from } = &act
                    && !self.global_cfg.desktop.reduced_motion
                    && let Some(vid) = self.watch.as_ref().map(|w| w.streams.video_id.clone())
                {
                    let is_audio = self.desktop.audio_only;
                    let thumb_url = if is_audio && is_video_id(&vid) {
                        format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg")
                    } else {
                        String::new()
                    };
                    self.exit_morph = None;
                    self.morph_seed = Some(super::state::MorphSeed {
                        video_id: vid,
                        thumb_url,
                        from: *from,
                        start_radius: if is_audio { 32.0 } else { 12.0 },
                        top_corners_only: !is_audio,
                        is_audio_mini: is_audio,
                        started: std::time::Instant::now(),
                        duration: crate::ui::MORPH_SECS,
                    });
                }
                self.desktop.pip_open = false;
                self.restore_main_window(ctx);
                if let Some(vid) = self.watch.as_ref().map(|w| w.streams.video_id.clone())
                    && self.current_route().watch_id().is_none()
                {
                    self.navigate(Route::Watch(vid), ctx);
                }
            }
            UiAction::ToggleAudioOnly => self.toggle_audio_only(),
            UiAction::ToggleAlwaysOnTop => {
                self.apply_always_on_top(!self.desktop.always_on_top, ctx);
            }
            UiAction::SetPipAlwaysOnTop(on) => {
                self.global_cfg.desktop.pip_always_on_top = on;
                self.save_global_config_now();
            }
            UiAction::FocusSearchBar => {
                self.desktop.focus_search_requested = true;
            }
            UiAction::PasteAndOpenLink => {
                if let Some(clip) = crate::platform::read_clipboard_text() {
                    let trimmed = clip.trim();
                    if parse_deep_link(trimmed).is_some() || parse_youtube_link(trimmed).is_some() {
                        self.open_target_string(trimmed, None, false, ctx);
                    } else {
                        self.status_note = Some(
                            "Clipboard does not contain a valid YouTube or yt-rs:// link.".into(),
                        );
                    }
                } else {
                    self.status_note = Some("Clipboard is empty or unavailable.".into());
                }
            }
            UiAction::ConfirmExitApp => self.request_clean_exit(ctx),
            UiAction::SetSmtcEnabled(on) => {
                self.global_cfg.desktop.smtc_enabled = on;
                self.desktop.bridge.apply_config(&self.global_cfg.desktop);
                self.save_global_config_now();
            }
            UiAction::SetTrayEnabled(on) => {
                self.global_cfg.desktop.tray_enabled = on;
                if !on && self.global_cfg.desktop.close_behavior == CloseBehavior::MinimizeToTray {
                    self.global_cfg.desktop.close_behavior = CloseBehavior::Exit;
                }
                self.desktop.bridge.apply_config(&self.global_cfg.desktop);
                self.save_global_config_now();
            }
            UiAction::SetCloseBehavior(behavior) => {
                self.global_cfg.desktop.close_behavior = behavior;
                self.save_global_config_now();
            }
            UiAction::SetTaskbarProgress(on) => {
                self.global_cfg.desktop.taskbar_progress = on;
                self.desktop.bridge.apply_config(&self.global_cfg.desktop);
                self.save_global_config_now();
            }
            UiAction::SetKeepDisplayAwake(on) => {
                self.global_cfg.desktop.keep_display_awake = on;
                self.save_global_config_now();
            }
            UiAction::SetPauseOnScreenLock(on) => {
                self.global_cfg.desktop.pause_on_screen_lock = on;
                self.save_global_config_now();
            }
            UiAction::SetScrollWheelVolume(on) => {
                self.global_cfg.desktop.scroll_wheel_volume = on;
                self.save_global_config_now();
            }
            UiAction::SetSingleInstance(on) => {
                self.global_cfg.desktop.single_instance = on;
                self.save_global_config_now();
                self.lib.storage_notice =
                    Some("Single-instance setting saved (applies fully on next launch).".into());
            }
            UiAction::SetGlobalHotkeysEnabled(on) => {
                self.global_cfg.desktop.global_hotkeys_enabled = on;
                self.desktop
                    .bridge
                    .sync_global_hotkeys(self.desktop.shortcuts.global_hotkey_specs(on));
                self.save_global_config_now();
            }
            UiAction::BeginShortcutRebind(id) => {
                self.desktop.rebind_action = ShortcutAction::from_id(&id);
            }
            UiAction::CancelShortcutRebind => {
                self.desktop.rebind_action = None;
            }
            UiAction::ResetShortcuts => {
                self.desktop.shortcuts.reset_defaults();
                self.desktop.rebind_action = None;
                self.global_cfg.desktop.custom_shortcuts.clear();
                self.desktop.bridge.sync_global_hotkeys(
                    self.desktop
                        .shortcuts
                        .global_hotkey_specs(self.global_cfg.desktop.global_hotkeys_enabled),
                );
                self.save_global_config_now();
            }
            UiAction::SetNotificationsEnabled(on) => {
                self.global_cfg.desktop.notifications_enabled = on;
                self.save_global_config_now();
            }
            UiAction::SetNotifyNewUploads(on) => {
                self.global_cfg.desktop.notify_new_uploads = on;
                self.save_global_config_now();
            }
            UiAction::SetNotifyLivePremieres(on) => {
                self.global_cfg.desktop.notify_live_premieres = on;
                self.save_global_config_now();
            }
            UiAction::SetNotifyBackgroundErrors(on) => {
                self.global_cfg.desktop.notify_background_errors = on;
                self.save_global_config_now();
            }
            UiAction::SetLaunchAtStartup(on) => match autostart::set_launch_at_startup(on) {
                Ok(()) => {
                    self.global_cfg.desktop.launch_at_startup = on;
                    self.desktop.startup_os_enabled = on;
                    self.save_global_config_now();
                    self.lib.storage_notice = Some(if on {
                        "Launch at startup enabled (HKCU Run).".into()
                    } else {
                        "Launch at startup disabled.".into()
                    });
                }
                Err(e) => self.lib.storage_notice = Some(format!("Startup setting failed: {e}")),
            },
            UiAction::SetStartMinimized(on) => {
                self.global_cfg.desktop.start_minimized = on;
                self.save_global_config_now();
            }
            UiAction::SetProtocolRegistered(on) => {
                let res = if on {
                    register_protocol()
                } else {
                    unregister_protocol()
                };
                match res {
                    Ok(()) => {
                        self.global_cfg.desktop.protocol_registered = on;
                        self.desktop.protocol_os_registered = on;
                        self.save_global_config_now();
                        self.lib.storage_notice = Some(if on {
                            "Registered yt-rs:// protocol handler (HKCU).".into()
                        } else {
                            "Unregistered yt-rs:// protocol handler.".into()
                        });
                    }
                    Err(e) => {
                        self.lib.storage_notice = Some(format!("Protocol handler error: {e}"));
                    }
                }
            }
            UiAction::SetDiscordRpcEnabled(on) => {
                self.global_cfg.desktop.discord_rpc_enabled = on;
                self.desktop.bridge.apply_config(&self.global_cfg.desktop);
                self.save_global_config_now();
            }
            UiAction::SetReducedMotion(on) => {
                self.global_cfg.desktop.reduced_motion = on;
                crate::ui::install_design(ctx, self.global_cfg.appearance, on);
                self.save_global_config_now();
            }
            UiAction::ExportDiagnostics => {
                let paths = self
                    .storage
                    .as_ref()
                    .map(|s| s.paths().clone())
                    .unwrap_or_else(crate::storage::StoragePaths::resolve);
                let hwdec_active = if self.status.hwdec_current.is_empty() {
                    "none"
                } else {
                    self.status.hwdec_current.as_str()
                };
                let video_codec = if self.status.video_codec.is_empty() {
                    "none"
                } else {
                    self.status.video_codec.as_str()
                };
                let input = crate::platform::logging::DiagnosticBundleInput {
                    logs_dir: &paths.logs_dir,
                    exports_dir: &paths.exports_dir,
                    storage_mode: self.portable_status.label(),
                    safe_mode: self.safe_mode,
                    hwdec_enabled: self.hwdec_on,
                    hwdec_active,
                    video_codec,
                    audio_device: &self.selected_audio_device,
                    buffer_profile: self.buffer_profile.label(),
                    power_mode: self.power_mode.label(),
                    private_mode: self.lib.private_mode,
                };
                match crate::platform::logging::export_diagnostic_bundle(&input) {
                    Ok(path) => {
                        self.lib.storage_notice = Some(format!(
                            "Exported sanitized diagnostics to {}",
                            path.display()
                        ));
                    }
                    Err(e) => {
                        self.lib.storage_notice = Some(format!("Diagnostic export failed: {e}"));
                    }
                }
            }
            UiAction::CheckForUpdates => {
                if !self.checking_updates {
                    if !self.global_cfg.updates.is_configured() {
                        self.update_status = Some(
                            "Updates are not configured for this build (no signed release endpoint set)."
                                .to_owned(),
                        );
                    } else {
                        self.checking_updates = true;
                        self.update_status = Some("Checking signed release manifest...".to_owned());
                        self.backend.check_updates(
                            self.global_cfg.updates.clone(),
                            crate::platform::version::APP_VERSION.to_owned(),
                            ctx,
                        );
                    }
                }
            }
            UiAction::SetUpdateChannel(ch) => {
                self.global_cfg.updates.channel = ch;
                self.save_global_config_now();
            }
            UiAction::SetUpdateAutoCheck(on) => {
                self.global_cfg.updates.auto_check = on;
                self.save_global_config_now();
            }
            other => return Some(other),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_mode_enforces_single_video_surface_and_awake_rules() {
        let main = resolve_presentation_mode(true, false, false, false, false, false);
        assert_eq!(main, PresentationMode::Main);
        assert!(main.shows_main_video() && !main.shows_pip_video());

        let pip = resolve_presentation_mode(true, false, true, false, false, false);
        assert_eq!(pip, PresentationMode::PictureInPicture);
        assert!(!pip.shows_main_video() && pip.shows_pip_video());

        let audio = resolve_presentation_mode(true, false, true, true, false, false);
        assert_eq!(audio, PresentationMode::BackgroundAudio);
        assert!(!audio.renders_video());

        assert_eq!(
            desired_awake_mode(PresentationMode::Main, true, true, true),
            AwakeMode::Display
        );
        assert_eq!(
            desired_awake_mode(PresentationMode::Main, false, true, true),
            AwakeMode::Off
        );
        assert_eq!(
            desired_awake_mode(PresentationMode::BackgroundAudio, true, true, true),
            AwakeMode::System
        );
        assert_eq!(
            desired_awake_mode(PresentationMode::PictureInPicture, true, false, false),
            AwakeMode::Off
        );
    }
}
