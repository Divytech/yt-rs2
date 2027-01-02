//! FP4.5D.7A — Local and account watch history UI, date grouping, and collapsible search history.
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    Ui, pos2, vec2,
};

use crate::api::{ChipOption, VideoCard};
use crate::storage::HistoryEntry;
use crate::thumbs::ThumbCache;

use super::components::{CardViewCtx, card_menu_open_for, open_card_menu, video_context_menu};
use super::design::{self, HistoryRowMetrics};
use super::helpers::{LibraryFormState, UiAction, fmt_time};
use super::library_views::LibraryPageProps;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LocalDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl LocalDate {
    fn from_ymd(year: i32, month: u32, day: u32) -> Option<Self> {
        if !(1971..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day)
        {
            return None;
        }
        Some(Self { year, month, day })
    }
}

/// Howard Hinnant's days-since-Unix-epoch algorithm (proleptic Gregorian calendar).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Inverse of [`days_from_civil`].
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);
    (y as i32, m as u32, d as u32)
}

/// Returns `0` for Sunday through `6` for Saturday.
fn weekday_from_days(days: i64) -> usize {
    (days + 4).rem_euclid(7) as usize
}

/// Converts a Unix timestamp (seconds) into a calendar date using Windows local timezone rules.
/// Returns `None` for invalid/non-positive or out-of-range timestamps so no date is fabricated.
#[cfg(windows)]
pub(super) fn local_date_from_unix(unix_secs: i64) -> Option<LocalDate> {
    if unix_secs <= 0 {
        return None;
    }
    const FILETIME_UNIX_EPOCH: u64 = 116_444_736_000_000_000;
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct SystemTimeWin {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToSystemTime(ft: *const FileTime, st: *mut SystemTimeWin) -> i32;
        fn SystemTimeToTzSpecificLocalTime(
            tz: *const core::ffi::c_void,
            utc: *const SystemTimeWin,
            local: *mut SystemTimeWin,
        ) -> i32;
    }
    let ft_val = (unix_secs as u64)
        .checked_mul(10_000_000)?
        .checked_add(FILETIME_UNIX_EPOCH)?;
    let ft = FileTime {
        low: ft_val as u32,
        high: (ft_val >> 32) as u32,
    };
    let mut utc = SystemTimeWin::default();
    let mut local = SystemTimeWin::default();
    // SAFETY: valid stack structs with exact Win32 ABI layout; null tz means current local timezone.
    let ok = unsafe {
        FileTimeToSystemTime(&ft, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
    };
    if ok {
        LocalDate::from_ymd(local.year as i32, local.month as u32, local.day as u32)
    } else {
        utc_date_from_unix(unix_secs)
    }
}

// ponytail: non-Windows targets group by UTC calendar day (no libc crate); upgrade when adding non-Windows TZ support.
#[cfg(not(windows))]
pub(super) fn local_date_from_unix(unix_secs: i64) -> Option<LocalDate> {
    utc_date_from_unix(unix_secs)
}

fn utc_date_from_unix(unix_secs: i64) -> Option<LocalDate> {
    if unix_secs <= 0 {
        return None;
    }
    let (y, m, d) = civil_from_days(unix_secs.div_euclid(86_400));
    LocalDate::from_ymd(y, m, d)
}

pub(super) fn today_local_date() -> Option<LocalDate> {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    local_date_from_unix(i64::try_from(secs).ok()?)
}

pub(super) fn format_date_heading(date: LocalDate, today: Option<LocalDate>) -> String {
    const WEEKDAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let day_num = days_from_civil(date.year, date.month, date.day);
    if let Some(t) = today {
        let diff = days_from_civil(t.year, t.month, t.day) - day_num;
        if diff == 0 {
            return "Today".to_owned();
        }
        if diff == 1 {
            return "Yesterday".to_owned();
        }
    }
    let wd = WEEKDAYS[weekday_from_days(day_num)];
    let mo = MONTHS[(date.month.saturating_sub(1) as usize).min(11)];
    format!("{wd}, {} {mo} {}", date.day, date.year)
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum HistoryDisplayItem<'a> {
    Heading(String),
    Entry(&'a HistoryEntry),
}

/// Groups consecutive entries sharing a valid local date without reordering source rows.
/// Entries with invalid timestamps emit no fabricated heading.
pub(super) fn build_history_display_items(
    entries: &[HistoryEntry],
    today: Option<LocalDate>,
) -> Vec<HistoryDisplayItem<'_>> {
    let mut out = Vec::with_capacity(entries.len() + 8);
    let mut last_date: Option<LocalDate> = None;
    for entry in entries {
        let date = local_date_from_unix(entry.last_watched_at);
        if let Some(d) = date
            && last_date != Some(d)
        {
            out.push(HistoryDisplayItem::Heading(format_date_heading(d, today)));
            last_date = Some(d);
        } else if date.is_none() {
            last_date = None;
        }
        out.push(HistoryDisplayItem::Entry(entry));
    }
    out
}

/// Clamped finite watch progress ratio in `[0.0, 1.0]`. Honors actual completion only.
pub(super) fn history_progress_ratio(entry: &HistoryEntry) -> f32 {
    if entry.completed {
        return 1.0;
    }
    let raw = if entry.progress.is_finite() && entry.progress > 0.0 {
        entry.progress
    } else if entry.duration_secs.is_finite()
        && entry.duration_secs > 0.0
        && entry.position_secs.is_finite()
        && entry.position_secs > 0.0
    {
        entry.position_secs / entry.duration_secs
    } else {
        0.0
    };
    raw.clamp(0.0, 1.0) as f32
}

struct HistoryPalette {
    text: Color32,
    muted: Color32,
    row_hover: Color32,
    surface: Color32,
    surface_stroke: Color32,
    thumb_bg: Color32,
    thumb_icon: Color32,
    btn_bg: Color32,
    btn_hover: Color32,
    btn_stroke: Color32,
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
    input_focus: Color32,
    notice_bg: Color32,
    notice_stroke: Color32,
    notice_text: Color32,
    dialog_bg: Color32,
    chip_bg: Color32,
    chip_stroke: Color32,
    chip_hover: Color32,
    check_fg: Color32,
}

fn history_palette(ui: &Ui) -> HistoryPalette {
    let v = ui.visuals();
    if v.dark_mode {
        HistoryPalette {
            text: Color32::from_rgb(0xEC, 0xED, 0xF0),
            muted: Color32::from_rgb(0xAF, 0xB2, 0xBE),
            row_hover: Color32::from_rgb(0x18, 0x19, 0x1E),
            surface: Color32::from_rgb(0x10, 0x10, 0x13),
            surface_stroke: Color32::from_rgb(0x2A, 0x2B, 0x31),
            thumb_bg: Color32::from_rgb(0x24, 0x27, 0x30),
            thumb_icon: Color32::from_rgba_unmultiplied(0xDF, 0xE5, 0xED, 118),
            btn_bg: Color32::from_rgb(0x20, 0x21, 0x26),
            btn_hover: Color32::from_rgb(0x32, 0x34, 0x3B),
            btn_stroke: Color32::from_rgb(0x37, 0x39, 0x41),
            primary_bg: Color32::from_rgb(0xE8, 0xE9, 0xEC),
            primary_hover: Color32::WHITE,
            primary_fg: Color32::from_rgb(0x17, 0x18, 0x1B),
            danger_bg: Color32::from_rgb(0x8B, 0x29, 0x3D),
            danger_hover: Color32::from_rgb(0xA4, 0x33, 0x4B),
            danger_stroke: Color32::from_rgb(0xA7, 0x3B, 0x53),
            icon_fg: Color32::from_rgb(0xC7, 0xCA, 0xD1),
            icon_hover_bg: Color32::from_white_alpha(24),
            input_bg: Color32::from_rgb(0x14, 0x14, 0x19),
            input_stroke: Color32::from_rgb(0x33, 0x34, 0x3B),
            input_focus: Color32::from_rgb(0x74, 0x7C, 0x90),
            notice_bg: Color32::from_rgb(0x24, 0x1E, 0x12),
            notice_stroke: Color32::from_rgb(0x65, 0x56, 0x38),
            notice_text: Color32::from_rgb(0xEF, 0xCF, 0x8B),
            dialog_bg: Color32::from_rgb(0x17, 0x18, 0x1D),
            chip_bg: Color32::from_rgb(0x20, 0x21, 0x26),
            chip_stroke: Color32::from_rgb(0x36, 0x37, 0x3C),
            chip_hover: Color32::from_white_alpha(20),
            check_fg: Color32::from_rgb(0xAF, 0xC5, 0xB8),
        }
    } else {
        HistoryPalette {
            text: v.text_color(),
            muted: v.weak_text_color(),
            row_hover: Color32::from_rgb(0xEE, 0xF0, 0xF4),
            surface: Color32::WHITE,
            surface_stroke: Color32::from_rgb(0xD5, 0xD8, 0xE0),
            thumb_bg: Color32::from_rgb(0xE6, 0xE9, 0xEF),
            thumb_icon: Color32::from_rgb(0x6E, 0x75, 0x84),
            btn_bg: Color32::from_rgb(0xEC, 0xEE, 0xF2),
            btn_hover: Color32::from_rgb(0xDF, 0xE2, 0xE9),
            btn_stroke: Color32::from_rgb(0xC9, 0xCE, 0xD8),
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
            input_focus: Color32::from_rgb(0x12, 0x5C, 0x98),
            notice_bg: Color32::from_rgb(0xFF, 0xF4, 0xDE),
            notice_stroke: Color32::from_rgb(0xD8, 0xB8, 0x7A),
            notice_text: Color32::from_rgb(0x70, 0x48, 0x00),
            dialog_bg: Color32::WHITE,
            chip_bg: Color32::from_rgb(0xF0, 0xF2, 0xF5),
            chip_stroke: Color32::from_rgb(0xCF, 0xD4, 0xDE),
            chip_hover: Color32::from_black_alpha(14),
            check_fg: Color32::from_rgb(0x2E, 0x6F, 0x4A),
        }
    }
}

#[derive(Clone, Copy)]
enum HGlyph {
    Search,
    Trash,
    Clock,
    Close,
    Dots,
    Check,
    Image,
    User,
}

fn paint_glyph(p: &egui::Painter, glyph: HGlyph, c: Pos2, sz: f32, col: Color32) {
    let s = sz / 18.0;
    let pt = |x: f32, y: f32| c + vec2((x - 9.0) * s, (y - 9.0) * s);
    let st = Stroke::new((1.55 * s).max(1.2), col);
    match glyph {
        HGlyph::Search => {
            p.circle_stroke(pt(7.8, 7.8), 4.7 * s, st);
            p.line_segment([pt(11.3, 11.3), pt(15.2, 15.2)], st);
        }
        HGlyph::Trash => {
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
        HGlyph::Clock => {
            p.circle_stroke(c, 6.8 * s, st);
            p.line_segment([pt(9.0, 5.2), pt(9.0, 9.2)], st);
            p.line_segment([pt(9.0, 9.2), pt(11.8, 11.0)], st);
        }
        HGlyph::Close => {
            p.line_segment([pt(4.5, 4.5), pt(13.5, 13.5)], st);
            p.line_segment([pt(13.5, 4.5), pt(4.5, 13.5)], st);
        }
        HGlyph::Dots => {
            let r = (1.3 * s).max(1.1);
            for x in [4.0, 9.0, 14.0] {
                p.circle_filled(pt(x, 9.0), r, col);
            }
        }
        HGlyph::Check => {
            p.line_segment([pt(3.5, 9.5), pt(7.2, 13.2)], st);
            p.line_segment([pt(7.2, 13.2), pt(14.5, 5.5)], st);
        }
        HGlyph::Image => {
            let box_r = Rect::from_min_max(pt(2.5, 3.5), pt(15.5, 14.5));
            p.rect_stroke(box_r, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            p.circle_stroke(pt(6.2, 7.2), 1.3 * s, st);
            p.line_segment([pt(3.2, 13.5), pt(7.2, 9.5)], st);
            p.line_segment([pt(7.2, 9.5), pt(10.0, 12.2)], st);
            p.line_segment([pt(10.0, 12.2), pt(12.2, 10.2)], st);
            p.line_segment([pt(12.2, 10.2), pt(14.8, 13.5)], st);
        }
        HGlyph::User => {
            p.circle_stroke(pt(9.0, 6.2), 3.0 * s, st);
            p.line_segment([pt(3.8, 15.2), pt(4.8, 12.6)], st);
            p.line_segment([pt(4.8, 12.6), pt(7.2, 11.2)], st);
            p.line_segment([pt(7.2, 11.2), pt(10.8, 11.2)], st);
            p.line_segment([pt(10.8, 11.2), pt(13.2, 12.6)], st);
            p.line_segment([pt(13.2, 12.6), pt(14.2, 15.2)], st);
        }
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

fn draw_button(
    ui: &mut Ui,
    label: &str,
    glyph: Option<HGlyph>,
    primary: bool,
    danger: bool,
    enabled: bool,
    pal: &HistoryPalette,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), pal.text);
    let icon_gap = if glyph.is_some() { 22.0 } else { 0.0 };
    let w = (galley.size().x + icon_gap + 28.0).max(74.0);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(w, design::PLAYLIST_BUTTON_H),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("hist-btn-h"),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let (base_bg, hover_bg, fg, stroke_c) = if primary {
            (
                pal.primary_bg,
                pal.primary_hover,
                pal.primary_fg,
                Color32::TRANSPARENT,
            )
        } else if danger {
            (
                pal.danger_bg,
                pal.danger_hover,
                Color32::WHITE,
                pal.danger_stroke,
            )
        } else {
            (pal.btn_bg, pal.btn_hover, pal.text, pal.btn_stroke)
        };
        let alpha = if enabled { 1.0 } else { 0.38 };
        let bg = lerp_color(base_bg, hover_bg, hover_t).gamma_multiply(alpha);
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(9), bg);
        if stroke_c.a() > 0 {
            p.rect_stroke(
                rect,
                CornerRadius::same(9),
                Stroke::new(1.0, stroke_c.gamma_multiply(alpha)),
                egui::StrokeKind::Inside,
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(9),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let mut x = rect.center().x - (galley.size().x + icon_gap) * 0.5;
        let fg = fg.gamma_multiply(alpha);
        if let Some(g) = glyph {
            paint_glyph(p, g, pos2(x + 8.0, rect.center().y), 16.0, fg);
            x += icon_gap;
        }
        p.text(
            pos2(x, rect.center().y),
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

fn draw_icon_btn(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    glyph: HGlyph,
    tooltip: &str,
    size: f32,
    active: bool,
    pal: &HistoryPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    if ui.is_rect_visible(rect) {
        let hover_t = design::timed_bool(
            ui,
            ui.make_persistent_id(id_salt),
            resp.hovered() || resp.has_focus() || active,
            design::SHELL_HOVER_SECS,
        );
        let p = ui.painter();
        if hover_t > 0.01 {
            p.rect_filled(
                rect,
                CornerRadius::same(8),
                pal.icon_hover_bg.gamma_multiply(hover_t),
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
        let fg = if resp.hovered() || active {
            pal.text
        } else {
            pal.icon_fg
        };
        paint_glyph(p, glyph, rect.center(), (size * 0.56).clamp(14.0, 18.0), fg);
    }
    resp.on_hover_text(tooltip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn draw_empty_state(
    ui: &mut Ui,
    glyph: HGlyph,
    heading: &str,
    detail: &str,
    action: Option<(&str, bool)>,
    spinner: bool,
    pal: &HistoryPalette,
) -> bool {
    let mut clicked = false;
    let frame = egui::Frame::NONE
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0, pal.surface_stroke))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(24, 34));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width().max(180.0));
        ui.set_min_height(142.0);
        ui.vertical_centered(|ui| {
            let (ir, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
            if spinner {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ir));
                child.spinner();
            } else {
                paint_glyph(ui.painter(), glyph, ir.center(), 30.0, pal.muted);
            }
            ui.add_space(9.0);
            ui.label(RichText::new(heading).size(17.0).strong().color(pal.text));
            ui.add_space(5.0);
            ui.add(egui::Label::new(RichText::new(detail).size(13.0).color(pal.muted)).wrap());
            if let Some((label, primary)) = action {
                ui.add_space(12.0);
                if draw_button(ui, label, None, primary, false, true, pal).clicked() {
                    clicked = true;
                }
            }
        });
    });
    clicked
}

fn draw_page_heading(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    private_mode: bool,
    notice: Option<&str>,
    pal: &HistoryPalette,
) {
    ui.label(
        RichText::new(title)
            .size(design::HISTORY_PAGE_TITLE_SIZE)
            .strong()
            .color(pal.text),
    );
    ui.add_space(4.0);
    ui.label(RichText::new(subtitle).size(13.0).color(pal.muted));
    if private_mode {
        ui.add_space(12.0);
        egui::Frame::NONE
            .fill(pal.notice_bg)
            .stroke(Stroke::new(1.0, pal.notice_stroke))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(egui::Margin::symmetric(13, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width().max(120.0));
                ui.label(
                    RichText::new("Private session active")
                        .size(13.0)
                        .color(pal.notice_text),
                );
            });
    }
    if let Some(msg) = notice {
        ui.add_space(8.0);
        ui.label(
            RichText::new(msg)
                .size(12.0)
                .color(ui.visuals().hyperlink_color),
        );
    }
    ui.add_space(18.0);
}

#[allow(clippy::too_many_arguments)]
fn draw_thumb(
    ui: &mut Ui,
    thumbs: &mut ThumbCache,
    rect: Rect,
    thumb_url: &str,
    duration_badge: Option<&str>,
    is_live: bool,
    progress: Option<f32>,
    pal: &HistoryPalette,
) {
    let r = design::HISTORY_THUMB_RADIUS;
    let has_url = !thumb_url.is_empty() && thumb_url.starts_with("https://");
    if has_url {
        thumbs.paint_cover(ui, rect, thumb_url, r);
    } else {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(r as u8), pal.thumb_bg);
        paint_glyph(
            p,
            HGlyph::Image,
            rect.center(),
            (rect.height() * 0.36).clamp(18.0, 34.0),
            pal.thumb_icon,
        );
    }
    if let Some(badge) = duration_badge
        && !badge.is_empty()
    {
        let font = FontId::proportional(11.0);
        let galley = ui
            .painter()
            .layout_no_wrap(badge.to_owned(), font, Color32::WHITE);
        let pad = vec2(5.0, 2.0);
        let bw = galley.size().x + pad.x * 2.0;
        let bh = galley.size().y + pad.y * 2.0;
        let b_rect = Rect::from_min_size(
            pos2(rect.right() - bw - 6.0, rect.bottom() - bh - 7.0),
            vec2(bw, bh),
        );
        let fill = if is_live {
            Color32::from_rgb(184, 31, 67)
        } else {
            Color32::from_rgba_unmultiplied(8, 8, 11, 232)
        };
        ui.painter()
            .rect_filled(b_rect, CornerRadius::same(4), fill);
        ui.painter()
            .galley(b_rect.min + pad, galley, Color32::WHITE);
    }
    if let Some(pct) = progress
        && pct > 0.0
    {
        let clamped = pct.clamp(0.0, 1.0);
        let bar_h = design::HISTORY_PROGRESS_H;
        let track = Rect::from_min_max(pos2(rect.left(), rect.bottom() - bar_h), rect.max);
        let fill_rect = Rect::from_min_max(
            track.min,
            pos2(track.left() + track.width() * clamped, track.bottom()),
        );
        let cr = CornerRadius {
            nw: 0,
            ne: 0,
            sw: r as u8,
            se: if clamped >= 0.999 { r as u8 } else { 0 },
        };
        let p = ui.painter();
        p.rect_filled(
            track,
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: r as u8,
                se: r as u8,
            },
            Color32::from_white_alpha(85),
        );
        p.rect_filled(fill_rect, cr, design::SEEKBAR_COLOR);
    }
}

