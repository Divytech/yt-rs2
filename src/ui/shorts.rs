//! FP4.5D.9 — Immersive native Shorts player.
//! Single-engine portrait viewer (`9:16`, `r=16`, `8 px` vertical margins),
//! synchronized full-card vertical slide animation (260 ms,
//! smoothstep), circular action dock, stationary
//! prev/next arrows, and dismissible comments drawer reusing existing state.

use std::collections::HashSet;
use std::time::Instant;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, Ui, Vec2, pos2, vec2,
};

use crate::api::{
    AccountActionKind, Comment, RemoteTarget, RydVotes, VideoCard, WatchLoad, is_channel_id,
    is_video_id,
};
use crate::mpv::PlaybackStatus;
use crate::mpv::state::PlaybackPhase;
use crate::storage::{CollectionKind, CollectionSummary, VideoLibraryFlags};
use crate::streams::quality::QualityMode;
use crate::thumbs::ThumbCache;

use super::controls::{RepliesView, comments_section};
use super::design;
use super::helpers::{UiAction, fit_aspect, fmt_time};
use super::pages::{watch_pop_divider, watch_pop_item, watch_pop_section, watch_pop_status};

pub const SHORTS_PLAYER_RADIUS: f32 = 16.0;
pub const SHORTS_VERTICAL_MARGIN: f32 = 8.0;
pub const SHORTS_ACTION_SIZE: f32 = 48.0;
pub const SHORTS_ACTION_ICON: f32 = 22.0;
pub const SHORTS_ACTION_GAP: f32 = 14.0;
pub const SHORTS_OVERLAY_BTN: f32 = 40.0;
pub const SHORTS_OVERLAY_PAD: f32 = 12.0;
pub const SHORTS_AVATAR_SIZE: f32 = 36.0;
pub const SHORTS_BOTTOM_INFO_PAD: f32 = 16.0;
pub const SHORTS_PROGRESS_H: f32 = 3.0;
pub const SHORTS_NAV_ARROW_SIZE: f32 = 42.0;
pub const SHORTS_NAV_ARROW_GAP: f32 = 12.0;
pub const SHORTS_DOCK_W: f32 = 56.0;
pub const SHORTS_DOCK_GAP: f32 = 12.0;
pub const SHORTS_SLIDE_GAP: f32 = 16.0;
pub const SHORTS_SLIDE_SECS: f32 = 0.260;
const COMMENTS_SECS: f32 = 0.240;
pub const SHORTS_NAV_GUARD_SECS: f32 = 0.420;
pub const SHORTS_HOVER_SECS: f32 = 0.140;
pub const SHORTS_OVERLAY_SECS: f32 = 0.160;
pub const SHORTS_MENU_SECS: f32 = 0.150;
pub const SHORTS_WHEEL_THRESHOLD: f32 = 64.0;
pub const SHORTS_SWIPE_THRESHOLD: f32 = 56.0;
pub const SHORTS_LEFT_META_MIN_W: f32 = 240.0;
pub const SHORTS_LEFT_META_MAX_W: f32 = 340.0;
pub const SHORTS_LEFT_META_GAP: f32 = 20.0;
pub const SHORTS_LEFT_META_BREAKPOINT: f32 = 760.0;
const SHORTS_WHEEL_IDLE_RESET_SECS: f64 = 0.18;

/// Snapshot of the outgoing Short painted during the synchronized vertical slide.
#[derive(Clone, Debug)]
pub struct ShortsSnapshot {
    pub title: String,
    pub channel: String,
    pub channel_avatar: String,
    pub views: String,
    pub likes: String,
    pub thumb_url: String,
    pub is_liked: Option<bool>,
    pub dislike_label: Option<String>,
    pub is_saved: bool,
}

impl ShortsSnapshot {
    #[cfg(test)]
    pub fn from_card(card: &VideoCard) -> Self {
        Self {
            title: card.title.clone(),
            channel: card.channel.clone(),
            channel_avatar: card.channel_avatar.clone(),
            views: card.meta.clone(),
            likes: String::new(),
            thumb_url: if card.thumbnail_url.is_empty() && is_video_id(&card.id) {
                format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", card.id)
            } else {
                card.thumbnail_url.clone()
            },
            is_liked: None,
            dislike_label: None,
            is_saved: false,
        }
    }
}

/// Active full-card vertical sliding transition state.
#[derive(Clone, Debug)]
pub struct ShortsSlideAnim {
    /// `+1` for Next (current slides up, incoming enters from below),
    /// `-1` for Previous (current slides down, incoming enters from above).
    pub direction: i8,
    pub outgoing: ShortsSnapshot,
    pub started: Instant,
    pub duration_secs: f32,
}

impl ShortsSlideAnim {
    pub fn progress_at(&self, elapsed_secs: f32) -> (f32, f32) {
        design::morph_progress(elapsed_secs, self.duration_secs)
    }

    /// Vertical offsets `(outgoing_y, incoming_y)` in logical pixels for a
    /// viewport of height `player_h`. Travel distance is `player_h + 16 px`.
    pub fn offsets(&self, eased: f32, player_h: f32) -> (f32, f32) {
        let travel = player_h + SHORTS_SLIDE_GAP;
        let dir = if self.direction >= 0 { 1.0 } else { -1.0 };
        let outgoing_y = -dir * eased * travel;
        let incoming_y = dir * (1.0 - eased) * travel;
        (outgoing_y, incoming_y)
    }
}

/// Per-session Shorts viewer state stored on `YtApp`.
/// Independent from global autoplay / repeat / watch-page settings.
pub struct ShortsSession {
    pub context: Vec<VideoCard>,
    pub index: usize,
    /// Local loop toggle — defaults `true`; never mutates global `loop_enabled` or `repeat_mode`.
    pub local_loop: bool,
    /// The current context came from the dedicated Shorts feed route
    /// (`Route::ShortsFeed`): the session extends automatically near the end
    /// of the available list. Page contexts (Home / Search / Channel) keep
    /// their exact finite behavior and never set this.
    pub feed_sourced: bool,
    pub comments_open: bool,
    pub desc_expanded: bool,
    pub slide: Option<ShortsSlideAnim>,
    pub nav_guard_until: Option<Instant>,
    pub wheel_accum: f32,
    pub last_wheel_time: f64,
    pub drag_accum_x: f32,
    pub drag_accum_y: f32,
    pub drag_triggered: bool,
}

impl Default for ShortsSession {
    fn default() -> Self {
        Self {
            context: Vec::new(),
            index: 0,
            local_loop: true,
            feed_sourced: false,
            comments_open: false,
            desc_expanded: false,
            slide: None,
            nav_guard_until: None,
            wheel_accum: 0.0,
            last_wheel_time: 0.0,
            drag_accum_x: 0.0,
            drag_accum_y: 0.0,
            drag_triggered: false,
        }
    }
}

impl ShortsSession {
    /// Load a deduplicated ordered Shorts list and position the cursor at `active_id`.
    /// When `cards` is empty or omits `active_id`, falls back to a single-item context.
    /// A new context always drops the dedicated-feed source marker (the feed
    /// open path re-marks it for its own context).
    pub fn load_context(&mut self, cards: Vec<VideoCard>, active_id: &str) {
        self.feed_sourced = false;
        let mut seen = HashSet::new();
        let mut dedup: Vec<VideoCard> = cards
            .into_iter()
            .filter(|c| is_video_id(&c.id) && c.is_short && seen.insert(c.id.clone()))
            .collect();
        if let Some(pos) = dedup.iter().position(|c| c.id == active_id) {
            self.context = dedup;
            self.index = pos;
        } else {
            dedup.clear();
            if is_video_id(active_id) {
                dedup.push(VideoCard {
                    id: active_id.to_owned(),
                    is_short: true,
                    ..Default::default()
                });
            }
            self.context = dedup;
            self.index = 0;
        }
        self.desc_expanded = false;
        self.slide = None;
        self.wheel_accum = 0.0;
    }

    pub fn ensure_single(&mut self, active_id: &str) {
        if self
            .context
            .get(self.index)
            .is_some_and(|c| c.id == active_id)
        {
            return;
        }
        if let Some(pos) = self.context.iter().position(|c| c.id == active_id) {
            self.index = pos;
        } else {
            self.load_context(Vec::new(), active_id);
        }
    }

    pub fn can_prev(&self) -> bool {
        self.index > 0
    }

    pub fn can_next(&self) -> bool {
        self.index + 1 < self.context.len()
    }

    /// Entries remaining after the cursor (`0` when the list is exhausted).
    pub fn remaining(&self) -> usize {
        self.context.len().saturating_sub(self.index + 1)
    }

    /// Dedicated Shorts feed: extends a feed-sourced context with newly
    /// applied feed entries (appending never shifts the cursor index) and
    /// keeps it deduplicated in first-seen order. Never called for page
    /// contexts (`feed_sourced` is false there).
    pub fn extend_context_from_feed(&mut self, cards: &[VideoCard]) {
        let mut known: HashSet<String> = self.context.iter().map(|c| c.id.clone()).collect();
        for card in cards {
            if is_video_id(&card.id) && card.is_short && known.insert(card.id.clone()) {
                self.context.push(card.clone());
            }
        }
    }

    pub fn current_card(&self) -> Option<&VideoCard> {
        self.context.get(self.index)
    }

    pub fn guard_active(&self, now: Instant) -> bool {
        self.nav_guard_until.is_some_and(|until| now < until)
    }

    /// Begin a guarded adjacent step (`direction = +1` next, `-1` prev).
    /// Returns the target video ID if the move was accepted.
    pub fn step(
        &mut self,
        direction: i8,
        outgoing: ShortsSnapshot,
        reduced_motion: bool,
        now: Instant,
    ) -> Option<String> {
        if self.guard_active(now) {
            return None;
        }
        let target_idx = if direction > 0 {
            if !self.can_next() {
                return None;
            }
            self.index + 1
        } else if direction < 0 {
            if !self.can_prev() {
                return None;
            }
            self.index - 1
        } else {
            return None;
        };
        let target_id = self.context[target_idx].id.clone();
        self.index = target_idx;
        self.desc_expanded = false;
        self.wheel_accum = 0.0;
        self.nav_guard_until =
            Some(now + std::time::Duration::from_secs_f32(SHORTS_NAV_GUARD_SECS));
        self.slide = if reduced_motion {
            None
        } else {
            Some(ShortsSlideAnim {
                direction: if direction > 0 { 1 } else { -1 },
                outgoing,
                started: now,
                duration_secs: SHORTS_SLIDE_SECS,
            })
        };
        Some(target_id)
    }

    /// Feed a vertical scroll delta (`dy > 0` scrolls up / prev, `dy < 0` scrolls down / next).
    /// Returns `Some(+1)` for next or `Some(-1)` for prev when the threshold is crossed.
    pub fn feed_wheel(&mut self, dy: f32, event_time: f64, now: Instant) -> Option<i8> {
        if !dy.is_finite() || dy.abs() < f32::EPSILON {
            return None;
        }
        if self.guard_active(now) {
            self.wheel_accum = 0.0;
            return None;
        }
        if event_time - self.last_wheel_time > SHORTS_WHEEL_IDLE_RESET_SECS {
            self.wheel_accum = 0.0;
        }
        self.last_wheel_time = event_time;
        // Reversing direction clears stale momentum from the opposite swipe.
        if (self.wheel_accum > 0.0 && dy < 0.0) || (self.wheel_accum < 0.0 && dy > 0.0) {
            self.wheel_accum = 0.0;
        }
        self.wheel_accum += dy;
        if self.wheel_accum <= -SHORTS_WHEEL_THRESHOLD {
            self.wheel_accum = 0.0;
            Some(1)
        } else if self.wheel_accum >= SHORTS_WHEEL_THRESHOLD {
            self.wheel_accum = 0.0;
            Some(-1)
        } else {
            None
        }
    }

    /// Accumulate a pointer/touch drag delta on the video surface and trigger one
    /// adjacent Short step when a predominantly vertical swipe crosses the threshold.
    pub fn feed_swipe_delta(&mut self, dx: f32, dy: f32, now: Instant) -> Option<i8> {
        if self.drag_triggered || !dx.is_finite() || !dy.is_finite() {
            return None;
        }
        self.drag_accum_x += dx;
        self.drag_accum_y += dy;
        if self.drag_accum_y.abs() < SHORTS_SWIPE_THRESHOLD
            || self.drag_accum_y.abs() <= self.drag_accum_x.abs() * 1.2
        {
            return None;
        }
        if self.guard_active(now) {
            return None;
        }
        self.drag_triggered = true;
        Some(if self.drag_accum_y < 0.0 { 1 } else { -1 })
    }

    pub fn reset_swipe(&mut self) {
        self.drag_accum_x = 0.0;
        self.drag_accum_y = 0.0;
        self.drag_triggered = false;
    }

