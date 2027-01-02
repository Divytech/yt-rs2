//! FP4.5D.7C — Local Favorites, Local Watch Later, and Account Watch Later views.
//! Reuses `design::history_row_metrics` and `components::draw_card_action_menu`
//! without altering completed History, Subscriptions, Playlist, or Queue modules.

use std::fmt::Debug;
use std::hash::Hash;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Id, Key, Pos2, Rect, RichText, ScrollArea, Sense,
    Stroke, Ui, pos2, vec2,
};

use crate::api::{ChipOption, DiscoveryLink, RemoteTarget, VideoCard};
use crate::storage::models::CollectionMove;
use crate::storage::{CollectionItem, CollectionKind, CollectionSummary};
use crate::thumbs::ThumbCache;

use super::components::{CardViewCtx, card_menu_open_for, draw_card_action_menu, open_card_menu};
use super::design::{self, HistoryRowMetrics};
use super::helpers::{LibraryFormState, LibrarySection, UiAction};
use super::library_views::{CollectionDrag, LibraryPageProps};

const ACCOUNT_WL_MENU_SRC: &str = "account-watch-later";
const ACCOUNT_LIKED_MENU_SRC: &str = "account-liked";

// ---------- Palette ----------

struct CollectionPalette {
    text: Color32,
    muted: Color32,
    row_hover: Color32,
    btn_bg: Color32,
    btn_hover: Color32,
    btn_stroke: Color32,
    primary_bg: Color32,
    primary_hover: Color32,
    primary_fg: Color32,
    input_bg: Color32,
    input_stroke: Color32,
    input_focus: Color32,
    thumb_bg: Color32,
    thumb_icon: Color32,
    empty_stroke: Color32,
    drop_accent: Color32,
    danger: Color32,
    fav_bg: Color32,
    fav_stroke: Color32,
    fav_fg: Color32,
    later_bg: Color32,
    later_stroke: Color32,
    later_fg: Color32,
    notice_bg: Color32,
    notice_stroke: Color32,
    notice_fg: Color32,
    dialog_bg: Color32,
    dialog_stroke: Color32,
    dest_sel_bg: Color32,
    dest_sel_stroke: Color32,
}

fn collection_palette(ui: &Ui) -> CollectionPalette {
    let dark = ui.visuals().dark_mode;
    if dark {
        CollectionPalette {
            text: Color32::from_rgb(0xEC, 0xED, 0xF0),
            muted: Color32::from_rgb(0xAF, 0xB2, 0xBE),
            row_hover: Color32::from_rgb(0x17, 0x18, 0x1C),
            btn_bg: Color32::from_rgb(0x20, 0x21, 0x26),
            btn_hover: Color32::from_rgb(0x33, 0x34, 0x3B),
            btn_stroke: Color32::from_rgb(0x37, 0x39, 0x41),
            primary_bg: Color32::from_rgb(0xE8, 0xE9, 0xEC),
            primary_hover: Color32::WHITE,
            primary_fg: Color32::from_rgb(0x17, 0x18, 0x1B),
            input_bg: Color32::from_rgb(0x14, 0x14, 0x19),
            input_stroke: Color32::from_rgb(0x33, 0x34, 0x3B),
            input_focus: Color32::from_rgb(0x74, 0x7C, 0x90),
            thumb_bg: Color32::from_rgb(0x24, 0x26, 0x2E),
            thumb_icon: Color32::from_rgba_unmultiplied(255, 255, 255, 102),
            empty_stroke: Color32::from_rgb(0x29, 0x2A, 0x30),
            drop_accent: Color32::from_rgb(0xA0, 0xBD, 0xD8),
            danger: Color32::from_rgb(0xFF, 0x8B, 0x9D),
            fav_bg: Color32::from_rgb(0x30, 0x23, 0x2C),
            fav_stroke: Color32::from_rgb(0x4E, 0x33, 0x3F),
            fav_fg: Color32::from_rgb(0xE9, 0xA5, 0xBE),
            later_bg: Color32::from_rgb(0x20, 0x2D, 0x35),
            later_stroke: Color32::from_rgb(0x34, 0x48, 0x53),
            later_fg: Color32::from_rgb(0xAC, 0xC9, 0xDB),
            notice_bg: Color32::from_rgb(0x24, 0x1E, 0x12),
            notice_stroke: Color32::from_rgb(0x65, 0x56, 0x38),
            notice_fg: Color32::from_rgb(0xEF, 0xCF, 0x8B),
            dialog_bg: Color32::from_rgb(0x17, 0x18, 0x1D),
            dialog_stroke: Color32::from_rgb(0x3D, 0x3E, 0x47),
            dest_sel_bg: Color32::from_rgb(0x30, 0x25, 0x2D),
            dest_sel_stroke: Color32::from_rgb(0x69, 0x43, 0x4F),
        }
    } else {
        CollectionPalette {
            text: Color32::from_rgb(0x16, 0x18, 0x1D),
            muted: Color32::from_rgb(0x5A, 0x60, 0x6E),
            row_hover: Color32::from_rgba_unmultiplied(0, 0, 0, 12),
            btn_bg: Color32::from_rgb(0xF0, 0xF1, 0xF4),
            btn_hover: Color32::from_rgb(0xE3, 0xE5, 0xEA),
            btn_stroke: Color32::from_rgb(0xCC, 0xD0, 0xD9),
            primary_bg: Color32::from_rgb(0x18, 0x1A, 0x20),
            primary_hover: Color32::from_rgb(0x2B, 0x2E, 0x38),
            primary_fg: Color32::WHITE,
            input_bg: Color32::WHITE,
            input_stroke: Color32::from_rgb(0xC9, 0xCD, 0xD6),
            input_focus: Color32::from_rgb(0x5A, 0x6A, 0x88),
            thumb_bg: Color32::from_rgb(0xE4, 0xE7, 0xED),
            thumb_icon: Color32::from_rgba_unmultiplied(0, 0, 0, 90),
            empty_stroke: Color32::from_rgb(0xD8, 0xDC, 0xE3),
            drop_accent: Color32::from_rgb(0x3B, 0x6E, 0x9C),
            danger: Color32::from_rgb(0xB8, 0x24, 0x41),
            fav_bg: Color32::from_rgb(0xF8, 0xE6, 0xED),
            fav_stroke: Color32::from_rgb(0xE2, 0xBE, 0xCC),
            fav_fg: Color32::from_rgb(0xA6, 0x3A, 0x64),
            later_bg: Color32::from_rgb(0xE6, 0xF0, 0xF5),
            later_stroke: Color32::from_rgb(0xBE, 0xD3, 0xDF),
            later_fg: Color32::from_rgb(0x2E, 0x60, 0x7A),
            notice_bg: Color32::from_rgb(0xFC, 0xF6, 0xE8),
            notice_stroke: Color32::from_rgb(0xDE, 0xC6, 0x8C),
            notice_fg: Color32::from_rgb(0x6E, 0x52, 0x16),
            dialog_bg: Color32::from_rgb(0xFA, 0xFA, 0xFC),
            dialog_stroke: Color32::from_rgb(0xCC, 0xD0, 0xD9),
            dest_sel_bg: Color32::from_rgb(0xF5, 0xE8, 0xEE),
            dest_sel_stroke: Color32::from_rgb(0xC2, 0x89, 0x9E),
        }
    }
}

// ---------- Vector Glyphs ----------

#[derive(Clone, Copy, PartialEq, Eq)]
enum CGlyph {
    None,
    Heart,
    Liked,
    Clock,
    Play,
    Queue,
    Download,
    Search,
    Close,
    Grip,
    Dots,
    Up,
    Down,
    Copy,
    Move,
    Trash,
    Image,
    Folder,
    User,
}