fn popup_enter_t(ctx: &egui::Context, opened_at: f64, now: f64) -> f32 {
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

fn draw_menu_item(ui: &mut Ui, width: f32, glyph: HGlyph, label: &str, danger: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 35.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let dark = ui.visuals().dark_mode;
        let pp = design::PopupPalette::for_theme(dark);
        let p = ui.painter();
        if resp.hovered() || resp.has_focus() {
            p.rect_filled(
                rect,
                CornerRadius::same(7),
                if dark {
                    Color32::from_white_alpha(23)
                } else {
                    pp.hover_bg
                },
            );
        }
        let fg = if danger {
            if dark {
                Color32::from_rgb(0xFF, 0x8B, 0x9D)
            } else {
                pp.danger
            }
        } else {
            pp.text
        };
        let ic = if danger {
            if dark {
                Color32::from_rgb(0xFF, 0x8B, 0x9D)
            } else {
                pp.danger_icon
            }
        } else if dark {
            Color32::from_rgb(0xC7, 0xCA, 0xD1)
        } else {
            pp.icon
        };
        paint_glyph(
            p,
            glyph,
            pos2(rect.left() + 18.0, rect.center().y),
            16.0,
            ic,
        );
        p.text(
            pos2(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            fg,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

#[derive(Clone, Default)]
struct LocalHistoryUiState {
    search_open: bool,
    menu: Option<LocalHistoryMenu>,
    dialog: Option<LocalHistoryDialog>,
    last_query: String,
    last_auto_key: Option<(String, usize)>,
}

#[derive(Clone)]
struct LocalHistoryMenu {
    anchor: Rect,
    opened_at: f64,
    kind: LocalHistoryMenuKind,
}

#[derive(Clone, PartialEq, Eq)]
enum LocalHistoryMenuKind {
    Manage,
    Row { video_id: String },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LocalHistoryDialog {
    DeleteRecent,
    ClearAll,
    ClearSearches,
}

fn local_history_state_id() -> egui::Id {
    egui::Id::unique("fp45d7a-local-history-ui-state")
}

pub(super) fn draw_local_history_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let pal = history_palette(ui);
    let now = ui.input(|i| i.time);
    let state_id = local_history_state_id();
    let mut state = ui
        .ctx()
        .data(|d| d.get_temp::<LocalHistoryUiState>(state_id))
        .unwrap_or_default();

    let reset_scroll = state.last_query != form.history_query;
    if reset_scroll {
        state.last_query = form.history_query.clone();
        state.last_auto_key = None;
    }

    let appear = design::timed_appear(
        ui,
        egui::Id::unique(("fp45d7a-local-history-appear", props.active_profile_id)),
        design::PLAYLIST_APPEAR_SECS,
    );
    if appear < 1.0 {
        ui.set_opacity(appear);
    }

    let outer_rect = ui.available_rect_before_wrap();
    let outer_w = outer_rect.width().max(180.0);
    let col_w = outer_w.min(design::HISTORY_MAX_WIDTH);
    let side_pad = ((outer_w - col_w) * 0.5).max(0.0);
    let col_rect = Rect::from_min_max(
        pos2(outer_rect.left() + side_pad, outer_rect.top()),
        pos2(outer_rect.left() + side_pad + col_w, outer_rect.bottom()),
    );
    ui.allocate_space(outer_rect.size());
    {
        let mut col_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(col_rect)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        let ui = &mut col_ui;
        ui.set_width(col_w);
        draw_page_heading(
            ui,
            "Local History",
            "Watch history stored on this device, separate from your Google account.",
            props.private_mode,
            props.storage_notice,
            &pal,
        );

        // Toolbar: rounded search field (38px, r19) + Manage history button.
        let compact_bar = col_w < 530.0;
        let search_w = if compact_bar {
            col_w
        } else {
            360.0_f32.min((col_w - 170.0).max(180.0))
        };
        let draw_search = |ui: &mut Ui,
                           w: f32,
                           form: &mut LibraryFormState,
                           state: &mut LocalHistoryUiState,
                           acts: &mut Vec<UiAction>| {
            let (pill, _) =
                ui.allocate_exact_size(vec2(w, design::SEARCH_INPUT_HEIGHT), Sense::hover());
            let edit_id = ui.make_persistent_id("fp45d7a-history-search");
            let focused = ui.ctx().memory(|m| m.has_focus(edit_id));
            let p = ui.painter();
            p.rect_filled(
                pill,
                CornerRadius::same(design::SEARCH_INPUT_RADIUS as u8),
                pal.input_bg,
            );
            p.rect_stroke(
                pill,
                CornerRadius::same(design::SEARCH_INPUT_RADIUS as u8),
                Stroke::new(
                    1.0,
                    if focused {
                        pal.input_focus
                    } else {
                        pal.input_stroke
                    },
                ),
                egui::StrokeKind::Inside,
            );
            paint_glyph(
                p,
                HGlyph::Search,
                pos2(pill.left() + 20.0, pill.center().y),
                16.0,
                pal.muted,
            );
            let clear_w = if form.history_query.is_empty() {
                0.0
            } else {
                28.0
            };
            let edit_rect = Rect::from_min_max(
                pos2(pill.left() + 36.0, pill.top() + 5.0),
                pos2(pill.right() - 12.0 - clear_w, pill.bottom() - 5.0),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect));
            let resp = child.add_sized(
                edit_rect.size(),
                egui::TextEdit::singleline(&mut form.history_query)
                    .id(edit_id)
                    .frame(egui::Frame::NONE)
                    .hint_text("Search local history"),
            );
            if resp.changed() {
                form.history_offset = 0;
                state.last_auto_key = None;
                acts.push(UiAction::QueryHistory {
                    query: form.history_query.clone(),
                    offset: 0,
                });
            }
            if !form.history_query.is_empty() {
                let clear_rect = Rect::from_center_size(
                    pos2(pill.right() - 18.0, pill.center().y),
                    vec2(26.0, 26.0),
                );
                let mut c_ui = ui.new_child(egui::UiBuilder::new().max_rect(clear_rect));
                if draw_icon_btn(
                    &mut c_ui,
                    "fp45d7a-hist-clear-q",
                    HGlyph::Close,
                    "Clear history search",
                    26.0,
                    false,
                    &pal,
                )
                .clicked()
                {
                    form.history_query.clear();
                    form.history_offset = 0;
                    state.last_auto_key = None;
                    acts.push(UiAction::QueryHistory {
                        query: String::new(),
                        offset: 0,
                    });
                    ui.ctx().memory_mut(|m| m.request_focus(edit_id));
                }
            }
        };
        let draw_manage = |ui: &mut Ui, state: &mut LocalHistoryUiState| {
            let manage_open = state
                .menu
                .as_ref()
                .is_some_and(|m| m.kind == LocalHistoryMenuKind::Manage);
            let btn_r = draw_button(
                ui,
                "Manage history",
                Some(HGlyph::Trash),
                false,
                false,
                true,
                &pal,
            );
            if btn_r.clicked() {
                if manage_open {
                    state.menu = None;
                } else {
                    state.menu = Some(LocalHistoryMenu {
                        anchor: btn_r.rect,
                        opened_at: now,
                        kind: LocalHistoryMenuKind::Manage,
                    });
                }
            }
        };

        if compact_bar {
            draw_search(ui, search_w, form, &mut state, acts);
            ui.add_space(8.0);
            draw_manage(ui, &mut state);
        } else {
            ui.horizontal(|ui| {
                draw_search(ui, search_w, form, &mut state, acts);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    draw_manage(ui, &mut state);
                });
            });
        }
        ui.add_space(13.0);

        // Collapsible Local Search History card.
        draw_search_history_panel(ui, props, &mut state, &pal, acts);
        ui.add_space(18.0);

        // Virtualized chronological history list with infinite scrolling.
        let list_w = ui.available_width().max(180.0);
        let metrics = design::library_list_metrics(outer_w);
        if props.history_items.is_empty() {
            if props.history_loading {
                draw_empty_state(
                    ui,
                    HGlyph::Clock,
                    "Loading local history",
                    "Please wait…",
                    None,
                    true,
                    &pal,
                );
            } else if !form.history_query.is_empty() {
                if draw_empty_state(
                    ui,
                    HGlyph::Clock,
                    "No matching history",
                    "Try another title or channel name.",
                    Some(("Clear search", false)),
                    false,
                    &pal,
                ) {
                    form.history_query.clear();
                    form.history_offset = 0;
                    state.last_auto_key = None;
                    acts.push(UiAction::QueryHistory {
                        query: String::new(),
                        offset: 0,
                    });
                }
            } else {
                draw_empty_state(
                    ui,
                    HGlyph::Clock,
                    "No watch history",
                    "Videos you watch with local history enabled appear here.",
                    None,
                    false,
                    &pal,
                );
            }
        } else {
            let today = today_local_date();
            let display = build_history_display_items(props.history_items, today);
            let mut offsets = Vec::with_capacity(display.len() + 1);
            offsets.push(0.0_f32);
            for (idx, item) in display.iter().enumerate() {
                let h = match item {
                    HistoryDisplayItem::Heading(_) if idx == 0 => 38.0,
                    HistoryDisplayItem::Heading(_) => 51.0,
                    HistoryDisplayItem::Entry(_) => metrics.min_row_h + design::HISTORY_ROW_GAP,
                };
                offsets.push(offsets[idx] + h);
            }
            let list_h = offsets.last().copied().unwrap_or(0.0);
            let footer_h = 48.0;

            let mut scroll = ScrollArea::vertical()
                .id_salt("lib-history-scroll")
                .auto_shrink([false, false]);
            if reset_scroll {
                scroll = scroll.vertical_scroll_offset(0.0);
            }
            let out = scroll.show_viewport(ui, |ui, viewport| {
                ui.set_width(list_w);
                ui.spacing_mut().item_spacing.y = 0.0;
                let vis_top = (viewport.min.y - 40.0).max(0.0);
                let vis_bot = viewport.max.y + 40.0;
                let first = offsets
                    .partition_point(|&y| y <= vis_top)
                    .saturating_sub(1)
                    .min(display.len());
                let end = offsets.partition_point(|&y| y < vis_bot).min(display.len());
                if first > 0 {
                    ui.allocate_exact_size(vec2(list_w, offsets[first]), Sense::hover());
                }
                for (idx, item) in display.iter().enumerate().take(end).skip(first) {
                    match item {
                        HistoryDisplayItem::Heading(label) => {
                            let h = if idx == 0 { 38.0 } else { 51.0 };
                            let (hr, _) = ui.allocate_exact_size(vec2(list_w, h), Sense::hover());
                            if ui.is_rect_visible(hr) {
                                let y = hr.bottom() - 9.0;
                                ui.painter().text(
                                    pos2(hr.left(), y),
                                    Align2::LEFT_BOTTOM,
                                    label,
                                    FontId::proportional(design::HISTORY_GROUP_TITLE_SIZE),
                                    pal.text,
                                );
                            }
                        }
                        HistoryDisplayItem::Entry(entry) => {
                            draw_local_history_row(
                                ui, list_w, metrics, entry, thumbs, &pal, &mut state, now, acts,
                            );
                            ui.allocate_exact_size(
                                vec2(list_w, design::HISTORY_ROW_GAP),
                                Sense::hover(),
                            );
                        }
                    }
                }
                if end < display.len() {
                    let rem = (list_h - offsets[end]).max(0.0);
                    if rem > 0.0 {
                        ui.allocate_exact_size(vec2(list_w, rem), Sense::hover());
                    }
                }

                // Subtle infinite-scroll footer: loading spinner, failure note, or End of history.
                let (fr, _) = ui.allocate_exact_size(vec2(list_w, footer_h), Sense::hover());
                if ui.is_rect_visible(fr) {
                    let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(fr).layout(
                        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                    ));
                    if props.history_loading {
                        fui.horizontal(|ui| {
                            ui.spinner();
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Loading more history…")
                                    .size(12.0)
                                    .color(pal.muted),
                            );
                        });
                    } else if props.history_load_failed {
                        fui.label(
                            RichText::new("Couldn't load more history.")
                                .size(12.0)
                                .color(pal.muted),
                        );
                    } else if !props.history_has_next {
                        fui.label(RichText::new("End of history").size(12.0).color(pal.muted));
                    }
                }
            });

            // Automatic infinite scroll when within 420 logical px of the bottom.
            let remaining =
                out.content_size.y - (out.state.clamped_offset().y + out.inner_rect.height());
            let auto_key = (form.history_query.clone(), props.history_next_offset);
            if remaining <= design::HISTORY_AUTO_LOAD_PX
                && props.history_has_next
                && !props.history_loading
                && !props.history_load_failed
                && state.last_auto_key.as_ref() != Some(&auto_key)
            {
                state.last_auto_key = Some(auto_key);
                acts.push(UiAction::QueryHistory {
                    query: form.history_query.clone(),
                    offset: props.history_next_offset,
                });
            }
        }
    }

    if let Some(menu) = state.menu.clone() {
        draw_local_history_menu(ui.ctx(), &menu, &mut state, now);
    }
    if let Some(dialog) = state.dialog {
        draw_local_history_dialog(ui.ctx(), dialog, form, &pal, &mut state, acts);
    }
    ui.ctx().data_mut(|d| d.insert_temp(state_id, state));
}