    /// Drop a finished slide animation so idle frames stop repainting.
    pub fn tick_slide(&mut self, now: Instant, reduced_motion: bool) -> Option<(f32, f32)> {
        if reduced_motion {
            self.slide = None;
            return None;
        }
        let slide = self.slide.as_ref()?;
        let elapsed = now.saturating_duration_since(slide.started).as_secs_f32();
        let (raw, eased) = slide.progress_at(elapsed);
        if raw >= 1.0 {
            self.slide = None;
            None
        } else {
            Some((raw, eased))
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShortsPop {
    Share,
    Save,
    More,
    Quality,
}

#[derive(Clone, Copy, Debug)]
struct ShortsPopState {
    open: ShortsPop,
    opened_at: f64,
}

fn shorts_pop_id() -> egui::Id {
    egui::Id::unique("shorts-popover")
}

pub fn shorts_any_popup_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<ShortsPopState>(shorts_pop_id()).is_some())
}

pub fn close_shorts_popup(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<ShortsPopState>(shorts_pop_id()));
}

fn open_shorts_pop(ctx: &egui::Context, pop: ShortsPop, now: f64) {
    ctx.data_mut(|d| {
        d.insert_temp(
            shorts_pop_id(),
            ShortsPopState {
                open: pop,
                opened_at: now,
            },
        );
    });
}

fn toggle_shorts_pop(ctx: &egui::Context, pop: ShortsPop, now: f64) {
    ctx.data_mut(|d| {
        if d.get_temp::<ShortsPopState>(shorts_pop_id())
            .is_some_and(|s| s.open == pop)
        {
            d.remove::<ShortsPopState>(shorts_pop_id());
        } else {
            d.insert_temp(
                shorts_pop_id(),
                ShortsPopState {
                    open: pop,
                    opened_at: now,
                },
            );
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShortsIcon {
    Like,
    Dislike,
    Comments,
    Share,
    Save,
    Play,
    Pause,
    Volume,
    Muted,
    Quality,
    More,
    ArrowUp,
    ArrowDown,
    Close,
}

fn paint_shorts_icon(
    p: &egui::Painter,
    c: Pos2,
    size: f32,
    icon: ShortsIcon,
    color: Color32,
    filled: bool,
) {
    let s = size / 24.0;
    let pt = |x: f32, y: f32| pos2(c.x + (x - 12.0) * s, c.y + (y - 12.0) * s);
    let sw = (1.8 * s).max(1.3);
    let stroke = Stroke::new(sw, color);
    let poly = |pts: &[(f32, f32)], closed: bool| {
        let mapped: Vec<Pos2> = pts.iter().map(|&(x, y)| pt(x, y)).collect();
        if closed {
            p.add(egui::Shape::closed_line(mapped, stroke));
        } else {
            p.add(egui::Shape::line(mapped, stroke));
        }
    };
    match icon {
        ShortsIcon::Like | ShortsIcon::Dislike => {
            let fy = |y: f32| {
                if matches!(icon, ShortsIcon::Like) {
                    y
                } else {
                    24.0 - y
                }
            };
            let cuff = Rect::from_two_pos(pt(3.0, fy(10.5)), pt(6.8, fy(20.0)));
            let palm = vec![
                pt(7.2, fy(10.5)),
                pt(11.6, fy(3.6)),
                pt(13.2, fy(4.0)),
                pt(12.6, fy(9.5)),
                pt(19.6, fy(9.5)),
                pt(20.8, fy(11.2)),
                pt(19.0, fy(19.2)),
                pt(17.5, fy(20.0)),
                pt(7.2, fy(20.0)),
            ];
            if filled {
                p.rect_filled(cuff, 1.5, color);
                p.add(egui::Shape::convex_polygon(palm, color, Stroke::NONE));
            } else {
                p.rect_stroke(cuff, 1.5, stroke, egui::StrokeKind::Middle);
                p.add(egui::Shape::closed_line(palm, stroke));
            }
        }
        ShortsIcon::Comments => {
            let pts = [
                (4.0, 5.0),
                (20.0, 5.0),
                (20.0, 16.0),
                (10.0, 16.0),
                (5.0, 20.5),
                (5.0, 16.0),
                (4.0, 16.0),
            ];
            if filled {
                p.add(egui::Shape::closed_line(
                    pts.iter().map(|&(x, y)| pt(x, y)).collect(),
                    Stroke::new(sw + 0.5, color),
                ));
                p.rect_filled(Rect::from_two_pos(pt(4.5, 5.5), pt(19.5, 15.5)), 1.0, color);
            } else {
                poly(&pts, true);
                p.line_segment([pt(8.0, 9.2), pt(16.0, 9.2)], stroke);
                p.line_segment([pt(8.0, 12.4), pt(13.5, 12.4)], stroke);
            }
        }
        ShortsIcon::Share => {
            p.circle_stroke(pt(6.0, 12.0), 2.3 * s, stroke);
            p.circle_stroke(pt(18.0, 6.0), 2.3 * s, stroke);
            p.circle_stroke(pt(18.0, 18.0), 2.3 * s, stroke);
            p.line_segment([pt(8.0, 10.9), pt(15.9, 7.1)], stroke);
            p.line_segment([pt(8.0, 13.1), pt(15.9, 16.9)], stroke);
        }
        ShortsIcon::Save => {
            let pts = [
                (6.0, 4.0),
                (18.0, 4.0),
                (18.0, 20.0),
                (12.0, 15.5),
                (6.0, 20.0),
            ];
            if filled {
                let mapped: Vec<Pos2> = pts.iter().map(|&(x, y)| pt(x, y)).collect();
                p.add(egui::Shape::convex_polygon(mapped, color, Stroke::NONE));
            } else {
                poly(&pts, true);
            }
        }
        ShortsIcon::Play => {
            let pts = vec![pt(8.0, 5.0), pt(19.0, 12.0), pt(8.0, 19.0)];
            p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        ShortsIcon::Pause => {
            p.rect_filled(Rect::from_two_pos(pt(7.0, 5.0), pt(10.5, 19.0)), 1.0, color);
            p.rect_filled(
                Rect::from_two_pos(pt(13.5, 5.0), pt(17.0, 19.0)),
                1.0,
                color,
            );
        }
        ShortsIcon::Volume => {
            let cone = vec![
                pt(4.0, 9.0),
                pt(8.5, 9.0),
                pt(13.5, 5.0),
                pt(13.5, 19.0),
                pt(8.5, 15.0),
                pt(4.0, 15.0),
            ];
            p.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));
            poly(&[(16.2, 9.0), (17.5, 12.0), (16.2, 15.0)], false);
            poly(&[(18.8, 6.5), (20.8, 12.0), (18.8, 17.5)], false);
        }
        ShortsIcon::Muted => {
            let cone = vec![
                pt(4.0, 9.0),
                pt(8.5, 9.0),
                pt(13.5, 5.0),
                pt(13.5, 19.0),
                pt(8.5, 15.0),
                pt(4.0, 15.0),
            ];
            p.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));
            p.line_segment([pt(16.0, 9.2), pt(21.0, 14.8)], stroke);
            p.line_segment([pt(21.0, 9.2), pt(16.0, 14.8)], stroke);
        }
        ShortsIcon::Quality => {
            for (y, kx) in [(7.5, 9.0), (12.0, 15.5), (16.5, 10.5)] {
                p.line_segment([pt(4.5, y), pt(19.5, y)], stroke);
                p.circle_filled(pt(kx, y), 2.1 * s, color);
            }
        }
        ShortsIcon::More => {
            for y in [6.0, 12.0, 18.0] {
                p.circle_filled(pt(12.0, y), 1.8 * s, color);
            }
        }
        ShortsIcon::ArrowUp => {
            poly(&[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)], false);
        }
        ShortsIcon::ArrowDown => {
            poly(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)], false);
        }
        ShortsIcon::Close => {
            p.line_segment([pt(6.0, 6.0), pt(18.0, 18.0)], stroke);
            p.line_segment([pt(18.0, 6.0), pt(6.0, 18.0)], stroke);
        }
    }
}

pub struct ShortsPageProps<'a> {
    pub active_video_id: &'a str,
    pub tex_id: Option<egui::TextureId>,
    pub retained_size: Option<(i64, i64)>,
    pub watch: Option<&'a WatchLoad>,
    pub loading_watch: bool,
    pub status: &'a PlaybackStatus,
    pub phase: PlaybackPhase,
    pub quality: QualityMode,
    pub variants: &'a [(u64, Vec<u64>)],
    pub has_hls: bool,
    pub maximized: bool,
    pub video_size_px: &'a mut [i32; 2],
    pub library_flags: &'a VideoLibraryFlags,
    pub playlists: &'a [CollectionSummary],
    pub watched_ids: &'a HashSet<String>,
    pub signed_in: bool,
    pub account_liked: Option<bool>,
    /// FP4.6C: verified Google-account subscription state for the current short's
    /// channel (shared with Channel / Watch; `None` = Unknown — never fabricated).
    pub account_subscribed: Option<bool>,
    pub account_playlists: Option<&'a super::account_library::AccountPlaylistMenuCtx<'a>>,
    pub ryd_enabled: bool,
    pub ryd_votes: Option<&'a RydVotes>,
    pub comments: &'a [Comment],
    pub expanded_comments: &'a HashSet<String>,
    pub loading_comments: bool,
    pub has_more_comments: bool,
    pub replies: Option<RepliesView<'a>>,
    pub reduced_motion: bool,
    /// Optional dedicated-feed pagination state (`None` for page-sourced Shorts).
    pub feed_status: Option<ShortsFeedStatus>,
}

/// Non-intrusive pagination status shown below the Next arrow for feed-sourced Shorts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortsFeedStatus {
    LoadingMore,
    Failed,
    Exhausted,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShortsLayout {
    pub player_size: Vec2,
    pub left_meta_w: f32,
    pub drawer_w: f32,
    pub overlay_drawer: bool,
}

/// Compute Shorts geometry dynamically from the available content rect — NO fixed
/// max player height restriction. When maximized on a sufficiently wide viewport,
/// channel/title/description metadata moves into a dedicated left column beside the
/// video instead of overlapping it.
pub fn compute_shorts_layout(avail: Vec2, comments_open: bool, maximized: bool) -> ShortsLayout {
    let arrow_reserve = SHORTS_NAV_ARROW_SIZE + 18.0;
    let dock_reserve = SHORTS_DOCK_GAP + SHORTS_DOCK_W;
    let overlay_drawer = comments_open && avail.x < 920.0;
    let inline_drawer_w = if comments_open && !overlay_drawer {
        (avail.x * 0.29).clamp(290.0, 360.0) + 14.0
    } else {
        0.0
    };
    let left_meta_w = if maximized && avail.x >= SHORTS_LEFT_META_BREAKPOINT {
        ((avail.x - inline_drawer_w) * 0.24).clamp(SHORTS_LEFT_META_MIN_W, SHORTS_LEFT_META_MAX_W)
    } else {
        0.0
    };
    let left_reserve = if left_meta_w > 0.0 {
        left_meta_w + SHORTS_LEFT_META_GAP
    } else {
        0.0
    };
    let max_h = avail.y.max(120.0);
    let max_w =
        (avail.x - left_reserve - dock_reserve - arrow_reserve - inline_drawer_w - 8.0).max(120.0);
    let player_h = max_h.min(max_w * (16.0 / 9.0));
    let player_w = player_h * (9.0 / 16.0);
    let drawer_w = if comments_open {
        (inline_drawer_w - 14.0)
            .max(290.0)
            .min((avail.x - 24.0).max(240.0))
    } else {
        0.0
    };
    ShortsLayout {
        player_size: vec2(player_w, player_h),
        left_meta_w,
        drawer_w,
        overlay_drawer,
    }
}

/// Interpolate both native endpoints at the current viewport size. On narrow
/// layouts only the overlay moves. The video keeps its portrait aspect.
fn comments_layout(avail: Rect, maximized: bool, t: f32) -> (ShortsLayout, Rect, Rect) {
    let closed = compute_shorts_layout(avail.size(), false, maximized);
    let open = compute_shorts_layout(avail.size(), true, maximized);
    let layout = ShortsLayout {
        player_size: egui::lerp(closed.player_size..=open.player_size, t),
        left_meta_w: egui::lerp(closed.left_meta_w..=open.left_meta_w, t),
        ..open
    };
    let reserve = if open.left_meta_w > 0.0 {
        open.left_meta_w + SHORTS_LEFT_META_GAP
    } else {
        0.0
    };
    let width = if open.overlay_drawer {
        avail.width()
    } else {
        (avail.width() - open.drawer_w - 14.0)
            .max(reserve + open.player_size.x + SHORTS_DOCK_GAP + SHORTS_DOCK_W)
    };
    let stage = Rect::from_min_size(
        avail.min,
        vec2(egui::lerp(avail.width()..=width, t), avail.height()),
    );
    let right = if open.overlay_drawer {
        avail.right() - open.drawer_w
    } else {
        avail.left() + width + 14.0
    };
    let drawer = Rect::from_min_size(
        pos2(egui::lerp(avail.right()..=right, t), avail.top()),
        vec2(open.drawer_w, avail.height()),
    );
    (layout, stage, drawer)
}

/// Center-crop UV rect so non-portrait thumbnails (16:9 / 4:3) fill the 9:16 card cleanly.
pub(crate) fn cover_uv(tex_size: Vec2, target_size: Vec2) -> Rect {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 || target_size.x <= 0.0 || target_size.y <= 0.0 {
        return Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    }
    let tex_ratio = tex_size.x / tex_size.y;
    let target_ratio = target_size.x / target_size.y;
    let (half_u, half_v) = if tex_ratio > target_ratio {
        (0.5 * (target_ratio / tex_ratio), 0.5)
    } else {
        (0.5, 0.5 * (tex_ratio / target_ratio))
    };
    Rect::from_min_max(
        pos2(0.5 - half_u, 0.5 - half_v),
        pos2(0.5 + half_u, 0.5 + half_v),
    )
}

