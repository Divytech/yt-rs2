//! FP4.5D.8C + FP4.5D.8D — Storage and Privacy redesign (`LibrarySection::Storage`).
//!
//! Reuses the D.8A/D.8B settings design tokens, palette, layout breakpoints,
//! cards, switches, dropdowns, and integer-snapped scroll pattern from
//! `library_views` without modifying Desktop Settings or backend semantics.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Key, Layout, Margin, Order, Pos2, Rect,
    RichText, ScrollArea, Sense, Shadow, Stroke, StrokeKind, TextEdit, TextFormat, Ui, UiBuilder,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use crate::storage::{AutoplayPolicy, BackupSummary, ProfileSummary};

use super::design;
use super::helpers::{LibraryFormState, UiAction};
use super::library_views::{
    LibraryPageProps, SETTINGS_APPEAR_SECS, SETTINGS_BUTTON_H, SETTINGS_CARD_PAD,
    SETTINGS_CARD_RADIUS, SETTINGS_DROPDOWN_H, SETTINGS_HEADING_SIZE, SETTINGS_NAV_ROW_H,
    SETTINGS_NAV_ROW_RADIUS, SETTINGS_ROW_MIN_H, SETTINGS_ROW_TITLE_SIZE, SETTINGS_SEARCH_H,
    SETTINGS_SEARCH_RADIUS, SETTINGS_SUPPORTING_SIZE, SettingsPalette, SettingsSelectItem,
    popup_enter_progress, settings_group, settings_layout_metrics, settings_lerp_color,
    settings_notice, settings_palette, settings_panel_header, settings_row_layout,
    settings_select_row, settings_toggle_row, settings_value_row,
};

const MAX_BLOCKED_KEYWORDS: usize = 128;
const MAX_BLOCKED_CHANNELS: usize = 256;
const MAX_PROFILE_NAME_BYTES: usize = 64;

const PROFILE_MARK_SIZE: f32 = 44.0;
const PROFILE_MARK_COMPACT_SIZE: f32 = 36.0;
const PROFILE_MARK_RADIUS: u8 = 12;

const DIALOG_MAX_W: f32 = 440.0;
const DIALOG_RADIUS: u8 = 12;
const DIALOG_BACKDROP_ALPHA: u8 = 153; // rgba(0, 0, 0, 0.60)

const STORAGE_CATEGORIES: [(&str, &str); 6] = [
    (
        "Local profiles",
        "switch create rename delete local profile default",
    ),
    (
        "Privacy and playback",
        "private history retention search limit resume autoplay queue audio dislike dearrow",
    ),
    (
        "Content filters",
        concat!(
            "hide shorts watched upcoming premieres channel keyword block ",
            "content region country locale gl automatic manual",
        ),
    ),
    (
        "Storage and cache",
        "stats metadata thumbnail disk budget offline disposable cache clear activity history",
    ),
    (
        "Import and export",
        "library json csv exports directory file ytm-rs freetube takeout",
    ),
    (
        "Backups and recovery",
        "sqlite backup retention restore replace delete",
    ),
];

const RETENTION_OPTIONS: [(&str, Option<u32>); 5] = [
    ("Unlimited", None),
    ("7 days", Some(7)),
    ("30 days", Some(30)),
    ("90 days", Some(90)),
    ("365 days", Some(365)),
];

const SEARCH_LIMIT_OPTIONS: [(&str, usize); 4] = [
    ("25 entries", 25),
    ("50 entries", 50),
    ("100 entries", 100),
    ("500 entries", 500),
];

const AUTOPLAY_OPTIONS: [AutoplayPolicy; 4] = [
    AutoplayPolicy::Off,
    AutoplayPolicy::QueueOrPlaylist,
    AutoplayPolicy::Related,
    AutoplayPolicy::QueueThenRelated,
];

const THUMB_BUDGET_OPTIONS: [u64; 6] = [8, 32, 64, 128, 256, 512];
const BACKUP_RETENTION_OPTIONS: [usize; 3] = [5, 10, 20];

#[derive(Clone, Debug, PartialEq)]
enum StorageDialogKind {
    CreateProfile,
    RenameProfile { id: i64 },
    DeleteProfile { id: i64, name: String },
    ClearCaches,
    ClearActivity { profile_name: String },
    RestoreBackup { path: PathBuf, file_name: String },
    DeleteBackup { file_name: String },
}

#[derive(Clone, Debug)]
struct StorageDialogState {
    kind: StorageDialogKind,
    opened_at: f64,
    error: String,
    focus_input: bool,
}

#[derive(Clone, Default)]
struct StorageFormFeedback {
    keyword_error: String,
    channel_error: String,
    import_error: String,
}

#[derive(Clone, Copy)]
enum StorageGlyph {
    User,
    Lock,
    Filter,
    Drive,
    Transfer,
    Archive,
    Plus,
    Edit,
    Trash,
    Download,
    File,
    Refresh,
    Check,
}

#[derive(Clone, Copy)]
enum ButtonStyle {
    Standard,
    Primary,
    Danger,
}

fn storage_section_id() -> egui::Id {
    egui::Id::unique("fp45d8cd-storage-section")
}

fn storage_search_id() -> egui::Id {
    egui::Id::unique("fp45d8cd-storage-search")
}

fn storage_dialog_id() -> egui::Id {
    egui::Id::unique("fp45d8cd-storage-dialog")
}

fn storage_feedback_id() -> egui::Id {
    egui::Id::unique("fp45d8cd-storage-feedback")
}

fn storage_match(index: usize, query: &str) -> bool {
    if index >= STORAGE_CATEGORIES.len() {
        return false;
    }
    let (label, keywords) = STORAGE_CATEGORIES[index];
    let label_lc = label.to_ascii_lowercase();
    let q = query.trim().to_ascii_lowercase();
    q.split_whitespace()
        .all(|term| label_lc.contains(term) || keywords.contains(term))
}

fn storage_visible_indices(query: &str) -> Vec<usize> {
    (0..STORAGE_CATEGORIES.len())
        .filter(|&i| storage_match(i, query))
        .collect()
}

fn storage_resolve_section(current: usize, query: &str) -> Option<usize> {
    if current < STORAGE_CATEGORIES.len() && storage_match(current, query) {
        Some(current)
    } else {
        storage_visible_indices(query).into_iter().next()
    }
}

fn active_profile_name(profiles: &[ProfileSummary], active_id: i64) -> String {
    profiles
        .iter()
        .find(|p| p.id == active_id)
        .map_or_else(|| "Default".to_owned(), |p| p.name.clone())
}

fn profile_can_delete(active_id: i64, profiles: &[ProfileSummary]) -> bool {
    active_id != 1 && profiles.len() > 1
}

fn validate_profile_name(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a profile name.");
    }
    if trimmed.len() > MAX_PROFILE_NAME_BYTES {
        return Err("Profile name must fit within 64 UTF-8 bytes.");
    }
    Ok(trimmed.to_owned())
}

fn validate_keyword(raw: &str, existing: &[String]) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a keyword.");
    }
    if existing.len() >= MAX_BLOCKED_KEYWORDS {
        return Err("Filter limit reached (128 keywords).");
    }
    if existing.iter().any(|k| k.eq_ignore_ascii_case(trimmed)) {
        return Err("Already blocked.");
    }
    Ok(trimmed.to_owned())
}

fn validate_channel(raw: &str, existing: &[String]) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a channel name or ID.");
    }
    if existing.len() >= MAX_BLOCKED_CHANNELS {
        return Err("Filter limit reached (256 channels).");
    }
    if existing.iter().any(|c| c == trimmed) {
        return Err("Already blocked.");
    }
    Ok(trimmed.to_owned())
}

fn danger_colors(ui: &Ui) -> (Color32, Color32, Color32, Color32) {
    if ui.visuals().dark_mode {
        (
            Color32::from_rgb(0xEF, 0x8C, 0x91),
            Color32::from_rgb(0x82, 0x50, 0x59),
            Color32::from_rgba_unmultiplied(0x52, 0x22, 0x2B, 0x48),
            Color32::from_rgba_unmultiplied(0x8B, 0x3A, 0x44, 0x58),
        )
    } else {
        (
            Color32::from_rgb(0xA3, 0x27, 0x3A),
            Color32::from_rgb(0xC9, 0x7A, 0x86),
            Color32::from_rgb(0xFC, 0xE8, 0xEC),
            Color32::from_rgb(0xF8, 0xD3, 0xDB),
        )
    }
}

fn category_glyph(index: usize) -> StorageGlyph {
    match index {
        0 => StorageGlyph::User,
        1 => StorageGlyph::Lock,
        2 => StorageGlyph::Filter,
        3 => StorageGlyph::Drive,
        4 => StorageGlyph::Transfer,
        _ => StorageGlyph::Archive,
    }
}

fn paint_glyph(p: &egui::Painter, glyph: StorageGlyph, c: Pos2, sz: f32, col: Color32) {
    let s = sz / 18.0;
    let pt = |x: f32, y: f32| c + vec2((x - 9.0) * s, (y - 9.0) * s);
    let st = Stroke::new((1.55 * s).max(1.2), col);
    match glyph {
        StorageGlyph::User => {
            p.circle_stroke(pt(9.0, 6.2), 2.9 * s, st);
            p.add(egui::Shape::line(
                vec![
                    pt(3.5, 15.2),
                    pt(4.6, 12.2),
                    pt(9.0, 10.8),
                    pt(13.4, 12.2),
                    pt(14.5, 15.2),
                ],
                st,
            ));
        }
        StorageGlyph::Lock => {
            let body = Rect::from_min_max(pt(4.0, 8.2), pt(14.0, 15.2));
            p.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Inside);
            p.add(egui::Shape::line(
                vec![
                    pt(6.3, 8.2),
                    pt(6.3, 5.6),
                    pt(9.0, 3.6),
                    pt(11.7, 5.6),
                    pt(11.7, 8.2),
                ],
                st,
            ));
        }
        StorageGlyph::Filter => {
            p.add(egui::Shape::closed_line(
                vec![
                    pt(2.8, 3.6),
                    pt(15.2, 3.6),
                    pt(10.4, 9.6),
                    pt(10.4, 14.0),
                    pt(7.6, 15.4),
                    pt(7.6, 9.6),
                ],
                st,
            ));
        }
        StorageGlyph::Drive => {
            let body = Rect::from_min_max(pt(2.8, 4.0), pt(15.2, 14.4));
            p.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Inside);
            p.line_segment([pt(2.8, 10.4), pt(15.2, 10.4)], st);
            p.circle_filled(pt(6.0, 12.4), (0.9 * s).max(0.8), col);
            p.circle_filled(pt(8.8, 12.4), (0.9 * s).max(0.8), col);
        }
        StorageGlyph::Transfer => {
            p.line_segment([pt(3.0, 6.2), pt(15.0, 6.2)], st);
            p.add(egui::Shape::line(
                vec![pt(12.2, 3.6), pt(15.0, 6.2), pt(12.2, 8.8)],
                st,
            ));
            p.line_segment([pt(15.0, 12.2), pt(3.0, 12.2)], st);
            p.add(egui::Shape::line(
                vec![pt(5.8, 9.6), pt(3.0, 12.2), pt(5.8, 14.8)],
                st,
            ));
        }
        StorageGlyph::Archive => {
            let lid = Rect::from_min_max(pt(2.8, 3.6), pt(15.2, 7.2));
            let body = Rect::from_min_max(pt(4.0, 7.2), pt(14.0, 14.8));
            p.rect_stroke(lid, CornerRadius::same(1), st, StrokeKind::Inside);
            p.rect_stroke(body, CornerRadius::same(1), st, StrokeKind::Inside);
            p.line_segment([pt(7.2, 10.5), pt(10.8, 10.5)], st);
        }
        StorageGlyph::Plus => {
            p.line_segment([pt(9.0, 4.0), pt(9.0, 14.0)], st);
            p.line_segment([pt(4.0, 9.0), pt(14.0, 9.0)], st);
        }
        StorageGlyph::Edit => {
            p.add(egui::Shape::closed_line(
                vec![
                    pt(3.5, 14.5),
                    pt(4.0, 11.2),
                    pt(12.0, 3.2),
                    pt(14.8, 6.0),
                    pt(6.8, 14.0),
                ],
                st,
            ));
            p.line_segment([pt(10.6, 4.8), pt(13.2, 7.4)], st);
        }
        StorageGlyph::Trash => {
            p.line_segment([pt(3.6, 5.6), pt(14.4, 5.6)], st);
            p.line_segment([pt(7.0, 3.6), pt(11.0, 3.6)], st);
            p.add(egui::Shape::line(
                vec![pt(5.0, 5.6), pt(5.6, 14.6), pt(12.4, 14.6), pt(13.0, 5.6)],
                st,
            ));
            p.line_segment([pt(7.8, 8.2), pt(7.8, 12.2)], st);
            p.line_segment([pt(10.2, 8.2), pt(10.2, 12.2)], st);
        }
        StorageGlyph::Download => {
            p.line_segment([pt(9.0, 3.4), pt(9.0, 11.8)], st);
            p.add(egui::Shape::line(
                vec![pt(5.8, 8.8), pt(9.0, 12.0), pt(12.2, 8.8)],
                st,
            ));
            p.add(egui::Shape::line(
                vec![pt(3.6, 12.4), pt(3.6, 14.8), pt(14.4, 14.8), pt(14.4, 12.4)],
                st,
            ));
        }
        StorageGlyph::File => {
            p.add(egui::Shape::closed_line(
                vec![
                    pt(4.6, 3.0),
                    pt(10.6, 3.0),
                    pt(14.0, 6.4),
                    pt(14.0, 15.0),
                    pt(4.6, 15.0),
                ],
                st,
            ));
            p.add(egui::Shape::line(
                vec![pt(10.6, 3.0), pt(10.6, 6.4), pt(14.0, 6.4)],
                st,
            ));
            p.line_segment([pt(6.8, 9.6), pt(11.8, 9.6)], st);
            p.line_segment([pt(6.8, 12.2), pt(10.4, 12.2)], st);
        }
        StorageGlyph::Refresh => {
            p.add(egui::Shape::line(
                vec![
                    pt(14.0, 7.6),
                    pt(12.6, 4.6),
                    pt(9.0, 3.6),
                    pt(5.2, 5.2),
                    pt(4.0, 9.0),
                    pt(5.6, 12.8),
                    pt(9.2, 14.4),
                    pt(13.0, 13.0),
                    pt(14.2, 10.6),
                ],
                st,
            ));
            p.add(egui::Shape::line(
                vec![pt(14.2, 4.0), pt(14.2, 7.8), pt(10.6, 7.8)],
                st,
            ));
        }
        StorageGlyph::Check => {
            p.add(egui::Shape::line(
                vec![pt(4.0, 9.4), pt(7.6, 13.0), pt(14.2, 5.6)],
                Stroke::new((1.9 * s).max(1.4), col),
            ));
        }
    }
}

