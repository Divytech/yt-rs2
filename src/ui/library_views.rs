use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui::{self, RichText, ScrollArea, Ui};

use crate::mpv::AudioDeviceEntry;
use crate::platform::events::PlatformCapabilities;
use crate::storage::models::CollectionMove;
use crate::storage::{
    AutoplayPolicy, BackupSummary, COLLECTION_PAGE_SIZE, CloseBehavior, CollectionItem,
    CollectionKind, CollectionSummary, GlobalConfig, HistoryEntry, LocalSubscription,
    ProfileSummary, SearchHistoryItem, StorageStats, SubFeedItem,
};
use crate::thumbs::ThumbCache;

use super::components::CardViewCtx;
use super::helpers::{LibraryFormState, LibrarySection, UiAction};

pub struct LibraryPageProps<'a> {
    pub section: LibrarySection,
    pub active_profile_id: i64,
    pub profiles: &'a [ProfileSummary],
    pub private_mode: bool,
    pub record_watch_history: bool,
    pub record_search_history: bool,
    pub auto_resume: bool,
    pub ready: bool,
    pub storage_failed: bool,
    pub history_retention_days: Option<u32>,
    pub search_history_limit: usize,
    pub background_playback: bool,
    pub ryd_enabled: bool,
    pub dearrow_enabled: bool,
    pub persist_queue: bool,
    pub autoplay_policy: AutoplayPolicy,
    pub hide_shorts: bool,
    pub hide_watched: bool,
    pub hide_upcoming: bool,
    pub blocked_channels: &'a [String],
    pub blocked_keywords: &'a [String],
    pub watched_ids: &'a HashSet<String>,
    pub global_cfg: &'a GlobalConfig,
    pub history_items: &'a [HistoryEntry],
    pub history_has_next: bool,
    pub history_loading: bool,
    pub history_load_failed: bool,
    pub history_next_offset: usize,
    pub search_history: &'a [SearchHistoryItem],
    pub subscriptions: &'a [LocalSubscription],
    pub sub_feed: &'a [SubFeedItem],
    pub sub_refreshing: bool,
    pub collections: &'a [CollectionSummary],
    pub active_collection_id: Option<i64>,
    pub collection_items: &'a [CollectionItem],
    pub collection_has_next: bool,
    pub collection_loading: bool,
    pub collection_load_failed: bool,
    pub collection_next_offset: usize,
    pub stats: &'a StorageStats,
    pub thumb_hit_stats: (u64, u64, u64, u64),
    pub backups: &'a [BackupSummary],
    pub exports_dir: Option<&'a PathBuf>,
    pub storage_notice: Option<&'a str>,
    pub desktop_caps: PlatformCapabilities,
    pub shortcuts: &'a [(String, String, String)],
    pub shortcut_conflicts: &'a [(String, String, String)],
    pub rebinding_action_id: Option<&'a str>,
    pub audio_devices: &'a [AudioDeviceEntry],
    pub selected_audio_device: &'a str,
    pub always_on_top: bool,
    pub audio_only: bool,
    pub startup_os_enabled: bool,
    pub protocol_os_registered: bool,
    pub safe_mode: bool,
    pub portable_status: &'a crate::platform::PortableStatus,
    pub update_status: Option<&'a str>,
    pub checking_updates: bool,
}

pub fn library_page(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    card_ctx: &CardViewCtx<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    if !props.ready {
        ui.label(if props.storage_failed {
            tr!(library_local_storage_is_unavailable)
        } else {
            tr!(library_loading_local_library)
        });
        return;
    }
    if !matches!(
        props.section,
        LibrarySection::Playlists
            | LibrarySection::History
            | LibrarySection::Subscriptions
            | LibrarySection::WatchLater
            | LibrarySection::Favorites
            | LibrarySection::Desktop
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.heading(props.section.label());
            if props.private_mode {
                ui.label(
                    RichText::new(tr!(library_private_session_active))
                        .size(12.0)
                        .color(ui.visuals().warn_fg_color),
                );
            }
        });
        if let Some(msg) = props.storage_notice {
            ui.label(
                RichText::new(msg)
                    .size(12.0)
                    .color(ui.visuals().hyperlink_color),
            );
        }
        ui.separator();
    }

    match props.section {
        LibrarySection::History => draw_history_section(ui, props, form, thumbs, acts),
        LibrarySection::Subscriptions => {
            draw_subscriptions_section(ui, props, form, card_ctx, thumbs, acts)
        }
        LibrarySection::Playlists => draw_playlists_section(ui, props, form, thumbs, acts),
        LibrarySection::WatchLater | LibrarySection::Favorites => {
            super::collections::draw_local_collection_section(ui, props, form, thumbs, acts);
        }
        LibrarySection::Storage => draw_storage_section(ui, props, form, acts),
        LibrarySection::Desktop => draw_desktop_section(ui, props, &mut form.settings_search, acts),
    }
}

fn draw_history_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    super::history::draw_local_history_section(ui, props, form, thumbs, acts);
    super::history::drain_pending_local_history_action(ui.ctx(), acts);
}

fn draw_subscriptions_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    card_ctx: &CardViewCtx<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    super::subscriptions::draw_local_subscriptions_section(ui, props, form, card_ctx, thumbs, acts);
}

pub(super) struct CollectionDrag {
    pub(super) collection_id: i64,
    pub(super) video_id: String,
}

// ---------- FP4.5D.6 Local Playlists Redesign (Part A only) ----------

use super::design;
use eframe::egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shadow, Stroke, vec2,
};

#[derive(Clone, Default)]
struct PlaylistViewState {
    detail_id: Option<i64>,
    open_menu: Option<PlaylistMenuState>,
    dialog: Option<PlaylistDialogState>,
    pending_create_ids: Option<HashSet<i64>>,
}

#[derive(Clone)]
struct PlaylistMenuState {
    anchor: Rect,
    opened_at: f64,
    kind: PlaylistMenuKind,
}

#[derive(Clone)]
enum PlaylistMenuKind {
    Collection(i64),
    Row {
        collection_id: i64,
        video_id: String,
        title: String,
        position: i64,
        item_count: usize,
    },
}

#[derive(Clone)]
struct PlaylistDialogState {
    opened_at: f64,
    focus_requested: bool,
    input: String,
    error: Option<String>,
    kind: PlaylistDialogKind,
}

#[derive(Clone)]
enum PlaylistDialogKind {
    Create,
    Rename {
        id: i64,
    },
    Delete {
        id: i64,
        name: String,
    },
    Transfer {
        from_id: i64,
        video_id: String,
        title: String,
        move_item: bool,
        target_id: i64,
    },
}

struct PlaylistPalette {
    text: Color32,
    muted: Color32,
    surface: Color32,
    surface_stroke: Color32,
    summary_bg: Color32,
    summary_stroke: Color32,
    stack_bg: Color32,
    stack_stroke: Color32,
    cover_empty_bg: Color32,
    cover_empty_stroke: Color32,
    cover_empty_icon: Color32,
    btn_bg: Color32,
    btn_hover: Color32,
    btn_stroke: Color32,
    btn_hover_stroke: Color32,
    primary_bg: Color32,
    primary_hover: Color32,
    primary_fg: Color32,
    danger_bg: Color32,
    danger_hover: Color32,
    danger_stroke: Color32,
    icon_fg: Color32,
    icon_hover_bg: Color32,
    input_bg: Color32,
    input_stroke: Color32,
    dashed_stroke: Color32,
    drop_accent: Color32,
}

fn playlist_palette(ui: &Ui) -> PlaylistPalette {
    let v = ui.visuals();
    let dark = v.dark_mode;
    if dark {
        PlaylistPalette {
            text: Color32::from_rgb(0xF0, 0xF3, 0xF6),
            muted: Color32::from_rgb(0xA5, 0xAD, 0xB7),
            surface: Color32::from_rgb(0x20, 0x26, 0x2E),
            surface_stroke: Color32::from_rgb(0x35, 0x40, 0x4A),
            summary_bg: Color32::from_rgb(0x22, 0x2A, 0x33),
            summary_stroke: Color32::from_rgb(0x3A, 0x44, 0x4F),
            stack_bg: Color32::from_rgb(0x41, 0x4B, 0x56),
            stack_stroke: Color32::from_rgb(0x53, 0x5E, 0x6A),
            cover_empty_bg: Color32::from_rgb(0x23, 0x2A, 0x32),
            cover_empty_stroke: Color32::from_rgb(0x3A, 0x44, 0x4D),
            cover_empty_icon: Color32::from_rgb(0x72, 0x7F, 0x8B),
            btn_bg: Color32::from_rgb(0x25, 0x2C, 0x34),
            btn_hover: Color32::from_rgb(0x34, 0x3E, 0x49),
            btn_stroke: Color32::from_rgb(0x3A, 0x44, 0x4F),
            btn_hover_stroke: Color32::from_rgb(0x58, 0x64, 0x73),
            primary_bg: Color32::from_rgb(0xE8, 0xED, 0xF1),
            primary_hover: Color32::WHITE,
            primary_fg: Color32::from_rgb(0x1C, 0x22, 0x29),
            danger_bg: Color32::from_rgb(0x86, 0x27, 0x3F),
            danger_hover: Color32::from_rgb(0xA2, 0x33, 0x4F),
            danger_stroke: Color32::from_rgb(0xA4, 0x3C, 0x53),
            icon_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC),
            icon_hover_bg: Color32::from_white_alpha(24),
            input_bg: Color32::from_rgb(0x1E, 0x24, 0x2B),
            input_stroke: Color32::from_rgb(0x3A, 0x44, 0x4F),
            dashed_stroke: Color32::from_rgb(0x39, 0x46, 0x53),
            drop_accent: Color32::from_rgb(0xA6, 0xC2, 0xE0),
        }
    } else {
        PlaylistPalette {
            text: v.text_color(),
            muted: v.weak_text_color(),
            surface: Color32::WHITE,
            surface_stroke: Color32::from_rgb(0xD2, 0xD6, 0xDE),
            summary_bg: Color32::WHITE,
            summary_stroke: Color32::from_rgb(0xD2, 0xD6, 0xDE),
            stack_bg: Color32::from_rgb(0xCF, 0xD5, 0xDF),
            stack_stroke: Color32::from_rgb(0xB8, 0xC0, 0xCC),
            cover_empty_bg: Color32::from_rgb(0xE8, 0xEB, 0xF1),
            cover_empty_stroke: Color32::from_rgb(0xD0, 0xD5, 0xDF),
            cover_empty_icon: Color32::from_rgb(0x6D, 0x76, 0x84),
            btn_bg: Color32::from_rgb(0xEB, 0xED, 0xF1),
            btn_hover: Color32::from_rgb(0xDF, 0xE2, 0xE9),
            btn_stroke: Color32::from_rgb(0xC9, 0xCE, 0xD8),
            btn_hover_stroke: Color32::from_rgb(0x98, 0xA2, 0xB3),
            primary_bg: Color32::from_rgb(0x1B, 0x1C, 0x24),
            primary_hover: Color32::from_rgb(0x31, 0x33, 0x40),
            primary_fg: Color32::WHITE,
            danger_bg: Color32::from_rgb(0xB0, 0x2A, 0x43),
            danger_hover: Color32::from_rgb(0x96, 0x20, 0x36),
            danger_stroke: Color32::from_rgb(0xC4, 0x3A, 0x54),
            icon_fg: Color32::from_rgb(0x41, 0x47, 0x52),
            icon_hover_bg: Color32::from_black_alpha(18),
            input_bg: Color32::WHITE,
            input_stroke: Color32::from_rgb(0xC9, 0xCE, 0xD8),
            dashed_stroke: Color32::from_rgb(0xC0, 0xC6, 0xD2),
            drop_accent: Color32::from_rgb(0x12, 0x5C, 0x98),
        }
    }
}

fn playlist_state_id() -> egui::Id {
    egui::Id::unique("fp45d6-local-playlists-state")
}

fn playlist_video_count_label(n: usize) -> String {
    if n == 1 {
        "1 video".to_owned()
    } else {
        format!("{n} videos")
    }
}

fn playlist_count_label(n: usize) -> String {
    if n == 1 {
        "1 playlist".to_owned()
    } else {
        format!("{n} playlists")
    }
}