/// Keep Shorts portrait aspect during reloads/buffering when `status` briefly resets to `0×0`.
pub(crate) fn fit_shorts_size(
    avail: Vec2,
    status_w: i64,
    status_h: i64,
    retained_size: Option<(i64, i64)>,
) -> Vec2 {
    let (w, h) = if status_w > 0 && status_h > 0 {
        (status_w, status_h)
    } else if let Some((rw, rh)) = retained_size.filter(|&(rw, rh)| rw > 0 && rh > 0) {
        (rw, rh)
    } else {
        (9, 16)
    };
    fit_aspect(avail, w, h)
}

/// Normalize wheel deltas across Windows `Line` notches, `Page` steps, and trackpad `Point` events.
pub(crate) fn wheel_event_dy(unit: egui::MouseWheelUnit, delta_y: f32) -> f32 {
    match unit {
        egui::MouseWheelUnit::Point => delta_y,
        egui::MouseWheelUnit::Line => delta_y * SHORTS_WHEEL_THRESHOLD,
        egui::MouseWheelUnit::Page => delta_y * SHORTS_WHEEL_THRESHOLD * 2.0,
    }
}

/// White high-contrast unsubscribed Subscribe pill; legible subscribed state across themes.
pub(crate) fn subscribe_button_colors(
    subbed: bool,
    overlaid: bool,
    dark_mode: bool,
) -> (Color32, Color32, Stroke) {
    if !subbed {
        let stroke = if !overlaid && !dark_mode {
            Stroke::new(1.0, Color32::from_black_alpha(36))
        } else {
            Stroke::NONE
        };
        (Color32::WHITE, Color32::from_rgb(0x0F, 0x0F, 0x0F), stroke)
    } else if overlaid || dark_mode {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 42),
            Color32::WHITE,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 72)),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(15, 15, 15, 22),
            Color32::from_rgb(0x0F, 0x0F, 0x0F),
            Stroke::new(1.0, Color32::from_black_alpha(32)),
        )
    }
}

/// Ordered HTTPS poster candidates preferring original-resolution vertical Shorts art
/// over YouTube's `hqdefault`/`mqdefault` low-res fallbacks.
pub(crate) fn shorts_thumb_candidates(id: &str, card_url: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |u: String| {
        if !u.is_empty() && !out.contains(&u) {
            out.push(u);
        }
    };
    let low_res = card_url.is_empty()
        || card_url.contains("/hqdefault.")
        || card_url.contains("/mqdefault.")
        || card_url.contains("/default.");
    if !low_res {
        push(card_url.to_owned());
    }
    if is_video_id(id) {
        push(format!("https://i.ytimg.com/vi/{id}/oardefault.jpg"));
        push(format!("https://i.ytimg.com/vi/{id}/maxresdefault.jpg"));
        push(format!("https://i.ytimg.com/vi/{id}/sddefault.jpg"));
        if !card_url.is_empty() {
            push(card_url.to_owned());
        }
        push(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));
    } else if !card_url.is_empty() {
        push(card_url.to_owned());
    }
    out
}

fn extract_yt_thumb_id(url: &str) -> &str {
    url.split("/vi/")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .filter(|id| is_video_id(id))
        .unwrap_or("")
}

fn paint_cover_thumb(
    ui: &mut Ui,
    rect: Rect,
    video_id: &str,
    url: &str,
    rounding: f32,
    thumbs: &mut ThumbCache,
) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(rounding as u8),
        Color32::from_rgb(0x08, 0x08, 0x09),
    );
    let candidates = shorts_thumb_candidates(video_id, url);
    if !candidates.is_empty()
        && let Some((tex_id, tex_size)) = thumbs.texture_hq(ui, &candidates)
    {
        egui::Image::new((tex_id, rect.size()))
            .uv(cover_uv(tex_size, rect.size()))
            .corner_radius(rounding)
            .paint_at(ui, rect);
    }
}

fn paint_shadow_galley(
    p: &egui::Painter,
    pos: Pos2,
    galley: std::sync::Arc<egui::Galley>,
    color: Color32,
    shadow: bool,
) {
    if shadow {
        p.galley(
            pos + vec2(0.0, 1.0),
            galley.clone(),
            Color32::from_black_alpha(165),
        );
    }
    p.galley(pos, galley, color);
}

fn action_circle_bg(
    dark_mode: bool,
    hover_t: f32,
    active: bool,
    visuals: &egui::Visuals,
) -> Color32 {
    if active {
        return visuals.selection.bg_fill;
    }
    let alpha = if dark_mode {
        (0.14 + 0.10 * hover_t) * 255.0
    } else {
        (0.10 + 0.08 * hover_t) * 255.0
    }
    .round() as u8;
    if dark_mode {
        Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
    } else {
        Color32::from_rgba_unmultiplied(15, 16, 22, alpha)
    }
}

fn overlay_circle_button(
    ui: &mut Ui,
    rect: Rect,
    icon: ShortsIcon,
    label: &str,
    opacity: f32,
) -> egui::Response {
    let resp = ui.interact(
        rect,
        ui.make_persistent_id(("shorts-ov", label)),
        Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov_t = design::timed_bool(ui, resp.id.with("hov"), resp.hovered(), SHORTS_HOVER_SECS);
    let bg_a = ((148.0 + 42.0 * hov_t) * opacity).round().clamp(0.0, 255.0) as u8;
    let fg_a = (255.0 * opacity).round().clamp(0.0, 255.0) as u8;
    let bg = Color32::from_rgba_unmultiplied(0, 0, 0, bg_a);
    let fg = Color32::from_rgba_unmultiplied(255, 255, 255, fg_a);
    ui.painter()
        .circle_filled(rect.center(), rect.width() * 0.5, bg);
    paint_shorts_icon(ui.painter(), rect.center(), 20.0, icon, fg, false);
    if resp.has_focus() {
        ui.painter().circle_stroke(
            rect.center(),
            rect.width() * 0.5,
            Stroke::new(2.0, ui.visuals().selection.stroke.color),
        );
    }
    resp
}

fn paint_avatar_circle(ui: &mut Ui, rect: Rect, url: &str, name: &str, thumbs: &mut ThumbCache) {
    if !url.is_empty()
        && let Some((tex, size)) = thumbs.texture(ui, rect, url)
    {
        let uv = super::pages::square_crop_uv(size);
        egui::Image::new((tex, rect.size()))
            .uv(uv)
            .corner_radius(rect.width().min(rect.height()) * 0.5)
            .paint_at(ui, rect);
        return;
    }
    design::paint_initials_avatar(ui, rect, name);
}

fn paint_progress_bar(
    ui: &mut Ui,
    player_rect: Rect,
    time_pos: f64,
    duration: f64,
    seekable: bool,
    interactive: bool,
    acts: &mut Vec<UiAction>,
) {
    let inset_x = 12.0;
    let bar_rect = Rect::from_min_max(
        pos2(
            player_rect.min.x + inset_x,
            player_rect.max.y - SHORTS_PROGRESS_H - 6.0,
        ),
        pos2(player_rect.max.x - inset_x, player_rect.max.y - 6.0),
    );
    let track_bg = Color32::from_rgba_unmultiplied(255, 255, 255, 72);
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::same(2), track_bg);
    let frac = if duration.is_finite() && duration > 0.0 {
        (time_pos / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    if frac > 0.0 {
        let fill_rect = Rect::from_min_max(
            bar_rect.min,
            pos2(bar_rect.min.x + bar_rect.width() * frac, bar_rect.max.y),
        );
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(2), design::SEEKBAR_COLOR);
    }
    if interactive && seekable && duration > 0.0 {
        let hit_rect = Rect::from_min_max(
            pos2(bar_rect.min.x, bar_rect.min.y - 9.0),
            pos2(bar_rect.max.x, bar_rect.max.y + 6.0),
        );
        let resp = ui.interact(
            hit_rect,
            ui.make_persistent_id("shorts-progress-seek"),
            Sense::click_and_drag(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Slider, true, "Playback position")
        });
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let knob_x = bar_rect.min.x + bar_rect.width() * frac;
            ui.painter()
                .circle_filled(pos2(knob_x, bar_rect.center().y), 5.0, Color32::WHITE);
        }
        if (resp.clicked() || resp.dragged())
            && let Some(ptr) = resp.interact_pointer_pos()
        {
            let target_frac =
                ((ptr.x - bar_rect.min.x) / bar_rect.width().max(1.0)).clamp(0.0, 1.0);
            let target = target_frac as f64 * duration;
            if resp.dragged() {
                acts.push(UiAction::ScrubSeek(target));
            } else {
                acts.push(UiAction::Seek(target));
            }
        }
    }
}

