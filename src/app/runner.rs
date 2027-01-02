use std::borrow::Cow;
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::glow;

use crate::api::{BroadcastKind, VideoCard};
use crate::diagnostics;
use crate::ui::motion;
use crate::ui::{
    CardViewCtx, HomeFeedProps, LibraryPageProps, LibrarySection, NavBarProps, QueuePageProps,
    SearchPageProps, ShortsPageProps, UiAction, WatchPageProps, account_history_page,
    account_subscriptions_page, account_watch_later_page, audio_mini_player_window,
    category_feed_page, feed_page, fullscreen_watch_page, home_feed_page, library_page,
    mini_player_bar, mini_player_window, nav_bar, search_page, shorts_page, watch_page,
};

use super::library::CardFilter;
use super::shortcuts::ShortcutAction;
use super::state::{Route, YtApp};

fn filter_cards<'a>(
    filter: &CardFilter<'_>,
    filters_active: bool,
    src: &'a [VideoCard],
) -> (Cow<'a, [VideoCard]>, usize) {
    if !filters_active {
        return (Cow::Borrowed(src), 0);
    }
    let kept: Vec<VideoCard> = src.iter().filter(|c| filter.allows(c)).cloned().collect();
    let hidden = src.len().saturating_sub(kept.len());
    (Cow::Owned(kept), hidden)
}

fn filter_feed_entries_rec(
    filter: &CardFilter<'_>,
    src: &[crate::api::FeedEntry],
    hidden: &mut usize,
) -> Vec<crate::api::FeedEntry> {
    let mut kept = Vec::with_capacity(src.len());
    for entry in src {
        match entry {
            crate::api::FeedEntry::Video(c) => {
                if filter.allows(c) {
                    kept.push(crate::api::FeedEntry::Video(c.clone()));
                } else {
                    *hidden += 1;
                }
            }
            crate::api::FeedEntry::Live(c) => {
                if filter.allows(c) {
                    kept.push(crate::api::FeedEntry::Live(c.clone()));
                } else {
                    *hidden += 1;
                }
            }
            crate::api::FeedEntry::Short(c) => {
                if filter.allows(c) {
                    kept.push(crate::api::FeedEntry::Short(c.clone()));
                } else {
                    *hidden += 1;
                }
            }
            crate::api::FeedEntry::ShortsShelf(shelf) => {
                let mut videos = Vec::with_capacity(shelf.videos.len());
                for c in &shelf.videos {
                    if filter.allows(c) {
                        videos.push(c.clone());
                    } else {
                        *hidden += 1;
                    }
                }
                if !videos.is_empty() {
                    let mut next = shelf.clone();
                    next.videos = videos;
                    kept.push(crate::api::FeedEntry::ShortsShelf(next));
                }
            }
            crate::api::FeedEntry::Shelf(shelf) => {
                let inner = filter_feed_entries_rec(filter, &shelf.entries, hidden);
                if !inner.is_empty() {
                    let mut next = shelf.clone();
                    next.entries = inner;
                    kept.push(crate::api::FeedEntry::Shelf(next));
                }
            }
            crate::api::FeedEntry::Playlist(_)
            | crate::api::FeedEntry::Mix(_)
            | crate::api::FeedEntry::Channel(_) => kept.push(entry.clone()),
        }
    }
    kept
}

fn filter_feed_entries<'a>(
    filter: &CardFilter<'_>,
    filters_active: bool,
    src: &'a [crate::api::FeedEntry],
) -> (Cow<'a, [crate::api::FeedEntry]>, usize) {
    if !filters_active {
        return (Cow::Borrowed(src), 0);
    }
    let mut hidden = 0usize;
    let kept = filter_feed_entries_rec(filter, src, &mut hidden);
    (Cow::Owned(kept), hidden)
}

impl YtApp {
    pub(super) fn draw_app(&mut self, ui: &mut egui::Ui, tex_id: Option<egui::TextureId>) {
        let ctx = ui.ctx().clone();
        self.drain_messages(&ctx);
        if let Some(next_id) = self.pending_autoplay.take() {
            self.play_queue_video(next_id, &ctx);
        }
        let mut acts = Vec::new();
        self.handle_shortcuts(&ctx, &mut acts);
        self.handle_mouse_and_drops(&ctx, &mut acts);
        while self.bench_idx < self.bench_steps.len() {
            let step = &self.bench_steps[self.bench_idx];
            if self.started_at.elapsed().as_secs_f64() < step.at_secs {
                break;
            }
            let op = step.op.clone();
            let arg = step.arg.clone();
            self.bench_idx += 1;
            println!(
                "BENCH_EXEC op={} arg={:?} t_launch_ms={} time_pos={:.2}",
                op,
                arg,
                self.started_at.elapsed().as_millis(),
                self.status.time_pos
            );
            match op.as_str() {
                "seek" => {
                    if let Some(pos) = arg.as_deref().and_then(|s| s.parse::<f64>().ok()) {
                        self.bench_pending = Some(("seek".to_owned(), Instant::now()));
                        acts.push(UiAction::Seek(pos));
                    }
                }
                "pause" => {
                    if !self.playback.user_paused {
                        acts.push(UiAction::TogglePause);
                    }
                }
                "resume" => {
                    if self.playback.user_paused {
                        self.bench_pending = Some(("resume".to_owned(), Instant::now()));
                        acts.push(UiAction::TogglePause);
                    }
                }
                "switch" => {
                    if let Some(q) = arg.as_deref().and_then(diagnostics::parse_quality_str) {
                        self.bench_pending =
                            Some((format!("switch_{}", q.label()), Instant::now()));
                        acts.push(UiAction::SelectQuality(q));
                    }
                }
                "lang" => {
                    self.bench_pending = Some((
                        format!("lang_{}", arg.as_deref().unwrap_or("default")),
                        Instant::now(),
                    ));
                    acts.push(UiAction::SelectAudioLang(arg));
                }
                "openvid" => {
                    if let Some(id) = arg {
                        self.bench_pending = Some((format!("openvid_{id}"), Instant::now()));
                        acts.push(UiAction::OpenWatch(id));
                    }
                }
                "fullscreen" => acts.push(UiAction::ToggleFullscreen),
                "shot" => acts.push(UiAction::TakeScreenshot),
                "speed" => {
                    if let Some(sp) = arg.as_deref().and_then(|s| s.parse::<f64>().ok()) {
                        acts.push(UiAction::SetSpeed(sp));
                    }
                }
                "tab" => {
                    if let Some(name) = arg.as_deref() {
                        let tab = match name {
                            "music" => Some(crate::backend::BrowseTab::Music),
                            "gaming" => Some(crate::backend::BrowseTab::Gaming),
                            _ => Some(crate::backend::BrowseTab::Home),
                        };
                        if let Some(t) = tab {
                            acts.push(UiAction::SelectTab(t));
                        }
                    }
                }
                "more" => acts.push(UiAction::LoadMoreBrowse),
                "filter" => {
                    let filter = match arg.as_deref() {
                        Some("videos") => crate::api::SearchFilter::Videos,
                        Some("channels") => crate::api::SearchFilter::Channels,
                        Some("playlists") => crate::api::SearchFilter::Playlists,
                        Some("live") => crate::api::SearchFilter::Live,
                        _ => crate::api::SearchFilter::All,
                    };
                    acts.push(UiAction::FilterSearch(filter));
                }
                "suggest" => {
                    if let Some(query) = arg {
                        self.search_input = query;
                        acts.push(UiAction::EditSearch);
                    }
                }
                "enqueue" => {
                    if let Some(id) = arg {
                        acts.push(UiAction::Enqueue {
                            video_id: id,
                            next: false,
                        });
                        acts.push(UiAction::OpenQueue);
                    }
                }
                "close" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                _ => {}
            }
        }
        if let Some(next_step) = self.bench_steps.get(self.bench_idx) {
            let rem = (next_step.at_secs - self.started_at.elapsed().as_secs_f64()).max(0.05);
            ctx.request_repaint_after(Duration::from_secs_f64(rem));
        }

        // Browsing identities: `signed_in` stays the *connected-account*
        // availability (the account popup and identity switcher render from
        // it); the active browsing identity is exposed separately through the
        // identity props below so a connected account never silently makes
        // anonymous browsing authenticated.
        let signed_in = self.account_connected();
        let account_browsing = self.authenticated_browsing();
        let active_tab = match self.current_route() {
            Route::Feed(tab) => Some(*tab),
            _ => None,
        };
        let active_library = match self.current_route() {
            Route::Library(sec) => Some(*sec),
            _ => None,
        };
        let account_pl_candidates: Vec<crate::ui::AccountPlaylistCandidate> = if account_browsing {
            self.eligible_account_playlists()
                .into_iter()
                .map(|p| crate::ui::AccountPlaylistCandidate {
                    playlist_id: p.playlist_id,
                    title: p.title,
                })
                .collect()
        } else {
            crate::ui::clear_account_playlist_dialogs(&ctx);
            Vec::new()
        };
        let download_private = self.lib.private_mode || self.lib.private_route;
        if download_private {
            crate::ui::clear_download_dialogs(&ctx);
        }
        let account_pl_ctx = account_browsing.then_some(crate::ui::AccountPlaylistMenuCtx {
            items: &account_pl_candidates,
            in_flight: self.account_playlists.in_flight,
            loaded: self.account_playlists.loaded,
            failed: self.account_playlists.failed,
            dirty: self.account_playlists.dirty,
            mutation_in_flight: self.account_playlist_mutation_in_flight.is_some(),
            account_epoch: self.account_epoch,
        });
        // Part C (Google account profile picture): resolve the signed-in
        // account's genuine avatar through the existing image/texture cache
        // for this frame (fetches on demand, reuses the memory/disk caches,
        // marks LRU-hot). `None` while loading/unavailable/signed-out — the
        // existing initials fallback renders then. The texture id is only
        // valid within this frame.
        let account_avatar_tex = if signed_in
            && !self.lib.private_mode
            && !self.lib.private_route
            && let Some(url) = self.account_avatar.as_deref().filter(|u| !u.is_empty())
        {
            let probe_rect = egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(
                    crate::ui::ACCOUNT_AVATAR_SIZE,
                    crate::ui::ACCOUNT_AVATAR_SIZE,
                ),
            );
            self.thumbs.texture(ui, probe_rect, url).map(|(id, _)| id)
        } else {
            None
        };
        let header = motion::PaintStart::here(ui);
        if !self.fullscreen {
            let nav = NavBarProps {
                recent: if self.lib.private_mode || self.lib.private_route {
                    &[]
                } else {
                    &self.lib.search_history
                },
                queue: matches!(self.current_route(), Route::Queue),
                expanded: self.global_cfg.sidebar_visible,
                can_back: self.hist_idx > 0,
                can_forward: self.hist_idx + 1 < self.history.len(),
                active_tab,
                active_library,
                active_profile_id: self.lib.active_profile_id,
                profiles: &self.lib.profiles,
                private_mode: self.lib.private_mode,
                safe_mode: self.safe_mode,
                hwdec_on: self.hwdec_on,
                signed_in,
                signing_in: self.signing_in,
                account_name: self.account_name.as_deref(),
                account_avatar: account_avatar_tex,
                suggestions: &self.suggestions,
                focus_search: std::mem::take(&mut self.desktop.focus_search_requested),
                always_on_top: self.desktop.always_on_top,
                can_refresh: matches!(
                    self.current_route(),
                    Route::Feed(_) | Route::Search(_) | Route::Remote(_, _)
                ),
                loading: self.loading_list,
                maximized: self.global_cfg.window.maximized,
                window_controls: cfg!(windows),
                watch_mode: matches!(self.current_route(), Route::Watch(_) | Route::WatchLink(_)),
                shorts_active: matches!(self.current_route(), Route::ShortsFeed)
                    || (matches!(self.current_route(), Route::Shorts(_))
                        && self.shorts.feed_sourced),
                account_playlists_active: matches!(self.current_route(), Route::AccountPlaylists),
                account_liked_active: matches!(self.current_route(), Route::AccountLikedVideos),
                account_browsing,
            };
            nav_bar(ui, &nav, &mut self.search_input, &mut acts);
        }
        let header_end = motion::PaintStart::here(ui);
        #[cfg(windows)]
        {
            let mut hit_map = ctx
                .data(|d| {
                    d.get_temp::<crate::platform::win_shell::MainChromeHitMap>(
                        crate::ui::last_header_chrome_map_id(),
                    )
                })
                .unwrap_or_default();
            hit_map.fullscreen = self.fullscreen;
            hit_map.active = !self.fullscreen && hit_map.active;
            crate::platform::win_shell::sync_main_window_chrome(hit_map);
        }

