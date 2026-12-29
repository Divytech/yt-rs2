use std::collections::HashSet;

use eframe::egui;

use crate::api::{
    BrowsePage, ChipOption, FeedEntry, MAX_BROWSE_ITEMS, PlaylistAction, RemoteTarget,
    SearchFilter, VideoCard, is_video_id,
};
use crate::backend::BrowseTab;
use crate::storage::{QueueEntry, RepeatMode, StorageCmd};

use super::state::{Route, YtApp};

const MAX_DISCOVERY_SNAPSHOTS: usize = 12;

#[derive(Default)]
pub(super) struct DiscoveryState {
    pub page: BrowsePage,
    /// FP4.5D.11A.1: flat projection of `page.entries` for the unchanged Search UI
    /// (shelves expanded to their leaf rows in order); the typed entries on `page`
    /// stay authoritative for the mixed-content frontend.
    pub search_flat: Vec<FeedEntry>,
    pub filter: SearchFilter,
    pub search_params: Option<String>,
    pub scroll_y: f32,
    pub pending_scroll_y: Option<f32>,
    /// The route this discovery page belongs to. B2: visible to the app
    /// module for the guest pagination tests (the headless boot skips the
    /// production route activation).
    pub(super) owner: Option<Route>,
    pub(super) loaded: bool,
    consumed: HashSet<String>,
    pub(super) in_flight: Option<String>,
    pub(super) failed_continuation: Option<String>,
    pub(super) deferred_until_snapshot: bool,
    /// In-memory route snapshots (typed pages + scroll positions). B2: guest
    /// private-mode entry drops Home snapshots that carry guest-built content.
    pub(super) snapshots: Vec<DiscoverySnapshot>,
}

pub(super) struct DiscoverySnapshot {
    pub(super) route: Route,
    filter: SearchFilter,
    search_params: Option<String>,
    page: BrowsePage,
    videos: Vec<VideoCard>,
    consumed: HashSet<String>,
    scroll_y: f32,
}

/// FP4.5D.11A.1: the flat row list for the unchanged Search UI delegates to the
/// API-level expansion (shelves expanded to their leaf rows in order).
pub(super) fn flatten_search_entries(entries: &[FeedEntry]) -> Vec<FeedEntry> {
    crate::api::flatten_feed_entries(entries)
}

impl YtApp {
    /// Signed-out Home Feed Part A: fire the cheap live probe for the guest
    /// Home signals (watch-history / local-subscription emptiness of the
    /// active profile). Self-guarded: only signed-out, non-private, on Home,
    /// once the storage snapshot (and its profile identity) is available.
    /// The silent-failure contract keeps unknown ≠ empty.
    pub(super) fn probe_guest_home_signals(&mut self) {
        let Some(st) = &self.storage else { return };
        if !self.lib.snapshot_ready
            || self.browsing_as_account()
            || self.lib.private_mode
            || self.lib.private_route
            || !matches!(self.current_route(), Route::Feed(BrowseTab::Home))
        {
            return;
        }
        st.send(StorageCmd::ProbeGuestHome {
            epoch: self.lib.profile_epoch,
            profile_id: self.lib.active_profile_id,
        });
    }
    /// FP4.5D.11A.2E: routes rendered by the Home mixed-feed renderer.
    pub(super) fn is_mixed_feed_route(&self) -> bool {
        matches!(
            self.current_route(),
            Route::Feed(
                BrowseTab::Home
                    | BrowseTab::Music
                    | BrowseTab::Gaming
                    | BrowseTab::Live
                    | BrowseTab::Podcasts
            )
        )
    }

