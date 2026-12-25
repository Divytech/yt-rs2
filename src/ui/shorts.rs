//! FP4.5D.9 — Immersive native Shorts player.
//! Single-engine portrait viewer (`9:16`, `r=16`, `8 px` vertical margins),
//! synchronized full-card vertical slide animation (`300 ms`,
//! `cubic-bezier(0.22, 1, 0.36, 1)`), circular action dock, stationary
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
use crate::thumbs::ThumbCache;

use super::controls::{RepliesView, comments_section};
use super::design;
use super::helpers::{UiAction, fit_aspect, fmt_time};
use super::pages::{watch_pop_divider, watch_pop_item, watch_pop_section};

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
pub const SHORTS_SLIDE_SECS: f32 = 0.300;
pub const SHORTS_NAV_GUARD_SECS: f32 = 0.420;
pub const SHORTS_HOVER_SECS: f32 = 0.140;
pub const SHORTS_OVERLAY_SECS: f32 = 0.160;
pub const SHORTS_MENU_SECS: f32 = 0.150;
pub const SHORTS_WHEEL_THRESHOLD: f32 = 64.0;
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
    /// Raw progress `[0.0, 1.0]` and eased progress using
    /// `cubic-bezier(0.22, 1.0, 0.36, 1.0)`.
    pub fn progress_at(&self, elapsed_secs: f32) -> (f32, f32) {
        if self.duration_secs <= 0.0 {
            return (1.0, 1.0);
        }
        let raw = (elapsed_secs / self.duration_secs).clamp(0.0, 1.0);
        let eased = cubic_bezier_ease(raw, 0.22, 1.0, 0.36, 1.0);
        (raw, eased)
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
    pub comments_open: bool,
    pub desc_expanded: bool,
    pub slide: Option<ShortsSlideAnim>,
    pub nav_guard_until: Option<Instant>,
    pub wheel_accum: f32,
    pub last_wheel_time: f64,
}

impl Default for ShortsSession {
    fn default() -> Self {
        Self {
            context: Vec::new(),
            index: 0,
            local_loop: true,
            comments_open: false,
            desc_expanded: false,
            slide: None,
            nav_guard_until: None,
            wheel_accum: 0.0,
            last_wheel_time: 0.0,
        }
    }
}

