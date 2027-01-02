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

use super::state::{Route, YtApp, seek_kind_allowed, seek_target_allowed};

pub fn parse_initial_route(args: &[String]) -> Route {
    if let Ok(env_route) = std::env::var("YT_ROUTE") {
        if let Some(section) = env_route.strip_prefix("library:") {
            let section = match section {
                "history" => Some(LibrarySection::History),
                "subscriptions" => Some(LibrarySection::Subscriptions),
                "playlists" => Some(LibrarySection::Playlists),
                "watchlater" => Some(LibrarySection::WatchLater),
                "favorites" => Some(LibrarySection::Favorites),
                "downloads" => Some(LibrarySection::Downloads),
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
        YouTubeLink::Video(link) if link.is_short => Route::Shorts(link.id),
        YouTubeLink::Video(link) if link.start.is_none() && link.playlist.is_none() => {
            Route::Watch(link.id)
        }
        YouTubeLink::Video(link) => Route::WatchLink(link),
        YouTubeLink::Remote(target) => Route::Remote(target, None),
    }
}

fn video_share_url(route: &Route, id: &str, start: Option<u64>) -> String {
    let short = matches!(route, Route::Shorts(active) if active == id);
    match (short, start) {
        (true, Some(t)) => format!("https://www.youtube.com/shorts/{id}?t={t}s"),
        (true, None) => format!("https://www.youtube.com/shorts/{id}"),
        (false, Some(t)) => format!("https://www.youtube.com/watch?v={id}&t={t}s"),
        (false, None) => format!("https://www.youtube.com/watch?v={id}"),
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

    /// Collect ordered Shorts cards from the active source view if `id` is a Short.
    pub(super) fn collect_shorts_context(&self, id: &str) -> Option<Vec<crate::api::VideoCard>> {
        fn collect(entries: &[crate::api::FeedEntry], out: &mut Vec<crate::api::VideoCard>) {
            for e in entries {
                match e {
                    crate::api::FeedEntry::Short(c) => out.push(c.clone()),
                    crate::api::FeedEntry::Video(c) if c.is_short => out.push(c.clone()),
                    crate::api::FeedEntry::ShortsShelf(s) => {
                        out.extend(s.videos.iter().cloned());
                    }
                    crate::api::FeedEntry::Shelf(s) => collect(&s.entries, out),
                    _ => {}
                }
            }
        }
        let cards: Vec<crate::api::VideoCard> = match self.current_route() {
            Route::Feed(_) if !self.discovery.page.entries.is_empty() => {
                let mut out = Vec::new();
                collect(&self.discovery.page.entries, &mut out);
                out
            }
            Route::Feed(_) => self
                .feed_cards
                .iter()
                .filter(|c| c.is_short)
                .cloned()
                .collect(),
            Route::Search(_) if !self.discovery.page.entries.is_empty() => {
                let mut out = Vec::new();
                collect(&self.discovery.page.entries, &mut out);
                out
            }
            Route::Search(_) => self
                .search_cards
                .iter()
                .filter(|c| c.is_short)
                .cloned()
                .collect(),
            Route::Remote(RemoteTarget::Channel(_), _)
                if !self.discovery.page.entries.is_empty() =>
            {
                let mut out = Vec::new();
                collect(&self.discovery.page.entries, &mut out);
                out
            }
            Route::Remote(_, _) => self
                .discovery
                .page
                .videos
                .iter()
                .filter(|c| c.is_short)
                .cloned()
                .collect(),
            // Dedicated Shorts feed: the whole ordered, growing feed is the
            // player context — stepping through it continues the feed.
            Route::ShortsFeed => self.shorts_feed.entries.clone(),
            // Google account library: the Liked-videos session's own shorts
            // (structurally classified by upstream metadata) form the finite
            // player context — opening a liked Short steps through the liked
            // list in its exact upstream order (legitimate repeats
            // preserved), and a liked normal video routes to Watch as usual.
            Route::AccountLikedVideos => self
                .account_liked
                .entries
                .iter()
                .filter(|c| c.is_short)
                .cloned()
                .collect(),
            Route::AccountPlaylists => Vec::new(),
            Route::Watch(_) | Route::WatchLink(_) => self
                .watch
                .as_ref()
                .map(|w| {
                    if !w.details.related_entries.is_empty() {
                        let mut out = Vec::new();
                        collect(&w.details.related_entries, &mut out);
                        out
                    } else {
                        w.details
                            .related
                            .iter()
                            .filter(|c| c.is_short)
                            .cloned()
                            .collect()
                    }
                })
                .unwrap_or_default(),
            Route::Shorts(_) => self.shorts.context.clone(),
            Route::Queue | Route::Library(_) => Vec::new(),
        };
        cards.iter().any(|c| c.id == id).then_some(cards)
    }

    fn current_shorts_snapshot(&self) -> crate::ui::ShortsSnapshot {
        let card = self.shorts.current_card();
        let details = self.watch.as_ref().map(|w| &w.details);
        let active_id = self
            .current_route()
            .watch_id()
            .map(str::to_owned)
            .or_else(|| card.map(|c| c.id.clone()))
            .unwrap_or_default();
        let thumb_url = card
            .map(|c| c.thumbnail_url.as_str())
            .filter(|u| !u.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if is_video_id(&active_id) {
                    format!("https://i.ytimg.com/vi/{active_id}/hqdefault.jpg")
                } else {
                    String::new()
                }
            });
        crate::ui::ShortsSnapshot {
            title: details
                .map(|d| d.title.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| card.map(|c| c.title.clone()))
                .unwrap_or_default(),
            channel: details
                .map(|d| d.channel.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| card.map(|c| c.channel.clone()))
                .unwrap_or_default(),
            channel_avatar: details
                .map(|d| d.channel_avatar.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| card.map(|c| c.channel_avatar.clone()))
                .unwrap_or_default(),
            views: details
                .map(|d| d.views.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| card.map(|c| c.meta.clone()))
                .unwrap_or_default(),
            likes: details.map(|d| d.likes.clone()).unwrap_or_default(),
            thumb_url,
            is_liked: self.account_rating.liked_flag(),
            dislike_label: self
                .ryd_votes
                .as_ref()
                .filter(|_| self.lib.ryd_enabled)
                .map(|r| r.dislikes.to_string()),
            is_saved: self.lib.current_flags.in_favorites || self.lib.current_flags.in_watch_later,
        }
    }

    fn step_shorts(&mut self, direction: i8, ctx: &egui::Context) {
        if !matches!(self.current_route(), Route::Shorts(_)) {
            return;
        }
        let snap = self.current_shorts_snapshot();
        let reduced = self.global_cfg.desktop.reduced_motion;
        if let Some(next_id) = self
            .shorts
            .step(direction, snap, reduced, std::time::Instant::now())
        {
            crate::ui::close_shorts_popup(ctx);
            let route = Route::Shorts(next_id);
            if let Some(slot) = self.history.get_mut(self.hist_idx) {
                *slot = route.clone();
            } else {
                self.history.push(route.clone());
                self.hist_idx = self.history.len() - 1;
            }
            self.activate_route(route, ctx);
            // Dedicated Shorts feed: automatically retrieve more
            // recommendations when a feed-sourced player approaches the end
            // of the available list (self-guarded; page contexts never fire).
            self.maybe_extend_shorts_feed(ctx);
        }
    }

    /// Shared `OpenWatch` / `OpenWatchMorph` navigation: syncs the queue cursor
    /// and routes Shorts cards to `Route::Shorts`, normal videos to `Route::Watch`.
    fn open_watch(&mut self, id: String, ctx: &egui::Context) {
        // Dedicated Shorts feed: a Short opened from the feed route makes
        // the feed itself the player context (auto-extending near the end);
        // every page source keeps its exact finite behavior.
        let from_shorts_feed = matches!(self.current_route(), Route::ShortsFeed)
            || (matches!(self.current_route(), Route::Shorts(_)) && self.shorts.feed_sourced);
        if let Some(cards) = self.collect_shorts_context(&id) {
            self.shorts.load_context(cards, &id);
            self.shorts.feed_sourced = from_shorts_feed;
            self.morph_seed = None;
            self.exit_morph = None;
            self.navigate(Route::Shorts(id), ctx);
            return;
        }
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
                // Dedicated Shorts feed: opens the immersive Shorts player
                // directly (no-op if already watching the feed-sourced player).
                UiAction::OpenShortsFeed => {
                    if !(matches!(self.current_route(), Route::Shorts(_))
                        && self.shorts.feed_sourced)
                    {
                        self.navigate(Route::ShortsFeed, ctx);
                    }
                }
                // Google account library: the sidebar's account destinations
                // (disabled until the frontend phase — the actions are the
                // integration contract, mirroring `OpenShortsFeed`).
                UiAction::OpenAccountPlaylists => {
                    self.navigate(Route::AccountPlaylists, ctx);
                }
                UiAction::OpenAccountLikedVideos => {
                    self.navigate(Route::AccountLikedVideos, ctx);
                }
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
                UiAction::RefreshBrowse => {
                    // Signed-out Home Feed Part B2: an explicit refresh wants
                    // fresh personalized content — bypass the recommendation
                    // cache so the guest build refetches.
                    self.invalidate_guest_feed_cache();
                    self.refresh_discovery(ctx);
                }
                UiAction::LoadMoreBrowse => self.load_next_browse_page(ctx),
                UiAction::RetryBrowse => {
                    self.discovery.failed_continuation = None;
                    // Signed-out Home Feed Part B2: a failed guest pagination
                    // step retries through the same Load-more path.
                    self.guest_feed_retry_clear();
                    self.load_next_browse_page(ctx);
                }
                // Dedicated Shorts feed: re-arm the failed seed/page through
                // the same genuine token (see `app::shorts_feed`).
                UiAction::RetryShortsFeed => self.retry_shorts_feed(ctx),
                // Google account library: paginate and re-arm failed pages through
                // genuine upstream tokens (see `app::account_library`).
                UiAction::LoadMoreAccountPlaylists => self.account_playlists_load_more(ctx),
                UiAction::LoadMoreAccountLikedVideos => self.account_liked_load_more(ctx),
                UiAction::RetryAccountPlaylists => self.retry_account_playlists(ctx),
                UiAction::RetryAccountLikedVideos => self.retry_account_liked(ctx),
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
                        mpv.set_loop_file(self.effective_loop_file());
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
                        let url = video_share_url(self.current_route(), &video_id, start);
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
                        let url = video_share_url(self.current_route(), &id, None);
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
                UiAction::ShortsPrev => self.step_shorts(-1, ctx),
                UiAction::ShortsNext => self.step_shorts(1, ctx),
                UiAction::ShortsToggleComments => {
                    self.shorts.comments_open = !self.shorts.comments_open;
                }
                UiAction::ShortsToggleLoop => {
                    self.shorts.local_loop = !self.shorts.local_loop;
                    if let Some(mpv) = &self.mpv {
                        mpv.set_loop_file(self.effective_loop_file());
                    }
                }
                UiAction::OpenWatch(id) => self.open_watch(id, ctx),
                UiAction::OpenWatchMorph {
                    id,
                    thumb_url,
                    from,
                } => {
                    let (from,start_radius)=self.exit_morph.take()
                        .filter(|e| matches!(&e.target,super::state::ExitMorphTarget::Card {video_id} if *video_id==id))
                        .and_then(|_|crate::ui::motion::last_surface(ctx))
                        .unwrap_or((from,6.0));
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
                            start_radius,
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
                        mpv.set_loop_file(self.effective_loop_file());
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
                    // D4B.1: gate on broadcast kind (+ DVR range validation),
                    // not legacy `is_live` — archived broadcasts seek like
                    // finite videos; active DVR seeks only inside mpv's
                    // reported seekable ranges.
                    if self.status.seekable
                        && self.watch.as_ref().is_some_and(|w| {
                            seek_target_allowed(
                                &w.streams,
                                self.status.seekable,
                                &self.status.buffered_ranges,
                                pos,
                            )
                        })
                    {
                        self.issue_seek_mode(pos, true);
                    }
                }
                UiAction::ScrubSeek(pos) => {
                    if self.status.seekable
                        && self.watch.as_ref().is_some_and(|w| {
                            seek_target_allowed(
                                &w.streams,
                                self.status.seekable,
                                &self.status.buffered_ranges,
                                pos,
                            )
                        })
                        && self.last_scrub_seek.elapsed() >= std::time::Duration::from_millis(120)
                    {
                        self.issue_seek_mode(pos, false);
                        self.last_scrub_seek = std::time::Instant::now();
                    }
                }
                UiAction::SeekRelative(delta) => {
                    if self.status.seekable
                        && self.status.duration > 0.0
                        && self.watch.as_ref().is_some_and(|w| {
                            seek_target_allowed(
                                &w.streams,
                                self.status.seekable,
                                &self.status.buffered_ranges,
                                (self.status.time_pos + delta).max(0.0),
                            )
                        })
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
                UiAction::SetDefaultVideoQuality(q) => {
                    self.lib.normal_quality_pref = q.into();
                }
                UiAction::SetDefaultShortsQuality(q) => {
                    self.lib.shorts_quality_pref = q.into();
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
                        && self
                            .watch
                            .as_ref()
                            .is_some_and(|w| w.streams.is_active_live)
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
                    // FP4.6C: show the mutation's target optimistically while it is
                    // in flight; the confirmed result (or the preserved previous
                    // state on failure) settles it in `AccountActionDone`.
                    if let Some(cid) = match &kind {
                        crate::api::AccountActionKind::SubscribeChannel(cid) => {
                            Some((cid.clone(), true))
                        }
                        crate::api::AccountActionKind::UnsubscribeChannel(cid) => {
                            Some((cid.clone(), false))
                        }
                        _ => None,
                    } {
                        self.account_subs.mark_pending(&cid.0, cid.1);
                    }
                    let vid = self.watch.as_ref().map(|w| w.streams.video_id.clone());
                    // FP4.6D: rating mutations carry the optimistic pending target
                    // with the known from-state (the honest post-success count
                    // delta settles from it). One rating mutation is in flight at
                    // a time — a duplicate (double click, re-click before the
                    // settle) is dropped so a settled result re-arms the button —
                    // and a target the account already holds is redundant: no
                    // request (never double-increment an already-liked video, never
                    // double-decrement an unrated one).
                    let rating_target = match &kind {
                        crate::api::AccountActionKind::Like => {
                            Some(crate::api::AccountRating::Liked)
                        }
                        crate::api::AccountActionKind::RemoveLike => {
                            Some(crate::api::AccountRating::Unrated)
                        }
                        crate::api::AccountActionKind::Dislike => {
                            Some(crate::api::AccountRating::Disliked)
                        }
                        _ => None,
                    };
                    if let Some(to) = rating_target {
                        if self.account_rating.has_pending()
                            || self.account_rating.shown() == Some(to)
                        {
                            // In flight or redundant — dropped locally with no
                            // request (the settled mutation re-arms the control).
                        } else if let Some(video) = vid.as_deref() {
                            let from = self.account_rating.shown();
                            self.account_rating.mark_pending(video, from, to);
                            self.backend.perform_account_action(vid, kind, ctx);
                        } else {
                            self.backend.perform_account_action(vid, kind, ctx);
                        }
                    } else {
                        self.backend.perform_account_action(vid, kind, ctx);
                    }
                }
                // Account playlist management (backend + application state;
                // the dialogs and menus are the frontend phase): each route
                // through the guarded app-state methods — guest / private
                // sessions, invalid ids and duplicate in-flight writes are
                // dropped there before any request is made.
                UiAction::AccountCreatePlaylist { title, privacy } => {
                    self.create_account_playlist(&title, privacy, ctx);
                }
                UiAction::AccountAddVideoToPlaylist {
                    playlist_id,
                    video_id,
                } => {
                    self.add_video_to_account_playlist(&playlist_id, &video_id, ctx);
                }
                UiAction::AccountRemovePlaylistItem {
                    playlist_id,
                    set_video_id,
                } => {
                    self.remove_account_playlist_item(&playlist_id, &set_video_id, ctx);
                }
                // Account playlist management Part 2 (backend + application
                // state; the dialogs and menus are the frontend phase): the
                // rename, the explicit deletion action and the Liked-videos
                // removal each route through their guarded app-state
                // methods — guest / private sessions, system playlist
                // families, invalid input and duplicate in-flight writes are
                // dropped there before any request is made.
                UiAction::AccountRenamePlaylist { playlist_id, title } => {
                    self.rename_account_playlist(&playlist_id, &title, ctx);
                }
                UiAction::AccountDeletePlaylist { playlist_id } => {
                    self.delete_account_playlist(&playlist_id, ctx);
                }
                UiAction::AccountRemoveFromLikedVideos { video_id } => {
                    self.remove_from_account_liked(&video_id, ctx);
                }
                UiAction::RefreshAccountPlaylists => {
                    // A fresh build of the account playlists list (guest and
                    // private sessions latch their honest unavailable state —
                    // the same guards as the route activation).
                    self.start_account_playlists(ctx);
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
                    // Part C: the Google account avatar leaves with the
                    // session — the top-right button falls back to the local
                    // profile's initials avatar.
                    self.account_avatar = None;
                    self.reset_account_session_ui();
                    // Browsing identities: the account identity is
                    // impossible without a session — fall back to the active
                    // local storage profile (identity, scope and content all
                    // switch; the routes rebuild over anonymous browsing).
                    self.account_signed_out(ctx);
                    let route = self.current_route().clone();
                    self.activate_route(route, ctx);
                }
                UiAction::SelectAccountBrowsing => {
                    // Browsing identities: select the connected account as
                    // the active browsing identity (identity switch lifecycle:
                    // content reset, scope change, route rebuild; no sign-in
                    // is issued — the action is a no-op without a session).
                    self.select_browsing_identity(super::identity::BrowsingIdentity::Account, ctx);
                }
                other => {
                    // Download manager backend: the contract actions are
                    // consumed here first (the Downloads page emits them;
                    // `DownloadPlay`/`DownloadDelete` also need the context
                    // for Watch-page navigation).
                    if self.handle_download_action(&other, ctx) {
                        continue;
                    }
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
        let on_shorts = matches!(self.current_route(), Route::Shorts(_));
        let shorts_popup_open = on_shorts && crate::ui::shorts_any_popup_open(ctx);
        let mut close_dialog = false;
        let mut close_shorts_pop = false;
        let mut close_shorts_comments = false;
        let mut shorts_step: i8 = 0;
        let mut matched_actions = Vec::new();
        let mut seek_pct = None;
        let mut exit_fullscreen = false;
        ctx.input(|i| {
            if i.key_pressed(Key::Escape) {
                if shorts_popup_open {
                    close_shorts_pop = true;
                } else if on_shorts && self.shorts.comments_open {
                    close_shorts_comments = true;
                } else if self.desktop.close_dialog_open {
                    close_dialog = true;
                } else if self.fullscreen {
                    exit_fullscreen = true;
                }
                return;
            }
            if on_shorts && !shorts_popup_open && !self.shorts.comments_open {
                let plain = !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.shift;
                if plain && i.key_pressed(Key::ArrowUp) {
                    shorts_step = -1;
                } else if plain && i.key_pressed(Key::ArrowDown) {
                    shorts_step = 1;
                }
            }
            matched_actions = self.desktop.shortcuts.match_pressed(i);
            if shorts_step != 0 {
                matched_actions.retain(|a| {
                    !matches!(
                        a,
                        super::shortcuts::ShortcutAction::VolumeUp
                            | super::shortcuts::ShortcutAction::VolumeDown
                    )
                });
            }
            if self.watch.is_some()
                && self.status.seekable
                && self.status.duration > 1.0
                && self
                    .watch
                    .as_ref()
                    .is_some_and(|w| seek_kind_allowed(&w.streams))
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
        if close_shorts_pop {
            crate::ui::close_shorts_popup(ctx);
        }
        if close_shorts_comments {
            self.shorts.comments_open = false;
        }
        if shorts_step < 0 {
            acts.push(UiAction::ShortsPrev);
        } else if shorts_step > 0 {
            acts.push(UiAction::ShortsNext);
        }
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

#[cfg(test)]
mod share_tests {
    use super::*;

    #[test]
    fn share_links_preserve_the_active_short_and_watch_urls() {
        let id = "abcdefghijk";
        let shorts = Route::Shorts(id.to_owned());
        let watch = Route::Watch(id.to_owned());
        assert_eq!(
            video_share_url(&shorts, id, None),
            "https://www.youtube.com/shorts/abcdefghijk"
        );
        assert_eq!(
            video_share_url(&shorts, id, Some(42)),
            "https://www.youtube.com/shorts/abcdefghijk?t=42s"
        );
        assert_eq!(
            video_share_url(&watch, id, None),
            "https://www.youtube.com/watch?v=abcdefghijk"
        );
        assert_eq!(
            video_share_url(&watch, id, Some(42)),
            "https://www.youtube.com/watch?v=abcdefghijk&t=42s"
        );
        assert_eq!(
            video_share_url(&shorts, "other123456", None),
            "https://www.youtube.com/watch?v=other123456"
        );
    }
}