fn playlist_grid_columns(avail_w: f32) -> (usize, f32) {
    let gap = design::PLAYLIST_CARD_COL_GAP;
    let safe_w = avail_w.max(120.0);
    let cols = ((safe_w + gap) / (design::PLAYLIST_CARD_MIN_W + gap))
        .floor()
        .max(1.0) as usize;
    let card_w = ((safe_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(120.0);
    (cols, card_w)
}

fn playlist_summary_width(avail_w: f32) -> f32 {
    (avail_w * 0.27).clamp(
        design::PLAYLIST_SUMMARY_MIN_W,
        design::PLAYLIST_SUMMARY_MAX_W,
    )
}

fn playlist_appear(ui: &Ui, page_key: i64) -> f32 {
    let secs = design::PLAYLIST_APPEAR_SECS;
    if ui.style().animation_time == 0.0 || secs <= 0.0 {
        return 1.0;
    }
    let now = ui.input(|i| i.time);
    let started = ui.data_mut(|d| {
        let slot = egui::Id::unique("fp45d6-playlist-page-appear");
        let entry = d.get_temp_mut_or_insert_with(slot, || (page_key, now));
        if entry.0 != page_key {
            *entry = (page_key, now);
        }
        entry.1
    });
    let t = ((now - started) as f32 / secs).clamp(0.0, 1.0);
    if t < 1.0 {
        let remaining = (secs * (1.0 - t)).max(0.001);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
    }
    design::ease_out_cubic(t)
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_btn(
    ui: &mut Ui,
    label: &str,
    icon_kind: PlGlyph,
    primary: bool,
    danger: bool,
    enabled: bool,
    min_w: Option<f32>,
    pal: &PlaylistPalette,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), pal.text);
    let text_w = galley.size().x;
    let icon_gap = if matches!(icon_kind, PlGlyph::None) {
        0.0
    } else {
        22.0
    };
    let natural_w = (text_w + icon_gap + 24.0).max(68.0);
    let w = min_w.map_or(natural_w, |m| m.max(natural_w));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, design::PLAYLIST_BUTTON_H), sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("pl-btn-h"),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let (base_bg, hover_bg, fg, base_stroke, hover_stroke) = if primary {
            (
                pal.primary_bg,
                pal.primary_hover,
                pal.primary_fg,
                Color32::TRANSPARENT,
                Color32::TRANSPARENT,
            )
        } else if danger {
            (
                pal.danger_bg,
                pal.danger_hover,
                Color32::WHITE,
                pal.danger_stroke,
                pal.danger_stroke,
            )
        } else {
            (
                pal.btn_bg,
                pal.btn_hover,
                pal.text,
                pal.btn_stroke,
                pal.btn_hover_stroke,
            )
        };
        let alpha = if enabled { 1.0 } else { 0.38 };
        let lerp_c = |a: Color32, b: Color32, t: f32| {
            Color32::from_rgba_unmultiplied(
                (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
                (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
                (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
                (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
            )
        };
        let bg = lerp_c(base_bg, hover_bg, hover_t).gamma_multiply(alpha);
        let stroke_c = lerp_c(base_stroke, hover_stroke, hover_t).gamma_multiply(alpha);
        let fg = fg.gamma_multiply(alpha);
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(8), bg);
        if stroke_c.a() > 0 {
            p.rect_stroke(
                rect,
                CornerRadius::same(8),
                Stroke::new(1.0, stroke_c),
                egui::StrokeKind::Inside,
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(8),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let content_w = text_w + icon_gap;
        let mut x = rect.center().x - content_w * 0.5;
        if !matches!(icon_kind, PlGlyph::None) {
            paint_pl_glyph(p, icon_kind, egui::pos2(x + 7.5, rect.center().y), 15.0, fg);
            x += icon_gap;
        }
        p.text(
            egui::pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    }
    if enabled && resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_icon_btn(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    glyph: PlGlyph,
    tooltip: &str,
    size: f32,
    enabled: bool,
    active: bool,
    pal: &PlaylistPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(size, size),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
    if ui.is_rect_visible(rect) {
        let hover_t = design::timed_bool(
            ui,
            ui.make_persistent_id(id_salt),
            enabled && (resp.hovered() || resp.has_focus() || active),
            design::SHELL_HOVER_SECS,
        );
        let p = ui.painter();
        if hover_t > 0.01 {
            p.rect_filled(
                rect,
                CornerRadius::same(7),
                pal.icon_hover_bg.gamma_multiply(hover_t),
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(7),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let fg = if !enabled {
            pal.icon_fg.gamma_multiply(0.36)
        } else if resp.hovered() || active {
            pal.text
        } else {
            pal.icon_fg
        };
        paint_pl_glyph(p, glyph, rect.center(), (size * 0.54).clamp(14.0, 18.0), fg);
    }
    let resp = resp.on_hover_text(tooltip);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

#[derive(Clone, Copy)]
enum PlGlyph {
    None,
    Plus,
    Play,
    Queue,
    Dots,
    Back,
    Search,
    Folder,
    Grip,
    Up,
    Down,
    Edit,
    Download,
    Trash,
    Copy,
    Move,
    Close,
}

fn paint_pl_glyph(p: &egui::Painter, glyph: PlGlyph, c: Pos2, sz: f32, col: Color32) {
    let s = sz / 18.0;
    let pt = |x: f32, y: f32| c + vec2((x - 9.0) * s, (y - 9.0) * s);
    let st = Stroke::new((1.65 * s).max(1.2), col);
    match glyph {
        PlGlyph::None => {}
        PlGlyph::Plus => {
            p.line_segment([pt(9.0, 3.0), pt(9.0, 15.0)], st);
            p.line_segment([pt(3.0, 9.0), pt(15.0, 9.0)], st);
        }
        PlGlyph::Play => {
            let pts = vec![pt(5.5, 3.5), pt(14.5, 9.0), pt(5.5, 14.5)];
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        PlGlyph::Queue => {
            p.line_segment([pt(2.0, 4.0), pt(13.0, 4.0)], st);
            p.line_segment([pt(2.0, 8.5), pt(10.0, 8.5)], st);
            p.line_segment([pt(2.0, 13.0), pt(8.0, 13.0)], st);
            let pts = vec![pt(11.5, 9.0), pt(16.5, 12.0), pt(11.5, 15.0)];
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        PlGlyph::Dots => {
            for x in [4.0, 9.0, 14.0] {
                p.circle_filled(pt(x, 9.0), (1.3 * s).max(1.1), col);
            }
        }
        PlGlyph::Back => {
            p.line_segment([pt(11.5, 3.5), pt(6.0, 9.0)], st);
            p.line_segment([pt(6.0, 9.0), pt(11.5, 14.5)], st);
        }
        PlGlyph::Search => {
            p.circle_stroke(pt(7.8, 7.8), 4.8 * s, st);
            p.line_segment([pt(11.5, 11.5), pt(15.5, 15.5)], st);
        }
        PlGlyph::Folder => {
            let pts = vec![
                pt(2.0, 4.5),
                pt(7.2, 4.5),
                pt(9.0, 6.4),
                pt(16.0, 6.4),
                pt(16.0, 14.0),
                pt(2.0, 14.0),
            ];
            p.add(egui::Shape::closed_line(pts, st));
        }
        PlGlyph::Grip => {
            let r = (1.15 * s).max(1.0);
            for x in [6.8, 11.2] {
                for y in [4.5, 9.0, 13.5] {
                    p.circle_filled(pt(x, y), r, col);
                }
            }
        }
        PlGlyph::Up => {
            p.line_segment([pt(4.5, 11.5), pt(9.0, 6.8)], st);
            p.line_segment([pt(9.0, 6.8), pt(13.5, 11.5)], st);
        }
        PlGlyph::Down => {
            p.line_segment([pt(4.5, 6.8), pt(9.0, 11.5)], st);
            p.line_segment([pt(9.0, 11.5), pt(13.5, 6.8)], st);
        }
        PlGlyph::Edit => {
            let pts = vec![
                pt(3.0, 12.2),
                pt(12.2, 3.0),
                pt(15.0, 5.8),
                pt(5.8, 15.0),
                pt(3.0, 15.0),
            ];
            p.add(egui::Shape::closed_line(pts, st));
            p.line_segment([pt(10.0, 5.2), pt(12.8, 8.0)], st);
        }
        PlGlyph::Download => {
            p.line_segment([pt(9.0, 2.5), pt(9.0, 11.5)], st);
            p.line_segment([pt(5.2, 7.8), pt(9.0, 11.6)], st);
            p.line_segment([pt(12.8, 7.8), pt(9.0, 11.6)], st);
            p.line_segment([pt(3.0, 12.5), pt(3.0, 15.2)], st);
            p.line_segment([pt(3.0, 15.2), pt(15.0, 15.2)], st);
            p.line_segment([pt(15.0, 15.2), pt(15.0, 12.5)], st);
        }
        PlGlyph::Trash => {
            p.line_segment([pt(3.0, 5.5), pt(15.0, 5.5)], st);
            p.line_segment([pt(6.8, 3.0), pt(11.2, 3.0)], st);
            p.line_segment([pt(6.8, 3.0), pt(6.8, 5.5)], st);
            p.line_segment([pt(11.2, 3.0), pt(11.2, 5.5)], st);
            p.line_segment([pt(4.5, 5.5), pt(5.3, 15.0)], st);
            p.line_segment([pt(5.3, 15.0), pt(12.7, 15.0)], st);
            p.line_segment([pt(12.7, 15.0), pt(13.5, 5.5)], st);
            p.line_segment([pt(7.6, 8.5), pt(7.6, 12.2)], st);
            p.line_segment([pt(10.4, 8.5), pt(10.4, 12.2)], st);
        }
        PlGlyph::Copy => {
            let front = Rect::from_min_max(pt(6.0, 6.0), pt(15.0, 15.0));
            p.rect_stroke(front, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            p.line_segment([pt(6.0, 12.0), pt(3.0, 12.0)], st);
            p.line_segment([pt(3.0, 12.0), pt(3.0, 3.0)], st);
            p.line_segment([pt(3.0, 3.0), pt(12.0, 3.0)], st);
            p.line_segment([pt(12.0, 3.0), pt(12.0, 6.0)], st);
        }
        PlGlyph::Move => {
            p.line_segment([pt(3.0, 5.5), pt(14.5, 5.5)], st);
            p.line_segment([pt(11.5, 2.8), pt(14.5, 5.5)], st);
            p.line_segment([pt(11.5, 8.2), pt(14.5, 5.5)], st);
            p.line_segment([pt(15.0, 12.5), pt(3.5, 12.5)], st);
            p.line_segment([pt(6.5, 9.8), pt(3.5, 12.5)], st);
            p.line_segment([pt(6.5, 15.2), pt(3.5, 12.5)], st);
        }
        PlGlyph::Close => {
            p.line_segment([pt(4.5, 4.5), pt(13.5, 13.5)], st);
            p.line_segment([pt(13.5, 4.5), pt(4.5, 13.5)], st);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_cover(
    ui: &mut Ui,
    thumbs: &mut ThumbCache,
    rect: Rect,
    thumb_url: &str,
    badge: Option<&str>,
    with_stack: bool,
    with_queue_icon: bool,
    pal: &PlaylistPalette,
) {
    let p = ui.painter();
    if with_stack {
        let inset = rect.width() * 0.06;
        let stack_rect = Rect::from_min_max(
            egui::pos2(rect.left() + inset, rect.top() - 6.0),
            egui::pos2(rect.right() - inset, (rect.top() + 18.0).min(rect.bottom())),
        );
        p.rect_filled(stack_rect, CornerRadius::same(11), pal.stack_bg);
        p.rect_stroke(
            stack_rect,
            CornerRadius::same(11),
            Stroke::new(1.0, pal.stack_stroke),
            egui::StrokeKind::Inside,
        );
    }
    let radius = design::PLAYLIST_COVER_RADIUS;
    let has_url = !thumb_url.is_empty() && thumb_url.starts_with("https://");
    if has_url {
        thumbs.paint(ui, rect, thumb_url, radius);
    } else {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(radius as u8), pal.cover_empty_bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(radius as u8),
            Stroke::new(1.0, pal.cover_empty_stroke),
            egui::StrokeKind::Inside,
        );
        let icon_sz = (rect.height() * 0.36).clamp(18.0, 34.0);
        paint_pl_glyph(
            p,
            PlGlyph::Folder,
            rect.center(),
            icon_sz,
            pal.cover_empty_icon,
        );
    }
    if let Some(txt) = badge
        && !txt.is_empty()
    {
        let font = FontId::proportional(if rect.width() < 130.0 { 10.0 } else { 11.0 });
        let galley = ui
            .painter()
            .layout_no_wrap(txt.to_owned(), font.clone(), Color32::WHITE);
        let icon_w = if with_queue_icon { 16.0 } else { 0.0 };
        let pad_x = 6.0;
        let pad_y = 3.5;
        let bw = galley.size().x + icon_w + pad_x * 2.0;
        let bh = galley.size().y + pad_y * 2.0;
        let margin = if rect.width() < 130.0 { 4.0 } else { 6.0 };
        let b_rect = Rect::from_min_size(
            egui::pos2(rect.right() - bw - margin, rect.bottom() - bh - margin),
            vec2(bw, bh),
        );
        let p = ui.painter();
        p.rect_filled(
            b_rect,
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(16, 20, 25, 232),
        );
        let mut tx = b_rect.left() + pad_x;
        if with_queue_icon {
            paint_pl_glyph(
                p,
                PlGlyph::Queue,
                egui::pos2(tx + 5.5, b_rect.center().y),
                12.5,
                Color32::WHITE,
            );
            tx += icon_w;
        }
        p.text(
            egui::pos2(tx, b_rect.center().y),
            Align2::LEFT_CENTER,
            txt,
            font,
            Color32::WHITE,
        );
    }
}

fn draw_dashed_rect(p: &egui::Painter, rect: Rect, rounding: f32, stroke: Stroke) {
    let r = rounding.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let dash = 6.0;
    let gap = 5.0;
    let step = dash + gap;
    let mut x = rect.left() + r;
    while x < rect.right() - r {
        let x2 = (x + dash).min(rect.right() - r);
        p.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x2, rect.top())],
            stroke,
        );
        p.line_segment(
            [egui::pos2(x, rect.bottom()), egui::pos2(x2, rect.bottom())],
            stroke,
        );
        x += step;
    }
    let mut y = rect.top() + r;
    while y < rect.bottom() - r {
        let y2 = (y + dash).min(rect.bottom() - r);
        p.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.left(), y2)],
            stroke,
        );
        p.line_segment(
            [egui::pos2(rect.right(), y), egui::pos2(rect.right(), y2)],
            stroke,
        );
        y += step;
    }
}

fn draw_playlist_empty_state(
    ui: &mut Ui,
    title: &str,
    desc: &str,
    action_label: Option<&str>,
    pal: &PlaylistPalette,
) -> bool {
    let mut clicked = false;
    let w = ui.available_width().max(220.0);
    let h = if action_label.is_some() { 188.0 } else { 140.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    draw_dashed_rect(
        ui.painter(),
        rect,
        design::PLAYLIST_CARD_RADIUS,
        Stroke::new(1.0, pal.dashed_stroke),
    );
    let mut y = rect.top() + 34.0;
    paint_pl_glyph(
        ui.painter(),
        PlGlyph::Folder,
        egui::pos2(rect.center().x, y),
        30.0,
        pal.muted,
    );
    y += 28.0;
    ui.painter().text(
        egui::pos2(rect.center().x, y),
        Align2::CENTER_TOP,
        title,
        FontId::proportional(16.0),
        pal.text,
    );
    y += 26.0;
    let mut desc_job = egui::text::LayoutJob::single_section(
        desc.to_owned(),
        egui::TextFormat {
            font_id: FontId::proportional(13.0),
            color: pal.muted,
            ..Default::default()
        },
    );
    desc_job.wrap = egui::text::TextWrapping {
        max_width: (w - 36.0).max(160.0),
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let desc_g = ui.painter().layout_job(desc_job);
    ui.painter().galley(
        egui::pos2(rect.center().x - desc_g.size().x * 0.5, y),
        desc_g,
        pal.muted,
    );
    if let Some(lbl) = action_label {
        let btn_rect = Rect::from_center_size(
            egui::pos2(rect.center().x, rect.bottom() - 36.0),
            vec2(160.0, design::PLAYLIST_BUTTON_H),
        );
        let resp = ui.scope_builder(egui::UiBuilder::new().max_rect(btn_rect), |ui| {
            draw_playlist_btn(ui, lbl, PlGlyph::Plus, true, false, true, Some(150.0), pal)
        });
        clicked = resp.inner.clicked();
    }
    clicked
}

fn draw_playlists_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    let sid = playlist_state_id();
    let mut state = ctx
        .data(|d| d.get_temp::<PlaylistViewState>(sid))
        .unwrap_or_default();

    let playlists: Vec<&CollectionSummary> = props
        .collections
        .iter()
        .filter(|c| c.kind == CollectionKind::Playlist)
        .collect();

    // Open newly created playlist detail automatically once the worker confirms it.
    if let Some(prev_ids) = state.pending_create_ids.clone()
        && let Some(created) = playlists.iter().find(|c| !prev_ids.contains(&c.id))
    {
        state.pending_create_ids = None;
        state.detail_id = Some(created.id);
        acts.push(UiAction::SelectCollection(created.id));
    }

    // If the currently viewed playlist was deleted or belongs to another profile, return to grid.
    if let Some(did) = state.detail_id
        && !playlists.iter().any(|c| c.id == did)
    {
        state.detail_id = None;
    }

    let pal = playlist_palette(ui);
    let page_key = state.detail_id.unwrap_or(-1);
    let appear_t = playlist_appear(ui, page_key);
    let now = ctx.input(|i| i.time);

    if props.private_mode || props.storage_notice.is_some() {
        ui.horizontal_wrapped(|ui| {
            if props.private_mode {
                ui.label(
                    RichText::new(tr!(library_private_session_active))
                        .size(12.0)
                        .color(ui.visuals().warn_fg_color),
                );
            }
            if let Some(msg) = props.storage_notice {
                ui.label(
                    RichText::new(msg)
                        .size(12.0)
                        .color(ui.visuals().hyperlink_color),
                );
            }
        });
        ui.add_space(4.0);
    }

    ui.scope(|ui| {
        if appear_t < 1.0 {
            ui.multiply_opacity(appear_t);
        }
        if let Some(detail_id) = state.detail_id
            && let Some(summary) = playlists.iter().copied().find(|c| c.id == detail_id)
        {
            if props.active_collection_id != Some(detail_id) {
                acts.push(UiAction::SelectCollection(detail_id));
            }
            draw_playlist_detail(
                ui, props, form, thumbs, summary, &pal, &mut state, now, acts,
            );
        } else {
            draw_playlists_grid(ui, &playlists, thumbs, &pal, &mut state, now, acts);
        }
    });

    if let Some(menu) = state.open_menu.clone() {
        draw_playlist_menu(ui, props, &playlists, &menu, &mut state, now, acts);
    }
    if state.dialog.is_some() {
        draw_playlist_dialog(ui, props, &mut state, now, acts);
    }

    ctx.data_mut(|d| d.insert_temp(sid, state));
}

fn draw_playlists_grid(
    ui: &mut Ui,
    playlists: &[&CollectionSummary],
    thumbs: &mut ThumbCache,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    ScrollArea::vertical()
        .id_salt("lib-playlists-grid-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let pad_x = if ui.available_width() <= 620.0 {
                6.0
            } else {
                14.0
            };
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: pad_x as i8,
                    right: pad_x as i8,
                    top: 10,
                    bottom: 28,
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let h_size = if ui.available_width() <= 620.0 {
                                22.0
                            } else {
                                27.0
                            };
                            ui.label(
                                RichText::new("Playlists")
                                    .size(h_size)
                                    .strong()
                                    .color(pal.text),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} · On this device",
                                    playlist_count_label(playlists.len())
                                ))
                                .size(design::PLAYLIST_META_SIZE)
                                .color(pal.muted),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_playlist_btn(
                                ui,
                                "Create playlist",
                                PlGlyph::Plus,
                                true,
                                false,
                                true,
                                None,
                                pal,
                            )
                            .clicked()
                            {
                                state.open_menu = None;
                                state.dialog = Some(PlaylistDialogState {
                                    opened_at: now,
                                    focus_requested: false,
                                    input: String::new(),
                                    error: None,
                                    kind: PlaylistDialogKind::Create,
                                });
                            }
                        });
                    });
                    ui.add_space(18.0);

                    if playlists.is_empty() {
                        if draw_playlist_empty_state(
                            ui,
                            "No playlists",
                            "Create a playlist to start organizing your videos.",
                            Some("Create playlist"),
                            pal,
                        ) {
                            state.open_menu = None;
                            state.dialog = Some(PlaylistDialogState {
                                opened_at: now,
                                focus_requested: false,
                                input: String::new(),
                                error: None,
                                kind: PlaylistDialogKind::Create,
                            });
                        }
                        return;
                    }

                    let avail_w = ui.available_width().max(120.0);
                    let (cols, card_w) = playlist_grid_columns(avail_w);
                    for row in playlists.chunks(cols) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = design::PLAYLIST_CARD_COL_GAP;
                            for p in row {
                                draw_playlist_card(ui, p, card_w, thumbs, pal, state, now, acts);
                            }
                        });
                        ui.add_space(design::PLAYLIST_CARD_ROW_GAP);
                    }
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_card(
    ui: &mut Ui,
    pl: &CollectionSummary,
    card_w: f32,
    thumbs: &mut ThumbCache,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let pad = 7.0;
    let inner_w = (card_w - pad * 2.0).max(80.0);
    let cover_h = inner_w * 9.0 / 16.0;
    let stack_headroom = 8.0;
    let info_gap = 10.0;
    let info_h = 42.0;
    let card_h = pad + stack_headroom + cover_h + info_gap + info_h + pad;

    let (card_rect, _) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::hover());
    let cover_rect = Rect::from_min_size(
        egui::pos2(
            card_rect.left() + pad,
            card_rect.top() + pad + stack_headroom,
        ),
        vec2(inner_w, cover_h),
    );
    let hit_cover_id = ui.make_persistent_id(("pl-card-cover", pl.id));
    let cover_resp = ui.interact(cover_rect, hit_cover_id, Sense::click());

    let info_top = cover_rect.bottom() + info_gap;
    let menu_sz = design::PLAYLIST_ICON_BTN;
    let menu_rect = Rect::from_min_size(
        egui::pos2(card_rect.right() - pad - menu_sz, info_top),
        vec2(menu_sz, menu_sz),
    );
    let name_rect = Rect::from_min_max(
        egui::pos2(card_rect.left() + pad, info_top),
        egui::pos2(
            (menu_rect.left() - 6.0).max(card_rect.left() + pad + 20.0),
            info_top + info_h,
        ),
    );
    let hit_name_id = ui.make_persistent_id(("pl-card-name", pl.id));
    let name_resp = ui.interact(name_rect, hit_name_id, Sense::click());
    let menu_hit_id = ui.make_persistent_id(("pl-card-menu", pl.id));
    let menu_resp = ui.interact(menu_rect, menu_hit_id, Sense::click());
    menu_resp
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Playlist actions"));

    let menu_open = state
        .open_menu
        .as_ref()
        .is_some_and(|m| matches!(m.kind, PlaylistMenuKind::Collection(id) if id == pl.id));
    let hovered = cover_resp.hovered()
        || name_resp.hovered()
        || menu_resp.hovered()
        || cover_resp.has_focus()
        || name_resp.has_focus()
        || menu_resp.has_focus()
        || menu_open;
    let hover_t = design::timed_bool(
        ui,
        ui.make_persistent_id(("pl-card-hover", pl.id)),
        hovered,
        design::SHELL_HOVER_SECS,
    );

    if ui.is_rect_visible(card_rect) {
        let p = ui.painter();
        if hover_t > 0.01 {
            p.rect_filled(
                card_rect,
                CornerRadius::same(design::PLAYLIST_CARD_RADIUS as u8),
                pal.surface.gamma_multiply(hover_t),
            );
            p.rect_stroke(
                card_rect,
                CornerRadius::same(design::PLAYLIST_CARD_RADIUS as u8),
                Stroke::new(1.0, pal.surface_stroke.gamma_multiply(hover_t)),
                egui::StrokeKind::Inside,
            );
        }

        let badge = playlist_video_count_label(pl.item_count);
        draw_playlist_cover(
            ui,
            thumbs,
            cover_rect,
            &pl.cover_thumb_url,
            Some(&badge),
            true,
            true,
            pal,
        );

        let mut title_job = egui::text::LayoutJob::single_section(
            pl.name.clone(),
            egui::TextFormat {
                font_id: FontId::proportional(15.0),
                color: pal.text,
                ..Default::default()
            },
        );
        title_job.wrap = egui::text::TextWrapping {
            max_width: name_rect.width().max(24.0),
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        let title_g = ui.painter().layout_job(title_job);
        ui.painter().galley(
            egui::pos2(name_rect.left(), name_rect.top() + 1.0),
            title_g,
            pal.text,
        );
        ui.painter().text(
            egui::pos2(name_rect.left(), name_rect.top() + 24.0),
            Align2::LEFT_TOP,
            format!("{badge} · Local"),
            FontId::proportional(design::PLAYLIST_META_SIZE),
            pal.muted,
        );

        let p = ui.painter();
        let m_hover_t = design::timed_bool(
            ui,
            ui.make_persistent_id(("pl-card-menu-hover", pl.id)),
            menu_resp.hovered() || menu_resp.has_focus() || menu_open,
            design::SHELL_HOVER_SECS,
        );
        if m_hover_t > 0.01 {
            p.rect_filled(
                menu_rect,
                CornerRadius::same(7),
                pal.icon_hover_bg.gamma_multiply(m_hover_t),
            );
        }
        paint_pl_glyph(
            p,
            PlGlyph::Dots,
            menu_rect.center(),
            17.0,
            if menu_resp.hovered() || menu_open {
                pal.text
            } else {
                pal.icon_fg
            },
        );
    }

    if cover_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        || name_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        state.open_menu = None;
        state.detail_id = Some(pl.id);
        acts.push(UiAction::SelectCollection(pl.id));
    }
    if menu_resp
        .on_hover_text("Playlist actions")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        if menu_open {
            state.open_menu = None;
        } else {
            state.open_menu = Some(PlaylistMenuState {
                anchor: menu_rect,
                opened_at: now,
                kind: PlaylistMenuKind::Collection(pl.id),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_detail(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    thumbs: &mut ThumbCache,
    summary: &CollectionSummary,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let pad_x = if ui.available_width() <= 620.0 {
        6.0
    } else {
        14.0
    };
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(pad_x);
        let back_r = ui.horizontal(|ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(88.0, 26.0), Sense::click());
            let fg = if resp.hovered() || resp.has_focus() {
                pal.text
            } else {
                pal.muted
            };
            paint_pl_glyph(
                ui.painter(),
                PlGlyph::Back,
                egui::pos2(rect.left() + 8.0, rect.center().y),
                15.0,
                fg,
            );
            ui.painter().text(
                egui::pos2(rect.left() + 22.0, rect.center().y),
                Align2::LEFT_CENTER,
                "Playlists",
                FontId::proportional(12.5),
                fg,
            );
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Back to Playlists")
            });
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        });
        if back_r.inner.clicked() {
            state.detail_id = None;
            state.open_menu = None;
        }
        ui.label(RichText::new("/").size(12.5).color(pal.muted));
        ui.add(
            egui::Label::new(RichText::new(&summary.name).size(12.5).color(pal.muted))
                .truncate()
                .selectable(false),
        );
    });
    ui.add_space(12.0);

    let inner_w = (ui.available_width() - pad_x * 2.0).max(200.0);
    let wide = inner_w > design::PLAYLIST_DETAIL_BREAKPOINT;
    let cover_url = if !summary.cover_thumb_url.is_empty() {
        summary.cover_thumb_url.as_str()
    } else {
        props
            .collection_items
            .iter()
            .find(|i| !i.thumb_url.is_empty())
            .map_or("", |i| i.thumb_url.as_str())
    };

    if wide {
        let sum_w = playlist_summary_width(inner_w);
        let gap = 24.0;
        let list_w = (inner_w - sum_w - gap).max(240.0);
        ui.horizontal_top(|ui| {
            ui.add_space(pad_x);
            ui.allocate_ui_with_layout(
                vec2(sum_w, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(sum_w);
                    draw_playlist_summary_panel(
                        ui, summary, cover_url, sum_w, false, thumbs, pal, state, now, acts,
                    );
                },
            );
            ui.add_space(gap);
            ui.allocate_ui_with_layout(
                vec2(list_w, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(list_w);
                    ScrollArea::vertical()
                        .id_salt((
                            "lib-playlist-detail-rows",
                            summary.id,
                            form.collection_offset,
                            &form.collection_search,
                        ))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            draw_playlist_videos_pane(
                                ui, props, form, summary, thumbs, pal, state, now, acts,
                            );
                            ui.add_space(28.0);
                        });
                },
            );
        });
    } else {
        ScrollArea::vertical()
            .id_salt((
                "lib-playlist-detail-narrow",
                summary.id,
                form.collection_offset,
                &form.collection_search,
            ))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: pad_x as i8,
                        right: pad_x as i8,
                        top: 0,
                        bottom: 28,
                    })
                    .show(ui, |ui| {
                        let w = ui.available_width().max(200.0);
                        draw_playlist_summary_panel(
                            ui,
                            summary,
                            cover_url,
                            w,
                            w >= 500.0,
                            thumbs,
                            pal,
                            state,
                            now,
                            acts,
                        );
                        ui.add_space(18.0);
                        draw_playlist_videos_pane(
                            ui, props, form, summary, thumbs, pal, state, now, acts,
                        );
                    });
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_summary_panel(
    ui: &mut Ui,
    summary: &CollectionSummary,
    cover_url: &str,
    panel_w: f32,
    compact_side_by_side: bool,
    thumbs: &mut ThumbCache,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let has_items = summary.item_count > 0;
    let count_txt = playlist_video_count_label(summary.item_count);
    let menu_open = state
        .open_menu
        .as_ref()
        .is_some_and(|m| matches!(m.kind, PlaylistMenuKind::Collection(id) if id == summary.id));

    egui::Frame::NONE
        .fill(pal.summary_bg)
        .stroke(Stroke::new(1.0, pal.summary_stroke))
        .corner_radius(CornerRadius::same(design::PLAYLIST_SUMMARY_RADIUS as u8))
        .inner_margin(egui::Margin::same(15))
        .show(ui, |ui| {
            let content_w = (panel_w - 30.0).max(160.0);
            ui.set_width(content_w);

            let mut draw_info = |ui: &mut Ui, w: f32| {
                ui.set_width(w);
                ui.add(
                    egui::Label::new(
                        RichText::new(&summary.name)
                            .size(22.0)
                            .strong()
                            .color(pal.text),
                    )
                    .wrap()
                    .selectable(false),
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new(format!("On this device\n{count_txt}"))
                        .size(design::PLAYLIST_META_SIZE)
                        .color(pal.muted),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let play_w = (w - design::PLAYLIST_BUTTON_H - 7.0).max(90.0);
                    if draw_playlist_btn(
                        ui,
                        "Play all",
                        PlGlyph::Play,
                        true,
                        false,
                        has_items,
                        Some(play_w),
                        pal,
                    )
                    .clicked()
                    {
                        acts.push(UiAction::PlayCollection {
                            collection_id: summary.id,
                            start_video_id: None,
                        });
                    }
                    let more_r = draw_playlist_icon_btn(
                        ui,
                        ("pl-summary-menu", summary.id),
                        PlGlyph::Dots,
                        "More playlist actions",
                        design::PLAYLIST_BUTTON_H,
                        true,
                        menu_open,
                        pal,
                    );
                    if more_r.clicked() {
                        if menu_open {
                            state.open_menu = None;
                        } else {
                            state.open_menu = Some(PlaylistMenuState {
                                anchor: more_r.rect,
                                opened_at: now,
                                kind: PlaylistMenuKind::Collection(summary.id),
                            });
                        }
                    }
                });
                ui.add_space(7.0);
                if draw_playlist_btn(
                    ui,
                    "Add to queue",
                    PlGlyph::Queue,
                    false,
                    false,
                    has_items,
                    Some(w),
                    pal,
                )
                .clicked()
                {
                    acts.push(UiAction::QueueCollection(summary.id));
                }
            };

            if compact_side_by_side {
                let cw = 180.0_f32.min(content_w * 0.42);
                let ch = cw * 9.0 / 16.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let (cr, _) = ui.allocate_exact_size(vec2(cw, ch), Sense::hover());
                    draw_playlist_cover(
                        ui,
                        thumbs,
                        cr,
                        cover_url,
                        Some(&count_txt),
                        false,
                        true,
                        pal,
                    );
                    let info_w = (content_w - cw - 14.0).max(120.0);
                    ui.vertical(|ui| draw_info(ui, info_w));
                });
            } else {
                let ch = content_w * 9.0 / 16.0;
                let (cr, _) = ui.allocate_exact_size(vec2(content_w, ch), Sense::hover());
                draw_playlist_cover(
                    ui,
                    thumbs,
                    cr,
                    cover_url,
                    Some(&count_txt),
                    false,
                    true,
                    pal,
                );
                ui.add_space(15.0);
                draw_info(ui, content_w);
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_videos_pane(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    summary: &CollectionSummary,
    thumbs: &mut ThumbCache,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Videos").size(16.0).strong().color(pal.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let search_w = 220.0_f32.min(ui.available_width().max(130.0));
            let (pill_rect, _) =
                ui.allocate_exact_size(vec2(search_w, design::PLAYLIST_BUTTON_H), Sense::hover());
            let edit_id = ui.make_persistent_id(("pl-detail-search", summary.id));
            let focused = ui.ctx().memory(|m| m.has_focus(edit_id));
            let p = ui.painter();
            p.rect_filled(pill_rect, CornerRadius::same(18), pal.input_bg);
            p.rect_stroke(
                pill_rect,
                CornerRadius::same(18),
                Stroke::new(
                    1.0,
                    if focused {
                        pal.drop_accent
                    } else {
                        pal.input_stroke
                    },
                ),
                egui::StrokeKind::Inside,
            );
            paint_pl_glyph(
                p,
                PlGlyph::Search,
                egui::pos2(pill_rect.left() + 18.0, pill_rect.center().y),
                15.0,
                pal.muted,
            );
            let edit_rect = Rect::from_min_max(
                egui::pos2(pill_rect.left() + 34.0, pill_rect.top() + 4.0),
                egui::pos2(pill_rect.right() - 12.0, pill_rect.bottom() - 4.0),
            );
            let changed = ui
                .scope_builder(egui::UiBuilder::new().max_rect(edit_rect), |ui| {
                    ui.add_sized(
                        edit_rect.size(),
                        egui::TextEdit::singleline(&mut form.collection_search)
                            .id(edit_id)
                            .frame(egui::Frame::NONE)
                            .hint_text("Search in playlist"),
                    )
                    .changed()
                })
                .inner;
            if changed {
                acts.push(UiAction::QueryCollectionItems {
                    collection_id: summary.id,
                    query: form.collection_search.clone(),
                    offset: 0,
                });
            }
        });
    });
    ui.add_space(10.0);

    if props.collection_items.is_empty() {
        let (title, desc) = if summary.item_count == 0 {
            (
                "This playlist is empty",
                "Add videos using the playlist action on video cards.",
            )
        } else if !form.collection_search.trim().is_empty() {
            ("No matching videos", "Try another search.")
        } else {
            ("No videos on this page", "Use pagination controls below.")
        };
        draw_playlist_empty_state(ui, title, desc, None, pal);
    } else {
        // Zero item_spacing.y so row height + 3px gap match rendered height exactly.
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for item in props.collection_items {
                draw_playlist_video_row(ui, summary, item, thumbs, pal, state, now, acts);
                ui.add_space(3.0);
            }
        });
    }

    // Preserve existing local collection pagination controls.
    if form.collection_offset > 0 || props.collection_has_next {
        ui.add_space(16.0);
        let page_num = form.collection_offset / COLLECTION_PAGE_SIZE + 1;
        ui.horizontal(|ui| {
            let total_w = 240.0_f32.min(ui.available_width());
            let pad = ((ui.available_width() - total_w) * 0.5).max(0.0);
            ui.add_space(pad);
            if draw_playlist_btn(
                ui,
                tr!(library_previous),
                PlGlyph::None,
                false,
                false,
                form.collection_offset > 0,
                Some(88.0),
                pal,
            )
            .clicked()
            {
                acts.push(UiAction::QueryCollectionItems {
                    collection_id: summary.id,
                    query: form.collection_search.clone(),
                    offset: form.collection_offset.saturating_sub(COLLECTION_PAGE_SIZE),
                });
            }
            ui.label(
                RichText::new(format!("Page {page_num}"))
                    .size(design::PLAYLIST_META_SIZE)
                    .color(pal.muted),
            );
            if draw_playlist_btn(
                ui,
                tr!(library_next_2),
                PlGlyph::None,
                false,
                false,
                props.collection_has_next,
                Some(76.0),
                pal,
            )
            .clicked()
            {
                acts.push(UiAction::QueryCollectionItems {
                    collection_id: summary.id,
                    query: form.collection_search.clone(),
                    offset: form.collection_offset + COLLECTION_PAGE_SIZE,
                });
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_video_row(
    ui: &mut Ui,
    summary: &CollectionSummary,
    item: &CollectionItem,
    thumbs: &mut ThumbCache,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let row_w = ui.available_width().max(200.0);
    let narrow = row_w < 460.0;
    let (row_h, thumb_w, thumb_h) = design::playlist_detail_row_metrics(row_w);
    let drag_w = 28.0;
    let drag_gap = if narrow { 6.0 } else { 10.0 };
    let text_gap = design::PLAYLIST_DETAIL_ROW_TEXT_GAP;
    let icon_sz = design::PLAYLIST_ICON_BTN;
    let tools_w = if narrow { icon_sz } else { icon_sz * 3.0 + 4.0 };

    let (row_rect, row_resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::hover());

    let drag_rect = Rect::from_min_size(
        egui::pos2(row_rect.left() + 6.0, row_rect.center().y - 22.0),
        vec2(drag_w, 44.0),
    );
    let drag_id = ui.make_persistent_id(("pl-row-drag", summary.id, &item.video_id));
    let drag_resp = ui.interact(drag_rect, drag_id, Sense::drag());

    let thumb_rect = Rect::from_min_size(
        egui::pos2(
            drag_rect.right() + drag_gap,
            row_rect.center().y - thumb_h * 0.5,
        ),
        vec2(thumb_w, thumb_h),
    );
    let thumb_resp = ui.interact(
        thumb_rect,
        ui.make_persistent_id(("pl-row-thumb", summary.id, &item.video_id)),
        Sense::click(),
    );

    let tools_left = (row_rect.right() - 8.0 - tools_w).max(thumb_rect.right() + text_gap + 60.0);
    let text_left = thumb_rect.right() + text_gap;
    let text_rect = Rect::from_min_max(
        egui::pos2(text_left, row_rect.top() + 4.0),
        egui::pos2(
            (tools_left - text_gap).max(text_left + 20.0),
            row_rect.bottom() - 4.0,
        ),
    );
    let text_resp = ui.interact(
        text_rect,
        ui.make_persistent_id(("pl-row-text", summary.id, &item.video_id)),
        Sense::click(),
    );

    let menu_open = state.open_menu.as_ref().is_some_and(|m| {
        matches!(
            &m.kind,
            PlaylistMenuKind::Row { collection_id, video_id, .. }
                if *collection_id == summary.id && video_id == &item.video_id
        )
    });

    let hovered = row_resp.hovered()
        || drag_resp.hovered()
        || thumb_resp.hovered()
        || text_resp.hovered()
        || menu_open
        || ui.rect_contains_pointer(row_rect);

    let is_drop_target = row_resp
        .dnd_hover_payload::<CollectionDrag>()
        .is_some_and(|src| src.collection_id == summary.id && src.video_id != item.video_id);
    let is_dragging = drag_resp.dragged();

    if ui.is_rect_visible(row_rect) {
        let p = ui.painter();
        if is_drop_target {
            p.rect_stroke(
                row_rect,
                CornerRadius::same(design::PLAYLIST_ROW_RADIUS as u8),
                Stroke::new(1.5, pal.drop_accent),
                egui::StrokeKind::Inside,
            );
            p.line_segment(
                [
                    egui::pos2(row_rect.left() + 8.0, row_rect.top() + 1.0),
                    egui::pos2(row_rect.right() - 8.0, row_rect.top() + 1.0),
                ],
                Stroke::new(2.5, pal.drop_accent),
            );
        }

        // Drag grip / position index.
        if hovered || is_dragging || drag_resp.has_focus() {
            paint_pl_glyph(p, PlGlyph::Grip, drag_rect.center(), 16.0, pal.muted);
        } else {
            p.text(
                drag_rect.center(),
                Align2::CENTER_CENTER,
                format!("{}", item.position + 1),
                FontId::proportional(design::PLAYLIST_META_SIZE),
                pal.muted,
            );
        }

        // Responsive 16:9 thumbnail (genuine URL only; neutral placeholder otherwise).
        let dur_badge = (!item.duration.trim().is_empty()).then_some(item.duration.as_str());
        draw_playlist_cover(
            ui,
            thumbs,
            thumb_rect,
            &item.thumb_url,
            dur_badge,
            false,
            false,
            pal,
        );

        // 2-line 16px title + 13px metadata line, vertically centered.
        let title_str = if item.title.is_empty() {
            item.video_id.as_str()
        } else {
            item.title.as_str()
        };
        let mut title_job = egui::text::LayoutJob::single_section(
            title_str.to_owned(),
            egui::TextFormat {
                font_id: FontId::proportional(design::PLAYLIST_DETAIL_ROW_TITLE_SIZE),
                color: pal.text,
                line_height: Some(21.0),
                ..Default::default()
            },
        );
        title_job.wrap = egui::text::TextWrapping {
            max_width: text_rect.width().max(40.0),
            max_rows: 2,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        let title_g = ui.painter().layout_job(title_job);
        let meta_str = match (
            item.channel_name.trim().is_empty(),
            item.duration.trim().is_empty(),
        ) {
            (false, false) => format!("{} · {}", item.channel_name, item.duration),
            (false, true) => item.channel_name.clone(),
            (true, false) => item.duration.clone(),
            (true, true) => String::new(),
        };
        let meta_g = (!meta_str.is_empty()).then(|| {
            let mut meta_job = egui::text::LayoutJob::single_section(
                meta_str,
                egui::TextFormat {
                    font_id: FontId::proportional(design::PLAYLIST_DETAIL_ROW_META_SIZE),
                    color: pal.muted,
                    ..Default::default()
                },
            );
            meta_job.wrap = egui::text::TextWrapping {
                max_width: text_rect.width().max(40.0),
                max_rows: 1,
                break_anywhere: false,
                overflow_character: Some('…'),
            };
            ui.painter().layout_job(meta_job)
        });
        let title_h = title_g.size().y;
        let meta_block_h = meta_g.as_ref().map_or(0.0, |g| 4.0 + g.size().y);
        let block_h = title_h + meta_block_h;
        let top_y = (row_rect.center().y - block_h * 0.5).max(row_rect.top() + 2.0);
        ui.painter()
            .galley(egui::pos2(text_rect.left(), top_y), title_g, pal.text);
        if let Some(meta_g) = meta_g {
            ui.painter().galley(
                egui::pos2(text_rect.left(), top_y + title_h + 4.0),
                meta_g,
                pal.muted,
            );
        }
    }

    if drag_resp.drag_started() {
        drag_resp.dnd_set_drag_payload(CollectionDrag {
            collection_id: summary.id,
            video_id: item.video_id.clone(),
        });
    }
    drag_resp
        .on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text("Drag to reorder");

    if let Some(src) = row_resp.dnd_release_payload::<CollectionDrag>()
        && src.collection_id == summary.id
        && src.video_id != item.video_id
    {
        acts.push(UiAction::MoveCollectionItem {
            collection_id: summary.id,
            video_id: src.video_id.clone(),
            destination: CollectionMove::Onto(item.video_id.clone()),
        });
    }

    if thumb_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        || text_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{}\n{}  {}",
                item.title, item.channel_name, item.duration
            ))
            .clicked()
    {
        state.open_menu = None;
        acts.push(UiAction::PlayCollection {
            collection_id: summary.id,
            start_video_id: Some(item.video_id.clone()),
        });
    }

    // Action tools aligned right (move up, move down, ...).
    let tools_rect = Rect::from_min_size(
        egui::pos2(tools_left, row_rect.center().y - icon_sz * 0.5),
        vec2(tools_w, icon_sz),
    );
    // Use new_child so the centered 32px tools bar doesn't rewind the parent cursor above row_rect.bottom().
    let mut tools_ui = ui.new_child(egui::UiBuilder::new().max_rect(tools_rect));
    tools_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if !narrow {
            if draw_playlist_icon_btn(
                ui,
                ("pl-row-up", summary.id, &item.video_id),
                PlGlyph::Up,
                "Move up",
                icon_sz,
                item.position > 0,
                false,
                pal,
            )
            .clicked()
            {
                acts.push(UiAction::MoveCollectionItem {
                    collection_id: summary.id,
                    video_id: item.video_id.clone(),
                    destination: CollectionMove::Up,
                });
            }
            if draw_playlist_icon_btn(
                ui,
                ("pl-row-down", summary.id, &item.video_id),
                PlGlyph::Down,
                "Move down",
                icon_sz,
                item.position + 1 < summary.item_count as i64,
                false,
                pal,
            )
            .clicked()
            {
                acts.push(UiAction::MoveCollectionItem {
                    collection_id: summary.id,
                    video_id: item.video_id.clone(),
                    destination: CollectionMove::Down,
                });
            }
        }
        let more_r = draw_playlist_icon_btn(
            ui,
            ("pl-row-menu", summary.id, &item.video_id),
            PlGlyph::Dots,
            "More actions",
            icon_sz,
            true,
            menu_open,
            pal,
        );
        if more_r.clicked() {
            if menu_open {
                state.open_menu = None;
            } else {
                state.open_menu = Some(PlaylistMenuState {
                    anchor: more_r.rect,
                    opened_at: now,
                    kind: PlaylistMenuKind::Row {
                        collection_id: summary.id,
                        video_id: item.video_id.clone(),
                        title: if item.title.is_empty() {
                            item.video_id.clone()
                        } else {
                            item.title.clone()
                        },
                        position: item.position,
                        item_count: summary.item_count,
                    },
                });
            }
        }
    });
}

fn popup_enter_progress(ctx: &egui::Context, opened_at: f64, now: f64) -> f32 {
    if ctx.global_style().animation_time == 0.0 {
        return 1.0;
    }
    let dur = design::SHELL_POPUP_ANIM_SECS;
    let elapsed = (now - opened_at).max(0.0) as f32;
    if elapsed < dur {
        let remaining = (dur - elapsed).max(0.001);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
        design::ease_out_cubic(elapsed / dur)
    } else {
        1.0
    }
}

fn draw_popup_menu_item(
    ui: &mut Ui,
    width: f32,
    glyph: PlGlyph,
    label: &str,
    enabled: bool,
    danger: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, 34.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if enabled && (resp.hovered() || resp.has_focus()) {
            p.rect_filled(rect, CornerRadius::same(6), Color32::from_white_alpha(21));
        }
        let alpha = if enabled { 1.0 } else { 0.38 };
        let fg = if danger {
            Color32::from_rgb(0xFF, 0xA4, 0xB8)
        } else {
            Color32::from_rgb(0xEC, 0xF0, 0xF4)
        }
        .gamma_multiply(alpha);
        let ic_col = if danger {
            Color32::from_rgb(0xFF, 0xA4, 0xB8)
        } else {
            Color32::from_rgb(0xAA, 0xB9, 0xC8)
        }
        .gamma_multiply(alpha);
        paint_pl_glyph(
            p,
            glyph,
            egui::pos2(rect.left() + 18.0, rect.center().y),
            16.0,
            ic_col,
        );
        p.text(
            egui::pos2(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.5),
            fg,
        );
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    } else {
        false
    }
}