        // Measure actual browse content bounds on every non-fullscreen frame
        // so Watch -> mini-player morphs always use exact live geometry.
        let browse_bounds = ui.available_rect_before_wrap();
        if !self.fullscreen {
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::unique("last-browse-bounds"), browse_bounds);
            });
        }
        let reduced_motion = self.global_cfg.desktop.reduced_motion;
        if reduced_motion {
            self.morph_seed = None;
            self.exit_morph = None;
            self.first_frame_fade = None;
        }
        // Single shared elapsed-time smoothstep clock for Watch -> mini-player morphs.
        let exit_morph_info = if self.current_route().watch_id().is_none()
            && let Some(em) = &self.exit_morph
        {
            let elapsed = em.started.elapsed().as_secs_f32();
            if elapsed < em.duration {
                let (u, t) = crate::ui::morph_progress(elapsed, em.duration);
                Some((t, motion::metadata(u)))
            } else {
                None
            }
        } else {
            None
        };
        if exit_morph_info.is_none() {
            self.exit_morph = None;
        }
        let hiding_mini_media = exit_morph_info.is_some()
            && matches!(
                self.exit_morph.as_ref().map(|e| &e.target),
                Some(
                    super::state::ExitMorphTarget::VideoMini { .. }
                        | super::state::ExitMorphTarget::AudioMini { .. }
                )
            );
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::unique("morph-hide-mini-media"), hiding_mini_media);
        });
        let hide_card_id = if exit_morph_info.is_some()
            && let Some(super::state::ExitMorphTarget::Card { video_id }) =
                self.exit_morph.as_ref().map(|e| &e.target)
        {
            Some(video_id.clone())
        } else {
            None
        };
        ctx.data_mut(|d| {
            if let Some(id) = hide_card_id {
                d.insert_temp(egui::Id::unique("morph-hide-card-id"), id);
            } else {
                d.remove::<String>(egui::Id::unique("morph-hide-card-id"));
            }
            if self.current_route().watch_id().is_none() {
                d.remove::<std::collections::HashMap<String, egui::Rect>>(egui::Id::unique(
                    "visible-card-rects",
                ));
            }
        });
        // Floating video mini-player for normal video browsing, edge-docked CD
        // mini-player for Audio-Only browsing, and legacy bottom bar for PiP.
        let mini_visible =
            !self.fullscreen && self.current_route().watch_id().is_none() && self.watch.is_some();
        if mini_visible
            && (exit_morph_info.is_none() || hiding_mini_media || self.desktop.pip_open)
            && let Some(w) = &self.watch
        {
            let mini_reveal = if hiding_mini_media {
                exit_morph_info.map_or(1.0, |(_, ctrl_a)| ctrl_a)
            } else {
                1.0
            };
            if self.desktop.pip_open {
                mini_player_bar(
                    ui,
                    &w.details.title,
                    &self.status,
                    self.desktop.pip_open,
                    self.desktop.audio_only,
                    &mut acts,
                );
            } else if self.desktop.audio_only {
                audio_mini_player_window(
                    &ctx,
                    browse_bounds,
                    &w.streams.video_id,
                    &w.details.title,
                    &w.details.channel,
                    &mut self.thumbs,
                    mini_reveal,
                    &self.status,
                    w.streams.is_active_live,
                    w.streams.is_live_dvr_enabled,
                    &mut acts,
                );
            } else {
                mini_player_window(
                    &ctx,
                    browse_bounds,
                    &w.details.title,
                    &w.details.channel,
                    tex_id,
                    mini_reveal,
                    &mut self.video_size_px,
                    &self.status,
                    w.streams.is_active_live,
                    w.streams.is_live_dvr_enabled,
                    &mut acts,
                );
            }
        }

        let route = self.current_route().clone();
        // Google account library: a reset-but-active account route (a
        // profile switch while the page is open left a dead session)
        // rebuilds immediately — the same no-manual-refresh contract as the
        // privacy toggle. Guards: a live build is in flight, a settled
        // session is loaded, and a failure latches (Retry re-arms), so this
        // can never loop. Signed-out / private sessions never reach this
        // (their unavailable state latches `failed`).
        if matches!(route, Route::AccountPlaylists)
            && !self.account_playlists.loaded
            && !self.account_playlists.in_flight
            && !self.account_playlists.failed
            && account_browsing
        {
            self.start_account_playlists(&ctx);
        }
        if matches!(route, Route::AccountLikedVideos)
            && !self.account_liked.loaded
            && !self.account_liked.in_flight
            && !self.account_liked.failed
            && account_browsing
        {
            self.start_account_liked(&ctx);
        }
        // Expire completed incoming morph seeds immediately so zero stale overlays survive.
        if self
            .morph_seed
            .as_ref()
            .is_some_and(|m| m.started.elapsed().as_secs_f32() >= m.duration)
        {
            self.morph_seed = None;
        }
        // Trigger a 100 ms thumbnail -> decoded-frame crossfade only for newly opened
        // videos that showed a thumbnail before their first decoded frame arrived.
        if let Some(vid) = route.watch_id()
            && tex_id.is_some()
            && !self.desktop.audio_only
            && !reduced_motion
            && self.pending_thumb_xfade.as_deref() == Some(vid)
        {
            self.pending_thumb_xfade = None;
            self.first_frame_fade = Some((vid.to_owned(), Instant::now()));
        }
        let thumb_xfade_t = if let (Some(vid), Some((fv, at))) =
            (route.watch_id(), self.first_frame_fade.as_ref())
            && fv == vid
            && !reduced_motion
        {
            let elapsed = at.elapsed().as_secs_f32();
            if elapsed < crate::ui::MORPH_THUMB_XFADE_SECS {
                ctx.request_repaint();
                crate::ui::morph_progress(elapsed, crate::ui::MORPH_THUMB_XFADE_SECS).1
            } else {
                self.first_frame_fade = None;
                1.0
            }
        } else {
            if self
                .first_frame_fade
                .as_ref()
                .is_some_and(|(fv, _)| route.watch_id() != Some(fv.as_str()))
            {
                self.first_frame_fade = None;
            }
            1.0
        };
        let suppress_thumb =
            self.neutral_video_load || self.playback.switching_quality || self.playback.recovering;
        let retained_size = tex_id
            .is_some()
            .then(|| self.mpv.as_ref().map(|m| m.retained_video_size()))
            .flatten()
            .filter(|&(w, h)| {
                w > 0 && h > 0 && (self.status.width <= 0 || self.status.height <= 0)
            });
        let incoming_morph_active = !reduced_motion
            && !suppress_thumb
            && self
                .morph_seed
                .as_ref()
                .is_some_and(|m| route.watch_id() == Some(m.video_id.as_str()));
        let guest_home_empty = self.guest_home_empty();
        let viewport_fx = {
            let vid = route.watch_id();
            let seed = self
                .morph_seed
                .as_ref()
                .filter(|m| vid == Some(m.video_id.as_str()));
            let placeholder = if suppress_thumb {
                None
            } else {
                seed.and_then(|m| (!m.thumb_url.is_empty()).then_some(m.thumb_url.as_str()))
                    .or_else(|| {
                        self.lib
                            .queue_idx
                            .and_then(|idx| self.lib.queue.get(idx))
                            .and_then(|e| (!e.thumb_url.is_empty()).then_some(e.thumb_url.as_str()))
                    })
            };
            let morph = if reduced_motion || suppress_thumb {
                None
            } else {
                seed.and_then(|m| {
                    let elapsed = m.started.elapsed().as_secs_f32();
                    if elapsed < m.duration {
                        ctx.request_repaint();
                        let (u, t) = crate::ui::morph_progress(elapsed, m.duration);
                        let ctrl_a = crate::ui::morph_controls_alpha(elapsed, m.duration);
                        Some((m, t, ctrl_a, motion::metadata(u)))
                    } else {
                        None
                    }
                })
            };
            (placeholder, morph)
        };
        let metadata_alpha = viewport_fx.1.map(|(_, _, _, a)| a);
        let viewport_fx = if viewport_fx.0.is_some()
            || viewport_fx.1.is_some()
            || suppress_thumb
            || retained_size.is_some()
            || thumb_xfade_t < 1.0
        {
            let (from, t, start_r, top_only, sq_crop, hide_m, ctrl_a) = match viewport_fx.1 {
                Some((m, t, ctrl_a, _)) => (
                    Some(m.from),
                    t,
                    m.start_radius,
                    m.top_corners_only,
                    m.is_audio_mini,
                    true,
                    ctrl_a,
                ),
                None => (None, 1.0, 0.0, false, false, false, 1.0),
            };
            Some(crate::ui::ViewportFx {
                placeholder_url: viewport_fx.0,
                morph_from: from,
                morph_t: t,
                morph_start_radius: start_r,
                morph_top_corners_only: top_only,
                morph_square_crop: sq_crop,
                hide_media: hide_m,
                controls_alpha: ctrl_a,
                thumb_xfade_t,
                suppress_thumb,
                retained_size,
            })
        } else {
            None
        };
        let cpu_gl_ms = self.mpv.as_ref().map_or(0.0, |m| m.last_render_ms);
        let gpu_gl_ms = self.mpv.as_ref().and_then(|m| m.last_gpu_ms());
        let watch_props = WatchPageProps {
            tex_id,
            fx: viewport_fx,
            active_video_id: route.watch_id(),
            watch: self.watch.as_ref(),
            loading_watch: self.loading_watch,
            loading_related: self.loading_related,
            can_undo_sponsor: self.last_sponsor_skip.is_some(),
            library_flags: self.lib.current_flags.clone(),
            playlists: &self.lib.collections,
            watched_ids: &self.lib.watched_ids,
            signed_in: account_browsing,
            // FP4.6D: the verified account rating of the open video (liked /
            // disliked / unselected — the same selected-state binding the page
            // always used, now initialized from upstream instead of defaulting
            // to unselected).
            account_liked: self.account_rating.liked_flag(),
            // FP4.6C: verified account subscription state for this video's channel
            // (shared with the Channel and Shorts views; None = Unknown).
            account_subscribed: self
                .watch
                .as_ref()
                .map(|w| w.details.channel_id.as_str())
                .filter(|cid| crate::api::is_channel_id(cid))
                .and_then(|cid| self.account_subs.shown(cid)),
            account_playlists: account_pl_ctx.as_ref(),
            download_private,
            // Option A (user-approved): gate on the backend's existing stream eligibility
            // (confirmed-finite with playable formats; not a YouTube license/ToS
            // authorization flag). D4B.1: this is the broadcast classification, not the
            // legacy `is_live` — a completed/archived broadcast (historical
            // `isLiveContent` metadata) is finite media and eligible, while an
            // active or upcoming broadcast stays ineligible.
            download_authorized: self
                .watch
                .as_ref()
                .map(|w| match w.streams.broadcast_kind() {
                    BroadcastKind::Finite | BroadcastKind::ArchivedLive => {
                        !w.streams.videos.is_empty() || !w.streams.audios.is_empty()
                    }
                    BroadcastKind::ActiveLive
                    | BroadcastKind::Upcoming
                    | BroadcastKind::Ambiguous => false,
                }),
            downloads_external_dir: self.lib.downloads_external_dir.clone(),
            offline_notice: self.lib.offline_notice.as_deref(),
            queue_pos: self.lib.queue_idx,
            queue_len: self.lib.queue.len(),
            comments: &self.comments,
            expanded_comments: &self.expanded_comments,
            replies: self.replies.as_ref().map(|thread| crate::ui::RepliesView {
                parent: &thread.parent,
                items: &thread.items,
                continuation: thread.continuation.as_deref(),
                loading: thread.loading,
            }),
            loading_comments: self.loading_comments,
            has_more_comments: self.comments_token.is_some(),
            comments_token: self.comments_token.as_deref(),
            caption_cues: &self.caption_cues,
            caption_track: self.caption_track,
            caption_tlang: self.caption_tlang.as_deref(),
            sub_font_scale: self.lib.sub_font_scale,
            sub_bottom_margin: self.lib.sub_bottom_margin,
            sub_bg_alpha: self.lib.sub_bg_alpha,
            sponsor_skip: self.sponsor_skip,
            sponsor_segments: &self.sponsor_segments,
            sb_categories: &self.lib.sb_categories,
            sb_channel_excluded: self.watch.as_ref().is_some_and(|w| {
                self.lib
                    .sb_excluded_channels
                    .iter()
                    .any(|c| c == &w.details.channel_id)
            }),
            sponsor_note: self.sponsor_note.as_deref(),
            ryd_enabled: self.lib.ryd_enabled,
            ryd_votes: self.ryd_votes.as_ref(),
            dearrow_enabled: self.lib.dearrow_enabled,
            dearrow_info: self.dearrow_info.as_ref(),
            dearrow_show_original: self.dearrow_show_original,
            live_chat_open: self.live_chat_open,
            live_chat_messages: &self.live_chat_messages,
            has_live_chat: self.live_chat_token.is_some() || !self.live_chat_messages.is_empty(),
            quality: self.effective_quality,
            audio_lang: self.audio_lang.as_deref(),
            status: &self.status,
            render_fps: self.render_fps,
            ui_fps: self.ui_fps,
            cpu_gl_ms,
            gpu_gl_ms,
            stream_summary: &self.stream_summary,
            video_bitrate: self.video_bitrate,
            audio_bitrate: self.audio_bitrate,
            dynamic_range: self.dynamic_range,
            bit_depth: self.bit_depth,
            volume: self.volume,
            speed: self.speed,
            loudnorm: self.loudnorm,
            autoplay_policy: self.lib.autoplay_policy,
            repeat_mode: self.lib.repeat_mode,
            tone_mapping: self.tone_mapping,
            safe_mode: self.safe_mode,
            interpolation: self.interpolation,
            audio_devices: &self.audio_devices,
            selected_audio_device: &self.selected_audio_device,
            show_stats: self.show_stats,
            buffer_profile: self.buffer_profile,
            power_mode: self.power_mode,
            video_variants: &self.cached_variants,
            playing_tier: self.current_quality_tier,
            audio_tracks: &self.cached_audio_tracks,
            net: &self.net_telemetry,
            abr_note: self.abr_note.as_deref(),
            recovery_attempts: self.playback.recovery_attempts,
            status_note: self.status_note.as_deref(),
            pip_open: self.desktop.pip_open,
            audio_only: self.desktop.audio_only,
            always_on_top: self.desktop.always_on_top,
            scroll_wheel_volume: self.global_cfg.desktop.scroll_wheel_volume,
        };

        let was_fullscreen = self.fullscreen;
        if self.fullscreen && route.watch_id().is_some() {
            fullscreen_watch_page(
                ui,
                &watch_props,
                &mut self.video_size_px,
                &mut self.thumbs,
                &mut acts,
            );
        } else {
            let filters_active = !self.lib.bypass_filters
                && (self.lib.hide_shorts
                    || self.lib.hide_watched
                    || self.lib.hide_upcoming
                    || !self.lib.blocked_channels.is_empty()
                    || !self.lib.blocked_keywords_lower.is_empty()
                    || !self.lib.hidden_videos.is_empty());
            let card_filter = CardFilter {
                bypass: self.lib.bypass_filters,
                hide_shorts: self.lib.hide_shorts,
                hide_upcoming: self.lib.hide_upcoming,
                hide_watched: self.lib.hide_watched,
                hidden_videos: &self.lib.hidden_videos,
                watched_ids: &self.lib.watched_ids,
                blocked_channels: &self.lib.blocked_channels,
                blocked_keywords_lower: &self.lib.blocked_keywords_lower,
            };
            let card_ctx = CardViewCtx {
                playlists: &self.lib.collections,
                watched_ids: &self.lib.watched_ids,
                signed_in: account_browsing,
                remote_playlist_id: match &route {
                    Route::Remote(crate::api::RemoteTarget::Playlist(id), _) => Some(id.as_str()),
                    _ => None,
                },
                account_playlists: account_pl_ctx.as_ref(),
                download_private,
                // Option A (user-approved): non-live/non-upcoming cards open the dialog,
                // where `resolve_for_download` checks live/DRM/format eligibility honestly.
                download_authorized: Some(true),
                downloads_external_dir: self.lib.downloads_external_dir.as_str(),
            };
            let on_shorts = matches!(route, Route::Shorts(_) | Route::ShortsFeed);
            // Signed-out Home Feed Part B2: the personalized guest feed pages
            // through its own session — expose that more content is available
            // (and a guest pagination failure) without ever fabricating a
            // public continuation token. Computed before the render closure
            // so no whole-`self` borrow conflicts with the captured props.
            let guest_more = route == Route::Feed(crate::backend::BrowseTab::Home)
                && !self.browsing_as_account()
                && self.guest_feed_more_available();
            let guest_pagination_failed = route == Route::Feed(crate::backend::BrowseTab::Home)
                && !self.browsing_as_account()
                && self.guest_feed_pagination_failed();
            let account_playlists_loading = self.account_playlists_loading();
            let account_liked_loading = self.account_liked_loading();
            let route_empty = self.route_is_empty(&route);
            let has_conn_error = self
                .error
                .as_ref()
                .is_some_and(crate::error::AppError::is_connection_error);
            let route_loading = self.loading_list
                || self.loading_watch
                || (matches!(route, Route::ShortsFeed)
                    && self.shorts_feed.in_flight
                    && !self.shorts_feed.loaded);
            let show_offline =
                route_empty && (has_conn_error || (self.offline_ui.back_online && route_loading));
            let mut offline_act = crate::ui::OfflineAction::None;
            let panel = egui::CentralPanel::default().frame(
                egui::Frame::NONE
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(if on_shorts {
                        egui::Margin::symmetric(14, 8)
                    } else {
                        egui::Margin::same(14)
                    }),
            );
            panel.show(ui, |ui| {
                // Always advance the route key during shared motion to avoid a second fade on landing.
                let route_fade = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    match &route {
                        Route::Remote(crate::api::RemoteTarget::Channel(id), _) => {
                            1u8.hash(&mut h);
                            id.hash(&mut h);
                        }
                        _ => {
                            0u8.hash(&mut h);
                            self.hist_idx.hash(&mut h);
                        }
                    }
                    crate::ui::appear_on_change(ui, egui::Id::unique("route-fade"), h.finish())
                };
                if let Some((t, _)) = exit_morph_info {
                    ui.multiply_opacity(t);
                } else if !incoming_morph_active
                    && !on_shorts
                    && !(route.watch_id().is_some() && tex_id.is_some())
                    && !matches!(route, Route::Search(_))
                    && route_fade < 1.0
                {
                    ui.multiply_opacity(route_fade);
                }
                if show_offline {
                    offline_act = crate::ui::draw_offline_view(ui, &mut self.offline_ui);
                } else {
                    if let Some(err) = &self.error {
                        let msg = err.user_message();
                        if !msg.is_empty() {
                            ui.colored_label(ui.visuals().error_fg_color, msg);
                        }
                    }
                    if self.lib.last_hidden_video.is_some() {
                        ui.horizontal(|ui| {
                            ui.label("Hidden one video locally.");
                            if ui.small_button("Undo").clicked() {
                                acts.push(UiAction::UndoHideFilter);
                            }
                        });
                    }
                    match &route {
                        Route::Feed(tab) => {
                            let tab = *tab;
                            let mixed_tab = matches!(
                                tab,
                                crate::backend::BrowseTab::Music
                                    | crate::backend::BrowseTab::Gaming
                                    | crate::backend::BrowseTab::Live
                                    | crate::backend::BrowseTab::Podcasts
                            );
                            if tab == crate::backend::BrowseTab::Home || mixed_tab {
                                let use_mixed = !self.discovery.page.entries.is_empty();
                                let (visible_entries, visible_cards, hidden_count) = if use_mixed {
                                    let (ve, h) = filter_feed_entries(
                                        &card_filter,
                                        filters_active,
                                        &self.discovery.page.entries,
                                    );
                                    (ve, Cow::Borrowed(&[][..]), h)
                                } else {
                                    let (vc, h) = filter_cards(
                                        &card_filter,
                                        filters_active,
                                        &self.feed_cards,
                                    );
                                    (Cow::Borrowed(&[][..]), vc, h)
                                };
                                if hidden_count > 0 {
                                    ui.horizontal(|ui| {
                                        ui.label(format!("{hidden_count} hidden by local filters"));
                                        if ui.small_button("Show all").clicked() {
                                            acts.push(UiAction::ToggleBypassFilters);
                                        }
                                    });
                                } else if self.lib.bypass_filters {
                                    ui.horizontal(|ui| {
                                        ui.label("Local filters bypassed");
                                        if ui.small_button("Re-enable filters").clicked() {
                                            acts.push(UiAction::ToggleBypassFilters);
                                        }
                                    });
                                }
                                let pagination_failed = self.discovery.page.continuation.is_some()
                                    && self.discovery.failed_continuation
                                        == self.discovery.page.continuation;
                                let props = HomeFeedProps {
                                    feed_note: self
                                        .lib
                                        .offline_notice
                                        .as_deref()
                                        .or(self.feed_note.as_deref()),
                                    loading: self.loading_list,
                                    entries: &visible_entries,
                                    legacy_cards: &visible_cards,
                                    topic_chips: &self.discovery.page.topic_chips,
                                    continuation: self.discovery.page.continuation.as_deref(),
                                    in_flight: self.discovery.in_flight.is_some(),
                                    pagination_failed: pagination_failed || guest_pagination_failed,
                                    guest_more,
                                    guest_empty: tab == crate::backend::BrowseTab::Home
                                        && guest_home_empty,
                                    card_ctx: &card_ctx,
                                };
                                if mixed_tab {
                                    category_feed_page(
                                        ui,
                                        tab,
                                        &props,
                                        &mut self.discovery.scroll_y,
                                        self.discovery.pending_scroll_y.take(),
                                        &mut self.thumbs,
                                        &mut acts,
                                    );
                                } else {
                                    home_feed_page(
                                        ui,
                                        &props,
                                        &mut self.discovery.scroll_y,
                                        self.discovery.pending_scroll_y.take(),
                                        &mut self.thumbs,
                                        &mut acts,
                                    );
                                }
                            } else {
                                if !matches!(
                                    tab,
                                    crate::backend::BrowseTab::History
                                        | crate::backend::BrowseTab::Subscriptions
                                        | crate::backend::BrowseTab::WatchLater
                                ) && (!tab.requires_auth() || account_browsing)
                                {
                                    crate::ui::browse_controls(
                                        ui,
                                        &self.discovery.page,
                                        self.loading_list,
                                        &mut acts,
                                    );
                                }
                                let (visible_cards, hidden_count) =
                                    filter_cards(&card_filter, filters_active, &self.feed_cards);
                                if hidden_count > 0 {
                                    ui.horizontal(|ui| {
                                        ui.label(format!("{hidden_count} hidden by local filters"));
                                        if ui.small_button("Show all").clicked() {
                                            acts.push(UiAction::ToggleBypassFilters);
                                        }
                                    });
                                } else if self.lib.bypass_filters {
                                    ui.horizontal(|ui| {
                                        ui.label("Local filters bypassed");
                                        if ui.small_button("Re-enable filters").clicked() {
                                            acts.push(UiAction::ToggleBypassFilters);
                                        }
                                    });
                                }
                                if tab == crate::backend::BrowseTab::History {
                                    let pagination_failed =
                                        self.discovery.page.continuation.is_some()
                                            && self.discovery.failed_continuation
                                                == self.discovery.page.continuation;
                                    account_history_page(
                                        ui,
                                        account_browsing,
                                        self.signing_in,
                                        self.lib
                                            .offline_notice
                                            .as_deref()
                                            .or(self.feed_note.as_deref()),
                                        self.loading_list,
                                        &visible_cards,
                                        &self.discovery.page.topic_chips,
                                        self.discovery.page.continuation.as_deref(),
                                        self.discovery.in_flight.is_some(),
                                        pagination_failed,
                                        &card_ctx,
                                        &mut self.discovery.scroll_y,
                                        self.discovery.pending_scroll_y.take(),
                                        &mut self.thumbs,
                                        &mut acts,
                                    );
                                } else if tab == crate::backend::BrowseTab::Subscriptions {
                                    let pagination_failed =
                                        self.discovery.page.continuation.is_some()
                                            && self.discovery.failed_continuation
                                                == self.discovery.page.continuation;
                                    account_subscriptions_page(
                                        ui,
                                        account_browsing,
                                        self.signing_in,
                                        self.lib
                                            .offline_notice
                                            .as_deref()
                                            .or(self.feed_note.as_deref()),
                                        self.loading_list,
                                        &visible_cards,
                                        &self.discovery.page.topic_chips,
                                        &self.discovery.page.links,
                                        self.discovery.page.continuation.as_deref(),
                                        self.discovery.in_flight.is_some(),
                                        pagination_failed,
                                        &card_ctx,
                                        &mut self.discovery.scroll_y,
                                        self.discovery.pending_scroll_y.take(),
                                        &mut self.thumbs,
                                        &mut acts,
                                    );
                                } else if tab == crate::backend::BrowseTab::WatchLater {
                                    let pagination_failed =
                                        self.discovery.page.continuation.is_some()
                                            && self.discovery.failed_continuation
                                                == self.discovery.page.continuation;
                                    account_watch_later_page(
                                        ui,
                                        account_browsing,
                                        self.signing_in,
                                        self.lib
                                            .offline_notice
                                            .as_deref()
                                            .or(self.feed_note.as_deref()),
                                        self.loading_list,
                                        &visible_cards,
                                        &self.discovery.page.topic_chips,
                                        &self.discovery.page.links,
                                        self.discovery.page.continuation.as_deref(),
                                        self.discovery.in_flight.is_some(),
                                        pagination_failed,
                                        &card_ctx,
                                        &mut self.discovery.scroll_y,
                                        self.discovery.pending_scroll_y.take(),
                                        &mut self.thumbs,
                                        &mut acts,
                                    );
                                } else {
                                    feed_page(
                                        ui,
                                        tab,
                                        account_browsing,
                                        self.signing_in,
                                        self.lib
                                            .offline_notice
                                            .as_deref()
                                            .or(self.feed_note.as_deref()),
                                        self.loading_list,
                                        &visible_cards,
                                        &card_ctx,
                                        &mut self.discovery.scroll_y,
                                        self.discovery.pending_scroll_y.take(),
                                        &mut self.thumbs,
                                        &mut acts,
                                    );
                                }
                            }
                        }
                        Route::Search(q) => {
                            if self
                                .discovery
                                .page
                                .topic_chips
                                .iter()
                                .any(|chip| chip.search_params.is_none())
                            {
                                ui.horizontal_wrapped(|ui| {
                                    for chip in &self.discovery.page.topic_chips {
                                        if chip.search_params.is_none()
                                            && ui
                                                .add_enabled(
                                                    !self.loading_list,
                                                    egui::Button::selectable(
                                                        chip.selected,
                                                        &chip.title,
                                                    ),
                                                )
                                                .clicked()
                                            && !chip.selected
                                        {
                                            acts.push(UiAction::ApplyChip(chip.clone()));
                                        }
                                    }
                                });
                            }
                            crate::ui::search_filter(
                                ui,
                                self.discovery.filter,
                                self.discovery.search_params.is_some(),
                                &self.discovery.page.search_groups,
                                &self.discovery.page.topic_chips,
                                &mut acts,
                            );
                            let legacy_search: Cow<'_, [crate::api::FeedEntry]> =
                                if !self.discovery.page.entries.is_empty()
                                    || self.search_cards.is_empty()
                                {
                                    Cow::Borrowed(&self.discovery.page.entries)
                                } else {
                                    // Legacy fallback when an older offline cache only stored cards.
                                    Cow::Owned(
                                        self.search_cards
                                            .iter()
                                            .cloned()
                                            .map(crate::api::FeedEntry::from_card)
                                            .collect(),
                                    )
                                };
                            let (visible_entries, hidden_count) =
                                filter_feed_entries(&card_filter, filters_active, &legacy_search);
                            if hidden_count > 0 {
                                ui.horizontal(|ui| {
                                    ui.label(format!("{hidden_count} hidden by local filters"));
                                    if ui.small_button("Show all").clicked() {
                                        acts.push(UiAction::ToggleBypassFilters);
                                    }
                                });
                            }
                            let pagination_failed = self.discovery.page.continuation.is_some()
                                && self.discovery.failed_continuation
                                    == self.discovery.page.continuation;
                            search_page(
                                ui,
                                &SearchPageProps {
                                    query: q,
                                    loading: self.loading_list,
                                    offline_note: self.lib.offline_notice.as_deref(),
                                    recent_searches: if self.lib.private_mode {
                                        &[]
                                    } else {
                                        &self.lib.search_history
                                    },
                                    entries: &visible_entries,
                                    continuation: self.discovery.page.continuation.as_deref(),
                                    in_flight: self.discovery.in_flight.is_some(),
                                    pagination_failed,
                                    card_ctx: &card_ctx,
                                },
                                &mut self.discovery.scroll_y,
                                self.discovery.pending_scroll_y.take(),
                                &mut self.thumbs,
                                &mut acts,
                            );
                        }
                        Route::Remote(target, _) => crate::ui::remote_page(
                            ui,
                            target,
                            &self.discovery.page,
                            self.loading_list,
                            &self.lib.subscriptions,
                            &mut self.lib.form.channel_search_query,
                            // FP4.6C: verified account subscription state for the
                            // currently viewed channel (None = Unknown).
                            self.discovery
                                .page
                                .channel_id
                                .as_deref()
                                .filter(|cid| crate::api::is_channel_id(cid))
                                .and_then(|cid| self.account_subs.shown(cid)),
                            &card_ctx,
                            &mut self.discovery.scroll_y,
                            self.discovery.pending_scroll_y.take(),
                            &mut self.thumbs,
                            &mut acts,
                        ),
                        Route::Queue => crate::ui::queue_page(
                            ui,
                            &QueuePageProps {
                                queue: &self.lib.queue,
                                active: self.lib.queue_idx,
                                repeat_mode: self.lib.repeat_mode,
                                autoplay_policy: self.lib.autoplay_policy,
                                autoplay_queue: self.lib.autoplay_queue,
                                persist_queue: self.lib.persist_queue,
                                has_saved_queue: !self.lib.saved_queue.is_empty(),
                            },
                            &mut self.thumbs,
                            &mut acts,
                        ),
                        // Dedicated Shorts feed: initial loading, failure/Retry,
                        // or empty state rendered inside the same 9:16 portrait
                        // player surface until playback begins automatically.
                        Route::ShortsFeed => {
                            let loading = self.shorts_feed.in_flight && !self.shorts_feed.loaded;
                            crate::ui::shorts_feed_state_view(
                                ui,
                                self.global_cfg.window.maximized,
                                loading,
                                self.shorts_feed.failed,
                                &mut acts,
                            );
                        }
                        // Google account library: dedicated Playlists and Liked
                        // videos pages reusing existing card/list designs.
                        Route::AccountPlaylists => {
                            let props = crate::ui::AccountPlaylistsPageProps {
                                signed_in: account_browsing,
                                private_mode: self.lib.private_mode,
                                signing_in: self.signing_in,
                                loading: account_playlists_loading,
                                in_flight: self.account_playlists.in_flight,
                                loaded: self.account_playlists.loaded,
                                failed: self.account_playlists.failed,
                                capped: self.account_playlists.capped,
                                mutation_in_flight: self
                                    .account_playlist_mutation_in_flight
                                    .is_some(),
                                account_epoch: self.account_epoch,
                                entries: &self.account_playlists.entries,
                                continuation: self.account_playlists.continuation.as_deref(),
                            };
                            crate::ui::account_playlists_page(
                                ui,
                                &props,
                                &mut self.thumbs,
                                &mut acts,
                            );
                        }
                        Route::AccountLikedVideos => {
                            let props = crate::ui::AccountLikedPageProps {
                                signed_in: account_browsing,
                                private_mode: self.lib.private_mode,
                                signing_in: self.signing_in,
                                loading: account_liked_loading,
                                in_flight: self.account_liked.in_flight,
                                loaded: self.account_liked.loaded,
                                failed: self.account_liked.failed,
                                capped: self.account_liked.capped,
                                entries: &self.account_liked.entries,
                                continuation: self.account_liked.continuation.as_deref(),
                                card_ctx: &card_ctx,
                            };
                            crate::ui::account_liked_page(ui, &props, &mut self.thumbs, &mut acts);
                        }
                        Route::Watch(_) | Route::WatchLink(_) => {
                            if let Some(Route::WatchLink(link)) = self.history.get(self.hist_idx)
                                && let Some(id) = &link.playlist
                            {
                                ui.horizontal(|ui| {
                                    if ui.button(tr!(phase6_open_playlist)).clicked() {
                                        acts.push(UiAction::OpenRemote(
                                            crate::api::RemoteTarget::Playlist(id.clone()),
                                        ));
                                    }
                                    if link.is_short {
                                        ui.label("[Short]");
                                    }
                                });
                            }
                            let (visible_related, _) = self
                                .watch
                                .as_ref()
                                .map(|w| {
                                    filter_cards(&card_filter, filters_active, &w.details.related)
                                })
                                .unwrap_or((Cow::Borrowed(&[]), 0));
                            watch_page(
                                ui,
                                &watch_props,
                                &visible_related,
                                &card_ctx,
                                &mut self.show_full_desc,
                                &mut self.comment_heights,
                                &mut self.video_size_px,
                                &mut self.thumbs,
                                &mut acts,
                            );
                        }
                        Route::Shorts(video_id) => {
                            let retained_size = tex_id
                                .is_some()
                                .then(|| self.mpv.as_ref().map(|m| m.retained_video_size()))
                                .flatten()
                                .filter(|&(w, h)| w > 0 && h > 0);
                            let feed_status = if self.shorts.feed_sourced && self.shorts_feed.loaded
                            {
                                if self.shorts_feed.in_flight {
                                    Some(crate::ui::ShortsFeedStatus::LoadingMore)
                                } else if self.shorts_feed.failed {
                                    Some(crate::ui::ShortsFeedStatus::Failed)
                                } else if self.shorts_feed.continuation.is_none() {
                                    Some(crate::ui::ShortsFeedStatus::Exhausted)
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            let mut shorts_props = ShortsPageProps {
                                active_video_id: video_id,
                                tex_id,
                                retained_size,
                                watch: self.watch.as_ref(),
                                loading_watch: self.loading_watch,
                                status: &self.status,
                                phase: self.playback.phase,
                                quality: self.effective_quality,
                                variants: &self.cached_variants,
                                has_hls: self
                                    .watch
                                    .as_ref()
                                    .is_some_and(|w| w.streams.hls_manifest_url.is_some()),
                                maximized: self.global_cfg.window.maximized,
                                video_size_px: &mut self.video_size_px,
                                library_flags: &self.lib.current_flags,
                                playlists: &self.lib.collections,
                                watched_ids: &self.lib.watched_ids,
                                signed_in: account_browsing,
                                account_liked: self.account_rating.liked_flag(),
                                // FP4.6C: same verified shared state the Watch and Channel
                                // views read (None = Unknown, never fabricated).
                                account_subscribed: self
                                    .watch
                                    .as_ref()
                                    .map(|w| w.details.channel_id.as_str())
                                    .filter(|cid| crate::api::is_channel_id(cid))
                                    .and_then(|cid| self.account_subs.shown(cid)),
                                account_playlists: account_pl_ctx.as_ref(),
                                ryd_enabled: self.lib.ryd_enabled,
                                ryd_votes: self.ryd_votes.as_ref(),
                                comments: &self.comments,
                                expanded_comments: &self.expanded_comments,
                                loading_comments: self.loading_comments,
                                has_more_comments: self.comments_token.is_some(),
                                replies: self.replies.as_ref().map(|thread| {
                                    crate::ui::RepliesView {
                                        parent: &thread.parent,
                                        items: &thread.items,
                                        continuation: thread.continuation.as_deref(),
                                        loading: thread.loading,
                                    }
                                }),
                                reduced_motion,
                                feed_status,
                            };
                            shorts_page(
                                ui,
                                &mut self.shorts,
                                &mut shorts_props,
                                &mut self.comment_heights,
                                &mut self.thumbs,
                                &mut acts,
                            );
                        }
                        Route::Library(sec) => {
                            let (shortcuts_rows, conflicts_rows) =
                                if *sec == crate::ui::LibrarySection::Desktop {
                                    let rows: Vec<(String, String, String)> = ShortcutAction::ALL
                                        .into_iter()
                                        .map(|a| {
                                            (
                                                a.id().to_owned(),
                                                a.label().to_owned(),
                                                self.desktop.shortcuts.get(a).format(),
                                            )
                                        })
                                        .collect();
                                    let conflicts: Vec<(String, String, String)> = self
                                        .desktop
                                        .shortcuts
                                        .conflicts()
                                        .into_iter()
                                        .map(|(a, b, combo)| {
                                            (a.label().to_owned(), b.label().to_owned(), combo)
                                        })
                                        .collect();
                                    (rows, conflicts)
                                } else {
                                    (Vec::new(), Vec::new())
                                };
                            let active_downloads: Vec<crate::downloads::DownloadItemView> =
                                if *sec == LibrarySection::Downloads {
                                    self.downloads
                                        .manager
                                        .as_ref()
                                        .map(|m| m.items(self.lib.active_profile_id))
                                        .unwrap_or_default()
                                } else {
                                    Vec::new()
                                };
                            let dl_props = (*sec == LibrarySection::Downloads).then_some(
                                crate::ui::DownloadsPageProps {
                                    active_profile_id: self.lib.active_profile_id,
                                    private_mode: self.lib.private_mode,
                                    items: &active_downloads,
                                    private_session: download_private,
                                },
                            );
                            let lib_props = LibraryPageProps {
                                section: *sec,
                                downloads: dl_props,
                                ready: self.lib.snapshot_ready,
                                storage_failed: self.error.is_some(),
                                active_profile_id: self.lib.active_profile_id,
                                profiles: &self.lib.profiles,
                                private_mode: self.lib.private_mode,
                                record_watch_history: self.lib.record_watch_history,
                                record_search_history: self.lib.record_search_history,
                                auto_resume: self.lib.auto_resume,
                                history_retention_days: self.lib.history_retention_days,
                                search_history_limit: self.lib.search_history_limit,
                                background_playback: self.lib.background_playback,
                                default_video_quality: self.lib.normal_quality_pref.into(),
                                default_shorts_quality: self.lib.shorts_quality_pref.into(),
                                ryd_enabled: self.lib.ryd_enabled,
                                dearrow_enabled: self.lib.dearrow_enabled,
                                persist_queue: self.lib.persist_queue,
                                autoplay_policy: self.lib.autoplay_policy,
                                hide_shorts: self.lib.hide_shorts,
                                hide_watched: self.lib.hide_watched,
                                hide_upcoming: self.lib.hide_upcoming,
                                blocked_channels: &self.lib.blocked_channels,
                                blocked_keywords: &self.lib.blocked_keywords,
                                watched_ids: &self.lib.watched_ids,
                                global_cfg: &self.global_cfg,
                                history_items: &self.lib.history_items,
                                history_has_next: self.lib.history_has_next,
                                history_loading: self.lib.history_loading,
                                history_load_failed: self.lib.history_load_failed,
                                history_next_offset: self.lib.history_next_offset,
                                search_history: &self.lib.search_history,
                                subscriptions: &self.lib.subscriptions,
                                sub_feed: &self.lib.sub_feed,
                                sub_refreshing: self.lib.sub_refreshing,
                                collections: &self.lib.collections,
                                active_collection_id: self.lib.active_collection_id,
                                collection_items: &self.lib.collection_items,
                                collection_has_next: self.lib.collection_has_next,
                                collection_loading: self.lib.collection_loading,
                                collection_load_failed: self.lib.collection_load_failed,
                                collection_next_offset: self.lib.collection_next_offset,
                                stats: &self.lib.stats,
                                thumb_hit_stats: self.thumbs.cache_hit_stats(),
                                backups: &self.lib.backups,
                                exports_dir: self.storage.as_ref().map(|s| &s.paths().exports_dir),
                                storage_notice: self.lib.storage_notice.as_deref(),
                                desktop_caps: self.desktop.bridge.caps,
                                shortcuts: &shortcuts_rows,
                                shortcut_conflicts: &conflicts_rows,
                                rebinding_action_id: self.desktop.rebind_action.map(|a| a.id()),
                                audio_devices: &self.audio_devices,
                                selected_audio_device: &self.selected_audio_device,
                                always_on_top: self.desktop.always_on_top,
                                audio_only: self.desktop.audio_only,
                                startup_os_enabled: self.desktop.startup_os_enabled,
                                protocol_os_registered: self.desktop.protocol_os_registered,
                                safe_mode: self.safe_mode,
                                portable_status: &self.portable_status,
                                update_status: self.update_status.as_deref(),
                                checking_updates: self.checking_updates,
                            };
                            library_page(
                                ui,
                                &lib_props,
                                &mut self.lib.form,
                                &card_ctx,
                                &mut self.thumbs,
                                &mut acts,
                            );
                        }
                    }
                }
            });
            if show_offline {
                let now = std::time::Instant::now();
                if self.offline_ui.last_checked_at.is_none() {
                    self.offline_ui.mark_checked_now();
                }
                if has_conn_error && !route_loading {
                    self.offline_ui.back_online = false;
                }
                match offline_act {
                    crate::ui::OfflineAction::TryAgain => {
                        self.offline_ui.checking = false;
                        self.offline_ui.mark_checked_now();
                        self.retry_current_route(&ctx);
                    }
                    crate::ui::OfflineAction::ToggleDetails => {
                        self.offline_ui.expanded = !self.offline_ui.expanded;
                    }
                    crate::ui::OfflineAction::None => {}
                }
                if !self.offline_ui.checking && !self.offline_ui.back_online {
                    let interval = std::time::Duration::from_secs(crate::ui::OFFLINE_RETRY_SECS);
                    let last = self.offline_ui.last_checked_at.unwrap_or(now);
                    let elapsed = now.saturating_duration_since(last);
                    if elapsed >= interval {
                        self.offline_ui.checking = true;
                        self.offline_ui.last_checked_at = Some(now);
                        self.backend.probe_connectivity(&ctx);
                        ctx.request_repaint_after(interval);
                    } else {
                        ctx.request_repaint_after(interval - elapsed);
                    }
                }
            } else if !route_loading || !has_conn_error {
                self.offline_ui.reset_probe();
            }
        }

        // Single moving media overlay for Watch -> Video mini, Watch -> Audio mini,
        // and Watch -> original video card morphs. Resolved against measured live
        // geometry after the destination page renders; cancels immediately if the
        // original visible card is unavailable.
        if let (Some((t, _)), Some(em)) = (exit_morph_info, self.exit_morph.as_ref()) {
            let dest = match &em.target {
                super::state::ExitMorphTarget::VideoMini { stage } => Some((
                    ctx.data(|d| d.get_temp(egui::Id::unique("mini-player-last-stage-rect")))
                        .unwrap_or(*stage),
                    false,
                )),
                super::state::ExitMorphTarget::AudioMini { cd } => Some((
                    ctx.data(|d| d.get_temp(egui::Id::unique("audio-mini-last-cd-rect")))
                        .unwrap_or(*cd),
                    true,
                )),
                super::state::ExitMorphTarget::Card { video_id } => ctx
                    .data(|d| {
                        d.get_temp::<std::collections::HashMap<String, egui::Rect>>(
                            egui::Id::unique("visible-card-rects"),
                        )
                    })
                    .and_then(|map| map.get(video_id).copied())
                    .map(|rect| (rect, false)),
            };
            if let Some((to, square_crop)) = dest {
                let m_rect = motion::rect(em.from, to, t);
                let radius = egui::lerp(em.start_radius..=em.end_radius, t);
                motion::record_surface(&ctx, m_rect, radius);
                let r_px = radius.max(0.0).round() as u8;
                let rounding = if em.top_corners_only {
                    egui::CornerRadius {
                        nw: r_px,
                        ne: r_px,
                        sw: 0,
                        se: 0,
                    }
                } else {
                    egui::CornerRadius::same(r_px)
                };
                let mut overlay = motion::surface_ui(ui, m_rect);
                let ui = &mut overlay;
                if !square_crop
                    && !self.desktop.pip_open
                    && let Some(id) = tex_id
                {
                    let size = egui::vec2(self.status.width as f32, self.status.height as f32);
                    egui::Image::new(egui::load::SizedTexture::new(id, m_rect.size()))
                        .uv(crate::ui::cover_uv(size, m_rect.size()))
                        .corner_radius(rounding)
                        .paint_at(ui, m_rect);
                } else if !em.thumb_url.is_empty() {
                    self.thumbs.paint_cover(ui, m_rect, &em.thumb_url, radius);
                }
                ctx.request_repaint();
            } else {
                // Original card not visible or invalid destination: immediate transition.
                self.exit_morph = None;
                ctx.data_mut(|d| {
                    d.remove::<String>(egui::Id::unique("morph-hide-card-id"));
                });
            }
        }
        crate::ui::draw_download_dialog(
            &ctx,
            download_private,
            self.downloads.options_request,
            self.downloads.last_options.as_ref(),
            &mut self.thumbs,
            &mut acts,
        );
        crate::ui::draw_download_notice_toast(&ctx, self.downloads.last_notice.as_ref());
        self.draw_close_dialog(&ctx, &mut acts);
        self.apply_actions(acts, &ctx);
        let normal_watch = matches!(route, Route::Watch(_) | Route::WatchLink(_));
        let fullscreen_change =
            normal_watch && was_fullscreen != self.fullscreen && self.current_route() == &route;
        if fullscreen_change
            && !reduced_motion
            && !self.desktop.pip_open
            && !self.desktop.audio_only
            && tex_id.is_some()
            && let Some((from, start_radius)) = motion::last_surface(&ctx)
            && let Some(vid) = route.watch_id()
        {
            self.morph_seed = Some(super::state::MorphSeed {
                video_id: vid.to_owned(),
                thumb_url: String::new(),
                from,
                start_radius,
                top_corners_only: false,
                is_audio_mini: false,
                started: Instant::now(),
                duration: crate::ui::MORPH_SECS,
            });
        }
        let leaving = normal_watch
            && !was_fullscreen
            && !reduced_motion
            && (self.exit_morph.is_some() || (fullscreen_change && self.morph_seed.is_some()));
        let outgoing = if was_fullscreen {
            metadata_alpha
        } else {
            exit_morph_info.map(|(_, a)| a)
        };
        motion::fullscreen_header(
            ui,
            header,
            header_end,
            fullscreen_change && leaving,
            was_fullscreen,
            metadata_alpha,
        );
        motion::finish_metadata(ui, leaving, metadata_alpha, outgoing);
    }
}