fn wrapped_galley(
    p: &egui::Painter,
    text: &str,
    size: f32,
    color: Color32,
    max_width: f32,
    mono: bool,
) -> std::sync::Arc<egui::Galley> {
    let font_id = if mono {
        FontId::monospace(size)
    } else {
        FontId::proportional(size)
    };
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id,
            color,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping {
        max_width: max_width.max(40.0),
        max_rows: usize::MAX,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    p.layout_job(job)
}

fn styled_button_width(ui: &Ui, label: &str, glyph: Option<StorageGlyph>, min_w: f32) -> f32 {
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(13.0), Color32::WHITE)
        .size()
        .x;
    let icon_w = if glyph.is_some() { 22.0 } else { 0.0 };
    (text_w + icon_w + 26.0).max(min_w)
}

#[allow(clippy::too_many_arguments)]
fn draw_styled_button_at(
    ui: &mut Ui,
    rect: Rect,
    id: egui::Id,
    label: &str,
    glyph: Option<StorageGlyph>,
    style: ButtonStyle,
    enabled: bool,
    pal: &SettingsPalette,
) -> bool {
    let resp = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hover_t = design::timed_bool(
            ui,
            id.with("hov"),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let alpha = if enabled { 1.0 } else { 0.42 };
        let (bg, border, fg) = match style {
            ButtonStyle::Standard => (
                settings_lerp_color(pal.control, pal.hover, hover_t),
                settings_lerp_color(pal.border, pal.muted, hover_t),
                pal.text,
            ),
            ButtonStyle::Primary => (
                settings_lerp_color(
                    pal.accent,
                    settings_lerp_color(pal.accent, Color32::WHITE, 0.14),
                    hover_t,
                ),
                pal.accent,
                Color32::WHITE,
            ),
            ButtonStyle::Danger => {
                let (d_fg, d_border, d_bg, d_hov) = danger_colors(ui);
                (settings_lerp_color(d_bg, d_hov, hover_t), d_border, d_fg)
            }
        };
        p.rect_filled(rect, CornerRadius::same(8), bg.gamma_multiply(alpha));
        p.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, border.gamma_multiply(alpha)),
            StrokeKind::Inside,
        );
        if resp.has_focus() {
            p.rect_stroke(
                rect.expand(1.5),
                CornerRadius::same(9),
                ui.visuals().selection.stroke,
                StrokeKind::Inside,
            );
        }
        let font = FontId::proportional(13.0);
        let text_w = p
            .layout_no_wrap(label.to_owned(), font.clone(), fg)
            .size()
            .x;
        let icon_w = if glyph.is_some() { 15.0 + 7.0 } else { 0.0 };
        let start_x = rect.center().x - (icon_w + text_w) * 0.5;
        if let Some(g) = glyph {
            paint_glyph(
                p,
                g,
                Pos2::new(start_x + 7.5, rect.center().y),
                15.0,
                fg.gamma_multiply(alpha),
            );
        }
        p.text(
            Pos2::new(start_x + icon_w, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            fg.gamma_multiply(alpha),
        );
    }
    if enabled && resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn draw_styled_button(
    ui: &mut Ui,
    id: egui::Id,
    label: &str,
    glyph: Option<StorageGlyph>,
    style: ButtonStyle,
    enabled: bool,
    pal: &SettingsPalette,
) -> bool {
    let w = styled_button_width(ui, label, glyph, 86.0).min(ui.available_width().max(86.0));
    let (rect, _) = ui.allocate_exact_size(vec2(w, SETTINGS_BUTTON_H), Sense::hover());
    draw_styled_button_at(ui, rect, id, label, glyph, style, enabled, pal)
}

#[allow(clippy::too_many_arguments)]
fn storage_action_row(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    meta: &str,
    button_label: &str,
    glyph: Option<StorageGlyph>,
    style: ButtonStyle,
    enabled: bool,
    first: bool,
    pal: &SettingsPalette,
) -> bool {
    let btn_w = styled_button_width(ui, button_label, glyph, 96.0);
    let stack = ui.available_width() < 520.0;
    let layout = settings_row_layout(
        ui,
        first,
        title,
        Some(meta),
        enabled,
        pal,
        btn_w,
        SETTINGS_BUTTON_H,
        stack,
        SETTINGS_ROW_MIN_H,
        false,
        false,
    );
    draw_styled_button_at(
        ui,
        layout.control,
        ui.make_persistent_id(("storage-act-btn", id_salt)),
        button_label,
        glyph,
        style,
        enabled,
        pal,
    )
}

fn storage_nav_row(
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
        .unwrap_or(text_w + 68.0)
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
                StrokeKind::Inside,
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
                StrokeKind::Inside,
            );
        }
        let fg = if selected {
            pal.text
        } else {
            settings_lerp_color(pal.muted, pal.text, hover_t)
        };
        let center = rect.center();
        paint_glyph(
            p,
            category_glyph(index),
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
        if width.is_some() {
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
    }
    if resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn draw_storage_search(ui: &mut Ui, search: &mut String, pal: &SettingsPalette, width: f32) {
    let w = width.min(ui.available_width().max(120.0));
    let (rect, _) = ui.allocate_exact_size(vec2(w, SETTINGS_SEARCH_H), Sense::hover());
    let focus_id = egui::Id::unique("fp45d8cd-storage-search-focus");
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
            StrokeKind::Inside,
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
        UiBuilder::new()
            .max_rect(edit_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    edit_ui.visuals_mut().override_text_color = Some(pal.text);
    edit_ui.visuals_mut().widgets.inactive.fg_stroke = Stroke::new(1.0, pal.muted);
    let edit = edit_ui.add(
        TextEdit::singleline(search)
            .frame(egui::Frame::NONE)
            .margin(Margin::ZERO)
            .desired_width(edit_rect.width())
            .hint_text("Find a settings category")
            .id_salt("storage-category-search"),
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
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Clear storage search")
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

fn draw_text_field(
    ui: &mut Ui,
    value: &mut String,
    id_salt: &str,
    hint: &str,
    width: f32,
    pal: &SettingsPalette,
) -> egui::Response {
    let w = width.max(80.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, SETTINGS_DROPDOWN_H), Sense::hover());
    let focus_id = egui::Id::unique(("fp45d8cd-field-focus", id_salt));
    let prev_focused = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(focus_id))
        .unwrap_or(false);
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.center().y - 10.0),
        Pos2::new(rect.right() - 10.0, rect.center().y + 10.0),
    );
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(8), pal.control);
        p.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(
                if prev_focused { 1.5 } else { 1.0 },
                if prev_focused { pal.accent } else { pal.border },
            ),
            StrokeKind::Inside,
        );
    }
    let mut edit_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    edit_ui.visuals_mut().override_text_color = Some(pal.text);
    edit_ui.visuals_mut().widgets.inactive.fg_stroke = Stroke::new(1.0, pal.muted);
    let resp = edit_ui.add(
        TextEdit::singleline(value)
            .frame(egui::Frame::NONE)
            .margin(Margin::ZERO)
            .desired_width(inner.width())
            .hint_text(hint)
            .id_salt(id_salt),
    );
    let focused = resp.has_focus();
    ui.ctx().data_mut(|d| d.insert_temp(focus_id, focused));
    resp
}

fn draw_private_banner(ui: &mut Ui, pal: &SettingsPalette) {
    let avail_w = ui.available_width().max(120.0);
    let text = "Private Session active — watch history, search history, resume and \
                disk cache activity are suppressed by the existing private-session rules.";
    let galley = wrapped_galley(
        ui.painter(),
        text,
        SETTINGS_SUPPORTING_SIZE,
        pal.text,
        avail_w - 50.0,
        false,
    );
    let h = (galley.size().y + 24.0).max(44.0);
    let (rect, _) = ui.allocate_exact_size(vec2(avail_w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(10), pal.selected);
        p.rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0, pal.selected_border),
            StrokeKind::Inside,
        );
        paint_glyph(
            p,
            StorageGlyph::Lock,
            Pos2::new(rect.left() + 21.0, rect.top() + 21.0),
            17.0,
            pal.text,
        );
        p.galley(
            Pos2::new(rect.left() + 38.0, rect.top() + 12.0),
            galley,
            pal.text,
        );
    }
    ui.add_space(16.0);
}

fn draw_scope_label(ui: &mut Ui, active_name: &str, pal: &SettingsPalette) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 20.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        paint_glyph(
            p,
            StorageGlyph::User,
            Pos2::new(rect.left() + 7.5, rect.center().y),
            15.0,
            pal.muted,
        );
        let prefix = "Active local profile: ";
        let pf = FontId::proportional(12.0);
        let pw = p
            .layout_no_wrap(prefix.to_owned(), pf.clone(), pal.muted)
            .size()
            .x;
        p.text(
            Pos2::new(rect.left() + 22.0, rect.center().y),
            Align2::LEFT_CENTER,
            prefix,
            pf.clone(),
            pal.muted,
        );
        p.text(
            Pos2::new(rect.left() + 22.0 + pw, rect.center().y),
            Align2::LEFT_CENTER,
            active_name,
            FontId::proportional(12.5),
            pal.text,
        );
    }
    ui.add_space(11.0);
}