fn paint_glyph(p: &egui::Painter, glyph: CGlyph, c: Pos2, sz: f32, col: Color32) {
    let s = sz * 0.5;
    let sw = (sz * 0.095).clamp(1.25, 2.1);
    let st = Stroke::new(sw, col);
    match glyph {
        CGlyph::None => {}
        CGlyph::Liked => super::sidebar::paint_liked_icon(p, c, sz, col),
        CGlyph::Heart => {
            let pts = [
                pos2(c.x, c.y + s * 0.78),
                pos2(c.x - s * 0.85, c.y - s * 0.02),
                pos2(c.x - s * 0.72, c.y - s * 0.56),
                pos2(c.x - s * 0.25, c.y - s * 0.66),
                pos2(c.x, c.y - s * 0.30),
                pos2(c.x + s * 0.25, c.y - s * 0.66),
                pos2(c.x + s * 0.72, c.y - s * 0.56),
                pos2(c.x + s * 0.85, c.y - s * 0.02),
                pos2(c.x, c.y + s * 0.78),
            ];
            for w in pts.windows(2) {
                p.line_segment([w[0], w[1]], st);
            }
        }
        CGlyph::Clock => {
            p.circle_stroke(c, s * 0.78, st);
            p.line_segment([c, pos2(c.x, c.y - s * 0.42)], st);
            p.line_segment([c, pos2(c.x + s * 0.32, c.y + s * 0.16)], st);
        }
        CGlyph::Play => {
            let tri = vec![
                pos2(c.x - s * 0.42, c.y - s * 0.62),
                pos2(c.x + s * 0.62, c.y),
                pos2(c.x - s * 0.42, c.y + s * 0.62),
            ];
            p.add(egui::Shape::convex_polygon(tri, col, Stroke::NONE));
        }
        CGlyph::Queue => {
            p.line_segment(
                [
                    pos2(c.x - s * 0.78, c.y - s * 0.48),
                    pos2(c.x + s * 0.78, c.y - s * 0.48),
                ],
                st,
            );
            p.line_segment([pos2(c.x - s * 0.78, c.y), pos2(c.x + s * 0.32, c.y)], st);
            p.line_segment(
                [
                    pos2(c.x - s * 0.78, c.y + s * 0.48),
                    pos2(c.x - s * 0.05, c.y + s * 0.48),
                ],
                st,
            );
            let tri = vec![
                pos2(c.x + s * 0.25, c.y + s * 0.12),
                pos2(c.x + s * 0.80, c.y + s * 0.44),
                pos2(c.x + s * 0.25, c.y + s * 0.76),
            ];
            p.add(egui::Shape::convex_polygon(tri, col, Stroke::NONE));
        }
        CGlyph::Download => {
            p.line_segment([pos2(c.x, c.y - s * 0.70), pos2(c.x, c.y + s * 0.25)], st);
            p.line_segment(
                [
                    pos2(c.x - s * 0.42, c.y - s * 0.12),
                    pos2(c.x, c.y + s * 0.28),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x + s * 0.42, c.y - s * 0.12),
                    pos2(c.x, c.y + s * 0.28),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x - s * 0.68, c.y + s * 0.35),
                    pos2(c.x - s * 0.68, c.y + s * 0.68),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x - s * 0.68, c.y + s * 0.68),
                    pos2(c.x + s * 0.68, c.y + s * 0.68),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x + s * 0.68, c.y + s * 0.68),
                    pos2(c.x + s * 0.68, c.y + s * 0.35),
                ],
                st,
            );
        }
        CGlyph::Search => {
            let cc = pos2(c.x - s * 0.14, c.y - s * 0.14);
            p.circle_stroke(cc, s * 0.56, st);
            p.line_segment(
                [
                    pos2(cc.x + s * 0.38, cc.y + s * 0.38),
                    pos2(c.x + s * 0.74, c.y + s * 0.74),
                ],
                st,
            );
        }
        CGlyph::Close => {
            let r = s * 0.52;
            p.line_segment([pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)], st);
            p.line_segment([pos2(c.x - r, c.y + r), pos2(c.x + r, c.y - r)], st);
        }
        CGlyph::Grip => {
            let dr = (sz * 0.085).max(1.25);
            for dy in [-0.46_f32, 0.0, 0.46] {
                for dx in [-0.26_f32, 0.26] {
                    p.circle_filled(pos2(c.x + dx * s, c.y + dy * s), dr, col);
                }
            }
        }
        CGlyph::Dots => {
            let dr = (sz * 0.09).max(1.3);
            for dx in [-0.48_f32, 0.0, 0.48] {
                p.circle_filled(pos2(c.x + dx * s, c.y), dr, col);
            }
        }
        CGlyph::Up => {
            p.line_segment(
                [
                    pos2(c.x - s * 0.52, c.y + s * 0.22),
                    pos2(c.x, c.y - s * 0.32),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x, c.y - s * 0.32),
                    pos2(c.x + s * 0.52, c.y + s * 0.22),
                ],
                st,
            );
        }
        CGlyph::Down => {
            p.line_segment(
                [
                    pos2(c.x - s * 0.52, c.y - s * 0.22),
                    pos2(c.x, c.y + s * 0.32),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x, c.y + s * 0.32),
                    pos2(c.x + s * 0.52, c.y - s * 0.22),
                ],
                st,
            );
        }
        CGlyph::Copy => {
            let back = Rect::from_min_max(
                pos2(c.x - s * 0.62, c.y - s * 0.62),
                pos2(c.x + s * 0.26, c.y + s * 0.26),
            );
            let front = Rect::from_min_max(
                pos2(c.x - s * 0.26, c.y - s * 0.26),
                pos2(c.x + s * 0.62, c.y + s * 0.62),
            );
            p.rect_stroke(back, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            p.rect_stroke(front, CornerRadius::same(2), st, egui::StrokeKind::Inside);
        }
        CGlyph::Move => {
            p.line_segment(
                [
                    pos2(c.x - s * 0.68, c.y - s * 0.34),
                    pos2(c.x + s * 0.56, c.y - s * 0.34),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x + s * 0.26, c.y - s * 0.64),
                    pos2(c.x + s * 0.56, c.y - s * 0.34),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x + s * 0.26, c.y - s * 0.04),
                    pos2(c.x + s * 0.56, c.y - s * 0.34),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x + s * 0.68, c.y + s * 0.34),
                    pos2(c.x - s * 0.56, c.y + s * 0.34),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x - s * 0.26, c.y + s * 0.04),
                    pos2(c.x - s * 0.56, c.y + s * 0.34),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x - s * 0.26, c.y + s * 0.64),
                    pos2(c.x - s * 0.56, c.y + s * 0.34),
                ],
                st,
            );
        }
        CGlyph::Trash => {
            p.line_segment(
                [
                    pos2(c.x - s * 0.68, c.y - s * 0.44),
                    pos2(c.x + s * 0.68, c.y - s * 0.44),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x - s * 0.26, c.y - s * 0.44),
                    pos2(c.x - s * 0.26, c.y - s * 0.72),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x - s * 0.26, c.y - s * 0.72),
                    pos2(c.x + s * 0.26, c.y - s * 0.72),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x + s * 0.26, c.y - s * 0.72),
                    pos2(c.x + s * 0.26, c.y - s * 0.44),
                ],
                st,
            );
            let body = Rect::from_min_max(
                pos2(c.x - s * 0.48, c.y - s * 0.42),
                pos2(c.x + s * 0.48, c.y + s * 0.68),
            );
            p.rect_stroke(body, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            p.line_segment(
                [
                    pos2(c.x - s * 0.16, c.y - s * 0.12),
                    pos2(c.x - s * 0.16, c.y + s * 0.42),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(c.x + s * 0.16, c.y - s * 0.12),
                    pos2(c.x + s * 0.16, c.y + s * 0.42),
                ],
                st,
            );
        }
        CGlyph::Image => {
            let r = Rect::from_center_size(c, vec2(s * 1.48, s * 1.24));
            p.rect_stroke(r, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            p.circle_stroke(
                pos2(r.left() + r.width() * 0.30, r.top() + r.height() * 0.34),
                (s * 0.16).max(1.5),
                st,
            );
            p.line_segment(
                [
                    pos2(r.left() + 2.0, r.bottom() - 2.0),
                    pos2(r.left() + r.width() * 0.42, r.top() + r.height() * 0.56),
                ],
                st,
            );
            p.line_segment(
                [
                    pos2(r.left() + r.width() * 0.42, r.top() + r.height() * 0.56),
                    pos2(r.right() - 2.0, r.bottom() - 2.0),
                ],
                st,
            );
        }
        CGlyph::Folder => {
            let pts = [
                pos2(c.x - s * 0.72, c.y - s * 0.52),
                pos2(c.x - s * 0.14, c.y - s * 0.52),
                pos2(c.x + s * 0.04, c.y - s * 0.28),
                pos2(c.x + s * 0.72, c.y - s * 0.28),
                pos2(c.x + s * 0.72, c.y + s * 0.56),
                pos2(c.x - s * 0.72, c.y + s * 0.56),
                pos2(c.x - s * 0.72, c.y - s * 0.52),
            ];
            for w in pts.windows(2) {
                p.line_segment([w[0], w[1]], st);
            }
        }
        CGlyph::User => {
            p.circle_stroke(pos2(c.x, c.y - s * 0.30), s * 0.36, st);
            let arc = [
                pos2(c.x - s * 0.62, c.y + s * 0.68),
                pos2(c.x - s * 0.46, c.y + s * 0.26),
                pos2(c.x, c.y + s * 0.16),
                pos2(c.x + s * 0.46, c.y + s * 0.26),
                pos2(c.x + s * 0.62, c.y + s * 0.68),
            ];
            for w in arc.windows(2) {
                p.line_segment([w[0], w[1]], st);
            }
        }
    }
}

// ---------- Reusable primitives ----------

#[allow(clippy::too_many_arguments)]
fn draw_action_button(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    label: &str,
    glyph: CGlyph,
    primary: bool,
    enabled: bool,
    pal: &CollectionPalette,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), pal.text);
    let icon_w = if glyph == CGlyph::None { 0.0 } else { 22.0 };
    let w = (galley.size().x + icon_w + 26.0).max(70.0);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(w, design::COLLECTION_BTN_H),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let hovered = enabled && (resp.hovered() || ui.rect_contains_pointer(rect));
    let ht = design::timed_bool(
        ui,
        ui.make_persistent_id(("fp45d7c-btn-h", &id_salt)),
        hovered,
        design::SHELL_HOVER_SECS,
    );
    let (bg, fg, stroke) = if primary {
        (
            lerp_color(pal.primary_bg, pal.primary_hover, ht),
            pal.primary_fg,
            Stroke::NONE,
        )
    } else {
        (
            lerp_color(pal.btn_bg, pal.btn_hover, ht),
            pal.text,
            Stroke::new(1.0, pal.btn_stroke),
        )
    };
    let alpha = if enabled { 1.0 } else { 0.35 };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(9), bg.gamma_multiply(alpha));
    if stroke != Stroke::NONE {
        p.rect_stroke(
            rect,
            CornerRadius::same(9),
            Stroke::new(stroke.width, stroke.color.gamma_multiply(alpha)),
            egui::StrokeKind::Inside,
        );
    }
    let total_w = icon_w + galley.size().x;
    let mut x = rect.center().x - total_w * 0.5;
    if glyph != CGlyph::None {
        paint_glyph(
            p,
            glyph,
            pos2(x + 8.0, rect.center().y),
            15.0,
            fg.gamma_multiply(alpha),
        );
        x += icon_w;
    }
    p.text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg.gamma_multiply(alpha),
    );
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn draw_icon_btn(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    glyph: CGlyph,
    label: &str,
    sz: f32,
    active: bool,
    pal: &CollectionPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(sz, sz), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let hovered = resp.hovered() || ui.rect_contains_pointer(rect) || active;
    let ht = design::timed_bool(
        ui,
        ui.make_persistent_id(("fp45d7c-icon-h", &id_salt)),
        hovered,
        design::SHELL_HOVER_SECS,
    );
    if ht > 0.01 {
        let fill = if ui.visuals().dark_mode {
            Color32::from_white_alpha((24.0 * ht) as u8)
        } else {
            Color32::from_black_alpha((18.0 * ht) as u8)
        };
        ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    }
    paint_glyph(
        ui.painter(),
        glyph,
        rect.center(),
        (sz * 0.52).clamp(14.0, 18.0),
        if hovered { pal.text } else { pal.muted },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| ((x as f32) + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn draw_title_block(
    ui: &mut Ui,
    glyph: CGlyph,
    title: &str,
    subtitle: &str,
    avail_w: f32,
    pal: &CollectionPalette,
) {
    let narrow = avail_w < 530.0;
    let box_sz = if narrow {
        design::COLLECTION_SECTION_ICON_COMPACT
    } else {
        design::COLLECTION_SECTION_ICON
    };
    let box_r = if narrow {
        10
    } else {
        design::COLLECTION_SECTION_ICON_RADIUS as u8
    };
    let (bg, stroke, fg) = if glyph == CGlyph::Clock {
        (pal.later_bg, pal.later_stroke, pal.later_fg)
    } else {
        (pal.fav_bg, pal.fav_stroke, pal.fav_fg)
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = if narrow { 10.0 } else { 15.0 };
        let (icon_rect, _) = ui.allocate_exact_size(vec2(box_sz, box_sz), Sense::hover());
        ui.painter()
            .rect_filled(icon_rect, CornerRadius::same(box_r), bg);
        ui.painter().rect_stroke(
            icon_rect,
            CornerRadius::same(box_r),
            Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
        paint_glyph(
            ui.painter(),
            glyph,
            icon_rect.center(),
            if narrow { 22.0 } else { 28.0 },
            fg,
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(
                RichText::new(title)
                    .size(if narrow { 24.0 } else { 28.0 })
                    .strong()
                    .color(pal.text),
            );
            ui.label(RichText::new(subtitle).size(13.0).color(pal.muted));
        });
    });
    ui.add_space(if narrow { 14.0 } else { 20.0 });
}

fn draw_notice_banner(ui: &mut Ui, text: &str, pal: &CollectionPalette) {
    egui::Frame::NONE
        .fill(pal.notice_bg)
        .stroke(Stroke::new(1.0, pal.notice_stroke))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(13, 9))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.5).color(pal.notice_fg));
        });
    ui.add_space(12.0);
}

#[allow(clippy::too_many_arguments)]
fn draw_thumb(
    ui: &mut Ui,
    thumbs: &mut ThumbCache,
    rect: Rect,
    thumb_url: &str,
    duration_badge: Option<&str>,
    is_live: bool,
    pal: &CollectionPalette,
) {
    let r = design::HISTORY_THUMB_RADIUS;
    if thumb_url.starts_with("https://") {
        thumbs.paint(ui, rect, thumb_url, r);
    } else {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(r as u8), pal.thumb_bg);
        paint_glyph(
            p,
            CGlyph::Image,
            rect.center(),
            (rect.height() * 0.36).clamp(18.0, 32.0),
            pal.thumb_icon,
        );
    }
    if let Some(badge) = duration_badge
        && !badge.trim().is_empty()
    {
        let font = FontId::proportional(11.0);
        let galley = ui
            .painter()
            .layout_no_wrap(badge.to_owned(), font, Color32::WHITE);
        let bsize = galley.size() + vec2(10.0, 5.0);
        let brect = Rect::from_min_size(
            pos2(rect.right() - bsize.x - 6.0, rect.bottom() - bsize.y - 6.0),
            bsize,
        );
        let bg = if is_live {
            design::SEEKBAR_COLOR
        } else {
            Color32::from_rgba_unmultiplied(8, 8, 11, 232)
        };
        ui.painter().rect_filled(brect, CornerRadius::same(4), bg);
        ui.painter()
            .galley(brect.min + vec2(5.0, 2.5), galley, Color32::WHITE);
    }
}

