//! FP4.5D.11A.2A — Clean mixed-content Home feed.
//! FP4.5D.11A.2E — Music, Gaming, Live and Podcasts reuse the same renderer
//! with a per-category id salt; other routes and shared card/grid widgets stay
//! unchanged.
//!
//! Renders the authoritative ordered `BrowsePage::entries` stream for Home and
//! those discovery categories using the approved reference layout.

use std::sync::LazyLock;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2,
    vec2,
};

use crate::api::{ChipOption, DiscoveryLink, FeedEntry, RemoteTarget, VideoCard};
use crate::backend::BrowseTab;
use crate::thumbs::ThumbCache;

use super::components::{
    CARD_HOVER_SECS, CONTENT_FADE_SECS, CardViewCtx, card_menu_open_for, card_open_morph_action,
    draw_card_action_menu, draw_duration_badge_styled, draw_search_link_menu, open_card_menu,
    open_search_link_menu, paint_card_avatar, paint_clamped_title, paint_dots_btn,
    paint_hover_quick_actions, search_link_menu_open_for, shimmer_color, shimmer_phase,
};
use super::design;
use super::helpers::UiAction;
use super::pages::square_crop_uv;
use super::shorts;

pub const HOME_MAX_WIDTH: f32 = 1720.0;
pub const HOME_CHIP_HEIGHT: f32 = 36.0;
pub const HOME_CHIP_GAP: f32 = 8.0;
pub const HOME_CHIP_RADIUS: u8 = 9;
pub const HOME_STRIP_MIN_H: f32 = 54.0;
pub const HOME_GRID_GAP_X: f32 = 16.0;
pub const HOME_GRID_GAP_Y: f32 = 28.0;
pub const HOME_STREAM_GAP: f32 = 32.0;
pub const HOME_THUMB_RADIUS: f32 = 11.0;
pub const HOME_CARD_RADIUS: u8 = 12;
pub const HOME_AVATAR_SIZE: f32 = 35.0;
pub const HOME_TITLE_SIZE: f32 = 15.0;
pub const HOME_TITLE_LINE_H: f32 = 21.0;
pub const HOME_META_SIZE: f32 = 13.0;
pub const HOME_AUTO_LOAD_PX: f32 = 420.0;
pub const HOME_SHORTS_ICON_SIZE: f32 = 24.0;
pub const HOME_SHORTS_RED: Color32 = Color32::from_rgb(0xFF, 0x00, 0x33);

const HOME_STACK_TOP_PAD: f32 = 5.0;
pub(super) const HOME_CARD_TEXT_GAP: f32 = 12.0;
const HOME_ARROW_W: f32 = 30.0;
const HOME_ARROW_H: f32 = 32.0;
const HOME_SHORTS_META_H: f32 = 72.0;
pub(super) const HOME_GRID_META_H: f32 = 96.0;

pub struct HomeFeedProps<'a> {
    pub feed_note: Option<&'a str>,
    pub loading: bool,
    pub entries: &'a [FeedEntry],
    pub legacy_cards: &'a [VideoCard],
    pub topic_chips: &'a [ChipOption],
    pub continuation: Option<&'a str>,
    pub in_flight: bool,
    pub pagination_failed: bool,
    /// Signed-out Home Feed Part B2: the personalized guest feed can produce
    /// more content through its own pagination session (genuine upstream
    /// continuation tokens / further eligible seeds and subscribed channels).
    /// Kept separate from `continuation` so no guest marker can ever be
    /// mistaken for a public continuation token.
    pub guest_more: bool,
    /// Signed-out Home Feed Part C: true only when the backend contract
    /// `YtApp::guest_home_empty()` confirms Home is signed out, settled without
    /// errors, and both local watch history and local subscriptions are empty.
    pub guest_empty: bool,
    pub card_ctx: &'a CardViewCtx<'a>,
}

#[derive(Debug)]
pub(crate) enum HomeGridItem<'a> {
    Video(&'a VideoCard),
    Playlist(&'a DiscoveryLink),
    Mix(&'a DiscoveryLink),
    Channel(&'a DiscoveryLink),
}

#[derive(Debug)]
pub(crate) enum HomeBlock<'a> {
    Grid(Vec<HomeGridItem<'a>>),
    ShortsShelf {
        title: &'a str,
        videos: Vec<&'a VideoCard>,
    },
    Shelf {
        title: &'a str,
        blocks: Vec<HomeBlock<'a>>,
    },
}

/// Groups ordered `FeedEntry` items into layout blocks while strictly preserving
/// upstream ordering and explicit shelf boundaries. Consecutive landscape/compatible
/// items share a grid batch; consecutive loose `Short` entries form a Shorts shelf
/// without crossing any intervening content type.
pub(crate) fn group_home_entries(entries: &[FeedEntry]) -> Vec<HomeBlock<'_>> {
    fn flush_grid<'a>(grid: &mut Vec<HomeGridItem<'a>>, out: &mut Vec<HomeBlock<'a>>) {
        if !grid.is_empty() {
            out.push(HomeBlock::Grid(std::mem::take(grid)));
        }
    }
    fn flush_shorts<'a>(shorts: &mut Vec<&'a VideoCard>, out: &mut Vec<HomeBlock<'a>>) {
        if !shorts.is_empty() {
            out.push(HomeBlock::ShortsShelf {
                title: "Shorts",
                videos: std::mem::take(shorts),
            });
        }
    }

    let mut blocks = Vec::new();
    let mut grid: Vec<HomeGridItem<'_>> = Vec::new();
    let mut loose_shorts: Vec<&VideoCard> = Vec::new();

    for entry in entries {
        match entry {
            FeedEntry::Video(c) | FeedEntry::Live(c) => {
                flush_shorts(&mut loose_shorts, &mut blocks);
                grid.push(HomeGridItem::Video(c));
            }
            FeedEntry::Playlist(link) => {
                flush_shorts(&mut loose_shorts, &mut blocks);
                grid.push(HomeGridItem::Playlist(link));
            }
            FeedEntry::Mix(link) => {
                flush_shorts(&mut loose_shorts, &mut blocks);
                grid.push(HomeGridItem::Mix(link));
            }
            FeedEntry::Channel(link) => {
                flush_shorts(&mut loose_shorts, &mut blocks);
                grid.push(HomeGridItem::Channel(link));
            }
            FeedEntry::Short(c) => {
                flush_grid(&mut grid, &mut blocks);
                loose_shorts.push(c);
            }
            FeedEntry::ShortsShelf(shelf) => {
                flush_grid(&mut grid, &mut blocks);
                flush_shorts(&mut loose_shorts, &mut blocks);
                if !shelf.videos.is_empty() {
                    blocks.push(HomeBlock::ShortsShelf {
                        title: shelf.title.as_str(),
                        videos: shelf.videos.iter().collect(),
                    });
                }
            }
            FeedEntry::Shelf(shelf) => {
                flush_grid(&mut grid, &mut blocks);
                flush_shorts(&mut loose_shorts, &mut blocks);
                let inner = group_home_entries(&shelf.entries);
                if !inner.is_empty() {
                    blocks.push(HomeBlock::Shelf {
                        title: shelf.title.as_str(),
                        blocks: inner,
                    });
                }
            }
        }
    }
    flush_grid(&mut grid, &mut blocks);
    flush_shorts(&mut loose_shorts, &mut blocks);
    blocks
}

/// Responsive normal video grid columns and card width measured from the
/// available content width after the sidebar.
pub(crate) fn home_video_grid_metrics(avail_w: f32) -> (usize, f32) {
    let safe_w = avail_w.max(200.0);
    let cols = if safe_w >= 960.0 {
        3
    } else if safe_w >= 640.0 {
        2
    } else {
        1
    };
    let card_w = ((safe_w - HOME_GRID_GAP_X * (cols - 1) as f32) / cols as f32).max(160.0);
    (cols, card_w)
}

/// Responsive Shorts shelf visible count, gap, and card width (`2:3` portrait).
pub(crate) fn home_shorts_shelf_metrics(avail_w: f32) -> (usize, f32, f32) {
    let safe_w = avail_w.max(180.0);
    let (visible, gap) = if safe_w > 1250.0 {
        (5, 16.0)
    } else if safe_w > 850.0 {
        (4, 16.0)
    } else if safe_w > 560.0 {
        (3, 16.0)
    } else if safe_w > 290.0 {
        (2, 12.0)
    } else {
        (1, 12.0)
    };
    let card_w = ((safe_w - gap * (visible - 1) as f32) / visible as f32).max(110.0);
    (visible, gap, card_w)
}

// ---------------------------------------------------------------------------
// Exact 24x24 YouTube Shorts red-and-white SVG mark (zero background).
// ---------------------------------------------------------------------------

struct ShortsIconMesh {
    pts: Vec<[f32; 2]>,
    tris: Vec<[usize; 3]>,
}

fn eval_cubic(p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2], n: usize) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity(n);
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let mt = 1.0 - t;
        out.push([
            mt * mt * mt * p0[0]
                + 3.0 * mt * mt * t * p1[0]
                + 3.0 * mt * t * t * p2[0]
                + t * t * t * p3[0],
            mt * mt * mt * p0[1]
                + 3.0 * mt * mt * t * p1[1]
                + 3.0 * mt * t * t * p2[1]
                + t * t * t * p3[1],
        ]);
    }
    out
}