fn draw_search_history_panel(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    state: &mut LocalHistoryUiState,
    pal: &HistoryPalette,
    acts: &mut Vec<UiAction>,
) {
    let w = ui.available_width().max(180.0);
    let chev_t = design::timed_bool(
        ui,
        egui::Id::unique("fp45d7a-search-hist-chev"),
        state.search_open,
        design::SHELL_POPUP_ANIM_SECS,
    );
    egui::Frame::NONE
        .fill(pal.surface)
        .stroke(Stroke::new(1.0, pal.surface_stroke))
        .corner_radius(CornerRadius::same(11))
        .show(ui, |ui| {
            ui.set_width(w);
            let (hdr_rect, hdr_resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
            hdr_resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Local search history")
            });
            if hdr_resp.hovered() {
                ui.painter()
                    .rect_filled(hdr_rect, CornerRadius::same(11), pal.chip_hover);
            }
            let p = ui.painter();
            paint_glyph(
                p,
                HGlyph::Search,
                pos2(hdr_rect.left() + 22.0, hdr_rect.center().y),
                16.0,
                pal.muted,
            );
            let label_g = p.layout_no_wrap(
                "Local search history".to_owned(),
                FontId::proportional(14.0),
                pal.text,
            );
            let tx = hdr_rect.left() + 38.0;
            let count_x = tx + label_g.size().x + 8.0;
            p.galley(
                pos2(tx, hdr_rect.center().y - label_g.size().y * 0.5),
                label_g,
                pal.text,
            );
            p.text(
                pos2(count_x, hdr_rect.center().y),
                Align2::LEFT_CENTER,
                props.search_history.len().to_string(),
                FontId::proportional(12.0),
                pal.muted,
            );
            // Rotating chevron indicator.
            let cc = pos2(hdr_rect.right() - 22.0, hdr_rect.center().y);
            let sign = 1.0 - 2.0 * chev_t;
            let st = Stroke::new(1.6, pal.muted);
            p.line_segment(
                [cc + vec2(-4.5, -2.0 * sign), cc + vec2(0.0, 2.5 * sign)],
                st,
            );
            p.line_segment(
                [cc + vec2(0.0, 2.5 * sign), cc + vec2(4.5, -2.0 * sign)],
                st,
            );
            if hdr_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                state.search_open = !state.search_open;
            }

            if state.search_open {
                let div_y = hdr_rect.bottom();
                ui.painter().line_segment(
                    [pos2(hdr_rect.left(), div_y), pos2(hdr_rect.right(), div_y)],
                    Stroke::new(1.0, pal.surface_stroke),
                );
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width((w - 28.0).max(120.0));
                        if props.search_history.is_empty() {
                            ui.label(
                                RichText::new("No local searches.")
                                    .size(13.0)
                                    .color(pal.muted),
                            );
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                                for item in props.search_history {
                                    egui::Frame::NONE
                                        .fill(pal.chip_bg)
                                        .stroke(Stroke::new(1.0, pal.chip_stroke))
                                        .corner_radius(CornerRadius::same(18))
                                        .inner_margin(egui::Margin::symmetric(4, 2))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 2.0;
                                                let phrase = ui.add(
                                                    egui::Button::new(
                                                        RichText::new(&item.query)
                                                            .size(13.0)
                                                            .color(pal.text),
                                                    )
                                                    .frame(false)
                                                    .corner_radius(CornerRadius::same(14)),
                                                );
                                                if phrase
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    acts.push(UiAction::SubmitSearch(
                                                        item.query.clone(),
                                                    ));
                                                }
                                                let rem = draw_icon_btn(
                                                    ui,
                                                    ("fp45d7a-rm-search", &item.query),
                                                    HGlyph::Close,
                                                    &format!("Remove {}", item.query),
                                                    26.0,
                                                    false,
                                                    pal,
                                                );
                                                if rem.clicked() {
                                                    acts.push(UiAction::DeleteSearchEntry(
                                                        item.query.clone(),
                                                    ));
                                                }
                                            });
                                        });
                                }
                            });
                            ui.add_space(10.0);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if draw_button(
                                        ui,
                                        "Clear searches",
                                        Some(HGlyph::Trash),
                                        false,
                                        false,
                                        true,
                                        pal,
                                    )
                                    .clicked()
                                    {
                                        state.dialog = Some(LocalHistoryDialog::ClearSearches);
                                    }
                                },
                            );
                        }
                    });
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_local_history_row(
    ui: &mut Ui,
    row_w: f32,
    metrics: HistoryRowMetrics,
    entry: &HistoryEntry,
    thumbs: &mut ThumbCache,
    pal: &HistoryPalette,
    state: &mut LocalHistoryUiState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let row_h = metrics.min_row_h;
    let (row_rect, row_resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::hover());
    if !ui.is_rect_visible(row_rect) {
        return;
    }
    let menu_open = state.menu.as_ref().is_some_and(|m| match &m.kind {
        LocalHistoryMenuKind::Row { video_id } => video_id == &entry.video_id,
        LocalHistoryMenuKind::Manage => false,
    });
    let hovered = ui.rect_contains_pointer(row_rect) || row_resp.hovered() || menu_open;
    let hover_t = design::timed_bool(
        ui,
        ui.make_persistent_id(("fp45d7a-lhist-row-h", &entry.video_id)),
        hovered,
        design::SHELL_HOVER_SECS,
    );
    if hover_t > 0.01 {
        ui.painter().rect_filled(
            row_rect,
            CornerRadius::same(design::HISTORY_ROW_RADIUS as u8),
            pal.row_hover.gamma_multiply(hover_t),
        );
    }

    let pad = metrics.pad;
    let thumb_rect = Rect::from_min_size(
        pos2(
            row_rect.left() + pad,
            row_rect.center().y - metrics.thumb_h * 0.5,
        ),
        vec2(metrics.thumb_w, metrics.thumb_h),
    );
    let dots_rect = Rect::from_center_size(
        pos2(
            row_rect.right() - pad - metrics.dots_size * 0.5,
            row_rect.center().y,
        ),
        vec2(metrics.dots_size, metrics.dots_size),
    );
    let text_left = thumb_rect.right() + metrics.text_gap;
    let text_right = (dots_rect.left() - metrics.text_gap).max(text_left + 40.0);
    let text_rect = Rect::from_min_max(
        pos2(text_left, row_rect.top() + pad),
        pos2(text_right, row_rect.bottom() - pad),
    );

    let thumb_resp = ui.interact(
        thumb_rect,
        ui.make_persistent_id(("fp45d7a-lhist-th", &entry.video_id)),
        Sense::click(),
    );
    let text_resp = ui.interact(
        text_rect,
        ui.make_persistent_id(("fp45d7a-lhist-tx", &entry.video_id)),
        Sense::click(),
    );
    let open_label = format!("Open {}", entry.title);
    thumb_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &open_label));
    text_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &entry.title));

    let dur_txt = (entry.duration_secs.is_finite() && entry.duration_secs > 0.0)
        .then(|| fmt_time(entry.duration_secs));
    let pct = history_progress_ratio(entry);
    draw_thumb(
        ui,
        thumbs,
        thumb_rect,
        &entry.thumb_url,
        dur_txt.as_deref(),
        false,
        (pct > 0.0).then_some(pct),
        pal,
    );

    // Title (up to 2 lines), channel name, and real watch status/count metadata.
    let p = ui.painter();
    let max_text_w = text_rect.width().max(40.0);
    let title_str = if entry.title.is_empty() {
        entry.video_id.as_str()
    } else {
        entry.title.as_str()
    };
    let mut title_job = egui::text::LayoutJob::single_section(
        title_str.to_owned(),
        egui::TextFormat {
            font_id: FontId::proportional(metrics.title_size),
            color: pal.text,
            line_height: Some((metrics.title_size * 1.3).round()),
            ..Default::default()
        },
    );
    title_job.wrap = egui::text::TextWrapping {
        max_width: max_text_w,
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let title_g = p.layout_job(title_job);

    let ch_g = (!entry.channel_name.trim().is_empty()).then(|| {
        let mut job = egui::text::LayoutJob::single_section(
            entry.channel_name.clone(),
            egui::TextFormat {
                font_id: FontId::proportional(metrics.meta_size),
                color: pal.muted,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: max_text_w,
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        p.layout_job(job)
    });

    let status_txt = if entry.completed {
        "Watched".to_owned()
    } else if entry.position_secs.is_finite()
        && entry.position_secs >= 1.0
        && entry.duration_secs.is_finite()
        && entry.duration_secs > 0.0
    {
        format!(
            "{} / {}",
            fmt_time(entry.position_secs),
            fmt_time(entry.duration_secs)
        )
    } else if entry.duration_secs.is_finite() && entry.duration_secs > 0.0 {
        fmt_time(entry.duration_secs)
    } else {
        String::new()
    };
    let count_txt = if entry.watch_count > 0 {
        format!("{}× watched", entry.watch_count)
    } else {
        String::new()
    };
    let detail_str = match (status_txt.is_empty(), count_txt.is_empty()) {
        (false, false) => format!("{status_txt}  ·  {count_txt}"),
        (false, true) => status_txt.clone(),
        (true, false) => count_txt,
        (true, true) => String::new(),
    };
    let check_lead = if entry.completed { 18.0 } else { 0.0 };
    let detail_g = (!detail_str.is_empty()).then(|| {
        let mut job = egui::text::LayoutJob::single_section(
            detail_str,
            egui::TextFormat {
                font_id: FontId::proportional(metrics.meta_size),
                color: pal.muted,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: (max_text_w - check_lead).max(20.0),
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        p.layout_job(job)
    });

    let block_h = title_g.size().y
        + ch_g.as_ref().map_or(0.0, |g| 5.0 + g.size().y)
        + detail_g.as_ref().map_or(0.0, |g| 5.0 + g.size().y);
    // D4B.1: top-anchor the block to the thumbnail for the responsive library
    // list geometry instead of vertically centering it in the row (the title
    // must stay near the top of the thumbnail at every window width).
    let mut y = design::library_text_block_top(&metrics, row_rect, thumb_rect, block_h);
    let title_h = title_g.size().y;
    p.galley(pos2(text_rect.left(), y), title_g, pal.text);
    y += title_h;
    if let Some(ch_g) = ch_g {
        y += 5.0;
        let ch_h = ch_g.size().y;
        p.galley(pos2(text_rect.left(), y), ch_g, pal.muted);
        y += ch_h;
    }
    if let Some(detail_g) = detail_g {
        y += 5.0;
        let dh = detail_g.size().y;
        if entry.completed {
            paint_glyph(
                p,
                HGlyph::Check,
                pos2(text_rect.left() + 7.0, y + dh * 0.5),
                14.0,
                pal.check_fg,
            );
        }
        p.galley(pos2(text_rect.left() + check_lead, y), detail_g, pal.muted);
    }

    // Use `new_child` (never `scope_builder`) so the parent ScrollArea cursor never rewinds.
    let mut dots_ui = ui.new_child(egui::UiBuilder::new().max_rect(dots_rect));
    let dots_resp = draw_icon_btn(
        &mut dots_ui,
        ("fp45d7a-lhist-dots", &entry.video_id),
        HGlyph::Dots,
        &format!("More actions for {}", entry.title),
        metrics.dots_size,
        menu_open,
        pal,
    );
    if dots_resp.clicked() {
        if menu_open {
            state.menu = None;
        } else {
            state.menu = Some(LocalHistoryMenu {
                anchor: dots_resp.rect,
                opened_at: now,
                kind: LocalHistoryMenuKind::Row {
                    video_id: entry.video_id.clone(),
                },
            });
        }
    }

    if thumb_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        || text_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        state.menu = None;
        acts.push(UiAction::OpenWatch(entry.video_id.clone()));
    }
}

fn draw_local_history_menu(
    ctx: &egui::Context,
    menu: &LocalHistoryMenu,
    state: &mut LocalHistoryUiState,
    now: f64,
) {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.menu = None;
        return;
    }
    let enter_t = popup_enter_t(ctx, menu.opened_at, now);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let pop_w = design::HISTORY_MENU_W.min((screen.width() - 16.0).max(160.0));
    let pos_x = (menu.anchor.right() - pop_w).clamp(
        screen.left() + 8.0,
        (screen.right() - pop_w - 8.0).max(screen.left() + 8.0),
    );
    let est_h = match menu.kind {
        LocalHistoryMenuKind::Manage => 88.0,
        LocalHistoryMenuKind::Row { .. } => 50.0,
    };
    let base_y = if menu.anchor.bottom() + 6.0 + est_h > screen.bottom() - 8.0 {
        (menu.anchor.top() - est_h - 6.0).max(screen.top() + 8.0)
    } else {
        menu.anchor.bottom() + 6.0
    };
    let pos_y = base_y + (1.0 - enter_t) * 4.0;

    let dark = ctx.global_style().visuals.dark_mode;
    let pp = design::PopupPalette::for_theme(dark);
    let mut pending_dialog = None;
    let mut remove_video_id = None;
    let mut popup_rect = Rect::NOTHING;
    egui::Area::new(egui::Id::unique("fp45d7a-local-history-menu"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos2(pos_x, pos_y))
        .show(ctx, |ui| {
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(fade(design::shell_popup_bg(dark)))
                .stroke(Stroke::new(
                    1.0,
                    fade(if dark {
                        Color32::from_rgb(0x41, 0x43, 0x4B)
                    } else {
                        pp.border
                    }),
                ))
                .corner_radius(CornerRadius::same(design::HISTORY_MENU_RADIUS as u8))
                .shadow(egui::Shadow {
                    offset: [0, 13],
                    blur: 32,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(170)),
                })
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    let iw = pop_w - 10.0;
                    ui.set_width(iw);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    match &menu.kind {
                        LocalHistoryMenuKind::Manage => {
                            if draw_menu_item(ui, iw, HGlyph::Clock, "Delete recent history", false)
                            {
                                pending_dialog = Some(LocalHistoryDialog::DeleteRecent);
                            }
                            if draw_menu_item(
                                ui,
                                iw,
                                HGlyph::Trash,
                                "Clear all watch history",
                                true,
                            ) {
                                pending_dialog = Some(LocalHistoryDialog::ClearAll);
                            }
                        }
                        LocalHistoryMenuKind::Row { video_id } => {
                            if draw_menu_item(
                                ui,
                                iw,
                                HGlyph::Trash,
                                "Remove from local history",
                                true,
                            ) {
                                remove_video_id = Some(video_id.clone());
                            }
                        }
                    }
                });
            popup_rect = frame.response.rect;
        });

    if let Some(dialog) = pending_dialog {
        state.menu = None;
        state.dialog = Some(dialog);
        return;
    }
    if let Some(vid) = remove_video_id {
        state.menu = None;
        // Dispatch via a temporary queue so callers outside `acts` cannot forget.
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::unique("fp45d7a-pending-row-delete"), vid);
        });
        return;
    }
    let outside = design::scrolled_outside(ctx, popup_rect)
        || ctx.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer
                    .press_origin()
                    .is_some_and(|p| !popup_rect.contains(p) && !menu.anchor.contains(p))
        });
    if outside {
        state.menu = None;
    }
}