fn draw_skeleton_row(ui: &mut Ui, row_w: f32, metrics: HistoryRowMetrics, pal: &CollectionPalette) {
    let (row_rect, _) = ui.allocate_exact_size(vec2(row_w, metrics.min_row_h), Sense::hover());
    if !ui.is_rect_visible(row_rect) {
        return;
    }
    let p = ui.painter();
    let thumb_rect = Rect::from_min_size(
        pos2(
            row_rect.left() + metrics.pad,
            row_rect.center().y - metrics.thumb_h * 0.5,
        ),
        vec2(metrics.thumb_w, metrics.thumb_h),
    );
    p.rect_filled(
        thumb_rect,
        CornerRadius::same(design::HISTORY_THUMB_RADIUS as u8),
        pal.thumb_bg,
    );
    let tx = thumb_rect.right() + metrics.text_gap;
    let max_w = (row_rect.right() - tx - 48.0).max(40.0);
    let line1_y = if metrics.top_align_text {
        // D4B.1: keep the placeholder text lines top-anchored to the thumbnail,
        // matching the rows they stand in for.
        thumb_rect.top() + design::LIBRARY_LIST_TEXT_TOP_OFFSET
    } else {
        row_rect.center().y - 16.0
    };
    p.rect_filled(
        Rect::from_min_size(pos2(tx, line1_y), vec2(340.0_f32.min(max_w), 12.0)),
        CornerRadius::same(6),
        pal.thumb_bg,
    );
    p.rect_filled(
        Rect::from_min_size(pos2(tx, line1_y + 22.0), vec2(170.0_f32.min(max_w), 10.0)),
        CornerRadius::same(5),
        pal.thumb_bg,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_empty_state(
    ui: &mut Ui,
    glyph: CGlyph,
    title: &str,
    body: &str,
    button: Option<(&str, bool)>,
    spinning: bool,
    pal: &CollectionPalette,
) -> bool {
    let mut clicked = false;
    egui::Frame::NONE
        .stroke(Stroke::new(1.0, pal.empty_stroke))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(24, 34))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                paint_glyph(ui.painter(), glyph, ir.center(), 30.0, pal.muted);
                ui.add_space(6.0);
                ui.label(RichText::new(title).size(17.0).strong().color(pal.text));
                ui.add_space(4.0);
                ui.label(RichText::new(body).size(13.0).color(pal.muted));
                if spinning {
                    ui.add_space(12.0);
                    ui.spinner();
                } else if let Some((label, primary)) = button {
                    ui.add_space(14.0);
                    if draw_action_button(
                        ui,
                        ("fp45d7c-empty-btn", label),
                        label,
                        CGlyph::None,
                        primary,
                        true,
                        pal,
                    )
                    .clicked()
                    {
                        clicked = true;
                    }
                }
            });
        });
    clicked
}

// ---------- Local Favorites & Watch Later State ----------

#[derive(Clone, Default)]
struct LocalColUiState {
    open_menu: Option<LocalColMenuState>,
    transfer: Option<TransferDialogState>,
}

#[derive(Clone)]
struct LocalColMenuState {
    anchor: Rect,
    opened_at: f64,
    collection_id: i64,
    video_id: String,
    title: String,
    position: i64,
    item_count: usize,
    is_fav: bool,
}

#[derive(Clone)]
struct TransferDialogState {
    src_collection_id: i64,
    video_id: String,
    title: String,
    move_item: bool,
    selected_dst: Option<i64>,
}

fn local_col_state_id() -> Id {
    Id::unique("fp45d7c-local-col-ui-state")
}

// ---------- Local Favorites & Watch Later ----------

pub(super) fn draw_local_collection_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let is_fav = props.section == LibrarySection::Favorites;
    let pal = collection_palette(ui);
    let now = ui.input(|i| i.time);
    let state_id = local_col_state_id();
    let mut state = ui
        .ctx()
        .data(|d| d.get_temp::<LocalColUiState>(state_id))
        .unwrap_or_default();

    let appear = design::timed_appear(
        ui,
        Id::unique((
            "fp45d7c-local-col-appear",
            props.active_profile_id,
            if is_fav { 1u8 } else { 0u8 },
        )),
        design::COLLECTION_APPEAR_SECS,
    );
    if appear < 1.0 {
        ui.set_opacity(appear);
    }

    let outer_rect = ui.available_rect_before_wrap();
    let outer_w = outer_rect.width().max(180.0);
    let col_w = outer_w.min(design::COLLECTION_MAX_WIDTH);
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

        let target_kind = if is_fav {
            CollectionKind::Favorites
        } else {
            CollectionKind::WatchLater
        };
        let active_summary = props
            .active_collection_id
            .and_then(|id| {
                props
                    .collections
                    .iter()
                    .find(|c| c.id == id && c.kind == target_kind)
            })
            .or_else(|| props.collections.iter().find(|c| c.kind == target_kind));

        let heading = if is_fav {
            "Local Favorites"
        } else {
            "Local Watch Later"
        };
        let base_sub = if is_fav {
            "Saved favorites on this device"
        } else {
            "Saved to watch on this device"
        };
        let subtitle = match active_summary {
            Some(s) => format!(
                "{base_sub} · {} video{}",
                s.item_count,
                if s.item_count == 1 { "" } else { "s" }
            ),
            None => base_sub.to_owned(),
        };
        let glyph = if is_fav { CGlyph::Heart } else { CGlyph::Clock };
        draw_title_block(ui, glyph, heading, &subtitle, col_w, &pal);

        if props.private_mode {
            draw_notice_banner(ui, "Private session active", &pal);
        }
        if let Some(msg) = props.storage_notice {
            draw_notice_banner(ui, msg, &pal);
        }

        let Some(summary) = active_summary else {
            draw_empty_state(
                ui,
                if is_fav { CGlyph::Heart } else { CGlyph::Clock },
                if is_fav {
                    "No favorites yet"
                } else {
                    "Nothing in Watch Later"
                },
                if is_fav {
                    "Save videos to Favorites to find them here."
                } else {
                    "Videos you save to Watch Later will appear here."
                },
                None,
                false,
                &pal,
            );
            ui.ctx().data_mut(|d| d.insert_temp(state_id, state));
            return;
        };

        let active_id = summary.id;
        // Drop stale popover/dialog if user switched collections.
        if state
            .open_menu
            .as_ref()
            .is_some_and(|m| m.collection_id != active_id)
        {
            state.open_menu = None;
        }
        if state
            .transfer
            .as_ref()
            .is_some_and(|t| t.src_collection_id != active_id)
        {
            state.transfer = None;
        }

        draw_local_toolbar(ui, summary, form, col_w, &pal, acts);
        ui.add_space(10.0);

        let list_w = ui.available_width().max(180.0);
        let metrics = if is_fav {
            design::history_row_metrics(list_w)
        } else {
            design::library_list_metrics(outer_w)
        };
        let query_trimmed = form.collection_search.trim();

        if props.collection_loading && props.collection_items.is_empty() {
            for _ in 0..4 {
                draw_skeleton_row(ui, list_w, metrics, &pal);
                ui.add_space(design::COLLECTION_ROW_GAP);
            }
        } else if props.collection_items.is_empty() {
            let (et, eb, btn) = if !query_trimmed.is_empty() {
                (
                    "No matching videos",
                    "Try another search.",
                    Some(("Clear search", false)),
                )
            } else if is_fav {
                (
                    "No favorites yet",
                    "Save videos to Favorites to find them here.",
                    None,
                )
            } else {
                (
                    "Nothing in Watch Later",
                    "Videos you save to Watch Later will appear here.",
                    None,
                )
            };
            if draw_empty_state(
                ui,
                if is_fav { CGlyph::Heart } else { CGlyph::Clock },
                et,
                eb,
                btn,
                false,
                &pal,
            ) {
                form.collection_search.clear();
                acts.push(UiAction::QueryCollectionItems {
                    collection_id: active_id,
                    query: String::new(),
                    offset: 0,
                });
            }
        } else {
            let stride = metrics.min_row_h + design::COLLECTION_ROW_GAP;
            let items = props.collection_items;
            let out = ScrollArea::vertical()
                .id_salt((
                    "fp45d7c-local-col-scroll",
                    props.active_profile_id,
                    active_id,
                    &form.collection_search,
                ))
                .auto_shrink([false, false])
                .show_viewport(ui, |ui, viewport| {
                    ui.set_width(list_w);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let total_h = items.len() as f32 * stride;
                    let first = ((viewport.min.y - 40.0).max(0.0) / stride).floor() as usize;
                    let first = first.min(items.len());
                    let end = (((viewport.max.y + 40.0).max(0.0) / stride).ceil() as usize)
                        .min(items.len());
                    if first > 0 {
                        ui.allocate_exact_size(vec2(list_w, first as f32 * stride), Sense::hover());
                    }
                    for item in &items[first..end] {
                        draw_local_col_row(
                            ui, list_w, metrics, summary, is_fav, item, thumbs, &pal, &mut state,
                            now, acts,
                        );
                        ui.allocate_exact_size(
                            vec2(list_w, design::COLLECTION_ROW_GAP),
                            Sense::hover(),
                        );
                    }
                    if end < items.len() {
                        let rem = (total_h - end as f32 * stride).max(0.0);
                        if rem > 0.0 {
                            ui.allocate_exact_size(vec2(list_w, rem), Sense::hover());
                        }
                    }
                    draw_list_footer(
                        ui,
                        list_w,
                        props.collection_loading,
                        props.collection_load_failed,
                        !props.collection_has_next,
                        "Loading more…",
                        "Couldn't load more videos.",
                        "End of list",
                        &pal,
                    );
                });

            let remaining =
                out.content_size.y - (out.state.clamped_offset().y + out.inner_rect.height());
            if props.collection_has_next
                && !props.collection_loading
                && !props.collection_load_failed
                && remaining <= design::COLLECTION_AUTO_LOAD_PX
            {
                let auto_id = Id::unique("fp45d7c-local-col-auto");
                let key = (
                    props.active_profile_id,
                    active_id,
                    form.collection_search.clone(),
                    props.collection_next_offset,
                );
                let prev = ui
                    .ctx()
                    .data(|d| d.get_temp::<((i64, i64, String, usize), f64)>(auto_id));
                let cooled_down = prev
                    .as_ref()
                    .is_none_or(|(last, at)| *last != key || (now - *at) >= 2.0);
                if cooled_down {
                    ui.ctx().data_mut(|d| d.insert_temp(auto_id, (key, now)));
                    acts.push(UiAction::QueryCollectionItems {
                        collection_id: active_id,
                        query: form.collection_search.clone(),
                        offset: props.collection_next_offset,
                    });
                }
            }
        }
    }

    draw_local_col_menu(ui.ctx(), &mut state, now, &pal, acts);
    draw_transfer_dialog(ui.ctx(), props, &mut state, &pal, acts);
    ui.ctx().data_mut(|d| d.insert_temp(state_id, state));
}

