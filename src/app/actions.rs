use eframe::egui::{self, Key};

use crate::api::{
    RemoteTarget, SPONSOR_CATEGORIES, YouTubeLink, is_video_id, parse_sb_categories,
    parse_youtube_link, sanitize_external_https_url,
};
use crate::backend::BrowseTab;
use crate::platform::deeplink::{DeepLinkTarget, parse_deep_link};
use crate::storage::{AutoplayPolicy, QueueEntry, RepeatMode};
use crate::streams::net::PowerMode;
use crate::streams::quality::QualityMode;
use crate::ui::{LibrarySection, UiAction};

use super::state::{Route, YtApp};

pub fn parse_initial_route(args: &[String]) -> Route {
    if let Ok(env_route) = std::env::var("YT_ROUTE") {
        if let Some(section) = env_route.strip_prefix("library:") {
            let section = match section {
                "history" => Some(LibrarySection::History),
                "subscriptions" => Some(LibrarySection::Subscriptions),
                "playlists" => Some(LibrarySection::Playlists),
                "watchlater" => Some(LibrarySection::WatchLater),
                "favorites" => Some(LibrarySection::Favorites),
                "storage" => Some(LibrarySection::Storage),
                "desktop" => Some(LibrarySection::Desktop),
                _ => None,
            };
            if let Some(section) = section {
                return Route::Library(section);
            }
        }
        if let Some(q) = env_route.strip_prefix("search:") {
            return Route::Search(q.to_owned());
        }
        if let Some(DeepLinkTarget::Open(link)) = parse_deep_link(&env_route) {
            return link_route(link);
        }
        if let Some(link) = env_route
            .strip_prefix("watch:")
            .and_then(parse_youtube_link)
            .or_else(|| parse_youtube_link(&env_route))
        {
            return link_route(link);
        }
        let tab = match env_route.as_str() {
            "home" => Some(BrowseTab::Home),
            "subs" | "subscriptions" => Some(BrowseTab::Subscriptions),
            "music" => Some(BrowseTab::Music),
            "gaming" => Some(BrowseTab::Gaming),
            "live" => Some(BrowseTab::Live),
            "podcasts" => Some(BrowseTab::Podcasts),
            "history" => Some(BrowseTab::History),
            "watchlater" => Some(BrowseTab::WatchLater),
            _ => None,
        };
        if let Some(t) = tab {
            return Route::Feed(t);
        }
    }
    let joined = args.join(" ");
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        Route::Feed(BrowseTab::Home)
    } else if let Some(dl) = parse_deep_link(trimmed) {
        match dl {
            DeepLinkTarget::Open(link) => link_route(link),
            DeepLinkTarget::EnqueueVideo(_) => Route::Queue,
        }
    } else if let Some(link) = parse_youtube_link(trimmed) {
        link_route(link)
    } else {
        Route::Search(trimmed.to_owned())
    }
}

fn link_route(link: YouTubeLink) -> Route {
    match link {
        YouTubeLink::Video(link) if link.start.is_none() && link.playlist.is_none() => {
            Route::Watch(link.id)
        }
        YouTubeLink::Video(link) => Route::WatchLink(link),
        YouTubeLink::Remote(target) => Route::Remote(target, None),
    }
}

fn url_like(input: &str) -> bool {
    input.contains("://")
}

impl YtApp {
    fn save_appearance(&self) {
        if let Some(st) = &self.storage {
            st.send(crate::storage::StorageCmd::SaveGlobalConfig(
                self.global_cfg.clone(),
            ));
        }
    }

    pub(super) fn clear_suggestions(&mut self) {
        self.suggestion_request = self.suggestion_request.wrapping_add(1);
        self.suggestions.clear();
        self.backend.abort_suggestions();
    }