fn draw_row_divider(p: &egui::Painter, rect: Rect, first: bool, pal: &SettingsPalette) {
    if !first {
        p.line_segment(
            [
                Pos2::new(rect.left(), rect.top()),
                Pos2::new(rect.right(), rect.top()),
            ],
            Stroke::new(1.0, pal.border),
        );
    }
}

fn open_dialog(ui: &Ui, form: &mut LibraryFormState, kind: StorageDialogKind) {
    let now = ui.ctx().input(|i| i.time);
    match &kind {
        StorageDialogKind::DeleteProfile { id, .. } => {
            form.confirm_delete_profile = Some(*id);
        }
        StorageDialogKind::ClearActivity { .. } => {
            form.confirm_clear_activity = true;
        }
        StorageDialogKind::RestoreBackup { path, .. } => {
            form.confirm_restore_backup = Some(path.clone());
        }
        _ => {}
    }
    let focus_input = matches!(
        kind,
        StorageDialogKind::CreateProfile | StorageDialogKind::RenameProfile { .. }
    );
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            storage_dialog_id(),
            Some(StorageDialogState {
                kind,
                opened_at: now,
                error: String::new(),
                focus_input,
            }),
        );
    });
}

fn clear_dialog_confirms(form: &mut LibraryFormState) {
    form.confirm_delete_profile = None;
    form.confirm_clear_activity = false;
    form.confirm_restore_backup = None;
}

pub(super) fn draw_storage_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    acts: &mut Vec<UiAction>,
) {
    let pal = settings_palette(ui);
    let sec_id = storage_section_id();
    let search_id = storage_search_id();
    let mut section = ui.data(|d| d.get_temp::<usize>(sec_id)).unwrap_or(0);
    let mut search = ui
        .data(|d| d.get_temp::<String>(search_id))
        .unwrap_or_default();
    let avail_w = ui.available_width().max(200.0);

    if avail_w < 560.0 {
        ui.label(
            RichText::new("Storage and privacy")
                .size(SETTINGS_HEADING_SIZE)
                .strong()
                .color(pal.text),
        );
        ui.add_space(10.0);
        draw_storage_search(ui, &mut search, &pal, avail_w);
    } else {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Storage and privacy")
                    .size(SETTINGS_HEADING_SIZE)
                    .strong()
                    .color(pal.text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                draw_storage_search(ui, &mut search, &pal, 350.0);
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
    let Some(resolved) = storage_resolve_section(section, &query_owned) else {
        egui::Frame::NONE
            .fill(pal.surface)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(CornerRadius::same(SETTINGS_CARD_RADIUS))
            .inner_margin(Margin::same(24))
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
                    if draw_styled_button(
                        ui,
                        ui.make_persistent_id("storage-clear-search"),
                        "Clear search",
                        None,
                        ButtonStyle::Standard,
                        true,
                        &pal,
                    ) {
                        search.clear();
                    }
                    ui.add_space(12.0);
                });
            });
        ui.data_mut(|d| d.insert_temp(search_id, search));
        draw_active_dialog(ui, props, form, &pal, acts);
        return;
    };
    section = resolved;
    ui.data_mut(|d| d.insert_temp(sec_id, section));

    let visible = storage_visible_indices(&query_owned);
    let (nav_w, stacked, gap) = settings_layout_metrics(avail_w);

    if stacked {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for &i in &visible {
                if storage_nav_row(ui, i, STORAGE_CATEGORIES[i].0, section == i, &pal, None) {
                    section = i;
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(sec_id, section));
        ui.add_space(16.0);
        storage_scroll_content(ui, props, form, section, &pal, acts);
    } else {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| {
                ui.set_width(nav_w);
                ui.spacing_mut().item_spacing.y = 5.0;
                for &i in &visible {
                    if storage_nav_row(
                        ui,
                        i,
                        STORAGE_CATEGORIES[i].0,
                        section == i,
                        &pal,
                        Some(nav_w),
                    ) {
                        section = i;
                    }
                }
            });
            ui.vertical(|ui| {
                storage_scroll_content(ui, props, form, section, &pal, acts);
            });
        });
        ui.data_mut(|d| d.insert_temp(sec_id, section));
    }

    ui.data_mut(|d| d.insert_temp(search_id, search));
    draw_active_dialog(ui, props, form, &pal, acts);
}

fn storage_scroll_content(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    section: usize,
    pal: &SettingsPalette,
    acts: &mut Vec<UiAction>,
) {
    // Reuse the D.8B integer-pixel scroll offset snap to keep 1px dividers crisp.
    // ponytail: integer snap loses sub-pixel settle precision; upgrade when egui
    // gains native pixel-snapped scroll offsets.
    let offset_key = egui::Id::unique(("lib-storage-scroll-offset", section));
    let offset = ui.data(|d| d.get_temp::<f32>(offset_key)).unwrap_or(0.0);
    let resp = ScrollArea::vertical()
        .id_salt(("lib-storage-scroll", section))
        .vertical_scroll_offset(offset)
        .show(ui, |ui| {
            let max_w = ui.available_width().min(900.0);
            ui.set_max_width(max_w);
            let t = design::timed_appear(
                ui,
                egui::Id::unique(("fp45d8cd-storage-appear", section)),
                SETTINGS_APPEAR_SECS,
            );
            ui.scope(|ui| {
                if t < 1.0 {
                    ui.multiply_opacity(t);
                }
                if props.private_mode {
                    draw_private_banner(ui, pal);
                }
                match section {
                    0 => profiles_page(ui, props, form, pal, acts),
                    1 => privacy_page(ui, props, pal, acts),
                    2 => filters_page(ui, props, form, pal, acts),
                    3 => storage_page(ui, props, form, pal, acts),
                    4 => transfer_page(ui, props, form, pal, acts),
                    _ => backups_page(ui, props, form, pal, acts),
                }
            });
        });
    let snapped = resp.state.unclamped_offset().y.round();
    if (snapped - offset).abs() > f32::EPSILON {
        ui.data_mut(|d| d.insert_temp(offset_key, snapped));
    }
}

fn profiles_page(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    pal: &SettingsPalette,
    acts: &mut Vec<UiAction>,
) {
    let active_name = active_profile_name(props.profiles, props.active_profile_id);
    settings_panel_header(
        ui,
        "Local profiles",
        "Switch or manage separate local libraries and preferences. \
         Local profiles are separate from Google accounts.",
        pal,
    );

    settings_group(ui, "Profiles", pal, |ui| {
        let mut first = true;
        for p in props.profiles {
            let is_active = p.id == props.active_profile_id;
            draw_profile_row(ui, p, is_active, first, pal, form, acts);
            first = false;
        }
        if storage_action_row(
            ui,
            "create-profile",
            "Create a profile",
            "A separate local library and preferences.",
            "Create profile",
            Some(StorageGlyph::Plus),
            ButtonStyle::Primary,
            true,
            first,
            pal,
        ) {
            form.new_profile_name.clear();
            open_dialog(ui, form, StorageDialogKind::CreateProfile);
        }
    });

    let can_delete = profile_can_delete(props.active_profile_id, props.profiles);
    let delete_meta = if props.active_profile_id == 1 {
        "The default profile is protected."
    } else if props.profiles.len() <= 1 {
        "The last remaining profile is protected."
    } else {
        "Remove this profile and its associated local data."
    };

    settings_group(ui, "Manage active profile", pal, |ui| {
        if storage_action_row(
            ui,
            "rename-profile",
            &format!("Rename {active_name}"),
            "Change the local profile name.",
            "Rename",
            Some(StorageGlyph::Edit),
            ButtonStyle::Standard,
            !props.profiles.is_empty(),
            true,
            pal,
        ) {
            form.rename_profile_name = active_name.clone();
            open_dialog(
                ui,
                form,
                StorageDialogKind::RenameProfile {
                    id: props.active_profile_id,
                },
            );
        }
        if storage_action_row(
            ui,
            "delete-profile",
            "Delete active profile",
            delete_meta,
            "Delete profile",
            Some(StorageGlyph::Trash),
            ButtonStyle::Danger,
            can_delete,
            false,
            pal,
        ) {
            open_dialog(
                ui,
                form,
                StorageDialogKind::DeleteProfile {
                    id: props.active_profile_id,
                    name: active_name,
                },
            );
        }
    });
}

fn draw_profile_row(
    ui: &mut Ui,
    profile: &ProfileSummary,
    is_active: bool,
    first: bool,
    pal: &SettingsPalette,
    form: &mut LibraryFormState,
    acts: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width().max(160.0);
    let mark_sz = if avail_w < 560.0 {
        PROFILE_MARK_COMPACT_SIZE
    } else {
        PROFILE_MARK_SIZE
    };
    let right_w = if is_active { 78.0 } else { 88.0 };
    let text_gap = if avail_w < 560.0 { 8.0 } else { 13.0 };
    let text_w =
        (avail_w - SETTINGS_CARD_PAD * 2.0 - mark_sz - text_gap - right_w - 14.0).max(80.0);
    let meta = if profile.id == 1 {
        "Default local profile"
    } else {
        "Local profile"
    };
    let title_g = wrapped_galley(
        ui.painter(),
        &profile.name,
        SETTINGS_ROW_TITLE_SIZE,
        pal.text,
        text_w,
        false,
    );
    let meta_g = wrapped_galley(
        ui.painter(),
        meta,
        SETTINGS_SUPPORTING_SIZE,
        pal.muted,
        text_w,
        false,
    );
    let text_h = title_g.size().y + 3.0 + meta_g.size().y;
    let row_h = (text_h.max(mark_sz) + 26.0).max(SETTINGS_ROW_MIN_H);
    let (rect, _) = ui.allocate_exact_size(vec2(avail_w, row_h), Sense::hover());

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if is_active {
            p.rect_filled(
                rect,
                CornerRadius {
                    nw: if first { SETTINGS_CARD_RADIUS } else { 0 },
                    ne: if first { SETTINGS_CARD_RADIUS } else { 0 },
                    sw: 0,
                    se: 0,
                },
                pal.selected,
            );
            p.rect_filled(
                Rect::from_min_max(
                    Pos2::new(rect.left(), rect.top() + if first { 6.0 } else { 0.0 }),
                    Pos2::new(rect.left() + 3.0, rect.bottom()),
                ),
                CornerRadius::ZERO,
                pal.accent,
            );
        }
        draw_row_divider(p, rect, first, pal);
        let mark_rect = Rect::from_min_size(
            Pos2::new(
                rect.left() + SETTINGS_CARD_PAD,
                rect.center().y - mark_sz * 0.5,
            ),
            vec2(mark_sz, mark_sz),
        );
        p.rect_filled(
            mark_rect,
            CornerRadius::same(PROFILE_MARK_RADIUS),
            pal.control,
        );
        p.rect_stroke(
            mark_rect,
            CornerRadius::same(PROFILE_MARK_RADIUS),
            Stroke::new(1.0, if is_active { pal.accent } else { pal.border }),
            StrokeKind::Inside,
        );
        let initial = profile
            .name
            .trim()
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_owned());
        p.text(
            mark_rect.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(if mark_sz < 40.0 { 15.0 } else { 17.0 }),
            pal.text,
        );
        let text_x = mark_rect.right() + text_gap;
        let text_top = rect.center().y - text_h * 0.5;
        let title_h = title_g.size().y;
        p.galley(Pos2::new(text_x, text_top), title_g, pal.text);
        p.galley(
            Pos2::new(text_x, text_top + title_h + 3.0),
            meta_g,
            pal.muted,
        );
    }

    if is_active {
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let right_x = rect.right() - SETTINGS_CARD_PAD;
            let font = FontId::proportional(12.0);
            let lw = p
                .layout_no_wrap("Active".to_owned(), font.clone(), pal.text)
                .size()
                .x;
            p.text(
                Pos2::new(right_x, rect.center().y),
                Align2::RIGHT_CENTER,
                "Active",
                font,
                pal.text,
            );
            paint_glyph(
                p,
                StorageGlyph::Check,
                Pos2::new(right_x - lw - 13.0, rect.center().y),
                16.0,
                pal.accent,
            );
        }
    } else {
        let btn_rect = Rect::from_min_size(
            Pos2::new(
                rect.right() - SETTINGS_CARD_PAD - 80.0,
                rect.center().y - SETTINGS_BUTTON_H * 0.5,
            ),
            vec2(80.0, SETTINGS_BUTTON_H),
        );
        if draw_styled_button_at(
            ui,
            btn_rect,
            ui.make_persistent_id(("storage-switch-profile", profile.id)),
            "Switch",
            None,
            ButtonStyle::Standard,
            true,
            pal,
        ) {
            clear_dialog_confirms(form);
            acts.push(UiAction::SwitchProfile(profile.id));
        }
    }
}