fn draw_local_toolbar(
    ui: &mut Ui,
    summary: &CollectionSummary,
    form: &mut LibraryFormState,
    col_w: f32,
    pal: &CollectionPalette,
    acts: &mut Vec<UiAction>,
) {
    let has_items = summary.item_count > 0;
    let search_w = if col_w < 680.0 {
        col_w.max(160.0)
    } else {
        360.0_f32.min((col_w - 380.0).max(200.0))
    };

    let draw_actions = |ui: &mut Ui, acts: &mut Vec<UiAction>| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if draw_action_button(
            ui,
            ("fp45d7c-play-all", summary.id),
            "Play all",
            CGlyph::Play,
            true,
            has_items,
            pal,
        )
        .clicked()
        {
            acts.push(UiAction::PlayCollection {
                collection_id: summary.id,
                start_video_id: None,
            });
        }
        if draw_action_button(
            ui,
            ("fp45d7c-queue-all", summary.id),
            "Add to queue",
            CGlyph::Queue,
            false,
            has_items,
            pal,
        )
        .clicked()
        {
            acts.push(UiAction::QueueCollection(summary.id));
        }
        if draw_action_button(
            ui,
            ("fp45d7c-export-csv", summary.id),
            "Export CSV",
            CGlyph::Download,
            false,
            has_items,
            pal,
        )
        .clicked()
        {
            acts.push(UiAction::ExportPlaylistCsv(summary.id));
        }
    };

    let draw_search =
        |ui: &mut Ui, w: f32, form: &mut LibraryFormState, acts: &mut Vec<UiAction>| {
            let (pill_rect, _) =
                ui.allocate_exact_size(vec2(w, design::COLLECTION_SEARCH_H), Sense::hover());
            let edit_id = ui.make_persistent_id(("fp45d7c-col-search", summary.id));
            let focused = ui.ctx().memory(|m| m.has_focus(edit_id));
            let p = ui.painter();
            p.rect_filled(
                pill_rect,
                CornerRadius::same(design::COLLECTION_SEARCH_RADIUS as u8),
                pal.input_bg,
            );
            p.rect_stroke(
                pill_rect,
                CornerRadius::same(design::COLLECTION_SEARCH_RADIUS as u8),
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
                CGlyph::Search,
                pos2(pill_rect.left() + 19.0, pill_rect.center().y),
                15.0,
                pal.muted,
            );
            let right_pad = if form.collection_search.is_empty() {
                14.0
            } else {
                34.0
            };
            let edit_rect = Rect::from_min_max(
                pos2(pill_rect.left() + 36.0, pill_rect.top() + 5.0),
                pos2(
                    (pill_rect.right() - right_pad).max(pill_rect.left() + 56.0),
                    pill_rect.bottom() - 5.0,
                ),
            );
            let resp = ui
                .scope_builder(egui::UiBuilder::new().max_rect(edit_rect), |ui| {
                    ui.add_sized(
                        edit_rect.size(),
                        egui::TextEdit::singleline(&mut form.collection_search)
                            .id(edit_id)
                            .frame(egui::Frame::NONE)
                            .hint_text("Search this collection"),
                    )
                })
                .inner;
            if resp.changed() {
                acts.push(UiAction::QueryCollectionItems {
                    collection_id: summary.id,
                    query: form.collection_search.clone(),
                    offset: 0,
                });
            }
            if !form.collection_search.is_empty() {
                let clear_rect = Rect::from_center_size(
                    pos2(pill_rect.right() - 18.0, pill_rect.center().y),
                    vec2(26.0, 26.0),
                );
                let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(clear_rect));
                if draw_icon_btn(
                    &mut cui,
                    ("fp45d7c-col-clear", summary.id),
                    CGlyph::Close,
                    "Clear search",
                    26.0,
                    false,
                    pal,
                )
                .clicked()
                {
                    form.collection_search.clear();
                    acts.push(UiAction::QueryCollectionItems {
                        collection_id: summary.id,
                        query: String::new(),
                        offset: 0,
                    });
                }
            }
        };

    if col_w < 680.0 {
        ui.horizontal_wrapped(|ui| draw_actions(ui, acts));
        ui.add_space(10.0);
        draw_search(ui, search_w, form, acts);
    } else {
        let (bar_rect, _) =
            ui.allocate_exact_size(vec2(col_w, design::COLLECTION_SEARCH_H), Sense::hover());
        let left_rect = Rect::from_min_max(
            bar_rect.min,
            pos2(bar_rect.right() - search_w - 12.0, bar_rect.bottom()),
        );
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(left_rect));
        lui.horizontal(|ui| draw_actions(ui, acts));
        let right_rect = Rect::from_min_max(
            pos2(bar_rect.right() - search_w, bar_rect.top()),
            bar_rect.max,
        );
        let mut rui = ui.new_child(egui::UiBuilder::new().max_rect(right_rect));
        draw_search(&mut rui, search_w, form, acts);
    }

    ui.add_space(12.0);
    let (sep_rect, _) = ui.allocate_exact_size(vec2(col_w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [sep_rect.left_center(), sep_rect.right_center()],
        Stroke::new(1.0, pal.empty_stroke),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_local_col_row(
    ui: &mut Ui,
    row_w: f32,
    metrics: HistoryRowMetrics,
    summary: &CollectionSummary,
    is_fav: bool,
    item: &CollectionItem,
    thumbs: &mut ThumbCache,
    pal: &CollectionPalette,
    state: &mut LocalColUiState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let row_h = metrics.min_row_h;
    let (row_rect, row_resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::hover());
    let handle_w = if metrics.compact {
        design::COLLECTION_HANDLE_COMPACT_W
    } else {
        design::COLLECTION_HANDLE_W
    };
    let handle_rect = Rect::from_min_size(
        pos2(row_rect.left() + metrics.pad, row_rect.center().y - 22.0),
        vec2(handle_w, 44.0),
    );
    let thumb_rect = Rect::from_min_size(
        pos2(
            handle_rect.right() + if metrics.compact { 6.0 } else { 10.0 },
            row_rect.center().y - metrics.thumb_h * 0.5,
        ),
        vec2(metrics.thumb_w, metrics.thumb_h),
    );
    let dots_rect = Rect::from_center_size(
        pos2(
            row_rect.right() - metrics.pad - metrics.dots_size * 0.5,
            row_rect.center().y,
        ),
        vec2(metrics.dots_size, metrics.dots_size),
    );
    let text_left = thumb_rect.right() + metrics.text_gap;
    let text_right = (dots_rect.left() - metrics.text_gap).max(text_left + 40.0);
    let text_rect = Rect::from_min_max(
        pos2(text_left, row_rect.top() + metrics.pad),
        pos2(text_right, row_rect.bottom() - metrics.pad),
    );

    let drag_resp = ui.interact(
        handle_rect,
        ui.make_persistent_id(("fp45d7c-col-drag", summary.id, &item.video_id)),
        Sense::drag(),
    );
    let thumb_resp = ui.interact(
        thumb_rect,
        ui.make_persistent_id(("fp45d7c-col-th", summary.id, &item.video_id)),
        Sense::click(),
    );
    let text_resp = ui.interact(
        text_rect,
        ui.make_persistent_id(("fp45d7c-col-tx", summary.id, &item.video_id)),
        Sense::click(),
    );

    let menu_open = state
        .open_menu
        .as_ref()
        .is_some_and(|m| m.collection_id == summary.id && m.video_id == item.video_id);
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

    let title_str = if item.title.is_empty() {
        item.video_id.as_str()
    } else {
        item.title.as_str()
    };

    if ui.is_rect_visible(row_rect) {
        let ht = design::timed_bool(
            ui,
            ui.make_persistent_id(("fp45d7c-col-row-h", summary.id, &item.video_id)),
            hovered,
            design::SHELL_HOVER_SECS,
        );
        let p = ui.painter();
        if ht > 0.01 || is_dragging {
            let alpha = if is_dragging { 0.56 } else { ht };
            p.rect_filled(
                row_rect,
                CornerRadius::same(design::HISTORY_ROW_RADIUS as u8),
                pal.row_hover.gamma_multiply(alpha),
            );
        }
        if is_drop_target {
            p.rect_stroke(
                row_rect,
                CornerRadius::same(design::HISTORY_ROW_RADIUS as u8),
                Stroke::new(2.0, pal.drop_accent),
                egui::StrokeKind::Inside,
            );
        }

        // Drag handle only — no visible numeric row index.
        paint_glyph(p, CGlyph::Grip, handle_rect.center(), 15.0, pal.muted);

        let dur = (!item.duration.trim().is_empty()).then_some(item.duration.as_str());
        draw_thumb(ui, thumbs, thumb_rect, &item.thumb_url, dur, false, pal);

        let mut title_job = egui::text::LayoutJob::single_section(
            title_str.to_owned(),
            egui::TextFormat {
                font_id: FontId::proportional(metrics.title_size),
                color: pal.text,
                line_height: Some((metrics.title_size * 1.35).round()),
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
        let meta_g = (!item.channel_name.trim().is_empty()).then(|| {
            let mut job = egui::text::LayoutJob::single_section(
                item.channel_name.clone(),
                egui::TextFormat {
                    font_id: FontId::proportional(metrics.meta_size),
                    color: pal.muted,
                    ..Default::default()
                },
            );
            job.wrap = egui::text::TextWrapping {
                max_width: text_rect.width().max(40.0),
                max_rows: 1,
                break_anywhere: false,
                overflow_character: Some('…'),
            };
            ui.painter().layout_job(job)
        });
        let block_h = title_g.size().y + meta_g.as_ref().map_or(0.0, |g| 5.0 + g.size().y);
        // D4B.1: top-anchor the block to the thumbnail for the responsive library
        // list geometry (Local Watch Later); Local Favorites keeps its approved
        // vertically-centered placement through the legacy metrics flag.
        let top_y = design::library_text_block_top(&metrics, row_rect, thumb_rect, block_h);
        let title_h = title_g.size().y;
        ui.painter()
            .galley(pos2(text_rect.left(), top_y), title_g, pal.text);
        if let Some(mg) = meta_g {
            ui.painter()
                .galley(pos2(text_rect.left(), top_y + title_h + 5.0), mg, pal.muted);
        }
    }

    if drag_resp.drag_started() {
        drag_resp.dnd_set_drag_payload(CollectionDrag {
            collection_id: summary.id,
            video_id: item.video_id.clone(),
        });
    }
    drag_resp
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Drag to reorder"));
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

    let play_label = format!("Play {title_str}");
    thumb_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &play_label));
    text_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title_str));
    let right_clicked = thumb_resp.secondary_clicked()
        || text_resp.secondary_clicked()
        || row_resp.secondary_clicked();
    if thumb_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        || text_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        state.open_menu = None;
        acts.push(UiAction::PlayCollection {
            collection_id: summary.id,
            start_video_id: Some(item.video_id.clone()),
        });
    }

    let mut dui = ui.new_child(egui::UiBuilder::new().max_rect(dots_rect));
    let dots_resp = draw_icon_btn(
        &mut dui,
        ("fp45d7c-col-dots", summary.id, &item.video_id),
        CGlyph::Dots,
        &format!("More actions for {title_str}"),
        metrics.dots_size,
        menu_open,
        pal,
    );
    if dots_resp.clicked() || right_clicked {
        if menu_open && !right_clicked {
            state.open_menu = None;
        } else {
            state.open_menu = Some(LocalColMenuState {
                anchor: dots_resp.rect,
                opened_at: now,
                collection_id: summary.id,
                video_id: item.video_id.clone(),
                title: title_str.to_owned(),
                position: item.position,
                item_count: summary.item_count,
                is_fav,
            });
        }
    }
}

fn draw_local_col_menu(
    ctx: &egui::Context,
    state: &mut LocalColUiState,
    now: f64,
    pal: &CollectionPalette,
    acts: &mut Vec<UiAction>,
) {
    let Some(menu) = state.open_menu.clone() else {
        return;
    };
    let reduced = ctx.global_style().animation_time == 0.0;
    let enter_t = if reduced {
        1.0
    } else {
        ((now - menu.opened_at) / design::SHELL_POPUP_ANIM_SECS as f64).clamp(0.0, 1.0) as f32
    };
    if enter_t < 1.0 {
        ctx.request_repaint();
    }
    let screen = ctx.content_rect();
    let menu_w = design::COLLECTION_MENU_W.min((screen.width() - 16.0).max(160.0));
    let est_h = 228.0;
    let x = (menu.anchor.right() - menu_w).clamp(
        screen.left() + 8.0,
        (screen.right() - menu_w - 8.0).max(8.0),
    );
    let y = if menu.anchor.bottom() + 6.0 + est_h > screen.bottom() - 8.0 {
        (menu.anchor.top() - est_h - 6.0).max(screen.top() + 8.0)
    } else {
        menu.anchor.bottom() + 6.0
    };

    let dark = ctx.global_style().visuals.dark_mode;
    let pp = design::PopupPalette::for_theme(dark);
    let mut close_now = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut popup_rect = Rect::NOTHING;
    egui::Area::new(Id::unique("fp45d7c-local-col-menu"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos2(x, y))
        .show(ctx, |ui| {
            ui.set_width(menu_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let inner = egui::Frame::NONE
                .fill(design::shell_popup_bg(dark))
                .stroke(Stroke::new(
                    1.0,
                    if dark {
                        Color32::from_rgb(0x41, 0x43, 0x4B)
                    } else {
                        pp.border
                    },
                ))
                .corner_radius(CornerRadius::same(design::COLLECTION_MENU_RADIUS as u8))
                .shadow(egui::Shadow {
                    offset: [0, 13],
                    blur: 32,
                    spread: 0,
                    color: Color32::from_black_alpha(170),
                })
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    let iw = menu_w - 10.0;
                    ui.set_width(iw);
                    ui.spacing_mut().item_spacing.y = 2.0;

                    if menu_row(ui, "Move up", CGlyph::Up, menu.position > 0, false, iw, pal) {
                        acts.push(UiAction::MoveCollectionItem {
                            collection_id: menu.collection_id,
                            video_id: menu.video_id.clone(),
                            destination: CollectionMove::Up,
                        });
                        close_now = true;
                    }
                    if menu_row(
                        ui,
                        "Move down",
                        CGlyph::Down,
                        menu.position + 1 < menu.item_count as i64,
                        false,
                        iw,
                        pal,
                    ) {
                        acts.push(UiAction::MoveCollectionItem {
                            collection_id: menu.collection_id,
                            video_id: menu.video_id.clone(),
                            destination: CollectionMove::Down,
                        });
                        close_now = true;
                    }
                    menu_divider(ui, iw);
                    if menu_row(
                        ui,
                        "Copy to collection…",
                        CGlyph::Copy,
                        true,
                        false,
                        iw,
                        pal,
                    ) {
                        state.transfer = Some(TransferDialogState {
                            src_collection_id: menu.collection_id,
                            video_id: menu.video_id.clone(),
                            title: menu.title.clone(),
                            move_item: false,
                            selected_dst: None,
                        });
                        close_now = true;
                    }
                    if menu_row(
                        ui,
                        "Move to collection…",
                        CGlyph::Move,
                        true,
                        false,
                        iw,
                        pal,
                    ) {
                        state.transfer = Some(TransferDialogState {
                            src_collection_id: menu.collection_id,
                            video_id: menu.video_id.clone(),
                            title: menu.title.clone(),
                            move_item: true,
                            selected_dst: None,
                        });
                        close_now = true;
                    }
                    menu_divider(ui, iw);
                    let rm_label = if menu.is_fav {
                        "Remove from Local Favorites"
                    } else {
                        "Remove from Local Watch Later"
                    };
                    if menu_row(ui, rm_label, CGlyph::Trash, true, true, iw, pal) {
                        acts.push(UiAction::RemoveCollectionItem {
                            collection_id: menu.collection_id,
                            video_id: menu.video_id.clone(),
                        });
                        close_now = true;
                    }
                });
            popup_rect = inner.response.rect;
        });

    if !close_now
        && (design::scrolled_outside(ctx, popup_rect)
            || (ctx.input(|i| i.pointer.any_pressed())
                && ctx
                    .input(|i| i.pointer.interact_pos())
                    .is_some_and(|pos| !popup_rect.contains(pos) && !menu.anchor.contains(pos))))
    {
        close_now = true;
    }
    if close_now {
        state.open_menu = None;
    }
}