fn cross2(o: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn point_in_tri(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let d1 = cross2(p, a, b);
    let d2 = cross2(p, b, c);
    let d3 = cross2(p, c, a);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

fn shorts_red_mesh() -> &'static ShortsIconMesh {
    static MESH: LazyLock<ShortsIconMesh> = LazyLock::new(|| {
        // Exact red path from approved reference (viewBox 0 0 24 24):
        // M17.77 10.32L16.24 9.68L18.19 8.55
        // C20.07 7.46 20.72 5.05 19.63 3.17
        // C18.54 1.29 16.13 0.64 14.25 1.73
        // L6.23 6.36
        // C4.35 7.45 3.7 9.86 4.79 11.74
        // C5.24 12.52 5.93 13.11 6.73 13.43
        // L7.76 13.86L5.81 14.99
        // C3.93 16.08 3.28 18.49 4.37 20.37
        // C5.46 22.25 7.87 22.9 9.75 21.81
        // L17.77 17.18
        // C19.65 16.09 20.3 13.68 19.21 11.8
        // C18.86 11.18 18.36 10.67 17.77 10.32Z
        let mut pts = vec![[17.77, 10.32], [16.24, 9.68], [18.19, 8.55]];
        pts.extend(eval_cubic(
            [18.19, 8.55],
            [20.07, 7.46],
            [20.72, 5.05],
            [19.63, 3.17],
            8,
        ));
        pts.extend(eval_cubic(
            [19.63, 3.17],
            [18.54, 1.29],
            [16.13, 0.64],
            [14.25, 1.73],
            8,
        ));
        pts.push([6.23, 6.36]);
        pts.extend(eval_cubic(
            [6.23, 6.36],
            [4.35, 7.45],
            [3.7, 9.86],
            [4.79, 11.74],
            8,
        ));
        pts.extend(eval_cubic(
            [4.79, 11.74],
            [5.24, 12.52],
            [5.93, 13.11],
            [6.73, 13.43],
            8,
        ));
        pts.push([7.76, 13.86]);
        pts.push([5.81, 14.99]);
        pts.extend(eval_cubic(
            [5.81, 14.99],
            [3.93, 16.08],
            [3.28, 18.49],
            [4.37, 20.37],
            8,
        ));
        pts.extend(eval_cubic(
            [4.37, 20.37],
            [5.46, 22.25],
            [7.87, 22.9],
            [9.75, 21.81],
            8,
        ));
        pts.push([17.77, 17.18]);
        pts.extend(eval_cubic(
            [17.77, 17.18],
            [19.65, 16.09],
            [20.3, 13.68],
            [19.21, 11.8],
            8,
        ));
        pts.extend(eval_cubic(
            [19.21, 11.8],
            [18.86, 11.18],
            [18.36, 10.67],
            [17.77, 10.32],
            8,
        ));
        pts.pop();

        let area: f32 = (0..pts.len())
            .map(|i| {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f32>()
            * 0.5;
        let orient = if area >= 0.0 { 1.0 } else { -1.0 };

        let mut idx: Vec<usize> = (0..pts.len()).collect();
        let mut tris = Vec::with_capacity(pts.len().saturating_sub(2));
        let mut guard = 0usize;
        while idx.len() > 3 && guard < 4096 {
            guard += 1;
            let len = idx.len();
            let mut clipped = false;
            for i in 0..len {
                let a = idx[(i + len - 1) % len];
                let b = idx[i];
                let c = idx[(i + 1) % len];
                if cross2(pts[a], pts[b], pts[c]) * orient <= 1e-6 {
                    continue;
                }
                let blocked = idx.iter().copied().any(|k| {
                    k != a && k != b && k != c && point_in_tri(pts[k], pts[a], pts[b], pts[c])
                });
                if !blocked {
                    tris.push([a, b, c]);
                    idx.remove(i);
                    clipped = true;
                    break;
                }
            }
            if !clipped {
                break;
            }
        }
        if idx.len() == 3 {
            tris.push([idx[0], idx[1], idx[2]]);
        }
        ShortsIconMesh { pts, tris }
    });
    &MESH
}

/// Paints the exact red-and-white `24×24` Shorts mark with no background behind it.
pub(crate) fn paint_shorts_brand_icon(painter: &egui::Painter, rect: Rect) {
    let sx = rect.width() / 24.0;
    let sy = rect.height() / 24.0;
    let map = |p: [f32; 2]| pos2(rect.left() + p[0] * sx, rect.top() + p[1] * sy);

    let data = shorts_red_mesh();
    let mut mesh = egui::epaint::Mesh::default();
    let outline: Vec<Pos2> = data
        .pts
        .iter()
        .map(|&p| {
            let pos = map(p);
            mesh.colored_vertex(pos, HOME_SHORTS_RED);
            pos
        })
        .collect();
    for &[a, b, c] in &data.tris {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::closed_line(
        outline,
        Stroke::new(0.55, HOME_SHORTS_RED),
    ));

    // Exact white play triangle: M10 8.5L15.5 12L10 15.5Z
    let play = vec![map([10.0, 8.5]), map([15.5, 12.0]), map([10.0, 15.5])];
    painter.add(egui::Shape::convex_polygon(
        play,
        Color32::WHITE,
        Stroke::NONE,
    ));
}

// ---------------------------------------------------------------------------
// Palette & shared micro-widgets
// ---------------------------------------------------------------------------

pub(super) struct HomePalette {
    chip_bg: Color32,
    chip_hover_bg: Color32,
    chip_stroke: Color32,
    chip_fg: Color32,
    chip_active_bg: Color32,
    chip_active_fg: Color32,
    arrow_bg: Color32,
    arrow_hover_bg: Color32,
    arrow_stroke: Color32,
    arrow_fg: Color32,
    pub(super) stack_bg: Color32,
    pub(super) stack_stroke: Color32,
    pub(super) badge_bg: Color32,
    pub(super) badge_fg: Color32,
}

pub(super) fn home_palette(ui: &Ui) -> HomePalette {
    let v = ui.visuals();
    if v.dark_mode {
        HomePalette {
            chip_bg: v.faint_bg_color,
            chip_hover_bg: v.widgets.hovered.bg_fill,
            chip_stroke: v.window_stroke.color,
            chip_fg: v.text_color(),
            chip_active_bg: Color32::from_rgb(0xD6, 0xE0, 0xEB),
            chip_active_fg: Color32::from_rgb(0x18, 0x21, 0x2A),
            arrow_bg: v.window_fill,
            arrow_hover_bg: v.widgets.hovered.bg_fill,
            arrow_stroke: v.window_stroke.color,
            arrow_fg: v.text_color(),
            stack_bg: Color32::from_rgb(0x3B, 0x45, 0x51),
            stack_stroke: Color32::from_rgb(0x4F, 0x5A, 0x67),
            badge_bg: Color32::from_rgba_unmultiplied(10, 14, 19, 224),
            badge_fg: Color32::from_rgb(0xF5, 0xF7, 0xF9),
        }
    } else {
        HomePalette {
            chip_bg: v.faint_bg_color,
            chip_hover_bg: v.widgets.hovered.bg_fill,
            chip_stroke: v.window_stroke.color,
            chip_fg: v.text_color(),
            chip_active_bg: v.strong_text_color(),
            chip_active_fg: v.panel_fill,
            arrow_bg: v.window_fill,
            arrow_hover_bg: v.widgets.hovered.bg_fill,
            arrow_stroke: v.window_stroke.color,
            arrow_fg: v.text_color(),
            stack_bg: v.widgets.inactive.bg_fill,
            stack_stroke: v.window_stroke.color,
            badge_bg: Color32::from_rgba_unmultiplied(16, 20, 26, 220),
            badge_fg: Color32::WHITE,
        }
    }
}

pub(super) fn paint_chevron_arrow(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    right: bool,
    tooltip: &str,
    pal: &HomePalette,
) -> bool {
    let resp = ui.interact(rect, id, Sense::click()).on_hover_text(tooltip);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fill = if resp.hovered() || resp.has_focus() {
        pal.arrow_hover_bg
    } else {
        pal.arrow_bg
    };
    let stroke = Stroke::new(
        if resp.has_focus() { 1.5 } else { 1.0 },
        if resp.has_focus() {
            ui.visuals().selection.stroke.color
        } else {
            pal.arrow_stroke
        },
    );
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(8),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let c = rect.center();
    let dir = if right { 1.0 } else { -1.0 };
    let st = Stroke::new(1.7, pal.arrow_fg);
    p.line_segment([c + vec2(-2.5 * dir, -4.5), c + vec2(2.5 * dir, 0.0)], st);
    p.line_segment([c + vec2(2.5 * dir, 0.0), c + vec2(-2.5 * dir, 4.5)], st);
    resp.clicked()
}

// ---------------------------------------------------------------------------
// Single-line sticky category chip strip with overflow-only arrows
// ---------------------------------------------------------------------------

fn draw_home_topic_strip(
    ui: &mut Ui,
    chips: &[ChipOption],
    loading: bool,
    horiz_pad: f32,
    pal: &HomePalette,
    acts: &mut Vec<UiAction>,
    salt: &str,
) {
    if chips.is_empty() {
        return;
    }
    let avail_w = ui.available_width();
    let strip_w = avail_w.min(HOME_MAX_WIDTH);
    let pad_l = ((avail_w - strip_w) * 0.5).max(0.0) + horiz_pad;
    let inner_w = (strip_w - horiz_pad * 2.0).max(120.0);

    let scroll_id = egui::Id::unique(("home-topic-strip-scroll-x", salt));
    let metrics_id = egui::Id::unique(("home-topic-strip-content-w", salt));
    let stored_x = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(scroll_id))
        .unwrap_or(0.0);
    let prev_content_w = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(metrics_id))
        .unwrap_or(0.0);
    let overflow = prev_content_w > inner_w + 1.0;
    let max_scroll = (prev_content_w - inner_w).max(0.0);
    let show_left = overflow && stored_x > 1.0;
    let show_right = overflow && stored_x < max_scroll - 1.0;

    let (strip_rect, _) = ui.allocate_exact_size(vec2(avail_w, HOME_STRIP_MIN_H), Sense::hover());

    let row_left = strip_rect.left() + pad_l;
    let row_right = row_left + inner_w;
    let cy = strip_rect.center().y;
    let btn_y = cy - HOME_ARROW_H * 0.5;
    let left_slot = if show_left { HOME_ARROW_W + 6.0 } else { 0.0 };
    let right_slot = if show_right { HOME_ARROW_W + 6.0 } else { 0.0 };
    let scroll_view_rect = Rect::from_min_max(
        pos2(row_left + left_slot, cy - HOME_CHIP_HEIGHT * 0.5 - 2.0),
        pos2(
            (row_right - right_slot).max(row_left + left_slot + 40.0),
            cy + HOME_CHIP_HEIGHT * 0.5 + 2.0,
        ),
    );

    let view_w = scroll_view_rect.width();
    let step = (view_w * 0.65).max(160.0);
    let mut jumped_x: Option<f32> = None;

    if show_left {
        let lr = Rect::from_min_size(pos2(row_left, btn_y), vec2(HOME_ARROW_W, HOME_ARROW_H));
        if paint_chevron_arrow(
            ui,
            egui::Id::unique(("home-chips-prev", salt)),
            lr,
            false,
            "Scroll categories left",
            pal,
        ) {
            jumped_x = Some((stored_x - step).max(0.0));
        }
    }
    if show_right {
        let rr = Rect::from_min_size(
            pos2(row_right - HOME_ARROW_W, btn_y),
            vec2(HOME_ARROW_W, HOME_ARROW_H),
        );
        if paint_chevron_arrow(
            ui,
            egui::Id::unique(("home-chips-next", salt)),
            rr,
            true,
            "Scroll categories right",
            pal,
        ) {
            jumped_x = Some((stored_x + step).min(max_scroll));
        }
    }

    let mut chip_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(scroll_view_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    chip_ui.set_clip_rect(scroll_view_rect.intersect(ui.clip_rect()));
    let mut hscroll = egui::ScrollArea::horizontal()
        .id_salt(("home-topic-chips-hscroll", salt))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(tx) = jumped_x {
        hscroll = hscroll.horizontal_scroll_offset(tx);
    }
    let out = hscroll.show(&mut chip_ui, |ui| {
        ui.spacing_mut().item_spacing.x = HOME_CHIP_GAP;
        // Keep the horizontal chip row tall enough for HOME_CHIP_HEIGHT so
        // ScrollArea's centered layout does not push chips below clip_rect.
        ui.spacing_mut().interact_size.y = HOME_CHIP_HEIGHT;
        ui.horizontal(|ui| {
            for (idx, chip) in chips.iter().enumerate() {
                let font = FontId::proportional(13.5);
                let fg = if chip.selected {
                    pal.chip_active_fg
                } else {
                    pal.chip_fg
                };
                let gal = ui.painter().layout_no_wrap(chip.title.clone(), font, fg);
                let w = (gal.size().x + 28.0).max(48.0);
                let sense = if loading {
                    Sense::hover()
                } else {
                    Sense::click()
                };
                let (rect, resp) = ui.allocate_exact_size(vec2(w, HOME_CHIP_HEIGHT), sense);
                let id_tag = resp.id.with(("home-chip", idx));
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::Button,
                        !loading,
                        chip.selected,
                        &chip.title,
                    )
                });
                let hov_t = design::timed_bool(
                    ui,
                    id_tag,
                    !loading && !chip.selected && (resp.hovered() || resp.has_focus()),
                    CARD_HOVER_SECS,
                );
                if resp.hovered() && !loading {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let bg = if chip.selected {
                    pal.chip_active_bg
                } else if hov_t > 0.01 {
                    lerp_color(pal.chip_bg, pal.chip_hover_bg, hov_t)
                } else {
                    pal.chip_bg
                };
                let stroke = if chip.selected {
                    Stroke::NONE
                } else if resp.has_focus() {
                    Stroke::new(1.5, ui.visuals().selection.stroke.color)
                } else {
                    Stroke::new(1.0, pal.chip_stroke)
                };
                let p = ui.painter();
                p.rect(
                    rect,
                    CornerRadius::same(HOME_CHIP_RADIUS),
                    bg,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                p.galley(
                    pos2(
                        rect.center().x - gal.size().x * 0.5,
                        rect.center().y - gal.size().y * 0.5,
                    ),
                    gal,
                    fg,
                );
                if !loading && resp.clicked() && !chip.selected {
                    acts.push(UiAction::ApplyChip(chip.clone()));
                }
            }
        });
    });

    let actual_content_w = out.content_size.x;
    let actual_scroll_x = out.state.clamped_offset().x;
    ui.ctx().data_mut(|d| {
        d.insert_temp(metrics_id, actual_content_w);
        d.insert_temp(scroll_id, actual_scroll_x);
    });
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

// ---------------------------------------------------------------------------
// Normal video, Playlist, Mix, and Channel cards
// ---------------------------------------------------------------------------

pub(super) fn paint_home_video_card(
    ui: &mut Ui,
    card: &VideoCard,
    card_ctx: &CardViewCtx<'_>,
    mut thumbs: Option<&mut ThumbCache>,
    card_w: f32,
    acts: &mut Vec<UiAction>,
) {
    let thumb_h = (card_w * 9.0 / 16.0).round();
    let card_h = thumb_h + HOME_CARD_TEXT_GAP + HOME_GRID_META_H;
    let sense = if card.unavailable {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), sense);
    if !ui.is_rect_visible(card_rect) {
        return;
    }
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, !card.unavailable, &card.title)
    });
    let menu_open = card_menu_open_for(ui.ctx(), "home", &card.id);
    let pointer_in = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| card_rect.contains(p));
    let hovered = !card.unavailable && (resp.hovered() || pointer_in || resp.has_focus());
    let hov_t = design::timed_bool(
        ui,
        resp.id.with("hfeed-hov"),
        hovered || menu_open,
        CARD_HOVER_SECS,
    );
    if resp.has_focus() {
        design::scroll_focused_into_view(ui, &resp);
    }
    if resp.hovered() && !card.unavailable {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let thumb_rect = Rect::from_min_size(card_rect.min, vec2(card_w, thumb_h));
    if hov_t > 0.01 {
        let bg = ui.visuals().window_fill.gamma_multiply(hov_t * 0.65);
        ui.painter().rect_filled(
            card_rect.expand(4.0),
            CornerRadius::same(HOME_CARD_RADIUS),
            bg,
        );
    }
    let hide_thumb = ui
        .ctx()
        .data(|d| d.get_temp::<String>(egui::Id::unique("morph-hide-card-id")))
        .is_some_and(|id| id == card.id);
    if !card.unavailable
        && !card.thumbnail_url.is_empty()
        && !hide_thumb
        && let Some(cache) = thumbs.as_deref_mut()
    {
        cache.paint(ui, thumb_rect, &card.thumbnail_url, HOME_THUMB_RADIUS);
    } else {
        ui.painter().rect_filled(
            thumb_rect,
            CornerRadius::same(HOME_THUMB_RADIUS as u8),
            ui.visuals().faint_bg_color,
        );
    }
    if !card.unavailable {
        ui.ctx().data_mut(|d| {
            let key = egui::Id::unique("visible-card-rects");
            let mut map = d
                .get_temp::<std::collections::HashMap<String, Rect>>(key)
                .unwrap_or_default();
            map.insert(card.id.clone(), thumb_rect);
            d.insert_temp(key, map);
        });
    }
    draw_duration_badge_styled(
        ui,
        thumb_rect,
        card,
        card_ctx.watched_ids.contains(&card.id),
        7.0,
        5,
    );
    let qa_clicked = paint_hover_quick_actions(ui, thumb_rect, card, resp.id, hovered, acts);

    let info_top = thumb_rect.bottom() + HOME_CARD_TEXT_GAP;
    let mut ch_clicked = false;
    let av_rect = Rect::from_min_size(
        pos2(thumb_rect.left(), info_top),
        vec2(HOME_AVATAR_SIZE, HOME_AVATAR_SIZE),
    );
    paint_card_avatar(ui, av_rect, card, thumbs);
    if !card.channel_id.is_empty() {
        let av_resp = ui.interact(av_rect, resp.id.with("hfeed-av"), Sense::click());
        if av_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if !card.channel.is_empty() {
            av_resp.clone().on_hover_text(&card.channel);
        }
        if av_resp.clicked() {
            acts.push(UiAction::OpenRemote(RemoteTarget::Channel(
                card.channel_id.clone(),
            )));
            ch_clicked = true;
        }
    }

    let show_dots = !card.unavailable && !card.id.is_empty();
    let dots_rect = Rect::from_min_size(
        pos2(thumb_rect.right() - 29.0, info_top - 2.0),
        vec2(29.0, 29.0),
    );
    let dots_clicked = if show_dots {
        let dr = paint_dots_btn(
            ui,
            dots_rect,
            resp.id.with("hfeed-dots"),
            &card.title,
            menu_open,
        );
        if dr.clicked() {
            open_card_menu(ui.ctx(), card, dr.rect, None, "home");
            true
        } else {
            false
        }
    } else {
        false
    };

    let text_left = av_rect.right() + 11.0;
    let copy_right = if show_dots {
        dots_rect.left() - 4.0
    } else {
        thumb_rect.right()
    };
    let text_rect = Rect::from_min_max(
        pos2(text_left, info_top),
        pos2(copy_right.max(text_left + 40.0), card_rect.bottom() - 2.0),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 3.0;
    let title_color = if card.unavailable {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    paint_clamped_title(
        &mut text_ui,
        &card.title,
        HOME_TITLE_SIZE,
        HOME_TITLE_LINE_H,
        text_rect.width(),
        title_color,
    );
    if !card.channel.is_empty() {
        let linkable = !card.channel_id.is_empty();
        let ch_resp = text_ui.add(
            egui::Label::new(
                RichText::new(&card.channel)
                    .size(HOME_META_SIZE)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false)
            .sense(if linkable {
                Sense::click()
            } else {
                Sense::hover()
            }),
        );
        if linkable {
            if ch_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if ch_resp.clicked() {
                acts.push(UiAction::OpenRemote(RemoteTarget::Channel(
                    card.channel_id.clone(),
                )));
                ch_clicked = true;
            }
        }
    }
    if !card.meta.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(&card.meta)
                    .size(HOME_META_SIZE)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }

    if !card.unavailable && !card.id.is_empty() && resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_card_menu(ui.ctx(), card, card_rect, p, "home");
        return;
    }
    if !qa_clicked && !dots_clicked && !ch_clicked && !card.unavailable && resp.clicked() {
        acts.push(card_open_morph_action(card, card_ctx, thumb_rect));
    }
}