    fn save_current_discovery_snapshot(&mut self) {
        let Some(old) = self.discovery.owner.take() else {
            return;
        };
        if !self.discovery.loaded {
            return;
        }
        let videos = match &old {
            Route::Feed(_) => std::mem::take(&mut self.feed_cards),
            Route::Search(_) => std::mem::take(&mut self.search_cards),
            Route::Remote(_, _) => std::mem::take(&mut self.discovery.page.videos),
            _ => Vec::new(),
        };
        self.discovery.snapshots.retain(|s| s.route != old);
        if self.discovery.snapshots.len() >= MAX_DISCOVERY_SNAPSHOTS {
            self.discovery.snapshots.remove(0);
        }
        self.discovery.snapshots.push(DiscoverySnapshot {
            route: old,
            filter: self.discovery.filter,
            search_params: self.discovery.search_params.take(),
            page: std::mem::take(&mut self.discovery.page),
            videos,
            consumed: std::mem::take(&mut self.discovery.consumed),
            scroll_y: self.discovery.scroll_y,
        });
    }

    pub(super) fn open_discovery(&mut self, route: Route, ctx: &egui::Context) {
        // Signed-out Home Feed Part A: every signed-out Home activation
        // re-probes the guest signals (covers fresh loads, snapshot-restored
        // revisits and Watch->Back returns alike).
        self.probe_guest_home_signals();
        // Signed-out Home Feed Part B1: every activation cancels any in-flight
        // guest build (its answers are generation-rejected); snapshot restores
        // keep the guest-built content that rode the discovery snapshot, and
        // the fresh path below starts a new build through `refresh_discovery`.
        self.cancel_guest_feed_fetch();
        self.discovery.in_flight = None;
        self.discovery.failed_continuation = None;
        if self.discovery.owner.as_ref() == Some(&route) && self.discovery.loaded {
            if let Route::Search(query) = route {
                self.search_input = query;
            }
            return;
        }
        let carried_channel = match (self.discovery.owner.as_ref(), &route) {
            (Some(Route::Remote(old_target, _)), Route::Remote(new_target, new_params))
                if old_target == new_target
                    && matches!(new_target, RemoteTarget::Channel(_))
                    && !self.discovery.page.title.is_empty() =>
            {
                let mut head = BrowsePage {
                    title: self.discovery.page.title.clone(),
                    description: self.discovery.page.description.clone(),
                    channel_id: self.discovery.page.channel_id.clone(),
                    handle: self.discovery.page.handle.clone(),
                    verified: self.discovery.page.verified,
                    artwork: self.discovery.page.artwork.clone(),
                    banner: self.discovery.page.banner.clone(),
                    byline: self.discovery.page.byline.clone(),
                    about: self.discovery.page.about.clone(),
                    channel_search_params: self.discovery.page.channel_search_params.clone(),
                    tabs: self.discovery.page.tabs.clone(),
                    ..BrowsePage::default()
                };
                if head.tabs.iter().any(|t| t.params == *new_params) {
                    for tab in &mut head.tabs {
                        tab.selected = tab.params == *new_params;
                    }
                }
                Some(head)
            }
            _ => None,
        };
        self.save_current_discovery_snapshot();
        let restore = self
            .discovery
            .snapshots
            .iter()
            .position(|s| s.route == route)
            .map(|idx| self.discovery.snapshots.remove(idx));

        self.discovery.owner = Some(route.clone());
        self.discovery.loaded = false;
        self.discovery.page = carried_channel.unwrap_or_default();
        self.discovery.filter = SearchFilter::All;
        self.discovery.search_params = None;
        self.discovery.scroll_y = 0.0;
        self.discovery.pending_scroll_y = None;
        self.discovery.consumed.clear();
        self.feed_cards.clear();
        self.search_cards.clear();
        self.feed_note = None;
        self.lib.offline_notice = None;
        if let Route::Search(query) = &route {
            self.search_input.clone_from(query);
            if self.lib.snapshot_ready {
                self.record_search_term(query);
            }
        }
        if let Some(saved) = restore {
            self.discovery.page = saved.page;
            self.discovery.filter = saved.filter;
            self.discovery.search_params = saved.search_params;
            self.discovery.consumed = saved.consumed;
            self.discovery.scroll_y = saved.scroll_y;
            self.discovery.pending_scroll_y = Some(saved.scroll_y);
            match &route {
                Route::Feed(_) => self.feed_cards = saved.videos,
                Route::Search(_) => {
                    self.search_cards = saved.videos;
                    // FP4.5D.11A.1: rebuild the flat Search rows from the restored
                    // typed entries (shelves expand to their leaves).
                    self.discovery.search_flat =
                        flatten_search_entries(&self.discovery.page.entries);
                }
                _ => self.discovery.page.videos = saved.videos,
            }
            self.discovery.loaded = true;
            // FP4.6C: the replayed channel snapshot predates this visit, so the
            // account subscription may have changed outside yt-rs. Ask once for the
            // verified state of the restored channel (skipped in private sessions,
            // consistent with enrichment gating).
            if let Route::Remote(RemoteTarget::Channel(_), _) = &route
                && self.authenticated_browsing()
                && let Some(cid) = self.discovery.page.channel_id.clone()
                && crate::api::is_channel_id(&cid)
            {
                self.backend.fetch_account_subscription(cid, ctx);
            }
            return;
        }
        self.refresh_discovery(ctx);
    }