fn menu_row(
    ui: &mut Ui,
    label: &str,
    glyph: CGlyph,
    enabled: bool,
    danger: bool,
    width: f32,
    pal: &CollectionPalette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, 35.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let dark = ui.visuals().dark_mode;
    let pp = design::PopupPalette::for_theme(dark);
    let hovered = enabled && (resp.hovered() || ui.rect_contains_pointer(rect));
    if hovered {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(7),
            if dark {
                Color32::from_white_alpha(23)
            } else {
                pp.hover_bg
            },
        );
    }
    let col =
        if danger { pal.danger } else { pp.text }.gamma_multiply(if enabled { 1.0 } else { 0.35 });
    paint_glyph(
        ui.painter(),
        glyph,
        pos2(rect.left() + 18.0, rect.center().y),
        16.0,
        col,
    );
    ui.painter().text(
        pos2(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        col,
    );
    enabled
        && resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

fn menu_divider(ui: &mut Ui, width: f32) {
    let dark = ui.visuals().dark_mode;
    let stroke_col = if dark {
        Color32::from_rgb(0x30, 0x31, 0x37)
    } else {
        design::PopupPalette::for_theme(false).divider
    };
    let (rect, _) = ui.allocate_exact_size(vec2(width, 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(rect.left() + 4.0, rect.center().y),
            pos2(rect.right() - 4.0, rect.center().y),
        ],
        Stroke::new(1.0, stroke_col),
    );
}

fn draw_transfer_dialog(
    ctx: &egui::Context,
    props: &LibraryPageProps<'_>,
    state: &mut LocalColUiState,
    pal: &CollectionPalette,
    acts: &mut Vec<UiAction>,
) {
    let Some(mut dlg) = state.transfer.clone() else {
        return;
    };
    let targets: Vec<&CollectionSummary> = props
        .collections
        .iter()
        .filter(|c| c.id != dlg.src_collection_id)
        .collect();
    if dlg.selected_dst.is_none() || targets.iter().all(|c| Some(c.id) != dlg.selected_dst) {
        dlg.selected_dst = targets.first().map(|c| c.id);
    }
    let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
    let dlg_w = design::COLLECTION_DIALOG_W.min((ctx.content_rect().width() - 24.0).max(240.0));
    egui::Window::new("fp45d7c-transfer-dialog")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(dlg_w, 0.0))
        .frame(
            egui::Frame::NONE
                .fill(pal.dialog_bg)
                .stroke(Stroke::new(1.0, pal.dialog_stroke))
                .corner_radius(CornerRadius::same(design::COLLECTION_DIALOG_RADIUS as u8))
                .shadow(egui::Shadow {
                    offset: [0, 16],
                    blur: 52,
                    spread: 0,
                    color: Color32::from_black_alpha(180),
                })
                .inner_margin(egui::Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.set_width(dlg_w - 40.0);
            ui.label(
                RichText::new(if dlg.move_item {
                    "Move to collection"
                } else {
                    "Copy to collection"
                })
                .size(20.0)
                .strong()
                .color(pal.text),
            );
            ui.add_space(6.0);
            ui.label(RichText::new(&dlg.title).size(13.0).color(pal.muted));
            ui.add_space(14.0);
            if targets.is_empty() {
                ui.label(
                    RichText::new("No other collections available.")
                        .size(13.0)
                        .color(pal.muted),
                );
            } else {
                ScrollArea::vertical()
                    .id_salt("fp45d7c-transfer-dests")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        for dst in &targets {
                            let selected = dlg.selected_dst == Some(dst.id);
                            let (bg, st) = if selected {
                                (pal.dest_sel_bg, pal.dest_sel_stroke)
                            } else {
                                (Color32::TRANSPARENT, pal.btn_stroke)
                            };
                            let (rect, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 54.0),
                                Sense::click(),
                            );
                            ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(9),
                                Stroke::new(1.0, st),
                                egui::StrokeKind::Inside,
                            );
                            let g = match dst.kind {
                                CollectionKind::Favorites => CGlyph::Heart,
                                CollectionKind::WatchLater => CGlyph::Clock,
                                CollectionKind::Playlist => CGlyph::Folder,
                            };
                            paint_glyph(
                                ui.painter(),
                                g,
                                pos2(rect.left() + 22.0, rect.center().y),
                                18.0,
                                pal.muted,
                            );
                            let name = match dst.kind {
                                CollectionKind::Favorites => "Local Favorites",
                                CollectionKind::WatchLater => "Local Watch Later",
                                CollectionKind::Playlist => dst.name.as_str(),
                            };
                            let kind_label = match dst.kind {
                                CollectionKind::Favorites => "Local Favorites",
                                CollectionKind::WatchLater => "Local Watch Later",
                                CollectionKind::Playlist => "Local playlist",
                            };
                            ui.painter().text(
                                pos2(rect.left() + 42.0, rect.center().y - 9.0),
                                Align2::LEFT_CENTER,
                                name,
                                FontId::proportional(14.0),
                                pal.text,
                            );
                            ui.painter().text(
                                pos2(rect.left() + 42.0, rect.center().y + 10.0),
                                Align2::LEFT_CENTER,
                                format!(
                                    "{kind_label} · {} video{}",
                                    dst.item_count,
                                    if dst.item_count == 1 { "" } else { "s" }
                                ),
                                FontId::proportional(11.0),
                                pal.muted,
                            );
                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                dlg.selected_dst = Some(dst.id);
                            }
                        }
                    });
            }
            ui.add_space(18.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let confirm_label = if dlg.move_item { "Move" } else { "Copy" };
                let can_confirm = dlg.selected_dst.is_some();
                if draw_action_button(
                    ui,
                    "fp45d7c-xfer-ok",
                    confirm_label,
                    CGlyph::None,
                    true,
                    can_confirm,
                    pal,
                )
                .clicked()
                    && let Some(dst_id) = dlg.selected_dst
                {
                    acts.push(UiAction::TransferCollectionItem {
                        from_collection_id: dlg.src_collection_id,
                        to_collection_id: dst_id,
                        video_id: dlg.video_id.clone(),
                        move_item: dlg.move_item,
                    });
                    close = true;
                }
                if draw_action_button(
                    ui,
                    "fp45d7c-xfer-cancel",
                    "Cancel",
                    CGlyph::None,
                    false,
                    true,
                    pal,
                )
                .clicked()
                {
                    close = true;
                }
            });
        });
    state.transfer = if close { None } else { Some(dlg) };
}

#[allow(clippy::too_many_arguments)]
fn draw_list_footer(
    ui: &mut Ui,
    list_w: f32,
    loading: bool,
    failed: bool,
    exhausted: bool,
    loading_text: &str,
    failed_text: &str,
    end_text: &str,
    pal: &CollectionPalette,
) {
    let text = if loading {
        Some((loading_text, true))
    } else if failed {
        Some((failed_text, false))
    } else if exhausted {
        Some((end_text, false))
    } else {
        None
    };
    if let Some((txt, spin)) = text {
        let (fr, _) = ui.allocate_exact_size(vec2(list_w, 48.0), Sense::hover());
        if ui.is_rect_visible(fr) {
            let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(fr).layout(
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
            ));
            if spin {
                fui.horizontal(|ui| {
                    ui.spinner();
                    ui.add_space(6.0);
                    ui.label(RichText::new(txt).size(12.0).color(pal.muted));
                });
            } else {
                fui.label(RichText::new(txt).size(12.0).color(pal.muted));
            }
        }
    }
}

// ---------- Account Watch Later ----------

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_account_watch_later_page(
    ui: &mut Ui,
    signed_in: bool,
    signing_in: bool,
    feed_note: Option<&str>,
    loading: bool,
    cards: &[VideoCard],
    topic_chips: &[ChipOption],
    links: &[DiscoveryLink],
    continuation: Option<&str>,
    in_flight: bool,
    pagination_failed: bool,
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let pal = collection_palette(ui);
    let appear = design::timed_appear(
        ui,
        Id::unique("fp45d7c-account-wl-appear"),
        design::COLLECTION_APPEAR_SECS,
    );
    if appear < 1.0 {
        ui.set_opacity(appear);
    }

    let outer_rect = ui.available_rect_before_wrap();
    let outer_w = outer_rect.width().max(180.0);
    let col_w = outer_w.min(design::COLLECTION_MAX_WIDTH);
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

        draw_title_block(
            ui,
            CGlyph::Clock,
            "Watch Later",
            "Videos saved to Watch Later on your Google account",
            col_w,
            &pal,
        );
        if let Some(note) = feed_note {
            draw_notice_banner(ui, note, &pal);
        }

        if !signed_in {
            let btn = if signing_in {
                None
            } else {
                Some(("Sign in with Google", true))
            };
            if draw_empty_state(
                ui,
                CGlyph::User,
                "Sign in to view Watch Later",
                "Your local Watch Later is available without signing in.",
                btn,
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
            ui.add_space(10.0);
        }

        if !links.is_empty() {
            egui::CollapsingHeader::new(tr!(phase6_channels_playlists))
                .id_salt("account-wl-links")
                .default_open(false)
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("account-wl-links-scroll")
                        .max_height(165.0)
                        .show(ui, |ui| {
                            for link in links {
                                ui.horizontal(|ui| {
                                    let kind = match link.target {
                                        RemoteTarget::Channel(_) => tr!(phase6_channel),
                                        RemoteTarget::Playlist(_) => tr!(phase6_playlist),
                                    };
                                    if ui.link(&link.title).clicked() {
                                        acts.push(UiAction::OpenRemote(link.target.clone()));
                                    }
                                    ui.weak(kind);
                                });
                            }
                        });
                });
            ui.add_space(10.0);
        }

        let list_w = ui.available_width().max(180.0);
        let metrics = design::library_list_metrics(outer_w);
        if loading && cards.is_empty() {
            for _ in 0..4 {
                draw_skeleton_row(ui, list_w, metrics, &pal);
                ui.add_space(design::COLLECTION_ROW_GAP);
            }
            return;
        }
        if cards.is_empty() {
            draw_empty_state(
                ui,
                CGlyph::Clock,
                "Nothing in Watch Later",
                "Videos saved to Watch Later on your Google account will appear here.",
                None,
                false,
                &pal,
            );
            return;
        }

        let stride = metrics.min_row_h + design::COLLECTION_ROW_GAP;
        let mut scroll = ScrollArea::vertical()
            .id_salt("account-watch-later-scroll")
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
                draw_account_wl_row(ui, list_w, metrics, card, thumbs, &pal, acts);
                ui.allocate_exact_size(vec2(list_w, design::COLLECTION_ROW_GAP), Sense::hover());
            }
            if end < cards.len() {
                let rem = (total_h - end as f32 * stride).max(0.0);
                if rem > 0.0 {
                    ui.allocate_exact_size(vec2(list_w, rem), Sense::hover());
                }
            }
            draw_list_footer(
                ui,
                list_w,
                loading || in_flight,
                pagination_failed,
                continuation.is_none(),
                "Loading more…",
                "Couldn't load more videos.",
                "End of list",
                &pal,
            );
        });

        let offset_y = out.state.clamped_offset().y;
        *scroll_y = offset_y;
        let remaining = out.content_size.y - (offset_y + out.inner_rect.height());
        if let Some(tok) = continuation
            && !pagination_failed
            && !loading
            && !in_flight
            && remaining <= design::COLLECTION_AUTO_LOAD_PX
        {
            let auto_id = Id::unique("fp45d7c-account-wl-auto");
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
    draw_card_action_menu(ui.ctx(), ACCOUNT_WL_MENU_SRC, card_ctx, acts);
}