fn privacy_page(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    pal: &SettingsPalette,
    acts: &mut Vec<UiAction>,
) {
    let active_name = active_profile_name(props.profiles, props.active_profile_id);
    settings_panel_header(
        ui,
        "Privacy and playback",
        "Control activity recording and playback preferences for this local profile.",
        pal,
    );
    draw_scope_label(ui, &active_name, pal);

    settings_group(ui, "Private session", pal, |ui| {
        if settings_toggle_row(
            ui,
            "Private Session",
            "Suppress watch history, search history, resume and disk caching. \
             Saved preferences are retained.",
            props.private_mode,
            true,
            true,
            pal,
        ) {
            acts.push(UiAction::TogglePrivateSession);
        }
    });

    settings_group(ui, "History and resume", pal, |ui| {
        if settings_toggle_row(
            ui,
            "Record local watch history",
            "Save watched videos to this local profile.",
            props.record_watch_history,
            true,
            true,
            pal,
        ) {
            acts.push(UiAction::SetRecordWatchHistory(!props.record_watch_history));
        }
        if settings_toggle_row(
            ui,
            "Record local search history",
            "Save recent search queries.",
            props.record_search_history,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetRecordSearchHistory(
                !props.record_search_history,
            ));
        }
        if settings_toggle_row(
            ui,
            "Auto-resume playback position",
            "Resume from the existing saved position (5s threshold).",
            props.auto_resume,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetAutoResume(!props.auto_resume));
        }
        let ret_items: Vec<SettingsSelectItem> = RETENTION_OPTIONS
            .iter()
            .map(|&(label, days)| SettingsSelectItem {
                label: label.to_owned(),
                selected: props.history_retention_days == days,
                enabled: true,
            })
            .collect();
        if let Some(i) = settings_select_row(
            ui,
            "Watch history retention",
            Some("How long to retain local watch history."),
            &ret_items,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetHistoryRetention(RETENTION_OPTIONS[i].1));
        }
        let lim_items: Vec<SettingsSelectItem> = SEARCH_LIMIT_OPTIONS
            .iter()
            .map(|&(label, lim)| SettingsSelectItem {
                label: label.to_owned(),
                selected: props.search_history_limit == lim,
                enabled: true,
            })
            .collect();
        if let Some(i) = settings_select_row(
            ui,
            "Search history limit",
            Some("Maximum retained search history entries."),
            &lim_items,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetSearchHistoryLimit(SEARCH_LIMIT_OPTIONS[i].1));
        }
    });

    settings_group(ui, "Playback preferences", pal, |ui| {
        if settings_toggle_row(
            ui,
            "Continue audio when minimized",
            "Continue audio playback when the application is minimized.",
            props.background_playback,
            true,
            true,
            pal,
        ) {
            acts.push(UiAction::SetBackgroundPlayback(!props.background_playback));
        }
        if settings_toggle_row(
            ui,
            "Persist playback queue",
            "Save the queue for this local profile.",
            props.persist_queue,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetPersistQueue(!props.persist_queue));
        }
        let ap_items: Vec<SettingsSelectItem> = AUTOPLAY_OPTIONS
            .iter()
            .map(|&pol| SettingsSelectItem {
                label: pol.label().to_owned(),
                selected: props.autoplay_policy == pol,
                enabled: true,
            })
            .collect();
        if let Some(i) = settings_select_row(
            ui,
            "Autoplay",
            Some("Choose the next-video behavior at completion."),
            &ap_items,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetAutoplayPolicy(AUTOPLAY_OPTIONS[i]));
        }
    });

    settings_group(ui, "Optional external services", pal, |ui| {
        if settings_toggle_row(
            ui,
            "Return YouTube Dislike",
            "Opt-in external API for dislike information.",
            props.ryd_enabled,
            true,
            true,
            pal,
        ) {
            acts.push(UiAction::SetRydEnabled(!props.ryd_enabled));
        }
        if settings_toggle_row(
            ui,
            "DeArrow clean titles",
            "Opt-in external API for alternative titles.",
            props.dearrow_enabled,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetDeArrowEnabled(!props.dearrow_enabled));
        }
    });
}

fn filters_page(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    pal: &SettingsPalette,
    acts: &mut Vec<UiAction>,
) {
    let active_name = active_profile_name(props.profiles, props.active_profile_id);
    let fb_id = storage_feedback_id();
    let mut fb = ui
        .data(|d| d.get_temp::<StorageFormFeedback>(fb_id))
        .unwrap_or_default();

    settings_panel_header(
        ui,
        "Content filters",
        "Customize which videos appear in local filtering.",
        pal,
    );
    draw_scope_label(ui, &active_name, pal);

    settings_group(ui, "Visibility", pal, |ui| {
        if settings_toggle_row(
            ui,
            "Hide Shorts",
            "Hide detected Shorts from filtered results.",
            props.hide_shorts,
            true,
            true,
            pal,
        ) {
            acts.push(UiAction::SetHideShorts(!props.hide_shorts));
        }
        if settings_toggle_row(
            ui,
            "Hide watched videos",
            "Hide videos marked as watched by this local profile.",
            props.hide_watched,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetHideWatched(!props.hide_watched));
        }
        if settings_toggle_row(
            ui,
            "Hide upcoming / premieres",
            "Hide detected upcoming videos and premieres.",
            props.hide_upcoming,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetHideUpcoming(!props.hide_upcoming));
        }
    });

    super::region_settings::draw_content_region_group(
        ui,
        props.global_cfg.content_region.as_deref(),
        pal,
        acts,
    );

    settings_group(ui, "Blocked keywords", pal, |ui| {
        let can_add = props.blocked_keywords.len() < MAX_BLOCKED_KEYWORDS;
        let submit = draw_form_line(
            ui,
            &mut form.blocked_kw_input,
            "storage-kw-input",
            "Block keyword in titles…",
            "Add keyword",
            StorageGlyph::Plus,
            ButtonStyle::Standard,
            can_add,
            pal,
        );
        if submit {
            match validate_keyword(&form.blocked_kw_input, props.blocked_keywords) {
                Ok(clean) => {
                    fb.keyword_error.clear();
                    form.blocked_kw_input.clear();
                    acts.push(UiAction::AddBlockedKeyword(clean));
                }
                Err(msg) => fb.keyword_error = msg.to_owned(),
            }
        }
        if !fb.keyword_error.is_empty() {
            draw_form_note(ui, &fb.keyword_error, ui.visuals().error_fg_color);
        }
        draw_filter_chips(
            ui,
            props.blocked_keywords,
            "No blocked keywords.",
            "storage-kw-chip",
            pal,
            |kw| acts.push(UiAction::RemoveBlockedKeyword(kw.to_owned())),
        );
    });

    settings_group(ui, "Blocked channels", pal, |ui| {
        let can_add = props.blocked_channels.len() < MAX_BLOCKED_CHANNELS;
        let submit = draw_form_line(
            ui,
            &mut form.blocked_ch_input,
            "storage-ch-input",
            "Block channel name or ID…",
            "Block channel",
            StorageGlyph::Plus,
            ButtonStyle::Standard,
            can_add,
            pal,
        );
        if submit {
            match validate_channel(&form.blocked_ch_input, props.blocked_channels) {
                Ok(clean) => {
                    fb.channel_error.clear();
                    form.blocked_ch_input.clear();
                    acts.push(UiAction::BlockChannel(clean));
                }
                Err(msg) => fb.channel_error = msg.to_owned(),
            }
        }
        if !fb.channel_error.is_empty() {
            draw_form_note(ui, &fb.channel_error, ui.visuals().error_fg_color);
        }
        draw_filter_chips(
            ui,
            props.blocked_channels,
            "No blocked channels.",
            "storage-ch-chip",
            pal,
            |ch| acts.push(UiAction::UnblockChannel(ch.to_owned())),
        );
    });

    ui.data_mut(|d| d.insert_temp(fb_id, fb));
}

#[allow(clippy::too_many_arguments)]
fn draw_form_line(
    ui: &mut Ui,
    value: &mut String,
    input_id: &str,
    hint: &str,
    button_label: &str,
    glyph: StorageGlyph,
    style: ButtonStyle,
    enabled: bool,
    pal: &SettingsPalette,
) -> bool {
    let avail_w = ui.available_width().max(160.0);
    let inner_w = (avail_w - SETTINGS_CARD_PAD * 2.0).max(120.0);
    let btn_w = styled_button_width(ui, button_label, Some(glyph), 110.0).min(inner_w);
    let stack = avail_w < 560.0;
    let mut submitted = false;
    egui::Frame::NONE
        .inner_margin(Margin {
            left: SETTINGS_CARD_PAD as i8,
            right: SETTINGS_CARD_PAD as i8,
            top: 13,
            bottom: 13,
        })
        .show(ui, |ui| {
            if stack {
                let edit = draw_text_field(ui, value, input_id, hint, inner_w, pal);
                if enabled && edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submitted = true;
                }
                ui.add_space(8.0);
                if draw_styled_button(
                    ui,
                    ui.make_persistent_id(("storage-form-btn", input_id)),
                    button_label,
                    Some(glyph),
                    style,
                    enabled,
                    pal,
                ) {
                    submitted = true;
                }
            } else {
                let field_w = (inner_w - btn_w - 8.0).max(100.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let edit = draw_text_field(ui, value, input_id, hint, field_w, pal);
                    if enabled && edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submitted = true;
                    }
                    let (btn_rect, _) =
                        ui.allocate_exact_size(vec2(btn_w, SETTINGS_BUTTON_H), Sense::hover());
                    if draw_styled_button_at(
                        ui,
                        btn_rect,
                        ui.make_persistent_id(("storage-form-btn", input_id)),
                        button_label,
                        Some(glyph),
                        style,
                        enabled,
                        pal,
                    ) {
                        submitted = true;
                    }
                });
            }
        });
    submitted
}