pub(super) fn paint_playlist_or_mix_glyph(
    p: &egui::Painter,
    center: Pos2,
    size: f32,
    col: Color32,
    is_mix: bool,
) {
    let st = Stroke::new((size * 0.14).max(1.2), col);
    let half = size * 0.5;
    if is_mix {
        // Simple radio/mix bars + dot.
        for (idx, h) in [0.45_f32, 0.85, 0.65].iter().enumerate() {
            let x = center.x + (idx as f32 - 1.0) * (half * 0.68);
            p.line_segment(
                [pos2(x, center.y - half * h), pos2(x, center.y + half * h)],
                st,
            );
        }
    } else {
        for row in 0..3 {
            let y = center.y - half * 0.6 + row as f32 * (half * 0.6);
            let right = if row == 2 {
                center.x + half * 0.3
            } else {
                center.x + half
            };
            p.line_segment([pos2(center.x - half, y), pos2(right, y)], st);
        }
    }
}

pub(super) fn paint_home_collection_card(
    ui: &mut Ui,
    link: &DiscoveryLink,
    is_mix: bool,
    thumbs: Option<&mut ThumbCache>,
    card_w: f32,
    pal: &HomePalette,
    acts: &mut Vec<UiAction>,
) {
    let thumb_h = (card_w * 9.0 / 16.0).round();
    let card_h = thumb_h + HOME_CARD_TEXT_GAP + HOME_GRID_META_H;
    let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    if !ui.is_rect_visible(card_rect) {
        return;
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &link.title));
    let menu_open = search_link_menu_open_for(ui.ctx(), &link.target);
    let pointer_in = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| card_rect.contains(p));
    let hovered = resp.hovered() || pointer_in || resp.has_focus();
    let hov_t = design::timed_bool(
        ui,
        resp.id.with("hcoll-hov"),
        hovered || menu_open,
        CARD_HOVER_SECS,
    );
    if resp.has_focus() {
        design::scroll_focused_into_view(ui, &resp);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if hov_t > 0.01 {
        let bg = ui.visuals().window_fill.gamma_multiply(hov_t * 0.65);
        ui.painter().rect_filled(
            card_rect.expand(4.0),
            CornerRadius::same(HOME_CARD_RADIUS),
            bg,
        );
    }

    // Stacked cover treatment (inset 8% left/right, peeking 5 px above main cover).
    let stack_inset = (card_w * 0.08).round();
    let stack_rect = Rect::from_min_max(
        pos2(card_rect.left() + stack_inset, card_rect.top()),
        pos2(card_rect.right() - stack_inset, card_rect.top() + 14.0),
    );
    ui.painter().rect(
        stack_rect,
        CornerRadius::same(7),
        pal.stack_bg,
        Stroke::new(1.0, pal.stack_stroke),
        egui::StrokeKind::Inside,
    );

    let thumb_rect = Rect::from_min_size(
        pos2(card_rect.left(), card_rect.top() + HOME_STACK_TOP_PAD),
        vec2(card_w, (thumb_h - HOME_STACK_TOP_PAD).max(60.0)),
    );
    if !link.thumb_url.is_empty()
        && let Some(cache) = thumbs
    {
        cache.paint(ui, thumb_rect, &link.thumb_url, HOME_THUMB_RADIUS);
    } else {
        ui.painter().rect_filled(
            thumb_rect,
            CornerRadius::same(HOME_THUMB_RADIUS as u8),
            ui.visuals().faint_bg_color,
        );
        paint_playlist_or_mix_glyph(
            ui.painter(),
            thumb_rect.center(),
            (thumb_rect.height() * 0.24).clamp(18.0, 30.0),
            ui.visuals().weak_text_color(),
            is_mix,
        );
    }

    // Bottom-right badge using genuine metadata only (no invented counts).
    let badge_text = if is_mix {
        if link.video_count.trim().is_empty() {
            "Mix".to_owned()
        } else {
            format!("Mix · {}", link.video_count.trim())
        }
    } else if link.video_count.trim().is_empty() {
        tr!(phase6_playlist).to_owned()
    } else {
        link.video_count.trim().to_owned()
    };
    let gal = ui
        .painter()
        .layout_no_wrap(badge_text, FontId::proportional(11.0), pal.badge_fg);
    let icon_w = 11.0;
    let pad = vec2(6.0, 3.0);
    let pill_sz = vec2(
        icon_w + 4.0 + gal.size().x + pad.x * 2.0,
        gal.size().y + pad.y * 2.0,
    );
    let pill_rect = Rect::from_min_size(
        pos2(
            thumb_rect.right() - 7.0 - pill_sz.x,
            thumb_rect.bottom() - 7.0 - pill_sz.y,
        ),
        pill_sz,
    );
    ui.painter()
        .rect_filled(pill_rect, CornerRadius::same(5), pal.badge_bg);
    paint_playlist_or_mix_glyph(
        ui.painter(),
        pos2(
            pill_rect.left() + pad.x + icon_w * 0.5,
            pill_rect.center().y,
        ),
        9.0,
        pal.badge_fg,
        is_mix,
    );
    ui.painter().galley(
        pos2(
            pill_rect.left() + pad.x + icon_w + 4.0,
            pill_rect.center().y - gal.size().y * 0.5,
        ),
        gal,
        pal.badge_fg,
    );

    let info_top = thumb_rect.bottom() + HOME_CARD_TEXT_GAP;
    let dots_rect = Rect::from_min_size(
        pos2(thumb_rect.right() - 29.0, info_top - 2.0),
        vec2(29.0, 29.0),
    );
    let dr = paint_dots_btn(
        ui,
        dots_rect,
        resp.id.with("hcoll-dots"),
        &link.title,
        menu_open,
    );
    let dots_clicked = if dr.clicked() {
        open_search_link_menu(ui.ctx(), &link.target, dr.rect, None);
        true
    } else {
        false
    };

    let text_rect = Rect::from_min_max(
        pos2(thumb_rect.left(), info_top),
        pos2(
            (dots_rect.left() - 4.0).max(thumb_rect.left() + 40.0),
            card_rect.bottom() - 2.0,
        ),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 3.0;
    paint_clamped_title(
        &mut text_ui,
        &link.title,
        HOME_TITLE_SIZE,
        HOME_TITLE_LINE_H,
        text_rect.width(),
        ui.visuals().text_color(),
    );
    let kind_label = if is_mix { "Mix" } else { tr!(phase6_playlist) };
    let meta = if !link.owner.trim().is_empty() {
        format!("{} · {}", link.owner.trim(), kind_label)
    } else {
        kind_label.to_owned()
    };
    text_ui.add(
        egui::Label::new(
            RichText::new(meta)
                .size(HOME_META_SIZE)
                .color(ui.visuals().weak_text_color()),
        )
        .truncate()
        .selectable(false),
    );

    if resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_search_link_menu(ui.ctx(), &link.target, card_rect, p);
        return;
    }
    if !dots_clicked && resp.clicked() {
        acts.push(UiAction::OpenRemote(link.target.clone()));
    }
}