#[allow(clippy::too_many_arguments)]
fn draw_account_wl_row(
    ui: &mut Ui,
    row_w: f32,
    metrics: HistoryRowMetrics,
    card: &VideoCard,
    thumbs: &mut ThumbCache,
    pal: &CollectionPalette,
    acts: &mut Vec<UiAction>,
) {
    let row_h = metrics.min_row_h;
    let (row_rect, row_resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::hover());
    if !ui.is_rect_visible(row_rect) {
        return;
    }
    let menu_open = card_menu_open_for(ui.ctx(), ACCOUNT_WL_MENU_SRC, &card.id);
    let hovered = ui.rect_contains_pointer(row_rect) || row_resp.hovered() || menu_open;
    let ht = design::timed_bool(
        ui,
        ui.make_persistent_id(("fp45d7c-awl-row-h", &card.id)),
        hovered,
        design::SHELL_HOVER_SECS,
    );
    if ht > 0.01 {
        ui.painter().rect_filled(
            row_rect,
            CornerRadius::same(design::HISTORY_ROW_RADIUS as u8),
            pal.row_hover.gamma_multiply(ht),
        );
    }

    let thumb_rect = Rect::from_min_size(
        pos2(
            row_rect.left() + metrics.pad,
            row_rect.center().y - metrics.thumb_h * 0.5,
        ),
        vec2(metrics.thumb_w, metrics.thumb_h),
    );
    let dots_rect = Rect::from_center_size(
        pos2(
            row_rect.right() - metrics.pad - metrics.dots_size * 0.5,
            row_rect.center().y,
        ),
        vec2(metrics.dots_size, metrics.dots_size),
    );
    let text_left = thumb_rect.right() + metrics.text_gap;
    let text_right = (dots_rect.left() - metrics.text_gap).max(text_left + 40.0);
    let text_rect = Rect::from_min_max(
        pos2(text_left, row_rect.top() + metrics.pad),
        pos2(text_right, row_rect.bottom() - metrics.pad),
    );

    let clickable = !card.unavailable && !card.id.is_empty();
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let thumb_resp = ui.interact(
        thumb_rect,
        ui.make_persistent_id(("fp45d7c-awl-th", &card.id)),
        sense,
    );
    let text_resp = ui.interact(
        text_rect,
        ui.make_persistent_id(("fp45d7c-awl-tx", &card.id)),
        sense,
    );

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
    draw_thumb(
        ui,
        thumbs,
        thumb_rect,
        &card.thumbnail_url,
        badge,
        card.is_live,
        pal,
    );

    let mut title_job = egui::text::LayoutJob::single_section(
        card.title.clone(),
        egui::TextFormat {
            font_id: FontId::proportional(metrics.title_size),
            color: pal.text,
            line_height: Some((metrics.title_size * 1.35).round()),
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
    let line1 = if !card.channel.trim().is_empty() {
        Some(card.channel.as_str())
    } else {
        None
    };
    let line2 = if card.unavailable {
        Some("Unavailable")
    } else if !card.meta.trim().is_empty() {
        Some(card.meta.as_str())
    } else {
        None
    };
    let make_meta = |s: &str| {
        let mut job = egui::text::LayoutJob::single_section(
            s.to_owned(),
            egui::TextFormat {
                font_id: FontId::proportional(metrics.meta_size),
                color: pal.muted,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: text_rect.width().max(40.0),
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        ui.painter().layout_job(job)
    };
    let m1 = line1.map(make_meta);
    let m2 = line2.map(make_meta);
    let block_h = title_g.size().y
        + m1.as_ref().map_or(0.0, |g| 5.0 + g.size().y)
        + m2.as_ref().map_or(0.0, |g| 3.0 + g.size().y);
    // D4B.1: top-anchor the block to the thumbnail for the responsive library
    // list geometry instead of vertically centering it in the row (the title
    // must stay near the top of the thumbnail at every window width).
    let mut y = design::library_text_block_top(&metrics, row_rect, thumb_rect, block_h);
    let th = title_g.size().y;
    ui.painter()
        .galley(pos2(text_rect.left(), y), title_g, pal.text);
    y += th;
    if let Some(g) = m1 {
        y += 5.0;
        let h = g.size().y;
        ui.painter().galley(pos2(text_rect.left(), y), g, pal.muted);
        y += h;
    }
    if let Some(g) = m2 {
        y += 3.0;
        ui.painter().galley(pos2(text_rect.left(), y), g, pal.muted);
    }

    let open_label = format!("Open {}", card.title);
    thumb_resp
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, clickable, &open_label));
    text_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, clickable, &card.title));
    let right_clicked = thumb_resp.secondary_clicked()
        || text_resp.secondary_clicked()
        || row_resp.secondary_clicked();
    if clickable
        && (thumb_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            || text_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked())
    {
        acts.push(UiAction::OpenWatch(card.id.clone()));
    }

    if !card.unavailable && !card.id.is_empty() {
        let mut dui = ui.new_child(egui::UiBuilder::new().max_rect(dots_rect));
        let dots_resp = draw_icon_btn(
            &mut dui,
            ("fp45d7c-awl-dots", &card.id),
            CGlyph::Dots,
            &format!("More actions for {}", card.title),
            metrics.dots_size,
            menu_open,
            pal,
        );
        if dots_resp.clicked() {
            open_card_menu(ui.ctx(), card, dots_resp.rect, None, ACCOUNT_WL_MENU_SRC);
        } else if right_clicked {
            let ptr = ui.input(|i| i.pointer.interact_pos());
            open_card_menu(ui.ctx(), card, dots_resp.rect, ptr, ACCOUNT_WL_MENU_SRC);
        }
    }
}

// ---------- Account Liked Videos ----------

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_account_liked_page(
    ui: &mut Ui,
    signed_in: bool,
    private_mode: bool,
    signing_in: bool,
    loading: bool,
    in_flight: bool,
    loaded: bool,
    failed: bool,
    capped: bool,
    cards: &[VideoCard],
    continuation: Option<&str>,
    card_ctx: &CardViewCtx<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let pal = collection_palette(ui);
    let appear = design::timed_appear(
        ui,
        Id::unique("account-liked-appear"),
        design::COLLECTION_APPEAR_SECS,
    );
    if appear < 1.0 {
        ui.set_opacity(appear);
    }

    let outer_rect = ui.available_rect_before_wrap();
    let outer_w = outer_rect.width().max(180.0);
    let col_w = outer_w.min(design::COLLECTION_MAX_WIDTH);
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

        draw_title_block(
            ui,
            CGlyph::Liked,
            "Liked videos",
            "Videos liked on your Google account",
            col_w,
            &pal,
        );

        if private_mode {
            draw_empty_state(
                ui,
                CGlyph::User,
                "Unavailable in private session",
                "Exit private session to view your Google account's liked videos.",
                None,
                false,
                &pal,
            );
            return;
        }
        if !signed_in {
            let btn = if signing_in {
                None
            } else {
                Some(("Sign in with Google", true))
            };
            if draw_empty_state(
                ui,
                CGlyph::User,
                "Sign in to view Liked videos",
                "Your local Favorites remain available without signing in.",
                btn,
                signing_in,
                &pal,
            ) {
                acts.push(UiAction::SignIn);
            }
            return;
        }

        let list_w = ui.available_width().max(180.0);
        let metrics = design::library_list_metrics(outer_w);
        if loading && cards.is_empty() {
            for _ in 0..4 {
                draw_skeleton_row(ui, list_w, metrics, &pal);
                ui.add_space(design::COLLECTION_ROW_GAP);
            }
            return;
        }
        if failed && !loaded {
            if draw_empty_state(
                ui,
                CGlyph::Liked,
                "Unable to load Liked videos",
                "Check your connection and try again.",
                Some(("Retry", true)),
                false,
                &pal,
            ) {
                acts.push(UiAction::RetryAccountLikedVideos);
            }
            return;
        }
        if cards.is_empty() {
            draw_empty_state(
                ui,
                CGlyph::Liked,
                "No liked videos yet",
                "Videos you like on your Google account will appear here.",
                None,
                false,
                &pal,
            );
            return;
        }

        let stride = account_liked_row_h(&metrics) + design::COLLECTION_ROW_GAP;
        let scroll = ScrollArea::vertical()
            .id_salt("account-liked-scroll")
            .auto_shrink([false, false]);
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
            for (offset, card) in cards[first..end].iter().enumerate() {
                let index = first + offset;
                draw_account_liked_row(ui, list_w, index, metrics, card, thumbs, &pal, acts);
                ui.allocate_exact_size(vec2(list_w, design::COLLECTION_ROW_GAP), Sense::hover());
            }
            if end < cards.len() {
                let rem = (total_h - end as f32 * stride).max(0.0);
                if rem > 0.0 {
                    ui.allocate_exact_size(vec2(list_w, rem), Sense::hover());
                }
            }
            draw_account_liked_footer(
                ui,
                list_w,
                in_flight && loaded,
                failed && loaded,
                capped,
                continuation.is_none(),
                &pal,
                acts,
            );
        });

        let offset_y = out.state.clamped_offset().y;
        let remaining = out.content_size.y - (offset_y + out.inner_rect.height());
        if let Some(tok) = continuation
            && !failed
            && !capped
            && !loading
            && !in_flight
            && remaining <= design::COLLECTION_AUTO_LOAD_PX
        {
            let auto_id = Id::unique("account-liked-auto-load");
            let now = ui.input(|i| i.time);
            let prev = ui.ctx().data(|d| d.get_temp::<(String, f64)>(auto_id));
            let cooled_down = prev
                .as_ref()
                .is_none_or(|(last, at)| last != tok || (now - *at) >= 2.0);
            if cooled_down {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(auto_id, (tok.to_owned(), now)));
                acts.push(UiAction::LoadMoreAccountLikedVideos);
            }
        }
    }
    draw_card_action_menu(ui.ctx(), ACCOUNT_LIKED_MENU_SRC, card_ctx, acts);
}