/// Paint the static outgoing Short card during the vertical slide transition.
fn paint_outgoing_card(
    ui: &mut Ui,
    player_rect: Rect,
    dock_rect: Rect,
    snap: &ShortsSnapshot,
    show_overlay_meta: bool,
    thumbs: &mut ThumbCache,
) {
    ui.painter().rect_filled(
        player_rect,
        CornerRadius::same(SHORTS_PLAYER_RADIUS as u8),
        Color32::from_rgb(0x08, 0x08, 0x09),
    );
    if !snap.thumb_url.is_empty() {
        paint_cover_thumb(
            ui,
            player_rect,
            extract_yt_thumb_id(&snap.thumb_url),
            &snap.thumb_url,
            SHORTS_PLAYER_RADIUS,
            thumbs,
        );
    }
    if show_overlay_meta {
        let info_left = player_rect.min.x + SHORTS_BOTTOM_INFO_PAD;
        let info_w = (player_rect.width() - SHORTS_BOTTOM_INFO_PAD * 2.0).max(80.0);
        let mut y = player_rect.max.y - SHORTS_BOTTOM_INFO_PAD - 10.0;
        if !snap.views.is_empty() {
            let g = ui.painter().layout(
                snap.views.clone(),
                FontId::proportional(11.5),
                Color32::from_rgba_unmultiplied(240, 242, 246, 245),
                info_w,
            );
            y -= g.size().y;
            paint_shadow_galley(ui.painter(), pos2(info_left, y), g, Color32::WHITE, true);
            y -= 4.0;
        }
        if !snap.title.is_empty() {
            let g = ui.painter().layout(
                snap.title.clone(),
                FontId::proportional(15.0),
                Color32::WHITE,
                info_w,
            );
            let title_h = g.size().y.min(44.0);
            y -= title_h;
            let clip_p = ui.painter().with_clip_rect(Rect::from_min_size(
                pos2(info_left, y),
                vec2(info_w, title_h),
            ));
            paint_shadow_galley(&clip_p, pos2(info_left, y), g, Color32::WHITE, true);
            y -= 10.0;
        }
        let av_rect = Rect::from_min_size(
            pos2(info_left, y - SHORTS_AVATAR_SIZE),
            vec2(SHORTS_AVATAR_SIZE, SHORTS_AVATAR_SIZE),
        );
        paint_avatar_circle(ui, av_rect, &snap.channel_avatar, &snap.channel, thumbs);
        if !snap.channel.is_empty() {
            let ch_pos = pos2(av_rect.max.x + 10.0, av_rect.center().y);
            ui.painter().text(
                ch_pos + vec2(0.0, 1.0),
                Align2::LEFT_CENTER,
                &snap.channel,
                FontId::proportional(13.5),
                Color32::from_black_alpha(165),
            );
            ui.painter().text(
                ch_pos,
                Align2::LEFT_CENTER,
                &snap.channel,
                FontId::proportional(13.5),
                Color32::WHITE,
            );
        }
    }
    paint_progress_bar(ui, player_rect, 0.0, 0.0, false, false, &mut Vec::new());

    // Outgoing action dock moves together with the outgoing player card.
    let dark = ui.visuals().dark_mode;
    let total_h = SHORTS_ACTION_SIZE * 5.0 + 18.0 * 5.0 + SHORTS_ACTION_GAP * 4.0;
    let mut btn_y = (dock_rect.max.y - total_h - 8.0).max(dock_rect.min.y);
    let specs: [(ShortsIcon, &str, bool); 5] = [
        (
            ShortsIcon::Like,
            if snap.likes.is_empty() {
                "Like"
            } else {
                &snap.likes
            },
            snap.is_liked == Some(true),
        ),
        (
            ShortsIcon::Dislike,
            snap.dislike_label.as_deref().unwrap_or("Dislike"),
            snap.is_liked == Some(false),
        ),
        (ShortsIcon::Comments, "Comments", false),
        (ShortsIcon::Share, "Share", false),
        (ShortsIcon::Save, "Save", snap.is_saved),
    ];
    for (icon, caption, active) in specs {
        let c_rect = Rect::from_center_size(
            pos2(dock_rect.center().x, btn_y + SHORTS_ACTION_SIZE * 0.5),
            vec2(SHORTS_ACTION_SIZE, SHORTS_ACTION_SIZE),
        );
        let bg = action_circle_bg(dark, 0.0, active, ui.visuals());
        let fg = if active {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().text_color()
        };
        ui.painter()
            .circle_filled(c_rect.center(), SHORTS_ACTION_SIZE * 0.5, bg);
        paint_shorts_icon(
            ui.painter(),
            c_rect.center(),
            SHORTS_ACTION_ICON,
            icon,
            fg,
            active,
        );
        ui.painter().text(
            pos2(dock_rect.center().x, c_rect.max.y + 9.0),
            Align2::CENTER_CENTER,
            caption,
            FontId::proportional(11.5),
            ui.visuals().weak_text_color(),
        );
        btn_y += SHORTS_ACTION_SIZE + 18.0 + SHORTS_ACTION_GAP;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_action_dock(
    ui: &mut Ui,
    dock_rect: Rect,
    props: &ShortsPageProps<'_>,
    comments_open: bool,
    interactive: bool,
    acts: &mut Vec<UiAction>,
) {
    let like_label = props
        .watch
        .map(|w| w.details.likes.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Like");
    let dislike_owned = props
        .ryd_votes
        .filter(|_| props.ryd_enabled)
        .map(|r| r.dislikes.to_string());
    let dislike_label = dislike_owned.as_deref().unwrap_or("Dislike");
    let is_liked = props.account_liked == Some(true);
    let is_disliked = props.account_liked == Some(false);
    let is_saved = props.library_flags.in_favorites || props.library_flags.in_watch_later;
    let can_rate = props.signed_in && props.watch.is_some();

    let count = 5.0;
    let label_h = 16.0;
    let avail_h = dock_rect.height().max(240.0);
    let gap = if avail_h
        >= count * (SHORTS_ACTION_SIZE + label_h) + (count - 1.0) * SHORTS_ACTION_GAP + 16.0
    {
        SHORTS_ACTION_GAP
    } else {
        ((avail_h - count * (SHORTS_ACTION_SIZE + label_h)) / (count - 1.0))
            .clamp(4.0, SHORTS_ACTION_GAP)
    };
    let step = SHORTS_ACTION_SIZE + label_h + gap;
    let total_h = step * count - gap;
    let mut y = (dock_rect.max.y - total_h - 8.0).max(dock_rect.min.y);
    let dark = ui.visuals().dark_mode;
    let now = ui.input(|i| i.time);
    let open_pop = ui
        .ctx()
        .data(|d| d.get_temp::<ShortsPopState>(shorts_pop_id()))
        .map(|s| s.open);

    let items: [(ShortsIcon, &str, &str, bool, bool, ShortsBtnKind); 5] = [
        (
            ShortsIcon::Like,
            like_label,
            "Like",
            is_liked,
            can_rate,
            ShortsBtnKind::Like,
        ),
        (
            ShortsIcon::Dislike,
            dislike_label,
            "Dislike",
            is_disliked,
            can_rate,
            ShortsBtnKind::Dislike,
        ),
        (
            ShortsIcon::Comments,
            "Comments",
            "Comments",
            comments_open,
            true,
            ShortsBtnKind::Comments,
        ),
        (
            ShortsIcon::Share,
            "Share",
            "Share",
            open_pop == Some(ShortsPop::Share),
            true,
            ShortsBtnKind::Share,
        ),
        (
            ShortsIcon::Save,
            "Save",
            "Save",
            is_saved || open_pop == Some(ShortsPop::Save),
            props.watch.is_some(),
            ShortsBtnKind::Save,
        ),
    ];

    for (icon, caption, a11y, active, enabled, kind) in items {
        let c_rect = Rect::from_center_size(
            pos2(dock_rect.center().x, y + SHORTS_ACTION_SIZE * 0.5),
            vec2(SHORTS_ACTION_SIZE, SHORTS_ACTION_SIZE),
        );
        let sense = if interactive {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = ui.interact(c_rect, ui.make_persistent_id(("shorts-dock", a11y)), sense);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, a11y));
        if resp.hovered() && interactive && enabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let hov_t = design::timed_bool(
            ui,
            resp.id.with("hov"),
            resp.hovered() && interactive && enabled,
            SHORTS_HOVER_SECS,
        );
        let mut bg = action_circle_bg(dark, hov_t, active, ui.visuals());
        let mut fg = if active {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().text_color()
        };
        if !enabled {
            bg = bg.gamma_multiply(0.55);
            fg = fg.gamma_multiply(0.55);
        }
        ui.painter()
            .circle_filled(c_rect.center(), SHORTS_ACTION_SIZE * 0.5, bg);
        paint_shorts_icon(
            ui.painter(),
            c_rect.center(),
            SHORTS_ACTION_ICON,
            icon,
            fg,
            active
                && matches!(
                    icon,
                    ShortsIcon::Like | ShortsIcon::Dislike | ShortsIcon::Save
                ),
        );
        if resp.has_focus() {
            ui.painter().circle_stroke(
                c_rect.center(),
                SHORTS_ACTION_SIZE * 0.5,
                Stroke::new(2.0, ui.visuals().selection.stroke.color),
            );
        }
        ui.painter().text(
            pos2(dock_rect.center().x, c_rect.max.y + 9.0),
            Align2::CENTER_CENTER,
            caption,
            FontId::proportional(11.5),
            ui.visuals().weak_text_color(),
        );

        let resp = match kind {
            ShortsBtnKind::Like if !props.signed_in => resp.on_hover_text("Sign in to like"),
            ShortsBtnKind::Dislike if !props.signed_in => resp.on_hover_text("Sign in to dislike"),
            _ => resp.on_hover_text(a11y),
        };
        if interactive && enabled && resp.clicked() {
            match kind {
                ShortsBtnKind::Like => acts.push(UiAction::AccountPerform(if is_liked {
                    AccountActionKind::RemoveLike
                } else {
                    AccountActionKind::Like
                })),
                ShortsBtnKind::Dislike => acts.push(UiAction::AccountPerform(if is_disliked {
                    AccountActionKind::RemoveLike
                } else {
                    AccountActionKind::Dislike
                })),
                ShortsBtnKind::Comments => acts.push(UiAction::ShortsToggleComments),
                ShortsBtnKind::Share => toggle_shorts_pop(ui.ctx(), ShortsPop::Share, now),
                ShortsBtnKind::Save => toggle_shorts_pop(ui.ctx(), ShortsPop::Save, now),
            }
        }
        y += step;
    }
}

enum ShortsBtnKind {
    Like,
    Dislike,
    Comments,
    Share,
    Save,
}

fn draw_shorts_popover(
    ctx: &egui::Context,
    anchor_area: Rect,
    props: &ShortsPageProps<'_>,
    local_loop: bool,
    acts: &mut Vec<UiAction>,
) {
    let Some(state) = ctx.data(|d| d.get_temp::<ShortsPopState>(shorts_pop_id())) else {
        return;
    };
    let now = ctx.input(|i| i.time);
    let fade = if ctx.global_style().animation_time == 0.0 {
        1.0
    } else {
        let t = ((now - state.opened_at) as f32 / SHORTS_MENU_SECS).clamp(0.0, 1.0);
        if t < 1.0 {
            ctx.request_repaint();
        }
        design::ease_out_cubic(t)
    };
    let pop_w = 240.0;
    let screen = ctx.content_rect();
    let pos = pos2(
        (anchor_area.max.x - pop_w)
            .clamp(screen.min.x + 8.0, (screen.max.x - pop_w - 8.0).max(8.0)),
        (anchor_area.min.y + SHORTS_OVERLAY_PAD + SHORTS_OVERLAY_BTN + 8.0)
            .clamp(screen.min.y + 8.0, (screen.max.y - 260.0).max(8.0)),
    );
    let dark = ctx.global_style().visuals.dark_mode;
    let pp = design::PopupPalette::for_theme(dark);
    let mut close = false;
    let resp = egui::Area::new(egui::Id::unique("shorts-popover-area"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            ui.multiply_opacity(fade);
            egui::Frame::NONE
                .fill(design::shell_popup_bg(dark))
                .stroke(Stroke::new(1.0, pp.border))
                .corner_radius(CornerRadius::same(11))
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    ui.set_width(pop_w - 10.0);
                    let vid = props.active_video_id;
                    let watch_opt = props.watch;
                    match state.open {
                        ShortsPop::Share => {
                            watch_pop_section(ui, "SHARE");
                            if watch_pop_item(ui, "Copy link", false) {
                                acts.push(UiAction::CopyVideoLink {
                                    video_id: vid.to_owned(),
                                    start: None,
                                });
                                close = true;
                            }
                            if props.status.time_pos >= 1.0
                                && watch_pop_item(ui, "Copy link at current time", false)
                            {
                                acts.push(UiAction::CopyVideoLink {
                                    video_id: vid.to_owned(),
                                    start: Some(props.status.time_pos.floor() as u64),
                                });
                                close = true;
                            }
                            if watch_pop_item(ui, "Open in browser", false) {
                                acts.push(UiAction::OpenVideoInBrowser(vid.to_owned()));
                                close = true;
                            }
                        }
                        ShortsPop::Save => {
                            watch_pop_section(ui, "LOCAL LIBRARY");
                            if watch_pop_item(ui, "Watch Later", props.library_flags.in_watch_later)
                            {
                                acts.push(UiAction::ToggleWatchLaterCurrent);
                                close = true;
                            }
                            if watch_pop_item(ui, "Favorites", props.library_flags.in_favorites) {
                                acts.push(UiAction::ToggleFavoriteCurrent);
                                close = true;
                            }
                            for p in props
                                .playlists
                                .iter()
                                .filter(|c| c.kind == CollectionKind::Playlist)
                            {
                                if watch_pop_item(
                                    ui,
                                    &format!("Add to playlist · {}", p.name),
                                    false,
                                ) {
                                    acts.push(UiAction::AddCurrentToPlaylist(p.id));
                                    close = true;
                                }
                            }
                            if let Some(ap) = props.account_playlists
                                && is_video_id(vid)
                            {
                                watch_pop_divider(ui);
                                watch_pop_section(ui, "GOOGLE ACCOUNT");
                                if watch_pop_item(ui, "Save to YT Watch Later", false) {
                                    acts.push(UiAction::AccountPerform(
                                        AccountActionKind::AddToPlaylist {
                                            playlist_id: "WL".into(),
                                            video_id: vid.to_owned(),
                                        },
                                    ));
                                    close = true;
                                }
                                super::account_library::draw_account_playlist_pop_items(
                                    ui, ap, vid, acts, &mut close,
                                );
                            }
                        }
                        ShortsPop::More => {
                            watch_pop_section(ui, "PLAYBACK");
                            if watch_pop_item(ui, "Loop this Short", local_loop) {
                                acts.push(UiAction::ShortsToggleLoop);
                                close = true;
                            }
                            if watch_pop_item(
                                ui,
                                &format!("Quality · {}", props.quality.label()),
                                false,
                            ) {
                                open_shorts_pop(ctx, ShortsPop::Quality, now);
                            }
                            if props.status.time_pos >= 2.0
                                && watch_pop_item(ui, "Restart from 0:00", false)
                            {
                                acts.push(UiAction::RestartVideo);
                                close = true;
                            }
                            watch_pop_divider(ui);
                            watch_pop_section(ui, "QUEUE");
                            if watch_pop_item(ui, "Play next", false) {
                                acts.push(UiAction::Enqueue {
                                    video_id: vid.to_owned(),
                                    next: true,
                                });
                                close = true;
                            }
                            if watch_pop_item(ui, "Add to queue", false) {
                                acts.push(UiAction::Enqueue {
                                    video_id: vid.to_owned(),
                                    next: false,
                                });
                                close = true;
                            }
                            if let Some(w) = watch_opt {
                                let d = &w.details;
                                let is_watched = props.watched_ids.contains(vid);
                                watch_pop_divider(ui);
                                watch_pop_section(ui, "VIDEO");
                                if watch_pop_item(ui, "Mark watched", is_watched) {
                                    acts.push(UiAction::MarkWatched {
                                        card: VideoCard {
                                            id: vid.to_owned(),
                                            title: d.title.clone(),
                                            channel: d.channel.clone(),
                                            channel_id: d.channel_id.clone(),
                                            duration: d.duration_text.clone(),
                                            is_short: true,
                                            ..Default::default()
                                        },
                                        watched: !is_watched,
                                    });
                                    close = true;
                                }
                                if props.signed_in && is_channel_id(&d.channel_id) {
                                    watch_pop_divider(ui);
                                    watch_pop_section(ui, "GOOGLE ACCOUNT");
                                    // FP4.6C: the verified subscription state for
                                    // this short's channel, same shared state the
                                    // Channel and Watch views show.
                                    match props.account_subscribed {
                                        Some(true) => {
                                            watch_pop_status(ui, "Subscribed (Account)", true);
                                        }
                                        Some(false) => {
                                            watch_pop_status(ui, "Not subscribed (Account)", false);
                                        }
                                        None => {
                                            watch_pop_status(ui, "Subscription: Unknown", false);
                                        }
                                    }
                                    if watch_pop_item(ui, "Subscribe (YT)", false) {
                                        acts.push(UiAction::AccountPerform(
                                            AccountActionKind::SubscribeChannel(
                                                d.channel_id.clone(),
                                            ),
                                        ));
                                        close = true;
                                    }
                                    if watch_pop_item(ui, "Unsubscribe (YT)", false) {
                                        acts.push(UiAction::AccountPerform(
                                            AccountActionKind::UnsubscribeChannel(
                                                d.channel_id.clone(),
                                            ),
                                        ));
                                        close = true;
                                    }
                                }
                            }
                        }
                        ShortsPop::Quality => {
                            ScrollArea::vertical()
                                .id_salt("shorts-quality-scroll")
                                .max_height(320.0)
                                .show(ui, |ui| {
                                    watch_pop_section(ui, "PLAYBACK PREFERENCE");
                                    for preset in [
                                        QualityMode::Auto,
                                        QualityMode::BestAvailable,
                                        QualityMode::BatterySaver,
                                        QualityMode::DataSaver,
                                    ] {
                                        if watch_pop_item(
                                            ui,
                                            &preset.label(),
                                            props.quality == preset,
                                        ) {
                                            acts.push(UiAction::SelectQuality(preset));
                                            close = true;
                                        }
                                    }
                                    if !props.variants.is_empty() || props.has_hls {
                                        watch_pop_divider(ui);
                                        watch_pop_section(ui, "AVAILABLE RESOLUTIONS");
                                    }
                                    for (h, fps_list) in props.variants {
                                        if fps_list.len() > 1 {
                                            for &fps in fps_list {
                                                let opt = QualityMode::Manual {
                                                    height: *h,
                                                    fps: Some(fps),
                                                };
                                                let label = match *h {
                                                    2160 => format!("{} · 4K", opt.label()),
                                                    1440 => format!("{} · 2K", opt.label()),
                                                    _ => opt.label(),
                                                };
                                                if watch_pop_item(ui, &label, props.quality == opt)
                                                {
                                                    acts.push(UiAction::SelectQuality(opt));
                                                    close = true;
                                                }
                                            }
                                        } else {
                                            let opt = QualityMode::Manual {
                                                height: *h,
                                                fps: None,
                                            };
                                            let label = match *h {
                                                2160 => format!("{} · 4K", opt.label()),
                                                1440 => format!("{} · 2K", opt.label()),
                                                _ => opt.label(),
                                            };
                                            if watch_pop_item(ui, &label, props.quality == opt) {
                                                acts.push(UiAction::SelectQuality(opt));
                                                close = true;
                                            }
                                        }
                                    }
                                    if props.has_hls
                                        && watch_pop_item(
                                            ui,
                                            "HLS",
                                            props.quality == QualityMode::Hls,
                                        )
                                    {
                                        acts.push(UiAction::SelectQuality(QualityMode::Hls));
                                        close = true;
                                    }
                                });
                        }
                    }
                });
        });

    let outside_click = ctx.input(|i| {
        i.pointer.any_click()
            && i.pointer
                .interact_pos()
                .is_some_and(|pt| !resp.response.rect.contains(pt))
            && (now - state.opened_at) > 0.05
    });
    if close || outside_click {
        close_shorts_popup(ctx);
    }
}