fn draw_popup_divider(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + 3.0, rect.center().y),
            egui::pos2(rect.right() - 3.0, rect.center().y),
        ],
        Stroke::new(1.0, Color32::from_rgb(0x35, 0x3B, 0x43)),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_menu(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    playlists: &[&CollectionSummary],
    menu: &PlaylistMenuState,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.open_menu = None;
        return;
    }
    let enter_t = popup_enter_progress(&ctx, menu.opened_at, now);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let pop_w = design::PLAYLIST_MENU_W.min((screen.width() - 16.0).max(160.0));
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - pop_w - 8.0).max(min_x);
    let pos_x = (menu.anchor.right() - pop_w).clamp(min_x, max_x);
    let est_h = match menu.kind {
        PlaylistMenuKind::Collection(_) => 210.0,
        PlaylistMenuKind::Row { .. } => 245.0,
    };
    let base_y = if menu.anchor.bottom() + 5.0 + est_h > screen.bottom() - 8.0 {
        (menu.anchor.top() - est_h - 5.0).max(screen.top() + 8.0)
    } else {
        (menu.anchor.bottom() + 5.0).max(screen.top() + 8.0)
    };
    let pos_y = base_y - (1.0 - enter_t) * 5.0;

    let mut close_now = false;
    let mut popup_rect = Rect::NOTHING;
    let area_resp = egui::Area::new(egui::Id::unique("fp45d6-playlist-menu-area"))
        .order(egui::Order::Tooltip)
        .fixed_pos(egui::pos2(pos_x, pos_y))
        .show(&ctx, |ui| {
            ui.set_width(pop_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(fade(design::shell_popup_bg()))
                .stroke(Stroke::new(1.0, fade(design::MENU_BORDER)))
                .corner_radius(CornerRadius::same(design::PLAYLIST_MENU_RADIUS as u8))
                .shadow(Shadow {
                    offset: [0, 12],
                    blur: 35,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(153)),
                })
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    let iw = pop_w - 10.0;
                    ui.set_width(iw);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    match &menu.kind {
                        PlaylistMenuKind::Collection(cid) => {
                            let Some(pl) = playlists.iter().copied().find(|c| c.id == *cid) else {
                                close_now = true;
                                return;
                            };
                            let has_items = pl.item_count > 0;
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Play,
                                "Play all",
                                has_items,
                                false,
                            ) {
                                acts.push(UiAction::PlayCollection {
                                    collection_id: pl.id,
                                    start_video_id: None,
                                });
                                close_now = true;
                            }
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Queue,
                                "Add to queue",
                                has_items,
                                false,
                            ) {
                                acts.push(UiAction::QueueCollection(pl.id));
                                close_now = true;
                            }
                            draw_popup_divider(ui, iw);
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Edit,
                                "Rename playlist",
                                true,
                                false,
                            ) {
                                state.dialog = Some(PlaylistDialogState {
                                    opened_at: now,
                                    focus_requested: false,
                                    input: pl.name.clone(),
                                    error: None,
                                    kind: PlaylistDialogKind::Rename { id: pl.id },
                                });
                                close_now = true;
                            }
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Download,
                                "Export CSV",
                                true,
                                false,
                            ) {
                                acts.push(UiAction::ExportPlaylistCsv(pl.id));
                                close_now = true;
                            }
                            draw_popup_divider(ui, iw);
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Trash,
                                "Delete playlist",
                                true,
                                true,
                            ) {
                                state.dialog = Some(PlaylistDialogState {
                                    opened_at: now,
                                    focus_requested: false,
                                    input: String::new(),
                                    error: None,
                                    kind: PlaylistDialogKind::Delete {
                                        id: pl.id,
                                        name: pl.name.clone(),
                                    },
                                });
                                close_now = true;
                            }
                        }
                        PlaylistMenuKind::Row {
                            collection_id,
                            video_id,
                            title,
                            position,
                            item_count,
                        } => {
                            let targets: Vec<&CollectionSummary> = props
                                .collections
                                .iter()
                                .filter(|c| c.id != *collection_id)
                                .collect();
                            let has_targets = !targets.is_empty();
                            if draw_popup_menu_item(ui, iw, PlGlyph::Play, "Play now", true, false)
                            {
                                acts.push(UiAction::PlayCollection {
                                    collection_id: *collection_id,
                                    start_video_id: Some(video_id.clone()),
                                });
                                close_now = true;
                            }
                            draw_popup_divider(ui, iw);
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Up,
                                "Move up",
                                *position > 0,
                                false,
                            ) {
                                acts.push(UiAction::MoveCollectionItem {
                                    collection_id: *collection_id,
                                    video_id: video_id.clone(),
                                    destination: CollectionMove::Up,
                                });
                                close_now = true;
                            }
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Down,
                                "Move down",
                                *position + 1 < *item_count as i64,
                                false,
                            ) {
                                acts.push(UiAction::MoveCollectionItem {
                                    collection_id: *collection_id,
                                    video_id: video_id.clone(),
                                    destination: CollectionMove::Down,
                                });
                                close_now = true;
                            }
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Copy,
                                "Copy to…",
                                has_targets,
                                false,
                            ) {
                                state.dialog = Some(PlaylistDialogState {
                                    opened_at: now,
                                    focus_requested: false,
                                    input: String::new(),
                                    error: None,
                                    kind: PlaylistDialogKind::Transfer {
                                        from_id: *collection_id,
                                        video_id: video_id.clone(),
                                        title: title.clone(),
                                        move_item: false,
                                        target_id: targets[0].id,
                                    },
                                });
                                close_now = true;
                            }
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Move,
                                "Move to…",
                                has_targets,
                                false,
                            ) {
                                state.dialog = Some(PlaylistDialogState {
                                    opened_at: now,
                                    focus_requested: false,
                                    input: String::new(),
                                    error: None,
                                    kind: PlaylistDialogKind::Transfer {
                                        from_id: *collection_id,
                                        video_id: video_id.clone(),
                                        title: title.clone(),
                                        move_item: true,
                                        target_id: targets[0].id,
                                    },
                                });
                                close_now = true;
                            }
                            draw_popup_divider(ui, iw);
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Trash,
                                "Remove from playlist",
                                true,
                                true,
                            ) {
                                acts.push(UiAction::RemoveCollectionItem {
                                    collection_id: *collection_id,
                                    video_id: video_id.clone(),
                                });
                                close_now = true;
                            }
                        }
                    }
                });
            popup_rect = frame.response.rect;
        });
    let _ = area_resp;
    let outside = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .press_origin()
                .is_some_and(|p| !popup_rect.contains(p) && !menu.anchor.contains(p))
    });
    if close_now || outside {
        state.open_menu = None;
    }
}

fn draw_playlist_dialog(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.dialog = None;
        return;
    }
    let Some(mut dlg) = state.dialog.take() else {
        return;
    };
    let enter_t = popup_enter_progress(&ctx, dlg.opened_at, now);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let dlg_w = design::PLAYLIST_DIALOG_W.min((screen.width() - 28.0).max(260.0));

    let dark_pal = PlaylistPalette {
        text: Color32::from_rgb(0xF0, 0xF3, 0xF6),
        muted: Color32::from_rgb(0xB7, 0xC2, 0xCC),
        surface: Color32::from_rgb(0x20, 0x26, 0x2D),
        surface_stroke: Color32::from_rgb(0x41, 0x4D, 0x5A),
        summary_bg: Color32::from_rgb(0x20, 0x26, 0x2D),
        summary_stroke: Color32::from_rgb(0x41, 0x4D, 0x5A),
        stack_bg: Color32::from_rgb(0x41, 0x4B, 0x56),
        stack_stroke: Color32::from_rgb(0x53, 0x5E, 0x6A),
        cover_empty_bg: Color32::from_rgb(0x23, 0x2A, 0x32),
        cover_empty_stroke: Color32::from_rgb(0x3A, 0x44, 0x4D),
        cover_empty_icon: Color32::from_rgb(0x72, 0x7F, 0x8B),
        btn_bg: Color32::from_rgb(0x25, 0x2C, 0x34),
        btn_hover: Color32::from_rgb(0x34, 0x3E, 0x49),
        btn_stroke: Color32::from_rgb(0x3A, 0x44, 0x4F),
        btn_hover_stroke: Color32::from_rgb(0x58, 0x64, 0x73),
        primary_bg: Color32::from_rgb(0xE8, 0xED, 0xF1),
        primary_hover: Color32::WHITE,
        primary_fg: Color32::from_rgb(0x1C, 0x22, 0x29),
        danger_bg: Color32::from_rgb(0x86, 0x27, 0x3F),
        danger_hover: Color32::from_rgb(0xA2, 0x33, 0x4F),
        danger_stroke: Color32::from_rgb(0xA4, 0x3C, 0x53),
        icon_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC),
        icon_hover_bg: Color32::from_white_alpha(24),
        input_bg: Color32::from_rgb(0x20, 0x26, 0x2D),
        input_stroke: Color32::from_rgb(0x41, 0x4D, 0x5A),
        dashed_stroke: Color32::from_rgb(0x39, 0x46, 0x53),
        drop_accent: Color32::from_rgb(0xA6, 0xC2, 0xE0),
    };

    let mut close_dialog = false;
    let mut dialog_rect = Rect::NOTHING;

    // Modal backdrop.
    egui::Area::new(egui::Id::unique("fp45d6-playlist-dialog-backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(&ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, fade(Color32::from_black_alpha(136)));
            if resp.clicked() {
                close_dialog = true;
            }
        });

    let center_y = screen.center().y - (1.0 - enter_t) * 5.0;
    egui::Area::new(egui::Id::unique("fp45d6-playlist-dialog-card"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, center_y - screen.center().y))
        .show(&ctx, |ui| {
            ui.set_width(dlg_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(fade(design::shell_popup_bg()))
                .stroke(Stroke::new(1.0, fade(design::MENU_BORDER)))
                .corner_radius(CornerRadius::same(design::PLAYLIST_DIALOG_RADIUS as u8))
                .shadow(Shadow {
                    offset: [0, 18],
                    blur: 52,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(170)),
                })
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    let iw = dlg_w - 40.0;
                    ui.set_width(iw);
                    let title = match &dlg.kind {
                        PlaylistDialogKind::Create => "Create playlist",
                        PlaylistDialogKind::Rename { .. } => "Rename playlist",
                        PlaylistDialogKind::Delete { .. } => "Delete playlist?",
                        PlaylistDialogKind::Transfer { move_item, .. } => {
                            if *move_item {
                                "Move video"
                            } else {
                                "Copy video"
                            }
                        }
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).size(18.0).strong().color(dark_pal.text));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_playlist_icon_btn(
                                ui,
                                "pl-dialog-close",
                                PlGlyph::Close,
                                "Close",
                                design::PLAYLIST_ICON_BTN,
                                true,
                                false,
                                &dark_pal,
                            )
                            .clicked()
                            {
                                close_dialog = true;
                            }
                        });
                    });
                    ui.add_space(10.0);

                    let mut submitted = false;
                    let submit_label;
                    let mut submit_danger = false;

                    match &mut dlg.kind {
                        PlaylistDialogKind::Create | PlaylistDialogKind::Rename { .. } => {
                            let is_create = matches!(dlg.kind, PlaylistDialogKind::Create);
                            submit_label = if is_create { "Create" } else { "Save" };
                            ui.label(RichText::new("Name").size(12.5).color(dark_pal.muted));
                            ui.add_space(6.0);
                            let input_id = egui::Id::unique("fp45d6-playlist-name-input");
                            let (in_rect, _) =
                                ui.allocate_exact_size(vec2(iw, 38.0), Sense::hover());
                            ui.painter().rect_filled(
                                in_rect,
                                CornerRadius::same(8),
                                dark_pal.input_bg,
                            );
                            ui.painter().rect_stroke(
                                in_rect,
                                CornerRadius::same(8),
                                Stroke::new(1.0, dark_pal.input_stroke),
                                egui::StrokeKind::Inside,
                            );
                            let inner_r = in_rect.shrink2(vec2(10.0, 6.0));
                            let edit = ui
                                .scope_builder(egui::UiBuilder::new().max_rect(inner_r), |ui| {
                                    let r = ui.add_sized(
                                        inner_r.size(),
                                        egui::TextEdit::singleline(&mut dlg.input)
                                            .id(input_id)
                                            .char_limit(100)
                                            .frame(egui::Frame::NONE)
                                            .text_color(dark_pal.text)
                                            .hint_text("Playlist name"),
                                    );
                                    if !dlg.focus_requested {
                                        r.request_focus();
                                        dlg.focus_requested = true;
                                    }
                                    r
                                })
                                .inner;
                            if edit.changed() {
                                dlg.error = None;
                            }
                            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                                submitted = true;
                            }
                            if let Some(err) = &dlg.error {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(err)
                                        .size(12.0)
                                        .color(Color32::from_rgb(0xFF, 0xA4, 0xB8)),
                                );
                            }
                        }
                        PlaylistDialogKind::Delete { name, .. } => {
                            submit_label = "Delete";
                            submit_danger = true;
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "“{name}” and its playlist entries will be removed from the local library."
                                    ))
                                    .size(13.0)
                                    .color(dark_pal.muted),
                                )
                                .wrap()
                                .selectable(false),
                            );
                        }
                        PlaylistDialogKind::Transfer {
                            from_id,
                            title: vid_title,
                            move_item,
                            target_id,
                            ..
                        } => {
                            submit_label = if *move_item { "Move" } else { "Copy" };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(vid_title.as_str())
                                        .size(13.0)
                                        .color(dark_pal.muted),
                                )
                                .wrap()
                                .selectable(false),
                            );
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Destination collection")
                                    .size(12.0)
                                    .color(dark_pal.muted),
                            );
                            ui.add_space(6.0);
                            let targets: Vec<&CollectionSummary> = props
                                .collections
                                .iter()
                                .filter(|c| c.id != *from_id)
                                .collect();
                            let selected_name = targets
                                .iter()
                                .find(|c| c.id == *target_id)
                                .map_or("Select destination", |c| c.name.as_str());
                            let dark_style = ctx.style_of(egui::Theme::Dark);
                            ui.scope(|ui| {
                                ui.set_style(dark_style);
                                egui::ComboBox::from_id_salt("fp45d6-transfer-target")
                                    .width(iw)
                                    .selected_text(selected_name)
                                    .show_ui(ui, |ui| {
                                        for t in &targets {
                                            ui.selectable_value(target_id, t.id, &t.name);
                                        }
                                    });
                            });
                        }
                    }

                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            if draw_playlist_btn(
                                ui,
                                submit_label,
                                PlGlyph::None,
                                !submit_danger,
                                submit_danger,
                                true,
                                None,
                                &dark_pal,
                            )
                            .clicked()
                            {
                                submitted = true;
                            }
                            if draw_playlist_btn(
                                ui,
                                "Cancel",
                                PlGlyph::None,
                                false,
                                false,
                                true,
                                None,
                                &dark_pal,
                            )
                            .clicked()
                            {
                                close_dialog = true;
                            }
                        });
                    });

                    if submitted {
                        match &dlg.kind {
                            PlaylistDialogKind::Create => {
                                let trimmed = dlg.input.trim();
                                if trimmed.is_empty() {
                                    dlg.error = Some("Enter a playlist name.".to_owned());
                                } else {
                                    state.pending_create_ids = Some(
                                        props
                                            .collections
                                            .iter()
                                            .filter(|c| c.kind == CollectionKind::Playlist)
                                            .map(|c| c.id)
                                            .collect(),
                                    );
                                    acts.push(UiAction::CreatePlaylist(trimmed.to_owned()));
                                    close_dialog = true;
                                }
                            }
                            PlaylistDialogKind::Rename { id } => {
                                let trimmed = dlg.input.trim();
                                if trimmed.is_empty() {
                                    dlg.error = Some("Enter a playlist name.".to_owned());
                                } else {
                                    acts.push(UiAction::RenamePlaylist {
                                        id: *id,
                                        name: trimmed.to_owned(),
                                    });
                                    close_dialog = true;
                                }
                            }
                            PlaylistDialogKind::Delete { id, .. } => {
                                acts.push(UiAction::DeletePlaylist(*id));
                                if state.detail_id == Some(*id) {
                                    state.detail_id = None;
                                }
                                close_dialog = true;
                            }
                            PlaylistDialogKind::Transfer {
                                from_id,
                                video_id,
                                move_item,
                                target_id,
                                ..
                            } => {
                                acts.push(UiAction::TransferCollectionItem {
                                    from_collection_id: *from_id,
                                    to_collection_id: *target_id,
                                    video_id: video_id.clone(),
                                    move_item: *move_item,
                                });
                                close_dialog = true;
                            }
                        }
                    }
                });
            dialog_rect = frame.response.rect;
        });

    let _ = dialog_rect;
    if !close_dialog {
        state.dialog = Some(dlg);
    }
}