fn draw_local_history_dialog(
    ctx: &egui::Context,
    dialog: LocalHistoryDialog,
    form: &mut LibraryFormState,
    pal: &HistoryPalette,
    state: &mut LocalHistoryUiState,
    acts: &mut Vec<UiAction>,
) {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.dialog = None;
        return;
    }
    let (title, body, confirm_label) = match dialog {
        LocalHistoryDialog::DeleteRecent => (
            "Delete recent local history?",
            "Only watch history from this device and profile will be affected. This cannot be undone.",
            "Delete",
        ),
        LocalHistoryDialog::ClearAll => (
            "Clear all local watch history?",
            "This cannot be undone. Search history and Google account history are unaffected.",
            "Delete",
        ),
        LocalHistoryDialog::ClearSearches => (
            "Clear local search history?",
            "Only saved local search terms will be deleted. Watch history remains unchanged.",
            "Delete",
        ),
    };
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("fp45d7a-local-history-dialog-bg"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (_, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(150));
            if bg_resp.clicked() {
                state.dialog = None;
            }
        });

    let dw = 410.0_f32.min((screen.width() - 24.0).max(240.0));
    let mut close = false;
    egui::Area::new(egui::Id::unique("fp45d7a-local-history-dialog"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(pal.dialog_bg)
                .stroke(Stroke::new(1.0, pal.surface_stroke))
                .corner_radius(CornerRadius::same(14))
                .shadow(egui::Shadow {
                    offset: [0, 16],
                    blur: 48,
                    spread: 0,
                    color: Color32::from_black_alpha(190),
                })
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    ui.set_width((dw - 40.0).max(200.0));
                    ui.label(RichText::new(title).size(19.0).strong().color(pal.text));
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(RichText::new(body).size(13.0).color(pal.muted)).wrap(),
                    );
                    if dialog == LocalHistoryDialog::DeleteRecent {
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Last number of days")
                                    .size(13.0)
                                    .color(pal.text),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut form.clear_days_input)
                                            .range(1..=3650)
                                            .suffix(" d"),
                                    );
                                },
                            );
                        });
                    }
                    ui.add_space(18.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let valid_days = dialog != LocalHistoryDialog::DeleteRecent
                            || (1..=3650).contains(&form.clear_days_input);
                        if draw_button(ui, confirm_label, None, false, true, valid_days, pal)
                            .clicked()
                        {
                            match dialog {
                                LocalHistoryDialog::DeleteRecent => {
                                    acts.push(UiAction::DeleteHistoryRangeDays(
                                        form.clear_days_input.clamp(1, 3650),
                                    ));
                                }
                                LocalHistoryDialog::ClearAll => {
                                    acts.push(UiAction::ClearAllHistory);
                                }
                                LocalHistoryDialog::ClearSearches => {
                                    acts.push(UiAction::ClearSearchHistory);
                                }
                            }
                            close = true;
                        }
                        ui.add_space(8.0);
                        if draw_button(ui, "Cancel", None, false, false, true, pal).clicked() {
                            close = true;
                        }
                    });
                });
        });
    if close {
        state.dialog = None;
    }
}