pub(super) fn paint_home_channel_card(
    ui: &mut Ui,
    link: &DiscoveryLink,
    thumbs: Option<&mut ThumbCache>,
    card_w: f32,
    acts: &mut Vec<UiAction>,
) {
    let thumb_h = (card_w * 9.0 / 16.0).round();
    let card_h = thumb_h + HOME_CARD_TEXT_GAP + HOME_GRID_META_H;
    let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    if !ui.is_rect_visible(card_rect) {
        return;
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &link.title));
    let menu_open = search_link_menu_open_for(ui.ctx(), &link.target);
    let pointer_in = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| card_rect.contains(p));
    let hovered = resp.hovered() || pointer_in || resp.has_focus();
    let hov_t = design::timed_bool(
        ui,
        resp.id.with("hch-hov"),
        hovered || menu_open,
        CARD_HOVER_SECS,
    );
    if resp.has_focus() {
        design::scroll_focused_into_view(ui, &resp);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let art_rect = Rect::from_min_size(card_rect.min, vec2(card_w, thumb_h));
    ui.painter().rect(
        art_rect,
        CornerRadius::same(HOME_THUMB_RADIUS as u8),
        if hov_t > 0.01 {
            lerp_color(
                ui.visuals().faint_bg_color,
                ui.visuals().widgets.hovered.bg_fill,
                hov_t,
            )
        } else {
            ui.visuals().faint_bg_color
        },
        Stroke::new(1.0, ui.visuals().window_stroke.color),
        egui::StrokeKind::Inside,
    );
    let avatar_d = (thumb_h * 0.56).clamp(58.0, 108.0);
    let av_rect = Rect::from_center_size(art_rect.center(), vec2(avatar_d, avatar_d));
    if !link.thumb_url.is_empty()
        && let Some(cache) = thumbs
        && let Some((tex_id, size)) = cache.texture(ui, av_rect, &link.thumb_url)
    {
        egui::Image::new((tex_id, av_rect.size()))
            .uv(square_crop_uv(size))
            .corner_radius(avatar_d * 0.5)
            .paint_at(ui, av_rect);
    } else {
        design::paint_initials_avatar(ui, av_rect, &link.title);
    }

    let info_top = art_rect.bottom() + HOME_CARD_TEXT_GAP;
    let dots_rect = Rect::from_min_size(
        pos2(art_rect.right() - 29.0, info_top - 2.0),
        vec2(29.0, 29.0),
    );
    let dr = paint_dots_btn(
        ui,
        dots_rect,
        resp.id.with("hch-dots"),
        &link.title,
        menu_open,
    );
    let dots_clicked = if dr.clicked() {
        open_search_link_menu(ui.ctx(), &link.target, dr.rect, None);
        true
    } else {
        false
    };

    let text_rect = Rect::from_min_max(
        pos2(art_rect.left(), info_top),
        pos2(
            (dots_rect.left() - 4.0).max(art_rect.left() + 40.0),
            card_rect.bottom() - 2.0,
        ),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 3.0;
    paint_clamped_title(
        &mut text_ui,
        &link.title,
        HOME_TITLE_SIZE,
        HOME_TITLE_LINE_H,
        text_rect.width(),
        ui.visuals().text_color(),
    );
    let mut parts = Vec::new();
    if !link.owner.trim().is_empty() {
        parts.push(link.owner.trim());
    }
    if !link.video_count.trim().is_empty() {
        parts.push(link.video_count.trim());
    }
    let meta = if parts.is_empty() {
        tr!(phase6_channel).to_owned()
    } else {
        parts.join(" · ")
    };
    text_ui.add(
        egui::Label::new(
            RichText::new(meta)
                .size(HOME_META_SIZE)
                .color(ui.visuals().weak_text_color()),
        )
        .truncate()
        .selectable(false),
    );

    if resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_search_link_menu(ui.ctx(), &link.target, card_rect, p);
        return;
    }
    if !dots_clicked && resp.clicked() {
        acts.push(UiAction::OpenRemote(link.target.clone()));
    }
}

pub(super) fn draw_home_grid_block(
    ui: &mut Ui,
    items: &[HomeGridItem<'_>],
    avail_w: f32,
    card_ctx: &CardViewCtx<'_>,
    mut thumbs: Option<&mut ThumbCache>,
    pal: &HomePalette,
    acts: &mut Vec<UiAction>,
) {
    if items.is_empty() {
        return;
    }
    let (cols, card_w) = home_video_grid_metrics(avail_w);
    let clip = ui.clip_rect();
    let est_row_h = (card_w * 9.0 / 16.0).round() + HOME_CARD_TEXT_GAP + HOME_GRID_META_H;
    let total_rows = items.len().div_ceil(cols);

    for r in 0..total_rows {
        let y_top = ui.cursor().top();
        if y_top + est_row_h < clip.min.y - 80.0 || y_top > clip.max.y + 80.0 {
            ui.allocate_exact_size(vec2(avail_w, est_row_h), Sense::hover());
            if r + 1 < total_rows {
                ui.add_space(HOME_GRID_GAP_Y);
            }
            continue;
        }
        let start = r * cols;
        let end = (start + cols).min(items.len());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = HOME_GRID_GAP_X;
            for item in &items[start..end] {
                match item {
                    HomeGridItem::Video(card) => {
                        paint_home_video_card(
                            ui,
                            card,
                            card_ctx,
                            thumbs.as_deref_mut(),
                            card_w,
                            acts,
                        );
                    }
                    HomeGridItem::Playlist(link) => {
                        paint_home_collection_card(
                            ui,
                            link,
                            false,
                            thumbs.as_deref_mut(),
                            card_w,
                            pal,
                            acts,
                        );
                    }
                    HomeGridItem::Mix(link) => {
                        paint_home_collection_card(
                            ui,
                            link,
                            true,
                            thumbs.as_deref_mut(),
                            card_w,
                            pal,
                            acts,
                        );
                    }
                    HomeGridItem::Channel(link) => {
                        paint_home_channel_card(ui, link, thumbs.as_deref_mut(), card_w, acts);
                    }
                }
            }
        });
        if r + 1 < total_rows {
            ui.add_space(HOME_GRID_GAP_Y);
        }
    }
}

// ---------------------------------------------------------------------------
// Horizontal 2:3 Shorts shelf with overflow-only arrows & exact SVG mark
// ---------------------------------------------------------------------------