fn draw_storage_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    acts: &mut Vec<UiAction>,
) {
    ScrollArea::vertical()
        .id_salt("lib-storage-scroll")
        .show(ui, |ui| {
            ui.heading(tr!(library_local_profiles));
            ui.horizontal_wrapped(|ui| {
                for p in props.profiles {
                    let is_active = p.id == props.active_profile_id;
                    if ui.selectable_label(is_active, &p.name).clicked() && !is_active {
                        acts.push(UiAction::SwitchProfile(p.id));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut form.new_profile_name)
                        .desired_width(150.0)
                        .hint_text(tr!(library_new_profile_name)),
                );
                if ui.button(tr!(library_create_profile)).clicked()
                    && !form.new_profile_name.trim().is_empty()
                {
                    acts.push(UiAction::CreateProfile(
                        form.new_profile_name.trim().to_owned(),
                    ));
                    form.new_profile_name.clear();
                }
                ui.add(
                    egui::TextEdit::singleline(&mut form.rename_profile_name)
                        .desired_width(150.0)
                        .hint_text(tr!(library_rename_active_profile)),
                );
                if ui.button(tr!(library_rename)).clicked()
                    && !form.rename_profile_name.trim().is_empty()
                {
                    acts.push(UiAction::RenameProfile {
                        id: props.active_profile_id,
                        name: form.rename_profile_name.trim().to_owned(),
                    });
                    form.rename_profile_name.clear();
                }
                if props.active_profile_id != 1 {
                    if form.confirm_delete_profile == Some(props.active_profile_id) {
                        if ui
                            .button(
                                RichText::new(tr!(library_confirm_delete_profile))
                                    .color(ui.visuals().error_fg_color),
                            )
                            .clicked()
                        {
                            acts.push(UiAction::DeleteProfile(props.active_profile_id));
                            form.confirm_delete_profile = None;
                        }
                        if ui.button(tr!(library_cancel)).clicked() {
                            form.confirm_delete_profile = None;
                        }
                    } else if ui.button(tr!(library_delete_active_profile)).clicked() {
                        form.confirm_delete_profile = Some(props.active_profile_id);
                    }
                }
            });

            ui.separator();
            ui.heading(tr!(library_privacy_playback_preferences));
            let mut priv_mode = props.private_mode;
            if ui
                .checkbox(
                    &mut priv_mode,
                    tr!(library_private_session_disable_watch_history_search_history_res),
                )
                .changed()
            {
                acts.push(UiAction::TogglePrivateSession);
            }
            let mut rec_watch = props.record_watch_history;
            if ui
                .checkbox(&mut rec_watch, tr!(library_record_local_watch_history))
                .changed()
            {
                acts.push(UiAction::SetRecordWatchHistory(rec_watch));
            }
            let mut rec_search = props.record_search_history;
            if ui
                .checkbox(&mut rec_search, tr!(library_record_local_search_history))
                .changed()
            {
                acts.push(UiAction::SetRecordSearchHistory(rec_search));
            }
            let mut resume_on = props.auto_resume;
            if ui
                .checkbox(
                    &mut resume_on,
                    tr!(library_auto_resume_playback_position_5s),
                )
                .changed()
            {
                acts.push(UiAction::SetAutoResume(resume_on));
            }
            let mut bg_play = props.background_playback;
            if ui
                .checkbox(
                    &mut bg_play,
                    tr!(library_continue_audio_playback_when_minimized),
                )
                .changed()
            {
                acts.push(UiAction::SetBackgroundPlayback(bg_play));
            }
            ui.horizontal(|ui| {
                ui.label(tr!(library_watch_history_retention));
                for (lbl, days) in [
                    (tr!(library_unlimited), None),
                    (tr!(library_7d), Some(7)),
                    (tr!(library_30d), Some(30)),
                    (tr!(library_90d), Some(90)),
                    (tr!(library_365d), Some(365)),
                ] {
                    if ui
                        .selectable_label(props.history_retention_days == days, lbl)
                        .clicked()
                    {
                        acts.push(UiAction::SetHistoryRetention(days));
                    }
                }
                ui.separator();
                ui.label(tr!(library_search_limit));
                for lim in [25usize, 50, 100, 500] {
                    if ui
                        .selectable_label(props.search_history_limit == lim, format!("{lim}"))
                        .clicked()
                    {
                        acts.push(UiAction::SetSearchHistoryLimit(lim));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                let mut persist = props.persist_queue;
                if ui
                    .checkbox(&mut persist, "Persist playback queue")
                    .changed()
                {
                    acts.push(UiAction::SetPersistQueue(persist));
                }
                egui::ComboBox::from_id_salt("lib-autoplay-policy")
                    .selected_text(format!("Autoplay: {}", props.autoplay_policy.label()))
                    .show_ui(ui, |ui| {
                        for pol in [
                            AutoplayPolicy::Off,
                            AutoplayPolicy::QueueOrPlaylist,
                            AutoplayPolicy::Related,
                            AutoplayPolicy::QueueThenRelated,
                        ] {
                            if ui
                                .selectable_label(props.autoplay_policy == pol, pol.label())
                                .clicked()
                            {
                                acts.push(UiAction::SetAutoplayPolicy(pol));
                            }
                        }
                    });
                let mut ryd = props.ryd_enabled;
                if ui
                    .checkbox(&mut ryd, "Return YouTube Dislike (opt-in external API)")
                    .changed()
                {
                    acts.push(UiAction::SetRydEnabled(ryd));
                }
                let mut da = props.dearrow_enabled;
                if ui
                    .checkbox(&mut da, "DeArrow clean titles (opt-in external API)")
                    .changed()
                {
                    acts.push(UiAction::SetDeArrowEnabled(da));
                }
            });

            ui.separator();
            ui.heading("Local Content Filters");
            ui.horizontal_wrapped(|ui| {
                let mut hs = props.hide_shorts;
                if ui.checkbox(&mut hs, "Hide Shorts").changed() {
                    acts.push(UiAction::SetHideShorts(hs));
                }
                let mut hw = props.hide_watched;
                if ui.checkbox(&mut hw, "Hide Watched Videos").changed() {
                    acts.push(UiAction::SetHideWatched(hw));
                }
                let mut hu = props.hide_upcoming;
                if ui.checkbox(&mut hu, "Hide Upcoming / Premieres").changed() {
                    acts.push(UiAction::SetHideUpcoming(hu));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut form.blocked_kw_input)
                        .desired_width(170.0)
                        .hint_text("Block keyword in titles..."),
                );
                if ui.button("Add Keyword").clicked() && !form.blocked_kw_input.trim().is_empty() {
                    acts.push(UiAction::AddBlockedKeyword(
                        form.blocked_kw_input.trim().to_owned(),
                    ));
                    form.blocked_kw_input.clear();
                }
                ui.add(
                    egui::TextEdit::singleline(&mut form.blocked_ch_input)
                        .desired_width(170.0)
                        .hint_text("Block channel name or ID..."),
                );
                if ui.button("Block Channel").clicked() && !form.blocked_ch_input.trim().is_empty()
                {
                    acts.push(UiAction::BlockChannel(
                        form.blocked_ch_input.trim().to_owned(),
                    ));
                    form.blocked_ch_input.clear();
                }
            });
            if !props.blocked_keywords.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Blocked keywords:");
                    for kw in props.blocked_keywords {
                        if ui.small_button(format!("{kw} x")).clicked() {
                            acts.push(UiAction::RemoveBlockedKeyword(kw.clone()));
                        }
                    }
                });
            }
            if !props.blocked_channels.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Blocked channels:");
                    for ch in props.blocked_channels {
                        if ui.small_button(format!("{ch} x")).clicked() {
                            acts.push(UiAction::UnblockChannel(ch.clone()));
                        }
                    }
                });
            }

            ui.separator();
            ui.heading(tr!(library_storage_disposable_caches));
            let st = props.stats;
            let mib = 1024.0 * 1024.0;
            let (mh, mm, dh, dm) = props.thumb_hit_stats;
            ui.label(format!(
                tr!(library_library_db_2_mib_history_subs_playlists_cache_db_2_mib_v),
                st.library_db_bytes as f64 / mib,
                st.history_count,
                st.subscription_count,
                st.playlist_count,
                st.cache_db_bytes as f64 / mib,
                st.meta_entry_count,
                st.thumb_disk_bytes as f64 / mib,
                st.thumb_disk_count,
                mh,
                mm,
                dh,
                dm,
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!(library_thumb_disk_budget));
                for mb in [8u64, 32, 64, 128, 256, 512] {
                    if ui
                        .selectable_label(
                            props.global_cfg.disk_thumb_budget_mb == mb,
                            format!("{mb} MiB"),
                        )
                        .clicked()
                    {
                        acts.push(UiAction::SetDiskThumbBudgetMb(mb));
                    }
                }
                let mut meta_on = props.global_cfg.meta_cache_enabled;
                if ui
                    .checkbox(&mut meta_on, tr!(library_metadata_cache))
                    .changed()
                {
                    acts.push(UiAction::SetMetaCacheEnabled(meta_on));
                }
                let mut offline_on = props.global_cfg.auto_offline_fallback;
                if ui
                    .checkbox(&mut offline_on, tr!(library_offline_cache_fallback))
                    .changed()
                {
                    acts.push(UiAction::SetAutoOfflineFallback(offline_on));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr!(library_refresh_stats)).clicked() {
                    acts.push(UiAction::RefreshStorageStats);
                }
                if ui.button(tr!(library_clear_disposable_caches)).clicked() {
                    acts.push(UiAction::ClearCachesOnly);
                }
                if form.confirm_clear_activity {
                    if ui
                        .button(
                            RichText::new(tr!(library_confirm_clear_profile_activity))
                                .color(ui.visuals().error_fg_color),
                        )
                        .clicked()
                    {
                        acts.push(UiAction::ClearProfileActivityData);
                        form.confirm_clear_activity = false;
                    }
                    if ui.button(tr!(library_cancel)).clicked() {
                        form.confirm_clear_activity = false;
                    }
                } else if ui
                    .button(tr!(library_clear_profile_history_resume_searches))
                    .clicked()
                {
                    form.confirm_clear_activity = true;
                }
            });

            ui.separator();
            ui.heading(tr!(library_import_export));
            if let Some(dir) = props.exports_dir {
                ui.label(
                    RichText::new(format!(tr!(library_exports_directory), dir.display()))
                        .size(11.5)
                        .color(ui.visuals().weak_text_color()),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr!(library_export_library_json)).clicked() {
                    acts.push(UiAction::ExportLibraryJson);
                }
                if ui.button(tr!(library_export_subscriptions_csv)).clicked() {
                    acts.push(UiAction::ExportSubscriptionsCsv);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut form.import_path_input)
                        .desired_width(280.0)
                        .hint_text(tr!(library_path_to_json_csv_yt_rs_ytm_rs_freetube_takeout)),
                );
                if ui.button(tr!(library_import_file)).clicked()
                    && !form.import_path_input.trim().is_empty()
                {
                    acts.push(UiAction::ImportLibraryFile(
                        form.import_path_input.trim().to_owned(),
                    ));
                }
            });

            ui.separator();
            ui.heading(tr!(library_sqlite_backups_recovery));
            ui.label(
                RichText::new(tr!(
                    library_warning_backup_files_ytdb_contain_your_private_watch_and
                ))
                .size(11.5)
                .color(ui.visuals().warn_fg_color),
            );
            ui.horizontal(|ui| {
                if ui.button(tr!(library_create_backup_now)).clicked() {
                    acts.push(UiAction::CreateBackupNow);
                }
                ui.label(format!(
                    tr!(library_retention_backups),
                    props.global_cfg.backup_retention
                ));
                for r in [5usize, 10, 20] {
                    if ui
                        .selectable_label(props.global_cfg.backup_retention == r, format!("{r}"))
                        .clicked()
                    {
                        acts.push(UiAction::SetBackupRetention(r));
                    }
                }
            });
            for b in props.backups {
                ui.horizontal(|ui| {
                    let kind = if b.auto_created {
                        tr!(library_auto)
                    } else {
                        tr!(library_manual)
                    };
                    ui.label(format!(
                        "{}  |  {:.1} KiB  |  schema v{}  |  [{kind}]",
                        b.file_name,
                        b.bytes as f64 / 1024.0,
                        b.schema_version
                    ));
                    if form.confirm_restore_backup.as_ref() == Some(&b.path) {
                        if ui
                            .button(tr!(library_replace_all_profiles_from_backup))
                            .clicked()
                        {
                            acts.push(UiAction::RestoreBackupFile(b.path.clone()));
                            form.confirm_restore_backup = None;
                        }
                        if ui.button(tr!(library_cancel)).clicked() {
                            form.confirm_restore_backup = None;
                        }
                    } else if ui.small_button(tr!(library_restore)).clicked() {
                        form.confirm_restore_backup = Some(b.path.clone());
                    }
                    if ui.small_button(tr!(library_delete)).clicked() {
                        acts.push(UiAction::DeleteBackupFile(b.file_name.clone()));
                    }
                });
            }
        });
}

// ---------- FP4.5D.8A Settings navigation, Appearance, Window, Audio and power ----------

const SETTINGS_HEADING_SIZE: f32 = 28.0;
const SETTINGS_CATEGORY_SIZE: f32 = 24.0;
const SETTINGS_GROUP_SIZE: f32 = 16.0;
const SETTINGS_ROW_TITLE_SIZE: f32 = 14.0;
const SETTINGS_SUPPORTING_SIZE: f32 = 12.5;
const SETTINGS_NAV_W: f32 = 220.0;
const SETTINGS_NAV_COMPACT_W: f32 = 190.0;
const SETTINGS_NAV_ROW_H: f32 = 44.0;
const SETTINGS_NAV_ROW_RADIUS: u8 = 9;
const SETTINGS_ROW_MIN_H: f32 = 72.0;
const SETTINGS_CARD_RADIUS: u8 = 12;
const SETTINGS_CARD_PAD: f32 = 16.0;
const SETTINGS_TOGGLE_W: f32 = 42.0;
const SETTINGS_TOGGLE_H: f32 = 24.0;
const SETTINGS_TOGGLE_THUMB: f32 = 18.0;
const SETTINGS_BUTTON_H: f32 = 36.0;
const SETTINGS_DROPDOWN_H: f32 = 38.0;
const SETTINGS_SEARCH_H: f32 = 38.0;
const SETTINGS_SEARCH_RADIUS: u8 = 19;
const SETTINGS_MENU_RADIUS: u8 = 11;
const SETTINGS_TOGGLE_SECS: f32 = 0.16;
const SETTINGS_APPEAR_SECS: f32 = 0.18;
const SETTINGS_SHORTCUT_ROW_MIN_H: f32 = 52.0;
const SETTINGS_KEYCAP_MIN_H: f32 = 28.0;
const SETTINGS_KEYCAP_RADIUS: u8 = 6;
const SETTINGS_KEYCAP_FONT_SIZE: f32 = 12.0;
const SETTINGS_REBIND_MIN_W: f32 = 75.0;
const SETTINGS_SHORTCUT_BTN_H: f32 = 32.0;

fn settings_menu_bg() -> Color32 {
    design::shell_popup_bg()
}

fn settings_lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

struct SettingsPalette {
    text: Color32,
    muted: Color32,
    surface: Color32,
    hover: Color32,
    border: Color32,
    control: Color32,
    selected: Color32,
    selected_border: Color32,
    accent: Color32,
}

fn settings_palette(ui: &Ui) -> SettingsPalette {
    let v = ui.visuals();
    let accent = if v.dark_mode {
        Color32::from_rgb(0xBF, 0x50, 0x6C)
    } else {
        Color32::from_rgb(0xAE, 0x3B, 0x56)
    };
    SettingsPalette {
        text: v.text_color(),
        muted: v.weak_text_color(),
        surface: v.window_fill,
        hover: v.widgets.hovered.bg_fill,
        border: v.window_stroke.color,
        control: v.widgets.inactive.bg_fill,
        selected: v.selection.bg_fill,
        selected_border: settings_lerp_color(v.selection.bg_fill, accent, 0.6),
        accent,
    }
}

/// `(nav_width, stacked_above_content, gap)` for a given content width.
fn settings_layout_metrics(avail_w: f32) -> (f32, bool, f32) {
    if avail_w < 760.0 {
        (0.0, true, 16.0)
    } else if avail_w <= 1100.0 {
        (SETTINGS_NAV_COMPACT_W, false, 20.0)
    } else {
        (SETTINGS_NAV_W, false, 26.0)
    }
}

fn settings_visible_indices(query: &str) -> Vec<usize> {
    (0..SETTINGS.len())
        .filter(|&i| settings_match(i, query))
        .collect()
}

fn settings_resolve_section(current: usize, query: &str) -> Option<usize> {
    if current < SETTINGS.len() && settings_match(current, query) {
        Some(current)
    } else {
        settings_visible_indices(query).into_iter().next()
    }
}

fn close_behavior_enabled(behavior: CloseBehavior, tray_enabled: bool, tray_cap: bool) -> bool {
    behavior != CloseBehavior::MinimizeToTray || (tray_enabled && tray_cap)
}

fn settings_audio_device_label(devices: &[AudioDeviceEntry], selected: &str) -> String {
    if selected == "auto" {
        "Autoselect (OS Default)".to_owned()
    } else {
        devices
            .iter()
            .find(|dev| dev.name == selected)
            .map_or_else(|| selected.to_owned(), |dev| dev.description.clone())
    }
}

fn settings_audio_device_at(devices: &[AudioDeviceEntry], item_index: usize) -> String {
    if item_index == 0 {
        "auto".to_owned()
    } else {
        devices
            .get(item_index - 1)
            .map_or_else(|| "auto".to_owned(), |dev| dev.name.clone())
    }
}

/// Reset target for appearance: default scheme, plus whether motion must be turned back on.
fn appearance_reset_target(reduced_motion: bool) -> (crate::storage::global::Scheme, bool) {
    (Default::default(), reduced_motion)
}

fn settings_section_id() -> egui::Id {
    egui::Id::unique("fp45d8a-settings-section")
}

fn paint_settings_category_glyph(p: &egui::Painter, index: usize, c: Pos2, sz: f32, col: Color32) {
    let s = sz / 18.0;
    let pt = |x: f32, y: f32| c + vec2((x - 9.0) * s, (y - 9.0) * s);
    let st = Stroke::new((1.6 * s).max(1.2), col);
    match index {
        0 => {
            p.circle_stroke(pt(9.0, 9.0), 6.2 * s, st);
            for (x, y) in [(6.8, 6.8), (11.2, 6.8), (6.8, 11.2)] {
                p.circle_filled(pt(x, y), (1.15 * s).max(0.9), col);
            }
        }
        1 => {
            let r = Rect::from_min_max(pt(3.0, 4.5), pt(15.0, 13.5));
            p.rect_stroke(r, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            p.line_segment([pt(3.0, 8.0), pt(15.0, 8.0)], st);
            p.circle_filled(pt(5.6, 6.2), (0.9 * s).max(0.8), col);
            p.circle_filled(pt(8.4, 6.2), (0.9 * s).max(0.8), col);
        }
        2 => {
            let cone = vec![pt(3.0, 9.0), pt(7.0, 9.0), pt(12.0, 5.0), pt(12.0, 13.0)];
            p.add(egui::Shape::convex_polygon(cone, col, Stroke::NONE));
            p.add(egui::Shape::closed_line(
                vec![pt(14.0, 7.0), pt(15.2, 9.0), pt(14.0, 11.0)],
                st,
            ));
            p.add(egui::Shape::closed_line(
                vec![pt(15.6, 5.2), pt(17.0, 9.0), pt(15.6, 12.8)],
                st,
            ));
        }
        3 => {
            p.line_segment([pt(9.0, 3.0), pt(9.0, 4.8)], st);
            p.add(egui::Shape::closed_line(
                vec![
                    pt(5.5, 10.0),
                    pt(6.0, 6.5),
                    pt(9.0, 5.0),
                    pt(12.0, 6.5),
                    pt(12.5, 10.0),
                    pt(13.0, 13.5),
                ],
                st,
            ));
            p.line_segment([pt(5.0, 13.5), pt(13.0, 13.5)], st);
            p.circle_filled(pt(9.0, 15.8), (1.1 * s).max(0.9), col);
        }
        4 => {
            p.line_segment([pt(7.0, 3.0), pt(7.0, 6.5)], st);
            p.line_segment([pt(11.0, 3.0), pt(11.0, 6.5)], st);
            let r = Rect::from_min_max(pt(5.5, 6.5), pt(12.5, 11.0));
            p.rect_stroke(r, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            p.line_segment([pt(9.0, 11.0), pt(9.0, 15.0)], st);
        }
        5 => {
            let r = Rect::from_min_max(pt(2.5, 6.0), pt(15.5, 12.5));
            p.rect_stroke(r, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            for x in [5.5, 9.0, 12.5] {
                p.circle_filled(pt(x, 8.4), (0.8 * s).max(0.7), col);
            }
            p.line_segment([pt(6.5, 10.8), pt(11.5, 10.8)], st);
        }
        6 => {
            p.circle_stroke(pt(9.0, 9.0), 6.8 * s, st);
            p.circle_filled(pt(9.0, 6.6), (1.1 * s).max(0.9), col);
            p.line_segment([pt(9.0, 9.2), pt(9.0, 12.8)], st);
        }
        _ => {}
    }
}

fn settings_nav_row(
    ui: &mut Ui,
    index: usize,
    label: &str,
    selected: bool,
    pal: &SettingsPalette,
    width: Option<f32>,
) -> bool {
    let font = FontId::proportional(13.0);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), pal.text)
        .size()
        .x;
    let w = width
        .unwrap_or(text_w + 74.0)
        .min(ui.available_width().max(90.0));
    let (rect, resp) = ui.allocate_exact_size(vec2(w, SETTINGS_NAV_ROW_H), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("hov"),
            resp.hovered() || resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        if selected {
            p.rect_filled(
                rect,
                CornerRadius::same(SETTINGS_NAV_ROW_RADIUS),
                pal.selected,
            );
            p.rect_stroke(
                rect,
                CornerRadius::same(SETTINGS_NAV_ROW_RADIUS),
                Stroke::new(1.0, pal.selected_border),
                egui::StrokeKind::Inside,
            );
        } else if hover_t > 0.01 {
            p.rect_filled(
                rect,
                CornerRadius::same(SETTINGS_NAV_ROW_RADIUS),
                pal.hover.gamma_multiply(hover_t),
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect.expand(1.0),
                CornerRadius::same(SETTINGS_NAV_ROW_RADIUS),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let fg = if selected {
            pal.text
        } else {
            settings_lerp_color(pal.muted, pal.text, hover_t)
        };
        let center = rect.center();
        paint_settings_category_glyph(
            p,
            index,
            Pos2::new(rect.left() + 11.0 + 9.5, center.y),
            19.0,
            fg,
        );
        p.text(
            Pos2::new(rect.left() + 11.0 + 19.0 + 11.0, center.y),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
        let chev_x = rect.right() - 11.0 - 9.0;
        let chev_col = if selected {
            fg
        } else {
            fg.gamma_multiply(0.55)
        };
        let cst = Stroke::new(1.5, chev_col);
        p.line_segment(
            [
                Pos2::new(chev_x, center.y - 4.0),
                Pos2::new(chev_x + 5.0, center.y),
            ],
            cst,
        );
        p.line_segment(
            [
                Pos2::new(chev_x + 5.0, center.y),
                Pos2::new(chev_x, center.y + 4.0),
            ],
            cst,
        );
    }
    if resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn draw_settings_search(ui: &mut Ui, search: &mut String, pal: &SettingsPalette, width: f32) {
    let w = width.min(ui.available_width().max(120.0));
    let (rect, _) = ui.allocate_exact_size(vec2(w, SETTINGS_SEARCH_H), Sense::hover());
    let focus_id = egui::Id::unique("fp45d8a-settings-search-focus");
    let prev_focused = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(focus_id))
        .unwrap_or(false);
    let focus_t = design::timed_bool(
        ui,
        focus_id.with("anim"),
        prev_focused,
        design::SHELL_HOVER_SECS,
    );
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let radius = CornerRadius::same(SETTINGS_SEARCH_RADIUS);
        p.rect_filled(
            rect,
            radius,
            settings_lerp_color(pal.control, pal.hover, focus_t),
        );
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, settings_lerp_color(pal.border, pal.muted, focus_t)),
            egui::StrokeKind::Inside,
        );
        super::icons::Icon::Search.paint_at(
            p,
            Pos2::new(rect.left() + 21.0, rect.center().y),
            pal.muted,
        );
    }
    let clear_reserve = if search.is_empty() { 12.0 } else { 40.0 };
    let edit_left = rect.left() + 40.0;
    let edit_right = (rect.right() - clear_reserve).max(edit_left + 40.0);
    let edit_rect = Rect::from_min_max(
        Pos2::new(edit_left, rect.center().y - 10.0),
        Pos2::new(edit_right, rect.center().y + 10.0),
    );
    let mut edit_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(edit_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    edit_ui.visuals_mut().override_text_color = Some(pal.text);
    edit_ui.visuals_mut().widgets.inactive.fg_stroke = Stroke::new(1.0, pal.muted);
    let edit = edit_ui.add(
        egui::TextEdit::singleline(search)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_width(edit_rect.width())
            .hint_text("Find a settings category")
            .id_salt("settings-category-search"),
    );
    let focused = edit.has_focus();
    ui.ctx().data_mut(|d| d.insert_temp(focus_id, focused));
    if !search.is_empty() {
        let clear_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 21.0, rect.center().y),
            vec2(28.0, 28.0),
        );
        let clear = ui.interact(clear_rect, edit.id.with("clear"), Sense::click());
        clear.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Clear settings search")
        });
        super::icons::Icon::Close.paint_at(ui.painter(), clear_rect.center(), pal.muted);
        if clear.hovered() {
            clear
                .clone()
                .on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        if clear.clicked() {
            search.clear();
        }
    }
}

fn settings_panel_header(ui: &mut Ui, title: &str, desc: &str, pal: &SettingsPalette) {
    ui.label(
        RichText::new(title)
            .size(SETTINGS_CATEGORY_SIZE)
            .strong()
            .color(pal.text),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(desc)
            .size(SETTINGS_SUPPORTING_SIZE)
            .color(pal.muted),
    );
    ui.add_space(22.0);
}

fn settings_group(
    ui: &mut Ui,
    title: &str,
    pal: &SettingsPalette,
    add_contents: impl FnOnce(&mut Ui),
) {
    ui.label(
        RichText::new(title)
            .size(SETTINGS_GROUP_SIZE)
            .strong()
            .color(pal.text),
    );
    ui.add_space(9.0);
    egui::Frame::NONE
        .fill(pal.surface)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(SETTINGS_CARD_RADIUS))
        .show(ui, |ui| {
            add_contents(ui);
        });
    ui.add_space(22.0);
}

fn settings_notice(ui: &mut Ui, text: &str, pal: &SettingsPalette) {
    egui::Frame::NONE
        .fill(pal.surface)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin {
            left: 13,
            right: 13,
            top: 11,
            bottom: 11,
        })
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(12.0)
                    .color(ui.visuals().warn_fg_color),
            );
        });
    ui.add_space(16.0);
}

struct SettingsRowLayout {
    control: Rect,
}