    /// Shared `OpenWatch` / `OpenWatchMorph` navigation: syncs the queue cursor
    /// and routes to the watch page.
    fn open_watch(&mut self, id: String, ctx: &egui::Context) {
        let next_idx = self
            .lib
            .queue
            .iter()
            .position(|queued| queued.video_id == id);
        if self.lib.queue_idx != next_idx {
            self.lib.queue_idx = next_idx;
            self.mark_queue_dirty();
        }
        self.navigate(Route::Watch(id), ctx);
    }

    pub(super) fn apply_actions(&mut self, acts: Vec<UiAction>, ctx: &egui::Context) {
        for act in acts {
            if self.safe_mode
                && matches!(act, UiAction::ToggleHwdec | UiAction::ToggleInterpolation)
            {
                continue;
            }
            if act.changes_persisted_setting() {
                self.mark_settings_dirty();
            }
            match act {
                UiAction::Appearance(prefs) => {
                    self.global_cfg.appearance = prefs;
                    crate::ui::install_design(ctx, prefs, self.global_cfg.desktop.reduced_motion);
                    self.save_appearance();
                }
                UiAction::ToggleSidebar => {
                    self.global_cfg.sidebar_visible = !self.global_cfg.sidebar_visible;
                    self.save_appearance();
                }
                UiAction::Back => self.go_back(ctx),
                UiAction::Forward => self.go_forward(ctx),
                UiAction::SelectTab(tab) => self.navigate(Route::Feed(tab), ctx),
                UiAction::EditSearch => {
                    self.clear_suggestions();
                    let query = self.search_input.trim();
                    if (2..=96).contains(&query.len())
                        && !url_like(query)
                        && parse_youtube_link(query).is_none()
                        && self.lib.snapshot_ready
                        && !self.lib.private_mode
                        && !self.lib.private_route
                    {
                        self.backend.fetch_suggestions(
                            self.suggestion_request,
                            query.to_owned(),
                            ctx,
                        );
                    }
                }
                UiAction::SubmitSearch(q) => {
                    self.clear_suggestions();
                    if let Some(link) = parse_youtube_link(&q) {
                        self.navigate(link_route(link), ctx);
                    } else if url_like(&q) {
                        self.record_error(crate::error::AppError::Parse(
                            tr!(phase6_unsupported_link).into(),
                        ));
                    } else {
                        self.navigate(Route::Search(q), ctx);
                    }
                }
                UiAction::RefreshBrowse => self.refresh_discovery(ctx),
                UiAction::LoadMoreBrowse => self.load_next_browse_page(ctx),
                UiAction::ApplyChip(chip) => self.apply_discovery_chip(chip, ctx),
                UiAction::SearchChannel {
                    channel_id,
                    params,
                    query,
                } => self.search_channel_videos(channel_id, params, query, ctx),
                UiAction::FilterSearch(filter) => self.change_search_filter(filter, None, ctx),
                UiAction::FilterSearchParams(params) => {
                    self.change_search_filter(crate::api::SearchFilter::All, params, ctx)
                }
                UiAction::OpenRemote(target) => self.navigate(Route::Remote(target, None), ctx),
                UiAction::OpenChannelTab(target, params) => {
                    self.navigate(Route::Remote(target, params), ctx)
                }
                UiAction::OpenExternalUrl(raw) => {
                    if let Some(clean) = sanitize_external_https_url(&raw) {
                        ctx.open_url(egui::OpenUrl::new_tab(clean));
                    } else {
                        self.record_error(crate::error::AppError::Parse(
                            "Blocked unsafe external URL.".into(),
                        ));
                    }
                }
                UiAction::OpenYouTubeInput(raw) => {
                    if let Some(link) = parse_youtube_link(&raw) {
                        self.navigate(link_route(link), ctx);
                    } else if raw.starts_with('#') {
                        self.navigate(Route::Search(raw), ctx);
                    }
                }
                UiAction::CopyText(txt) => ctx.copy_text(txt),
                UiAction::OpenQueue => self.navigate(Route::Queue, ctx),
                UiAction::Enqueue { video_id, next } => self.enqueue(video_id, next),
                UiAction::EnqueueCard { card, next } => {
                    let entry = QueueEntry {
                        video_id: card.id,
                        title: card.title,
                        channel_name: card.channel,
                        duration: card.duration,
                        thumb_url: card.thumbnail_url,
                        manual: true,
                        unavailable: card.unavailable,
                    };
                    self.enqueue_entry(entry, next);
                }
                UiAction::PlayRemotePlaylistFrom {
                    playlist_id,
                    start_video_id,
                } => self.play_remote_playlist_from(&playlist_id, &start_video_id, ctx),
                UiAction::RemotePlaylist(action) => {
                    if !self.loading_list
                        && let Route::Remote(RemoteTarget::Playlist(id), _) =
                            self.current_route().clone()
                    {
                        self.list_gen = self.list_gen.wrapping_add(1);
                        self.loading_list = true;
                        self.error = None;
                        self.backend
                            .collect_playlist(self.list_gen, id, action, ctx);
                    }
                }
                UiAction::PlayQueued(index) => self.play_queued(index, ctx),
                UiAction::PrevQueue => self.prev_queue_video(ctx),
                UiAction::NextQueue => self.play_next_video(ctx),
                UiAction::MoveQueued { index, up } => self.move_queued(index, up),
                UiAction::ReorderQueue { from, to } => self.reorder_queue(from, to),
                UiAction::RemoveQueued(index) => self.remove_queued(index),
                UiAction::ClearQueue => {
                    self.lib.queue.clear();
                    self.lib.queue_idx = None;
                    self.mark_queue_dirty();
                }
                UiAction::ShuffleQueue => self.shuffle_queue(),
                UiAction::CycleRepeatMode => {
                    self.lib.repeat_mode = self.lib.repeat_mode.cycle();
                    self.loop_enabled = self.lib.repeat_mode == RepeatMode::One;
                    if let Some(mpv) = &self.mpv {
                        mpv.set_loop_file(self.loop_enabled);
                    }
                    self.mark_queue_dirty();
                }
                UiAction::AutoplayQueue => self.lib.autoplay_queue = !self.lib.autoplay_queue,
                UiAction::SetAutoplayPolicy(policy) => {
                    self.lib.autoplay_policy = policy;
                    self.autoplay_next = matches!(
                        policy,
                        AutoplayPolicy::Related | AutoplayPolicy::QueueThenRelated
                    );
                    self.lib.autoplay_queue = policy != AutoplayPolicy::Off;
                }
                UiAction::SetPersistQueue(on) => {
                    self.lib.persist_queue = on;
                    self.mark_queue_dirty();
                }
                UiAction::CopyVideoLink { video_id, start } => {
                    if is_video_id(&video_id) {
                        let mut url = format!("https://www.youtube.com/watch?v={video_id}");
                        if let Some(seconds) = start {
                            url.push_str(&format!("&t={seconds}s"));
                        }
                        if crate::platform::write_clipboard_text(&url) {
                            self.status_note = Some(if start.is_some() {
                                "Copied link at current time.".into()
                            } else {
                                "Copied video link.".into()
                            });
                        } else {
                            ctx.copy_text(url);
                            self.status_note = Some("Could not access clipboard.".into());
                        }
                    }
                }
                UiAction::OpenVideoInBrowser(id) => {
                    if is_video_id(&id) {
                        let url = format!("https://www.youtube.com/watch?v={id}");
                        if !crate::platform::open_url_in_browser(&url) {
                            ctx.open_url(egui::OpenUrl::new_tab(url));
                            self.status_note = Some("Could not open browser.".into());
                        }
                    }
                }
                UiAction::SaveVideo { card, kind } => {
                    if is_video_id(&card.id) {
                        self.toggle_builtin_for_video(
                            kind,
                            &card.id,
                            &card.title,
                            &card.channel,
                            &card.duration,
                            &card.thumbnail_url,
                        );
                    }
                }
                UiAction::ToggleHwdec => {
                    self.hwdec_on = !self.hwdec_on;
                    if self.hwdec_on {
                        self.playback.hwdec_fallbacks = 0;
                        self.status.hwdec_fallbacks = 0;
                    }
                    if let Some(mpv) = &self.mpv {
                        mpv.set_hwdec(if self.hwdec_on { "auto-safe" } else { "no" });
                    }
                }
                UiAction::RetryWatch => {
                    if self.current_route().watch_id().is_some()
                        && self.playback.phase == crate::mpv::state::PlaybackPhase::Error
                        && !self.loading_watch
                    {
                        self.activate_route(self.current_route().clone(), ctx);
                    }
                }
                UiAction::OpenWatch(id) => self.open_watch(id, ctx),
                UiAction::OpenWatchMorph {
                    id,
                    thumb_url,
                    from,
                } => {
                    self.exit_morph = None;
                    if self.current_route().watch_id().is_none() {
                        self.last_origin_card =
                            Some((id.clone(), thumb_url.clone(), self.hist_idx));
                    }
                    self.pending_thumb_xfade = (!thumb_url.is_empty()).then(|| id.clone());
                    self.first_frame_fade = None;
                    if !self.global_cfg.desktop.reduced_motion {
                        self.morph_seed = Some(super::state::MorphSeed {
                            video_id: id.clone(),
                            thumb_url,
                            from,
                            start_radius: 6.0,
                            top_corners_only: false,
                            is_audio_mini: false,
                            started: std::time::Instant::now(),
                            duration: crate::ui::MORPH_SECS,
                        });
                    } else {
                        self.morph_seed = None;
                    }
                    self.open_watch(id, ctx);
                }
                UiAction::TogglePause => {
                    let next_paused = !self.playback.user_paused;
                    if next_paused {
                        self.flush_playback_progress(true);
                    }
                    self.playback.user_paused = next_paused;
                    if let Some(restore) = &mut self.playback.restore {
                        restore.paused = next_paused;
                    }
                    self.status.paused = next_paused;
                    if let Some(mpv) = &self.mpv {
                        mpv.set_paused(next_paused);
                    }
                    self.playback.sync_from_mpv(&self.status);
                    self.status.phase = self.playback.phase;
                }
                UiAction::Stop | UiAction::CloseMini => {
                    self.morph_seed = None;
                    self.exit_morph = None;
                    self.first_frame_fade = None;
                    self.pending_thumb_xfade = None;
                    self.flush_playback_progress(true);
                    if let Some(mpv) = &mut self.mpv {
                        mpv.stop();
                    }
                    self.playback.mark_stop();
                    self.neutral_video_load = false;
                    self.status.phase = self.playback.phase;
                    self.status.time_pos = 0.0;
                    self.status.duration = 0.0;
                    self.status.buffered_ranges.clear();
                    self.pending_autoplay = None;
                    self.abr_note = None;
                    self.status_note = Some("Stopped playback".to_owned());
                    if act == UiAction::CloseMini {
                        self.backend.abort_watch_group();
                        self.watch_gen = self.watch_gen.wrapping_add(1);
                        self.watch = None;
                        self.live_chat_open = false;
                        self.desktop.pip_open = false;
                    }
                }
                UiAction::ToggleMute => {
                    let next = !self.status.muted;
                    self.lib.muted_pref = next;
                    if let Some(mpv) = &self.mpv {
                        mpv.set_muted(next);
                    }
                }
                UiAction::SetVolume(vol) => {
                    if vol.is_finite() {
                        self.volume = vol.clamp(0.0, 100.0);
                        if let Some(mpv) = &self.mpv {
                            mpv.set_volume(self.volume);
                        }
                    }
                }
                UiAction::SetSpeed(sp) => {
                    if sp.is_finite() {
                        self.speed = sp.clamp(0.25, 2.0);
                        if let Some(mpv) = &self.mpv {
                            mpv.set_speed(self.speed);
                        }
                    }
                }
                UiAction::ToggleLoudnorm => {
                    self.loudnorm = !self.loudnorm;
                    if let Some(mpv) = &self.mpv {
                        mpv.set_loudnorm(self.loudnorm);
                    }
                }
                UiAction::ToggleLoop => {
                    self.loop_enabled = !self.loop_enabled;
                    self.lib.repeat_mode = if self.loop_enabled {
                        RepeatMode::One
                    } else if self.lib.repeat_mode == RepeatMode::One {
                        RepeatMode::Off
                    } else {
                        self.lib.repeat_mode
                    };
                    if let Some(mpv) = &self.mpv {
                        mpv.set_loop_file(self.loop_enabled);
                    }
                    self.mark_queue_dirty();
                }
                UiAction::ToggleAutoplay => {
                    self.autoplay_next = !self.autoplay_next;
                    self.lib.autoplay_policy = if self.autoplay_next {
                        AutoplayPolicy::QueueThenRelated
                    } else if self.lib.autoplay_queue {
                        AutoplayPolicy::QueueOrPlaylist
                    } else {
                        AutoplayPolicy::Off
                    };
                }
                UiAction::SelectToneMapping(tm) => {
                    self.tone_mapping = tm;
                    if let Some(mpv) = &self.mpv {
                        mpv.set_tone_mapping(tm);
                    }
                }
                UiAction::ToggleInterpolation => {
                    self.interpolation = !self.interpolation;
                    if let Some(mpv) = &self.mpv {
                        mpv.set_interpolation(self.interpolation);
                    }
                }
                UiAction::SelectAudioDevice(dev) => {
                    self.selected_audio_device = dev.clone();
                    self.global_cfg.desktop.preferred_audio_device = dev.clone();
                    if let Some(mpv) = &self.mpv {
                        mpv.set_audio_device(&dev);
                    }
                    self.save_global_config_now();
                }
                UiAction::RefreshAudioDevices => {
                    self.ensure_mpv();
                    if let Some(mpv) = &self.mpv {
                        self.audio_devices = mpv.audio_devices();
                    }
                    self.ensure_valid_audio_device();
                }
                UiAction::FrameStep(forward) => {
                    if self.watch.is_some() {
                        self.playback.user_paused = true;
                        if let Some(mpv) = &self.mpv {
                            mpv.set_paused(true);
                            mpv.frame_step(forward);
                        }
                        self.playback.sync_from_mpv(&self.status);
                        self.status.phase = self.playback.phase;
                    }
                }
                UiAction::TakeScreenshot => {
                    if let Some(w) = &self.watch {
                        let dir = crate::platform::screenshots_dir();
                        if let Err(e) = crate::platform::create_private_dir(&dir) {
                            self.status_note = Some(format!("Screenshot dir error: {e}"));
                            continue;
                        }
                        let stamp = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(0, |d| d.as_secs());
                        let path = dir.join(format!("yt-{}-{stamp}.png", w.streams.video_id));
                        if let Some(mpv) = &self.mpv {
                            match mpv.screenshot_to_file(&path) {
                                Ok(()) => {
                                    self.status_note =
                                        Some(format!("Saved screenshot: {}", path.display()));
                                }
                                Err(e) => {
                                    self.status_note = Some(format!("Screenshot failed: {e}"));
                                }
                            }
                        }
                    }
                }
                UiAction::ToggleStats => {
                    self.show_stats = !self.show_stats;
                }
                UiAction::SelectBufferProfile(profile) => {
                    self.buffer_user_pinned = true;
                    self.buffer_profile = profile;
                    if let Some(mpv) = &self.mpv {
                        mpv.set_buffer_profile(profile);
                    }
                    self.refresh_net_telemetry();
                    self.status_note = Some(format!("Buffer profile: {}", profile.label()));
                }
                UiAction::SelectPowerMode(pm) => {
                    self.power_mode = pm;
                    if !self.buffer_user_pinned {
                        self.buffer_profile = pm.default_buffer_profile();
                        if let Some(mpv) = &self.mpv {
                            mpv.set_buffer_profile(self.buffer_profile);
                        }
                        self.refresh_net_telemetry();
                    }
                    if pm == PowerMode::BatterySaver && self.interpolation {
                        self.interpolation = false;
                        if let Some(mpv) = &self.mpv {
                            mpv.set_interpolation(false);
                        }
                    }
                    if !self.quality_user_pinned
                        && !matches!(self.quality, QualityMode::Manual { .. } | QualityMode::Hls)
                    {
                        let next_q = match pm {
                            PowerMode::Balanced => QualityMode::Auto,
                            PowerMode::BatterySaver => QualityMode::BatterySaver,
                            PowerMode::MaxPerformance => QualityMode::BestAvailable,
                        };
                        if next_q != self.quality {
                            self.abr.reset_for_video();
                            self.abr_max_height = None;
                            self.abr_note = None;
                            let keep_pos =
                                (self.status.time_pos > 1.0).then_some(self.status.time_pos);
                            if self.watch.is_some() {
                                self.load_stream_quality(next_q, keep_pos, true, false);
                            } else {
                                self.quality = next_q;
                                self.effective_quality = next_q;
                            }
                        }
                    }
                    self.status_note = Some(format!("Power profile: {}", pm.label()));
                }
                UiAction::Seek(pos) => {
                    if self.status.seekable
                        && !self.watch.as_ref().is_some_and(|w| w.streams.is_live)
                    {
                        self.issue_seek_mode(pos, true);
                    }
                }
                UiAction::ScrubSeek(pos) => {
                    if self.status.seekable
                        && !self.watch.as_ref().is_some_and(|w| w.streams.is_live)
                        && self.last_scrub_seek.elapsed() >= std::time::Duration::from_millis(120)
                    {
                        self.issue_seek_mode(pos, false);
                        self.last_scrub_seek = std::time::Instant::now();
                    }
                }
                UiAction::SeekRelative(delta) => {
                    if self.status.seekable
                        && self.status.duration > 0.0
                        && !self.watch.as_ref().is_some_and(|w| w.streams.is_live)
                    {
                        self.issue_seek_relative(delta);
                    }
                }
                UiAction::ToggleFullscreen => {
                    self.fullscreen = !self.fullscreen;
                    self.fullscreen_seq = self.fullscreen_seq.wrapping_add(1);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
                }
                UiAction::SelectQuality(q) => {
                    self.quality_user_pinned = true;
                    self.abr.reset_for_video();
                    self.abr_max_height = None;
                    self.abr_note = None;
                    self.quick_recoveries = 0;
                    self.last_recovery_at = None;
                    let keep_pos = (self.status.time_pos > 1.0).then_some(self.status.time_pos);
                    self.load_stream_quality(q, keep_pos, true, false);
                }
                UiAction::SaveAudioPreference => {
                    self.lib.audio_lang_pref = self.audio_lang.clone();
                }
                UiAction::UndoSponsorSkip => {
                    if let Some(position) = self.last_sponsor_skip.take() {
                        if let Some(seg) = self
                            .sponsor_segments
                            .iter()
                            .find(|s| position >= s.start - 0.5 && position <= s.end)
                        {
                            self.sb_undo_span = Some((seg.start, seg.end));
                        }
                        self.issue_seek_absolute(position);
                        self.sponsor_note = None;
                    }
                }
                UiAction::GoLive => {
                    if self.status.seekable
                        && self.watch.as_ref().is_some_and(|w| w.streams.is_live)
                        && let Some(range) = self.status.buffered_ranges.last()
                    {
                        let target = (range.end - 0.5).max(range.start);
                        self.issue_seek_absolute(target);
                    }
                }
                UiAction::LoadMoreRelated => self.fetch_more_related(ctx),
                UiAction::SelectAudioLang(lang) => {
                    self.audio_lang = lang;
                    let keep_pos = (self.status.time_pos > 1.0).then_some(self.status.time_pos);
                    self.load_stream_quality(self.quality, keep_pos, true, false);
                }
                UiAction::SelectCaption(track) => self.select_caption(track, ctx),
                UiAction::SelectCaptionTranslated { track, tlang } => {
                    self.select_caption_translated(Some(track), tlang, ctx)
                }
                UiAction::SetSubFontScale(scale) => {
                    if scale.is_finite() {
                        self.lib.sub_font_scale = scale.clamp(0.6, 2.0);
                    }
                }
                UiAction::SetSubBottomMargin(margin) => {
                    if margin.is_finite() {
                        self.lib.sub_bottom_margin = margin.clamp(4.0, 160.0);
                    }
                }
                UiAction::SetSubBgAlpha(alpha) => {
                    self.lib.sub_bg_alpha = alpha;
                }
                UiAction::CopyTranscript { with_timestamps } => {
                    if !self.caption_cues.is_empty() {
                        let text = self
                            .caption_cues
                            .iter()
                            .map(|c| {
                                if with_timestamps {
                                    format!(
                                        "[{}] {}",
                                        crate::ui::fmt_time(c.start_ms as f64 / 1000.0),
                                        c.text
                                    )
                                } else {
                                    c.text.clone()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        ctx.copy_text(text);
                        self.status_note = Some("Transcript copied to clipboard.".into());
                    }
                }
                UiAction::ChapterStep(forward) => self.step_chapter(forward),
                UiAction::ToggleSponsorBlock => {
                    self.sponsor_skip = !self.sponsor_skip;
                    self.sponsor_note = None;
                    if self.sponsor_skip {
                        self.fetch_sponsor_for_current(ctx);
                    } else {
                        self.backend.cancel_sponsor_segments();
                    }
                }
                UiAction::ToggleSbCategory(cat) => {
                    if SPONSOR_CATEGORIES.contains(&cat.as_str()) {
                        let mut cur = parse_sb_categories(&self.lib.sb_categories);
                        if cur.contains(&cat) {
                            if cur.len() > 1 {
                                cur.retain(|c| c != &cat);
                            }
                        } else {
                            cur.push(cat);
                        }
                        self.lib.sb_categories = cur.join(",");
                        self.skipped_segments.clear();
                        self.sponsor_segments.clear();
                        self.fetch_sponsor_for_current(ctx);
                    }
                }
                UiAction::ToggleSbExcludeCurrentChannel => {
                    if let Some(cid) = self
                        .watch
                        .as_ref()
                        .map(|w| w.details.channel_id.clone())
                        .filter(|id| crate::api::is_channel_id(id))
                    {
                        if let Some(pos) =
                            self.lib.sb_excluded_channels.iter().position(|c| c == &cid)
                        {
                            self.lib.sb_excluded_channels.remove(pos);
                            self.fetch_sponsor_for_current(ctx);
                        } else if self.lib.sb_excluded_channels.len() < 256 {
                            self.lib.sb_excluded_channels.push(cid);
                            self.sponsor_segments.clear();
                            self.sponsor_note = None;
                            self.backend.cancel_sponsor_segments();
                        }
                    }
                }
                UiAction::SetRydEnabled(on) => {
                    self.lib.ryd_enabled = on;
                    if on {
                        self.fetch_enrichments_for_current(ctx);
                    } else {
                        self.ryd_votes = None;
                    }
                }
                UiAction::SetDeArrowEnabled(on) => {
                    self.lib.dearrow_enabled = on;
                    if on {
                        self.fetch_enrichments_for_current(ctx);
                    } else {
                        self.dearrow_info = None;
                    }
                }
                UiAction::ToggleDeArrowOriginal => {
                    self.dearrow_show_original = !self.dearrow_show_original;
                }
                UiAction::ToggleLiveChat => {
                    self.live_chat_open = !self.live_chat_open;
                    if self.live_chat_open {
                        if let (Some(tok), Some(vid)) = (
                            self.live_chat_token.clone(),
                            self.watch.as_ref().map(|w| w.streams.video_id.clone()),
                        ) {
                            self.live_chat_due = None;
                            self.backend.fetch_live_chat(self.watch_gen, vid, tok, ctx);
                        }
                    } else {
                        self.live_chat_due = None;
                        self.backend.abort_live_chat();
                    }
                }
                UiAction::SortComments(token) => self.sort_comments(token, ctx),
                UiAction::ToggleExpandComment(id) => {
                    if !self.expanded_comments.remove(&id) && self.expanded_comments.len() < 256 {
                        self.expanded_comments.insert(id);
                    }
                    self.comment_heights.clear();
                }
                UiAction::LoadMoreComments => self.fetch_more_comments(ctx),
                UiAction::LoadReplies { parent, token } => self.fetch_replies(parent, token, ctx),
                UiAction::HideReplies => self.hide_replies(),
                UiAction::AccountPerform(kind) => {
                    let vid = self.watch.as_ref().map(|w| w.streams.video_id.clone());
                    self.backend.perform_account_action(vid, kind, ctx);
                }
                UiAction::SignIn => {
                    if !self.signing_in {
                        self.signing_in = true;
                        self.backend.spawn_login(ctx);
                    }
                }
                UiAction::SignOut => {
                    self.account_epoch = self.backend.sign_out();
                    self.account_name = None;
                    self.reset_account_session_ui();
                    let route = self.current_route().clone();
                    self.activate_route(route, ctx);
                }
                other => {
                    if let Some(unhandled) = self.handle_desktop_action(other, ctx) {
                        self.handle_library_action(unhandled, ctx);
                    }
                }
            }
        }
    }

    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context, acts: &mut Vec<UiAction>) {
        if self.capture_shortcut_rebind(ctx) {
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut close_dialog = false;
        let mut matched_actions = Vec::new();
        let mut seek_pct = None;
        let mut exit_fullscreen = false;
        ctx.input(|i| {
            if i.key_pressed(Key::Escape) {
                if self.desktop.close_dialog_open {
                    close_dialog = true;
                } else if self.fullscreen {
                    exit_fullscreen = true;
                }
                return;
            }
            matched_actions = self.desktop.shortcuts.match_pressed(i);
            if self.watch.is_some()
                && self.status.seekable
                && self.status.duration > 1.0
                && !self.watch.as_ref().is_some_and(|w| w.streams.is_live)
            {
                for (key, pct) in [
                    (Key::Num0, 0.0),
                    (Key::Num1, 0.1),
                    (Key::Num2, 0.2),
                    (Key::Num3, 0.3),
                    (Key::Num4, 0.4),
                    (Key::Num5, 0.5),
                    (Key::Num6, 0.6),
                    (Key::Num7, 0.7),
                    (Key::Num8, 0.8),
                    (Key::Num9, 0.9),
                ] {
                    if i.key_pressed(key) && !i.modifiers.ctrl && !i.modifiers.alt {
                        seek_pct = Some(pct);
                    }
                }
            }
        });
        if close_dialog {
            self.desktop.close_dialog_open = false;
        }
        if exit_fullscreen {
            acts.push(UiAction::ToggleFullscreen);
        }
        for action in matched_actions {
            self.push_shortcut_action(action, acts);
        }
        if let Some(pct) = seek_pct {
            acts.push(UiAction::Seek(self.status.duration * pct));
        }
    }
}