fn draw_form_note(ui: &mut Ui, text: &str, color: Color32) {
    let avail_w = ui.available_width().max(120.0);
    let galley = wrapped_galley(
        ui.painter(),
        text,
        SETTINGS_SUPPORTING_SIZE,
        color,
        avail_w - SETTINGS_CARD_PAD * 2.0,
        false,
    );
    let h = galley.size().y + 13.0;
    let (rect, _) = ui.allocate_exact_size(vec2(avail_w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().galley(
            Pos2::new(rect.left() + SETTINGS_CARD_PAD, rect.top()),
            galley,
            color,
        );
    }
}

fn draw_filter_chips(
    ui: &mut Ui,
    items: &[String],
    empty_text: &str,
    id_prefix: &str,
    pal: &SettingsPalette,
    mut on_remove: impl FnMut(&str),
) {
    let avail_w = ui.available_width().max(120.0);
    let (line_rect, _) = ui.allocate_exact_size(vec2(avail_w, 1.0), Sense::hover());
    if ui.is_rect_visible(line_rect) {
        ui.painter().line_segment(
            [
                Pos2::new(line_rect.left(), line_rect.top()),
                Pos2::new(line_rect.right(), line_rect.top()),
            ],
            Stroke::new(1.0, pal.border),
        );
    }
    if items.is_empty() {
        let galley = wrapped_galley(
            ui.painter(),
            empty_text,
            SETTINGS_SUPPORTING_SIZE,
            pal.muted,
            avail_w - SETTINGS_CARD_PAD * 2.0,
            false,
        );
        let (rect, _) =
            ui.allocate_exact_size(vec2(avail_w, galley.size().y + 26.0), Sense::hover());
        if ui.is_rect_visible(rect) {
            ui.painter().galley(
                Pos2::new(rect.left() + SETTINGS_CARD_PAD, rect.top() + 13.0),
                galley,
                pal.muted,
            );
        }
        return;
    }

    egui::Frame::NONE
        .inner_margin(Margin {
            left: SETTINGS_CARD_PAD as i8,
            right: SETTINGS_CARD_PAD as i8,
            top: 12,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(7.0, 7.0);
                let max_chip_w = (avail_w - SETTINGS_CARD_PAD * 2.0).max(80.0);
                for item in items {
                    let galley = wrapped_galley(
                        ui.painter(),
                        item,
                        13.0,
                        pal.text,
                        (max_chip_w - 40.0).max(40.0),
                        false,
                    );
                    let chip_w = (galley.size().x + 40.0).min(max_chip_w);
                    let chip_h = (galley.size().y + 10.0).max(32.0);
                    let (chip_rect, _) =
                        ui.allocate_exact_size(vec2(chip_w, chip_h), Sense::hover());
                    let x_rect = Rect::from_center_size(
                        Pos2::new(chip_rect.right() - 15.0, chip_rect.center().y),
                        vec2(24.0, 24.0),
                    );
                    let x_resp = ui.interact(
                        x_rect,
                        ui.make_persistent_id((id_prefix, item)),
                        Sense::click(),
                    );
                    x_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("Remove {item}"),
                        )
                    });
                    if ui.is_rect_visible(chip_rect) {
                        let p = ui.painter();
                        p.rect_filled(chip_rect, CornerRadius::same(8), pal.control);
                        p.rect_stroke(
                            chip_rect,
                            CornerRadius::same(8),
                            Stroke::new(1.0, pal.border),
                            StrokeKind::Inside,
                        );
                        let gh = galley.size().y;
                        p.galley(
                            Pos2::new(chip_rect.left() + 9.0, chip_rect.center().y - gh * 0.5),
                            galley,
                            pal.text,
                        );
                        if x_resp.hovered() || x_resp.has_focus() {
                            p.rect_filled(x_rect, CornerRadius::same(6), pal.hover);
                        }
                        super::icons::Icon::Close.paint_at(
                            p,
                            x_rect.center(),
                            if x_resp.hovered() {
                                pal.text
                            } else {
                                pal.muted
                            },
                        );
                    }
                    if x_resp.hovered() {
                        x_resp
                            .clone()
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                    if x_resp.clicked() {
                        on_remove(item);
                    }
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_stat_card(
    ui: &mut Ui,
    rect: Rect,
    title: &str,
    value: &str,
    caption: &str,
    value_size: f32,
    filled: bool,
    pal: &SettingsPalette,
) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    if filled {
        p.rect_filled(rect, CornerRadius::same(9), pal.control);
    }
    p.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
    let inner_w = (rect.width() - 24.0).max(40.0);
    let title_g = wrapped_galley(p, title, 12.5, pal.muted, inner_w, false);
    let value_g = wrapped_galley(p, value, value_size, pal.text, inner_w, false);
    let cap_g = wrapped_galley(p, caption, 11.5, pal.muted, inner_w, false);
    let mut y = rect.top() + 12.0;
    let th = title_g.size().y;
    p.galley(Pos2::new(rect.left() + 12.0, y), title_g, pal.muted);
    y += th + 5.0;
    let vh = value_g.size().y;
    p.galley(Pos2::new(rect.left() + 12.0, y), value_g, pal.text);
    y += vh + 5.0;
    p.galley(Pos2::new(rect.left() + 12.0, y), cap_g, pal.muted);
}

fn draw_stats_row(
    ui: &mut Ui,
    cards: &[(&str, String, String); 3],
    value_size: f32,
    filled: bool,
    top_pad: f32,
    bottom_pad: f32,
    pal: &SettingsPalette,
) {
    let avail_w = ui.available_width().max(160.0);
    let pad = if avail_w < 560.0 { 12.0 } else { 16.0 };
    let inner_w = (avail_w - pad * 2.0).max(100.0);
    let gap = if avail_w < 560.0 { 7.0 } else { 11.0 };
    let single_col = avail_w < 560.0;
    let card_h = if value_size > 20.0 { 92.0 } else { 84.0 };
    let total_h = if single_col {
        top_pad + card_h * 3.0 + gap * 2.0 + bottom_pad
    } else {
        top_pad + card_h + bottom_pad
    };
    let (rect, _) = ui.allocate_exact_size(vec2(avail_w, total_h), Sense::hover());
    if single_col {
        for (i, (title, value, caption)) in cards.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(
                    rect.left() + pad,
                    rect.top() + top_pad + i as f32 * (card_h + gap),
                ),
                vec2(inner_w, card_h),
            );
            draw_stat_card(ui, r, title, value, caption, value_size, filled, pal);
        }
    } else {
        let card_w = (inner_w - gap * 2.0) / 3.0;
        for (i, (title, value, caption)) in cards.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(
                    rect.left() + pad + i as f32 * (card_w + gap),
                    rect.top() + top_pad,
                ),
                vec2(card_w, card_h),
            );
            draw_stat_card(ui, r, title, value, caption, value_size, filled, pal);
        }
    }
}

fn storage_page(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    pal: &SettingsPalette,
    acts: &mut Vec<UiAction>,
) {
    let active_name = active_profile_name(props.profiles, props.active_profile_id);
    let st = props.stats;
    let mib = 1024.0 * 1024.0;
    let (mh, mm, dh, dm) = props.thumb_hit_stats;

    settings_panel_header(
        ui,
        "Storage and cache",
        "Manage local library storage, disposable caches and activity.",
        pal,
    );

    settings_group(ui, "Storage usage", pal, |ui| {
        let primary = [
            (
                "Library database",
                format!("{:.2} MiB", st.library_db_bytes as f64 / mib),
                "User library (all profiles)".to_owned(),
            ),
            (
                "Cache database",
                format!("{:.2} MiB", st.cache_db_bytes as f64 / mib),
                format!("{} metadata entries", st.meta_entry_count),
            ),
            (
                "Thumbnail disk cache",
                format!("{:.2} MiB", st.thumb_disk_bytes as f64 / mib),
                format!("{} thumbnails", st.thumb_disk_count),
            ),
        ];
        let secondary = [
            (
                "Watch history",
                st.history_count.to_string(),
                "Active profile".to_owned(),
            ),
            (
                "Local subscriptions",
                st.subscription_count.to_string(),
                "Active profile".to_owned(),
            ),
            (
                "Local playlists",
                st.playlist_count.to_string(),
                "Active profile".to_owned(),
            ),
        ];
        draw_stats_row(ui, &primary, 21.0, true, 16.0, 12.0, pal);
        draw_stats_row(ui, &secondary, 17.0, false, 0.0, 16.0, pal);
        settings_value_row(
            ui,
            "Thumbnail cache hit statistics",
            "Memory hits / misses · Disk hits / misses",
            &format!("{mh} / {mm} · {dh} / {dm}"),
            false,
            pal,
        );
        if storage_action_row(
            ui,
            "refresh-stats",
            "Refresh storage statistics",
            "Re-read measured storage usage.",
            "Refresh statistics",
            Some(StorageGlyph::Refresh),
            ButtonStyle::Standard,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::RefreshStorageStats);
        }
    });

    settings_group(ui, "Cache preferences", pal, |ui| {
        let budget_items: Vec<SettingsSelectItem> = THUMB_BUDGET_OPTIONS
            .iter()
            .map(|&mb| SettingsSelectItem {
                label: format!("{mb} MiB"),
                selected: props.global_cfg.disk_thumb_budget_mb == mb,
                enabled: true,
            })
            .collect();
        if let Some(i) = settings_select_row(
            ui,
            "Thumbnail disk budget",
            Some("Maximum target size for the disk thumbnail cache."),
            &budget_items,
            true,
            true,
            pal,
        ) {
            acts.push(UiAction::SetDiskThumbBudgetMb(THUMB_BUDGET_OPTIONS[i]));
        }
        if settings_toggle_row(
            ui,
            "Metadata cache",
            "Enable the existing metadata cache.",
            props.global_cfg.meta_cache_enabled,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetMetaCacheEnabled(
                !props.global_cfg.meta_cache_enabled,
            ));
        }
        if settings_toggle_row(
            ui,
            "Offline cache fallback",
            "Use cached data when online requests fail.",
            props.global_cfg.auto_offline_fallback,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetAutoOfflineFallback(
                !props.global_cfg.auto_offline_fallback,
            ));
        }
    });

    settings_group(ui, "Cleanup", pal, |ui| {
        if storage_action_row(
            ui,
            "clear-caches",
            "Clear disposable caches",
            "Remove cached thumbnails and metadata. Keep your library intact.",
            "Clear caches",
            Some(StorageGlyph::Trash),
            ButtonStyle::Standard,
            true,
            true,
            pal,
        ) {
            open_dialog(ui, form, StorageDialogKind::ClearCaches);
        }
        if storage_action_row(
            ui,
            "clear-activity",
            "Clear profile activity",
            &format!(
                "Delete {active_name}’s history, playback resume, searches and saved queue. \
                 Keep subscriptions and playlists."
            ),
            "Clear activity",
            Some(StorageGlyph::Trash),
            ButtonStyle::Danger,
            true,
            false,
            pal,
        ) {
            open_dialog(
                ui,
                form,
                StorageDialogKind::ClearActivity {
                    profile_name: active_name,
                },
            );
        }
    });
}

fn draw_exports_dir_row(ui: &mut Ui, dir_text: &str, pal: &SettingsPalette) {
    let avail_w = ui.available_width().max(160.0);
    let stack = avail_w < 560.0;
    let value_max_w = if stack {
        avail_w - SETTINGS_CARD_PAD * 2.0
    } else {
        (avail_w * 0.48).max(160.0)
    };
    let title_max_w = if stack {
        avail_w - SETTINGS_CARD_PAD * 2.0
    } else {
        (avail_w - SETTINGS_CARD_PAD * 2.0 - value_max_w - 18.0).max(100.0)
    };
    let p = ui.painter();
    let title_g = wrapped_galley(
        p,
        "Exports directory",
        SETTINGS_ROW_TITLE_SIZE,
        pal.text,
        title_max_w,
        false,
    );
    let meta_g = wrapped_galley(
        p,
        "Actual destination supplied by the application.",
        SETTINGS_SUPPORTING_SIZE,
        pal.muted,
        title_max_w,
        false,
    );
    let path_g = wrapped_galley(p, dir_text, 12.5, pal.muted, value_max_w, true);
    let left_h = title_g.size().y + 4.0 + meta_g.size().y;
    let right_h = path_g.size().y;
    let row_h = if stack {
        13.0 + left_h + 8.0 + right_h + 13.0
    } else {
        (left_h.max(right_h) + 26.0).max(SETTINGS_ROW_MIN_H)
    };
    let (rect, _) = ui.allocate_exact_size(vec2(avail_w, row_h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        draw_row_divider(p, rect, false, pal);
        let text_x = rect.left() + SETTINGS_CARD_PAD;
        let text_top = if stack {
            rect.top() + 13.0
        } else {
            rect.center().y - left_h * 0.5
        };
        let th = title_g.size().y;
        p.galley(Pos2::new(text_x, text_top), title_g, pal.text);
        p.galley(Pos2::new(text_x, text_top + th + 4.0), meta_g, pal.muted);
        let px = if stack {
            text_x
        } else {
            rect.right() - SETTINGS_CARD_PAD - path_g.size().x
        };
        let py = if stack {
            text_top + left_h + 8.0
        } else {
            rect.center().y - right_h * 0.5
        };
        p.galley(Pos2::new(px, py), path_g, pal.muted);
    }
}

fn transfer_page(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    pal: &SettingsPalette,
    acts: &mut Vec<UiAction>,
) {
    let active_name = active_profile_name(props.profiles, props.active_profile_id);
    let fb_id = storage_feedback_id();
    let mut fb = ui
        .data(|d| d.get_temp::<StorageFormFeedback>(fb_id))
        .unwrap_or_default();

    settings_panel_header(
        ui,
        "Import and export",
        "Move supported local library data into or out of yt-rs.",
        pal,
    );
    draw_scope_label(ui, &active_name, pal);

    settings_group(ui, "Export", pal, |ui| {
        if storage_action_row(
            ui,
            "export-json",
            "Export library JSON",
            "Export this local profile’s supported library data.",
            "Export JSON",
            Some(StorageGlyph::Download),
            ButtonStyle::Standard,
            true,
            true,
            pal,
        ) {
            acts.push(UiAction::ExportLibraryJson);
        }
        if storage_action_row(
            ui,
            "export-csv",
            "Export subscriptions CSV",
            "Export local subscriptions for this profile.",
            "Export CSV",
            Some(StorageGlyph::Download),
            ButtonStyle::Standard,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::ExportSubscriptionsCsv);
        }
        let dir_text = props
            .exports_dir
            .map(|d| d.display().to_string())
            .unwrap_or_else(|| "Unavailable".to_owned());
        draw_exports_dir_row(ui, &dir_text, pal);
    });

    settings_group(ui, "Import", pal, |ui| {
        let submit = draw_form_line(
            ui,
            &mut form.import_path_input,
            "storage-import-path",
            "Path to JSON or CSV file…",
            "Import file",
            StorageGlyph::File,
            ButtonStyle::Primary,
            true,
            pal,
        );
        if submit {
            let trimmed = form.import_path_input.trim();
            if trimmed.is_empty() {
                fb.import_error = "Enter an import file path.".to_owned();
            } else {
                fb.import_error.clear();
                acts.push(UiAction::ImportLibraryFile(trimmed.to_owned()));
            }
        }
        if !fb.import_error.is_empty() {
            draw_form_note(ui, &fb.import_error, ui.visuals().error_fg_color);
        }
        draw_form_note(
            ui,
            "Use a supported yt-rs, ytm-rs, FreeTube or Google Takeout file. \
             Import applies to the active local profile.",
            pal.muted,
        );
    });

    ui.data_mut(|d| d.insert_temp(fb_id, fb));
}