#[allow(clippy::too_many_arguments)]
fn settings_row_layout(
    ui: &mut Ui,
    first: bool,
    title: &str,
    meta: Option<&str>,
    enabled: bool,
    pal: &SettingsPalette,
    control_w: f32,
    control_h: f32,
    stack_control: bool,
    min_h: f32,
    highlight: bool,
    last: bool,
) -> SettingsRowLayout {
    let avail_w = ui.available_width().max(120.0);
    let text_w = if stack_control {
        avail_w - SETTINGS_CARD_PAD * 2.0
    } else {
        (avail_w - SETTINGS_CARD_PAD * 2.0 - control_w - 18.0).max(120.0)
    };
    let alpha = if enabled { 1.0 } else { 0.55 };
    let make_galley = |text: &str, size: f32, color: Color32| {
        let mut job = egui::text::LayoutJob::single_section(
            text.to_owned(),
            egui::TextFormat {
                font_id: FontId::proportional(size),
                color,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: text_w,
            max_rows: usize::MAX,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        job
    };
    let p = ui.painter();
    let title_galley = p.layout_job(make_galley(
        title,
        SETTINGS_ROW_TITLE_SIZE,
        pal.text.gamma_multiply(alpha),
    ));
    let meta_galley = meta.map(|m| {
        p.layout_job(make_galley(
            m,
            SETTINGS_SUPPORTING_SIZE,
            pal.muted.gamma_multiply(alpha),
        ))
    });
    let text_block_h =
        title_galley.size().y + meta_galley.as_ref().map_or(0.0, |g| 4.0 + g.size().y);
    let row_h = if stack_control {
        13.0 + text_block_h + 10.0 + control_h + 13.0
    } else {
        (26.0 + text_block_h.max(0.0))
            .max(min_h)
            .max(control_h + 26.0)
    };
    let (rect, _) = ui.allocate_exact_size(vec2(avail_w, row_h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if highlight {
            p.rect_filled(
                rect,
                CornerRadius {
                    nw: if first { SETTINGS_CARD_RADIUS } else { 0 },
                    ne: if first { SETTINGS_CARD_RADIUS } else { 0 },
                    sw: if last { SETTINGS_CARD_RADIUS } else { 0 },
                    se: if last { SETTINGS_CARD_RADIUS } else { 0 },
                },
                pal.selected,
            );
            let bar_top = rect.top() + if first { 6.0 } else { 0.0 };
            let bar_bottom = rect.bottom() - if last { 6.0 } else { 0.0 };
            p.rect_filled(
                Rect::from_min_max(
                    Pos2::new(rect.left(), bar_top),
                    Pos2::new(rect.left() + 3.0, bar_bottom),
                ),
                CornerRadius::ZERO,
                pal.accent,
            );
        }
        if !first {
            p.line_segment(
                [
                    Pos2::new(rect.left(), rect.top()),
                    Pos2::new(rect.right(), rect.top()),
                ],
                Stroke::new(1.0, pal.border),
            );
        }
        let text_top = if stack_control {
            rect.top() + 13.0
        } else {
            rect.center().y - text_block_h * 0.5
        };
        let text_x = rect.left() + SETTINGS_CARD_PAD;
        let title_h = title_galley.size().y;
        p.galley(
            Pos2::new(text_x, text_top),
            title_galley,
            pal.text.gamma_multiply(alpha),
        );
        if let Some(g) = meta_galley {
            p.galley(
                Pos2::new(text_x, text_top + title_h + 4.0),
                g,
                pal.muted.gamma_multiply(alpha),
            );
        }
    }
    let control = if stack_control {
        Rect::from_min_size(
            Pos2::new(
                rect.left() + SETTINGS_CARD_PAD,
                rect.top() + 13.0 + text_block_h + 10.0,
            ),
            vec2(control_w, control_h),
        )
    } else {
        Rect::from_min_size(
            Pos2::new(
                rect.right() - SETTINGS_CARD_PAD - control_w,
                rect.center().y - control_h * 0.5,
            ),
            vec2(control_w, control_h),
        )
    };
    SettingsRowLayout { control }
}

fn settings_toggle_row(
    ui: &mut Ui,
    title: &str,
    meta: &str,
    value: bool,
    enabled: bool,
    first: bool,
    pal: &SettingsPalette,
) -> bool {
    let layout = settings_row_layout(
        ui,
        first,
        title,
        Some(meta),
        enabled,
        pal,
        SETTINGS_TOGGLE_W,
        SETTINGS_TOGGLE_H,
        false,
        SETTINGS_ROW_MIN_H,
        false,
        false,
    );
    let rect = layout.control;
    let resp = ui.interact(
        rect,
        ui.make_persistent_id(("settings-toggle", title)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, enabled, value, title));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let t = design::timed_bool(ui, resp.id.with("anim"), value, SETTINGS_TOGGLE_SECS);
        let alpha = if enabled { 1.0 } else { 0.52 };
        let bg = settings_lerp_color(Color32::from_rgb(0x3A, 0x3B, 0x43), pal.accent, t)
            .gamma_multiply(alpha);
        let border = settings_lerp_color(Color32::from_rgb(0x66, 0x68, 0x75), pal.accent, t)
            .gamma_multiply(alpha);
        let radius = CornerRadius::same((SETTINGS_TOGGLE_H * 0.5) as u8);
        p.rect_filled(rect, radius, bg);
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let thumb_off = rect.left() + 2.0 + SETTINGS_TOGGLE_THUMB * 0.5;
        let travel = SETTINGS_TOGGLE_W - 4.0 - SETTINGS_TOGGLE_THUMB;
        let thumb = settings_lerp_color(Color32::from_rgb(0xD8, 0xDA, 0xE0), Color32::WHITE, t)
            .gamma_multiply(alpha);
        p.circle_filled(
            Pos2::new(thumb_off + travel * t, rect.center().y),
            SETTINGS_TOGGLE_THUMB * 0.5,
            thumb,
        );
        if resp.has_focus() {
            p.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same((SETTINGS_TOGGLE_H * 0.5 + 2.0) as u8),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
    }
    if enabled && resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

fn settings_button_row(
    ui: &mut Ui,
    title: &str,
    meta: &str,
    button_label: &str,
    enabled: bool,
    first: bool,
    pal: &SettingsPalette,
) -> bool {
    let label_w = ui
        .painter()
        .layout_no_wrap(
            button_label.to_owned(),
            FontId::proportional(13.0),
            pal.text,
        )
        .size()
        .x;
    let control_w = (label_w + 26.0).max(90.0);
    let stack = ui.available_width() < 520.0;
    let layout = settings_row_layout(
        ui,
        first,
        title,
        Some(meta),
        enabled,
        pal,
        control_w,
        SETTINGS_BUTTON_H,
        stack,
        SETTINGS_ROW_MIN_H,
        false,
        false,
    );
    let rect = layout.control;
    let resp = ui.interact(
        rect,
        ui.make_persistent_id(("settings-btn", title)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, button_label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("hov"),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let alpha = if enabled { 1.0 } else { 0.55 };
        let bg = settings_lerp_color(pal.control, pal.hover, hover_t).gamma_multiply(alpha);
        let border = settings_lerp_color(pal.border, pal.muted, hover_t).gamma_multiply(alpha);
        p.rect_filled(rect, CornerRadius::same(8), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        if resp.has_focus() {
            p.rect_stroke(
                rect.expand(1.0),
                CornerRadius::same(9),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            button_label,
            FontId::proportional(13.0),
            pal.text.gamma_multiply(alpha),
        );
    }
    if enabled && resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

fn settings_value_row(
    ui: &mut Ui,
    title: &str,
    meta: &str,
    value: &str,
    first: bool,
    pal: &SettingsPalette,
) {
    let avail_w = ui.available_width().max(120.0);
    let stack = avail_w < 520.0;
    let value_w = ui
        .painter()
        .layout_no_wrap(value.to_owned(), FontId::proportional(13.0), pal.muted)
        .size()
        .x
        .max(120.0);
    let layout = settings_row_layout(
        ui,
        first,
        title,
        Some(meta),
        true,
        pal,
        value_w,
        24.0,
        stack,
        SETTINGS_ROW_MIN_H,
        false,
        false,
    );
    let rect = layout.control;
    if ui.is_rect_visible(rect) {
        ui.painter().text(
            Pos2::new(rect.right(), rect.center().y),
            Align2::RIGHT_CENTER,
            value,
            FontId::proportional(13.0),
            pal.muted,
        );
    }
}

fn settings_card_status_line(ui: &mut Ui, text: &str, pal: &SettingsPalette) {
    let avail_w = ui.available_width().max(120.0);
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat {
            font_id: FontId::proportional(SETTINGS_SUPPORTING_SIZE),
            color: pal.muted,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: (avail_w - SETTINGS_CARD_PAD * 2.0).max(60.0),
        max_rows: usize::MAX,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.painter().layout_job(job);
    let h = galley.size().y + 26.0;
    let (rect, _) = ui.allocate_exact_size(vec2(avail_w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.line_segment(
            [
                Pos2::new(rect.left(), rect.top()),
                Pos2::new(rect.right(), rect.top()),
            ],
            Stroke::new(1.0, pal.border),
        );
        p.galley(
            Pos2::new(rect.left() + SETTINGS_CARD_PAD, rect.top() + 13.0),
            galley,
            pal.muted,
        );
    }
}

fn settings_capture_note(ui: &mut Ui, label: &str, pal: &SettingsPalette) -> bool {
    let avail_w = ui.available_width().max(200.0);
    let btn_w = (ui
        .painter()
        .layout_no_wrap("Cancel".to_owned(), FontId::proportional(13.0), pal.text)
        .size()
        .x
        + 26.0)
        .max(SETTINGS_REBIND_MIN_W);
    let text = format!("Listening for {label}. Press Esc to cancel.");
    let text_w = (avail_w - 26.0 - btn_w - 10.0).max(80.0);
    let mut job = egui::text::LayoutJob::single_section(
        text,
        egui::TextFormat {
            font_id: FontId::proportional(SETTINGS_SUPPORTING_SIZE),
            color: pal.text,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: text_w,
        max_rows: usize::MAX,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.painter().layout_job(job);
    let text_h = galley.size().y;
    let h = (text_h + 22.0).max(SETTINGS_BUTTON_H + 22.0);
    let (rect, _) = ui.allocate_exact_size(vec2(avail_w, h), Sense::hover());
    let btn_rect = Rect::from_min_size(
        Pos2::new(
            rect.right() - 13.0 - btn_w,
            rect.center().y - SETTINGS_BUTTON_H * 0.5,
        ),
        vec2(btn_w, SETTINGS_BUTTON_H),
    );
    let resp = ui.interact(
        btn_rect,
        ui.make_persistent_id("settings-cancel-rebind"),
        Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Cancel rebinding"));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(9), pal.surface);
        p.rect_stroke(
            rect,
            CornerRadius::same(9),
            Stroke::new(1.0, pal.accent),
            egui::StrokeKind::Inside,
        );
        p.galley(
            Pos2::new(rect.left() + 13.0, rect.top() + (h - text_h) * 0.5),
            galley,
            pal.text,
        );
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("hov"),
            resp.hovered() || resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        let bg = settings_lerp_color(pal.control, pal.hover, hover_t);
        let border = settings_lerp_color(pal.border, pal.muted, hover_t);
        p.rect_filled(btn_rect, CornerRadius::same(8), bg);
        p.rect_stroke(
            btn_rect,
            CornerRadius::same(8),
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        if resp.has_focus() {
            p.rect_stroke(
                btn_rect.expand(1.0),
                CornerRadius::same(9),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        p.text(
            btn_rect.center(),
            Align2::CENTER_CENTER,
            "Cancel",
            FontId::proportional(13.0),
            pal.text,
        );
    }
    if resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    ui.add_space(16.0);
    resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn settings_shortcut_row(
    ui: &mut Ui,
    id: &str,
    label: &str,
    combo: &str,
    capturing: bool,
    first: bool,
    last: bool,
    pal: &SettingsPalette,
) -> bool {
    let font = FontId::proportional(SETTINGS_KEYCAP_FONT_SIZE);
    let tokens: Vec<&str> = combo.split('+').filter(|t| !t.is_empty()).collect();
    let tokens = if tokens.is_empty() {
        vec!["—"]
    } else {
        tokens
    };
    let mut cap_widths: Vec<f32> = Vec::with_capacity(tokens.len());
    for token in &tokens {
        let w = ui
            .painter()
            .layout_no_wrap((*token).to_owned(), font.clone(), pal.text)
            .size()
            .x
            + 16.0;
        cap_widths.push(w.max(SETTINGS_KEYCAP_MIN_H));
    }
    let cap_h = (SETTINGS_KEYCAP_FONT_SIZE * 1.2 + 10.0).max(SETTINGS_KEYCAP_MIN_H);
    let btn_label = if capturing { "Press key…" } else { "Rebind" };
    let btn_w = (ui
        .painter()
        .layout_no_wrap(btn_label.to_owned(), font.clone(), pal.text)
        .size()
        .x
        + 26.0)
        .max(SETTINGS_REBIND_MIN_W);
    let cap_gap = 4.0;
    let group_gap = 12.0;
    let caps_w: f32 =
        cap_widths.iter().sum::<f32>() + cap_gap * (cap_widths.len().saturating_sub(1) as f32);
    let total_w = caps_w + group_gap + btn_w;
    let control_h = SETTINGS_SHORTCUT_BTN_H.max(cap_h);
    let stack = ui.available_width() < 560.0;
    let layout = settings_row_layout(
        ui,
        first,
        label,
        None,
        true,
        pal,
        total_w,
        control_h,
        stack,
        SETTINGS_SHORTCUT_ROW_MIN_H,
        capturing,
        last,
    );
    let control = layout.control;
    let btn_rect = Rect::from_min_size(
        Pos2::new(
            control.right() - btn_w,
            control.center().y - SETTINGS_SHORTCUT_BTN_H * 0.5,
        ),
        vec2(btn_w, SETTINGS_SHORTCUT_BTN_H),
    );
    let btn_resp = ui.interact(
        btn_rect,
        ui.make_persistent_id(("settings-rebind", id)),
        Sense::click(),
    );
    btn_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Rebind {label}"))
    });
    if ui.is_rect_visible(control) {
        let p = ui.painter();
        let mut x = control.left();
        for (token, w) in tokens.iter().zip(cap_widths.iter()) {
            let rect = Rect::from_min_size(
                Pos2::new(x, control.center().y - cap_h * 0.5),
                vec2(*w, cap_h),
            );
            p.rect_filled(
                rect,
                CornerRadius::same(SETTINGS_KEYCAP_RADIUS),
                pal.control,
            );
            p.rect_stroke(
                rect,
                CornerRadius::same(SETTINGS_KEYCAP_RADIUS),
                Stroke::new(1.0, pal.border),
                egui::StrokeKind::Inside,
            );
            p.line_segment(
                [
                    Pos2::new(rect.left() + 3.0, rect.bottom() - 1.0),
                    Pos2::new(rect.right() - 3.0, rect.bottom() - 1.0),
                ],
                Stroke::new(1.0, pal.border),
            );
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                *token,
                font.clone(),
                pal.text,
            );
            x += w + cap_gap;
        }
        let hover_t = design::timed_bool(
            ui,
            btn_resp.id.with("hov"),
            btn_resp.hovered() || btn_resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        let bg = settings_lerp_color(pal.control, pal.hover, hover_t);
        let border = settings_lerp_color(pal.border, pal.muted, hover_t);
        p.rect_filled(btn_rect, CornerRadius::same(8), bg);
        p.rect_stroke(
            btn_rect,
            CornerRadius::same(8),
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        if btn_resp.has_focus() {
            p.rect_stroke(
                btn_rect.expand(1.0),
                CornerRadius::same(9),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        p.text(
            btn_rect.center(),
            Align2::CENTER_CENTER,
            btn_label,
            font,
            pal.text,
        );
    }
    if btn_resp.hovered() {
        btn_resp
            .clone()
            .on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    btn_resp.clicked()
}

const SHORTCUT_GROUPS: [(&str, &[&str]); 3] = [
    (
        "Playback",
        &[
            "play_pause",
            "seek_back_5",
            "seek_forward_5",
            "seek_back_10",
            "seek_forward_10",
            "seek_start",
            "seek_end",
            "volume_up",
            "volume_down",
            "toggle_mute",
            "toggle_fullscreen",
            "toggle_captions",
            "speed_down",
            "speed_up",
            "frame_back",
            "frame_forward",
            "screenshot",
        ],
    ),
    (
        "Queue and chapters",
        &["next_queue", "prev_queue", "prev_chapter", "next_chapter"],
    ),
    (
        "Navigation and player modes",
        &[
            "nav_back",
            "nav_forward",
            "focus_search",
            "toggle_pip",
            "toggle_miniplayer",
            "toggle_audio_only",
            "toggle_always_on_top",
        ],
    ),
];

fn shortcut_group_index(id: &str) -> usize {
    SHORTCUT_GROUPS
        .iter()
        .position(|(_, ids)| ids.contains(&id))
        .unwrap_or(2)
}

fn about_build_meta_line(info: crate::platform::version::BuildInfo) -> String {
    format!(
        "{} · {} · {} · commit {} · DB schema v{}",
        info.channel, info.target, info.profile, info.commit, info.schema_version
    )
}

fn about_update_status_text(checking: bool, status: Option<&str>, configured: bool) -> String {
    if let Some(s) = status {
        s.to_owned()
    } else if checking {
        "Checking…".to_owned()
    } else if !configured {
        "Updates: manual/unconfigured (no signed release endpoint configured for this build)."
            .to_owned()
    } else {
        "Updates: signed endpoint configured.".to_owned()
    }
}

struct SettingsSelectItem {
    label: String,
    selected: bool,
    enabled: bool,
}

#[derive(Clone)]
struct SettingsDropdownState {
    id: String,
    anchor: Rect,
    opened_at: f64,
}

fn settings_dropdown_id() -> egui::Id {
    egui::Id::unique("fp45d8a-settings-dropdown")
}

fn settings_menu_item(ui: &mut Ui, width: f32, item: &SettingsSelectItem) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, 34.0),
        if item.enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, item.enabled, item.label.clone())
    });
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if item.enabled && (resp.hovered() || resp.has_focus()) {
            p.rect_filled(rect, CornerRadius::same(6), Color32::from_white_alpha(21));
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(6),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let alpha = if item.enabled { 1.0 } else { 0.38 };
        let fg = Color32::from_rgb(0xEC, 0xED, 0xF0).gamma_multiply(alpha);
        let mut job = egui::text::LayoutJob::single_section(
            item.label.clone(),
            egui::TextFormat {
                font_id: FontId::proportional(13.0),
                color: fg,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: (width - 36.0).max(40.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let galley = p.layout_job(job);
        let gh = galley.size().y;
        p.galley(
            Pos2::new(rect.left() + 10.0, rect.center().y - gh * 0.5),
            galley,
            fg,
        );
        if item.selected {
            let cx = rect.right() - 18.0;
            let cy = rect.center().y;
            let cst = Stroke::new(
                1.6,
                Color32::from_rgb(0xE8, 0x7A, 0x94).gamma_multiply(alpha),
            );
            p.line_segment(
                [Pos2::new(cx - 4.0, cy), Pos2::new(cx - 1.0, cy + 3.0)],
                cst,
            );
            p.line_segment(
                [Pos2::new(cx - 1.0, cy + 3.0), Pos2::new(cx + 4.5, cy - 4.0)],
                cst,
            );
        }
    }
    if item.enabled {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    item.enabled && resp.clicked()
}

fn draw_settings_menu(
    ctx: &egui::Context,
    state: &SettingsDropdownState,
    items: &[SettingsSelectItem],
) -> (Option<usize>, bool) {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return (None, true);
    }
    let now = ctx.input(|i| i.time);
    let enter_t = popup_enter_progress(ctx, state.opened_at, now);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let pop_w = state
        .anchor
        .width()
        .max(240.0)
        .min((screen.width() - 16.0).max(160.0));
    let content_h = items.len() as f32 * 34.0 + 10.0;
    let max_h = (screen.height() - 16.0).max(60.0);
    let est_h = content_h.min(max_h);
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - pop_w - 8.0).max(min_x);
    let pos_x = state.anchor.left().clamp(min_x, max_x);
    let base_y = if state.anchor.bottom() + 5.0 + est_h > screen.bottom() - 8.0 {
        (state.anchor.top() - est_h - 5.0).max(screen.top() + 8.0)
    } else {
        (state.anchor.bottom() + 5.0).max(screen.top() + 8.0)
    };
    let pos_y = base_y - (1.0 - enter_t) * 5.0;

    let mut picked: Option<usize> = None;
    let mut popup_rect = Rect::NOTHING;
    let _ = egui::Area::new(egui::Id::unique((
        "fp45d8a-settings-menu",
        state.id.clone(),
    )))
    .order(egui::Order::Tooltip)
    .fixed_pos(Pos2::new(pos_x, pos_y))
    .show(ctx, |ui| {
        ui.set_width(pop_w);
        if enter_t < 1.0 {
            ui.multiply_opacity(enter_t);
        }
        let frame = egui::Frame::NONE
            .fill(fade(settings_menu_bg()))
            .stroke(Stroke::new(1.0, fade(design::MENU_BORDER)))
            .corner_radius(CornerRadius::same(SETTINGS_MENU_RADIUS))
            .shadow(Shadow {
                offset: [0, 12],
                blur: 35,
                spread: 0,
                color: fade(Color32::from_black_alpha(153)),
            })
            .inner_margin(egui::Margin::same(5))
            .show(ui, |ui| {
                let iw = pop_w - 10.0;
                ui.set_width(iw);
                ui.spacing_mut().item_spacing.y = 0.0;
                ScrollArea::vertical()
                    .max_height((max_h - 10.0).max(34.0))
                    .show(ui, |ui| {
                        ui.set_width(iw);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (i, item) in items.iter().enumerate() {
                            if settings_menu_item(ui, iw, item) {
                                picked = Some(i);
                            }
                        }
                    });
            });
        popup_rect = frame.response.rect;
    });
    let outside = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .press_origin()
                .is_some_and(|p| !popup_rect.contains(p) && !state.anchor.contains(p))
    });
    (picked, outside || picked.is_some())
}

fn settings_select_row(
    ui: &mut Ui,
    title: &str,
    meta: Option<&str>,
    items: &[SettingsSelectItem],
    enabled: bool,
    first: bool,
    pal: &SettingsPalette,
) -> Option<usize> {
    let avail_w = ui.available_width();
    let stack = avail_w < 520.0;
    let control_w = if stack {
        (avail_w - SETTINGS_CARD_PAD * 2.0).clamp(140.0, 300.0)
    } else {
        (avail_w * 0.32).clamp(185.0, 260.0)
    };
    let layout = settings_row_layout(
        ui,
        first,
        title,
        meta,
        enabled,
        pal,
        control_w,
        SETTINGS_DROPDOWN_H,
        stack,
        SETTINGS_ROW_MIN_H,
        false,
        false,
    );
    let rect = layout.control;
    let current_label = items
        .iter()
        .find(|i| i.selected)
        .map_or_else(String::new, |i| i.label.clone());
    let resp = ui.interact(
        rect,
        ui.make_persistent_id(("settings-select", title)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            enabled,
            format!("{title}: {current_label}"),
        )
    });
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("hov"),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let alpha = if enabled { 1.0 } else { 0.55 };
        let bg = settings_lerp_color(pal.control, pal.hover, hover_t).gamma_multiply(alpha);
        let border = settings_lerp_color(pal.border, pal.muted, hover_t).gamma_multiply(alpha);
        p.rect_filled(rect, CornerRadius::same(8), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        if resp.has_focus() {
            p.rect_stroke(
                rect.expand(1.0),
                CornerRadius::same(9),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let mut job = egui::text::LayoutJob::single_section(
            current_label.clone(),
            egui::TextFormat {
                font_id: FontId::proportional(13.0),
                color: pal.text.gamma_multiply(alpha),
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: (rect.width() - 36.0).max(40.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let galley = p.layout_job(job);
        let gh = galley.size().y;
        p.galley(
            Pos2::new(rect.left() + 10.0, rect.center().y - gh * 0.5),
            galley,
            pal.text.gamma_multiply(alpha),
        );
        let cx = rect.right() - 18.0;
        let cy = rect.center().y;
        let cst = Stroke::new(1.5, pal.muted.gamma_multiply(alpha));
        p.line_segment(
            [Pos2::new(cx, cy - 2.5), Pos2::new(cx + 4.0, cy + 1.5)],
            cst,
        );
        p.line_segment(
            [Pos2::new(cx + 4.0, cy + 1.5), Pos2::new(cx + 8.0, cy - 2.5)],
            cst,
        );
    }
    if enabled && resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }

    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let mut stored: Option<SettingsDropdownState> = ctx
        .data(|d| d.get_temp::<Option<SettingsDropdownState>>(settings_dropdown_id()))
        .unwrap_or_default();
    if enabled && resp.clicked() {
        if stored.as_ref().is_some_and(|s| s.id == title) {
            stored = None;
        } else {
            stored = Some(SettingsDropdownState {
                id: title.to_owned(),
                anchor: rect,
                opened_at: now,
            });
        }
    }
    ctx.data_mut(|d| {
        d.insert_temp(settings_dropdown_id(), stored.clone());
    });
    if let Some(st) = stored.as_ref().filter(|s| s.id == title) {
        let st = st.clone();
        let (picked, close) = draw_settings_menu(&ctx, &st, items);
        if close {
            ctx.data_mut(|d| {
                d.insert_temp(settings_dropdown_id(), None::<SettingsDropdownState>);
            });
        }
        if let Some(i) = picked {
            return Some(i);
        }
    }
    None
}

fn paint_theme_preview(p: &egui::Painter, rect: Rect, scheme: crate::storage::global::Scheme) {
    use crate::storage::global::Scheme;
    let radius = CornerRadius::same(6);
    let (bg, rail, edge, muted, card, card_alt, rail_right) = match scheme {
        Scheme::Light => (
            Color32::from_rgb(0xF9, 0xF9, 0xFB),
            Color32::from_rgb(0xE6, 0xE8, 0xEE),
            Color32::from_rgb(0xC5, 0xC8, 0xD0),
            Color32::from_rgb(0x7B, 0x81, 0x8C),
            Color32::from_rgb(0xB0, 0xBC, 0xCA),
            Color32::from_rgb(0xB0, 0xBC, 0xCA),
            Color32::from_rgb(0xE6, 0xE8, 0xEE),
        ),
        Scheme::Dark => (
            Color32::from_rgb(0x17, 0x18, 0x1C),
            Color32::from_rgb(0x24, 0x26, 0x2C),
            Color32::from_rgb(0x46, 0x49, 0x50),
            Color32::from_rgb(0x8C, 0x92, 0xA1),
            Color32::from_rgb(0x55, 0x5D, 0x6C),
            Color32::from_rgb(0x55, 0x5D, 0x6C),
            Color32::from_rgb(0x24, 0x26, 0x2C),
        ),
        Scheme::Black => (
            Color32::from_rgb(0x00, 0x00, 0x00),
            Color32::from_rgb(0x11, 0x12, 0x16),
            Color32::from_rgb(0x37, 0x39, 0x3F),
            Color32::from_rgb(0x77, 0x7C, 0x88),
            Color32::from_rgb(0x30, 0x36, 0x41),
            Color32::from_rgb(0x30, 0x36, 0x41),
            Color32::from_rgb(0x11, 0x12, 0x16),
        ),
        Scheme::System => (
            Color32::from_rgb(0xF5, 0xF6, 0xFA),
            Color32::from_rgb(0xE6, 0xE8, 0xEE),
            Color32::from_rgb(0x55, 0x58, 0x62),
            Color32::from_rgb(0x8C, 0x92, 0xA1),
            Color32::from_rgb(0xA3, 0xAF, 0xBE),
            Color32::from_rgb(0x5D, 0x65, 0x72),
            Color32::from_rgb(0x27, 0x29, 0x2D),
        ),
    };
    let is_system = scheme == Scheme::System;
    let mid_x = rect.left() + rect.width() * 0.5;
    if is_system {
        let left = Rect::from_min_max(rect.min, Pos2::new(mid_x, rect.bottom()));
        let right = Rect::from_min_max(Pos2::new(mid_x, rect.top()), rect.max);
        p.rect_filled(
            left,
            CornerRadius {
                nw: 6,
                ne: 0,
                sw: 6,
                se: 0,
            },
            bg,
        );
        p.rect_filled(
            right,
            CornerRadius {
                nw: 0,
                ne: 6,
                sw: 0,
                se: 6,
            },
            Color32::from_rgb(0x18, 0x19, 0x1D),
        );
    } else {
        p.rect_filled(rect, radius, bg);
    }
    let top_h = (rect.height() * 0.19).max(8.0);
    let rail_w = rect.width() * 0.23;
    let top_rect = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + top_h));
    if is_system {
        let tl = Rect::from_min_max(rect.min, Pos2::new(mid_x, rect.top() + top_h));
        let tr = Rect::from_min_max(
            Pos2::new(mid_x, rect.top()),
            Pos2::new(rect.right(), rect.top() + top_h),
        );
        p.rect_filled(
            tl,
            CornerRadius {
                nw: 6,
                ne: 0,
                sw: 0,
                se: 0,
            },
            rail,
        );
        p.rect_filled(
            tr,
            CornerRadius {
                nw: 0,
                ne: 6,
                sw: 0,
                se: 0,
            },
            rail_right,
        );
    } else {
        p.rect_filled(
            top_rect,
            CornerRadius {
                nw: 6,
                ne: 6,
                sw: 0,
                se: 0,
            },
            rail,
        );
    }
    let rail_rect = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + top_h),
        Pos2::new(rect.left() + rail_w, rect.bottom()),
    );
    p.rect_filled(
        rail_rect,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 6,
            se: 0,
        },
        rail,
    );
    // Top strip details: accent dash + muted bar.
    let dash = Rect::from_min_size(
        Pos2::new(rect.left() + 5.0, rect.center().y - top_h * 0.5 - 2.0),
        vec2(10.0, 4.0),
    );
    p.rect_filled(
        dash,
        CornerRadius::same(2),
        Color32::from_rgb(0xAC, 0x55, 0x70),
    );
    let bar = Rect::from_min_size(
        Pos2::new(rect.left() + 19.0, rect.center().y - top_h * 0.5 - 2.0),
        vec2((rect.width() - 24.0).max(0.0), 4.0),
    );
    p.rect_filled(bar, CornerRadius::same(2), muted.gamma_multiply(0.45));
    // Rail lines.
    let line_x = rect.left() + 4.0;
    let line_w = (rail_w - 8.0).max(4.0);
    for i in 0..3 {
        let y = rect.top() + top_h + 7.0 + i as f32 * 8.0;
        if y + 3.0 < rect.bottom() - 3.0 {
            p.rect_filled(
                Rect::from_min_size(Pos2::new(line_x, y), vec2(line_w, 3.0)),
                CornerRadius::same(1),
                muted.gamma_multiply(0.5),
            );
        }
    }
    // Body cards 2x2.
    let body_x0 = rect.left() + rail_w + 6.0;
    let body_y0 = rect.top() + top_h + 6.0;
    let body_w = (rect.right() - 6.0 - body_x0).max(20.0);
    let body_h = (rect.bottom() - 6.0 - body_y0).max(14.0);
    let cw = (body_w - 5.0) * 0.5;
    let ch = (body_h - 5.0) * 0.5;
    for i in 0..4 {
        let col = i % 2;
        let row = i / 2;
        let cx = body_x0 + col as f32 * (cw + 5.0);
        let cy = body_y0 + row as f32 * (ch + 5.0);
        let colr = if is_system {
            if i % 2 == 0 { card } else { card_alt }
        } else {
            card
        };
        p.rect_filled(
            Rect::from_min_size(Pos2::new(cx, cy), vec2(cw, ch)),
            CornerRadius::same(3),
            colr,
        );
        // Soft shadow strip under each card (matches the reference preview).
        let sy = cy + ch;
        if sy + 3.0 <= rect.bottom() - 1.0 {
            p.rect_filled(
                Rect::from_min_size(Pos2::new(cx + 2.0, sy), vec2(cw - 4.0, 3.0)),
                CornerRadius::same(1),
                muted.gamma_multiply(0.35),
            );
        }
    }
    p.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, edge),
        egui::StrokeKind::Inside,
    );
    p.line_segment(
        [
            Pos2::new(rect.left(), rect.top() + top_h),
            Pos2::new(rect.right(), rect.top() + top_h),
        ],
        Stroke::new(1.0, edge),
    );
    p.line_segment(
        [
            Pos2::new(rect.left() + rail_w, rect.top() + top_h),
            Pos2::new(rect.left() + rail_w, rect.bottom()),
        ],
        Stroke::new(1.0, edge),
    );
}

const THEME_OPTIONS: [(crate::storage::global::Scheme, &str); 4] = [
    (crate::storage::global::Scheme::System, "Follow system"),
    (crate::storage::global::Scheme::Light, "Light"),
    (crate::storage::global::Scheme::Dark, "Dark"),
    (crate::storage::global::Scheme::Black, "Black"),
];

fn settings_theme_card(
    ui: &mut Ui,
    scheme: crate::storage::global::Scheme,
    label: &str,
    current: crate::storage::global::Scheme,
    card_w: f32,
    pal: &SettingsPalette,
) -> bool {
    let preview_h = ((card_w - 18.0) / 1.6).max(46.0);
    let card_h = 9.0 + preview_h + 8.0 + 18.0 + 9.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    let selected = current == scheme;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("hov"),
            resp.hovered() || resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        let bg = if selected {
            pal.selected
        } else {
            settings_lerp_color(pal.control, pal.hover, hover_t)
        };
        let stroke_col = if selected {
            pal.accent
        } else {
            settings_lerp_color(pal.border, pal.muted, hover_t)
        };
        p.rect_filled(rect, CornerRadius::same(10), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(if selected { 1.5 } else { 1.0 }, stroke_col),
            egui::StrokeKind::Inside,
        );
        if resp.has_focus() {
            p.rect_stroke(
                rect.expand(1.0),
                CornerRadius::same(11),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let preview_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 9.0, rect.top() + 9.0),
            vec2(card_w - 18.0, preview_h),
        );
        paint_theme_preview(p, preview_rect, scheme);
        let label_y = rect.bottom() - 9.0 - 9.0;
        p.text(
            Pos2::new(rect.left() + 9.0, label_y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            pal.text,
        );
        let radio_c = Pos2::new(rect.right() - 16.0, label_y);
        let ring = if selected { pal.accent } else { pal.muted };
        p.circle_stroke(radio_c, 7.0, Stroke::new(1.2, ring));
        if selected {
            p.circle_filled(radio_c, 3.5, pal.accent);
        }
    }
    if resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn appearance(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let pal = settings_palette(ui);
    settings_panel_header(ui, "Appearance", "Choose how yt-rs looks and moves.", &pal);
    let mut prefs = props.global_cfg.appearance;
    let mut reduced = props.global_cfg.desktop.reduced_motion;

    settings_group(ui, "Theme", &pal, |ui| {
        egui::Frame::NONE
            .inner_margin(egui::Margin::same(SETTINGS_CARD_PAD as i8))
            .show(ui, |ui| {
                let avail = ui.available_width();
                let cols: usize = if avail >= 620.0 {
                    4
                } else if avail >= 300.0 {
                    2
                } else {
                    1
                };
                let gap = 11.0;
                let card_w =
                    ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(100.0);
                for row in THEME_OPTIONS.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (scheme, label) in row {
                            if settings_theme_card(ui, *scheme, label, prefs, card_w, &pal) {
                                prefs = *scheme;
                            }
                        }
                    });
                    ui.add_space(gap);
                }
            });
    });

    settings_group(ui, "Motion", &pal, |ui| {
        if settings_toggle_row(
            ui,
            "Reduce motion",
            "Reduce or remove interface animations.",
            reduced,
            true,
            true,
            &pal,
        ) {
            reduced = !reduced;
            acts.push(UiAction::SetReducedMotion(reduced));
        }
    });

    settings_group(ui, "Reset", &pal, |ui| {
        if settings_button_row(
            ui,
            "Reset appearance",
            "Restore the default theme and motion settings.",
            "Reset appearance",
            true,
            true,
            &pal,
        ) {
            let (target, push_motion_off) = appearance_reset_target(reduced);
            if push_motion_off {
                acts.push(UiAction::SetReducedMotion(false));
                reduced = false;
            }
            prefs = target;
        }
    });

    if prefs != props.global_cfg.appearance {
        acts.push(UiAction::Appearance(prefs));
    }
}

const SETTINGS: [(&str, &str); 7] = [
    (
        "Appearance",
        "theme dark light black system reduce motion animations reset",
    ),
    (
        "Window",
        "media controls smtc taskbar tray icon close behavior always on top pip picture wheel volume",
    ),
    (
        "Audio and power",
        "device output background minimize hidden lock display awake audio only",
    ),
    (
        "Notifications",
        "subscription uploads live premieres errors",
    ),
    (
        "Integrations",
        "single instance startup login launch tray discord protocol links",
    ),
    ("Shortcuts", "keyboard keys global hotkeys rebind reset"),
    (
        "About and updates",
        "version diagnostics export logs safe mode channel release",
    ),
];

fn settings_match(index: usize, query: &str) -> bool {
    if index >= SETTINGS.len() {
        return false;
    }
    let (label, keywords) = SETTINGS[index];
    let label_lc = label.to_ascii_lowercase();
    let q = query.trim().to_ascii_lowercase();
    q.split_whitespace()
        .all(|term| label_lc.contains(term) || keywords.contains(term))
}

fn draw_desktop_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    search: &mut String,
    acts: &mut Vec<UiAction>,
) {
    let pal = settings_palette(ui);
    let id = settings_section_id();
    let mut section = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or_default();
    let avail_w = ui.available_width().max(200.0);

    if avail_w < 560.0 {
        ui.label(
            RichText::new("Settings")
                .size(SETTINGS_HEADING_SIZE)
                .strong()
                .color(pal.text),
        );
        if props.private_mode {
            ui.label(
                RichText::new(tr!(library_private_session_active))
                    .size(12.0)
                    .color(ui.visuals().warn_fg_color),
            );
        }
        ui.add_space(10.0);
        draw_settings_search(ui, search, &pal, avail_w);
    } else {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Settings")
                    .size(SETTINGS_HEADING_SIZE)
                    .strong()
                    .color(pal.text),
            );
            if props.private_mode {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(tr!(library_private_session_active))
                        .size(12.0)
                        .color(ui.visuals().warn_fg_color),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                draw_settings_search(ui, search, &pal, 350.0);
            });
        });
    }
    if let Some(msg) = props.storage_notice {
        ui.add_space(6.0);
        ui.label(
            RichText::new(msg)
                .size(12.0)
                .color(ui.visuals().hyperlink_color),
        );
    }
    ui.add_space(18.0);

    let query_owned = search.trim().to_ascii_lowercase();
    let Some(resolved) = settings_resolve_section(section, &query_owned) else {
        egui::Frame::NONE
            .fill(pal.surface)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(CornerRadius::same(SETTINGS_CARD_RADIUS))
            .inner_margin(egui::Margin::same(24))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("No matching settings")
                            .size(16.0)
                            .strong()
                            .color(pal.text),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Try another search term or clear the search.")
                            .size(SETTINGS_SUPPORTING_SIZE)
                            .color(pal.muted),
                    );
                    ui.add_space(14.0);
                    if ui
                        .add_sized(
                            vec2(150.0, SETTINGS_BUTTON_H),
                            egui::Button::new("Clear search"),
                        )
                        .clicked()
                    {
                        search.clear();
                    }
                    ui.add_space(12.0);
                });
            });
        return;
    };
    section = resolved;
    ui.data_mut(|d| d.insert_temp(id, section));

    let visible = settings_visible_indices(&query_owned);
    let (nav_w, stacked, gap) = settings_layout_metrics(avail_w);

    if stacked {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for &i in &visible {
                if settings_nav_row(ui, i, SETTINGS[i].0, section == i, &pal, None) {
                    section = i;
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(id, section));
        ui.add_space(16.0);
        settings_scroll_content(ui, props, section, acts);
    } else {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| {
                ui.set_width(nav_w);
                ui.spacing_mut().item_spacing.y = 5.0;
                for &i in &visible {
                    if settings_nav_row(ui, i, SETTINGS[i].0, section == i, &pal, Some(nav_w)) {
                        section = i;
                    }
                }
            });
            ui.vertical(|ui| {
                settings_scroll_content(ui, props, section, acts);
            });
        });
        ui.data_mut(|d| d.insert_temp(id, section));
    }
}