    pub(super) fn refresh_discovery(&mut self, ctx: &egui::Context) {
        self.discovery.in_flight = None;
        self.discovery.failed_continuation = None;
        if self.storage.is_some() && !self.lib.snapshot_ready {
            self.discovery.deferred_until_snapshot = true;
            self.error = None;
            self.loading_list = matches!(
                self.current_route(),
                Route::Feed(_) | Route::Search(_) | Route::Remote(_, _)
            );
            return;
        }
        self.discovery.deferred_until_snapshot = false;
        // Signed-out Home Feed Part A: the deferred startup path re-probes the
        // guest signals once the snapshot identity is available (the direct
        // activation path already probed in `open_discovery`).
        self.probe_guest_home_signals();
        // Signed-out Home Feed Part B1: this is a fresh build of the route's
        // content — a signed-out Home restarts the personalized guest build
        // (from the known signals now, or from the probe answer when the
        // signals are still unknown; `maybe_start_guest_feed` is self-guarded
        // and a no-op for every other route, signed-in sessions, private
        // sessions and unknown-signal states).
        if matches!(self.current_route(), Route::Feed(BrowseTab::Home))
            && !self.browsing_as_account()
        {
            self.reset_guest_feed();
            self.maybe_start_guest_feed(ctx);
        }
        self.list_gen = self.list_gen.wrapping_add(1);
        self.error = None;
        self.loading_list = true;
        match self.current_route().clone() {
            route @ Route::Feed(tab) if self.route_accessible(&route) => {
                // Browsing identities: local browsing caches under its own
                // profile-scoped key; account/private browsing never caches.
                self.backend
                    .fetch_feed(self.list_gen, tab, self.browsing_cache_profile(), ctx);
            }
            Route::Search(query) => self.backend.fetch_search(
                self.list_gen,
                query,
                self.discovery.filter,
                self.discovery.search_params.clone(),
                self.browsing_cache_profile(),
                ctx,
            ),
            Route::Remote(target, params) => {
                self.backend
                    .fetch_remote(self.list_gen, target, params, ctx)
            }
            _ => self.loading_list = false,
        }
    }