fn backups_page(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    pal: &SettingsPalette,
    acts: &mut Vec<UiAction>,
) {
    settings_panel_header(
        ui,
        "Backups and recovery",
        "Manage SQLite library backups and restore your local data.",
        pal,
    );
    settings_notice(
        ui,
        "Backup files (.ytdb) contain private watch history and other library data. \
         Store them securely.",
        pal,
    );

    settings_group(ui, "Backup preferences", pal, |ui| {
        if storage_action_row(
            ui,
            "create-backup",
            "Create backup now",
            "Create a new backup using the native library backup operation.",
            "Create backup",
            Some(StorageGlyph::Plus),
            ButtonStyle::Primary,
            true,
            true,
            pal,
        ) {
            acts.push(UiAction::CreateBackupNow);
        }
        let ret_items: Vec<SettingsSelectItem> = BACKUP_RETENTION_OPTIONS
            .iter()
            .map(|&r| SettingsSelectItem {
                label: format!("{r} backups"),
                selected: props.global_cfg.backup_retention == r,
                enabled: true,
            })
            .collect();
        if let Some(i) = settings_select_row(
            ui,
            "Backup retention",
            Some("Number of backups retained by the existing backup policy."),
            &ret_items,
            true,
            false,
            pal,
        ) {
            acts.push(UiAction::SetBackupRetention(BACKUP_RETENTION_OPTIONS[i]));
        }
    });

    settings_group(ui, "Available backups", pal, |ui| {
        if props.backups.is_empty() {
            let avail_w = ui.available_width().max(120.0);
            let galley = wrapped_galley(
                ui.painter(),
                "No backups available.",
                SETTINGS_SUPPORTING_SIZE,
                pal.muted,
                avail_w - SETTINGS_CARD_PAD * 2.0,
                false,
            );
            let (rect, _) =
                ui.allocate_exact_size(vec2(avail_w, galley.size().y + 26.0), Sense::hover());
            if ui.is_rect_visible(rect) {
                ui.painter().galley(
                    Pos2::new(rect.left() + SETTINGS_CARD_PAD, rect.top() + 13.0),
                    galley,
                    pal.muted,
                );
            }
            return;
        }
        for (i, b) in props.backups.iter().enumerate() {
            draw_backup_row(ui, b, i == 0, pal, form);
        }
    });
}

fn draw_backup_row(
    ui: &mut Ui,
    b: &BackupSummary,
    first: bool,
    pal: &SettingsPalette,
    form: &mut LibraryFormState,
) {
    let avail_w = ui.available_width().max(160.0);
    let stack = avail_w < 560.0;
    let restore_w = styled_button_width(ui, "Restore", None, 78.0);
    let delete_w = styled_button_width(ui, "Delete", Some(StorageGlyph::Trash), 86.0);
    let controls_w = restore_w + 7.0 + delete_w;
    let mark_sz = 34.0;
    let text_w = if stack {
        (avail_w - SETTINGS_CARD_PAD * 2.0 - mark_sz - 11.0).max(80.0)
    } else {
        (avail_w - SETTINGS_CARD_PAD * 2.0 - mark_sz - 11.0 - controls_w - 14.0).max(80.0)
    };
    let kind = if b.auto_created { "Auto" } else { "Manual" };
    let meta = format!(
        "{:.1} KiB · schema v{} · {kind}",
        b.bytes as f64 / 1024.0,
        b.schema_version
    );
    let name_g = wrapped_galley(ui.painter(), &b.file_name, 13.0, pal.text, text_w, false);
    let meta_g = wrapped_galley(
        ui.painter(),
        &meta,
        SETTINGS_SUPPORTING_SIZE,
        pal.muted,
        text_w,
        false,
    );
    let text_h = name_g.size().y + 4.0 + meta_g.size().y;
    let top_block_h = text_h.max(mark_sz);
    let row_h = if stack {
        13.0 + top_block_h + 10.0 + 34.0 + 13.0
    } else {
        (top_block_h + 26.0).max(SETTINGS_ROW_MIN_H)
    };
    let (rect, _) = ui.allocate_exact_size(vec2(avail_w, row_h), Sense::hover());

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        draw_row_divider(p, rect, first, pal);
        let top_y = if stack {
            rect.top() + 13.0
        } else {
            rect.center().y - top_block_h * 0.5
        };
        let mark_rect = Rect::from_min_size(
            Pos2::new(
                rect.left() + SETTINGS_CARD_PAD,
                top_y + (top_block_h - mark_sz) * 0.5,
            ),
            vec2(mark_sz, mark_sz),
        );
        p.rect_filled(mark_rect, CornerRadius::same(8), pal.control);
        paint_glyph(
            p,
            StorageGlyph::Archive,
            mark_rect.center(),
            17.0,
            pal.muted,
        );
        let text_x = mark_rect.right() + 11.0;
        let text_top = top_y + (top_block_h - text_h) * 0.5;
        let nh = name_g.size().y;
        p.galley(Pos2::new(text_x, text_top), name_g, pal.text);
        p.galley(Pos2::new(text_x, text_top + nh + 4.0), meta_g, pal.muted);
    }

    let btn_h = 34.0;
    let (restore_rect, delete_rect) = if stack {
        let by = rect.top() + 13.0 + top_block_h + 10.0;
        let bx = rect.left() + SETTINGS_CARD_PAD;
        (
            Rect::from_min_size(Pos2::new(bx, by), vec2(restore_w, btn_h)),
            Rect::from_min_size(Pos2::new(bx + restore_w + 7.0, by), vec2(delete_w, btn_h)),
        )
    } else {
        let by = rect.center().y - btn_h * 0.5;
        let rx = rect.right() - SETTINGS_CARD_PAD - controls_w;
        (
            Rect::from_min_size(Pos2::new(rx, by), vec2(restore_w, btn_h)),
            Rect::from_min_size(Pos2::new(rx + restore_w + 7.0, by), vec2(delete_w, btn_h)),
        )
    };

    if draw_styled_button_at(
        ui,
        restore_rect,
        ui.make_persistent_id(("storage-restore-backup", &b.file_name)),
        "Restore",
        None,
        ButtonStyle::Standard,
        true,
        pal,
    ) {
        open_dialog(
            ui,
            form,
            StorageDialogKind::RestoreBackup {
                path: b.path.clone(),
                file_name: b.file_name.clone(),
            },
        );
    }
    if draw_styled_button_at(
        ui,
        delete_rect,
        ui.make_persistent_id(("storage-delete-backup", &b.file_name)),
        "Delete",
        Some(StorageGlyph::Trash),
        ButtonStyle::Danger,
        true,
        pal,
    ) {
        open_dialog(
            ui,
            form,
            StorageDialogKind::DeleteBackup {
                file_name: b.file_name.clone(),
            },
        );
    }
}