fn settings_scroll_content(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    section: usize,
    acts: &mut Vec<UiAction>,
) {
    // Snap the scroll offset to whole logical pixels (the manual-offset
    // pattern the other pages use): with a fractional offset, the 1px row
    // divider lines sweep through half-pixel phases while scrolling and
    // visibly fade/shift at certain lines (perceived auto-adjust jerk).
    // ponytail: integer snap loses sub-pixel settle precision; upgrade when
    // egui gains pixel-snapped scroll offsets.
    let offset_key = egui::Id::unique(("lib-desktop-scroll-offset", section));
    let offset = ui.data(|d| d.get_temp::<f32>(offset_key)).unwrap_or(0.0);
    let resp = ScrollArea::vertical()
        .id_salt(("lib-desktop-scroll", section))
        .vertical_scroll_offset(offset)
        .show(ui, |ui| {
            let max_w = ui.available_width().min(900.0);
            ui.set_max_width(max_w);
            let t = design::timed_appear(
                ui,
                egui::Id::unique(("fp45d8a-settings-appear", section)),
                SETTINGS_APPEAR_SECS,
            );
            ui.scope(|ui| {
                if t < 1.0 {
                    ui.multiply_opacity(t);
                }
                match section {
                    0 => appearance(ui, props, acts),
                    1 => window_options(ui, props, acts),
                    2 => power_options(ui, props, acts),
                    3 => notifications(ui, props, acts),
                    4 => integrations(ui, props, acts),
                    5 => shortcuts(ui, props, acts),
                    _ => about(ui, props, acts),
                }
            });
        });
    let snapped = resp.state.unclamped_offset().y.round();
    if (snapped - offset).abs() > f32::EPSILON {
        ui.data_mut(|d| d.insert_temp(offset_key, snapped));
    }
}

fn window_options(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let pal = settings_palette(ui);
    let d = &props.global_cfg.desktop;
    let caps = props.desktop_caps;
    settings_panel_header(
        ui,
        "Window",
        "Control the window and its desktop integrations.",
        &pal,
    );
    if !caps.windows_shell {
        settings_notice(ui, "Some desktop integrations require Windows.", &pal);
    }

    settings_group(ui, "System integration", &pal, |ui| {
        if settings_toggle_row(
            ui,
            "Windows OS media controls (SMTC)",
            "Control playback through the Windows media flyout and headset keys. Suppressed in private sessions.",
            d.smtc_enabled,
            caps.smtc,
            true,
            &pal,
        ) {
            acts.push(UiAction::SetSmtcEnabled(!d.smtc_enabled));
        }
        if settings_toggle_row(
            ui,
            "Taskbar playback progress",
            "Display playback progress on the Windows taskbar.",
            d.taskbar_progress,
            caps.taskbar,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetTaskbarProgress(!d.taskbar_progress));
        }
        if settings_toggle_row(
            ui,
            "System tray icon",
            "Show the application in the system tray.",
            d.tray_enabled,
            caps.tray,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetTrayEnabled(!d.tray_enabled));
        }
        let tray_ok = d.tray_enabled && caps.tray;
        let close_meta = if tray_ok {
            "Choose what happens when you close the main window."
        } else {
            "Minimize to system tray requires an enabled, supported tray icon."
        };
        let items: Vec<SettingsSelectItem> = CloseBehavior::ALL
            .iter()
            .map(|b| SettingsSelectItem {
                label: b.label().to_owned(),
                selected: d.close_behavior == *b,
                enabled: close_behavior_enabled(*b, d.tray_enabled, caps.tray),
            })
            .collect();
        if let Some(idx) = settings_select_row(
            ui,
            "When closing the window",
            Some(close_meta),
            &items,
            true,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetCloseBehavior(CloseBehavior::ALL[idx]));
        }
    });

    settings_group(ui, "Window and playback interaction", &pal, |ui| {
        if settings_toggle_row(
            ui,
            "Main window always on top",
            "Keep the application above other windows.",
            props.always_on_top,
            true,
            true,
            &pal,
        ) {
            acts.push(UiAction::ToggleAlwaysOnTop);
        }
        if settings_toggle_row(
            ui,
            "Picture-in-Picture always on top",
            "Keep the separate PiP window above other windows.",
            d.pip_always_on_top,
            true,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetPipAlwaysOnTop(!d.pip_always_on_top));
        }
        if settings_toggle_row(
            ui,
            "Mouse wheel adjusts volume over video",
            "Adjust volume when scrolling over the video.",
            d.scroll_wheel_volume,
            true,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetScrollWheelVolume(!d.scroll_wheel_volume));
        }
    });
}

fn power_options(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let pal = settings_palette(ui);
    let d = &props.global_cfg.desktop;
    let caps = props.desktop_caps;
    settings_panel_header(
        ui,
        "Audio and power",
        "Choose playback mode, audio output and power behavior.",
        &pal,
    );

    settings_group(ui, "Audio playback", &pal, |ui| {
        if settings_toggle_row(
            ui,
            "Audio-only mode",
            "Download and play the audio stream only, without displaying video.",
            props.audio_only,
            true,
            true,
            &pal,
        ) {
            acts.push(UiAction::ToggleAudioOnly);
        }
        if settings_toggle_row(
            ui,
            "Continue audio when minimized or hidden",
            "Continue playback audio while the main window is minimized or hidden.",
            props.background_playback,
            true,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetBackgroundPlayback(!props.background_playback));
        }
    });

    settings_group(ui, "Audio output", &pal, |ui| {
        let mut items: Vec<SettingsSelectItem> = Vec::with_capacity(props.audio_devices.len() + 1);
        items.push(SettingsSelectItem {
            label: settings_audio_device_label(props.audio_devices, "auto"),
            selected: props.selected_audio_device == "auto",
            enabled: true,
        });
        for dev in props.audio_devices {
            items.push(SettingsSelectItem {
                label: dev.description.clone(),
                selected: props.selected_audio_device == dev.name,
                enabled: true,
            });
        }
        if let Some(idx) = settings_select_row(
            ui,
            "Preferred audio output device",
            Some("Choose from the audio devices detected by the player."),
            &items,
            true,
            true,
            &pal,
        ) {
            acts.push(UiAction::SelectAudioDevice(settings_audio_device_at(
                props.audio_devices,
                idx,
            )));
        }
        if settings_button_row(
            ui,
            "Refresh audio devices",
            "Detect available output devices again.",
            "Refresh devices",
            true,
            false,
            &pal,
        ) {
            acts.push(UiAction::RefreshAudioDevices);
        }
    });

    settings_group(ui, "Power", &pal, |ui| {
        if settings_toggle_row(
            ui,
            "Keep display awake during video playback",
            "Automatically released when playback is paused, stopped or audio-only.",
            d.keep_display_awake,
            caps.keep_awake,
            true,
            &pal,
        ) {
            acts.push(UiAction::SetKeepDisplayAwake(!d.keep_display_awake));
        }
        if settings_toggle_row(
            ui,
            "Pause video on screen lock",
            "Pause playback when Windows locks the screen.",
            d.pause_on_screen_lock,
            caps.windows_shell,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetPauseOnScreenLock(!d.pause_on_screen_lock));
        }
    });
}

fn notifications(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let pal = settings_palette(ui);
    let d = &props.global_cfg.desktop;
    let caps = props.desktop_caps;
    settings_panel_header(
        ui,
        "Notifications",
        "Manage the desktop alerts sent by yt-rs.",
        &pal,
    );
    if !caps.notifications {
        settings_notice(ui, "Some desktop integrations require Windows.", &pal);
    }
    if props.private_mode {
        settings_notice(
            ui,
            "Private Session is active. Notifications are suppressed without changing saved preferences.",
            &pal,
        );
    }

    settings_group(ui, "Desktop notifications", &pal, |ui| {
        if settings_toggle_row(
            ui,
            "Enable desktop notifications",
            "Allow yt-rs to send desktop alerts.",
            d.notifications_enabled,
            caps.notifications,
            true,
            &pal,
        ) {
            acts.push(UiAction::SetNotificationsEnabled(!d.notifications_enabled));
        }
    });

    // Dependent controls stay disabled (stored preferences preserved) while the
    // master toggle is off or the platform capability is unavailable.
    let dependent = caps.notifications && d.notifications_enabled;
    settings_group(ui, "Notification types", &pal, |ui| {
        if settings_toggle_row(
            ui,
            "New subscription uploads",
            "Notify me about uploads from subscribed channels.",
            d.notify_new_uploads,
            dependent,
            true,
            &pal,
        ) {
            acts.push(UiAction::SetNotifyNewUploads(!d.notify_new_uploads));
        }
        if settings_toggle_row(
            ui,
            "Live / premieres",
            "Notify me about live broadcasts and premieres.",
            d.notify_live_premieres,
            dependent,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetNotifyLivePremieres(!d.notify_live_premieres));
        }
        if settings_toggle_row(
            ui,
            "Background playback errors",
            "Show an alert when background playback encounters an error.",
            d.notify_background_errors,
            dependent,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetNotifyBackgroundErrors(
                !d.notify_background_errors,
            ));
        }
    });

    settings_notice(
        ui,
        "All notifications are automatically suppressed during Private Session.",
        &pal,
    );
}

fn integrations(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let pal = settings_palette(ui);
    let d = &props.global_cfg.desktop;
    let caps = props.desktop_caps;
    settings_panel_header(
        ui,
        "Integrations",
        "Manage optional connections to your desktop and other apps.",
        &pal,
    );
    if !caps.windows_shell {
        settings_notice(ui, "Some desktop integrations require Windows.", &pal);
    }

    settings_group(ui, "Startup and app behavior", &pal, |ui| {
        if settings_toggle_row(
            ui,
            "Single-instance mode",
            "Forward command-line requests and links to the running window.",
            d.single_instance,
            true,
            true,
            &pal,
        ) {
            acts.push(UiAction::SetSingleInstance(!d.single_instance));
        }
        if settings_toggle_row(
            ui,
            "Launch yt-rs at user login",
            "Start the app automatically when you sign in to Windows.",
            props.startup_os_enabled,
            caps.startup,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetLaunchAtStartup(!props.startup_os_enabled));
        }
        if settings_toggle_row(
            ui,
            "Start minimized / tray on auto-start",
            "Available when launching at user login is enabled.",
            d.start_minimized,
            caps.startup && props.startup_os_enabled,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetStartMinimized(!d.start_minimized));
        }
    });

    settings_group(ui, "Links and presence", &pal, |ui| {
        if settings_toggle_row(
            ui,
            "Register yt-rs:// custom protocol",
            "Registers only yt-rs:// for the current user. Never changes browser defaults or HTTPS links.",
            props.protocol_os_registered,
            caps.protocol,
            true,
            &pal,
        ) {
            acts.push(UiAction::SetProtocolRegistered(
                !props.protocol_os_registered,
            ));
        }
        if settings_toggle_row(
            ui,
            "Discord Rich Presence",
            "Use local IPC to show playback activity in Discord. Off by default; cleared in Private Session.",
            d.discord_rpc_enabled,
            caps.discord_ipc,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetDiscordRpcEnabled(!d.discord_rpc_enabled));
        }
    });

    if props.private_mode {
        settings_notice(
            ui,
            "Private Session is active. Discord Rich Presence is cleared automatically.",
            &pal,
        );
    }
}

fn shortcuts(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let pal = settings_palette(ui);
    let d = &props.global_cfg.desktop;
    let caps = props.desktop_caps;
    settings_panel_header(
        ui,
        "Keyboard shortcuts",
        "View or change existing keyboard shortcuts.",
        &pal,
    );
    if !caps.windows_shell {
        settings_notice(ui, "Some desktop integrations require Windows.", &pal);
    }

    settings_group(ui, "Global hotkeys", &pal, |ui| {
        if settings_toggle_row(
            ui,
            "Enable optional OS global hotkeys",
            "Ctrl+Alt+K/N/P and Ctrl+Shift+P/A/T. Media keys work through SMTC without this setting.",
            d.global_hotkeys_enabled,
            caps.global_hotkeys,
            true,
            &pal,
        ) {
            acts.push(UiAction::SetGlobalHotkeysEnabled(!d.global_hotkeys_enabled));
        }
    });

    settings_group(ui, "Shortcut customization", &pal, |ui| {
        if settings_button_row(
            ui,
            "Reset shortcuts to defaults",
            "Restore the original key combinations.",
            "Reset shortcuts",
            true,
            true,
            &pal,
        ) {
            acts.push(UiAction::ResetShortcuts);
        }
    });

    for (a, b, combo) in props.shortcut_conflicts {
        settings_notice(
            ui,
            &format!("Shortcut conflict on [{combo}]: {a} and {b}"),
            &pal,
        );
    }

    if let Some(reb) = props.rebinding_action_id {
        let label = props
            .shortcuts
            .iter()
            .find(|(id, _, _)| id == reb)
            .map_or(reb, |(_, label, _)| label.as_str());
        if settings_capture_note(ui, label, &pal) {
            acts.push(UiAction::CancelShortcutRebind);
        }
    }

    let mut groups: [Vec<&(String, String, String)>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for row in props.shortcuts {
        groups[shortcut_group_index(&row.0)].push(row);
    }
    for (group_idx, (title, _)) in SHORTCUT_GROUPS.iter().enumerate() {
        let rows = &groups[group_idx];
        if rows.is_empty() {
            continue;
        }
        let last_idx = rows.len() - 1;
        settings_group(ui, title, &pal, |ui| {
            for (i, (id, label, combo)) in rows.iter().enumerate() {
                let capturing = props.rebinding_action_id == Some(id.as_str());
                if settings_shortcut_row(
                    ui,
                    id,
                    label,
                    combo,
                    capturing,
                    i == 0,
                    i == last_idx,
                    &pal,
                ) {
                    acts.push(UiAction::BeginShortcutRebind(id.clone()));
                }
            }
        });
    }
}

fn about(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let pal = settings_palette(ui);
    settings_panel_header(
        ui,
        "About and updates",
        "View build details, diagnostics and signed-update preferences.",
        &pal,
    );
    if props.safe_mode {
        settings_notice(
            ui,
            "Safe Mode is active for this session. Saved preferences remain untouched.",
            &pal,
        );
    }
    if let crate::platform::PortableStatus::ReadOnlyFallback { attempted } = props.portable_status {
        settings_notice(
            ui,
            &format!(
                "Portable path '{}' was read-only; fell back to standard per-user storage.",
                attempted.display()
            ),
            &pal,
        );
    }

    let info = crate::platform::version::BuildInfo::current();
    settings_group(ui, "Application", &pal, |ui| {
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: SETTINGS_CARD_PAD as i8,
                right: SETTINGS_CARD_PAD as i8,
                top: 19,
                bottom: 16,
            })
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("{} v{}", info.name, info.version))
                        .size(21.0)
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(7.0);
                ui.label(
                    RichText::new(about_build_meta_line(info))
                        .size(SETTINGS_SUPPORTING_SIZE)
                        .color(pal.muted),
                );
            });
        settings_value_row(
            ui,
            "Storage mode",
            "Current application data location mode.",
            props.portable_status.label(),
            false,
            &pal,
        );
    });

    settings_group(ui, "Diagnostics", &pal, |ui| {
        if settings_button_row(
            ui,
            "Export sanitized diagnostics",
            "Export the existing sanitized diagnostic report for troubleshooting.",
            "Export diagnostics",
            true,
            true,
            &pal,
        ) {
            acts.push(UiAction::ExportDiagnostics);
        }
    });

    let updates = &props.global_cfg.updates;
    settings_group(ui, "Updates", &pal, |ui| {
        let items: Vec<SettingsSelectItem> = crate::platform::updater::UpdateChannel::ALL
            .iter()
            .map(|ch| SettingsSelectItem {
                label: ch.label().to_owned(),
                selected: updates.channel == *ch,
                enabled: true,
            })
            .collect();
        if let Some(idx) = settings_select_row(
            ui,
            "Update channel",
            Some("Choose stable or prerelease updates."),
            &items,
            true,
            true,
            &pal,
        ) {
            acts.push(UiAction::SetUpdateChannel(
                crate::platform::updater::UpdateChannel::ALL[idx],
            ));
        }
        if settings_toggle_row(
            ui,
            "Auto-check signed updates on launch",
            "Check the configured signed release endpoint when the app starts.",
            updates.auto_check,
            true,
            false,
            &pal,
        ) {
            acts.push(UiAction::SetUpdateAutoCheck(!updates.auto_check));
        }
        let check_label = if props.checking_updates {
            "Checking updates…"
        } else {
            "Check for updates"
        };
        if settings_button_row(
            ui,
            "Check for updates",
            "Manually check for signed releases.",
            check_label,
            !props.checking_updates,
            false,
            &pal,
        ) {
            acts.push(UiAction::CheckForUpdates);
        }
        let status = about_update_status_text(
            props.checking_updates,
            props.update_status,
            updates.is_configured(),
        );
        settings_card_status_line(ui, &status, &pal);
    });
}