    pub(super) fn reset_discovery(&mut self) {
        self.backend.abort_list();
        self.list_gen = self.list_gen.wrapping_add(1);
        self.loading_list = false;
        // Signed-out Home Feed Part B2 corrective (T3): the route content is
        // being wiped (account switch, profile switch, profile-search clear),
        // but the route keeps its discovery owner when it already matches —
        // the rebuilt page must keep answering Load-more. Losing the owner
        // here blocked every pagination after a profile switch until a manual
        // tab switch re-armed `open_discovery`.
        let kept_owner = self.discovery.owner.take().filter(|route| {
            route == self.current_route()
                && matches!(
                    route,
                    Route::Feed(_) | Route::Search(_) | Route::Remote(_, _)
                )
        });
        self.discovery = DiscoveryState::default();
        self.discovery.deferred_until_snapshot = false;
        self.discovery.owner = kept_owner;
        // Signed-out Home Feed Part B1: the route content is being wiped
        // (account switch, profile switch, profile-search clear) — drop the
        // in-flight guest build and its applied-state memory with it.
        self.reset_guest_feed();
        self.feed_cards.clear();
        self.search_cards.clear();
    }

    /// Invalidates cached discovery content of one playlist detail route
    /// after a confirmed playlist mutation: saved route snapshots for that
    /// playlist are dropped and an in-memory page still owned by it (the user
    /// left the playlist for a non-discovery route) is marked unloaded, so
    /// reopening fetches fresh upstream contents instead of replaying stale
    /// videos. A currently open detail page rebuilds immediately.
    pub(super) fn invalidate_playlist_discovery(&mut self, playlist_id: &str, ctx: &egui::Context) {
        let is_playlist = |route: &Route| {
            matches!(
                route,
                Route::Remote(RemoteTarget::Playlist(id), _) if id == playlist_id
            )
        };
        self.discovery.snapshots.retain(|s| !is_playlist(&s.route));
        if self.discovery.owner.as_ref().is_some_and(is_playlist) {
            self.discovery.loaded = false;
        }
        if is_playlist(self.current_route()) {
            self.refresh_discovery(ctx);
        }
    }

    pub(super) fn change_search_filter(
        &mut self,
        filter: SearchFilter,
        params: Option<String>,
        ctx: &egui::Context,
    ) {
        if matches!(self.current_route(), Route::Search(_))
            && (self.discovery.filter != filter || self.discovery.search_params != params)
        {
            self.discovery.filter = filter;
            self.discovery.search_params = params;
            self.discovery.loaded = false;
            self.discovery.page.links.clear();
            self.discovery.page.entries.clear();
            self.discovery.page.continuation = None;
            self.discovery.consumed.clear();
            self.discovery.failed_continuation = None;
            self.discovery.scroll_y = 0.0;
            self.discovery.pending_scroll_y = Some(0.0);
            self.search_cards.clear();
            self.refresh_discovery(ctx);
        }
    }

    pub(super) fn apply_discovery_chip(&mut self, chip: ChipOption, ctx: &egui::Context) {
        if let Some(tok) = chip.continuation {
            let is_search = matches!(self.current_route(), Route::Search(_));
            if matches!(
                self.current_route(),
                Route::Remote(RemoteTarget::Channel(_), _)
            ) {
                // Keep the channel header & chip bar steady and show tab skeletons while reloading.
                for c in &mut self.discovery.page.topic_chips {
                    c.selected = c.title == chip.title;
                }
                self.discovery.page.entries.clear();
                self.discovery.page.videos.clear();
                self.discovery.page.posts.clear();
                self.discovery.page.links.clear();
                self.discovery.page.continuation = None;
            } else if self.is_mixed_feed_route() {
                for c in &mut self.discovery.page.topic_chips {
                    c.selected = c.title == chip.title;
                }
            }
            self.discovery.in_flight = None;
            self.discovery.failed_continuation = None;
            self.list_gen = self.list_gen.wrapping_add(1);
            self.loading_list = true;
            self.error = None;
            self.backend
                .fetch_browse_replace(self.list_gen, is_search, tok, ctx);
        } else if let Some(params) = chip.browse_params {
            if let Route::Remote(target, _) = self.current_route().clone() {
                self.navigate(Route::Remote(target, Some(params)), ctx);
            }
        } else if let Some(params) = chip.search_params {
            self.change_search_filter(SearchFilter::All, Some(params), ctx);
        }
    }