pub(super) fn draw_home_short_card(
    ui: &mut Ui,
    card: &VideoCard,
    card_w: f32,
    thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let thumb_h = (card_w * 1.5).round();
    let card_h = thumb_h + 10.0 + HOME_SHORTS_META_H;
    let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    if !ui.is_rect_visible(card_rect) {
        return;
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &card.title));
    let menu_open = card_menu_open_for(ui.ctx(), "home", &card.id);
    let pointer_in = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| card_rect.contains(p));
    let hovered = resp.hovered() || pointer_in || resp.has_focus();
    let hov_t = design::timed_bool(
        ui,
        resp.id.with("hshort-hov"),
        hovered || menu_open,
        CARD_HOVER_SECS,
    );
    if resp.has_focus() {
        design::scroll_focused_into_view(ui, &resp);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if hov_t > 0.01 {
        let bg = ui.visuals().window_fill.gamma_multiply(hov_t * 0.65);
        ui.painter().rect_filled(
            card_rect.expand(3.0),
            CornerRadius::same(HOME_CARD_RADIUS),
            bg,
        );
    }

    let thumb_rect = Rect::from_min_size(card_rect.min, vec2(card_w, thumb_h));
    let mut painted = false;
    if !card.unavailable
        && let Some(cache) = thumbs
    {
        let candidates = shorts::shorts_thumb_candidates(&card.id, &card.thumbnail_url);
        let tex = cache.texture_hq(ui, &candidates).or_else(|| {
            (!card.thumbnail_url.is_empty())
                .then(|| cache.texture(ui, thumb_rect, &card.thumbnail_url))
                .flatten()
        });
        if let Some((tid, tex_size)) = tex {
            egui::Image::new(egui::load::SizedTexture::new(tid, thumb_rect.size()))
                .uv(shorts::cover_uv(tex_size, thumb_rect.size()))
                .corner_radius(CornerRadius::same(HOME_THUMB_RADIUS as u8))
                .paint_at(ui, thumb_rect);
            painted = true;
        }
    }
    if !painted {
        ui.painter().rect_filled(
            thumb_rect,
            CornerRadius::same(HOME_THUMB_RADIUS as u8),
            ui.visuals().faint_bg_color,
        );
    }

    let info_top = thumb_rect.bottom() + 10.0;
    let dots_rect = Rect::from_min_size(
        pos2(thumb_rect.right() - 26.0, info_top - 2.0),
        vec2(26.0, 26.0),
    );
    let dr = paint_dots_btn(
        ui,
        dots_rect,
        resp.id.with("hshort-dots"),
        &card.title,
        menu_open,
    );
    let dots_clicked = if dr.clicked() {
        open_card_menu(ui.ctx(), card, dr.rect, None, "home");
        true
    } else {
        false
    };

    let text_rect = Rect::from_min_max(
        pos2(thumb_rect.left(), info_top),
        pos2(
            (dots_rect.left() - 2.0).max(thumb_rect.left() + 40.0),
            card_rect.bottom(),
        ),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 3.0;
    paint_clamped_title(
        &mut text_ui,
        &card.title,
        14.0,
        19.0,
        text_rect.width(),
        ui.visuals().text_color(),
    );
    if !card.meta.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(&card.meta)
                    .size(12.5)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }

    if !card.unavailable && !card.id.is_empty() && resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_card_menu(ui.ctx(), card, card_rect, p, "home");
        return;
    }
    if !dots_clicked && !card.unavailable && resp.clicked() {
        acts.push(UiAction::OpenWatch(card.id.clone()));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_home_shorts_shelf(
    ui: &mut Ui,
    shelf_idx: usize,
    title: &str,
    videos: &[&VideoCard],
    avail_w: f32,
    thumbs: Option<&mut ThumbCache>,
    pal: &HomePalette,
    acts: &mut Vec<UiAction>,
) {
    draw_home_shorts_shelf_salted(
        ui, shelf_idx, title, videos, avail_w, thumbs, pal, acts, "home",
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_home_shorts_shelf_salted(
    ui: &mut Ui,
    shelf_idx: usize,
    title: &str,
    videos: &[&VideoCard],
    avail_w: f32,
    mut thumbs: Option<&mut ThumbCache>,
    pal: &HomePalette,
    acts: &mut Vec<UiAction>,
    salt: &str,
) {
    if videos.is_empty() {
        return;
    }
    let (visible, gap, card_w) = home_shorts_shelf_metrics(avail_w);
    let content_w = videos.len() as f32 * card_w + videos.len().saturating_sub(1) as f32 * gap;
    let overflow = content_w > avail_w + 1.0;
    let max_scroll = (content_w - avail_w).max(0.0);

    let scroll_key = videos
        .first()
        .map(|v| v.id.as_str())
        .unwrap_or(title)
        .to_owned();
    let scroll_id = egui::Id::unique(("home-shorts-scroll-x", shelf_idx, scroll_key.clone(), salt));
    let mut scroll_x = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(scroll_id))
        .unwrap_or(0.0)
        .clamp(0.0, max_scroll);
    let mut jumped_x: Option<f32> = None;

    // Header row: exact 24x24 Shorts SVG (no background) + title + overflow-only arrows.
    ui.horizontal(|ui| {
        ui.set_width(avail_w);
        let (icon_rect, _) = ui.allocate_exact_size(
            vec2(HOME_SHORTS_ICON_SIZE, HOME_SHORTS_ICON_SIZE),
            Sense::hover(),
        );
        paint_shorts_brand_icon(ui.painter(), icon_rect);
        ui.add_space(4.0);
        let heading = if title.trim().is_empty() {
            "Shorts"
        } else {
            title
        };
        ui.label(
            RichText::new(heading)
                .size(19.0)
                .strong()
                .color(ui.visuals().text_color()),
        );
        if overflow {
            let show_left = scroll_x > 1.0;
            let show_right = scroll_x < max_scroll - 1.0;
            if show_left || show_right {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let step = (card_w + gap) * visible.saturating_sub(1).max(1) as f32;
                    if show_right {
                        let (rr, _) = ui
                            .allocate_exact_size(vec2(HOME_ARROW_W, HOME_ARROW_H), Sense::hover());
                        if paint_chevron_arrow(
                            ui,
                            egui::Id::unique((
                                "home-shorts-next",
                                shelf_idx,
                                scroll_key.clone(),
                                salt,
                            )),
                            rr,
                            true,
                            "Next Shorts",
                            pal,
                        ) {
                            let target = (scroll_x + step).min(max_scroll);
                            scroll_x = target;
                            jumped_x = Some(target);
                        }
                    }
                    if show_left {
                        let (lr, _) = ui
                            .allocate_exact_size(vec2(HOME_ARROW_W, HOME_ARROW_H), Sense::hover());
                        if paint_chevron_arrow(
                            ui,
                            egui::Id::unique((
                                "home-shorts-prev",
                                shelf_idx,
                                scroll_key.clone(),
                                salt,
                            )),
                            lr,
                            false,
                            "Previous Shorts",
                            pal,
                        ) {
                            let target = (scroll_x - step).max(0.0);
                            scroll_x = target;
                            jumped_x = Some(target);
                        }
                    }
                });
            }
        }
    });
    ui.add_space(12.0);

    let mut hscroll = egui::ScrollArea::horizontal()
        .id_salt(("home-shorts-hscroll", shelf_idx, scroll_key, salt))
        .max_width(avail_w)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(tx) = jumped_x {
        hscroll = hscroll.horizontal_scroll_offset(tx);
    }
    let out = hscroll.show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for card in videos {
                draw_home_short_card(ui, card, card_w, thumbs.as_deref_mut(), acts);
            }
        });
    });

    ui.ctx().data_mut(|d| {
        d.insert_temp(
            scroll_id,
            out.state.clamped_offset().x.clamp(0.0, max_scroll),
        );
    });
}

// ---------------------------------------------------------------------------
// Recursive block renderer + skeleton + page shell
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_home_blocks(
    ui: &mut Ui,
    blocks: &[HomeBlock<'_>],
    avail_w: f32,
    card_ctx: &CardViewCtx<'_>,
    thumbs: Option<&mut ThumbCache>,
    pal: &HomePalette,
    acts: &mut Vec<UiAction>,
    shelf_counter: &mut usize,
) {
    draw_home_blocks_salted(
        ui,
        blocks,
        avail_w,
        card_ctx,
        thumbs,
        pal,
        acts,
        shelf_counter,
        "home",
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_home_blocks_salted(
    ui: &mut Ui,
    blocks: &[HomeBlock<'_>],
    avail_w: f32,
    card_ctx: &CardViewCtx<'_>,
    mut thumbs: Option<&mut ThumbCache>,
    pal: &HomePalette,
    acts: &mut Vec<UiAction>,
    shelf_counter: &mut usize,
    salt: &str,
) {
    for (idx, block) in blocks.iter().enumerate() {
        if idx > 0 {
            ui.add_space(HOME_STREAM_GAP);
        }
        match block {
            HomeBlock::Grid(items) => {
                draw_home_grid_block(
                    ui,
                    items,
                    avail_w,
                    card_ctx,
                    thumbs.as_deref_mut(),
                    pal,
                    acts,
                );
            }
            HomeBlock::ShortsShelf { title, videos } => {
                let sidx = *shelf_counter;
                *shelf_counter += 1;
                draw_home_shorts_shelf_salted(
                    ui,
                    sidx,
                    title,
                    videos,
                    avail_w,
                    thumbs.as_deref_mut(),
                    pal,
                    acts,
                    salt,
                );
            }
            HomeBlock::Shelf { title, blocks } => {
                if !title.trim().is_empty() {
                    ui.label(
                        RichText::new(*title)
                            .size(19.0)
                            .strong()
                            .color(ui.visuals().text_color()),
                    );
                    ui.add_space(12.0);
                }
                draw_home_blocks_salted(
                    ui,
                    blocks,
                    avail_w,
                    card_ctx,
                    thumbs.as_deref_mut(),
                    pal,
                    acts,
                    shelf_counter,
                    salt,
                );
            }
        }
    }
}

pub(super) fn skeleton_home_mixed(ui: &mut Ui, avail_w: f32, rows: usize) {
    let (cols, card_w) = home_video_grid_metrics(avail_w);
    let thumb_h = (card_w * 9.0 / 16.0).round();
    let card_h = thumb_h + HOME_CARD_TEXT_GAP + HOME_GRID_META_H;
    let base = ui.visuals().faint_bg_color;
    for row in 0..rows {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = HOME_GRID_GAP_X;
            for col in 0..cols {
                let (rect, _) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::hover());
                let p = shimmer_color(
                    ui,
                    base,
                    shimmer_phase(ui, (row * cols + col) as f32 * 0.12),
                );
                let thumb = Rect::from_min_size(rect.min, vec2(card_w, thumb_h));
                ui.painter()
                    .rect_filled(thumb, CornerRadius::same(HOME_THUMB_RADIUS as u8), p);
                let av = Rect::from_min_size(
                    pos2(thumb.left(), thumb.bottom() + HOME_CARD_TEXT_GAP),
                    vec2(HOME_AVATAR_SIZE, HOME_AVATAR_SIZE),
                );
                ui.painter()
                    .circle_filled(av.center(), HOME_AVATAR_SIZE * 0.5, p);
                let lx = av.right() + 11.0;
                let lw = (card_w - HOME_AVATAR_SIZE - 11.0).max(40.0);
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(lx, av.top() + 2.0), vec2(lw * 0.92, 13.0)),
                    4,
                    p,
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(lx, av.top() + 22.0), vec2(lw * 0.62, 11.0)),
                    4,
                    p,
                );
            }
        });
        if row + 1 < rows {
            ui.add_space(HOME_GRID_GAP_Y);
        }
    }
}

pub fn draw_home_feed_page(
    ui: &mut Ui,
    props: &HomeFeedProps<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    draw_home_feed_page_salted(ui, "home", props, scroll_y, pending_scroll_y, thumbs, acts);
}

/// FP4.5D.11A.2E: sidebar discovery categories (Music, Gaming, Live, Podcasts)
/// reuse the approved Home mixed-feed renderer with a per-category id salt so
/// each category keeps its own scroll, chip-strip, Shorts-shelf and auto-load state.
pub fn draw_category_feed_page(
    ui: &mut Ui,
    tab: BrowseTab,
    props: &HomeFeedProps<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    draw_home_feed_page_salted(
        ui,
        tab.label(),
        props,
        scroll_y,
        pending_scroll_y,
        thumbs,
        acts,
    );
}