#[allow(clippy::too_many_arguments)]
fn draw_account_liked_footer(
    ui: &mut Ui,
    list_w: f32,
    loading_more: bool,
    failed_more: bool,
    capped: bool,
    exhausted: bool,
    pal: &CollectionPalette,
    acts: &mut Vec<UiAction>,
) {
    if failed_more {
        let (fr, _) = ui.allocate_exact_size(vec2(list_w, 48.0), Sense::hover());
        if ui.is_rect_visible(fr) {
            let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(fr).layout(
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
            ));
            fui.horizontal(|ui| {
                ui.label(
                    RichText::new("Couldn't load more videos.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(8.0);
                if ui.small_button("Retry").clicked() {
                    acts.push(UiAction::RetryAccountLikedVideos);
                }
            });
        }
        return;
    }
    let end_text = if capped {
        "Showing the first 512 videos."
    } else {
        "End of list"
    };
    draw_list_footer(
        ui,
        list_w,
        loading_more,
        false,
        exhausted || capped,
        "Loading more videos…",
        "",
        end_text,
        pal,
    );
}

/// Extra compact row height on Account Liked Videos so top-aligned 2-line
/// titles (including tall emoji/Devanagari lines) plus two stacked metadata
/// lines never clip behind the next row when `metrics.compact` is active.
fn account_liked_row_h(metrics: &HistoryRowMetrics) -> f32 {
    if metrics.compact {
        metrics.min_row_h.max(104.0)
    } else {
        metrics.min_row_h
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_account_liked_row(
    ui: &mut Ui,
    row_w: f32,
    index: usize,
    metrics: HistoryRowMetrics,
    card: &VideoCard,
    thumbs: &mut ThumbCache,
    pal: &CollectionPalette,
    acts: &mut Vec<UiAction>,
) {
    let row_h = account_liked_row_h(&metrics);
    let (row_rect, row_resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::hover());
    if !ui.is_rect_visible(row_rect) {
        return;
    }
    let menu_open = card_menu_open_for(ui.ctx(), ACCOUNT_LIKED_MENU_SRC, &card.id);
    let hovered = ui.rect_contains_pointer(row_rect) || row_resp.hovered() || menu_open;
    let ht = design::timed_bool(
        ui,
        ui.make_persistent_id(("acct-liked-row-h", index, &card.id)),
        hovered,
        design::SHELL_HOVER_SECS,
    );
    if ht > 0.01 {
        ui.painter().rect_filled(
            row_rect,
            CornerRadius::same(design::HISTORY_ROW_RADIUS as u8),
            pal.row_hover.gamma_multiply(ht),
        );
    }

    let thumb_y = if metrics.compact {
        row_rect.top() + metrics.pad
    } else {
        row_rect.center().y - metrics.thumb_h * 0.5
    };
    let thumb_rect = Rect::from_min_size(
        pos2(row_rect.left() + metrics.pad, thumb_y),
        vec2(metrics.thumb_w, metrics.thumb_h),
    );
    let dots_rect = Rect::from_center_size(
        pos2(
            row_rect.right() - metrics.pad - metrics.dots_size * 0.5,
            row_rect.center().y,
        ),
        vec2(metrics.dots_size, metrics.dots_size),
    );
    let text_left = thumb_rect.right() + metrics.text_gap;
    let text_right = (dots_rect.left() - metrics.text_gap).max(text_left + 40.0);
    let text_rect = Rect::from_min_max(
        pos2(text_left, row_rect.top() + metrics.pad),
        pos2(text_right, row_rect.bottom() - metrics.pad),
    );

    let clickable = !card.unavailable && !card.id.is_empty();
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let thumb_resp = ui.interact(
        thumb_rect,
        ui.make_persistent_id(("acct-liked-th", index, &card.id)),
        sense,
    );
    let text_resp = ui.interact(
        text_rect,
        ui.make_persistent_id(("acct-liked-tx", index, &card.id)),
        sense,
    );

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
    draw_thumb(
        ui,
        thumbs,
        thumb_rect,
        &card.thumbnail_url,
        badge,
        card.is_live,
        pal,
    );

    let mut title_job = egui::text::LayoutJob::single_section(
        card.title.clone(),
        egui::TextFormat {
            font_id: FontId::proportional(metrics.title_size),
            color: pal.text,
            line_height: Some((metrics.title_size * 1.35).round()),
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
    let line1 = if !card.channel.trim().is_empty() {
        Some(card.channel.as_str())
    } else {
        None
    };
    let line2 = if card.unavailable {
        Some("Unavailable")
    } else if !card.meta.trim().is_empty() {
        Some(card.meta.as_str())
    } else if card.is_short {
        Some("Short")
    } else {
        None
    };
    let make_meta = |s: &str| {
        let mut job = egui::text::LayoutJob::single_section(
            s.to_owned(),
            egui::TextFormat {
                font_id: FontId::proportional(metrics.meta_size),
                color: pal.muted,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: text_rect.width().max(40.0),
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        ui.painter().layout_job(job)
    };
    let m1 = line1.map(make_meta);
    let m2 = line2.map(make_meta);
    let block_h = title_g.size().y
        + m1.as_ref().map_or(0.0, |g| 5.0 + g.size().y)
        + m2.as_ref().map_or(0.0, |g| 3.0 + g.size().y);
    // D4B.1: top-anchor the block to the thumbnail for the responsive library
    // list geometry instead of vertically centering it in the row (the title
    // must stay near the top of the thumbnail at every window width).
    let mut y = design::library_text_block_top(&metrics, row_rect, thumb_rect, block_h);
    let th = title_g.size().y;
    ui.painter()
        .galley(pos2(text_rect.left(), y), title_g, pal.text);
    y += th;
    if let Some(g) = m1 {
        y += 5.0;
        let h = g.size().y;
        ui.painter().galley(pos2(text_rect.left(), y), g, pal.muted);
        y += h;
    }
    if let Some(g) = m2 {
        y += 3.0;
        ui.painter().galley(pos2(text_rect.left(), y), g, pal.muted);
    }

    let open_label = format!("Open {}", card.title);
    thumb_resp
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, clickable, &open_label));
    text_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, clickable, &card.title));
    let right_clicked = thumb_resp.secondary_clicked()
        || text_resp.secondary_clicked()
        || row_resp.secondary_clicked();
    if clickable
        && (thumb_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            || text_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked())
    {
        acts.push(UiAction::OpenWatch(card.id.clone()));
    }

    if !card.unavailable && !card.id.is_empty() {
        let mut dui = ui.new_child(egui::UiBuilder::new().max_rect(dots_rect));
        let dots_resp = draw_icon_btn(
            &mut dui,
            ("acct-liked-dots", index, &card.id),
            CGlyph::Dots,
            &format!("More actions for {}", card.title),
            metrics.dots_size,
            menu_open,
            pal,
        );
        if dots_resp.clicked() {
            open_card_menu(ui.ctx(), card, dots_resp.rect, None, ACCOUNT_LIKED_MENU_SRC);
        } else if right_clicked {
            let ptr = ui.input(|i| i.pointer.interact_pos());
            open_card_menu(ui.ctx(), card, dots_resp.rect, ptr, ACCOUNT_LIKED_MENU_SRC);
        }
    }
}

// ---------- Tests ----------

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use eframe::egui::{self, RawInput, Rect, pos2, vec2};

    use super::*;
    use crate::platform::PortableStatus;
    use crate::platform::events::PlatformCapabilities;
    use crate::storage::{AutoplayPolicy, GlobalConfig, StorageStats};

    fn collect_texts(out: &egui::FullOutput) -> Vec<String> {
        let mut texts = Vec::new();
        for clipped in &out.shapes {
            if let egui::Shape::Text(t) = &clipped.shape {
                texts.push(t.galley.job.text.clone());
            }
        }
        texts
    }

    #[allow(clippy::too_many_arguments)]
    fn base_props<'a>(
        section: LibrarySection,
        cfg: &'a GlobalConfig,
        stats: &'a StorageStats,
        portable: &'a PortableStatus,
        watched: &'a HashSet<String>,
        collections: &'a [CollectionSummary],
        active_collection_id: Option<i64>,
        items: &'a [CollectionItem],
        has_next: bool,
    ) -> LibraryPageProps<'a> {
        LibraryPageProps {
            section,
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
            background_playback: false,
            default_video_quality: crate::streams::quality::QualityMode::Auto,
            default_shorts_quality: crate::streams::quality::QualityMode::Auto,
            ryd_enabled: false,
            dearrow_enabled: false,
            persist_queue: true,
            autoplay_policy: AutoplayPolicy::default(),
            hide_shorts: false,
            hide_watched: false,
            hide_upcoming: false,
            blocked_channels: &[],
            blocked_keywords: &[],
            watched_ids: watched,
            global_cfg: cfg,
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
            active_collection_id,
            collection_items: items,
            collection_has_next: has_next,
            collection_loading: false,
            collection_load_failed: false,
            collection_next_offset: items.len(),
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
    fn fp45d7c_row_metrics_match_spec_breakpoints() {
        let wide = design::history_row_metrics(960.0);
        assert_eq!(
            (wide.thumb_w, wide.thumb_h, wide.min_row_h),
            (192.0, 108.0, 124.0)
        );
        assert_eq!(
            (wide.title_size, wide.meta_size, wide.text_gap),
            (16.0, 13.0, 16.0)
        );
        let mid = design::history_row_metrics(720.0);
        assert_eq!(
            (mid.thumb_w, mid.thumb_h, mid.min_row_h),
            (160.0, 90.0, 106.0)
        );
        let narrow = design::history_row_metrics(480.0);
        assert_eq!(
            (narrow.thumb_w, narrow.thumb_h, narrow.min_row_h),
            (112.0, 63.0, 80.0)
        );
        assert_eq!(
            (narrow.title_size, narrow.meta_size, narrow.text_gap),
            (14.0, 12.0, 12.0)
        );
        assert_eq!(design::COLLECTION_AUTO_LOAD_PX, 420.0);
        assert_eq!(design::COLLECTION_SEARCH_H, 38.0);
        assert_eq!(design::COLLECTION_SEARCH_RADIUS, 19.0);
        assert_eq!(design::COLLECTION_BTN_H, 36.0);
        assert_eq!(wide.dots_size, 32.0);
        assert_eq!(design::COLLECTION_MENU_RADIUS, 11.0);
    }

    #[test]
    fn fp45d7c_local_collection_omits_row_numbers_and_prev_next_and_auto_loads() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let cols = vec![CollectionSummary {
            id: 10,
            kind: CollectionKind::Favorites,
            name: "Favorites".into(),
            item_count: 120,
            updated_at: 100,
            cover_thumb_url: String::new(),
        }];
        let items = vec![
            CollectionItem {
                id: 1,
                collection_id: 10,
                video_id: "vid00000001".into(),
                position: 0,
                title: "First Saved Video".into(),
                channel_name: "Studio A".into(),
                duration: "10:20".into(),
                thumb_url: String::new(),
                added_at: 100,
            },
            CollectionItem {
                id: 2,
                collection_id: 10,
                video_id: "vid00000002".into(),
                position: 1,
                title: "Second Saved Video".into(),
                channel_name: "Studio B".into(),
                duration: "05:15".into(),
                thumb_url: String::new(),
                added_at: 101,
            },
        ];
        let props = base_props(
            LibrarySection::Favorites,
            &cfg,
            &stats,
            &portable,
            &watched,
            &cols,
            Some(10),
            &items,
            true,
        );
        let mut form = LibraryFormState::default();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                draw_local_collection_section(ui, &props, &mut form, &mut thumbs, &mut acts);
            },
        );
        let texts = collect_texts(&out);
        out.textures_delta.clear();

        assert!(texts.iter().any(|t| t == "Local Favorites"));
        assert!(texts.iter().any(|t| t == "Play all"));
        assert!(texts.iter().any(|t| t == "Add to queue"));
        assert!(texts.iter().any(|t| t == "Export CSV"));
        // No visible numeric row indices or Previous/Next/Load More controls.
        assert!(!texts.iter().any(|t| t == "1" || t == "2"));
        assert!(
            !texts
                .iter()
                .any(|t| t == "Previous" || t == "Next" || t == "Load More")
        );
        // Two short rows fit inside viewport, so remaining <= 420px triggers auto-load.
        assert!(acts.iter().any(|a| matches!(
            a,
            UiAction::QueryCollectionItems {
                collection_id: 10,
                offset: 2,
                ..
            }
        )));
    }

    #[test]
    fn fp45d7c_account_watch_later_signed_out_gate_and_no_local_controls() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let watched = HashSet::new();
        let card_ctx = CardViewCtx {
            watched_ids: &watched,
            ..Default::default()
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut acts = Vec::new();
        let mut scroll_y = 0.0;

        // Signed out shows sign-in gate.
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                draw_account_watch_later_page(
                    ui,
                    false,
                    false,
                    None,
                    false,
                    &[],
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
        let texts = collect_texts(&out);
        out.textures_delta.clear();
        assert!(
            texts
                .iter()
                .any(|t| t.contains("Sign in to view Watch Later"))
        );

        // Signed in shows upstream rows without Play all / Add to queue / Export CSV / search.
        let cards = vec![VideoCard {
            id: "acc00000001".into(),
            title: "Account Saved Video".into(),
            channel: "Upstream Channel".into(),
            meta: "12K views · 3 days ago".into(),
            duration: "08:45".into(),
            ..Default::default()
        }];
        acts.clear();
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                draw_account_watch_later_page(
                    ui,
                    true,
                    false,
                    None,
                    false,
                    &cards,
                    &[],
                    &[],
                    Some("tok-wl-2"),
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
        let texts = collect_texts(&out);
        out.textures_delta.clear();
        assert!(texts.iter().any(|t| t == "Watch Later"));
        assert!(texts.iter().any(|t| t == "Account Saved Video"));
        assert!(texts.iter().any(|t| t == "Upstream Channel"));
        assert!(
            !texts
                .iter()
                .any(|t| t == "Play all" || t == "Add to queue" || t == "Export CSV")
        );
        assert!(
            !texts
                .iter()
                .any(|t| t == "Load More" || t == "Previous" || t == "Next")
        );
        assert!(acts.iter().any(|a| matches!(a, UiAction::LoadMoreBrowse)));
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
    fn responsive_sizing_applies_to_watch_later_and_liked_but_not_favorites() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let card_ctx = CardViewCtx {
            watched_ids: &watched,
            ..Default::default()
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut acts = Vec::new();
        let mut scroll_y = 0.0;
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1696.0, 900.0));
        let cols = vec![
            CollectionSummary {
                id: 10,
                kind: CollectionKind::Favorites,
                name: "Favorites".into(),
                item_count: 1,
                updated_at: 100,
                cover_thumb_url: String::new(),
            },
            CollectionSummary {
                id: 11,
                kind: CollectionKind::WatchLater,
                name: "Watch Later".into(),
                item_count: 1,
                updated_at: 100,
                cover_thumb_url: String::new(),
            },
        ];
        let items = vec![CollectionItem {
            id: 1,
            collection_id: 11,
            video_id: "vid00000001".into(),
            position: 0,
            title: "Sample Video".into(),
            channel_name: "Studio".into(),
            duration: "04:00".into(),
            thumb_url: String::new(),
            added_at: 100,
        }];
        let mut form = LibraryFormState::default();

        // Local Watch Later scales up to 384x216 at outer_w = 1696.
        let wl_props = base_props(
            LibrarySection::WatchLater,
            &cfg,
            &stats,
            &portable,
            &watched,
            &cols,
            Some(11),
            &items,
            false,
        );
        let mut out_wl = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                draw_local_collection_section(ui, &wl_props, &mut form, &mut thumbs, &mut acts);
            },
        );
        out_wl.textures_delta.clear();
        assert!(has_rect_of_size(&out_wl, 384.0, 216.0));

        // Local Favorites stays on compact history_row_metrics (192x108).
        let fav_items = vec![CollectionItem {
            collection_id: 10,
            ..items[0].clone()
        }];
        let fav_props = base_props(
            LibrarySection::Favorites,
            &cfg,
            &stats,
            &portable,
            &watched,
            &cols,
            Some(10),
            &fav_items,
            false,
        );
        let mut out_fav = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                draw_local_collection_section(ui, &fav_props, &mut form, &mut thumbs, &mut acts);
            },
        );
        out_fav.textures_delta.clear();
        assert!(has_rect_of_size(&out_fav, 192.0, 108.0));
        assert!(!has_rect_of_size(&out_fav, 384.0, 216.0));

        // Account Watch Later and Account Liked Videos both scale to 384x216 at outer_w = 1696.
        let cards = vec![VideoCard {
            id: "acc00000001".into(),
            title: "Account Video".into(),
            channel: "Channel".into(),
            duration: "06:00".into(),
            ..Default::default()
        }];
        let mut out_awl = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                draw_account_watch_later_page(
                    ui,
                    true,
                    false,
                    None,
                    false,
                    &cards,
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
        out_awl.textures_delta.clear();
        assert!(has_rect_of_size(&out_awl, 384.0, 216.0));

        let mut out_lk = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                draw_account_liked_page(
                    ui,
                    true,
                    false,
                    false,
                    false,
                    false,
                    true,
                    false,
                    false,
                    &cards,
                    None,
                    &card_ctx,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out_lk.textures_delta.clear();
        assert!(has_rect_of_size(&out_lk, 384.0, 216.0));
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

    fn d4b1_assert_top_aligned(label: &str, out: &egui::FullOutput, w: f32, min_texts: usize) {
        let thumb = d4b1_first_thumbnail(out)
            .unwrap_or_else(|| panic!("{label} thumbnail missing at width {w}"));
        let texts = d4b1_row_text_block(out, &thumb);
        assert!(texts.len() >= min_texts, "{label} texts at width {w}");
        let off = texts[0].0 - thumb.top();
        assert!(
            (4.0..=8.0).contains(&off),
            "{label} title offset {off} px at width {w}"
        );
        for pair in texts.windows(2) {
            assert!(
                pair[1].0 >= pair[0].0 + pair[0].1 - 1.0,
                "{label} metadata must start below the line above it at width {w}"
            );
        }
    }

    #[test]
    fn d4b1_collections_rows_top_align_title_and_favorites_stay_centered() {
        // D4B.1 (B1–B4, B8 isolation): Local Watch Later, Account Watch Later and
        // Account Liked Videos titles stay top-aligned with their thumbnail
        // (4–8 px offset) at narrow, intermediate and maximized widths with
        // metadata stacked below; Local Favorites (legacy geometry, not part of
        // the redesign) keeps its approved vertically-centered placement.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let card_ctx = CardViewCtx {
            watched_ids: &watched,
            ..Default::default()
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut acts = Vec::new();
        let mut scroll_y = 0.0;
        let cols = vec![
            CollectionSummary {
                id: 10,
                kind: CollectionKind::Favorites,
                name: "Favorites".into(),
                item_count: 1,
                updated_at: 100,
                cover_thumb_url: String::new(),
            },
            CollectionSummary {
                id: 11,
                kind: CollectionKind::WatchLater,
                name: "Watch Later".into(),
                item_count: 1,
                updated_at: 100,
                cover_thumb_url: String::new(),
            },
        ];
        let items = vec![CollectionItem {
            id: 1,
            collection_id: 11,
            video_id: "vid00000001".into(),
            position: 0,
            title: "Sample Video".into(),
            channel_name: "Studio".into(),
            duration: "04:00".into(),
            thumb_url: String::new(),
            added_at: 100,
        }];
        let cards = vec![VideoCard {
            id: "acc00000001".into(),
            title: "Account Saved Video".into(),
            channel: "Channel".into(),
            duration: "06:00".into(),
            ..Default::default()
        }];
        let mut form = LibraryFormState::default();

        for w in [500.0, 800.0, 1696.0] {
            let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 3000.0));

            let wl_props = base_props(
                LibrarySection::WatchLater,
                &cfg,
                &stats,
                &portable,
                &watched,
                &cols,
                Some(11),
                &items,
                false,
            );
            let mut out_wl = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    draw_local_collection_section(ui, &wl_props, &mut form, &mut thumbs, &mut acts);
                },
            );
            out_wl.textures_delta.clear();
            d4b1_assert_top_aligned("Local Watch Later", &out_wl, w, 2);

            let mut out_awl = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    draw_account_watch_later_page(
                        ui,
                        true,
                        false,
                        None,
                        false,
                        &cards,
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
            out_awl.textures_delta.clear();
            d4b1_assert_top_aligned("Account Watch Later", &out_awl, w, 2);

            let mut out_lk = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    draw_account_liked_page(
                        ui,
                        true,
                        false,
                        false,
                        false,
                        false,
                        true,
                        false,
                        false,
                        &cards,
                        None,
                        &card_ctx,
                        &mut thumbs,
                        &mut acts,
                    );
                },
            );
            out_lk.textures_delta.clear();
            d4b1_assert_top_aligned("Account Liked", &out_lk, w, 2);

            // Local Favorites keeps the legacy (pre-redesign) centered placement.
            let fav_items = vec![CollectionItem {
                collection_id: 10,
                ..items[0].clone()
            }];
            let fav_props = base_props(
                LibrarySection::Favorites,
                &cfg,
                &stats,
                &portable,
                &watched,
                &cols,
                Some(10),
                &fav_items,
                false,
            );
            let mut out_fav = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    draw_local_collection_section(
                        ui,
                        &fav_props,
                        &mut form,
                        &mut thumbs,
                        &mut acts,
                    );
                },
            );
            out_fav.textures_delta.clear();
            let thumb = d4b1_first_thumbnail(&out_fav)
                .unwrap_or_else(|| panic!("Favorites thumbnail missing at width {w}"));
            let texts = d4b1_row_text_block(&out_fav, &thumb);
            assert!(!texts.is_empty(), "Favorites title missing at width {w}");
            let off = texts[0].0 - thumb.top();
            assert!(
                off > 8.5,
                "Favorites must keep its legacy centered placement, got {off} px at width {w}"
            );
        }
    }

    #[test]
    fn d4b1_collections_skeleton_placeholders_top_align_with_thumbnail() {
        // D4B.1 (B7): the skeleton placeholder lines of the redesigned collection
        // lists top-anchor to the thumbnail; the legacy (favorites) geometry keeps
        // its centered placeholder.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        for w in [500.0, 800.0, 1696.0] {
            let metrics = design::library_list_metrics(w);
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 400.0))),
                    ..Default::default()
                },
                |ui| {
                    let pal = collection_palette(ui);
                    draw_skeleton_row(ui, w - 12.0, metrics, &pal);
                },
            );
            out.textures_delta.clear();
            let thumb = d4b1_first_thumbnail(&out)
                .unwrap_or_else(|| panic!("skeleton thumbnail missing at width {w}"));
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
        let legacy = design::history_row_metrics(1000.0);
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1012.0, 400.0))),
                ..Default::default()
            },
            |ui| {
                let pal = collection_palette(ui);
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

    #[test]
    fn t9_account_liked_narrow_row_fits_four_lines_without_clipping() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let watched = HashSet::new();
        let card_ctx = CardViewCtx {
            watched_ids: &watched,
            ..Default::default()
        };
        let mut acts = Vec::new();
        let cards = vec![
            VideoCard {
                id: "liked000001".into(),
                title: "I died in my Wife's Dream last night 😂 #couplegoals #tanshi #love #viral #ytshorts #shorts".into(),
                channel: "Tanshi Vlogs".into(),
                meta: "14M views · 2 years ago".into(),
                duration: "0:50".into(),
                ..Default::default()
            },
            VideoCard {
                id: "liked000002".into(),
                title: "Second row immediately below to verify spacing and no overlap".into(),
                channel: "Channel Two".into(),
                meta: "290K views · 2 weeks ago".into(),
                duration: "2:45".into(),
                ..Default::default()
            },
        ];
        // Matches the narrow ~620px window content area (collapsed 56px sidebar).
        let w = 520.0;
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 600.0));
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                draw_account_liked_page(
                    ui,
                    true,
                    false,
                    false,
                    false,
                    false,
                    true,
                    false,
                    false,
                    &cards,
                    None,
                    &card_ctx,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();

        let mut thumbs_rects: Vec<Rect> = out
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Rect(r)
                    if r.rect.height() >= 45.0
                        && (r.rect.width() / r.rect.height() - 16.0 / 9.0).abs() < 0.02 =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect();
        thumbs_rects.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
        thumbs_rects.dedup_by(|a, b| (a.top() - b.top()).abs() < 1.0);
        assert!(thumbs_rects.len() >= 2, "expected two liked rows");
        let (t1, t2) = (thumbs_rects[0], thumbs_rects[1]);
        assert!((t1.width() - 112.0).abs() < 0.5);
        assert!((t1.height() - 63.0).abs() < 0.5);

        let metrics = design::library_list_metrics(w);
        let row1_top = t1.top() - metrics.pad;
        let row1_bottom = row1_top + account_liked_row_h(&metrics);
        let row2_top = t2.top() - metrics.pad;
        assert!(
            row2_top >= row1_bottom + design::COLLECTION_ROW_GAP - 0.5,
            "row 2 ({row2_top}) overlaps row 1 ({row1_bottom})"
        );
        let row1_texts: Vec<(f32, f32)> = out
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Text(t)
                    if t.pos.x > t1.right() + 2.0 && t.pos.y >= row1_top && t.pos.y < row2_top =>
                {
                    Some((t.pos.y, t.galley.size().y))
                }
                _ => None,
            })
            .collect();
        assert!(row1_texts.len() >= 3, "expected title + channel + meta");
        for &(ty, th) in &row1_texts {
            assert!(
                ty + th <= row1_bottom + 0.5,
                "row 1 text [{ty}..{}] clipped past row bottom {row1_bottom}",
                ty + th
            );
        }
    }
}