fn draw_comments_drawer(
    ui: &mut Ui,
    rect: Rect,
    props: &ShortsPageProps<'_>,
    comment_heights: &mut Vec<(f32, f32)>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let visuals = ui.visuals().clone();
    egui::Frame::NONE
        .fill(visuals.extreme_bg_color)
        .stroke(Stroke::new(1.0, visuals.window_stroke.color))
        .corner_radius(CornerRadius::same(12))
        .show(ui, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            let head_h = 46.0;
            ui.allocate_ui_with_layout(
                vec2(rect.width(), head_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new("Comments")
                            .size(16.0)
                            .strong()
                            .color(visuals.text_color()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(8.0);
                        let (close_rect, close_resp) =
                            ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                        close_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, "Close comments")
                        });
                        if close_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().circle_filled(
                                close_rect.center(),
                                15.0,
                                visuals.widgets.hovered.bg_fill,
                            );
                        }
                        paint_shorts_icon(
                            ui.painter(),
                            close_rect.center(),
                            18.0,
                            ShortsIcon::Close,
                            visuals.text_color(),
                            false,
                        );
                        if close_resp.clicked() {
                            acts.push(UiAction::ShortsToggleComments);
                        }
                    });
                },
            );
            ui.painter().line_segment(
                [
                    pos2(rect.min.x, rect.min.y + head_h),
                    pos2(rect.max.x, rect.min.y + head_h),
                ],
                Stroke::new(1.0, visuals.window_stroke.color),
            );
            let scroll_h = (rect.height() - head_h - 1.0).max(80.0);
            ScrollArea::vertical()
                .id_salt("shorts-comments-scroll")
                .max_height(scroll_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    let sorts = props
                        .watch
                        .map(|w| w.details.comment_sorts.as_slice())
                        .unwrap_or(&[]);
                    if props.comments.is_empty() && !props.loading_comments {
                        ui.add_space(28.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("No comments available.")
                                    .size(13.0)
                                    .color(visuals.weak_text_color()),
                            );
                        });
                    } else if comments_section(
                        ui,
                        props.comments,
                        sorts,
                        props.expanded_comments,
                        props.loading_comments,
                        props.has_more_comments,
                        comment_heights,
                        props.replies.as_ref(),
                        thumbs,
                        acts,
                    ) {
                        acts.push(UiAction::LoadMoreComments);
                    }
                    ui.add_space(12.0);
                });
        });
}

fn paint_nav_arrow(ui: &mut Ui, rect: Rect, up: bool, enabled: bool, label: &str) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(
        rect,
        ui.make_persistent_id(("shorts-nav-arrow", label)),
        sense,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov_t = design::timed_bool(
        ui,
        resp.id.with("hov"),
        resp.hovered() && enabled,
        SHORTS_HOVER_SECS,
    );
    let visuals = ui.visuals();
    let base_bg = if visuals.dark_mode {
        Color32::from_rgba_unmultiplied(
            255,
            255,
            255,
            if hov_t > 0.01 {
                36 + (22.0 * hov_t) as u8
            } else {
                30
            },
        )
    } else {
        visuals.widgets.inactive.bg_fill
    };
    let bg = if enabled {
        base_bg
    } else {
        base_bg.gamma_multiply(0.35)
    };
    let fg = if enabled {
        visuals.text_color()
    } else {
        visuals.weak_text_color().gamma_multiply(0.45)
    };
    ui.painter()
        .circle_filled(rect.center(), rect.width() * 0.5, bg);
    ui.painter().circle_stroke(
        rect.center(),
        rect.width() * 0.5,
        Stroke::new(
            1.0,
            visuals
                .window_stroke
                .color
                .gamma_multiply(if enabled { 0.8 } else { 0.35 }),
        ),
    );
    paint_shorts_icon(
        ui.painter(),
        rect.center(),
        20.0,
        if up {
            ShortsIcon::ArrowUp
        } else {
            ShortsIcon::ArrowDown
        },
        fg,
        false,
    );
    if resp.has_focus() && enabled {
        ui.painter().circle_stroke(
            rect.center(),
            rect.width() * 0.5,
            Stroke::new(2.0, visuals.selection.stroke.color),
        );
    }
    enabled && resp.on_hover_text(label).clicked()
}

#[allow(clippy::too_many_arguments)]
fn draw_shorts_metadata(
    ui: &mut Ui,
    rect: Rect,
    title: &str,
    channel: &str,
    channel_id: &str,
    channel_avatar: &str,
    views: &str,
    description: &str,
    status: &PlaybackStatus,
    ov_t: f32,
    subbed: bool,
    overlaid: bool,
    is_sliding: bool,
    desc_expanded: &mut bool,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let dark_mode = ui.visuals().dark_mode;
    let fg = if overlaid {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let weak_fg = if overlaid {
        Color32::from_rgba_unmultiplied(238, 240, 244, 240)
    } else {
        ui.visuals().weak_text_color()
    };
    let max_desc_h = if overlaid {
        (rect.height() * 0.42).clamp(60.0, 140.0)
    } else {
        (rect.height() * 0.38).clamp(80.0, 260.0)
    };
    let max_title_rows = match (overlaid, *desc_expanded) {
        (true, false) => 2,
        (true, true) => 4,
        (false, false) => 3,
        (false, true) => 5,
    };

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::bottom_up(Align::Min)),
        |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            if (!overlaid || ov_t > 0.25) && status.duration > 0.0 {
                let time_text = format!(
                    "{} / {}",
                    fmt_time(status.time_pos),
                    fmt_time(status.duration)
                );
                let time_fg = if overlaid {
                    Color32::from_rgba_unmultiplied(238, 240, 244, (230.0 * ov_t) as u8)
                } else {
                    weak_fg
                };
                if overlaid {
                    let g = ui.painter().layout(
                        time_text,
                        FontId::proportional(11.0),
                        time_fg,
                        rect.width().max(60.0),
                    );
                    let (tr, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                    paint_shadow_galley(ui.painter(), tr.min, g, time_fg, true);
                } else {
                    ui.label(RichText::new(time_text).size(11.0).color(time_fg));
                }
            }
            if *desc_expanded && !description.is_empty() {
                ScrollArea::vertical()
                    .id_salt("shorts-desc-scroll")
                    .max_height(max_desc_h)
                    .show(ui, |ui| {
                        ui.label(RichText::new(description).size(12.5).color(weak_fg));
                    });
            }
            if !views.is_empty() || !description.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if !views.is_empty() {
                        if overlaid {
                            let g = ui.painter().layout(
                                views.to_owned(),
                                FontId::proportional(11.5),
                                weak_fg,
                                rect.width().max(60.0),
                            );
                            let (vr, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                            paint_shadow_galley(ui.painter(), vr.min, g, weak_fg, true);
                        } else {
                            ui.label(RichText::new(views).size(12.0).color(weak_fg));
                        }
                    }
                    if !description.is_empty() {
                        let toggle = ui.add(
                            egui::Button::new(
                                RichText::new(if *desc_expanded { "Less" } else { "More" })
                                    .size(if overlaid { 11.5 } else { 12.0 })
                                    .strong()
                                    .color(fg),
                            )
                            .frame(false),
                        );
                        if toggle.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if toggle.clicked() && !is_sliding {
                            *desc_expanded = !*desc_expanded;
                        }
                    }
                });
            }
            if !title.is_empty() {
                let mut job = egui::text::LayoutJob::single_section(
                    title.to_owned(),
                    egui::TextFormat {
                        font_id: FontId::proportional(if overlaid { 15.0 } else { 16.5 }),
                        color: fg,
                        line_height: Some(if overlaid { 20.0 } else { 22.0 }),
                        ..Default::default()
                    },
                );
                job.wrap = egui::text::TextWrapping {
                    max_width: rect.width().max(60.0),
                    max_rows: max_title_rows,
                    break_anywhere: false,
                    overflow_character: Some('…'),
                };
                if overlaid {
                    let g = ui.painter().layout_job(job);
                    let (tr, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                    paint_shadow_galley(ui.painter(), tr.min, g, fg, true);
                } else {
                    ui.add(egui::Label::new(job).selectable(false));
                }
            }
            if !channel.is_empty() || !channel_id.is_empty() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 9.0;
                    let (av_rect, av_resp) = ui.allocate_exact_size(
                        vec2(SHORTS_AVATAR_SIZE, SHORTS_AVATAR_SIZE),
                        Sense::click(),
                    );
                    paint_avatar_circle(ui, av_rect, channel_avatar, channel, thumbs);
                    let ch_resp = ui.add(
                        egui::Button::new(
                            RichText::new(channel)
                                .size(if overlaid { 13.5 } else { 14.0 })
                                .strong()
                                .color(fg),
                        )
                        .frame(false),
                    );
                    if (av_resp.clicked() || ch_resp.clicked())
                        && !is_sliding
                        && is_channel_id(channel_id)
                    {
                        acts.push(UiAction::OpenRemote(RemoteTarget::Channel(
                            channel_id.to_owned(),
                        )));
                    }
                    if is_channel_id(channel_id) {
                        let sub_label = if subbed { "Subscribed" } else { "Subscribe" };
                        let (sub_fill, sub_fg, sub_stroke) =
                            subscribe_button_colors(subbed, overlaid, dark_mode);
                        let sub_btn = egui::Button::new(
                            RichText::new(sub_label).size(11.5).strong().color(sub_fg),
                        )
                        .fill(sub_fill)
                        .stroke(sub_stroke)
                        .corner_radius(CornerRadius::same(16))
                        .min_size(vec2(0.0, 29.0));
                        let s_resp = ui.add(sub_btn);
                        if s_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if s_resp.clicked() && !is_sliding {
                            acts.push(UiAction::ToggleSubscribeCurrent);
                        }
                    }
                });
            }
        },
    );
}