/// Drains any queued local-history row deletion triggered inside the floating menu overlay.
pub(super) fn drain_pending_local_history_action(ctx: &egui::Context, acts: &mut Vec<UiAction>) {
    let id = egui::Id::unique("fp45d7a-pending-row-delete");
    if let Some(video_id) = ctx.data_mut(|d| {
        let v = d.get_temp::<String>(id);
        if v.is_some() {
            d.remove::<String>(id);
        }
        v
    }) {
        acts.push(UiAction::DeleteHistoryEntry(video_id));
    }
}

/// Account watch history (`BrowseTab::History`) using the approved list styling while preserving
/// existing auth, ordering, card actions, continuation, and complete separation from local history.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_account_history_page(
    ui: &mut Ui,
    signed_in: bool,
    signing_in: bool,
    feed_note: Option<&str>,
    loading: bool,
    cards: &[VideoCard],
    topic_chips: &[ChipOption],
    continuation: Option<&str>,
    in_flight: bool,
    pagination_failed: bool,
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let pal = history_palette(ui);
    let appear = design::timed_appear(
        ui,
        egui::Id::unique("fp45d7a-account-history-appear"),
        design::PLAYLIST_APPEAR_SECS,
    );
    if appear < 1.0 {
        ui.set_opacity(appear);
    }

    let outer_rect = ui.available_rect_before_wrap();
    let outer_w = outer_rect.width().max(180.0);
    let col_w = outer_w.min(design::HISTORY_MAX_WIDTH);
    let side_pad = ((outer_w - col_w) * 0.5).max(0.0);
    let col_rect = Rect::from_min_max(
        pos2(outer_rect.left() + side_pad, outer_rect.top()),
        pos2(outer_rect.left() + side_pad + col_w, outer_rect.bottom()),
    );
    ui.allocate_space(outer_rect.size());
    {
        let mut col_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(col_rect)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        let ui = &mut col_ui;
        ui.set_width(col_w);
        draw_page_heading(
            ui,
            "History",
            "Watch history from your signed-in Google account.",
            false,
            feed_note,
            &pal,
        );

        if !signed_in {
            let sign_in_btn = if signing_in {
                None
            } else {
                Some(("Sign in with Google", true))
            };
            if draw_empty_state(
                ui,
                HGlyph::User,
                "Sign in to view account history",
                "Local history is available without signing in.",
                sign_in_btn,
                signing_in,
                &pal,
            ) {
                acts.push(UiAction::SignIn);
            }
            return;
        }

        if !topic_chips.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for chip in topic_chips {
                    if ui
                        .add_enabled(
                            !loading,
                            egui::Button::selectable(chip.selected, &chip.title),
                        )
                        .clicked()
                        && !chip.selected
                    {
                        acts.push(UiAction::ApplyChip(chip.clone()));
                    }
                }
            });
            ui.add_space(12.0);
        }

        let list_w = ui.available_width().max(180.0);
        let metrics = design::library_list_metrics(outer_w);
        if loading && cards.is_empty() {
            for _ in 0..4 {
                draw_skeleton_row(ui, list_w, metrics, &pal);
                ui.add_space(design::HISTORY_ROW_GAP);
            }
            return;
        }
        if cards.is_empty() {
            draw_empty_state(
                ui,
                HGlyph::Clock,
                "No account history",
                "Your account history is empty.",
                None,
                false,
                &pal,
            );
            return;
        }

        let stride = metrics.min_row_h + design::HISTORY_ROW_GAP;
        let mut scroll = ScrollArea::vertical()
            .id_salt("account-history-scroll")
            .auto_shrink([false, false]);
        if let Some(y) = pending_scroll_y {
            scroll = scroll.vertical_scroll_offset(y.max(0.0));
        }
        let out = scroll.show_viewport(ui, |ui, viewport| {
            ui.set_width(list_w);
            ui.spacing_mut().item_spacing.y = 0.0;
            let total_h = cards.len() as f32 * stride;
            let first = ((viewport.min.y - 40.0).max(0.0) / stride).floor() as usize;
            let first = first.min(cards.len());
            let end =
                (((viewport.max.y + 40.0).max(0.0) / stride).ceil() as usize).min(cards.len());
            if first > 0 {
                ui.allocate_exact_size(vec2(list_w, first as f32 * stride), Sense::hover());
            }
            for card in &cards[first..end] {
                draw_account_history_row(ui, list_w, metrics, card, card_ctx, thumbs, &pal, acts);
                ui.allocate_exact_size(vec2(list_w, design::HISTORY_ROW_GAP), Sense::hover());
            }
            if end < cards.len() {
                let rem = (total_h - end as f32 * stride).max(0.0);
                if rem > 0.0 {
                    ui.allocate_exact_size(vec2(list_w, rem), Sense::hover());
                }
            }
            if loading || pagination_failed {
                let (fr, _) = ui.allocate_exact_size(vec2(list_w, 48.0), Sense::hover());
                if ui.is_rect_visible(fr) {
                    let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(fr).layout(
                        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                    ));
                    if loading {
                        fui.horizontal(|ui| {
                            ui.spinner();
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Loading more history…")
                                    .size(12.0)
                                    .color(pal.muted),
                            );
                        });
                    } else {
                        fui.label(
                            RichText::new("Couldn't load more history.")
                                .size(12.0)
                                .color(pal.muted),
                        );
                    }
                }
            }
        });

        let offset_y = out.state.clamped_offset().y;
        *scroll_y = offset_y;
        let remaining = out.content_size.y - (offset_y + out.inner_rect.height());
        if let Some(tok) = continuation
            && !pagination_failed
            && !loading
            && !in_flight
            && remaining <= design::HISTORY_AUTO_LOAD_PX
        {
            let auto_id = egui::Id::unique("fp45d7a-account-hist-auto");
            let now = ui.input(|i| i.time);
            let prev = ui.ctx().data(|d| d.get_temp::<(String, f64)>(auto_id));
            let cooled_down = prev
                .as_ref()
                .is_none_or(|(last, at)| last != tok || (now - *at) >= 2.0);
            if cooled_down {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(auto_id, (tok.to_owned(), now)));
                acts.push(UiAction::LoadMoreBrowse);
            }
        }
    }
}