fn draw_home_feed_page_salted(
    ui: &mut Ui,
    salt: &str,
    props: &HomeFeedProps<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let pal = home_palette(ui);
    let total_w = ui.available_width();
    let horiz_pad = if total_w < 640.0 { 16.0 } else { 24.0 };

    let use_mixed = !props.entries.is_empty();
    let has_items = use_mixed || !props.legacy_cards.is_empty();

    if props.guest_empty
        && !props.loading
        && !has_items
        && !props.pagination_failed
        && props.feed_note.is_none()
    {
        *scroll_y = 0.0;
        super::guest_welcome::draw_guest_welcome(ui);
        return;
    }

    // Sticky single-line category strip above the scrollable feed body.
    draw_home_topic_strip(
        ui,
        props.topic_chips,
        props.loading,
        horiz_pad,
        &pal,
        acts,
        salt,
    );

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(("home-mixed-feed-scroll", salt))
        .auto_shrink([false, false]);
    if let Some(y) = pending_scroll_y {
        scroll = scroll.vertical_scroll_offset(y.max(0.0));
    }

    let out = scroll.show(ui, |ui| {
        let vw = ui.available_width();
        let container_w = vw.min(HOME_MAX_WIDTH);
        let side_pad = ((vw - container_w) * 0.5).max(0.0) + horiz_pad;
        let inner_w = (container_w - horiz_pad * 2.0).max(200.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(side_pad);
            ui.vertical(|ui| {
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);
                ui.add_space(18.0);

                if let Some(note) = props.feed_note {
                    ui.label(
                        RichText::new(note)
                            .size(12.0)
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(10.0);
                }

                if props.loading && !has_items {
                    skeleton_home_mixed(ui, inner_w, 2);
                } else if !has_items {
                    egui::Frame::NONE
                        .fill(ui.visuals().faint_bg_color)
                        .stroke(ui.visuals().window_stroke)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(20, 18))
                        .show(ui, |ui| {
                            ui.label(RichText::new("No videos to show").size(16.0).strong());
                            ui.add_space(3.0);
                            ui.weak("Check your filters or refresh this feed.");
                        });
                } else {
                    let fade = design::timed_appear(
                        ui,
                        egui::Id::unique(("home-mixed-content-appear", salt)),
                        CONTENT_FADE_SECS,
                    );
                    if fade < 1.0 {
                        ui.multiply_opacity(fade);
                    }
                    let mut shelf_counter = 0usize;
                    if use_mixed {
                        let blocks = group_home_entries(props.entries);
                        draw_home_blocks_salted(
                            ui,
                            &blocks,
                            inner_w,
                            props.card_ctx,
                            Some(thumbs),
                            &pal,
                            acts,
                            &mut shelf_counter,
                            salt,
                        );
                    } else {
                        // Offline cache fallback: render legacy video cards in grid.
                        let legacy_items: Vec<HomeGridItem<'_>> =
                            props.legacy_cards.iter().map(HomeGridItem::Video).collect();
                        draw_home_grid_block(
                            ui,
                            &legacy_items,
                            inner_w,
                            props.card_ctx,
                            Some(thumbs),
                            &pal,
                            acts,
                        );
                    }

                    // Footer: spinner while loading, Retry ONLY on failure, subtle end label.
                    ui.add_space(20.0);
                    let (fr, _) = ui.allocate_exact_size(vec2(inner_w, 44.0), Sense::hover());
                    if ui.is_rect_visible(fr) {
                        let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(fr).layout(
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                        ));
                        if props.loading || props.in_flight {
                            fui.horizontal(|ui| {
                                ui.spinner();
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("Loading more…")
                                        .size(12.5)
                                        .color(ui.visuals().weak_text_color()),
                                );
                            });
                        } else if props.pagination_failed {
                            fui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Couldn't load more videos.")
                                        .size(12.5)
                                        .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(8.0);
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("Retry").size(12.5))
                                            .corner_radius(CornerRadius::same(8))
                                            .min_size(vec2(64.0, 28.0)),
                                    )
                                    .clicked()
                                {
                                    acts.push(UiAction::RetryBrowse);
                                }
                            });
                        } else if props.continuation.is_none() && !props.guest_more {
                            fui.painter().text(
                                fr.center(),
                                Align2::CENTER_CENTER,
                                "End of feed",
                                FontId::proportional(12.0),
                                ui.visuals().weak_text_color(),
                            );
                        }
                    }
                }

                ui.add_space(24.0);
            });
            ui.add_space(side_pad);
        });
    });

    let offset_y = out.state.clamped_offset().y;
    *scroll_y = offset_y;
    let remaining = out.content_size.y - (offset_y + out.inner_rect.height());
    // More public pages (a genuine continuation token) or more personalized
    // guest pages (the guest pagination session) both auto-load near the
    // bottom; the cooldown key is the public token or the stable guest key.
    let more_available = props.continuation.is_some() || props.guest_more;
    if has_items
        && more_available
        && !props.pagination_failed
        && !props.loading
        && !props.in_flight
        && remaining <= HOME_AUTO_LOAD_PX
    {
        let auto_token = props.continuation.unwrap_or("guest-feed");
        let auto_id = egui::Id::unique(("fp45d11a2a-home-auto-load", salt));
        let now = ui.input(|i| i.time);
        let prev = ui.ctx().data(|d| d.get_temp::<(String, f64)>(auto_id));
        let cooled_down = prev
            .as_ref()
            .is_none_or(|(last, at)| last != auto_token || (now - *at) >= 2.0);
        if cooled_down {
            ui.ctx()
                .data_mut(|d| d.insert_temp(auto_id, (auto_token.to_owned(), now)));
            acts.push(UiAction::LoadMoreBrowse);
        }
    }

    draw_card_action_menu(ui.ctx(), "home", props.card_ctx, acts);
    draw_search_link_menu(ui.ctx(), acts);
}