impl eframe::App for YtApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let frame_t0 = Instant::now();
        let ctx = ui.ctx().clone();
        self.thumbs.begin_frame();
        self.thumbs.poll(&ctx);

        self.handle_close_request(&ctx);
        self.drain_platform_events(&ctx);
        self.maybe_apply_pending_profile_cli();

        let minimized = ctx.input(|i| {
            let v = i.viewport();
            let min = v.minimized.unwrap_or(false);
            if !min && !self.desktop.hidden_to_tray {
                self.global_cfg.window.maximized = v.maximized.unwrap_or(false);
                if !self.global_cfg.window.maximized {
                    if let Some(r) = v.inner_rect {
                        self.global_cfg.window.width = r.width();
                        self.global_cfg.window.height = r.height();
                    }
                    if let Some(o) = v.outer_rect {
                        self.global_cfg.window.x = Some(o.min.x);
                        self.global_cfg.window.y = Some(o.min.y);
                    }
                }
            }
            min
        });
        let hidden_or_min = minimized || self.desktop.hidden_to_tray;
        if hidden_or_min {
            let allow_bg =
                self.lib.background_playback || self.desktop.audio_only || self.desktop.pip_open;
            if !allow_bg
                && !self.playback.user_paused
                && !self.lib.bg_paused_by_minimize
                && self.playback.phase == crate::mpv::state::PlaybackPhase::Playing
                && let Some(mpv) = &self.mpv
            {
                mpv.set_paused(true);
                self.lib.bg_paused_by_minimize = true;
            }
            let since = *self.minimized_since.get_or_insert_with(Instant::now);
            if !self.thumbs_trimmed && since.elapsed() >= Duration::from_secs(30) {
                self.thumbs
                    .trim_to_bytes(crate::thumbs::MINIMIZED_TRIM_BYTES);
                self.thumbs_trimmed = true;
            }
        } else {
            if self.lib.bg_paused_by_minimize
                && !self.playback.user_paused
                && let Some(mpv) = &self.mpv
            {
                mpv.set_paused(false);
            }
            self.lib.bg_paused_by_minimize = false;
            self.minimized_since = None;
            self.thumbs_trimmed = false;
        }
        self.flush_dirty_settings(false);
        self.flush_dirty_queue(false);
        self.flush_playback_progress(false);
        let mode = self.presentation_mode(minimized);
        let video_visible = mode.renders_video();

        if self.live_chat_open
            && self.current_route().watch_id().is_some()
            && !minimized
            && video_visible
            && let Some(due) = self.live_chat_due
        {
            let now = Instant::now();
            if now >= due {
                self.live_chat_due = None;
                if let (Some(tok), Some(vid)) = (
                    self.live_chat_token.clone(),
                    self.watch.as_ref().map(|w| w.streams.video_id.clone()),
                ) {
                    self.backend.fetch_live_chat(self.watch_gen, vid, tok, &ctx);
                }
            } else {
                ctx.request_repaint_after(due - now);
            }
        }

        // Defer libmpv initialization until Watch (or a queued offline
        // download) is active and the first interactive frame has painted.
        if self.first_ui_logged
            && (self.loading_watch || self.downloads.pending_local_play.is_some())
            && self.mpv.is_none()
        {
            self.ensure_mpv();
        }

        // Download manager backend: load a queued offline playback as soon
        // as the player exists (local files pass through the chunker
        // unchanged — see docs/DOWNLOAD_MANAGER_BACKEND_HANDOFF.md).
        if let Some(plan) = self.downloads.pending_local_play.take() {
            if self.mpv.is_some() {
                self.start_offline_playback(plan);
            } else {
                self.downloads.pending_local_play = Some(plan);
            }
        }

        let mut signals = Vec::new();
        let mut timings = None;
        if let Some(mpv) = &mut self.mpv {
            mpv.set_visibility(!hidden_or_min || mode.shows_pip_video(), video_visible);
            signals = mpv.drain_events();
            mpv.sync_status_into(&mut self.status);
            self.ui_window_frames += 1;
            if video_visible && let Some(gl) = frame.gl() {
                let gl = gl.clone();
                if mpv.render_if_needed(&gl, self.video_size_px, true) {
                    self.fps_window_frames += 1;
                    if !self.first_frame_logged && self.status.width > 0 {
                        self.first_frame_logged = true;
                        if diagnostics::trace_enabled() {
                            let st = &self.status;
                            println!(
                                "TRACE_FIRST_FRAME elapsed_ms={} size={}x{} hw={} codec={} summary={}",
                                self.started_at.elapsed().as_millis(),
                                st.width,
                                st.height,
                                st.hwdec_current,
                                st.video_codec,
                                self.stream_summary
                            );
                        }
                    }
                }
            }
            if video_visible
                && self.playback.phase.is_active()
                && self.last_poll.elapsed() >= Duration::from_millis(250)
            {
                mpv.refresh_buffered_ranges();
                mpv.sync_status_into(&mut self.status);
                self.last_poll = Instant::now();
            }
            timings = Some((mpv.last_render_ms, mpv.last_gpu_ms()));
        }
        if self.watch.is_some() && self.cached_variants.is_empty() {
            self.sync_watch_caches();
        }

        if super::state::should_sync_playback(
            !signals.is_empty(),
            self.playback.phase,
            self.status.paused,
            self.playback.user_paused,
        ) {
            self.handle_mpv_signals(&signals);
            self.refresh_net_telemetry();
            self.evaluate_abr(Instant::now());
        } else if self.current_route().watch_id().is_some() && self.show_stats {
            self.refresh_net_telemetry();
        }

        let mut cpu_gl_sample = None;
        let mut gpu_gl_sample = None;
        if let Some((cpu_gl_ms, gpu_gl_ms)) = timings {
            cpu_gl_sample = Some(cpu_gl_ms);
            gpu_gl_sample = gpu_gl_ms;
            let elapsed = self.fps_window_start.elapsed().as_secs_f32();
            if elapsed >= 1.0 {
                self.render_fps = self.fps_window_frames as f32 / elapsed;
                self.ui_fps = self.ui_window_frames as f32 / elapsed;
                self.fps_window_frames = 0;
                self.ui_window_frames = 0;
                self.fps_window_start = Instant::now();
                if diagnostics::trace_enabled() {
                    diagnostics::print_trace_sample(
                        &self.status,
                        self.render_fps,
                        self.ui_fps,
                        cpu_gl_ms,
                        gpu_gl_ms,
                        self.playback.recovery_attempts,
                        &self.net_telemetry,
                        self.abr_note.as_deref(),
                    );
                }
            }
        }

        if let Some(due) = self.playback.recovery_due
            && !self.playback.recovery_in_flight
        {
            let now = Instant::now();
            if now >= due {
                self.playback.recovery_due = None;
                if let Some(w) = &self.watch {
                    self.playback.recovery_in_flight = true;
                    self.url_refresh_count = self.url_refresh_count.saturating_add(1);
                    self.backend
                        .recover_streams(self.watch_gen, w.streams.video_id.clone(), &ctx);
                }
            } else {
                ctx.request_repaint_after(due - now);
            }
        }

        if self.mpv.is_some()
            && self.sponsor_skip
            && self.playback.phase == crate::mpv::state::PlaybackPhase::Playing
            && !self.status.paused
            && self.status.duration > 0.0
        {
            let pos = self.status.time_pos;
            if let Some((u0, u1)) = self.sb_undo_span
                && (pos < u0 - 0.5 || pos > u1 + 0.5)
            {
                self.sb_undo_span = None;
            }
            let in_undo = self
                .sb_undo_span
                .is_some_and(|(u0, u1)| pos >= u0 && pos <= u1);
            if !in_undo
                && let Some((idx, seg)) = self
                    .sponsor_segments
                    .iter()
                    .enumerate()
                    .find(|(i, s)| {
                        !self.skipped_segments.contains(i) && pos >= s.start && pos < s.end - 0.3
                    })
                    .map(|(i, s)| (i, s.clone()))
            {
                self.skipped_segments.push(idx);
                self.last_sponsor_skip = Some(pos);
                self.issue_seek_absolute(seg.end);
                self.sponsor_note = Some(format!(
                    "Skipped {} ({:.0}s -> {:.0}s)",
                    seg.category, seg.start, seg.end
                ));
            }
        }

        // FP4.1: gate the shared GL texture on the presentation policy (loading
        // presentation during a video switch, retained last frame during recovery).
        // FP4.4: a same-video quality switch also retains the last frame (the player
        // kept `has_video_frame` across the reload) so the switch freezes briefly on
        // the old quality instead of tearing down to the loading thumbnail.
        let has_video_frame = self.mpv.as_ref().is_some_and(|m| m.has_video_frame());
        if has_video_frame && !self.desktop.audio_only {
            self.neutral_video_load = false;
        }
        let show_video_tex = video_visible
            && super::state::video_texture_visible(
                self.loading_watch,
                self.watch.is_some(),
                self.playback.file_loaded,
                self.playback.recovering,
                self.playback.switching_quality,
                has_video_frame,
            );
        let tex_id = if show_video_tex {
            self.mpv.as_mut().and_then(|m| m.ensure_texture_id(frame))
        } else {
            None
        };
        if hidden_or_min {
            self.drain_messages(&ctx);
            while self.bench_idx < self.bench_steps.len() {
                let step = &self.bench_steps[self.bench_idx];
                if self.started_at.elapsed().as_secs_f64() < step.at_secs {
                    break;
                }
                let op = step.op.clone();
                self.bench_idx += 1;
                if op == "close" {
                    self.request_clean_exit(&ctx);
                }
            }
            if let Some(next_step) = self.bench_steps.get(self.bench_idx) {
                let rem = (next_step.at_secs - self.started_at.elapsed().as_secs_f64()).max(0.05);
                ctx.request_repaint_after(Duration::from_secs_f64(rem));
            }
        } else {
            let main_tex = if mode.shows_main_video() {
                tex_id
            } else {
                None
            };
            self.draw_app(ui, main_tex);
        }

        if mode.shows_pip_video() {
            let mut pip_acts = Vec::new();
            self.draw_pip_viewport(&ctx, tex_id, &mut pip_acts);
            if !pip_acts.is_empty() {
                self.apply_actions(pip_acts, &ctx);
            }
        }

        self.sync_desktop_outputs(&ctx, minimized);

        let err_msg = self.error.as_ref().map(|e| e.user_message());
        let shot_ctx = diagnostics::ShotContext {
            route_debug: format!("{:?}", self.current_route()),
            feed_cards: self.feed_cards.len(),
            search_cards: self.search_cards.len(),
            comments: self.comments.len(),
            caption_cues: self.caption_cues.len(),
            sponsor_segments: self.sponsor_segments.len(),
            status: &self.status,
            render_fps: self.render_fps,
            last_render_ms: self.mpv.as_ref().map_or(0.0, |m| m.last_render_ms),
            gpu_gl_ms: self.mpv.as_ref().and_then(|m| m.last_gpu_ms()),
            recovery_attempts: self.playback.recovery_attempts,
            net: &self.net_telemetry,
            error: err_msg.as_deref(),
            started_at: self.started_at,
            is_watch: self.current_route().watch_id().is_some(),
            is_feed: matches!(self.current_route(), Route::Feed(_)),
            is_search: matches!(self.current_route(), Route::Search(_)),
            library_ready: (matches!(self.current_route(), Route::Library(_))
                && self.lib.snapshot_ready)
                || (matches!(self.current_route(), Route::Remote(_, _) | Route::Queue)
                    && !self.loading_list),
        };
        if !self.lib.private_mode && !self.lib.private_route {
            diagnostics::maybe_capture_shot(&ctx, &mut self.shot_requested, shot_ctx);
        }

        // WIN-FP1-001: keep supervising a pending seek even when playback is paused or idle, so
        // a lost seek is re-issued after connectivity returns instead of stalling the UI loop.
        let pending_seek = self.playback.has_unsettled_seek()
            || self.mpv.as_ref().is_some_and(|m| m.pending_seek_active());
        if self.playback.phase.is_active() || pending_seek {
            let interval = if pending_seek {
                Duration::from_millis(200)
            } else if minimized || !video_visible {
                Duration::from_millis(1000)
            } else if matches!(
                self.playback.phase,
                crate::mpv::state::PlaybackPhase::Resolving
                    | crate::mpv::state::PlaybackPhase::Loading
                    | crate::mpv::state::PlaybackPhase::Recovering
            ) {
                Duration::from_millis(500)
            } else {
                Duration::from_millis(250)
            };
            ctx.request_repaint_after(interval);
        } else if diagnostics::shot_path().is_some() && !self.shot_requested {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        if !self.first_ui_logged {
            self.first_ui_logged = true;
            if diagnostics::trace_enabled() {
                println!(
                    "TRACE_FIRST_UI elapsed_ms={} route={}",
                    self.started_at.elapsed().as_millis(),
                    match self.current_route() {
                        Route::Feed(_) => "feed",
                        Route::Search(_) => "search",
                        Route::Watch(_) | Route::WatchLink(_) => "watch",
                        Route::Shorts(_) => "shorts",
                        Route::ShortsFeed => "shorts_feed",
                        Route::AccountPlaylists => "account_playlists",
                        Route::AccountLikedVideos => "account_liked_videos",
                        Route::Remote(_, _) => "remote",
                        Route::Queue => "queue",
                        Route::Library(_) => "library",
                    }
                );
            }
            if self.loading_watch && self.mpv.is_none() {
                ctx.request_repaint();
            }
        }
        self.frame_stats.record(
            frame_t0.elapsed().as_secs_f32() * 1000.0,
            cpu_gl_sample,
            gpu_gl_sample,
        );
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        self.frame_stats.print_summary();
        self.desktop.bridge.shutdown();
        self.global_cfg = self.global_cfg.clone().sanitized();
        let config_path = self
            .storage
            .as_ref()
            .map(|st| st.paths().global_config_path());
        self.flush_and_shutdown_storage();
        if let Some(path) = config_path {
            let _ = self.global_cfg.save(&path);
        }
        if let Some(mpv) = &mut self.mpv {
            mpv.shutdown(gl);
        }
    }
}