fn draw_skeleton_row(ui: &mut Ui, row_w: f32, metrics: HistoryRowMetrics, pal: &HistoryPalette) {
    let (row_rect, _) = ui.allocate_exact_size(vec2(row_w, metrics.min_row_h), Sense::hover());
    if !ui.is_rect_visible(row_rect) {
        return;
    }
    let thumb_rect = Rect::from_min_size(
        pos2(
            row_rect.left() + metrics.pad,
            row_rect.center().y - metrics.thumb_h * 0.5,
        ),
        vec2(metrics.thumb_w, metrics.thumb_h),
    );
    let p = ui.painter();
    p.rect_filled(
        thumb_rect,
        CornerRadius::same(design::HISTORY_THUMB_RADIUS as u8),
        pal.thumb_bg,
    );
    let tx = thumb_rect.right() + metrics.text_gap;
    let avail = (row_rect.right() - tx - metrics.dots_size - metrics.pad * 2.0).max(40.0);
    let line1_y = if metrics.top_align_text {
        // D4B.1: keep the placeholder text lines top-anchored to the thumbnail,
        // matching the rows they stand in for.
        thumb_rect.top() + design::LIBRARY_LIST_TEXT_TOP_OFFSET
    } else {
        row_rect.center().y - 16.0
    };
    let line1 = Rect::from_min_size(pos2(tx, line1_y), vec2(avail.min(360.0), 12.0));
    let line2 = Rect::from_min_size(
        pos2(tx, line1_y + 22.0),
        vec2((avail * 0.55).min(170.0), 10.0),
    );
    p.rect_filled(line1, CornerRadius::same(6), pal.thumb_bg);
    p.rect_filled(line2, CornerRadius::same(5), pal.thumb_bg);
}