// ---------------------------------------------------------------------------
// Unit tests (FP4.5D.11A.2A)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{FeedShelf, ShortsShelf};

    fn vid(id: &str) -> VideoCard {
        VideoCard {
            id: id.into(),
            title: format!("Video {id}"),
            channel: "Channel".into(),
            channel_id: "UC1234567890123456789012".into(),
            meta: "10K views".into(),
            duration: "10:00".into(),
            ..Default::default()
        }
    }

    fn short_card(id: &str) -> VideoCard {
        VideoCard {
            id: id.into(),
            title: format!("Short {id}"),
            meta: "50K views".into(),
            is_short: true,
            ..Default::default()
        }
    }

    fn pl_link(id: &str) -> DiscoveryLink {
        DiscoveryLink {
            title: format!("Playlist {id}"),
            target: RemoteTarget::Playlist(id.into()),
            owner: "Owner".into(),
            video_count: "12 videos".into(),
            thumb_url: String::new(),
        }
    }

    fn ch_link(id: &str) -> DiscoveryLink {
        DiscoveryLink {
            title: format!("Chan {id}"),
            target: RemoteTarget::Channel(id.into()),
            owner: "@chan".into(),
            video_count: "100K subscribers".into(),
            thumb_url: String::new(),
        }
    }

    fn a11y_label_center(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
        out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes.iter().find_map(|(_, n)| {
                (n.label() == Some(label)).then_some(n.bounds()?).map(|b| {
                    pos2(
                        (b.x0 as f32 + b.x1 as f32) * 0.5,
                        (b.y0 as f32 + b.y1 as f32) * 0.5,
                    )
                })
            })
        })
    }

    fn a11y_labels(out: &egui::FullOutput) -> Vec<String> {
        out.platform_output
            .accesskit_update
            .as_ref()
            .map(|u| {
                u.nodes
                    .iter()
                    .filter_map(|(_, n)| n.label().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn has_rendered_text(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
        fn visit(shape: &egui::Shape, needle: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.job.text.contains(needle),
                egui::Shape::Vec(vs) => vs.iter().any(|s| visit(s, needle)),
                _ => false,
            }
        }
        shapes.iter().any(|cs| visit(&cs.shape, needle))
    }

    fn test_ctx_and_thumbs() -> (
        egui::Context,
        tokio::runtime::Runtime,
        crate::thumbs::ThumbCache,
    ) {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let thumbs = crate::thumbs::ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        (ctx, rt, thumbs)
    }

    #[test]
    fn category_feed_renders_mixed_blocks_in_order_with_chips_and_no_load_more() {
        let (ctx, _rt, mut thumbs) = test_ctx_and_thumbs();
        let card_ctx = CardViewCtx::default();
        let chips = vec![
            ChipOption {
                title: "All".into(),
                selected: true,
                continuation: Some("chip-all".into()),
                browse_params: None,
                search_params: None,
            },
            ChipOption {
                title: "Music".into(),
                selected: false,
                continuation: Some("chip-music".into()),
                browse_params: None,
                search_params: None,
            },
        ];
        let entries = vec![
            FeedEntry::Video(vid("cat_vid_0001")),
            FeedEntry::ShortsShelf(ShortsShelf {
                title: "Trending Shorts".into(),
                videos: vec![short_card("cat_short_1"), short_card("cat_short_2")],
            }),
            FeedEntry::Playlist(pl_link("PL_CAT_1")),
            FeedEntry::Mix(pl_link("RD_CAT_1")),
            FeedEntry::Channel(ch_link("UC_CAT_OUTER")),
            FeedEntry::Shelf(FeedShelf {
                title: "Featured channels".into(),
                entries: vec![FeedEntry::Channel(ch_link("UC_CAT_INNER"))],
            }),
        ];
        let props = HomeFeedProps {
            feed_note: None,
            loading: false,
            entries: &entries,
            legacy_cards: &[],
            topic_chips: &chips,
            continuation: None,
            in_flight: false,
            pagination_failed: false,
            guest_more: false,
            guest_empty: false,
            card_ctx: &card_ctx,
        };
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 2400.0));
        let mut scroll_y = 0.0;
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                draw_category_feed_page(
                    ui,
                    BrowseTab::Music,
                    &props,
                    &mut scroll_y,
                    None,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                draw_category_feed_page(
                    ui,
                    BrowseTab::Music,
                    &props,
                    &mut scroll_y,
                    None,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();
        let labels = a11y_labels(&out);
        for expected in [
            "All",
            "Music",
            "Video cat_vid_0001",
            "Short cat_short_1",
            "Short cat_short_2",
            "Playlist PL_CAT_1",
            "Playlist RD_CAT_1",
            "Chan UC_CAT_OUTER",
            "Chan UC_CAT_INNER",
        ] {
            assert!(
                labels.iter().any(|l| l == expected),
                "category feed missing {expected:?}; labels={labels:?}"
            );
        }
        for heading in ["Trending Shorts", "Featured channels"] {
            assert!(
                has_rendered_text(&out.shapes, heading),
                "category feed missing heading {heading:?}"
            );
        }
        assert!(!labels.iter().any(|l| l == "Load More" || l == "Load more"));
        assert!(!labels.iter().any(|l| l == "Channels and Playlists"));
        assert!(!acts.iter().any(|a| matches!(a, UiAction::LoadMoreBrowse)));

        let y = |label: &str| {
            a11y_label_center(&out, label)
                .unwrap_or_else(|| panic!("label {label:?} has no bounds"))
                .y
        };
        assert!(y("Video cat_vid_0001") < y("Short cat_short_1"));
        assert!((y("Short cat_short_1") - y("Short cat_short_2")).abs() < 1.0);
        assert!(y("Short cat_short_1") < y("Playlist PL_CAT_1"));
        assert!((y("Playlist PL_CAT_1") - y("Playlist RD_CAT_1")).abs() < 1.0);
        assert!(y("Playlist PL_CAT_1") < y("Chan UC_CAT_OUTER"));
        assert!(y("Chan UC_CAT_OUTER") < y("Chan UC_CAT_INNER"));
    }

    #[test]
    fn category_feed_retry_only_on_failure_and_explicit_retry_action() {
        let (ctx, _rt, mut thumbs) = test_ctx_and_thumbs();
        let card_ctx = CardViewCtx::default();
        let entries = vec![FeedEntry::Video(vid("cat_retry_01"))];
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
        let mut scroll_y = 0.0;
        let make_props = |failed: bool| HomeFeedProps {
            feed_note: None,
            loading: false,
            entries: &entries,
            legacy_cards: &[],
            topic_chips: &[],
            continuation: Some("cat-tok"),
            in_flight: false,
            pagination_failed: failed,
            guest_more: false,
            guest_empty: false,
            card_ctx: &card_ctx,
        };

        // Healthy continuation: bottom proximity triggers automatic loading, no Retry.
        let ok_props = make_props(false);
        let mut ok_acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                draw_category_feed_page(
                    ui,
                    BrowseTab::Music,
                    &ok_props,
                    &mut scroll_y,
                    None,
                    &mut thumbs,
                    &mut ok_acts,
                );
            },
        );
        out.textures_delta.clear();
        let ok_labels = a11y_labels(&out);
        assert!(
            ok_acts
                .iter()
                .any(|a| matches!(a, UiAction::LoadMoreBrowse)),
            "expected automatic LoadMoreBrowse, got {ok_acts:?}"
        );
        assert!(!ok_labels.iter().any(|l| l == "Retry"));

        // Failed continuation: Retry shown, automatic loading paused.
        let fail_props = make_props(true);
        let mut fail_acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                draw_category_feed_page(
                    ui,
                    BrowseTab::Music,
                    &fail_props,
                    &mut scroll_y,
                    None,
                    &mut thumbs,
                    &mut fail_acts,
                );
            },
        );
        out.textures_delta.clear();
        let fail_labels = a11y_labels(&out);
        assert!(fail_labels.iter().any(|l| l == "Retry"));
        assert!(fail_acts.is_empty(), "auto-load must pause: {fail_acts:?}");

        // Clicking Retry emits the explicit RetryBrowse action (not LoadMoreBrowse).
        let retry_pos = a11y_label_center(&out, "Retry").expect("Retry button missing");
        for evs in [
            vec![
                egui::Event::PointerMoved(retry_pos),
                egui::Event::PointerButton {
                    pos: retry_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![egui::Event::PointerButton {
                pos: retry_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ] {
            let mut click_out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: evs,
                    ..Default::default()
                },
                |ui| {
                    draw_category_feed_page(
                        ui,
                        BrowseTab::Music,
                        &fail_props,
                        &mut scroll_y,
                        None,
                        &mut thumbs,
                        &mut fail_acts,
                    );
                },
            );
            click_out.textures_delta.clear();
        }
        assert!(
            fail_acts.iter().any(|a| matches!(a, UiAction::RetryBrowse)),
            "expected RetryBrowse, got {fail_acts:?}"
        );
        assert!(
            !fail_acts
                .iter()
                .any(|a| matches!(a, UiAction::LoadMoreBrowse)),
            "Retry must not emit automatic LoadMoreBrowse: {fail_acts:?}"
        );
    }

    #[test]
    fn category_feed_legacy_cache_fallback_renders_cards_and_note() {
        let (ctx, _rt, mut thumbs) = test_ctx_and_thumbs();
        let card_ctx = CardViewCtx::default();
        let cached_cards = vec![vid("legacy_cat_01")];
        let props = HomeFeedProps {
            feed_note: Some("Showing cached Music feed while checking for updates."),
            loading: false,
            entries: &[],
            legacy_cards: &cached_cards,
            topic_chips: &[],
            continuation: None,
            in_flight: false,
            pagination_failed: false,
            guest_more: false,
            guest_empty: false,
            card_ctx: &card_ctx,
        };
        let mut scroll_y = 0.0;
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                draw_category_feed_page(
                    ui,
                    BrowseTab::Music,
                    &props,
                    &mut scroll_y,
                    None,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();
        let labels = a11y_labels(&out);
        assert!(labels.iter().any(|l| l == "Video legacy_cat_01"));
        assert!(has_rendered_text(
            &out.shapes,
            "Showing cached Music feed while checking for updates."
        ));
        assert!(!has_rendered_text(&out.shapes, "No videos to show"));
    }

    #[test]
    fn category_feed_salts_auto_load_and_scroll_state_per_category() {
        let (ctx, _rt, mut thumbs) = test_ctx_and_thumbs();
        let card_ctx = CardViewCtx::default();
        let entries = vec![FeedEntry::Video(vid("cat_salt_0001"))];
        let props = HomeFeedProps {
            feed_note: None,
            loading: false,
            entries: &entries,
            legacy_cards: &[],
            topic_chips: &[],
            continuation: Some("shared-tok"),
            in_flight: false,
            pagination_failed: false,
            guest_more: false,
            guest_empty: false,
            card_ctx: &card_ctx,
        };
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
        let mut scroll_y = 0.0;
        let mut draw = |ui: &mut Ui,
                        tab: Option<BrowseTab>,
                        thumbs: &mut crate::thumbs::ThumbCache,
                        acts: &mut Vec<UiAction>| {
            if let Some(tab) = tab {
                draw_category_feed_page(ui, tab, &props, &mut scroll_y, None, thumbs, acts);
            } else {
                draw_home_feed_page(ui, &props, &mut scroll_y, None, thumbs, acts);
            }
        };

        // Home latches its auto-load attempt for "shared-tok".
        let mut home_acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| draw(ui, None, &mut thumbs, &mut home_acts),
        );
        out.textures_delta.clear();
        assert!(
            home_acts
                .iter()
                .any(|a| matches!(a, UiAction::LoadMoreBrowse)),
            "Home must auto-load: {home_acts:?}"
        );

        // Music has its own salt, so the same token still triggers once there.
        let mut music_acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| draw(ui, Some(BrowseTab::Music), &mut thumbs, &mut music_acts),
        );
        out.textures_delta.clear();
        assert!(
            music_acts
                .iter()
                .any(|a| matches!(a, UiAction::LoadMoreBrowse)),
            "Music must auto-load independently of Home: {music_acts:?}"
        );

        // Second Music frame with the same token stays latched (no loop).
        let mut repeat_acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| draw(ui, Some(BrowseTab::Music), &mut thumbs, &mut repeat_acts),
        );
        out.textures_delta.clear();
        assert!(
            !repeat_acts
                .iter()
                .any(|a| matches!(a, UiAction::LoadMoreBrowse)),
            "same-token auto-load must be cooled down: {repeat_acts:?}"
        );
    }

    #[test]
    fn groups_mixed_entries_preserving_order_and_shelf_boundaries() {
        let entries = vec![
            FeedEntry::Video(vid("v1")),
            FeedEntry::Live(vid("l1")),
            FeedEntry::Playlist(pl_link("PL1")),
            FeedEntry::Short(short_card("s1")),
            FeedEntry::Short(short_card("s2")),
            FeedEntry::Mix(pl_link("RD1")),
            FeedEntry::ShortsShelf(ShortsShelf {
                title: "Trending Shorts".into(),
                videos: vec![short_card("s3"), short_card("s4")],
            }),
            FeedEntry::Channel(ch_link("UC1111111111111111111111")),
            FeedEntry::Shelf(FeedShelf {
                title: "Featured".into(),
                entries: vec![
                    FeedEntry::Video(vid("v2")),
                    FeedEntry::Short(short_card("s5")),
                ],
            }),
        ];
        let blocks = group_home_entries(&entries);
        assert_eq!(blocks.len(), 6);
        match &blocks[0] {
            HomeBlock::Grid(items) => {
                assert_eq!(items.len(), 3);
                assert!(matches!(items[0], HomeGridItem::Video(v) if v.id == "v1"));
                assert!(matches!(items[1], HomeGridItem::Video(v) if v.id == "l1"));
                assert!(matches!(items[2], HomeGridItem::Playlist(p) if p.title == "Playlist PL1"));
            }
            other => panic!("expected grid, got {other:?}"),
        }
        match &blocks[1] {
            HomeBlock::ShortsShelf { title, videos } => {
                assert_eq!(*title, "Shorts");
                assert_eq!(videos.len(), 2);
                assert_eq!(videos[0].id, "s1");
                assert_eq!(videos[1].id, "s2");
            }
            other => panic!("expected loose Shorts shelf, got {other:?}"),
        }
        assert!(matches!(
            &blocks[2],
            HomeBlock::Grid(items) if matches!(items.as_slice(), [HomeGridItem::Mix(_)])
        ));
        match &blocks[3] {
            HomeBlock::ShortsShelf { title, videos } => {
                assert_eq!(*title, "Trending Shorts");
                assert_eq!(videos.len(), 2);
                assert_eq!(videos[0].id, "s3");
            }
            other => panic!("expected explicit Shorts shelf, got {other:?}"),
        }
        assert!(matches!(
            &blocks[4],
            HomeBlock::Grid(items) if matches!(items.as_slice(), [HomeGridItem::Channel(_)])
        ));
        match &blocks[5] {
            HomeBlock::Shelf { title, blocks } => {
                assert_eq!(*title, "Featured");
                assert_eq!(blocks.len(), 2);
            }
            other => panic!("expected non-Shorts Shelf, got {other:?}"),
        }
    }

    #[test]
    fn responsive_video_grid_and_shorts_breakpoints_match_spec() {
        assert_eq!(home_video_grid_metrics(1200.0).0, 3);
        assert_eq!(home_video_grid_metrics(960.0).0, 3);
        assert_eq!(home_video_grid_metrics(959.0).0, 2);
        assert_eq!(home_video_grid_metrics(640.0).0, 2);
        assert_eq!(home_video_grid_metrics(639.0).0, 1);

        assert_eq!(home_shorts_shelf_metrics(1400.0).0, 5);
        assert_eq!(home_shorts_shelf_metrics(1000.0).0, 4);
        assert_eq!(home_shorts_shelf_metrics(700.0).0, 3);
        assert_eq!(home_shorts_shelf_metrics(400.0).0, 2);
        assert_eq!(home_shorts_shelf_metrics(260.0).0, 1);
    }

    #[test]
    fn shorts_svg_mesh_is_valid_non_empty_and_zero_background() {
        let m = shorts_red_mesh();
        assert!(m.pts.len() >= 50);
        assert_eq!(m.tris.len(), m.pts.len() - 2);
        let area: f32 = m
            .tris
            .iter()
            .map(|&[a, b, c]| cross2(m.pts[a], m.pts[b], m.pts[c]).abs() * 0.5)
            .sum();
        assert!(area > 230.0 && area < 245.0, "unexpected area {area}");
    }

    #[test]
    fn home_feed_ui_renders_no_clutter_handles_offline_fallback_and_playlist_mix_nav() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs =
            crate::thumbs::ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let card_ctx = CardViewCtx::default();
        let chips = vec![
            ChipOption {
                title: "All".into(),
                selected: true,
                continuation: Some("tok-all".into()),
                browse_params: None,
                search_params: None,
            },
            ChipOption {
                title: "Music".into(),
                selected: false,
                continuation: Some("tok-music".into()),
                browse_params: None,
                search_params: None,
            },
        ];
        let entries = vec![
            FeedEntry::Video(vid("vid00000001")),
            FeedEntry::Playlist(pl_link("PL_TEST_1")),
            FeedEntry::Mix(pl_link("RD_TEST_1")),
        ];
        let mut scroll_y = 0.0;
        let mut acts = Vec::new();
        let props = HomeFeedProps {
            feed_note: None,
            loading: false,
            entries: &entries,
            legacy_cards: &[],
            topic_chips: &chips,
            continuation: None,
            in_flight: false,
            pagination_failed: false,
            guest_more: false,
            guest_empty: false,
            card_ctx: &card_ctx,
        };
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            draw_home_feed_page(ui, &props, &mut scroll_y, None, &mut thumbs, &mut acts);
        });
        out.textures_delta.clear();
        let labels: Vec<String> = out
            .platform_output
            .accesskit_update
            .as_ref()
            .map(|u| {
                u.nodes
                    .iter()
                    .filter_map(|(_, n)| n.label().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        // Removed clutter sections must not appear.
        assert!(!labels.iter().any(|l| l.contains("Continue Watching")));
        assert!(!labels.iter().any(|l| l.contains("Local Subscriptions")));
        assert!(!labels.iter().any(|l| l.contains("Channels and playlists")));
        assert!(!labels.iter().any(|l| l == "Load more"));
        // Categories stay on one horizontal row.
        assert!(labels.iter().any(|l| l == "All"));
        assert!(labels.iter().any(|l| l == "Music"));
        assert!(labels.iter().any(|l| l == "Playlist PL_TEST_1"));
        assert!(labels.iter().any(|l| l == "Playlist RD_TEST_1"));
        // No overflow arrows when chips easily fit inside 1280 px.
        assert!(!labels.iter().any(|l| l.contains("Scroll categories")));

        // Clicking Music chip emits ApplyChip.
        let music_pos = out
            .platform_output
            .accesskit_update
            .as_ref()
            .and_then(|u| {
                u.nodes.iter().find_map(|(_, n)| {
                    (n.label() == Some("Music"))
                        .then_some(n.bounds()?)
                        .map(|b| {
                            pos2(
                                (b.x0 as f32 + b.x1 as f32) * 0.5,
                                (b.y0 as f32 + b.y1 as f32) * 0.5,
                            )
                        })
                })
            })
            .expect("Music chip missing");
        for evs in [
            vec![
                egui::Event::PointerMoved(music_pos),
                egui::Event::PointerButton {
                    pos: music_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![egui::Event::PointerButton {
                pos: music_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ] {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
                    events: evs,
                    ..Default::default()
                },
                |ui| draw_home_feed_page(ui, &props, &mut scroll_y, None, &mut thumbs, &mut acts),
            );
            o.textures_delta.clear();
        }
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::ApplyChip(c) if c.title == "Music")),
            "expected ApplyChip(Music), got {acts:?}"
        );
        acts.clear();

        // Clicking Playlist emits OpenRemote(Playlist), not OpenWatch/Enqueue.
        let pl_pos = out
            .platform_output
            .accesskit_update
            .as_ref()
            .and_then(|u| {
                u.nodes.iter().find_map(|(_, n)| {
                    (n.label() == Some("Playlist PL_TEST_1"))
                        .then_some(n.bounds()?)
                        .map(|b| {
                            pos2(
                                (b.x0 as f32 + b.x1 as f32) * 0.5,
                                (b.y0 as f32 + b.y1 as f32) * 0.5,
                            )
                        })
                })
            })
            .expect("Playlist card missing");
        for evs in [
            vec![
                egui::Event::PointerMoved(pl_pos),
                egui::Event::PointerButton {
                    pos: pl_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![egui::Event::PointerButton {
                pos: pl_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ] {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
                    events: evs,
                    ..Default::default()
                },
                |ui| draw_home_feed_page(ui, &props, &mut scroll_y, None, &mut thumbs, &mut acts),
            );
            o.textures_delta.clear();
        }
        assert!(
            acts.contains(&UiAction::OpenRemote(RemoteTarget::Playlist(
                "PL_TEST_1".into()
            ))),
            "expected OpenRemote(PL_TEST_1), got {acts:?}"
        );

        // Offline fallback: empty entries renders legacy_cards without crashing.
        let fallback_cards = vec![vid("legacy00001")];
        let fallback_props = HomeFeedProps {
            feed_note: Some("Offline cached feed"),
            loading: false,
            entries: &[],
            legacy_cards: &fallback_cards,
            topic_chips: &[],
            continuation: None,
            in_flight: false,
            pagination_failed: false,
            guest_more: false,
            guest_empty: false,
            card_ctx: &card_ctx,
        };
        let mut fb_acts = Vec::new();
        let mut fb_out = ctx.run_ui(raw, |ui| {
            draw_home_feed_page(
                ui,
                &fallback_props,
                &mut scroll_y,
                None,
                &mut thumbs,
                &mut fb_acts,
            );
        });
        fb_out.textures_delta.clear();
        let fb_labels: Vec<String> = fb_out
            .platform_output
            .accesskit_update
            .as_ref()
            .map(|u| {
                u.nodes
                    .iter()
                    .filter_map(|(_, n)| n.label().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        assert!(fb_labels.iter().any(|l| l == "Video legacy00001"));
    }

    #[test]
    fn retry_button_appears_only_on_pagination_failure() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs =
            crate::thumbs::ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let card_ctx = CardViewCtx::default();
        let entries = vec![FeedEntry::Video(vid("vid00000002"))];
        let mut scroll_y = 0.0;
        let mut run = |failed: bool, thumbs: &mut crate::thumbs::ThumbCache| {
            let props = HomeFeedProps {
                feed_note: None,
                loading: false,
                entries: &entries,
                legacy_cards: &[],
                topic_chips: &[],
                continuation: Some("next-tok"),
                in_flight: false,
                pagination_failed: failed,
                guest_more: false,
                guest_empty: false,
                card_ctx: &card_ctx,
            };
            let mut acts = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))),
                    ..Default::default()
                },
                |ui| draw_home_feed_page(ui, &props, &mut scroll_y, None, thumbs, &mut acts),
            );
            out.textures_delta.clear();
            let labels: Vec<String> = out
                .platform_output
                .accesskit_update
                .as_ref()
                .map(|u| {
                    u.nodes
                        .iter()
                        .filter_map(|(_, n)| n.label().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            (labels, acts)
        };
        let (ok_labels, _) = run(false, &mut thumbs);
        assert!(!ok_labels.iter().any(|l| l == "Retry"));
        let (fail_labels, _) = run(true, &mut thumbs);
        assert!(fail_labels.iter().any(|l| l == "Retry"));
    }

    #[test]
    fn home_topic_strip_has_no_bottom_divider_and_clips_no_chips_or_cards() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs =
            crate::thumbs::ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let card_ctx = CardViewCtx::default();
        let chips: Vec<ChipOption> = [
            "All",
            "Bhavya Gandhi",
            "Music",
            "Live",
            "Mixes",
            "Johny Lever",
            "Rajpal Yadav",
            "Akshay Kumar",
            "ACP Pradyuman",
            "Satsang",
            "Ajay Devgn",
            "Variety shows",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, title)| ChipOption {
            title: title.into(),
            selected: i == 0,
            continuation: Some(format!("tok-{i}")),
            browse_params: None,
            search_params: None,
        })
        .collect();
        let entries = vec![FeedEntry::Video(vid("vid00000003"))];
        let mut scroll_y = 0.0;
        let props = HomeFeedProps {
            feed_note: None,
            loading: false,
            entries: &entries,
            legacy_cards: &[],
            topic_chips: &chips,
            continuation: None,
            in_flight: false,
            pagination_failed: false,
            guest_more: false,
            guest_empty: false,
            card_ctx: &card_ctx,
        };
        let raw = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))),
            ..Default::default()
        };
        // Two frames so the strip measures chip overflow and paints the chevron arrow.
        let mut out = ctx.run_ui(raw(), |ui| {
            let mut acts = Vec::new();
            draw_home_feed_page(ui, &props, &mut scroll_y, None, &mut thumbs, &mut acts);
        });
        out.textures_delta.clear();
        let mut out = ctx.run_ui(raw(), |ui| {
            let mut acts = Vec::new();
            draw_home_feed_page(ui, &props, &mut scroll_y, None, &mut thumbs, &mut acts);
        });
        out.textures_delta.clear();

        // No full-width horizontal divider line under the category chip strip.
        let has_strip_divider = out.shapes.iter().any(|cs| match &cs.shape {
            egui::Shape::LineSegment { points, .. } => {
                (points[0].y - points[1].y).abs() < 0.5 && (points[1].x - points[0].x).abs() > 500.0
            }
            _ => false,
        });
        assert!(
            !has_strip_divider,
            "unexpected horizontal divider line under Home category strip"
        );

        let bounds_of = |label: &str| {
            out.platform_output.accesskit_update.as_ref().and_then(|u| {
                u.nodes.iter().find_map(|(_, n)| {
                    (n.label() == Some(label))
                        .then_some(n.bounds()?)
                        .map(|b| (b.y0 as f32, b.y1 as f32))
                })
            })
        };
        let (chip_y0, chip_y1) = bounds_of("All").expect("All chip missing");
        let (arrow_y0, arrow_y1) =
            bounds_of("Scroll categories right").expect("overflow chevron arrow missing");
        let (card_y0, _) = bounds_of("Video vid00000003").expect("video card missing");

        assert!(
            (chip_y1 - chip_y0 - HOME_CHIP_HEIGHT).abs() < 0.5,
            "chip height mismatch: {chip_y0}..{chip_y1}"
        );
        let chip_cy = (chip_y0 + chip_y1) * 0.5;
        let arrow_cy = (arrow_y0 + arrow_y1) * 0.5;
        assert!(
            (chip_cy - arrow_cy).abs() < 1.0,
            "chip center ({chip_cy}) misaligned with chevron center ({arrow_cy})"
        );
        assert!(
            chip_y0 >= 0.0 && chip_y1 <= HOME_STRIP_MIN_H,
            "chip ({chip_y0}..{chip_y1}) escapes strip (0..{HOME_STRIP_MIN_H})"
        );
        assert!(
            card_y0 > HOME_STRIP_MIN_H,
            "video card top ({card_y0}) overlaps strip bottom ({HOME_STRIP_MIN_H})"
        );
    }

    #[test]
    fn part_c_welcome_screen_only_when_empty_settled_without_errors() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let card_ctx = CardViewCtx::default();
        let sample = vec![FeedEntry::Video(vid("vid00000001"))];

        let has_welcome = |out: &egui::FullOutput| {
            out.shapes.iter().any(|s| {
                matches!(
                    &s.shape,
                    egui::Shape::Text(t)
                        if t.galley.job.text.contains(super::super::guest_welcome::WELCOME_HEADING)
                )
            })
        };

        let mut render = |guest_empty: bool,
                          loading: bool,
                          entries: &[FeedEntry],
                          failed: bool,
                          note: Option<&str>| {
            let ctx = egui::Context::default();
            let props = HomeFeedProps {
                feed_note: note,
                loading,
                entries,
                legacy_cards: &[],
                topic_chips: &[],
                continuation: None,
                in_flight: false,
                pagination_failed: failed,
                guest_more: false,
                guest_empty,
                card_ctx: &card_ctx,
            };
            let mut scroll_y = 0.0;
            let mut acts = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        draw_home_feed_page(
                            ui,
                            &props,
                            &mut scroll_y,
                            None,
                            &mut thumbs,
                            &mut acts,
                        );
                    });
                },
            );
            out.textures_delta.clear();
            has_welcome(&out)
        };

        // True empty signed-out Home shows welcome screen.
        assert!(render(true, false, &[], false, None));
        // Loading, errors, offline notices, valid items, and signed-in/non-empty never show it.
        assert!(!render(true, true, &[], false, None));
        assert!(!render(true, false, &[], true, None));
        assert!(!render(
            true,
            false,
            &[],
            false,
            Some("Offline cached feed")
        ));
        assert!(!render(true, false, &sample, false, None));
        assert!(!render(false, false, &[], false, None));
    }
}