    pub(super) fn search_channel_videos(
        &mut self,
        channel_id: String,
        params: Option<String>,
        query: String,
        ctx: &egui::Context,
    ) {
        if query.trim().is_empty() {
            return;
        }
        self.discovery.in_flight = None;
        self.list_gen = self.list_gen.wrapping_add(1);
        self.loading_list = true;
        self.error = None;
        self.backend
            .fetch_channel_search(self.list_gen, channel_id, params, query, ctx);
    }

    pub(super) fn clear_profile_search(&mut self) {
        self.clear_suggestions();
        self.search_input.clear();
        self.discovery
            .snapshots
            .retain(|s| !matches!(s.route, Route::Search(_)));
        if matches!(self.discovery.owner, Some(Route::Search(_))) {
            self.reset_discovery();
        }
        for route in &mut self.history {
            if matches!(route, Route::Search(_)) {
                *route = Route::Feed(crate::backend::BrowseTab::Home);
            }
        }
    }

    pub(super) fn load_next_browse_page(&mut self, ctx: &egui::Context) {
        if self.loading_list || self.discovery.owner.as_ref() != Some(self.current_route()) {
            return;
        }
        // Signed-out Home Feed Part B2: when the personalized guest feed owns
        // the Home content, its own pagination session drives Load-more —
        // genuine upstream continuation tokens, further eligible history
        // seeds and further subscribed channels. The public browse
        // continuation is never consulted (the guest flow never fabricates
        // tokens, and `discovery.page.continuation` stays empty for guest
        // content).
        if self.guest_feed_owns_pagination() {
            self.guest_feed_load_more(ctx);
            return;
        }
        let is_search = matches!(self.current_route(), Route::Search(_));
        let auto_page = is_search
            || matches!(
                self.current_route(),
                Route::Feed(
                    BrowseTab::Home
                        | BrowseTab::Music
                        | BrowseTab::Gaming
                        | BrowseTab::Live
                        | BrowseTab::Podcasts
                        | BrowseTab::History
                        | BrowseTab::Subscriptions
                        | BrowseTab::WatchLater
                )
            );
        if auto_page && self.discovery.in_flight.is_some() {
            return;
        }
        if let Some(token) = self.discovery.page.continuation.clone() {
            if auto_page
                && (self.discovery.consumed.contains(&token)
                    || self.discovery.failed_continuation.as_deref() == Some(token.as_str()))
            {
                return;
            }
            self.loading_list = true;
            self.error = None;
            self.discovery.in_flight = Some(token.clone());
            self.backend
                .fetch_next(self.list_gen, is_search, token, ctx);
        }
    }

    pub(super) fn apply_remote_playlist(
        &mut self,
        page: BrowsePage,
        action: PlaylistAction,
        ctx: &egui::Context,
    ) {
        let entries: Vec<QueueEntry> = page
            .videos
            .iter()
            .filter(|c| !c.unavailable && is_video_id(&c.id))
            .map(QueueEntry::from_card)
            .collect();
        if entries.is_empty() && action != PlaylistAction::SaveLocal {
            self.record_error(crate::error::AppError::Unavailable(
                tr!(phase6_empty_page).into(),
            ));
            return;
        }
        match action {
            PlaylistAction::Play => self.start_collection_queue(entries, ctx),
            PlaylistAction::Enqueue => {
                for entry in entries {
                    self.enqueue_entry(entry, false);
                }
            }
            PlaylistAction::Shuffle => {
                self.lib.queue = entries;
                self.lib.queue_idx = None;
                self.shuffle_queue();
                self.mark_queue_dirty();
                self.play_queued(0, ctx);
            }
            PlaylistAction::SaveLocal => {
                let playable: Vec<VideoCard> = page
                    .videos
                    .into_iter()
                    .filter(|c| !c.unavailable && is_video_id(&c.id))
                    .collect();
                if playable.is_empty() {
                    self.record_error(crate::error::AppError::Unavailable(
                        tr!(phase6_empty_page).into(),
                    ));
                    return;
                }
                if self.lib.snapshot_ready
                    && let Some(storage) = &self.storage
                {
                    storage.send(crate::storage::StorageCmd::ImportRemotePlaylist {
                        epoch: self.lib.profile_epoch,
                        profile_id: self.lib.active_profile_id,
                        title: page.title,
                        videos: playable,
                    });
                } else {
                    self.record_error(crate::error::AppError::Storage(
                        tr!(library_local_storage_is_unavailable).into(),
                    ));
                }
            }
        }
    }