#[test]
fn settings_search_matches_category_and_option_together() {
    assert!(settings_match(0, "appearance motion"));
    assert!(settings_match(4, "discord"));
    assert!(!settings_match(2, "audio discord"));
    assert!((0..SETTINGS.len()).all(|i| settings_match(i, "")));
}

#[cfg(test)]
mod settings_tests {
    use super::*;
    use crate::platform::PortableStatus;
    use crate::storage::global::Scheme;

    fn full_caps() -> PlatformCapabilities {
        PlatformCapabilities {
            windows_shell: true,
            smtc: true,
            tray: true,
            taskbar: true,
            keep_awake: true,
            global_hotkeys: true,
            notifications: true,
            startup: true,
            protocol: true,
            discord_ipc: true,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn settings_props<'a>(
        global_cfg: &'a GlobalConfig,
        stats: &'a StorageStats,
        portable: &'a PortableStatus,
        audio_devices: &'a [AudioDeviceEntry],
        selected_device: &'a str,
        caps: PlatformCapabilities,
    ) -> LibraryPageProps<'a> {
        static WATCHED: std::sync::OnceLock<HashSet<String>> = std::sync::OnceLock::new();
        LibraryPageProps {
            section: LibrarySection::Desktop,
            active_profile_id: 1,
            profiles: &[],
            private_mode: false,
            record_watch_history: true,
            record_search_history: true,
            auto_resume: true,
            ready: true,
            storage_failed: false,
            history_retention_days: None,
            search_history_limit: 50,
            background_playback: true,
            ryd_enabled: false,
            dearrow_enabled: false,
            persist_queue: true,
            autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
            hide_shorts: false,
            hide_watched: false,
            hide_upcoming: false,
            blocked_channels: &[],
            blocked_keywords: &[],
            watched_ids: WATCHED.get_or_init(HashSet::new),
            global_cfg,
            history_items: &[],
            history_has_next: false,
            history_loading: false,
            history_load_failed: false,
            history_next_offset: 0,
            search_history: &[],
            subscriptions: &[],
            sub_feed: &[],
            sub_refreshing: false,
            collections: &[],
            active_collection_id: None,
            collection_items: &[],
            collection_has_next: false,
            collection_loading: false,
            collection_load_failed: false,
            collection_next_offset: 0,
            stats,
            thumb_hit_stats: (0, 0, 0, 0),
            backups: &[],
            exports_dir: None,
            storage_notice: None,
            desktop_caps: caps,
            shortcuts: &[],
            shortcut_conflicts: &[],
            rebinding_action_id: None,
            audio_devices,
            selected_audio_device: selected_device,
            always_on_top: false,
            audio_only: false,
            startup_os_enabled: false,
            protocol_os_registered: false,
            safe_mode: false,
            portable_status: portable,
            update_status: None,
            checking_updates: false,
        }
    }

    fn find_label_center(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
        out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes.iter().find_map(|(_, n)| {
                (n.label() == Some(label)).then_some(n.bounds()?).map(|b| {
                    Pos2::new(
                        (b.x0 as f32 + b.x1 as f32) * 0.5,
                        (b.y0 as f32 + b.y1 as f32) * 0.5,
                    )
                })
            })
        })
    }

    fn find_label_prefix_center(out: &egui::FullOutput, prefix: &str) -> Option<Pos2> {
        out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes.iter().find_map(|(_, n)| {
                n.label()
                    .is_some_and(|l| l.starts_with(prefix))
                    .then_some(n.bounds()?)
                    .map(|b| {
                        Pos2::new(
                            (b.x0 as f32 + b.x1 as f32) * 0.5,
                            (b.y0 as f32 + b.y1 as f32) * 0.5,
                        )
                    })
            })
        })
    }

    fn collect_texts(out: &egui::FullOutput) -> Vec<String> {
        fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => texts.push(t.galley.job.text.clone()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, texts);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for s in &out.shapes {
            walk(&s.shape, &mut texts);
        }
        texts
    }

    fn run_frame_sized(
        ctx: &egui::Context,
        props: &LibraryPageProps<'_>,
        form: &mut LibraryFormState,
        thumbs: &mut ThumbCache,
        acts: &mut Vec<UiAction>,
        events: Vec<egui::Event>,
        screen_h: f32,
    ) -> egui::FullOutput {
        let watched: &HashSet<String> = props.watched_ids;
        let card_ctx = CardViewCtx {
            playlists: &[],
            watched_ids: watched,
            signed_in: false,
            remote_playlist_id: None,
        };
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                vec2(1280.0, screen_h),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            library_page(ui, props, form, &card_ctx, thumbs, acts);
        });
        out.textures_delta.clear();
        out
    }

    fn run_frame(
        ctx: &egui::Context,
        props: &LibraryPageProps<'_>,
        form: &mut LibraryFormState,
        thumbs: &mut ThumbCache,
        acts: &mut Vec<UiAction>,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        run_frame_sized(ctx, props, form, thumbs, acts, events, 900.0)
    }

    fn click_at_sized(
        ctx: &egui::Context,
        props: &LibraryPageProps<'_>,
        form: &mut LibraryFormState,
        thumbs: &mut ThumbCache,
        acts: &mut Vec<UiAction>,
        pos: Pos2,
        screen_h: f32,
    ) -> egui::FullOutput {
        let press = vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let _ = run_frame_sized(ctx, props, form, thumbs, acts, press, screen_h);
        let release = vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }];
        run_frame_sized(ctx, props, form, thumbs, acts, release, screen_h)
    }

    fn click_at(
        ctx: &egui::Context,
        props: &LibraryPageProps<'_>,
        form: &mut LibraryFormState,
        thumbs: &mut ThumbCache,
        acts: &mut Vec<UiAction>,
        pos: Pos2,
    ) -> egui::FullOutput {
        click_at_sized(ctx, props, form, thumbs, acts, pos, 900.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_frame_timed(
        ctx: &egui::Context,
        props: &LibraryPageProps<'_>,
        form: &mut LibraryFormState,
        thumbs: &mut ThumbCache,
        acts: &mut Vec<UiAction>,
        events: Vec<egui::Event>,
        time: f64,
        screen_w: f32,
    ) -> egui::FullOutput {
        let watched: &HashSet<String> = props.watched_ids;
        let card_ctx = CardViewCtx {
            playlists: &[],
            watched_ids: watched,
            signed_in: false,
            remote_playlist_id: None,
        };
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                vec2(screen_w, 900.0),
            )),
            time: Some(time),
            predicted_dt: 0.016,
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            library_page(ui, props, form, &card_ctx, thumbs, acts);
        });
        out.textures_delta.clear();
        out
    }

    fn find_text_y(out: &egui::FullOutput, marker: &str) -> Option<f32> {
        fn walk(shape: &egui::Shape, marker: &str, found: &mut Option<f32>) {
            match shape {
                egui::Shape::Text(t) if t.galley.job.text == marker => {
                    *found = Some(t.pos.y);
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, marker, found);
                    }
                }
                _ => {}
            }
        }
        let mut found = None;
        for s in &out.shapes {
            walk(&s.shape, marker, &mut found);
        }
        found
    }

    fn setup_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        ctx
    }

    fn make_thumbs() -> (tokio::runtime::Runtime, ThumbCache) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        (rt, thumbs)
    }

    #[test]
    fn settings_tokens_and_layout_match_spec() {
        assert_eq!(SETTINGS_HEADING_SIZE, 28.0);
        assert_eq!(SETTINGS_CATEGORY_SIZE, 24.0);
        assert_eq!(SETTINGS_GROUP_SIZE, 16.0);
        assert_eq!(SETTINGS_ROW_TITLE_SIZE, 14.0);
        assert_eq!(SETTINGS_SUPPORTING_SIZE, 12.5);
        assert_eq!(SETTINGS_NAV_W, 220.0);
        assert_eq!(SETTINGS_NAV_COMPACT_W, 190.0);
        assert_eq!(SETTINGS_NAV_ROW_H, 44.0);
        assert_eq!(SETTINGS_NAV_ROW_RADIUS, 9);
        assert_eq!(SETTINGS_ROW_MIN_H, 72.0);
        assert_eq!(SETTINGS_CARD_RADIUS, 12);
        assert_eq!(SETTINGS_CARD_PAD, 16.0);
        assert_eq!(SETTINGS_TOGGLE_W, 42.0);
        assert_eq!(SETTINGS_TOGGLE_H, 24.0);
        assert_eq!(SETTINGS_TOGGLE_THUMB, 18.0);
        assert_eq!(SETTINGS_BUTTON_H, 36.0);
        assert_eq!(SETTINGS_DROPDOWN_H, 38.0);
        assert_eq!(SETTINGS_SEARCH_H, 38.0);
        assert_eq!(SETTINGS_SEARCH_RADIUS, 19);
        assert_eq!(SETTINGS_MENU_RADIUS, 11);
        assert_eq!(SETTINGS_TOGGLE_SECS, 0.16);
        assert_eq!(SETTINGS_APPEAR_SECS, 0.18);
        assert_eq!(design::SHELL_HOVER_SECS, 0.14);
        assert_eq!(design::SHELL_POPUP_ANIM_SECS, 0.15);
        assert_eq!(
            settings_menu_bg(),
            Color32::from_rgba_unmultiplied(8, 8, 8, 240)
        );
        assert_eq!(settings_layout_metrics(1400.0), (220.0, false, 26.0));
        assert_eq!(settings_layout_metrics(1101.0), (220.0, false, 26.0));
        assert_eq!(settings_layout_metrics(1100.0), (190.0, false, 20.0));
        assert_eq!(settings_layout_metrics(760.0), (190.0, false, 20.0));
        assert_eq!(settings_layout_metrics(759.0), (0.0, true, 16.0));
        assert_eq!(settings_layout_metrics(480.0), (0.0, true, 16.0));
    }

    #[test]
    fn settings_search_and_resolve_preserve_existing_behavior() {
        let labels: Vec<&str> = SETTINGS.iter().map(|(l, _)| *l).collect();
        assert_eq!(
            labels,
            [
                "Appearance",
                "Window",
                "Audio and power",
                "Notifications",
                "Integrations",
                "Shortcuts",
                "About and updates"
            ]
        );
        assert_eq!(settings_visible_indices(""), (0..7).collect::<Vec<_>>());
        assert_eq!(settings_visible_indices("audio only"), vec![2]);
        assert_eq!(settings_visible_indices("discord"), vec![4]);
        assert!(settings_visible_indices("zzznomatch").is_empty());
        assert_eq!(settings_resolve_section(2, "audio"), Some(2));
        assert_eq!(settings_resolve_section(0, "discord"), Some(4));
        assert_eq!(settings_resolve_section(0, "tray"), Some(1));
        assert_eq!(settings_resolve_section(0, "zzznomatch"), None);
        assert!(settings_match(0, "appearance motion"));
        assert!(!settings_match(2, "audio discord"));
    }

    #[test]
    fn theme_reset_target_and_close_behavior_gating() {
        assert_eq!(appearance_reset_target(true), (Scheme::System, true));
        assert_eq!(appearance_reset_target(false), (Scheme::System, false));
        assert_eq!(Scheme::default(), Scheme::System);
        assert!(!close_behavior_enabled(
            CloseBehavior::MinimizeToTray,
            false,
            true
        ));
        assert!(!close_behavior_enabled(
            CloseBehavior::MinimizeToTray,
            true,
            false
        ));
        assert!(!close_behavior_enabled(
            CloseBehavior::MinimizeToTray,
            false,
            false
        ));
        assert!(close_behavior_enabled(
            CloseBehavior::MinimizeToTray,
            true,
            true
        ));
        assert!(close_behavior_enabled(CloseBehavior::Exit, false, false));
        assert!(close_behavior_enabled(CloseBehavior::Ask, false, false));
    }

    #[test]
    fn audio_device_label_and_selection_mapping() {
        let devices = vec![
            AudioDeviceEntry {
                name: "speakers-id".to_owned(),
                description: "Speakers".to_owned(),
            },
            AudioDeviceEntry {
                name: "headphones-id".to_owned(),
                description: "Headphones".to_owned(),
            },
        ];
        assert_eq!(
            settings_audio_device_label(&devices, "auto"),
            "Autoselect (OS Default)"
        );
        assert_eq!(
            settings_audio_device_label(&devices, "headphones-id"),
            "Headphones"
        );
        assert_eq!(settings_audio_device_label(&devices, "gone"), "gone");
        assert_eq!(settings_audio_device_at(&devices, 0), "auto");
        assert_eq!(settings_audio_device_at(&devices, 1), "speakers-id");
        assert_eq!(settings_audio_device_at(&devices, 2), "headphones-id");
        assert_eq!(settings_audio_device_at(&devices, 9), "auto");
    }

    #[test]
    fn settings_all_categories_render_existing_content() {
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        let mut form = LibraryFormState::default();
        let markers = [
            "Follow system",
            "Windows OS media controls (SMTC)",
            "Preferred audio output device",
            "New subscription uploads",
            "Single-instance mode",
            "Keyboard shortcuts",
            "DB schema v",
        ];
        for (section, marker) in markers.iter().enumerate() {
            ctx.data_mut(|d| d.insert_temp(settings_section_id(), section));
            let mut acts = Vec::new();
            let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
            let texts = collect_texts(&out);
            assert!(
                texts.iter().any(|t| t.contains(marker)),
                "section {section} missing marker {:?}; got first texts: {:?}",
                marker,
                &texts[..texts.len().min(12)]
            );
            for (label, _) in SETTINGS {
                assert!(
                    find_label_center(&out, label).is_some(),
                    "nav label {label} missing on section {section}"
                );
            }
        }
    }

    #[test]
    fn settings_theme_card_and_reset_dispatch() {
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let cfg = GlobalConfig {
            appearance: Scheme::Dark,
            desktop: crate::storage::global::DesktopConfig {
                reduced_motion: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 0usize));

        let mut acts = Vec::new();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let light = find_label_center(&out, "Light").expect("Light theme card");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, light);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::Appearance(Scheme::Light))),
            "expected Appearance(Light), got {acts:?}"
        );

        acts.clear();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let reset = find_label_center(&out, "Reset appearance").expect("reset button");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, reset);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::Appearance(Scheme::System))),
            "reset must restore default appearance, got {acts:?}"
        );
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetReducedMotion(false))),
            "reset must clear reduced motion, got {acts:?}"
        );
    }

    #[test]
    fn settings_theme_preview_bar_stays_inside_tile() {
        fn widest_short_rect(shape: &egui::Shape, best: &mut f32) {
            match shape {
                egui::Shape::Rect(r) => {
                    if (r.rect.height() - 4.0).abs() < 0.5 {
                        *best = best.max(r.rect.width());
                    }
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        widest_short_rect(s, best);
                    }
                }
                _ => {}
            }
        }
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 0usize));
        let mut acts = Vec::new();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let mut widest = 0.0f32;
        for s in &out.shapes {
            widest_short_rect(&s.shape, &mut widest);
        }
        assert!(
            widest > 0.0 && widest < 250.0,
            "theme preview top bar must stay inside its tile (widest 4px-high rect = {widest}px)"
        );
    }

    #[test]
    fn settings_toggle_dispatch_and_capability_gate() {
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 1usize));

        // Enabled: clicking the SMTC switch dispatches the flipped value.
        let props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        let mut acts = Vec::new();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let smtc =
            find_label_center(&out, "Windows OS media controls (SMTC)").expect("SMTC switch");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, smtc);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetSmtcEnabled(false))),
            "expected SetSmtcEnabled(false) (default true flipped), got {acts:?}"
        );

        // Capability off: the same click must dispatch nothing.
        let mut no_caps = full_caps();
        no_caps.smtc = false;
        no_caps.tray = false;
        no_caps.taskbar = false;
        let props = settings_props(&cfg, &stats, &portable, &[], "auto", no_caps);
        acts.clear();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let smtc = find_label_center(&out, "Windows OS media controls (SMTC)")
            .expect("disabled SMTC switch");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, smtc);
        assert!(
            acts.is_empty(),
            "disabled SMTC switch must not dispatch, got {acts:?}"
        );
    }

    #[test]
    fn settings_close_dropdown_blocks_minimize_to_tray_without_tray() {
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let cfg = GlobalConfig {
            desktop: crate::storage::global::DesktopConfig {
                tray_enabled: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 1usize));
        let mut acts = Vec::new();

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let anchor = find_label_prefix_center(&out, "When closing the window:")
            .expect("close behavior select");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, anchor);
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);

        let minimize = find_label_center(&out, "Minimize to system tray").expect("minimize item");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, minimize);
        assert!(
            !acts
                .iter()
                .any(|a| matches!(a, UiAction::SetCloseBehavior(CloseBehavior::MinimizeToTray))),
            "tray disabled must block MinimizeToTray, got {acts:?}"
        );

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let ask = find_label_center(&out, "Ask every time").expect("ask item");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, ask);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetCloseBehavior(CloseBehavior::Ask))),
            "expected SetCloseBehavior(Ask), got {acts:?}"
        );
    }

    #[test]
    fn settings_audio_dropdown_selects_device_and_refresh_dispatches() {
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let devices = vec![
            AudioDeviceEntry {
                name: "speakers-id".to_owned(),
                description: "Speakers".to_owned(),
            },
            AudioDeviceEntry {
                name: "headphones-id".to_owned(),
                description: "Headphones".to_owned(),
            },
        ];
        let props = settings_props(&cfg, &stats, &portable, &devices, "auto", full_caps());
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 2usize));
        let mut acts = Vec::new();

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let refresh = find_label_center(&out, "Refresh devices").expect("refresh button");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, refresh);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::RefreshAudioDevices)),
            "expected RefreshAudioDevices, got {acts:?}"
        );

        acts.clear();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let anchor = find_label_prefix_center(&out, "Preferred audio output device:")
            .expect("audio device select");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, anchor);
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let headphones = find_label_center(&out, "Headphones").expect("headphones item");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, headphones);
        assert!(
            acts.iter().any(|a| matches!(
                a,
                UiAction::SelectAudioDevice(name) if name == "headphones-id"
            )),
            "expected SelectAudioDevice(headphones-id), got {acts:?}"
        );
    }

    #[test]
    fn settings_advanced_tokens_groups_and_about_helpers() {
        assert_eq!(SETTINGS_SHORTCUT_ROW_MIN_H, 52.0);
        assert_eq!(SETTINGS_KEYCAP_MIN_H, 28.0);
        assert_eq!(SETTINGS_KEYCAP_RADIUS, 6);
        assert_eq!(SETTINGS_REBIND_MIN_W, 75.0);
        assert_eq!(SETTINGS_SHORTCUT_BTN_H, 32.0);

        // All 28 shortcut ids in ShortcutAction::ALL order, grouped 17/4/7.
        let ids = [
            "play_pause",
            "seek_back_5",
            "seek_forward_5",
            "seek_back_10",
            "seek_forward_10",
            "seek_start",
            "seek_end",
            "volume_up",
            "volume_down",
            "toggle_mute",
            "toggle_fullscreen",
            "toggle_captions",
            "speed_down",
            "speed_up",
            "frame_back",
            "frame_forward",
            "screenshot",
            "next_queue",
            "prev_queue",
            "prev_chapter",
            "next_chapter",
            "nav_back",
            "nav_forward",
            "focus_search",
            "toggle_pip",
            "toggle_miniplayer",
            "toggle_audio_only",
            "toggle_always_on_top",
        ];
        assert_eq!(ids.len(), 28);
        for (i, id) in ids.iter().enumerate() {
            let expected = if i < 17 {
                0
            } else if i < 21 {
                1
            } else {
                2
            };
            assert_eq!(shortcut_group_index(id), expected, "group for {id}");
        }
        assert_eq!(shortcut_group_index("unknown_id"), 2);

        let info = crate::platform::version::BuildInfo::current();
        let meta = about_build_meta_line(info);
        assert!(meta.contains(info.channel), "meta missing channel: {meta}");
        assert!(meta.contains(info.target), "meta missing target: {meta}");
        assert!(meta.contains(info.profile), "meta missing profile: {meta}");
        assert!(meta.contains(info.commit), "meta missing commit: {meta}");
        assert!(
            meta.contains(&format!("DB schema v{}", info.schema_version)),
            "meta missing schema: {meta}"
        );

        assert_eq!(about_update_status_text(true, None, false), "Checking…");
        assert_eq!(
            about_update_status_text(true, Some("Checking signed release manifest..."), true),
            "Checking signed release manifest..."
        );
        assert_eq!(
            about_update_status_text(false, Some("Updates: up to date."), true),
            "Updates: up to date."
        );
        assert!(
            about_update_status_text(false, None, false).contains("unconfigured"),
            "unconfigured state must be explicit"
        );
        assert!(
            about_update_status_text(false, None, true).contains("configured"),
            "configured state must be explicit"
        );
    }

    #[test]
    fn settings_notifications_dependent_rows_gate_on_master_and_capability() {
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 3usize));

        // Master off by default: dependent rows are disabled and dispatch nothing.
        let cfg = GlobalConfig::default();
        let props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        let mut acts = Vec::new();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let uploads = find_label_center(&out, "New subscription uploads").expect("uploads switch");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, uploads);
        assert!(
            acts.is_empty(),
            "dependent row must not dispatch while master is off, got {acts:?}"
        );

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let master =
            find_label_center(&out, "Enable desktop notifications").expect("master switch");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, master);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetNotificationsEnabled(true))),
            "master toggle must dispatch SetNotificationsEnabled(true), got {acts:?}"
        );

        // Master on: dependent toggles dispatch flipped values.
        let cfg_on = GlobalConfig {
            desktop: crate::storage::global::DesktopConfig {
                notifications_enabled: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let props_on = settings_props(&cfg_on, &stats, &portable, &[], "auto", full_caps());
        acts.clear();
        let out = run_frame(&ctx, &props_on, &mut form, &mut thumbs, &mut acts, vec![]);
        let uploads = find_label_center(&out, "New subscription uploads").expect("uploads switch");
        let _ = click_at(&ctx, &props_on, &mut form, &mut thumbs, &mut acts, uploads);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetNotifyNewUploads(false))),
            "uploads toggle must dispatch SetNotifyNewUploads(false), got {acts:?}"
        );

        // Capability unavailable: master toggle dispatches nothing.
        let mut no_caps = full_caps();
        no_caps.notifications = false;
        let props_off = settings_props(&cfg, &stats, &portable, &[], "auto", no_caps);
        acts.clear();
        let out = run_frame(&ctx, &props_off, &mut form, &mut thumbs, &mut acts, vec![]);
        let master =
            find_label_center(&out, "Enable desktop notifications").expect("disabled master");
        let _ = click_at(&ctx, &props_off, &mut form, &mut thumbs, &mut acts, master);
        assert!(
            acts.is_empty(),
            "master must not dispatch without the notifications capability, got {acts:?}"
        );
    }

    #[test]
    fn settings_integrations_rows_use_os_state_and_dependencies() {
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let mut props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 4usize));
        let mut acts = Vec::new();

        // OS startup off: the minimized-on-autostart preference stays disabled.
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let minimized =
            find_label_center(&out, "Start minimized / tray on auto-start").expect("minimized");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, minimized);
        assert!(
            acts.is_empty(),
            "minimized preference must not dispatch while OS startup is off, got {acts:?}"
        );

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let login = find_label_center(&out, "Launch yt-rs at user login").expect("login toggle");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, login);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetLaunchAtStartup(true))),
            "expected SetLaunchAtStartup(true) from OS-off state, got {acts:?}"
        );

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let proto = find_label_center(&out, "Register yt-rs:// custom protocol").expect("protocol");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, proto);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetProtocolRegistered(true))),
            "expected SetProtocolRegistered(true) from OS-unregistered state, got {acts:?}"
        );

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let single = find_label_center(&out, "Single-instance mode").expect("single-instance");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, single);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetSingleInstance(false))),
            "expected SetSingleInstance(false) (default true flipped), got {acts:?}"
        );

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let discord = find_label_center(&out, "Discord Rich Presence").expect("discord toggle");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, discord);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetDiscordRpcEnabled(true))),
            "expected SetDiscordRpcEnabled(true), got {acts:?}"
        );

        // OS startup on: the minimized preference becomes dispatchable.
        props.startup_os_enabled = true;
        acts.clear();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let minimized =
            find_label_center(&out, "Start minimized / tray on auto-start").expect("minimized");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, minimized);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetStartMinimized(true))),
            "expected SetStartMinimized(true) with OS startup on, got {acts:?}"
        );
    }

    #[test]
    fn settings_shortcuts_render_groups_keycaps_capture_and_dispatch() {
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        // Mirror of the 28 production rows (ShortcutAction::ALL id/label/default
        // combo); the app module is private to the UI layer.
        let raw_rows: [(&str, &str, &str); 28] = [
            ("play_pause", "Play / Pause", "Space"),
            ("seek_back_5", "Seek Back 5s", "Left"),
            ("seek_forward_5", "Seek Forward 5s", "Right"),
            ("seek_back_10", "Seek Back 10s", "J"),
            ("seek_forward_10", "Seek Forward 10s", "L"),
            ("seek_start", "Jump to Start", "Home"),
            ("seek_end", "Jump Near End", "End"),
            ("volume_up", "Volume Up (+5%)", "Up"),
            ("volume_down", "Volume Down (-5%)", "Down"),
            ("toggle_mute", "Mute / Unmute", "M"),
            ("toggle_fullscreen", "Toggle Fullscreen", "F"),
            ("toggle_captions", "Toggle Captions", "C"),
            ("speed_down", "Decrease Speed", "["),
            ("speed_up", "Increase Speed", "]"),
            ("frame_back", "Previous Frame", ","),
            ("frame_forward", "Next Frame", "."),
            ("screenshot", "Capture Screenshot", "S"),
            ("next_queue", "Next in Queue", "Shift+N"),
            ("prev_queue", "Previous in Queue", "Shift+P"),
            ("prev_chapter", "Previous Chapter", "Shift+Left"),
            ("next_chapter", "Next Chapter", "Shift+Right"),
            ("nav_back", "Navigate Back", "Alt+Left"),
            ("nav_forward", "Navigate Forward", "Alt+Right"),
            ("focus_search", "Focus Search Bar", "Ctrl+F"),
            ("toggle_pip", "Toggle Picture-in-Picture", "Ctrl+Shift+P"),
            ("toggle_miniplayer", "Toggle Mini-Player (I)", "I"),
            (
                "toggle_audio_only",
                "Toggle Audio-Only Mode",
                "Ctrl+Shift+A",
            ),
            (
                "toggle_always_on_top",
                "Toggle Always on Top",
                "Ctrl+Shift+T",
            ),
        ];
        let rows: Vec<(String, String, String)> = raw_rows
            .iter()
            .map(|(id, label, combo)| (id.to_string(), label.to_string(), combo.to_string()))
            .collect();
        assert_eq!(rows.len(), 28);
        let conflicts: Vec<(String, String, String)> = vec![(
            "Play / Pause".to_owned(),
            "Seek Back 5s".to_owned(),
            "Space".to_owned(),
        )];
        let mut props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        props.shortcuts = &rows;
        props.shortcut_conflicts = &conflicts;
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 5usize));
        let mut acts = Vec::new();

        let out = run_frame_sized(
            &ctx,
            &props,
            &mut form,
            &mut thumbs,
            &mut acts,
            vec![],
            2600.0,
        );
        let texts = collect_texts(&out);
        for marker in [
            "Playback",
            "Queue and chapters",
            "Navigation and player modes",
        ] {
            assert!(
                texts.iter().any(|t| t == marker),
                "shortcut group {marker:?} missing; first texts: {:?}",
                &texts[..texts.len().min(16)]
            );
        }
        assert!(
            texts.iter().any(|t| t == "Ctrl") && texts.iter().any(|t| t == "Shift"),
            "styled keycaps must render modifier tokens separately"
        );
        assert!(
            texts
                .iter()
                .any(|t| t.contains("Shortcut conflict on [Space]: Play / Pause and Seek Back 5s")),
            "conflict warning missing; first texts: {:?}",
            &texts[..texts.len().min(16)]
        );

        let rebind = find_label_center(&out, "Rebind Play / Pause").expect("play/pause rebind");
        let _ = click_at_sized(
            &ctx,
            &props,
            &mut form,
            &mut thumbs,
            &mut acts,
            rebind,
            2600.0,
        );
        assert!(
            acts.iter().any(|a| matches!(
                a,
                UiAction::BeginShortcutRebind(id) if id == "play_pause"
            )),
            "expected BeginShortcutRebind(play_pause), got {acts:?}"
        );

        // Capture state: note with the action label, Press key… button, Cancel dispatch.
        props.rebinding_action_id = Some("play_pause");
        acts.clear();
        let out = run_frame_sized(
            &ctx,
            &props,
            &mut form,
            &mut thumbs,
            &mut acts,
            vec![],
            2600.0,
        );
        let texts = collect_texts(&out);
        assert!(
            texts
                .iter()
                .any(|t| t.contains("Listening for Play / Pause. Press Esc to cancel.")),
            "capture note missing; first texts: {:?}",
            &texts[..texts.len().min(16)]
        );
        assert!(
            texts.iter().any(|t| t == "Press key…"),
            "capturing row must show the Press key… state"
        );
        let cancel = find_label_center(&out, "Cancel rebinding").expect("cancel rebind button");
        let _ = click_at_sized(
            &ctx,
            &props,
            &mut form,
            &mut thumbs,
            &mut acts,
            cancel,
            2600.0,
        );
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::CancelShortcutRebind)),
            "expected CancelShortcutRebind, got {acts:?}"
        );

        props.rebinding_action_id = None;
        acts.clear();
        let out = run_frame_sized(
            &ctx,
            &props,
            &mut form,
            &mut thumbs,
            &mut acts,
            vec![],
            2600.0,
        );
        let global =
            find_label_center(&out, "Enable optional OS global hotkeys").expect("global hotkeys");
        let _ = click_at_sized(
            &ctx,
            &props,
            &mut form,
            &mut thumbs,
            &mut acts,
            global,
            2600.0,
        );
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetGlobalHotkeysEnabled(true))),
            "expected SetGlobalHotkeysEnabled(true), got {acts:?}"
        );

        acts.clear();
        let out = run_frame_sized(
            &ctx,
            &props,
            &mut form,
            &mut thumbs,
            &mut acts,
            vec![],
            2600.0,
        );
        let reset = find_label_center(&out, "Reset shortcuts").expect("reset shortcuts button");
        let _ = click_at_sized(
            &ctx,
            &props,
            &mut form,
            &mut thumbs,
            &mut acts,
            reset,
            2600.0,
        );
        assert!(
            acts.iter().any(|a| matches!(a, UiAction::ResetShortcuts)),
            "expected ResetShortcuts, got {acts:?}"
        );
    }

    #[test]
    fn settings_about_rows_dispatch_and_render_actual_build_info() {
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let mut props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 6usize));
        let mut acts = Vec::new();

        let info = crate::platform::version::BuildInfo::current();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let texts = collect_texts(&out);
        assert!(
            texts
                .iter()
                .any(|t| t.contains(&format!("{} v{}", info.name, info.version))),
            "actual version heading missing; first texts: {:?}",
            &texts[..texts.len().min(16)]
        );
        assert!(
            texts
                .iter()
                .any(|t| t.contains(&about_build_meta_line(info))),
            "actual build meta line missing; first texts: {:?}",
            &texts[..texts.len().min(16)]
        );
        assert!(
            texts.iter().any(|t| t.contains("Standard (per-user)")),
            "actual storage mode missing; first texts: {:?}",
            &texts[..texts.len().min(16)]
        );
        assert!(
            texts.iter().any(|t| {
                t.contains("Updates: manual/unconfigured (no signed release endpoint configured for this build).")
            }),
            "unconfigured update state must be shown honestly; first texts: {:?}",
            &texts[..texts.len().min(16)]
        );

        let export = find_label_center(&out, "Export diagnostics").expect("export button");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, export);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::ExportDiagnostics)),
            "expected ExportDiagnostics, got {acts:?}"
        );

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let check = find_label_center(&out, "Check for updates").expect("check updates button");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, check);
        assert!(
            acts.iter().any(|a| matches!(a, UiAction::CheckForUpdates)),
            "expected CheckForUpdates, got {acts:?}"
        );

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let auto =
            find_label_center(&out, "Auto-check signed updates on launch").expect("auto-check");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, auto);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetUpdateAutoCheck(true))),
            "expected SetUpdateAutoCheck(true), got {acts:?}"
        );

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let anchor = find_label_prefix_center(&out, "Update channel:").expect("channel select");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, anchor);
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let pre = find_label_center(&out, "Prerelease (Alpha/Beta/RC)").expect("prerelease item");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, pre);
        assert!(
            acts.iter().any(|a| matches!(
                a,
                UiAction::SetUpdateChannel(crate::platform::updater::UpdateChannel::Prerelease)
            )),
            "expected SetUpdateChannel(Prerelease), got {acts:?}"
        );

        // While checking, the button is disabled and dispatches nothing.
        props.checking_updates = true;
        acts.clear();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let checking = find_label_center(&out, "Checking updates…").expect("checking button");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, checking);
        assert!(
            !acts.iter().any(|a| matches!(a, UiAction::CheckForUpdates)),
            "disabled checking button must not dispatch, got {acts:?}"
        );
        let texts = collect_texts(&out);
        assert!(
            texts.iter().any(|t| t.contains("Checking…")),
            "checking state must be displayed; first texts: {:?}",
            &texts[..texts.len().min(16)]
        );
    }

    #[test]
    fn settings_shortcuts_scroll_settles_without_drift() {
        let rows: Vec<(String, String, String)> = [
            ("play_pause", "Play / Pause", "Space"),
            ("seek_back_5", "Seek Back 5s", "Left"),
            ("seek_forward_5", "Seek Forward 5s", "Right"),
            ("seek_back_10", "Seek Back 10s", "J"),
            ("seek_forward_10", "Seek Forward 10s", "L"),
            ("seek_start", "Jump to Start", "Home"),
            ("seek_end", "Jump Near End", "End"),
            ("volume_up", "Volume Up (+5%)", "Up"),
            ("volume_down", "Volume Down (-5%)", "Down"),
            ("toggle_mute", "Mute / Unmute", "M"),
            ("toggle_fullscreen", "Toggle Fullscreen", "F"),
            ("toggle_captions", "Toggle Captions", "C"),
            ("speed_down", "Decrease Speed", "["),
            ("speed_up", "Increase Speed", "]"),
            ("frame_back", "Previous Frame", ","),
            ("frame_forward", "Next Frame", "."),
            ("screenshot", "Capture Screenshot", "S"),
            ("next_queue", "Next in Queue", "Shift+N"),
            ("prev_queue", "Previous in Queue", "Shift+P"),
            ("prev_chapter", "Previous Chapter", "Shift+Left"),
            ("next_chapter", "Next Chapter", "Shift+Right"),
            ("nav_back", "Navigate Back", "Alt+Left"),
            ("nav_forward", "Navigate Forward", "Alt+Right"),
            ("focus_search", "Focus Search Bar", "Ctrl+F"),
            ("toggle_pip", "Toggle Picture-in-Picture", "Ctrl+Shift+P"),
            ("toggle_miniplayer", "Toggle Mini-Player (I)", "I"),
            (
                "toggle_audio_only",
                "Toggle Audio-Only Mode",
                "Ctrl+Shift+A",
            ),
            (
                "toggle_always_on_top",
                "Toggle Always on Top",
                "Ctrl+Shift+T",
            ),
        ]
        .iter()
        .map(|(id, label, combo)| (id.to_string(), label.to_string(), combo.to_string()))
        .collect();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;

        for screen_w in [1280.0f32, 1000.0, 800.0, 700.0, 600.0] {
            let ctx = setup_ctx();
            let (_rt, mut thumbs) = make_thumbs();
            let mut props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
            props.shortcuts = &rows;
            let mut form = LibraryFormState::default();
            ctx.data_mut(|d| d.insert_temp(settings_section_id(), 5usize));
            let mut acts = Vec::new();
            let mut time = 10.0;
            let hover_x = (screen_w * 0.55).min(700.0);
            let hover = vec![egui::Event::PointerMoved(egui::pos2(hover_x, 450.0))];
            for _ in 0..5 {
                time += 0.016;
                let _ = run_frame_timed(
                    &ctx,
                    &props,
                    &mut form,
                    &mut thumbs,
                    &mut acts,
                    hover.clone(),
                    time,
                    screen_w,
                );
            }
            // Continuous wheeling: an impulse every 5 frames, then idle settle.
            let mut ys: Vec<Option<f32>> = Vec::new();
            for i in 0..80 {
                let events = if i % 5 == 0 && i < 20 {
                    vec![egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, -240.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    }]
                } else {
                    vec![]
                };
                time += 0.016;
                let out = run_frame_timed(
                    &ctx,
                    &props,
                    &mut form,
                    &mut thumbs,
                    &mut acts,
                    events,
                    time,
                    screen_w,
                );
                ys.push(find_text_y(&out, "Capture Screenshot"));
            }
            let settled: Vec<Option<f32>> = ys.iter().rev().take(15).cloned().collect();
            assert!(
                settled.windows(2).all(|w| w[0] == w[1] && w[0].is_some()),
                "width {screen_w}: scroll must settle without drift; ys={ys:?}"
            );
            // No upward reversal > 0.5px after the marker starts moving up-screen
            // (y decreasing = scrolling down) during the idle-settle tail.
            let tail: Vec<f32> = ys.iter().skip(40).filter_map(|y| *y).collect();
            for w in tail.windows(2) {
                assert!(
                    w[1] <= w[0] + 0.5,
                    "width {screen_w}: upward reversal {:?} -> {:?} (auto-adjust jerk); ys={ys:?}",
                    w[0],
                    w[1]
                );
            }
        }
    }

    #[test]
    fn settings_shortcuts_row_pitches_are_uniform() {
        let rows: Vec<(String, String, String)> = [
            ("play_pause", "Play / Pause", "Space"),
            ("seek_back_5", "Seek Back 5s", "Left"),
            ("seek_forward_5", "Seek Forward 5s", "Right"),
            ("seek_back_10", "Seek Back 10s", "J"),
            ("seek_forward_10", "Seek Forward 10s", "L"),
            ("seek_start", "Jump to Start", "Home"),
            ("seek_end", "Jump Near End", "End"),
            ("volume_up", "Volume Up (+5%)", "Up"),
            ("volume_down", "Volume Down (-5%)", "Down"),
            ("toggle_mute", "Mute / Unmute", "M"),
            ("toggle_fullscreen", "Toggle Fullscreen", "F"),
            ("toggle_captions", "Toggle Captions", "C"),
            ("speed_down", "Decrease Speed", "["),
            ("speed_up", "Increase Speed", "]"),
            ("frame_back", "Previous Frame", ","),
            ("frame_forward", "Next Frame", "."),
            ("screenshot", "Capture Screenshot", "S"),
            ("next_queue", "Next in Queue", "Shift+N"),
            ("prev_queue", "Previous in Queue", "Shift+P"),
            ("prev_chapter", "Previous Chapter", "Shift+Left"),
            ("next_chapter", "Next Chapter", "Shift+Right"),
            ("nav_back", "Navigate Back", "Alt+Left"),
            ("nav_forward", "Navigate Forward", "Alt+Right"),
            ("focus_search", "Focus Search Bar", "Ctrl+F"),
            ("toggle_pip", "Toggle Picture-in-Picture", "Ctrl+Shift+P"),
            ("toggle_miniplayer", "Toggle Mini-Player (I)", "I"),
            (
                "toggle_audio_only",
                "Toggle Audio-Only Mode",
                "Ctrl+Shift+A",
            ),
            (
                "toggle_always_on_top",
                "Toggle Always on Top",
                "Ctrl+Shift+T",
            ),
        ]
        .iter()
        .map(|(id, label, combo)| (id.to_string(), label.to_string(), combo.to_string()))
        .collect();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let mut props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        props.shortcuts = &rows;
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 5usize));
        let mut acts = Vec::new();
        let out = run_frame_sized(
            &ctx,
            &props,
            &mut form,
            &mut thumbs,
            &mut acts,
            vec![],
            2600.0,
        );
        // Row heights must not change with scroll position: intra-group title
        // pitch is a uniform 64px (58px row + 6px item spacing); the two
        // group-boundary pitches include the next group header (121px).
        let mut prev: Option<(String, f32)> = None;
        for (_, label, _) in &rows {
            let y = find_text_y(&out, label).unwrap_or_else(|| panic!("row {label} missing"));
            if let Some((pl, py)) = &prev {
                let pitch = y - py;
                let boundary = matches!(
                    (pl.as_str(), label.as_str()),
                    ("Capture Screenshot", "Next in Queue") | ("Next Chapter", "Navigate Back")
                );
                let expected = if boundary { 121.0 } else { 64.0 };
                assert!(
                    (pitch - expected).abs() < 0.01,
                    "pitch {pl} -> {label} must be {expected}px, got {pitch}"
                );
            }
            prev = Some((label.clone(), y));
        }
    }

    #[test]
    fn settings_nav_click_and_search_switch_sections() {
        let ctx = setup_ctx();
        let (_rt, mut thumbs) = make_thumbs();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let props = settings_props(&cfg, &stats, &portable, &[], "auto", full_caps());
        let mut form = LibraryFormState::default();
        ctx.data_mut(|d| d.insert_temp(settings_section_id(), 0usize));
        let mut acts = Vec::new();

        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let nav = find_label_center(&out, "Audio and power").expect("audio nav row");
        let _ = click_at(&ctx, &props, &mut form, &mut thumbs, &mut acts, nav);
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let texts = collect_texts(&out);
        assert!(
            texts.iter().any(|t| t.contains("Audio-only mode")),
            "nav click must show Audio and power, first texts: {:?}",
            &texts[..texts.len().min(12)]
        );

        // Search auto-switches to the first matching category (existing behavior).
        form.settings_search = "discord".to_owned();
        let out = run_frame(&ctx, &props, &mut form, &mut thumbs, &mut acts, vec![]);
        let texts = collect_texts(&out);
        assert!(
            texts.iter().any(|t| t.contains("Discord Rich Presence")),
            "search 'discord' must resolve to Integrations, first texts: {:?}",
            &texts[..texts.len().min(12)]
        );
        assert!(
            find_label_center(&out, "Integrations").is_some(),
            "matching category must stay visible in nav"
        );
        assert!(
            find_label_center(&out, "Shortcuts").is_none(),
            "non-matching categories must be filtered from nav"
        );
    }
}