fn draw_active_dialog(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    pal: &SettingsPalette,
    acts: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    let Some(mut dlg) = ctx
        .data(|d| d.get_temp::<Option<StorageDialogState>>(storage_dialog_id()))
        .flatten()
    else {
        return;
    };

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        clear_dialog_confirms(form);
        ctx.data_mut(|d| d.insert_temp(storage_dialog_id(), None::<StorageDialogState>));
        return;
    }

    let now = ctx.input(|i| i.time);
    let enter_t = popup_enter_progress(&ctx, dlg.opened_at, now);
    let screen = ctx.content_rect();
    let card_w = DIALOG_MAX_W.min((screen.width() - 30.0).max(200.0));

    let (title, body, confirm_label, destructive, is_input) = match &dlg.kind {
        StorageDialogKind::CreateProfile => (
            "Create profile".to_owned(),
            "Create a new local profile with its own library and preferences.".to_owned(),
            "Create profile",
            false,
            true,
        ),
        StorageDialogKind::RenameProfile { .. } => (
            "Rename profile".to_owned(),
            "Change the name of the active local profile.".to_owned(),
            "Rename",
            false,
            true,
        ),
        StorageDialogKind::DeleteProfile { name, .. } => (
            format!("Delete {name}?"),
            "This deletes the local profile and its associated data. \
             It does not delete your Google account."
                .to_owned(),
            "Delete profile",
            true,
            false,
        ),
        StorageDialogKind::ClearCaches => (
            "Clear disposable caches?".to_owned(),
            "Remove thumbnail and metadata caches. Your history, subscriptions and playlists \
             remain intact. Cached content may need to be fetched again."
                .to_owned(),
            "Clear caches",
            true,
            false,
        ),
        StorageDialogKind::ClearActivity { profile_name } => (
            format!("Clear {profile_name}’s activity?"),
            "Permanently clear this local profile’s watch history, playback resume positions, \
             search history and saved queue. Subscriptions and playlists remain intact."
                .to_owned(),
            "Clear activity",
            true,
            false,
        ),
        StorageDialogKind::RestoreBackup { file_name, .. } => (
            "Restore backup?".to_owned(),
            format!(
                "Restore {file_name} and replace ALL local profiles and their library data \
                 with the backup contents. This is not limited to the active profile."
            ),
            "Replace all profiles",
            true,
            false,
        ),
        StorageDialogKind::DeleteBackup { file_name } => (
            "Delete backup?".to_owned(),
            format!(
                "Remove {file_name} from available backups. Your current library is not deleted."
            ),
            "Delete backup",
            true,
            false,
        ),
    };

    let mut close = false;
    let mut confirm = false;

    let backdrop_alpha = (DIALOG_BACKDROP_ALPHA as f32 * enter_t).round() as u8;
    let _ = egui::Area::new(egui::Id::unique("fp45d8cd-storage-dialog-backdrop"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(&ctx, |ui| {
            let (bg_rect, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                bg_rect,
                CornerRadius::ZERO,
                Color32::from_black_alpha(backdrop_alpha),
            );
            if bg_resp.clicked() {
                close = true;
            }
        });

    let _ = egui::Area::new(egui::Id::unique("fp45d8cd-storage-dialog-area"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, -(1.0 - enter_t) * 6.0))
        .show(&ctx, |ui| {
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            egui::Frame::NONE
                .fill(pal.surface)
                .stroke(Stroke::new(1.0, pal.border))
                .corner_radius(CornerRadius::same(DIALOG_RADIUS))
                .shadow(Shadow {
                    offset: [0, 20],
                    blur: 70,
                    spread: 0,
                    color: Color32::from_black_alpha((136.0 * enter_t).round() as u8),
                })
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    ui.set_width(card_w - 40.0);
                    ui.label(RichText::new(&title).size(18.0).strong().color(pal.text));
                    ui.add_space(9.0);
                    let body_g =
                        wrapped_galley(ui.painter(), &body, 13.0, pal.muted, card_w - 40.0, false);
                    let (b_rect, _) = ui
                        .allocate_exact_size(vec2(card_w - 40.0, body_g.size().y), Sense::hover());
                    ui.painter().galley(b_rect.min, body_g, pal.muted);

                    if is_input {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("Profile name")
                                .size(13.0)
                                .strong()
                                .color(pal.text),
                        );
                        ui.add_space(5.0);
                        let buf = match dlg.kind {
                            StorageDialogKind::CreateProfile => &mut form.new_profile_name,
                            _ => &mut form.rename_profile_name,
                        };
                        let edit = draw_text_field(
                            ui,
                            buf,
                            "storage-dialog-input",
                            "Profile name",
                            card_w - 40.0,
                            pal,
                        );
                        if dlg.focus_input {
                            edit.request_focus();
                            dlg.focus_input = false;
                        }
                        if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            confirm = true;
                        }
                        ui.add_space(6.0);
                        let err_h = 17.0;
                        let (e_rect, _) =
                            ui.allocate_exact_size(vec2(card_w - 40.0, err_h), Sense::hover());
                        if !dlg.error.is_empty() {
                            ui.painter().text(
                                e_rect.left_center(),
                                Align2::LEFT_CENTER,
                                &dlg.error,
                                FontId::proportional(12.0),
                                ui.visuals().error_fg_color,
                            );
                        }
                    }

                    ui.add_space(18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if draw_styled_button(
                            ui,
                            ui.make_persistent_id("storage-dialog-confirm"),
                            confirm_label,
                            None,
                            if destructive {
                                ButtonStyle::Danger
                            } else {
                                ButtonStyle::Primary
                            },
                            true,
                            pal,
                        ) {
                            confirm = true;
                        }
                        if draw_styled_button(
                            ui,
                            ui.make_persistent_id("storage-dialog-cancel"),
                            "Cancel",
                            None,
                            ButtonStyle::Standard,
                            true,
                            pal,
                        ) {
                            close = true;
                        }
                    });
                });
        });

    if confirm {
        match &dlg.kind {
            StorageDialogKind::CreateProfile => {
                match validate_profile_name(&form.new_profile_name) {
                    Ok(name) => {
                        form.new_profile_name.clear();
                        acts.push(UiAction::CreateProfile(name));
                        close = true;
                    }
                    Err(msg) => dlg.error = msg.to_owned(),
                }
            }
            StorageDialogKind::RenameProfile { id } => {
                match validate_profile_name(&form.rename_profile_name) {
                    Ok(name) => {
                        form.rename_profile_name.clear();
                        acts.push(UiAction::RenameProfile { id: *id, name });
                        close = true;
                    }
                    Err(msg) => dlg.error = msg.to_owned(),
                }
            }
            StorageDialogKind::DeleteProfile { id, .. } => {
                if *id != 1 && props.profiles.len() > 1 {
                    acts.push(UiAction::DeleteProfile(*id));
                }
                close = true;
            }
            StorageDialogKind::ClearCaches => {
                acts.push(UiAction::ClearCachesOnly);
                close = true;
            }
            StorageDialogKind::ClearActivity { .. } => {
                acts.push(UiAction::ClearProfileActivityData);
                close = true;
            }
            StorageDialogKind::RestoreBackup { path, .. } => {
                acts.push(UiAction::RestoreBackupFile(path.clone()));
                close = true;
            }
            StorageDialogKind::DeleteBackup { file_name } => {
                acts.push(UiAction::DeleteBackupFile(file_name.clone()));
                close = true;
            }
        }
    }

    if close {
        clear_dialog_confirms(form);
        ctx.data_mut(|d| d.insert_temp(storage_dialog_id(), None::<StorageDialogState>));
    } else {
        ctx.data_mut(|d| d.insert_temp(storage_dialog_id(), Some(dlg)));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

    use super::*;
    use crate::platform::PortableStatus;
    use crate::platform::events::PlatformCapabilities;
    use crate::storage::{GlobalConfig, StorageStats};
    use crate::thumbs::ThumbCache;
    use crate::ui::components::CardViewCtx;
    use crate::ui::helpers::LibrarySection;

    fn sample_profiles() -> Vec<ProfileSummary> {
        vec![
            ProfileSummary {
                id: 1,
                name: "Default".into(),
                created_at: 1,
            },
            ProfileSummary {
                id: 2,
                name: "Work".into(),
                created_at: 2,
            },
        ]
    }

    fn sample_backups() -> Vec<BackupSummary> {
        vec![BackupSummary {
            file_name: "library_manual_test.ytdb".into(),
            path: PathBuf::from("C:/yt-rs/backups/library_manual_test.ytdb"),
            created_at: 10,
            schema_version: 2,
            bytes: 352 * 1024,
            auto_created: false,
        }]
    }

    #[allow(clippy::too_many_arguments)]
    fn base_props<'a>(
        profiles: &'a [ProfileSummary],
        active_id: i64,
        global_cfg: &'a GlobalConfig,
        stats: &'a StorageStats,
        backups: &'a [BackupSummary],
        exports_dir: Option<&'a PathBuf>,
        blocked_keywords: &'a [String],
        blocked_channels: &'a [String],
        portable: &'a PortableStatus,
    ) -> LibraryPageProps<'a> {
        static WATCHED: std::sync::OnceLock<HashSet<String>> = std::sync::OnceLock::new();
        LibraryPageProps {
            section: LibrarySection::Storage,
            downloads: None,
            active_profile_id: active_id,
            profiles,
            private_mode: false,
            record_watch_history: true,
            record_search_history: true,
            auto_resume: true,
            ready: true,
            storage_failed: false,
            history_retention_days: None,
            search_history_limit: 100,
            background_playback: true,
            default_video_quality: crate::streams::quality::QualityMode::Auto,
            default_shorts_quality: crate::streams::quality::QualityMode::Auto,
            ryd_enabled: false,
            dearrow_enabled: false,
            persist_queue: true,
            autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
            hide_shorts: false,
            hide_watched: false,
            hide_upcoming: false,
            blocked_channels,
            blocked_keywords,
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
            thumb_hit_stats: (12, 3, 7, 2),
            backups,
            exports_dir,
            storage_notice: None,
            desktop_caps: PlatformCapabilities::detect(),
            shortcuts: &[],
            shortcut_conflicts: &[],
            rebinding_action_id: None,
            audio_devices: &[],
            selected_audio_device: "auto",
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

    fn find_label(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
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

    fn find_label_in_modal(out: &egui::FullOutput, label: &str, size: egui::Vec2) -> Option<Pos2> {
        let center = Pos2::new(size.x * 0.5, size.y * 0.5);
        out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes
                .iter()
                .filter_map(|(_, n)| {
                    (n.label() == Some(label)).then_some(n.bounds()?).map(|b| {
                        Pos2::new(
                            (b.x0 as f32 + b.x1 as f32) * 0.5,
                            (b.y0 as f32 + b.y1 as f32) * 0.5,
                        )
                    })
                })
                .min_by(|a, b| a.distance_sq(center).total_cmp(&b.distance_sq(center)))
        })
    }

    fn run_frame(
        ctx: &egui::Context,
        size: egui::Vec2,
        events: Vec<Event>,
        props: &LibraryPageProps<'_>,
        form: &mut LibraryFormState,
        acts: &mut Vec<UiAction>,
    ) -> egui::FullOutput {
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ui| {
                super::super::library_views::settings_palette(ui);
                draw_storage_section(ui, props, form, acts);
            },
        );
        out.textures_delta.clear();
        out
    }

    fn click_at(
        ctx: &egui::Context,
        size: egui::Vec2,
        pos: Pos2,
        props: &LibraryPageProps<'_>,
        form: &mut LibraryFormState,
        acts: &mut Vec<UiAction>,
    ) -> egui::FullOutput {
        let _ = run_frame(
            ctx,
            size,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            props,
            form,
            acts,
        );
        let _ = run_frame(
            ctx,
            size,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            props,
            form,
            acts,
        );
        run_frame(ctx, size, vec![Event::PointerMoved(pos)], props, form, acts)
    }

    fn set_category(ctx: &egui::Context, idx: usize) {
        ctx.data_mut(|d| d.insert_temp(storage_section_id(), idx));
    }

    fn escape_key() -> Event {
        Event::Key {
            key: Key::Escape,
            physical_key: Some(Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn has_text(out: &egui::FullOutput, needle: &str) -> bool {
        fn visit(shape: &egui::Shape, needle: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.job.text.contains(needle),
                egui::Shape::Vec(vs) => vs.iter().any(|s| visit(s, needle)),
                _ => false,
            }
        }
        out.shapes.iter().any(|cs| visit(&cs.shape, needle))
    }

    #[test]
    fn storage_validation_and_deletion_protection_rules() {
        assert_eq!(validate_profile_name("   "), Err("Enter a profile name."));
        assert_eq!(
            validate_profile_name(&"a".repeat(65)),
            Err("Profile name must fit within 64 UTF-8 bytes.")
        );
        assert_eq!(validate_profile_name("  Work  ").unwrap(), "Work");
        assert!(!profile_can_delete(1, &sample_profiles()));
        assert!(!profile_can_delete(2, &[sample_profiles()[1].clone()]));
        assert!(profile_can_delete(2, &sample_profiles()));

        let mut kws = vec!["Spoilers".to_owned()];
        assert_eq!(validate_keyword("spoilers", &kws), Err("Already blocked."));
        assert_eq!(validate_keyword("  ", &kws), Err("Enter a keyword."));
        assert_eq!(validate_keyword(" News ", &kws).unwrap(), "News");
        kws = (0..128).map(|i| format!("kw{i}")).collect();
        assert!(validate_keyword("extra", &kws).is_err());

        let mut chs = vec!["UC123".to_owned()];
        assert_eq!(validate_channel("UC123", &chs), Err("Already blocked."));
        assert_eq!(validate_channel("UC456", &chs).unwrap(), "UC456");
        chs = (0..256).map(|i| format!("ch{i}")).collect();
        assert!(validate_channel("extra", &chs).is_err());
    }

    #[test]
    fn storage_profile_switch_and_delete_confirmation_dispatch() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let profiles = sample_profiles();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let backups = sample_backups();
        let portable = PortableStatus::Standard;
        let size = vec2(1180.0, 820.0);

        // Switch profile from default (1) -> Work (2).
        let props = base_props(
            &profiles,
            1,
            &cfg,
            &stats,
            &backups,
            None,
            &[],
            &[],
            &portable,
        );
        let mut form = LibraryFormState::default();
        let mut acts = Vec::new();
        let _ = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
        let out = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
        let switch_pos = find_label(&out, "Switch").expect("Switch button missing");
        let _ = click_at(&ctx, size, switch_pos, &props, &mut form, &mut acts);
        assert_eq!(acts, vec![UiAction::SwitchProfile(2)]);

        // Active non-default profile opens confirmation dialog; Escape cancels; confirm deletes.
        let props2 = base_props(
            &profiles,
            2,
            &cfg,
            &stats,
            &backups,
            None,
            &[],
            &[],
            &portable,
        );
        acts.clear();
        let out2 = run_frame(&ctx, size, vec![], &props2, &mut form, &mut acts);
        let del_pos = find_label(&out2, "Delete profile").expect("Delete profile button missing");
        let dlg_out = click_at(&ctx, size, del_pos, &props2, &mut form, &mut acts);
        assert!(
            acts.is_empty(),
            "opening dialog must not delete immediately"
        );
        assert!(has_text(&dlg_out, "Delete Work?"));
        let _ = run_frame(
            &ctx,
            size,
            vec![escape_key()],
            &props2,
            &mut form,
            &mut acts,
        );
        assert!(acts.is_empty(), "Escape must cancel profile deletion");

        let _ = click_at(&ctx, size, del_pos, &props2, &mut form, &mut acts);
        let open_out = run_frame(&ctx, size, vec![], &props2, &mut form, &mut acts);
        let confirm_pos =
            find_label_in_modal(&open_out, "Delete profile", size).expect("confirm button missing");
        let _ = click_at(&ctx, size, confirm_pos, &props2, &mut form, &mut acts);
        assert_eq!(acts, vec![UiAction::DeleteProfile(2)]);
    }

    #[test]
    fn storage_privacy_and_filter_actions_dispatch() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let profiles = sample_profiles();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let backups = sample_backups();
        let portable = PortableStatus::Standard;
        let size = vec2(1180.0, 1500.0);

        set_category(&ctx, 1);
        let props = base_props(
            &profiles,
            1,
            &cfg,
            &stats,
            &backups,
            None,
            &[],
            &[],
            &portable,
        );
        let mut form = LibraryFormState::default();
        let mut acts = Vec::new();
        let _ = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
        let out = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
        for (label, expected) in [
            ("Private Session", UiAction::TogglePrivateSession),
            (
                "Record local watch history",
                UiAction::SetRecordWatchHistory(false),
            ),
            ("Return YouTube Dislike", UiAction::SetRydEnabled(true)),
            ("DeArrow clean titles", UiAction::SetDeArrowEnabled(true)),
        ] {
            let pos = find_label(&out, label).unwrap_or_else(|| panic!("{label} missing"));
            let _ = click_at(&ctx, size, pos, &props, &mut form, &mut acts);
            assert!(
                acts.contains(&expected),
                "expected {expected:?} in {acts:?}"
            );
        }

        // Content filters: add keyword and remove existing keyword chip.
        let kws = vec!["spoilers".to_owned()];
        let fprops = base_props(
            &profiles,
            1,
            &cfg,
            &stats,
            &backups,
            None,
            &kws,
            &[],
            &portable,
        );
        set_category(&ctx, 2);
        acts.clear();
        form.blocked_kw_input = "  leaks  ".into();
        let _ = run_frame(&ctx, size, vec![], &fprops, &mut form, &mut acts);
        let fout = run_frame(&ctx, size, vec![], &fprops, &mut form, &mut acts);
        let add_pos = find_label(&fout, "Add keyword").expect("Add keyword missing");
        let _ = click_at(&ctx, size, add_pos, &fprops, &mut form, &mut acts);
        assert!(acts.contains(&UiAction::AddBlockedKeyword("leaks".into())));
        let rem_pos = find_label(&fout, "Remove spoilers").expect("Remove chip missing");
        let _ = click_at(&ctx, size, rem_pos, &fprops, &mut form, &mut acts);
        assert!(acts.contains(&UiAction::RemoveBlockedKeyword("spoilers".into())));
    }

    #[test]
    fn storage_cleanup_separation_import_export_and_backup_confirmations() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let profiles = sample_profiles();
        let cfg = GlobalConfig::default();
        let stats = StorageStats {
            library_db_bytes: 1_240_000,
            cache_db_bytes: 3_820_000,
            thumb_disk_bytes: 18_600_000,
            thumb_disk_count: 176,
            meta_entry_count: 312,
            history_count: 248,
            subscription_count: 18,
            playlist_count: 6,
            backup_count: 1,
        };
        let backups = sample_backups();
        let exports = PathBuf::from("C:/yt-rs/exports");
        let portable = PortableStatus::Standard;
        let size = vec2(1180.0, 1400.0);

        // Cache cleanup confirmation vs profile activity confirmation are separate.
        set_category(&ctx, 3);
        let props = base_props(
            &profiles,
            1,
            &cfg,
            &stats,
            &backups,
            Some(&exports),
            &[],
            &[],
            &portable,
        );
        let mut form = LibraryFormState::default();
        let mut acts = Vec::new();
        let _ = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
        let out = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
        let cc_pos = find_label(&out, "Clear caches").expect("Clear caches missing");
        let cc_dlg = click_at(&ctx, size, cc_pos, &props, &mut form, &mut acts);
        assert!(acts.is_empty());
        assert!(has_text(&cc_dlg, "Clear disposable caches?"));
        let cc_confirm = find_label_in_modal(&cc_dlg, "Clear caches", size)
            .expect("confirm clear caches missing");
        let _ = click_at(&ctx, size, cc_confirm, &props, &mut form, &mut acts);
        assert_eq!(acts, vec![UiAction::ClearCachesOnly]);

        acts.clear();
        let act_pos = find_label(&out, "Clear activity").expect("Clear activity missing");
        let act_dlg = click_at(&ctx, size, act_pos, &props, &mut form, &mut acts);
        assert!(acts.is_empty());
        assert!(has_text(
            &act_dlg,
            "Subscriptions and playlists remain intact"
        ));
        let act_confirm = find_label_in_modal(&act_dlg, "Clear activity", size)
            .expect("confirm clear activity missing");
        let _ = click_at(&ctx, size, act_confirm, &props, &mut form, &mut acts);
        assert_eq!(acts, vec![UiAction::ClearProfileActivityData]);

        // Import and export dispatch.
        set_category(&ctx, 4);
        acts.clear();
        form.import_path_input = " C:/tmp/lib.json ".into();
        let _ = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
        let tout = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
        assert!(has_text(&tout, "C:/yt-rs/exports"));
        let ej_pos = find_label(&tout, "Export JSON").expect("Export JSON missing");
        let _ = click_at(&ctx, size, ej_pos, &props, &mut form, &mut acts);
        let ec_pos = find_label(&tout, "Export CSV").expect("Export CSV missing");
        let _ = click_at(&ctx, size, ec_pos, &props, &mut form, &mut acts);
        let im_pos = find_label(&tout, "Import file").expect("Import file missing");
        let _ = click_at(&ctx, size, im_pos, &props, &mut form, &mut acts);
        assert!(acts.contains(&UiAction::ExportLibraryJson));
        assert!(acts.contains(&UiAction::ExportSubscriptionsCsv));
        assert!(acts.contains(&UiAction::ImportLibraryFile("C:/tmp/lib.json".into())));

        // Backups: Restore explicitly warns ALL profiles are replaced; Delete requires confirm.
        set_category(&ctx, 5);
        acts.clear();
        let _ = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
        let bout = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
        let res_pos = find_label(&bout, "Restore").expect("Restore missing");
        let rdlg = click_at(&ctx, size, res_pos, &props, &mut form, &mut acts);
        assert!(acts.is_empty());
        assert!(has_text(&rdlg, "ALL local profiles"));
        let rconfirm =
            find_label(&rdlg, "Replace all profiles").expect("Replace all profiles missing");
        let _ = click_at(&ctx, size, rconfirm, &props, &mut form, &mut acts);
        assert_eq!(
            acts,
            vec![UiAction::RestoreBackupFile(backups[0].path.clone())]
        );

        acts.clear();
        let del_pos = find_label(&bout, "Delete").expect("Delete backup missing");
        let ddlg = click_at(&ctx, size, del_pos, &props, &mut form, &mut acts);
        assert!(acts.is_empty());
        assert!(has_text(&ddlg, "Delete backup?"));
        let dconfirm = find_label(&ddlg, "Delete backup").expect("confirm delete backup missing");
        let _ = click_at(&ctx, size, dconfirm, &props, &mut form, &mut acts);
        assert_eq!(
            acts,
            vec![UiAction::DeleteBackupFile(
                "library_manual_test.ytdb".into()
            )]
        );
    }

    #[test]
    fn storage_responsive_layouts_and_states_stay_stable() {
        let profiles = sample_profiles();
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let backups = sample_backups();
        let portable = PortableStatus::Standard;
        let props = base_props(
            &profiles,
            1,
            &cfg,
            &stats,
            &backups,
            None,
            &[],
            &[],
            &portable,
        );

        for width in [420.0, 720.0, 980.0, 1280.0] {
            let ctx = egui::Context::default();
            let mut form = LibraryFormState::default();
            let mut acts = Vec::new();
            let size = vec2(width, 720.0);
            for cat in 0..STORAGE_CATEGORIES.len() {
                set_category(&ctx, cat);
                let out = run_frame(&ctx, size, vec![], &props, &mut form, &mut acts);
                assert!(
                    !out.shapes.is_empty(),
                    "empty frame at width={width} cat={cat}"
                );
            }
            // Scroll offset snap keeps integer offsets.
            set_category(&ctx, 1);
            let _ = run_frame(
                &ctx,
                size,
                vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -83.4),
                    modifiers: Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                }],
                &props,
                &mut form,
                &mut acts,
            );
            let snapped = ctx
                .data(|d| d.get_temp::<f32>(egui::Id::unique(("lib-storage-scroll-offset", 1))))
                .unwrap_or(0.0);
            assert!((snapped - snapped.round()).abs() < f32::EPSILON);
        }

        // Loading / storage-unavailable states preserved by library_page.
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let card_ctx = CardViewCtx::default();
        for failed in [false, true] {
            let ctx = egui::Context::default();
            let mut p = base_props(
                &profiles,
                1,
                &cfg,
                &stats,
                &backups,
                None,
                &[],
                &[],
                &portable,
            );
            p.ready = false;
            p.storage_failed = failed;
            let mut form = LibraryFormState::default();
            let mut acts = Vec::new();
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                    ..Default::default()
                },
                |ui| {
                    super::super::library_views::library_page(
                        ui,
                        &p,
                        &mut form,
                        &card_ctx,
                        &mut thumbs,
                        &mut acts,
                    );
                },
            );
            out.textures_delta.clear();
            let want = if failed {
                tr!(library_local_storage_is_unavailable)
            } else {
                tr!(library_loading_local_library)
            };
            assert!(has_text(&out, want), "missing state text {want}");
        }

        // Private Session banner and storage_notice render inside Storage & privacy.
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let mut p = base_props(
            &profiles,
            1,
            &cfg,
            &stats,
            &backups,
            None,
            &[],
            &[],
            &portable,
        );
        p.private_mode = true;
        p.storage_notice = Some("Backup saved.");
        let mut form = LibraryFormState::default();
        let mut acts = Vec::new();
        let out = run_frame(&ctx, vec2(1180.0, 820.0), vec![], &p, &mut form, &mut acts);
        assert!(has_text(&out, "Private Session active"));
        assert!(has_text(&out, "Backup saved."));
    }

    #[test]
    fn part_c_content_region_group_renders_and_is_searchable() {
        for q in ["content region", "region", "country", "automatic"] {
            assert_eq!(
                storage_resolve_section(0, q),
                Some(2),
                "query {q:?} must resolve to Content filters"
            );
        }

        let profiles = sample_profiles();
        let cfg = GlobalConfig {
            content_region: Some("IN".to_owned()),
            ..Default::default()
        };
        let stats = StorageStats::default();
        let backups = sample_backups();
        let portable = PortableStatus::Standard;
        let props = base_props(
            &profiles,
            1,
            &cfg,
            &stats,
            &backups,
            None,
            &[],
            &[],
            &portable,
        );
        for dark in [true, false] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            ctx.global_style_mut(|s| s.animation_time = 0.0);
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            set_category(&ctx, 2);
            let mut form = LibraryFormState::default();
            let mut acts = Vec::new();
            let out = run_frame(
                &ctx,
                vec2(1180.0, 1400.0),
                vec![],
                &props,
                &mut form,
                &mut acts,
            );
            assert!(has_text(&out, "Content region"));
            assert!(has_text(&out, "Restart required"));
            assert!(
                find_label(&out, "Content region: India (IN)").is_some(),
                "expected India (IN) trigger (dark={dark})"
            );
        }
    }
}