#[allow(clippy::too_many_arguments)]
fn draw_account_history_row(
    ui: &mut Ui,
    row_w: f32,
    metrics: HistoryRowMetrics,
    card: &VideoCard,
    card_ctx: &CardViewCtx<'_>,
    thumbs: &mut ThumbCache,
    pal: &HistoryPalette,
    acts: &mut Vec<UiAction>,
) {
    let row_h = metrics.min_row_h;
    let (row_rect, row_resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::hover());
    if !ui.is_rect_visible(row_rect) {
        return;
    }
    let menu_open = card_menu_open_for(ui.ctx(), "account-history", &card.id);
    let hovered = ui.rect_contains_pointer(row_rect) || row_resp.hovered() || menu_open;
    let hover_t = design::timed_bool(
        ui,
        ui.make_persistent_id(("fp45d7a-ahist-row-h", &card.id)),
        hovered,
        design::SHELL_HOVER_SECS,
    );
    if hover_t > 0.01 {
        ui.painter().rect_filled(
            row_rect,
            CornerRadius::same(design::HISTORY_ROW_RADIUS as u8),
            pal.row_hover.gamma_multiply(hover_t),
        );
    }

    let pad = metrics.pad;
    let thumb_rect = Rect::from_min_size(
        pos2(
            row_rect.left() + pad,
            row_rect.center().y - metrics.thumb_h * 0.5,
        ),
        vec2(metrics.thumb_w, metrics.thumb_h),
    );
    let dots_rect = Rect::from_center_size(
        pos2(
            row_rect.right() - pad - metrics.dots_size * 0.5,
            row_rect.center().y,
        ),
        vec2(metrics.dots_size, metrics.dots_size),
    );
    let text_left = thumb_rect.right() + metrics.text_gap;
    let text_right = (dots_rect.left() - metrics.text_gap).max(text_left + 40.0);
    let text_rect = Rect::from_min_max(
        pos2(text_left, row_rect.top() + pad),
        pos2(text_right, row_rect.bottom() - pad),
    );

    let clickable = !card.unavailable && !card.id.is_empty();
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let thumb_resp = ui.interact(
        thumb_rect,
        ui.make_persistent_id(("fp45d7a-ahist-th", &card.id)),
        sense,
    );
    let text_resp = ui.interact(
        text_rect,
        ui.make_persistent_id(("fp45d7a-ahist-tx", &card.id)),
        sense,
    );
    let open_label = format!("Open {}", card.title);
    thumb_resp
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, clickable, &open_label));
    text_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, clickable, &card.title));

    let badge = if card.is_live {
        Some("LIVE")
    } else if card.is_upcoming {
        Some("UPCOMING")
    } else if !card.duration.is_empty() {
        Some(card.duration.as_str())
    } else if card.is_short {
        Some("SHORT")
    } else {
        None
    };
    // Account history intentionally omits local progress bars, watch dates, and counts.
    draw_thumb(
        ui,
        thumbs,
        thumb_rect,
        &card.thumbnail_url,
        badge,
        card.is_live,
        None,
        pal,
    );

    let p = ui.painter();
    let max_text_w = text_rect.width().max(40.0);
    let mut title_job = egui::text::LayoutJob::single_section(
        card.title.clone(),
        egui::TextFormat {
            font_id: FontId::proportional(metrics.title_size),
            color: if card.unavailable {
                pal.muted
            } else {
                pal.text
            },
            line_height: Some((metrics.title_size * 1.3).round()),
            ..Default::default()
        },
    );
    title_job.wrap = egui::text::TextWrapping {
        max_width: max_text_w,
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let title_g = p.layout_job(title_job);
    let ch_g = (!card.channel.trim().is_empty()).then(|| {
        let mut job = egui::text::LayoutJob::single_section(
            card.channel.clone(),
            egui::TextFormat {
                font_id: FontId::proportional(metrics.meta_size),
                color: pal.muted,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: max_text_w,
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        p.layout_job(job)
    });
    let meta_g = (!card.meta.trim().is_empty()).then(|| {
        let mut job = egui::text::LayoutJob::single_section(
            card.meta.clone(),
            egui::TextFormat {
                font_id: FontId::proportional(metrics.meta_size),
                color: pal.muted,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: max_text_w,
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        p.layout_job(job)
    });

    let block_h = title_g.size().y
        + ch_g.as_ref().map_or(0.0, |g| 5.0 + g.size().y)
        + meta_g.as_ref().map_or(0.0, |g| 5.0 + g.size().y);
    let mut y = design::library_text_block_top(&metrics, row_rect, thumb_rect, block_h);
    let th = title_g.size().y;
    p.galley(pos2(text_rect.left(), y), title_g, pal.text);
    y += th;
    if let Some(ch_g) = ch_g {
        y += 5.0;
        let ch_h = ch_g.size().y;
        p.galley(pos2(text_rect.left(), y), ch_g, pal.muted);
        y += ch_h;
    }
    if let Some(meta_g) = meta_g {
        y += 5.0;
        p.galley(pos2(text_rect.left(), y), meta_g, pal.muted);
    }

    if clickable {
        let mut dots_ui = ui.new_child(egui::UiBuilder::new().max_rect(dots_rect));
        let dots_resp = draw_icon_btn(
            &mut dots_ui,
            ("fp45d7a-ahist-dots", &card.id),
            HGlyph::Dots,
            &format!("More actions for {}", card.title),
            metrics.dots_size,
            menu_open,
            pal,
        );
        if dots_resp.clicked() {
            open_card_menu(ui.ctx(), card, dots_resp.rect, None, "account-history");
        }
        video_context_menu(&thumb_resp, card, card_ctx, acts);
        video_context_menu(&text_resp, card, card_ctx, acts);
        if thumb_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            || text_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            acts.push(UiAction::OpenWatch(card.id.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::VideoCard;
    use crate::platform::PortableStatus;
    use crate::platform::events::PlatformCapabilities;
    use crate::storage::{AutoplayPolicy, GlobalConfig, SearchHistoryItem, StorageStats};
    use crate::ui::LibrarySection;
    use std::collections::HashSet;

    fn sample_entry(
        id: &str,
        title: &str,
        watched_at: i64,
        pos: f64,
        dur: f64,
        completed: bool,
    ) -> HistoryEntry {
        HistoryEntry {
            video_id: id.into(),
            channel_id: "UC0000000000000000000001".into(),
            title: title.into(),
            channel_name: "Channel".into(),
            thumb_url: String::new(),
            duration_secs: dur,
            position_secs: pos,
            progress: if dur > 0.0 { pos / dur } else { 0.0 },
            completed,
            last_watched_at: watched_at,
            watch_count: 1,
        }
    }

    #[test]
    fn date_grouping_labels_today_yesterday_calendar_and_omits_invalid() {
        let today = LocalDate::from_ymd(2026, 12, 24).unwrap();
        let day_secs = 86_400_i64;
        let t_today = days_from_civil(2026, 12, 24) * day_secs + 12 * 3600;
        let t_yest = t_today - day_secs;
        let t_old = t_today - 4 * day_secs;
        let entries = vec![
            sample_entry("vid00000001", "A", t_today, 10.0, 100.0, false),
            sample_entry("vid00000002", "B", t_today - 60, 100.0, 100.0, true),
            sample_entry("vid00000003", "C", t_yest, 0.0, 100.0, false),
            sample_entry("vid00000004", "D", 0, 0.0, 100.0, false),
            sample_entry("vid00000005", "E", -500, 0.0, 100.0, false),
            sample_entry("vid00000006", "F", t_old, 20.0, 100.0, false),
            sample_entry("vid00000007", "G", t_old, 25.0, 100.0, false),
        ];
        // Note: on Windows with non-UTC local offset, compare directly against resolved headings.
        let grouped = build_history_display_items(&entries, Some(today));
        let heading_count = grouped
            .iter()
            .filter(|i| matches!(i, HistoryDisplayItem::Heading(_)))
            .count();
        assert_eq!(
            heading_count, 3,
            "invalid timestamps must not fabricate headings"
        );
        assert_eq!(
            grouped
                .iter()
                .filter(|i| matches!(i, HistoryDisplayItem::Entry(_)))
                .count(),
            entries.len()
        );
        assert_eq!(format_date_heading(today, Some(today)), "Today");
        assert_eq!(
            format_date_heading(LocalDate::from_ymd(2026, 12, 23).unwrap(), Some(today)),
            "Yesterday"
        );
        assert_eq!(
            format_date_heading(LocalDate::from_ymd(2026, 12, 20).unwrap(), Some(today)),
            "Sunday, 20 December 2026"
        );
        assert!(local_date_from_unix(0).is_none());
        assert!(local_date_from_unix(-42).is_none());
    }

    #[test]
    fn progress_ratio_clamps_finite_values_and_honors_completion() {
        let mut e = sample_entry("vid00000001", "A", 1000, 50.0, 100.0, false);
        assert!((history_progress_ratio(&e) - 0.5).abs() < 0.001);
        e.progress = 1.8;
        assert_eq!(history_progress_ratio(&e), 1.0);
        e.progress = f64::NAN;
        e.position_secs = 25.0;
        assert!((history_progress_ratio(&e) - 0.25).abs() < 0.001);
        e.position_secs = 0.0;
        e.progress = -0.2;
        assert_eq!(history_progress_ratio(&e), 0.0);
        e.completed = true;
        assert_eq!(history_progress_ratio(&e), 1.0);
    }

    #[test]
    fn row_metrics_match_fp45d7a_breakpoints() {
        let wide = design::history_row_metrics(900.0);
        assert_eq!(
            (wide.thumb_w, wide.thumb_h, wide.min_row_h),
            (192.0, 108.0, 124.0)
        );
        assert_eq!(
            (wide.title_size, wide.meta_size, wide.text_gap),
            (16.0, 13.0, 16.0)
        );
        let mid = design::history_row_metrics(899.0);
        assert_eq!(
            (mid.thumb_w, mid.thumb_h, mid.min_row_h),
            (160.0, 90.0, 106.0)
        );
        let compact = design::history_row_metrics(599.0);
        assert_eq!(
            (compact.thumb_w, compact.thumb_h, compact.min_row_h),
            (112.0, 63.0, 80.0)
        );
        assert_eq!(
            (compact.title_size, compact.meta_size, compact.text_gap),
            (14.0, 12.0, 12.0)
        );
    }

    #[test]
    fn local_history_ui_has_no_pagination_buttons_and_triggers_auto_load_near_bottom() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Black, true);
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let now = days_from_civil(2026, 12, 24) * 86_400 + 12 * 3600;
        let items: Vec<HistoryEntry> = (0..12)
            .map(|i| {
                sample_entry(
                    &format!("vid{i:08}"),
                    &format!("Video {i}"),
                    now - i * 60,
                    30.0,
                    120.0,
                    false,
                )
            })
            .collect();
        let searches = vec![SearchHistoryItem {
            query: "rust gui".into(),
            searched_at: now,
        }];
        let props = LibraryPageProps {
            section: LibrarySection::History,
            downloads: None,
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
            default_video_quality: crate::streams::quality::QualityMode::Auto,
            default_shorts_quality: crate::streams::quality::QualityMode::Auto,
            ryd_enabled: false,
            dearrow_enabled: false,
            persist_queue: true,
            autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
            hide_shorts: false,
            hide_watched: false,
            hide_upcoming: false,
            blocked_channels: &[],
            blocked_keywords: &[],
            watched_ids: &watched,
            global_cfg: &cfg,
            history_items: &items,
            history_has_next: true,
            history_loading: false,
            history_load_failed: false,
            history_next_offset: 12,
            search_history: &searches,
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
            stats: &stats,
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
            portable_status: &portable,
            update_status: None,
            checking_updates: false,
        };
        let mut form = LibraryFormState::default();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 3000.0))),
                ..Default::default()
            },
            |ui| {
                draw_local_history_section(ui, &props, &mut form, &mut thumbs, &mut acts);
                drain_pending_local_history_action(ui.ctx(), &mut acts);
            },
        );
        out.textures_delta.clear();
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 3000.0))),
                ..Default::default()
            },
            |ui| {
                draw_local_history_section(ui, &props, &mut form, &mut thumbs, &mut acts);
                drain_pending_local_history_action(ui.ctx(), &mut acts);
            },
        );
        out2.textures_delta.clear();
        let mut labels = Vec::new();
        if let Some(u) = &out2.platform_output.accesskit_update {
            for (_, n) in &u.nodes {
                if let Some(l) = n.label() {
                    labels.push(l.to_owned());
                }
            }
        }
        assert!(
            labels
                .iter()
                .all(|l| l != "Previous" && l != "Next" && l != "Load More")
        );
        assert!(
            acts.iter().any(|a| matches!(
                a,
                UiAction::QueryHistory { query, offset: 12 } if query.is_empty()
            )),
            "expected auto-load near bottom, got {acts:?}"
        );
    }

    #[test]
    fn account_history_keeps_signed_out_gate_and_omits_local_controls() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let watched = HashSet::new();
        let card_ctx = CardViewCtx {
            playlists: &[],
            watched_ids: &watched,
            signed_in: false,
            remote_playlist_id: None,
            account_playlists: None,
            download_private: false,
            download_authorized: None,
            downloads_external_dir: "",
        };
        let mut scroll_y = 0.0;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                draw_account_history_page(
                    ui,
                    false,
                    false,
                    None,
                    false,
                    &[],
                    &[],
                    None,
                    false,
                    false,
                    &card_ctx,
                    &mut scroll_y,
                    None,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();
        let has_signin = out
            .platform_output
            .accesskit_update
            .as_ref()
            .is_some_and(|u| {
                u.nodes
                    .iter()
                    .any(|(_, n)| n.label() == Some("Sign in with Google"))
            });
        assert!(has_signin);
        let has_manage = out
            .platform_output
            .accesskit_update
            .as_ref()
            .is_some_and(|u| {
                u.nodes
                    .iter()
                    .any(|(_, n)| n.label() == Some("Manage history"))
            });
        assert!(
            !has_manage,
            "account history must not expose local history management"
        );

        // Signed-in with real card keeps clean order and omits Manage history.
        let card = VideoCard {
            id: "aqz-KE-bpKQ".into(),
            title: "Account Video".into(),
            channel: "Blender".into(),
            meta: "84K views · 3 weeks ago".into(),
            duration: "10:35".into(),
            ..Default::default()
        };
        let cards = vec![card];
        let card_ctx_in = CardViewCtx {
            playlists: &[],
            watched_ids: &watched,
            signed_in: true,
            remote_playlist_id: None,
            account_playlists: None,
            download_private: false,
            download_authorized: None,
            downloads_external_dir: "",
        };
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                draw_account_history_page(
                    ui,
                    true,
                    false,
                    None,
                    false,
                    &cards,
                    &[],
                    None,
                    false,
                    false,
                    &card_ctx_in,
                    &mut scroll_y,
                    None,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out2.textures_delta.clear();
        let has_video = out2
            .platform_output
            .accesskit_update
            .as_ref()
            .is_some_and(|u| {
                u.nodes
                    .iter()
                    .any(|(_, n)| n.label() == Some("Account Video"))
            });
        assert!(has_video);
    }

    #[test]
    fn history_thumbnail_cover_uv_crops_4_3_bars_and_preserves_16_9() {
        let uv_4_3 = crate::ui::cover_uv(vec2(480.0, 360.0), vec2(160.0, 90.0));
        assert!((uv_4_3.min.x - 0.0).abs() < 1e-4);
        assert!((uv_4_3.max.x - 1.0).abs() < 1e-4);
        assert!((uv_4_3.min.y - 0.125).abs() < 1e-4);
        assert!((uv_4_3.max.y - 0.875).abs() < 1e-4);

        let uv_16_9 = crate::ui::cover_uv(vec2(320.0, 180.0), vec2(160.0, 90.0));
        assert!((uv_16_9.min.x - 0.0).abs() < 1e-4);
        assert!((uv_16_9.max.x - 1.0).abs() < 1e-4);
        assert!((uv_16_9.min.y - 0.0).abs() < 1e-4);
        assert!((uv_16_9.max.y - 1.0).abs() < 1e-4);
    }

    fn has_rect_of_size(out: &egui::FullOutput, w: f32, h: f32) -> bool {
        out.shapes.iter().any(|cs| match &cs.shape {
            egui::Shape::Rect(r) => {
                (r.rect.width() - w).abs() < 0.5 && (r.rect.height() - h).abs() < 0.5
            }
            _ => false,
        })
    }

    #[test]
    fn history_pages_scale_thumbnails_responsively_from_narrow_to_maximized() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let now = days_from_civil(2026, 12, 24) * 86_400 + 12 * 3600;
        let items = vec![sample_entry(
            "vid00000001",
            "Local Entry",
            now,
            10.0,
            120.0,
            false,
        )];
        let props = LibraryPageProps {
            section: LibrarySection::History,
            downloads: None,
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
            default_video_quality: crate::streams::quality::QualityMode::Auto,
            default_shorts_quality: crate::streams::quality::QualityMode::Auto,
            ryd_enabled: false,
            dearrow_enabled: false,
            persist_queue: true,
            autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
            hide_shorts: false,
            hide_watched: false,
            hide_upcoming: false,
            blocked_channels: &[],
            blocked_keywords: &[],
            watched_ids: &watched,
            global_cfg: &cfg,
            history_items: &items,
            history_has_next: false,
            history_loading: false,
            history_load_failed: false,
            history_next_offset: 1,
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
            stats: &stats,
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
            portable_status: &portable,
            update_status: None,
            checking_updates: false,
        };
        let cards = vec![VideoCard {
            id: "acc00000001".into(),
            title: "Account Entry".into(),
            channel: "Channel".into(),
            duration: "03:00".into(),
            ..Default::default()
        }];
        let card_ctx = CardViewCtx {
            playlists: &[],
            watched_ids: &watched,
            signed_in: true,
            remote_playlist_id: None,
            account_playlists: None,
            download_private: false,
            download_authorized: None,
            downloads_external_dir: "",
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut form = LibraryFormState::default();
        let mut acts = Vec::new();
        let mut scroll_y = 0.0;

        for (w, tw, th) in [(500.0, 112.0, 63.0), (1696.0, 384.0, 216.0)] {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(w, 900.0));
            let mut out_loc = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    draw_local_history_section(ui, &props, &mut form, &mut thumbs, &mut acts);
                },
            );
            out_loc.textures_delta.clear();
            assert!(
                has_rect_of_size(&out_loc, tw, th),
                "Local History missing {tw}x{th} at width {w}"
            );

            let mut out_acc = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    draw_account_history_page(
                        ui,
                        true,
                        false,
                        None,
                        false,
                        &cards,
                        &[],
                        None,
                        false,
                        false,
                        &card_ctx,
                        &mut scroll_y,
                        None,
                        &mut thumbs,
                        &mut acts,
                    );
                },
            );
            out_acc.textures_delta.clear();
            assert!(
                has_rect_of_size(&out_acc, tw, th),
                "Account History missing {tw}x{th} at width {w}"
            );
        }
    }

    /// D4B.1 test helper: the largest 16:9 `Rect` shape in the output is the row
    /// thumbnail (no other element in these lists paints a 16:9 rect this tall).
    fn d4b1_first_thumbnail(out: &egui::FullOutput) -> Option<Rect> {
        out.shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Rect(r) => {
                    let w = r.rect.width();
                    let h = r.rect.height();
                    if h >= 45.0 && (w / h - 16.0 / 9.0).abs() < 0.02 {
                        Some(r.rect)
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .max_by(|a, b| a.height().partial_cmp(&b.height()).unwrap())
    }

    /// D4B.1 test helper: `(y, height)` of every text galley painted in the row's
    /// text column below the given thumbnail, sorted top to bottom.
    fn d4b1_row_text_block(out: &egui::FullOutput, thumb: &Rect) -> Vec<(f32, f32)> {
        let mut texts: Vec<(f32, f32)> = out
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Text(t)
                    if t.pos.x > thumb.right() + 2.0
                        && t.pos.y >= thumb.top() - 1.0
                        && t.pos.y <= thumb.top() + 130.0 =>
                {
                    Some((t.pos.y, t.galley.size().y))
                }
                _ => None,
            })
            .collect();
        texts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        texts
    }

    #[test]
    fn d4b1_history_rows_top_align_title_and_stack_metadata_below() {
        // D4B.1 (B1–B4): Local History and Account History titles stay top-aligned
        // with their thumbnail (4–8 px offset) at narrow, intermediate and
        // maximized window widths, with metadata stacked below the title.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let now = days_from_civil(2026, 12, 24) * 86_400 + 12 * 3600;
        let items = vec![sample_entry(
            "vid00000001",
            "Local Entry",
            now,
            10.0,
            120.0,
            false,
        )];
        let props = LibraryPageProps {
            section: LibrarySection::History,
            downloads: None,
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
            default_video_quality: crate::streams::quality::QualityMode::Auto,
            default_shorts_quality: crate::streams::quality::QualityMode::Auto,
            ryd_enabled: false,
            dearrow_enabled: false,
            persist_queue: true,
            autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
            hide_shorts: false,
            hide_watched: false,
            hide_upcoming: false,
            blocked_channels: &[],
            blocked_keywords: &[],
            watched_ids: &watched,
            global_cfg: &cfg,
            history_items: &items,
            history_has_next: false,
            history_loading: false,
            history_load_failed: false,
            history_next_offset: 1,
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
            stats: &stats,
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
            portable_status: &portable,
            update_status: None,
            checking_updates: false,
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut form = LibraryFormState::default();
        let mut acts = Vec::new();

        let cards = vec![VideoCard {
            id: "acc00000001".into(),
            title: "Account Entry".into(),
            channel: "Channel".into(),
            duration: "03:00".into(),
            ..Default::default()
        }];
        let card_ctx = CardViewCtx {
            watched_ids: &watched,
            signed_in: true,
            ..Default::default()
        };
        let mut scroll_y = 0.0;

        for w in [500.0, 800.0, 1696.0] {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(w, 3000.0));
            let mut out_loc = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    draw_local_history_section(ui, &props, &mut form, &mut thumbs, &mut acts);
                },
            );
            out_loc.textures_delta.clear();
            let thumb = d4b1_first_thumbnail(&out_loc)
                .unwrap_or_else(|| panic!("Local History thumbnail missing at width {w}"));
            let texts = d4b1_row_text_block(&out_loc, &thumb);
            assert!(
                texts.len() >= 3,
                "expected title+channel+detail at width {w}"
            );
            let off = texts[0].0 - thumb.top();
            assert!(
                (4.0..=8.0).contains(&off),
                "Local History title offset {off} px at width {w}"
            );
            // Metadata is stacked below the title without overlap.
            for pair in texts.windows(2) {
                assert!(
                    pair[1].0 >= pair[0].0 + pair[0].1 - 1.0,
                    "metadata must start below the line above it at width {w}"
                );
            }

            let mut out_acc = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    draw_account_history_page(
                        ui,
                        true,
                        false,
                        None,
                        false,
                        &cards,
                        &[],
                        None,
                        false,
                        false,
                        &card_ctx,
                        &mut scroll_y,
                        None,
                        &mut thumbs,
                        &mut acts,
                    );
                },
            );
            out_acc.textures_delta.clear();
            let thumb = d4b1_first_thumbnail(&out_acc)
                .unwrap_or_else(|| panic!("Account History thumbnail missing at width {w}"));
            let texts = d4b1_row_text_block(&out_acc, &thumb);
            assert!(texts.len() >= 2, "expected title+channel at width {w}");
            let off = texts[0].0 - thumb.top();
            assert!(
                (4.0..=8.0).contains(&off),
                "Account History title offset {off} px at width {w}"
            );
            for pair in texts.windows(2) {
                assert!(
                    pair[1].0 >= pair[0].0 + pair[0].1 - 1.0,
                    "metadata must start below the title at width {w}"
                );
            }
        }
    }

    #[test]
    fn d4b1_history_long_title_wraps_below_without_overlap() {
        // D4B.1 (B5): a long title wraps to its second line and the metadata stays
        // below the wrapped block — no clipping into the thumbnail column and no
        // overlap between the wrapped lines and the metadata.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let now = days_from_civil(2026, 12, 24) * 86_400 + 12 * 3600;
        let items = vec![sample_entry(
            "vid00000002",
            "A very long local history entry title that definitely wraps across two lines",
            now,
            10.0,
            120.0,
            false,
        )];
        let props = LibraryPageProps {
            section: LibrarySection::History,
            downloads: None,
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
            default_video_quality: crate::streams::quality::QualityMode::Auto,
            default_shorts_quality: crate::streams::quality::QualityMode::Auto,
            ryd_enabled: false,
            dearrow_enabled: false,
            persist_queue: true,
            autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
            hide_shorts: false,
            hide_watched: false,
            hide_upcoming: false,
            blocked_channels: &[],
            blocked_keywords: &[],
            watched_ids: &watched,
            global_cfg: &cfg,
            history_items: &items,
            history_has_next: false,
            history_loading: false,
            history_load_failed: false,
            history_next_offset: 1,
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
            stats: &stats,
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
            portable_status: &portable,
            update_status: None,
            checking_updates: false,
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut form = LibraryFormState::default();
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 3000.0))),
                ..Default::default()
            },
            |ui| {
                draw_local_history_section(ui, &props, &mut form, &mut thumbs, &mut acts);
            },
        );
        out.textures_delta.clear();
        let thumb = d4b1_first_thumbnail(&out).expect("thumbnail");
        let texts = d4b1_row_text_block(&out, &thumb);
        assert!(texts.len() >= 3);
        let (title_y, title_h) = texts[0];
        // The title wrapped onto its second line (two text rows tall).
        assert!(
            title_h > 30.0,
            "long title must wrap to two lines, height {title_h}"
        );
        // Still top-anchored to the thumbnail.
        let off = title_y - thumb.top();
        assert!((4.0..=8.0).contains(&off), "wrapped title offset {off} px");
        // The metadata starts below the whole wrapped block.
        assert!(
            texts[1].0 >= title_y + title_h + 4.0,
            "metadata must sit below the wrapped title"
        );
    }

    #[test]
    fn d4b1_history_skeleton_placeholders_top_align_with_thumbnail() {
        // D4B.1 (B7): the skeleton placeholder lines of the redesigned history
        // lists top-anchor to the thumbnail like the rows they stand in for;
        // the legacy (favorites) geometry keeps its centered placeholder.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        for w in [500.0, 800.0, 1696.0] {
            let metrics = design::library_list_metrics(w);
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, 400.0))),
                    ..Default::default()
                },
                |ui| {
                    let pal = history_palette(ui);
                    draw_skeleton_row(ui, w - 12.0, metrics, &pal);
                },
            );
            out.textures_delta.clear();
            let thumb = d4b1_first_thumbnail(&out)
                .unwrap_or_else(|| panic!("skeleton thumbnail missing at width {w}"));
            // The 12px placeholder line next to the thumbnail.
            let line = out
                .shapes
                .iter()
                .filter_map(|cs| match &cs.shape {
                    egui::Shape::Rect(r)
                        if (r.rect.height() - 12.0).abs() < 0.5
                            && r.rect.left() > thumb.right() + 2.0 =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .min_by(|a, b| a.top().partial_cmp(&b.top()).unwrap())
                .expect("skeleton title line");
            let off = line.top() - thumb.top();
            assert!(
                (4.0..=8.0).contains(&off),
                "skeleton line offset {off} px at width {w}"
            );
        }
        // Legacy geometry (favorites and other pre-redesign views) stays centered.
        let legacy = design::history_row_metrics(1000.0);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1012.0, 400.0))),
                ..Default::default()
            },
            |ui| {
                let pal = history_palette(ui);
                draw_skeleton_row(ui, 1000.0, legacy, &pal);
            },
        );
        out.textures_delta.clear();
        let thumb = d4b1_first_thumbnail(&out).expect("legacy skeleton thumbnail");
        let line = out
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Rect(r)
                    if (r.rect.height() - 12.0).abs() < 0.5
                        && r.rect.left() > thumb.right() + 2.0 =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .min_by(|a, b| a.top().partial_cmp(&b.top()).unwrap())
            .expect("legacy skeleton title line");
        assert!(
            line.top() - thumb.top() > 8.5,
            "legacy skeleton keeps its centered placement"
        );
    }
}