#[cfg(test)]
mod playlist_tests {
    use super::*;
    use crate::platform::PortableStatus;

    fn shape_has_fill(shape: &egui::Shape, fill: Color32) -> bool {
        match shape {
            egui::Shape::Rect(r) => r.fill == fill,
            egui::Shape::Vec(v) => v.iter().any(|s| shape_has_fill(s, fill)),
            _ => false,
        }
    }

    fn base_props<'a>(
        collections: &'a [CollectionSummary],
        items: &'a [CollectionItem],
        watched_ids: &'a HashSet<String>,
        global_cfg: &'a GlobalConfig,
        stats: &'a StorageStats,
        portable: &'a PortableStatus,
    ) -> LibraryPageProps<'a> {
        LibraryPageProps {
            section: LibrarySection::Playlists,
            active_profile_id: 1,
            profiles: &[],
            private_mode: false,
            record_watch_history: true,
            record_search_history: true,
            auto_resume: true,
            ready: true,
            storage_failed: false,
            history_retention_days: None,
            search_history_limit: 50,
            background_playback: true,
            ryd_enabled: false,
            dearrow_enabled: false,
            persist_queue: true,
            autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
            hide_shorts: false,
            hide_watched: false,
            hide_upcoming: false,
            blocked_channels: &[],
            blocked_keywords: &[],
            watched_ids,
            global_cfg,
            history_items: &[],
            history_has_next: false,
            history_loading: false,
            history_load_failed: false,
            history_next_offset: 0,
            search_history: &[],
            subscriptions: &[],
            sub_feed: &[],
            sub_refreshing: false,
            collections,
            active_collection_id: collections.first().map(|c| c.id),
            collection_items: items,
            collection_has_next: false,
            collection_loading: false,
            collection_load_failed: false,
            collection_next_offset: 0,
            stats,
            thumb_hit_stats: (0, 0, 0, 0),
            backups: &[],
            exports_dir: None,
            storage_notice: None,
            desktop_caps: PlatformCapabilities::detect(),
            shortcuts: &[],
            shortcut_conflicts: &[],
            rebinding_action_id: None,
            audio_devices: &[],
            selected_audio_device: "",
            always_on_top: false,
            audio_only: false,
            startup_os_enabled: false,
            protocol_os_registered: false,
            safe_mode: false,
            portable_status: portable,
            update_status: None,
            checking_updates: false,
        }
    }

    #[test]
    fn playlist_layout_tokens_and_responsive_helpers_match_spec() {
        assert_eq!(design::PLAYLIST_CARD_RADIUS, 12.0);
        assert_eq!(design::PLAYLIST_ROW_THUMB_W, 112.0);
        assert_eq!(design::PLAYLIST_ROW_THUMB_H, 63.0);
        assert_eq!(design::PLAYLIST_ROW_MIN_H, 80.0);
        assert_eq!(design::PLAYLIST_BUTTON_H, 36.0);
        assert_eq!(design::PLAYLIST_TITLE_SIZE, 14.0);
        assert_eq!(design::SHELL_POPUP_ANIM_SECS, 0.15);
        assert_eq!(
            design::shell_popup_bg(),
            Color32::from_rgba_unmultiplied(8, 8, 8, 240)
        );
        assert_eq!(playlist_summary_width(1280.0), 300.0);
        assert!((playlist_summary_width(920.0) - 248.4).abs() < 0.01);
        assert_eq!(playlist_summary_width(600.0), 238.0);
        let (cols_wide, _) = playlist_grid_columns(1200.0);
        assert!(cols_wide >= 4);
        let (cols_narrow, cw) = playlist_grid_columns(180.0);
        assert_eq!(cols_narrow, 1);
        assert!(cw >= 120.0);
        assert_eq!(design::PLAYLIST_DETAIL_ROW_TITLE_SIZE, 16.0);
        assert_eq!(design::PLAYLIST_DETAIL_ROW_META_SIZE, 13.0);
        assert_eq!(design::PLAYLIST_DETAIL_ROW_TEXT_GAP, 16.0);
        assert_eq!(
            design::playlist_detail_row_metrics(900.0),
            (124.0, 192.0, 108.0)
        );
        assert_eq!(
            design::playlist_detail_row_metrics(600.0),
            (106.0, 160.0, 90.0)
        );
        assert_eq!(
            design::playlist_detail_row_metrics(599.0),
            (80.0, 112.0, 63.0)
        );
    }

    #[test]
    fn playlist_grid_renders_menu_with_rgba_8_8_8_240_and_gates_delete_behind_confirm() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let collections = vec![CollectionSummary {
            id: 42,
            kind: CollectionKind::Playlist,
            name: "Scenic trips".to_owned(),
            item_count: 3,
            updated_at: 0,
            cover_thumb_url: String::new(),
        }];
        let items = vec![];
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let props = base_props(&collections, &items, &watched, &cfg, &stats, &portable);
        let mut form = LibraryFormState::default();
        let ctx = egui::Context::default();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let card_ctx = CardViewCtx {
            playlists: &collections,
            watched_ids: &watched,
            signed_in: false,
            remote_playlist_id: None,
        };

        // Pre-open the playlist context menu to verify RGBA(8,8,8,240) rendering.
        ctx.data_mut(|d| {
            d.insert_temp(
                playlist_state_id(),
                PlaylistViewState {
                    detail_id: None,
                    open_menu: Some(PlaylistMenuState {
                        anchor: Rect::from_min_size(egui::pos2(300.0, 200.0), vec2(32.0, 32.0)),
                        opened_at: 0.0,
                        kind: PlaylistMenuKind::Collection(42),
                    }),
                    dialog: None,
                    pending_create_ids: None,
                },
            );
        });
        let mut acts = Vec::new();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        // egui::Area runs a hidden sizing pass on the first frame an area appears.
        let mut sizing = ctx.run_ui(raw.clone(), |ui| {
            library_page(ui, &props, &mut form, &card_ctx, &mut thumbs, &mut acts);
        });
        sizing.textures_delta.clear();
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            library_page(ui, &props, &mut form, &card_ctx, &mut thumbs, &mut acts);
        });
        out.textures_delta.clear();
        assert!(
            out.shapes
                .iter()
                .any(|s| shape_has_fill(&s.shape, design::shell_popup_bg())),
            "expected near-black RGBA(8,8,8,240) playlist menu"
        );
        assert!(
            !acts
                .iter()
                .any(|a| matches!(a, UiAction::DeletePlaylist(_))),
            "delete must not fire without confirmation"
        );

        // Pre-open the Delete confirmation dialog and verify RGBA(8,8,8,240) modal & no auto-delete.
        ctx.data_mut(|d| {
            d.insert_temp(
                playlist_state_id(),
                PlaylistViewState {
                    detail_id: None,
                    open_menu: None,
                    dialog: Some(PlaylistDialogState {
                        opened_at: 0.0,
                        focus_requested: true,
                        input: String::new(),
                        error: None,
                        kind: PlaylistDialogKind::Delete {
                            id: 42,
                            name: "Scenic trips".to_owned(),
                        },
                    }),
                    pending_create_ids: None,
                },
            );
        });
        acts.clear();
        let mut sizing2 = ctx.run_ui(raw.clone(), |ui| {
            library_page(ui, &props, &mut form, &card_ctx, &mut thumbs, &mut acts);
        });
        sizing2.textures_delta.clear();
        let mut out2 = ctx.run_ui(raw, |ui| {
            library_page(ui, &props, &mut form, &card_ctx, &mut thumbs, &mut acts);
        });
        out2.textures_delta.clear();
        assert!(
            out2.shapes
                .iter()
                .any(|s| shape_has_fill(&s.shape, design::shell_popup_bg())),
            "expected near-black RGBA(8,8,8,240) delete confirmation modal"
        );
        assert!(
            !acts
                .iter()
                .any(|a| matches!(a, UiAction::DeletePlaylist(_))),
            "delete must wait for explicit confirm click"
        );
    }

    #[test]
    fn playlist_detail_renders_summary_rows_and_preserves_pagination() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let collections = vec![CollectionSummary {
            id: 7,
            kind: CollectionKind::Playlist,
            name: "Rust & programming".to_owned(),
            item_count: 250,
            updated_at: 0,
            cover_thumb_url: String::new(),
        }];
        let items = vec![
            CollectionItem {
                id: 1,
                collection_id: 7,
                video_id: "vid12345678".to_owned(),
                position: 0,
                title: "Build a better developer workspace".to_owned(),
                channel_name: "Studio Byte".to_owned(),
                duration: "15:46".to_owned(),
                thumb_url: String::new(),
                added_at: 0,
            },
            CollectionItem {
                id: 2,
                collection_id: 7,
                video_id: "vid87654321".to_owned(),
                position: 1,
                title: "Designing fast desktop layouts".to_owned(),
                channel_name: "Studio Byte".to_owned(),
                duration: "12:10".to_owned(),
                thumb_url: String::new(),
                added_at: 0,
            },
        ];
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let mut props = base_props(&collections, &items, &watched, &cfg, &stats, &portable);
        props.collection_has_next = true;
        let mut form = LibraryFormState::default();
        let ctx = egui::Context::default();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let card_ctx = CardViewCtx {
            playlists: &collections,
            watched_ids: &watched,
            signed_in: false,
            remote_playlist_id: None,
        };
        ctx.data_mut(|d| {
            d.insert_temp(
                playlist_state_id(),
                PlaylistViewState {
                    detail_id: Some(7),
                    open_menu: None,
                    dialog: None,
                    pending_create_ids: None,
                },
            );
        });
        let mut acts = Vec::new();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            library_page(ui, &props, &mut form, &card_ctx, &mut thumbs, &mut acts);
        });
        assert!(!out.shapes.is_empty());
        let mut thumb_ys: Vec<f32> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if (r.rect.width() - 192.0).abs() < 0.5
                        && (r.rect.height() - 108.0).abs() < 0.5 =>
                {
                    Some(r.rect.top())
                }
                _ => None,
            })
            .collect();
        thumb_ys.sort_by(f32::total_cmp);
        thumb_ys.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        assert_eq!(
            thumb_ys.len(),
            2,
            "expected two 192x108 thumbnail rects in playlist detail rows at 1280px viewport"
        );
        assert!(
            (thumb_ys[1] - thumb_ys[0] - 127.0).abs() < 0.5,
            "expected 124px row height + 3px gap (127px stride), got {}",
            thumb_ys[1] - thumb_ys[0]
        );
        out.textures_delta.clear();
    }

    #[test]
    fn playlist_cover_has_no_bottom_black_overlay() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let ctx = egui::Context::default();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(192.0, 108.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    vec2(320.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let pal = playlist_palette(ui);
                draw_playlist_cover(
                    ui,
                    &mut thumbs,
                    rect,
                    "https://i.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg",
                    Some("1:00:47"),
                    false,
                    false,
                    &pal,
                );
            },
        );
        let has_scrim = out.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Rect(r) => {
                r.fill == Color32::from_black_alpha(102)
                    && (r.rect.width() - rect.width()).abs() < 0.5
                    && r.rect.height() < rect.height()
            }
            _ => false,
        });
        assert!(
            !has_scrim,
            "playlist cover must not paint a bottom black overlay"
        );
        out.textures_delta.clear();
    }
}