    pub(super) fn play_remote_playlist_from(
        &mut self,
        playlist_id: &str,
        start_video_id: &str,
        ctx: &egui::Context,
    ) {
        if let Route::Remote(RemoteTarget::Playlist(cur), _) = self.current_route()
            && cur == playlist_id
        {
            let mut entries: Vec<QueueEntry> = self
                .discovery
                .page
                .videos
                .iter()
                .filter(|c| !c.unavailable && is_video_id(&c.id))
                .map(QueueEntry::from_card)
                .collect();
            if let Some(pos) = entries.iter().position(|e| e.video_id == start_video_id) {
                if self.lib.repeat_mode == RepeatMode::One {
                    self.lib.repeat_mode = RepeatMode::Off;
                }
                self.lib.queue = std::mem::take(&mut entries);
                self.lib.queue_idx = Some(pos);
                self.mark_queue_dirty();
                self.play_queued(pos, ctx);
                return;
            }
        }
        self.navigate(Route::Watch(start_video_id.to_owned()), ctx);
    }

    pub(super) fn apply_discovery_page(
        &mut self,
        mut page: BrowsePage,
        append: bool,
        sub_seq: u64,
    ) {
        if matches!(self.current_route(), Route::Search(_)) {
            self.apply_search_page(page, append);
            return;
        }
        // FP4.5D.11A.1: accumulate the typed ordered mixed-content entries for every
        // non-search route exactly like the Search route does — de-duplicated by
        // stable identity (video id / link target / shelf anchor), bounded by
        // `MAX_BROWSE_ITEMS`, original upstream order preserved. The legacy
        // `videos`/`links` projections below keep feeding the unchanged UI.
        let mut entries = if append {
            std::mem::take(&mut self.discovery.page.entries)
        } else {
            Vec::new()
        };
        let prev_entries = entries.len();
        let mut entry_seen: HashSet<String> = entries.iter().map(FeedEntry::dedup_key).collect();
        let entry_remaining = MAX_BROWSE_ITEMS.saturating_sub(entries.len());
        entries.extend(
            page.entries
                .drain(..)
                .filter(|entry| entry_seen.insert(entry.dedup_key()))
                .take(entry_remaining),
        );
        let added_entries = entries.len().saturating_sub(prev_entries);
        // FP4.6C: a fresh channel page states the authenticated account's
        // subscription to that channel — confirm it into the shared state (the
        // caller already dropped stale-epoch responses; the optimistic in-flight
        // mutation still wins at display time, and an answer older than a
        // confirmed mutation is dropped so it can never overwrite it).
        if let (Some(cid), Some(subscribed)) = (&page.channel_id, page.account_subscribed)
            && crate::api::is_channel_id(cid)
            && matches!(
                self.current_route(),
                Route::Remote(RemoteTarget::Channel(_), _)
            )
            && sub_seq == self.backend.account_sub_seq()
        {
            self.account_subs.confirm(cid, subscribed);
        }
        let playlist = matches!(
            self.current_route(),
            Route::Remote(RemoteTarget::Playlist(_), _)
        );
        let mut videos = match self.current_route() {
            Route::Feed(_) if append => std::mem::take(&mut self.feed_cards),
            Route::Search(_) if append => std::mem::take(&mut self.search_cards),
            Route::Remote(_, _) if append => std::mem::take(&mut self.discovery.page.videos),
            _ => Vec::new(),
        };
        let mut seen: HashSet<String> = if playlist {
            HashSet::new()
        } else {
            videos.iter().map(|card| card.id.clone()).collect()
        };
        let prev_videos = videos.len();
        let remaining = MAX_BROWSE_ITEMS.saturating_sub(videos.len());
        videos.extend(
            page.videos
                .drain(..)
                .filter(|card| playlist || seen.insert(card.id.clone()))
                .take(remaining),
        );
        let added_videos = videos.len().saturating_sub(prev_videos);
        let mut added_extras = 0usize;
        if !append {
            self.discovery.consumed.clear();
            let prev_title = std::mem::take(&mut self.discovery.page.title);
            let prev_desc = std::mem::take(&mut self.discovery.page.description);
            let prev_cid = self.discovery.page.channel_id.take();
            let prev_handle = std::mem::take(&mut self.discovery.page.handle);
            let prev_verified = self.discovery.page.verified;
            let prev_tabs = std::mem::take(&mut self.discovery.page.tabs);
            let prev_art = self.discovery.page.artwork.take();
            let prev_banner = self.discovery.page.banner.take();
            let prev_byline = std::mem::take(&mut self.discovery.page.byline);
            let prev_cs = self.discovery.page.channel_search_params.take();
            let prev_about = self.discovery.page.about.take();
            let prev_chips = std::mem::take(&mut self.discovery.page.topic_chips);
            self.discovery.page = page;
            // Continuation-based sort chips return fragment responses without header metadata; keep existing channel header!
            if self.discovery.page.title.is_empty() && !prev_title.is_empty() {
                self.discovery.page.title = prev_title;
                self.discovery.page.description = prev_desc;
                self.discovery.page.channel_id = prev_cid;
                self.discovery.page.handle = prev_handle;
                self.discovery.page.verified = prev_verified;
                self.discovery.page.tabs = prev_tabs;
                self.discovery.page.artwork = prev_art;
                self.discovery.page.banner = prev_banner;
                self.discovery.page.byline = prev_byline;
                self.discovery.page.channel_search_params = prev_cs;
                if self.discovery.page.about.is_none() {
                    self.discovery.page.about = prev_about;
                }
                if self.discovery.page.topic_chips.is_empty() {
                    self.discovery.page.topic_chips = prev_chips;
                }
            } else if self.discovery.page.channel_id == prev_cid
                && self.discovery.page.about.is_none()
                && prev_about.is_some()
            {
                // Preserve already-fetched About metadata across same-channel tab switches.
                self.discovery.page.about = prev_about;
            } else if self.discovery.page.topic_chips.is_empty()
                && !prev_chips.is_empty()
                && self.is_mixed_feed_route()
            {
                self.discovery.page.topic_chips = prev_chips;
            }
        } else {
            if let Some(token) = self.discovery.in_flight.take() {
                self.discovery.consumed.insert(token);
            }
            for link in page.links {
                if self.discovery.page.links.len() < 100
                    && !self
                        .discovery
                        .page
                        .links
                        .iter()
                        .any(|existing| existing.target == link.target)
                {
                    self.discovery.page.links.push(link);
                    added_extras += 1;
                }
            }
            for post in page.posts {
                if self.discovery.page.posts.len() < 100 {
                    self.discovery.page.posts.push(post);
                    added_extras += 1;
                }
            }
            self.discovery.page.continuation = page.continuation;
        }
        // FP4.5D.11A.1: the accumulated typed ordered entries land on the page (the
        // fresh-load branch above replaced the struct with the drained page).
        self.discovery.page.entries = entries;
        self.discovery.loaded = true;
        if (append && added_videos == 0 && added_entries == 0 && (playlist || added_extras == 0))
            || videos.len() >= MAX_BROWSE_ITEMS
            || self.discovery.consumed.len() >= 64
            || self
                .discovery
                .page
                .continuation
                .as_ref()
                .is_some_and(|token| self.discovery.consumed.contains(token))
        {
            self.discovery.page.continuation = None;
        }
        if crate::diagnostics::trace_enabled() {
            println!(
                "TRACE_DISCOVERY appended={append} videos={} links={} tabs={} posts={} more={}",
                videos.len(),
                self.discovery.page.links.len(),
                self.discovery.page.tabs.len(),
                self.discovery.page.posts.len(),
                self.discovery.page.continuation.is_some()
            );
        }
        match self.current_route() {
            Route::Feed(_) => self.feed_cards = videos,
            Route::Search(_) => self.search_cards = videos,
            _ => self.discovery.page.videos = videos,
        }
    }
    /// FP4.5D.6B.1: Search-route accumulation. The typed ordered entries are the single
    /// source of truth: continuation fragments append in their original upstream order,
    /// de-duplicated by stable identity (video id / link target), and the legacy
    /// `search_cards` grid plus the capped `page.links` list are projections of it so the
    /// unchanged Search UI renders exactly as before.
    pub(super) fn apply_search_page(&mut self, mut page: BrowsePage, append: bool) {
        let mut entries = if append {
            std::mem::take(&mut self.discovery.page.entries)
        } else {
            Vec::new()
        };
        let mut seen: HashSet<String> = entries.iter().map(FeedEntry::dedup_key).collect();
        let prev_len = entries.len();
        let remaining = MAX_BROWSE_ITEMS.saturating_sub(entries.len());
        entries.extend(
            page.entries
                .drain(..)
                .filter(|entry| seen.insert(entry.dedup_key()))
                .take(remaining),
        );
        let added_entries = entries.len().saturating_sub(prev_len);
        self.discovery.failed_continuation = None;
        if !append {
            self.discovery.consumed.clear();
            self.discovery.page = page;
        } else {
            if let Some(token) = self.discovery.in_flight.take() {
                self.discovery.consumed.insert(token);
            }
            for post in page.posts {
                if self.discovery.page.posts.len() < 100 {
                    self.discovery.page.posts.push(post);
                }
            }
            self.discovery.page.continuation = page.continuation;
        }
        self.discovery.page.entries = entries;
        self.discovery.search_flat = flatten_search_entries(&self.discovery.page.entries);
        self.search_cards = self
            .discovery
            .search_flat
            .iter()
            .filter_map(FeedEntry::video_card)
            .cloned()
            .collect();
        self.discovery.page.links = self
            .discovery
            .page
            .entries
            .iter()
            .filter_map(FeedEntry::link)
            .take(100)
            .cloned()
            .collect();
        self.discovery.loaded = true;
        if (append && added_entries == 0)
            || self.discovery.page.entries.len() >= MAX_BROWSE_ITEMS
            || self.discovery.consumed.len() >= 64
            || self
                .discovery
                .page
                .continuation
                .as_ref()
                .is_some_and(|token| self.discovery.consumed.contains(token))
        {
            self.discovery.page.continuation = None;
        }
        if crate::diagnostics::trace_enabled() {
            println!(
                "TRACE_DISCOVERY appended={append} entries={} videos={} links={} more={}",
                self.discovery.page.entries.len(),
                self.search_cards.len(),
                self.discovery.page.links.len(),
                self.discovery.page.continuation.is_some()
            );
        }
    }
}

trait QueueCardExt {
    fn from_card(card: &VideoCard) -> Self;
}

impl QueueCardExt for QueueEntry {
    fn from_card(card: &VideoCard) -> Self {
        Self {
            video_id: card.id.clone(),
            title: card.title.clone(),
            channel_name: card.channel.clone(),
            duration: card.duration.clone(),
            thumb_url: card.thumbnail_url.clone(),
            manual: false,
            unavailable: false,
        }
    }
}