impl ShortsSession {
    /// Load a deduplicated ordered Shorts list and position the cursor at `active_id`.
    /// When `cards` is empty or omits `active_id`, falls back to a single-item context.
    pub fn load_context(&mut self, cards: Vec<VideoCard>, active_id: &str) {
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

/// Evaluate CSS `cubic-bezier(x1, y1, x2, y2)` at `x ∈ [0, 1]` using Newton-Raphson.
pub fn cubic_bezier_ease(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let sample = |t: f32, a: f32, b: f32| -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let deriv = |t: f32, a: f32, b: f32| -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * a + 6.0 * u * t * (b - a) + 3.0 * t * t * (1.0 - b)
    };
    let mut t = x;
    for _ in 0..8 {
        let err = sample(t, x1, x2) - x;
        if err.abs() < 1e-5 {
            break;
        }
        let d = deriv(t, x1, x2);
        if d.abs() < 1e-6 {
            break;
        }
        t = (t - err / d).clamp(0.0, 1.0);
    }
    sample(t, y1, y2).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShortsPop {
    Share,
    Save,
    More,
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
    pub watch: Option<&'a WatchLoad>,
    pub loading_watch: bool,
    pub status: &'a PlaybackStatus,
    pub phase: PlaybackPhase,
    pub video_size_px: &'a mut [i32; 2],
    pub library_flags: &'a VideoLibraryFlags,
    pub playlists: &'a [CollectionSummary],
    pub watched_ids: &'a HashSet<String>,
    pub signed_in: bool,
    pub account_liked: Option<bool>,
    pub ryd_enabled: bool,
    pub ryd_votes: Option<&'a RydVotes>,
    pub comments: &'a [Comment],
    pub expanded_comments: &'a HashSet<String>,
    pub loading_comments: bool,
    pub has_more_comments: bool,
    pub replies: Option<RepliesView<'a>>,
    pub reduced_motion: bool,
}

/// Compute `(player_size, drawer_width, is_overlay_drawer)` dynamically from
/// the available content rect — NO fixed max player height restriction.
pub fn compute_shorts_layout(avail: Vec2, comments_open: bool) -> (Vec2, f32, bool) {
    let arrow_reserve = SHORTS_NAV_ARROW_SIZE + 18.0;
    let dock_reserve = SHORTS_DOCK_GAP + SHORTS_DOCK_W;
    let overlay_drawer = comments_open && avail.x < 920.0;
    let inline_drawer_w = if comments_open && !overlay_drawer {
        (avail.x * 0.29).clamp(290.0, 360.0) + 14.0
    } else {
        0.0
    };
    let max_h = avail.y.max(120.0);
    let max_w = (avail.x - dock_reserve - arrow_reserve - inline_drawer_w - 8.0).max(120.0);
    let player_h = max_h.min(max_w * (16.0 / 9.0));
    let player_w = player_h * (9.0 / 16.0);
    let drawer_w = if comments_open {
        (inline_drawer_w - 14.0)
            .max(290.0)
            .min((avail.x - 24.0).max(240.0))
    } else {
        0.0
    };
    (vec2(player_w, player_h), drawer_w, overlay_drawer)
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

#[allow(clippy::too_many_arguments)]
fn paint_bottom_scrim(p: &egui::Painter, player_rect: Rect, scrim_h: f32) {
    let steps = 8usize;
    let start_y = (player_rect.max.y - scrim_h).max(player_rect.min.y);
    let h_step = (player_rect.max.y - start_y) / steps as f32;
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let alpha = (t1 * t1 * 188.0).round() as u8;
        let band = Rect::from_min_max(
            pos2(player_rect.min.x, start_y + i as f32 * h_step),
            pos2(player_rect.max.x, start_y + (i + 1) as f32 * h_step + 0.5),
        );
        let cr = if i + 1 == steps {
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: SHORTS_PLAYER_RADIUS as u8,
                se: SHORTS_PLAYER_RADIUS as u8,
            }
        } else {
            CornerRadius::ZERO
        };
        if t0 >= 0.0 {
            p.rect_filled(band, cr, Color32::from_rgba_unmultiplied(0, 0, 0, alpha));
        }
    }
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
    thumbs: &mut ThumbCache,
) {
    ui.painter().rect_filled(
        player_rect,
        CornerRadius::same(SHORTS_PLAYER_RADIUS as u8),
        Color32::from_rgb(0x08, 0x08, 0x09),
    );
    if !snap.thumb_url.is_empty() {
        thumbs.paint(ui, player_rect, &snap.thumb_url, SHORTS_PLAYER_RADIUS);
    }
    paint_bottom_scrim(ui.painter(), player_rect, 190.0);
    let info_left = player_rect.min.x + SHORTS_BOTTOM_INFO_PAD;
    let info_w = (player_rect.width() - SHORTS_BOTTOM_INFO_PAD * 2.0).max(80.0);
    let mut y = player_rect.max.y - SHORTS_BOTTOM_INFO_PAD - 10.0;
    if !snap.views.is_empty() {
        let g = ui.painter().layout(
            snap.views.clone(),
            FontId::proportional(11.5),
            Color32::from_rgba_unmultiplied(230, 232, 238, 235),
            info_w,
        );
        y -= g.size().y;
        ui.painter().galley(pos2(info_left, y), g, Color32::WHITE);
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
        ui.painter()
            .with_clip_rect(Rect::from_min_size(
                pos2(info_left, y),
                vec2(info_w, title_h),
            ))
            .galley(pos2(info_left, y), g, Color32::WHITE);
        y -= 10.0;
    }
    let av_rect = Rect::from_min_size(
        pos2(info_left, y - SHORTS_AVATAR_SIZE),
        vec2(SHORTS_AVATAR_SIZE, SHORTS_AVATAR_SIZE),
    );
    paint_avatar_circle(ui, av_rect, &snap.channel_avatar, &snap.channel, thumbs);
    if !snap.channel.is_empty() {
        ui.painter().text(
            pos2(av_rect.max.x + 10.0, av_rect.center().y),
            Align2::LEFT_CENTER,
            &snap.channel,
            FontId::proportional(13.5),
            Color32::WHITE,
        );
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
    let mut close = false;
    let resp = egui::Area::new(egui::Id::unique("shorts-popover-area"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            ui.multiply_opacity(fade);
            egui::Frame::NONE
                .fill(design::shell_popup_bg())
                .stroke(Stroke::new(1.0, design::MENU_BORDER))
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
                            if props.signed_in && is_video_id(vid) {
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
                            }
                        }
                        ShortsPop::More => {
                            watch_pop_section(ui, "PLAYBACK");
                            if watch_pop_item(ui, "Loop this Short", local_loop) {
                                acts.push(UiAction::ShortsToggleLoop);
                                close = true;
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
    let (player_size, drawer_w, overlay_drawer) =
        compute_shorts_layout(avail_rect.size(), session.comments_open);
    let stage_w = if session.comments_open && !overlay_drawer {
        (avail_rect.width() - drawer_w - 14.0).max(player_size.x + SHORTS_DOCK_GAP + SHORTS_DOCK_W)
    } else {
        avail_rect.width()
    };
    let stage_rect = Rect::from_min_size(avail_rect.min, vec2(stage_w, avail_rect.height()));
    let group_w = player_size.x + SHORTS_DOCK_GAP + SHORTS_DOCK_W;
    let arrow_reserve = SHORTS_NAV_ARROW_SIZE + 18.0;
    let group_left = (stage_rect.min.x
        + ((stage_rect.width() - arrow_reserve - group_w) * 0.5).max(0.0))
    .min((stage_rect.max.x - arrow_reserve - group_w).max(stage_rect.min.x));
    let player_top = stage_rect.min.y + ((stage_rect.height() - player_size.y) * 0.5).max(0.0);
    let base_player_rect = Rect::from_min_size(pos2(group_left, player_top), player_size);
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
    let in_drawer = session.comments_open
        && ptr_pos.is_some_and(|p| {
            let dr = if overlay_drawer {
                Rect::from_min_max(
                    pos2(avail_rect.max.x - drawer_w, avail_rect.min.y),
                    avail_rect.max,
                )
            } else {
                Rect::from_min_size(
                    pos2(stage_rect.max.x + 14.0, avail_rect.min.y),
                    vec2(drawer_w, avail_rect.height()),
                )
            };
            dr.contains(p)
        });
    if !pop_open && !in_drawer && ptr_pos.is_some_and(|p| stage_rect.contains(p)) {
        let dy = ui.input(|i| {
            i.events.iter().fold(0.0f32, |acc, ev| {
                if let egui::Event::MouseWheel { delta, .. } = ev {
                    acc + delta.y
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
            (oy, iy, Some(anim.outgoing.clone()))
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
        paint_outgoing_card(&mut slide_ui, out_player, out_dock, &out_snap, thumbs);
    }

    let player_rect = base_player_rect.translate(vec2(0.0, incoming_y));
    let dock_rect = base_dock_rect.translate(vec2(0.0, incoming_y));

    // Rounded portrait player surface (`#080809`, r=16).
    slide_ui.painter().rect_filled(
        player_rect,
        CornerRadius::same(SHORTS_PLAYER_RADIUS as u8),
        Color32::from_rgb(0x08, 0x08, 0x09),
    );
    let fallback_card = session.current_card();
    let thumb_url = fallback_card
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
        if !thumb_url.is_empty() {
            thumbs.paint(&mut slide_ui, player_rect, &thumb_url, SHORTS_PLAYER_RADIUS);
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
        let draw_size = fit_aspect(player_rect.size(), props.status.width, props.status.height);
        let ppp = ui.ctx().pixels_per_point();
        let target_px = [
            (draw_size.x * ppp).round() as i32,
            (draw_size.y * ppp).round() as i32,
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
            (player_rect.width() * ppp).round() as i32,
            (player_rect.height() * ppp).round() as i32,
        ];
        if target_px[0] > 0 && target_px[1] > 0 {
            *props.video_size_px = target_px;
        }
        if !thumb_url.is_empty() {
            thumbs.paint(&mut slide_ui, player_rect, &thumb_url, SHORTS_PLAYER_RADIUS);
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

    // Click player surface to play/pause.
    if !is_sliding {
        let click_resp = slide_ui.interact(
            player_rect,
            slide_ui.make_persistent_id("shorts-video-surface"),
            Sense::click(),
        );
        if click_resp.clicked() {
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
        if more_resp.clicked() {
            toggle_shorts_pop(ui.ctx(), ShortsPop::More, now_time);
        }
    }

    // Bottom scrim + channel avatar/name + Subscribe + title/description (`16 px` bottom pad).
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

    let scrim_h = if session.desc_expanded {
        (player_rect.height() * 0.56).max(220.0)
    } else {
        196.0
    };
    paint_bottom_scrim(slide_ui.painter(), player_rect, scrim_h);

    let info_rect = Rect::from_min_max(
        pos2(
            player_rect.min.x + SHORTS_BOTTOM_INFO_PAD,
            (player_rect.max.y - scrim_h + 24.0).max(player_rect.min.y + 60.0),
        ),
        pos2(
            player_rect.max.x - SHORTS_BOTTOM_INFO_PAD,
            player_rect.max.y - SHORTS_BOTTOM_INFO_PAD,
        ),
    );
    let mut desc_expanded = session.desc_expanded;
    slide_ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(info_rect)
            .layout(Layout::bottom_up(Align::Min)),
        |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            // Subtle time readout when hovered/paused (never a counter between arrows).
            if ov_t > 0.25 && props.status.duration > 0.0 {
                ui.label(
                    RichText::new(format!(
                        "{} / {}",
                        fmt_time(props.status.time_pos),
                        fmt_time(props.status.duration)
                    ))
                    .size(11.0)
                    .color(Color32::from_rgba_unmultiplied(
                        230,
                        232,
                        238,
                        (220.0 * ov_t) as u8,
                    )),
                );
            }
            if desc_expanded && !description.is_empty() {
                ScrollArea::vertical()
                    .id_salt("shorts-desc-scroll")
                    .max_height((info_rect.height() * 0.42).clamp(60.0, 140.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(description)
                                .size(12.0)
                                .color(Color32::from_rgba_unmultiplied(240, 241, 244, 240)),
                        );
                    });
            }
            if !views.is_empty() || !description.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if !views.is_empty() {
                        ui.label(
                            RichText::new(views)
                                .size(11.5)
                                .color(Color32::from_rgba_unmultiplied(226, 228, 234, 235)),
                        );
                    }
                    if !description.is_empty() {
                        let toggle = ui.add(
                            egui::Button::new(
                                RichText::new(if desc_expanded { "Less" } else { "More" })
                                    .size(11.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .frame(false),
                        );
                        if toggle.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if toggle.clicked() && !is_sliding {
                            desc_expanded = !desc_expanded;
                        }
                    }
                });
            }
            if !title.is_empty() {
                let mut job = egui::text::LayoutJob::single_section(
                    title.to_owned(),
                    egui::TextFormat {
                        font_id: FontId::proportional(15.0),
                        color: Color32::WHITE,
                        line_height: Some(20.0),
                        ..Default::default()
                    },
                );
                job.wrap = egui::text::TextWrapping {
                    max_width: info_rect.width().max(60.0),
                    max_rows: if desc_expanded { 4 } else { 2 },
                    break_anywhere: false,
                    overflow_character: Some('…'),
                };
                ui.add(egui::Label::new(job).selectable(false));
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
                                .size(13.5)
                                .strong()
                                .color(Color32::WHITE),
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
                        let subbed = props.library_flags.subscribed_channel;
                        let sub_label = if subbed { "Subscribed" } else { "Subscribe" };
                        let sub_fill = if subbed {
                            Color32::from_rgba_unmultiplied(60, 43, 51, 224)
                        } else {
                            Color32::from_rgba_unmultiplied(24, 24, 27, 220)
                        };
                        let sub_stroke = if subbed {
                            Color32::from_rgb(0xBF, 0x50, 0x6C)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 88)
                        };
                        let sub_btn = egui::Button::new(
                            RichText::new(sub_label)
                                .size(11.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(sub_fill)
                        .stroke(Stroke::new(1.0, sub_stroke))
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

    // Dismissible comments drawer (inline on wide windows, overlay on narrow).
    if session.comments_open {
        if overlay_drawer {
            let dr = Rect::from_min_max(
                pos2(avail_rect.max.x - drawer_w, avail_rect.min.y),
                avail_rect.max,
            );
            egui::Area::new(egui::Id::unique("shorts-comments-overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(dr.min)
                .show(ui.ctx(), |ui| {
                    draw_comments_drawer(ui, dr, props, comment_heights, thumbs, acts);
                });
        } else {
            let dr = Rect::from_min_size(
                pos2(stage_rect.max.x + 14.0, avail_rect.min.y),
                vec2(drawer_w, avail_rect.height()),
            );
            let mut d_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(dr)
                    .layout(Layout::top_down(Align::Min)),
            );
            draw_comments_drawer(&mut d_ui, dr, props, comment_heights, thumbs, acts);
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
    fn cubic_bezier_matches_endpoints_and_ease_out() {
        assert_eq!(cubic_bezier_ease(0.0, 0.22, 1.0, 0.36, 1.0), 0.0);
        assert_eq!(cubic_bezier_ease(1.0, 0.22, 1.0, 0.36, 1.0), 1.0);
        let mid = cubic_bezier_ease(0.5, 0.22, 1.0, 0.36, 1.0);
        assert!(
            mid > 0.75 && mid < 0.99,
            "expected fast ease-out at t=0.5, got {mid}"
        );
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
    fn layout_keeps_9_16_without_fixed_max_height_cap() {
        let (tall, _, _) = compute_shorts_layout(vec2(1400.0, 1100.0), false);
        assert!((tall.y - 1100.0).abs() < 1.0);
        assert!((tall.x / tall.y - 9.0 / 16.0).abs() < 0.01);

        let (narrow, _, overlay) = compute_shorts_layout(vec2(720.0, 900.0), true);
        assert!(overlay);
        assert!((narrow.x / narrow.y - 9.0 / 16.0).abs() < 0.01);
    }
}