/// Renders initial loading, retryable network failure, or honest empty state
/// inside the exact same centered 9:16 portrait Shorts player frame so there is
/// no separate thumbnail-grid page or geometry jump when playback begins.
pub fn shorts_feed_state_view(
    ui: &mut Ui,
    maximized: bool,
    loading: bool,
    failed: bool,
    acts: &mut Vec<UiAction>,
) {
    let avail_rect = ui.available_rect_before_wrap();
    let layout = compute_shorts_layout(avail_rect.size(), false, maximized);
    let left_reserve = if layout.left_meta_w > 0.0 {
        layout.left_meta_w + SHORTS_LEFT_META_GAP
    } else {
        0.0
    };
    let group_w = left_reserve + layout.player_size.x + SHORTS_DOCK_GAP + SHORTS_DOCK_W;
    let arrow_reserve = SHORTS_NAV_ARROW_SIZE + 18.0;
    let group_left = (avail_rect.min.x
        + ((avail_rect.width() - arrow_reserve - group_w) * 0.5).max(0.0))
    .min((avail_rect.max.x - arrow_reserve - group_w).max(avail_rect.min.x));
    let player_top =
        avail_rect.min.y + ((avail_rect.height() - layout.player_size.y) * 0.5).max(0.0);
    let player_rect = Rect::from_min_size(
        pos2(group_left + left_reserve, player_top),
        layout.player_size,
    );

    ui.allocate_exact_size(avail_rect.size(), Sense::hover());
    ui.painter().rect_filled(
        player_rect,
        CornerRadius::same(SHORTS_PLAYER_RADIUS as u8),
        Color32::from_rgb(0x08, 0x08, 0x09),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(player_rect)
            .layout(Layout::top_down(Align::Center)),
        |ui| {
            ui.add_space((player_rect.height() * 0.5 - 38.0).max(0.0));
            if loading {
                ui.spinner();
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Loading Shorts…")
                        .size(14.0)
                        .color(Color32::from_rgba_unmultiplied(240, 242, 246, 215)),
                );
            } else if failed {
                ui.label(
                    RichText::new("Unable to load Shorts")
                        .size(15.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(10.0);
                if ui.button("Retry").clicked() {
                    acts.push(UiAction::RetryShortsFeed);
                }
            } else {
                ui.label(
                    RichText::new("No Shorts are available right now.")
                        .size(14.0)
                        .color(Color32::from_rgba_unmultiplied(220, 224, 232, 215)),
                );
            }
        },
    );
}

/// Render the immersive Shorts player page.
#[allow(clippy::too_many_arguments)]
pub fn shorts_page(
    ui: &mut Ui,
    session: &mut ShortsSession,
    props: &mut ShortsPageProps<'_>,
    comment_heights: &mut Vec<(f32, f32)>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let now_instant = Instant::now();
    let now_time = ui.input(|i| i.time);
    let reduced = props.reduced_motion || ui.style().animation_time == 0.0;
    let slide_progress = session.tick_slide(now_instant, reduced);
    if slide_progress.is_some() {
        ui.ctx().request_repaint();
    }

    let avail_rect = ui.available_rect_before_wrap();
    let phase = super::motion::phase(
        ui,
        egui::Id::unique("shorts-comments"),
        session.comments_open,
        if reduced { 0.0 } else { COMMENTS_SECS },
    );
    let drawer_t = design::smoothstep(phase);
    let (layout, stage_rect, drawer) = comments_layout(avail_rect, props.maximized, drawer_t);
    let target_size =
        compute_shorts_layout(avail_rect.size(), session.comments_open, props.maximized)
            .player_size;
    let show_left_meta = layout.left_meta_w > 0.0;
    let left_reserve = if show_left_meta {
        layout.left_meta_w + SHORTS_LEFT_META_GAP
    } else {
        0.0
    };
    let group_w = left_reserve + layout.player_size.x + SHORTS_DOCK_GAP + SHORTS_DOCK_W;
    let arrow_reserve = SHORTS_NAV_ARROW_SIZE + 18.0;
    let group_left = (stage_rect.min.x
        + ((stage_rect.width() - arrow_reserve - group_w) * 0.5).max(0.0))
    .min((stage_rect.max.x - arrow_reserve - group_w).max(stage_rect.min.x));
    let player_top =
        stage_rect.min.y + ((stage_rect.height() - layout.player_size.y) * 0.5).max(0.0);
    let left_meta_rect = Rect::from_min_size(
        pos2(group_left, player_top),
        vec2(layout.left_meta_w, layout.player_size.y),
    );
    let base_player_rect = Rect::from_min_size(
        pos2(group_left + left_reserve, player_top),
        layout.player_size,
    );
    let base_dock_rect = Rect::from_min_size(
        pos2(
            base_player_rect.max.x + SHORTS_DOCK_GAP,
            base_player_rect.min.y,
        ),
        vec2(SHORTS_DOCK_W, base_player_rect.height()),
    );

    // Wheel navigation scoped ONLY to the Shorts stage (never comments/popovers/expanded desc).
    let pop_open = shorts_any_popup_open(ui.ctx());
    let ptr_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
    let in_drawer = session.comments_open && ptr_pos.is_some_and(|p| drawer.contains(p));
    let in_desc_scroll = session.desc_expanded
        && show_left_meta
        && ptr_pos.is_some_and(|p| left_meta_rect.contains(p));
    if !pop_open && !in_drawer && !in_desc_scroll && ptr_pos.is_some_and(|p| stage_rect.contains(p))
    {
        let dy = ui.input(|i| {
            i.events.iter().fold(0.0f32, |acc, ev| {
                if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                    acc + wheel_event_dy(*unit, delta.y)
                } else {
                    acc
                }
            })
        });
        if let Some(dir) = session.feed_wheel(dy, now_time, now_instant) {
            if dir > 0 && session.can_next() {
                acts.push(UiAction::ShortsNext);
            } else if dir < 0 && session.can_prev() {
                acts.push(UiAction::ShortsPrev);
            }
        }
    }

    // Reserve the full Shorts canvas.
    ui.allocate_exact_size(avail_rect.size(), Sense::hover());

    // Synchronized vertical slide clip region: covers player + dock with 8 px top/bottom margins.
    let slide_clip = Rect::from_min_max(
        pos2(
            base_player_rect.min.x - 4.0,
            stage_rect.min.y - SHORTS_VERTICAL_MARGIN,
        ),
        pos2(
            base_dock_rect.max.x + 4.0,
            stage_rect.max.y + SHORTS_VERTICAL_MARGIN,
        ),
    );
    let (outgoing_y, incoming_y, sliding_outgoing) =
        if let (Some((_, eased)), Some(anim)) = (slide_progress, session.slide.as_ref()) {
            let (oy, iy) = anim.offsets(eased, base_player_rect.height());
            (oy, iy, Some(&anim.outgoing))
        } else {
            (0.0, 0.0, None)
        };
    let is_sliding = sliding_outgoing.is_some();

    let mut slide_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(slide_clip)
            .layout(Layout::top_down(Align::Min)),
    );
    slide_ui.set_clip_rect(slide_clip.intersect(ui.clip_rect()));

    if let Some(out_snap) = sliding_outgoing {
        let out_player = base_player_rect.translate(vec2(0.0, outgoing_y));
        let out_dock = base_dock_rect.translate(vec2(0.0, outgoing_y));
        paint_outgoing_card(
            &mut slide_ui,
            out_player,
            out_dock,
            out_snap,
            !show_left_meta,
            thumbs,
        );
    }

    let player_rect = base_player_rect.translate(vec2(0.0, incoming_y));
    let dock_rect = base_dock_rect.translate(vec2(0.0, incoming_y));

    // Rounded portrait player surface (`#080809`, r=16).
    slide_ui.painter().rect_filled(
        player_rect,
        CornerRadius::same(SHORTS_PLAYER_RADIUS as u8),
        Color32::from_rgb(0x08, 0x08, 0x09),
    );
    let thumb_url = session
        .current_card()
        .map(|c| c.thumbnail_url.as_str())
        .filter(|u| !u.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if is_video_id(props.active_video_id) {
                format!(
                    "https://i.ytimg.com/vi/{}/hqdefault.jpg",
                    props.active_video_id
                )
            } else {
                String::new()
            }
        });

    if props.phase == PlaybackPhase::Error {
        if !thumb_url.is_empty() || is_video_id(props.active_video_id) {
            paint_cover_thumb(
                &mut slide_ui,
                player_rect,
                props.active_video_id,
                &thumb_url,
                SHORTS_PLAYER_RADIUS,
                thumbs,
            );
        }
        slide_ui.painter().rect_filled(
            player_rect,
            CornerRadius::same(SHORTS_PLAYER_RADIUS as u8),
            Color32::from_rgba_unmultiplied(10, 11, 15, 195),
        );
        slide_ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(player_rect)
                .layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.add_space((player_rect.height() * 0.5 - 38.0).max(0.0));
                ui.label(
                    RichText::new("Unable to play this Short")
                        .size(15.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(10.0);
                if ui.button("Retry").clicked() && !is_sliding {
                    acts.push(UiAction::RetryWatch);
                }
            },
        );
    } else if let Some(tex) = props.tex_id {
        let draw_size = fit_shorts_size(
            player_rect.size(),
            props.status.width,
            props.status.height,
            props.retained_size,
        );
        // Keep the existing GL render target stable throughout a drawer transition.
        let render_size = fit_shorts_size(
            target_size,
            props.status.width,
            props.status.height,
            props.retained_size,
        );
        let ppp = ui.ctx().pixels_per_point();
        let target_px = [
            (render_size.x * ppp).round() as i32,
            (render_size.y * ppp).round() as i32,
        ];
        if target_px[0] > 0 && target_px[1] > 0 {
            *props.video_size_px = target_px;
        }
        let draw_rect = Rect::from_center_size(player_rect.center(), draw_size);
        let fills_card = (draw_size.x - player_rect.width()).abs() < 2.0
            && (draw_size.y - player_rect.height()).abs() < 2.0;
        let corner = if fills_card {
            SHORTS_PLAYER_RADIUS
        } else {
            0.0
        };
        egui::Image::new((tex, draw_rect.size()))
            .corner_radius(corner)
            .paint_at(&slide_ui, draw_rect);
    } else {
        let ppp = ui.ctx().pixels_per_point();
        let target_px = [
            (target_size.x * ppp).round() as i32,
            (target_size.y * ppp).round() as i32,
        ];
        if target_px[0] > 0 && target_px[1] > 0 {
            *props.video_size_px = target_px;
        }
        if !thumb_url.is_empty() || is_video_id(props.active_video_id) {
            paint_cover_thumb(
                &mut slide_ui,
                player_rect,
                props.active_video_id,
                &thumb_url,
                SHORTS_PLAYER_RADIUS,
                thumbs,
            );
        }
        if props.loading_watch || props.phase.is_active() {
            slide_ui.painter().text(
                player_rect.center(),
                Align2::CENTER_CENTER,
                "Loading…",
                FontId::proportional(14.0),
                Color32::from_rgba_unmultiplied(240, 242, 246, 215),
            );
        }
    }

    // Click player surface to play/pause, or drag vertically to swipe next/previous Short.
    if !is_sliding {
        let click_resp = slide_ui.interact(
            player_rect,
            slide_ui.make_persistent_id("shorts-video-surface"),
            Sense::click_and_drag(),
        );
        if click_resp.drag_started() {
            session.reset_swipe();
        }
        if click_resp.dragged() {
            let d = click_resp.drag_delta();
            if let Some(dir) = session.feed_swipe_delta(d.x, d.y, now_instant) {
                if dir > 0 && session.can_next() {
                    acts.push(UiAction::ShortsNext);
                } else if dir < 0 && session.can_prev() {
                    acts.push(UiAction::ShortsPrev);
                }
            }
        }
        let was_swipe = session.drag_triggered;
        if click_resp.drag_stopped() {
            session.reset_swipe();
        }
        if click_resp.clicked() && !was_swipe {
            acts.push(UiAction::TogglePause);
        }
    }

    let player_hovered = !is_sliding
        && (ptr_pos.is_some_and(|p| player_rect.contains(p)) || props.status.paused || pop_open);
    let ov_t = design::timed_bool(
        &slide_ui,
        egui::Id::unique("shorts-overlay-fade"),
        player_hovered,
        SHORTS_OVERLAY_SECS,
    );

    // Top circular overlay controls: 40 × 40 px, edge padding 12 px.
    let top_y = player_rect.min.y + SHORTS_OVERLAY_PAD;
    let play_rect = Rect::from_min_size(
        pos2(player_rect.min.x + SHORTS_OVERLAY_PAD, top_y),
        vec2(SHORTS_OVERLAY_BTN, SHORTS_OVERLAY_BTN),
    );
    let mute_rect = Rect::from_min_size(
        pos2(play_rect.max.x + 8.0, top_y),
        vec2(SHORTS_OVERLAY_BTN, SHORTS_OVERLAY_BTN),
    );
    let more_rect = Rect::from_min_size(
        pos2(
            player_rect.max.x - SHORTS_OVERLAY_PAD - SHORTS_OVERLAY_BTN,
            top_y,
        ),
        vec2(SHORTS_OVERLAY_BTN, SHORTS_OVERLAY_BTN),
    );
    let quality_rect = Rect::from_min_size(
        pos2(more_rect.min.x - 8.0 - SHORTS_OVERLAY_BTN, top_y),
        vec2(SHORTS_OVERLAY_BTN, SHORTS_OVERLAY_BTN),
    );
    let ov_alpha = ov_t.max(if is_sliding { 0.85 } else { 0.65 });
    let play_icon = if props.status.paused {
        ShortsIcon::Play
    } else {
        ShortsIcon::Pause
    };
    let mute_icon = if props.status.muted {
        ShortsIcon::Muted
    } else {
        ShortsIcon::Volume
    };
    let play_resp = overlay_circle_button(
        &mut slide_ui,
        play_rect,
        play_icon,
        if props.status.paused { "Play" } else { "Pause" },
        ov_alpha,
    );
    let mute_resp = overlay_circle_button(
        &mut slide_ui,
        mute_rect,
        mute_icon,
        if props.status.muted { "Unmute" } else { "Mute" },
        ov_alpha,
    );
    let quality_resp = overlay_circle_button(
        &mut slide_ui,
        quality_rect,
        ShortsIcon::Quality,
        "Quality",
        ov_alpha,
    );
    let more_resp = overlay_circle_button(
        &mut slide_ui,
        more_rect,
        ShortsIcon::More,
        "More options",
        ov_alpha,
    );
    if !is_sliding {
        if play_resp.clicked() {
            acts.push(UiAction::TogglePause);
        }
        if mute_resp.clicked() {
            acts.push(UiAction::ToggleMute);
        }
        if quality_resp.clicked() {
            toggle_shorts_pop(ui.ctx(), ShortsPop::Quality, now_time);
        }
        if more_resp.clicked() {
            toggle_shorts_pop(ui.ctx(), ShortsPop::More, now_time);
        }
    }

    // Channel avatar/name + white Subscribe pill + title/views/description.
    let fallback_card = session.current_card();
    let details = props.watch.map(|w| &w.details);
    let title = details
        .map(|d| d.title.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| fallback_card.map(|c| c.title.as_str()))
        .unwrap_or("");
    let channel = details
        .map(|d| d.channel.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| fallback_card.map(|c| c.channel.as_str()))
        .unwrap_or("");
    let channel_id = details
        .map(|d| d.channel_id.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| fallback_card.map(|c| c.channel_id.as_str()))
        .unwrap_or("");
    let channel_avatar = details
        .map(|d| d.channel_avatar.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| fallback_card.map(|c| c.channel_avatar.as_str()))
        .unwrap_or("");
    let views = details
        .map(|d| d.views.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| fallback_card.map(|c| c.meta.as_str()))
        .unwrap_or("");
    let description = details.map(|d| d.description.as_str()).unwrap_or("");

    let mut desc_expanded = session.desc_expanded;
    if show_left_meta {
        let meta_rect = Rect::from_min_max(
            pos2(left_meta_rect.min.x, left_meta_rect.min.y + 16.0),
            pos2(
                left_meta_rect.max.x,
                left_meta_rect.max.y - SHORTS_BOTTOM_INFO_PAD,
            ),
        );
        draw_shorts_metadata(
            ui,
            meta_rect,
            title,
            channel,
            channel_id,
            channel_avatar,
            views,
            description,
            props.status,
            ov_t,
            props.library_flags.subscribed_channel,
            false,
            is_sliding,
            &mut desc_expanded,
            thumbs,
            acts,
        );
    } else {
        let info_h = if desc_expanded {
            (player_rect.height() * 0.56).max(220.0)
        } else {
            196.0
        };
        let info_rect = Rect::from_min_max(
            pos2(
                player_rect.min.x + SHORTS_BOTTOM_INFO_PAD,
                (player_rect.max.y - info_h + 24.0).max(player_rect.min.y + 60.0),
            ),
            pos2(
                player_rect.max.x - SHORTS_BOTTOM_INFO_PAD,
                player_rect.max.y - SHORTS_BOTTOM_INFO_PAD,
            ),
        );
        draw_shorts_metadata(
            &mut slide_ui,
            info_rect,
            title,
            channel,
            channel_id,
            channel_avatar,
            views,
            description,
            props.status,
            ov_t,
            props.library_flags.subscribed_channel,
            true,
            is_sliding,
            &mut desc_expanded,
            thumbs,
            acts,
        );
    }
    session.desc_expanded = desc_expanded;

    // 3 px playback progress indicator at bottom of portrait player.
    paint_progress_bar(
        &mut slide_ui,
        player_rect,
        props.status.time_pos,
        props.status.duration,
        props.status.seekable,
        !is_sliding,
        acts,
    );

    // Synchronized circular action dock beside the portrait player.
    draw_action_dock(
        &mut slide_ui,
        dock_rect,
        props,
        session.comments_open,
        !is_sliding,
        acts,
    );

    // Stationary circular Prev/Next arrows (NO counter/text between them).
    let arrow_x = stage_rect.max.x - SHORTS_NAV_ARROW_SIZE - 8.0;
    let stack_h = SHORTS_NAV_ARROW_SIZE * 2.0 + SHORTS_NAV_ARROW_GAP;
    let arrow_top = stage_rect.center().y - stack_h * 0.5;
    let prev_rect = Rect::from_min_size(
        pos2(arrow_x, arrow_top),
        vec2(SHORTS_NAV_ARROW_SIZE, SHORTS_NAV_ARROW_SIZE),
    );
    let next_rect = Rect::from_min_size(
        pos2(arrow_x, prev_rect.max.y + SHORTS_NAV_ARROW_GAP),
        vec2(SHORTS_NAV_ARROW_SIZE, SHORTS_NAV_ARROW_SIZE),
    );
    if paint_nav_arrow(ui, prev_rect, true, session.can_prev(), "Previous Short") {
        acts.push(UiAction::ShortsPrev);
    }
    if paint_nav_arrow(ui, next_rect, false, session.can_next(), "Next Short") {
        acts.push(UiAction::ShortsNext);
    }
    if let Some(feed_status) = props.feed_status {
        let status_y = next_rect.max.y + 10.0;
        let status_rect = Rect::from_center_size(
            pos2(next_rect.center().x, status_y + 12.0),
            vec2(SHORTS_NAV_ARROW_SIZE + 28.0, 24.0),
        );
        match feed_status {
            ShortsFeedStatus::LoadingMore if session.remaining() <= 1 => {
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(status_rect)
                        .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
                    |ui| {
                        ui.add(egui::Spinner::new().size(16.0));
                    },
                );
            }
            ShortsFeedStatus::Failed if !session.can_next() => {
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(status_rect)
                        .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
                    |ui| {
                        if ui
                            .small_button("Retry")
                            .on_hover_text("Couldn't load more Shorts — click to retry")
                            .clicked()
                        {
                            acts.push(UiAction::RetryShortsFeed);
                        }
                    },
                );
            }
            ShortsFeedStatus::Exhausted if !session.can_next() => {
                ui.painter().text(
                    status_rect.center(),
                    Align2::CENTER_CENTER,
                    "End of feed",
                    FontId::proportional(11.0),
                    ui.visuals().weak_text_color(),
                );
            }
            _ => {}
        }
    }

    // Dismissible comments drawer (inline on wide windows, overlay on narrow).
    if session.comments_open || drawer_t > 0.0 {
        let mut draw = |ui: &mut Ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(avail_rect));
            ui.multiply_opacity(drawer_t);
            if session.comments_open {
                draw_comments_drawer(ui, drawer, props, comment_heights, thumbs, acts);
            } else {
                // No input or pagination from the closing drawer.
                ui.disable();
                draw_comments_drawer(ui, drawer, props, comment_heights, thumbs, &mut Vec::new());
            }
        };
        if layout.overlay_drawer {
            egui::Area::new(egui::Id::unique("shorts-comments-overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(drawer.min)
                .constrain(false)
                .fade_in(false)
                .interactable(session.comments_open)
                .show(ui.ctx(), draw);
        } else {
            let mut d_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(drawer)
                    .layout(Layout::top_down(Align::Min)),
            );
            draw(&mut d_ui);
        }
    }

    draw_shorts_popover(ui.ctx(), base_player_rect, props, session.local_loop, acts);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_short(id: &str) -> VideoCard {
        VideoCard {
            id: id.to_owned(),
            title: format!("Short {id}"),
            channel: "Field Notes".to_owned(),
            is_short: true,
            ..Default::default()
        }
    }

    #[test]
    fn slide_uses_symmetric_260ms_smoothstep() {
        let slide = ShortsSlideAnim {
            direction: 1,
            outgoing: ShortsSnapshot::from_card(&sample_short("vidAAAAAAAA")),
            started: Instant::now(),
            duration_secs: SHORTS_SLIDE_SECS,
        };
        assert_eq!(slide.progress_at(0.0), (0., 0.));
        assert_eq!(slide.progress_at(0.065), (0.25, 0.15625));
        assert_eq!(slide.progress_at(0.130), (0.5, 0.5));
        assert_eq!(slide.progress_at(0.260), (1., 1.));
    }

    #[test]
    fn comments_share_stage_progress_across_resize_and_overlay_breakpoint() {
        for width in [750., 950., 1440.] {
            let avail = Rect::from_min_size(pos2(12., 24.), vec2(width, 930.));
            let (a, sa, da) = comments_layout(avail, true, 0.);
            let (b, sb, db) = comments_layout(avail, true, 1.);
            let (mid, sm, dm) = comments_layout(avail, true, 0.5);
            assert_eq!(
                a.player_size,
                compute_shorts_layout(avail.size(), false, true).player_size
            );
            assert_eq!(b, compute_shorts_layout(avail.size(), true, true));
            assert_eq!(sa, avail);
            assert_eq!(da.left(), avail.right());
            assert!((dm.left() - (da.left() + db.left()) * 0.5).abs() < 0.001);
            assert!((sm.right() - (sa.right() + sb.right()) * 0.5).abs() < 0.001);
            assert!((mid.player_size.x / mid.player_size.y - 9. / 16.).abs() < 0.0001);
            assert_eq!(sa == sb, width < 920.);
        }
    }

    #[test]
    fn slide_offsets_move_together_across_full_player_height_plus_16() {
        let now = Instant::now();
        let next = ShortsSlideAnim {
            direction: 1,
            outgoing: ShortsSnapshot::from_card(&sample_short("vidAAAAAAAA")),
            started: now,
            duration_secs: SHORTS_SLIDE_SECS,
        };
        let player_h = 640.0;
        let travel = player_h + SHORTS_SLIDE_GAP;
        assert_eq!(next.offsets(0.0, player_h), (0.0, travel));
        assert_eq!(next.offsets(1.0, player_h), (-travel, 0.0));
        let (oy, iy) = next.offsets(0.5, player_h);
        assert!((iy - oy - travel).abs() < 0.01);

        let prev = ShortsSlideAnim {
            direction: -1,
            ..next
        };
        assert_eq!(prev.offsets(0.0, player_h), (0.0, -travel));
        assert_eq!(prev.offsets(1.0, player_h), (travel, 0.0));
    }

    #[test]
    fn context_dedupes_filters_non_shorts_and_preserves_order() {
        let mut s = ShortsSession::default();
        let normal = VideoCard {
            id: "vidNORMAL01".into(),
            is_short: false,
            ..Default::default()
        };
        s.load_context(
            vec![
                sample_short("vidSHORT001"),
                normal,
                sample_short("vidSHORT002"),
                sample_short("vidSHORT001"),
                sample_short("vidSHORT003"),
            ],
            "vidSHORT002",
        );
        assert_eq!(s.context.len(), 3);
        assert_eq!(s.index, 1);
        assert!(s.can_prev());
        assert!(s.can_next());
        assert_eq!(s.context[0].id, "vidSHORT001");
        assert_eq!(s.context[2].id, "vidSHORT003");
    }

    #[test]
    fn rapid_navigation_guard_and_reduced_motion() {
        let mut s = ShortsSession::default();
        s.load_context(
            vec![
                sample_short("vidSHORT001"),
                sample_short("vidSHORT002"),
                sample_short("vidSHORT003"),
            ],
            "vidSHORT001",
        );
        let t0 = Instant::now();
        let snap = ShortsSnapshot::from_card(&sample_short("vidSHORT001"));
        assert_eq!(
            s.step(1, snap.clone(), false, t0).as_deref(),
            Some("vidSHORT002")
        );
        assert!(s.slide.is_some());
        // Within 420 ms guard: rejected!
        assert!(
            s.step(
                1,
                snap.clone(),
                false,
                t0 + std::time::Duration::from_millis(200)
            )
            .is_none()
        );
        assert_eq!(s.index, 1);
        // After 420 ms guard + reduced motion: instant (no slide anim).
        let t1 = t0 + std::time::Duration::from_millis(450);
        assert_eq!(s.step(1, snap, true, t1).as_deref(), Some("vidSHORT003"));
        assert!(s.slide.is_none());
        assert!(!s.can_next());
    }

    #[test]
    fn wheel_accumulates_64px_threshold_and_respects_guard() {
        let mut s = ShortsSession::default();
        let t0 = Instant::now();
        assert_eq!(s.feed_wheel(-30.0, 1.0, t0), None);
        assert_eq!(s.feed_wheel(-34.0, 1.05, t0), Some(1));
        // Reversing direction clears stale delta.
        assert_eq!(s.feed_wheel(-40.0, 2.0, t0), None);
        assert_eq!(s.feed_wheel(40.0, 2.05, t0), None);
        assert_eq!(s.feed_wheel(24.0, 2.1, t0), Some(-1));
        // Guard suppresses wheel input.
        s.nav_guard_until = Some(t0 + std::time::Duration::from_millis(420));
        assert_eq!(s.feed_wheel(-120.0, 2.2, t0), None);
    }

    #[test]
    fn layout_keeps_9_16_and_moves_metadata_left_when_maximized() {
        let tall = compute_shorts_layout(vec2(1400.0, 1100.0), false, false);
        assert_eq!(tall.left_meta_w, 0.0);
        assert!((tall.player_size.y - 1100.0).abs() < 1.0);
        assert!((tall.player_size.x / tall.player_size.y - 9.0 / 16.0).abs() < 0.01);

        let max_layout = compute_shorts_layout(vec2(1730.0, 960.0), false, true);
        assert!(max_layout.left_meta_w >= SHORTS_LEFT_META_MIN_W);
        assert!(max_layout.left_meta_w <= SHORTS_LEFT_META_MAX_W);
        assert!((max_layout.player_size.y - 960.0).abs() < 1.0);
        assert!((max_layout.player_size.x / max_layout.player_size.y - 9.0 / 16.0).abs() < 0.01);

        let narrow = compute_shorts_layout(vec2(720.0, 900.0), true, false);
        assert!(narrow.overlay_drawer);
        assert_eq!(narrow.left_meta_w, 0.0);
        assert!((narrow.player_size.x / narrow.player_size.y - 9.0 / 16.0).abs() < 0.01);
    }

    #[test]
    fn cover_uv_crops_landscape_and_4_3_thumbs_to_9_16() {
        let target = vec2(360.0, 640.0);
        let uv_16_9 = cover_uv(vec2(1280.0, 720.0), target);
        assert_eq!(uv_16_9.min.y, 0.0);
        assert_eq!(uv_16_9.max.y, 1.0);
        let cropped_ratio = (uv_16_9.width() * 1280.0) / (uv_16_9.height() * 720.0);
        assert!(
            (cropped_ratio - 9.0 / 16.0).abs() < 0.005,
            "expected 9:16 crop, got {cropped_ratio}"
        );

        let uv_4_3 = cover_uv(vec2(480.0, 360.0), target);
        assert!(uv_4_3.min.x > 0.25 && uv_4_3.max.x < 0.75);
        assert_eq!(uv_4_3.min.y, 0.0);
        assert_eq!(uv_4_3.max.y, 1.0);

        let uv_portrait = cover_uv(vec2(1080.0, 1920.0), target);
        assert!((uv_portrait.width() - 1.0).abs() < 0.001);
        assert!((uv_portrait.height() - 1.0).abs() < 0.001);
    }

    #[test]
    fn fit_shorts_size_avoids_16_9_fallback_during_buffering() {
        let box_sz = vec2(360.0, 640.0);
        // Zero status and no retained frame -> portrait 9:16, NOT 16:9.
        let fallback = fit_shorts_size(box_sz, 0, 0, None);
        assert!((fallback.x - 360.0).abs() < 0.5 && (fallback.y - 640.0).abs() < 0.5);
        // Zero status with retained portrait dimensions -> keeps retained portrait ratio.
        let retained = fit_shorts_size(box_sz, 0, 0, Some((1080, 1920)));
        assert!((retained.x - 360.0).abs() < 0.5 && (retained.y - 640.0).abs() < 0.5);
        // Actual decoded landscape dimensions take precedence once known.
        let landscape = fit_shorts_size(box_sz, 1920, 1080, Some((1080, 1920)));
        assert!((landscape.x / landscape.y - 16.0 / 9.0).abs() < 0.01);
    }

    #[test]
    fn subscribe_button_uses_white_fill_and_dark_text() {
        let (fill, fg, _stroke) = subscribe_button_colors(false, true, true);
        assert_eq!(fill, Color32::WHITE);
        assert_eq!(fg, Color32::from_rgb(0x0F, 0x0F, 0x0F));

        let (fill_light, fg_light, stroke_light) = subscribe_button_colors(false, false, false);
        assert_eq!(fill_light, Color32::WHITE);
        assert_eq!(fg_light, Color32::from_rgb(0x0F, 0x0F, 0x0F));
        assert!(stroke_light.width > 0.0);

        let (sub_fill, sub_fg, _) = subscribe_button_colors(true, true, true);
        assert_ne!(sub_fill, Color32::WHITE);
        assert_eq!(sub_fg, Color32::WHITE);
    }

    #[test]
    fn mouse_wheel_line_unit_steps_shorts_in_one_notch() {
        let mut s = ShortsSession::default();
        let t0 = Instant::now();
        let dy_next = wheel_event_dy(egui::MouseWheelUnit::Line, -1.0);
        assert_eq!(s.feed_wheel(dy_next, 1.0, t0), Some(1));
        let dy_prev = wheel_event_dy(egui::MouseWheelUnit::Line, 1.0);
        assert_eq!(s.feed_wheel(dy_prev, 1.3, t0), Some(-1));
        let dy_page = wheel_event_dy(egui::MouseWheelUnit::Page, -1.0);
        assert_eq!(s.feed_wheel(dy_page, 1.6, t0), Some(1));
    }

    #[test]
    fn vertical_swipe_triggers_once_and_ignores_horizontal_drag() {
        let mut s = ShortsSession::default();
        let t0 = Instant::now();
        // Horizontal drag must not trigger next/prev.
        assert_eq!(s.feed_swipe_delta(90.0, 20.0, t0), None);
        s.reset_swipe();
        // Small vertical drag below threshold must not trigger.
        assert_eq!(s.feed_swipe_delta(0.0, -30.0, t0), None);
        // Crossing threshold triggers next (+1) once until reset.
        assert_eq!(s.feed_swipe_delta(0.0, -30.0, t0), Some(1));
        assert_eq!(s.feed_swipe_delta(0.0, -40.0, t0), None);
        s.reset_swipe();
        // Downward swipe triggers previous (-1).
        assert_eq!(s.feed_swipe_delta(4.0, 60.0, t0), Some(-1));
    }

    #[test]
    fn shorts_quality_popover_emits_select_quality_and_no_bottom_scrim() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut session = ShortsSession::default();
        session.load_context(vec![sample_short("vidSHORT001")], "vidSHORT001");
        let status = PlaybackStatus::default();
        let flags = VideoLibraryFlags::default();
        let watched = HashSet::new();
        let expanded = HashSet::new();
        let mut video_size_px = [0, 0];
        let mut comment_heights = Vec::new();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let variants = [(1920u64, vec![60u64, 30u64]), (1280u64, vec![30u64])];
        let mut acts = Vec::new();

        open_shorts_pop(&ctx, ShortsPop::Quality, 10.0);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            time: Some(10.2),
            ..Default::default()
        };
        let mut props = ShortsPageProps {
            active_video_id: "vidSHORT001",
            tex_id: None,
            retained_size: None,
            watch: None,
            loading_watch: true,
            status: &status,
            phase: PlaybackPhase::Loading,
            quality: QualityMode::Auto,
            variants: &variants,
            has_hls: true,
            maximized: true,
            video_size_px: &mut video_size_px,
            library_flags: &flags,
            playlists: &[],
            watched_ids: &watched,
            signed_in: false,
            account_liked: None,
            account_subscribed: None,
            account_playlists: None,
            ryd_enabled: false,
            ryd_votes: None,
            comments: &[],
            expanded_comments: &expanded,
            loading_comments: false,
            has_more_comments: false,
            replies: None,
            reduced_motion: true,
            feed_status: None,
        };
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            shorts_page(
                ui,
                &mut session,
                &mut props,
                &mut comment_heights,
                &mut thumbs,
                &mut acts,
            );
        });
        out.textures_delta.clear();
        // Second frame lets egui's foreground Area + ScrollArea settle measured bounds.
        let raw2 = egui::RawInput {
            time: Some(10.25),
            ..raw
        };
        let mut out = ctx.run_ui(raw2, |ui| {
            shorts_page(
                ui,
                &mut session,
                &mut props,
                &mut comment_heights,
                &mut thumbs,
                &mut acts,
            );
        });
        out.textures_delta.clear();
        // Verify no dark translucent bottom scrim band (alpha 1..=200 pure black rect) was painted.
        let has_scrim = out.shapes.iter().any(|cs| match &cs.shape {
            egui::Shape::Rect(rs) => {
                rs.fill.r() == 0
                    && rs.fill.g() == 0
                    && rs.fill.b() == 0
                    && rs.fill.a() > 10
                    && rs.fill.a() < 200
                    && rs.rect.width() > 200.0
                    && rs.rect.height() < 60.0
            }
            _ => false,
        });
        assert!(!has_scrim, "unexpected bottom black translucent scrim band");
        fn collect_texts(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(ts) => {
                    out.push((ts.galley.job.text.clone(), ts.visual_bounding_rect()));
                }
                egui::Shape::Vec(items) => {
                    for item in items {
                        collect_texts(item, out);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for cs in &out.shapes {
            collect_texts(&cs.shape, &mut texts);
        }
        let btn_labels: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
        assert!(
            btn_labels.contains(&"Auto"),
            "missing Auto in {btn_labels:?}"
        );
        assert!(
            btn_labels.contains(&"1920p60"),
            "missing 1920p60 in {btn_labels:?}"
        );
        assert!(
            btn_labels.contains(&"1280p"),
            "missing 1280p in {btn_labels:?}"
        );
        assert!(btn_labels.contains(&"HLS"), "missing HLS in {btn_labels:?}");
        // Click `1920p60` and verify `UiAction::SelectQuality` is emitted.
        let target_pos = texts
            .iter()
            .find(|(t, _)| t == "1920p60")
            .unwrap()
            .1
            .center();
        for (pressed, t) in [(true, 10.3), (false, 10.35)] {
            let click_raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
                time: Some(t),
                events: vec![
                    egui::Event::PointerMoved(target_pos),
                    egui::Event::PointerButton {
                        pos: target_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            };
            let mut click_out = ctx.run_ui(click_raw, |ui| {
                shorts_page(
                    ui,
                    &mut session,
                    &mut props,
                    &mut comment_heights,
                    &mut thumbs,
                    &mut acts,
                );
            });
            click_out.textures_delta.clear();
        }
        assert!(
            acts.iter().any(|a| matches!(
                a,
                UiAction::SelectQuality(QualityMode::Manual {
                    height: 1920,
                    fps: Some(60)
                })
            )),
            "expected SelectQuality(1920p60) in {acts:?}"
        );
        close_shorts_popup(&ctx);
    }

    #[test]
    fn shorts_thumb_candidates_upgrade_low_res_and_preserve_native_poster() {
        let upgraded = shorts_thumb_candidates(
            "vidSHORT001",
            "https://i.ytimg.com/vi/vidSHORT001/hqdefault.jpg",
        );
        assert_eq!(
            upgraded[0],
            "https://i.ytimg.com/vi/vidSHORT001/oardefault.jpg"
        );
        assert_eq!(
            upgraded[1],
            "https://i.ytimg.com/vi/vidSHORT001/maxresdefault.jpg"
        );
        assert!(upgraded.iter().any(|u| u.ends_with("/hqdefault.jpg")));

        let native = "https://i.ytimg.com/vi/vidSHORT001/oar2.jpg?sqp=abc";
        let preserved = shorts_thumb_candidates("vidSHORT001", native);
        assert_eq!(preserved[0], native);
        assert_eq!(extract_yt_thumb_id(native), "vidSHORT001");
    }

    #[test]
    fn shorts_feed_state_view_renders_loading_empty_and_retry_action() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            time: Some(1.0),
            ..Default::default()
        };

        let mut acts = Vec::new();
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            shorts_feed_state_view(ui, false, true, false, &mut acts);
        });
        out.textures_delta.clear();
        assert!(acts.is_empty());

        let mut out_empty = ctx.run_ui(raw.clone(), |ui| {
            shorts_feed_state_view(ui, false, false, false, &mut acts);
        });
        out_empty.textures_delta.clear();
        let has_empty = out_empty.shapes.iter().any(|cs| match &cs.shape {
            egui::Shape::Text(t) => t.galley.job.text.contains("No Shorts"),
            _ => false,
        });
        assert!(has_empty, "empty settled state must render honest message");

        let mut out_fail = ctx.run_ui(raw.clone(), |ui| {
            shorts_feed_state_view(ui, false, false, true, &mut acts);
        });
        let retry_pos = out_fail
            .platform_output
            .accesskit_update
            .as_ref()
            .and_then(|u| {
                u.nodes.iter().find_map(|(_, n)| {
                    if n.label() != Some("Retry") {
                        return None;
                    }
                    let b = n.bounds()?;
                    Some(pos2(
                        ((b.x0 + b.x1) * 0.5) as f32,
                        ((b.y0 + b.y1) * 0.5) as f32,
                    ))
                })
            })
            .expect("Retry button missing on failed Shorts feed state");
        out_fail.textures_delta.clear();

        let click_raw = egui::RawInput {
            screen_rect: raw.screen_rect,
            time: Some(1.05),
            events: vec![
                egui::Event::PointerMoved(retry_pos),
                egui::Event::PointerButton {
                    pos: retry_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let _ = ctx.run_ui(click_raw, |ui| {
            shorts_feed_state_view(ui, false, false, true, &mut acts);
        });
        let release_raw = egui::RawInput {
            screen_rect: raw.screen_rect,
            time: Some(1.1),
            events: vec![egui::Event::PointerButton {
                pos: retry_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run_ui(release_raw, |ui| {
            shorts_feed_state_view(ui, false, false, true, &mut acts);
        });
        assert_eq!(acts, vec![UiAction::RetryShortsFeed]);
    }
}
