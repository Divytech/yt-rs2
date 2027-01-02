//! FP4.5D.7B — Account and Local Subscriptions UI redesign.
use std::collections::{BTreeSet, HashMap};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Shadow,
    Stroke, Ui, pos2, vec2,
};

use crate::api::{ChipOption, DiscoveryLink, RemoteTarget, VideoCard, is_channel_id};
use crate::storage::{LocalSubscription, SubFeedItem, SubscriptionSort};
use crate::thumbs::ThumbCache;

use super::components::{
    CARD_HOVER_SECS, CardViewCtx, card_menu_open_for, card_open_morph_action,
    draw_card_action_menu, open_card_menu, paint_card_avatar, paint_card_thumb,
    paint_clamped_title, paint_dots_btn, paint_hover_quick_actions,
};
use super::design::{self, SubsGridMetrics};
use super::helpers::{LibraryFormState, UiAction};
use super::library_views::LibraryPageProps;

const ACCOUNT_MENU_SRC: &str = "account-subs";
const LOCAL_MENU_SRC: &str = "local-subs";

struct SubsPalette {
    text: Color32,
    muted: Color32,
    panel_bg: Color32,
    panel_stroke: Color32,
    card_hover_bg: Color32,
    card_hover_stroke: Color32,
    thumb_bg: Color32,
    input_bg: Color32,
    input_stroke: Color32,
    input_focus: Color32,
    btn_bg: Color32,
    btn_hover: Color32,
    btn_stroke: Color32,
    primary_bg: Color32,
    primary_hover: Color32,
    primary_fg: Color32,
    chip_bg: Color32,
    chip_hover: Color32,
    chip_stroke: Color32,
    chip_sel_bg: Color32,
    chip_sel_stroke: Color32,
    chip_sel_fg: Color32,
    row_hover: Color32,
    row_sel_bg: Color32,
    row_sel_stroke: Color32,
    icon_fg: Color32,
    icon_hover_bg: Color32,
    danger_bg: Color32,
    danger_hover: Color32,
    danger_stroke: Color32,
    danger_text: Color32,
    notice_bg: Color32,
    notice_stroke: Color32,
    notice_fg: Color32,
    divider: Color32,
}

fn subs_palette(ui: &Ui) -> SubsPalette {
    let v = ui.visuals();
    if v.dark_mode {
        SubsPalette {
            text: Color32::from_rgb(0xEC, 0xED, 0xF0),
            muted: Color32::from_rgb(0xAF, 0xB2, 0xBE),
            panel_bg: Color32::from_rgb(0x10, 0x10, 0x13),
            panel_stroke: Color32::from_rgb(0x2E, 0x2F, 0x34),
            card_hover_bg: Color32::from_rgb(0x15, 0x16, 0x1A),
            card_hover_stroke: Color32::from_rgb(0x2A, 0x2B, 0x32),
            thumb_bg: Color32::from_rgb(0x1C, 0x1D, 0x22),
            input_bg: Color32::from_rgb(0x18, 0x19, 0x1D),
            input_stroke: Color32::from_rgb(0x33, 0x34, 0x3B),
            input_focus: Color32::from_rgb(0x74, 0x7C, 0x90),
            btn_bg: Color32::from_rgb(0x20, 0x21, 0x26),
            btn_hover: Color32::from_rgb(0x33, 0x34, 0x3B),
            btn_stroke: Color32::from_rgb(0x37, 0x39, 0x41),
            primary_bg: Color32::from_rgb(0xE8, 0xE9, 0xEC),
            primary_hover: Color32::WHITE,
            primary_fg: Color32::from_rgb(0x17, 0x18, 0x1B),
            chip_bg: Color32::from_rgb(0x18, 0x19, 0x1E),
            chip_hover: Color32::from_rgb(0x2A, 0x2B, 0x31),
            chip_stroke: Color32::from_rgb(0x2D, 0x2E, 0x34),
            chip_sel_bg: Color32::from_rgb(0x43, 0x28, 0x2E),
            chip_sel_stroke: Color32::from_rgb(0x74, 0x40, 0x47),
            chip_sel_fg: Color32::from_rgb(0xFF, 0xDA, 0xDF),
            row_hover: Color32::from_rgb(0x20, 0x21, 0x26),
            row_sel_bg: Color32::from_rgb(0x30, 0x22, 0x28),
            row_sel_stroke: Color32::from_rgb(0x5A, 0x33, 0x3E),
            icon_fg: Color32::from_rgb(0xC7, 0xCA, 0xD1),
            icon_hover_bg: Color32::from_white_alpha(24),
            danger_bg: Color32::from_rgb(0x8B, 0x29, 0x3D),
            danger_hover: Color32::from_rgb(0xA7, 0x33, 0x4B),
            danger_stroke: Color32::from_rgb(0xA7, 0x3B, 0x53),
            danger_text: Color32::from_rgb(0xFF, 0x8B, 0x9D),
            notice_bg: Color32::from_rgb(0x24, 0x1E, 0x12),
            notice_stroke: Color32::from_rgb(0x65, 0x56, 0x38),
            notice_fg: Color32::from_rgb(0xEF, 0xCF, 0x8B),
            divider: Color32::from_rgb(0x2E, 0x2F, 0x34),
        }
    } else {
        SubsPalette {
            text: v.text_color(),
            muted: v.weak_text_color(),
            panel_bg: Color32::WHITE,
            panel_stroke: Color32::from_rgb(0xD2, 0xD6, 0xDE),
            card_hover_bg: Color32::from_rgb(0xF1, 0xF3, 0xF6),
            card_hover_stroke: Color32::from_rgb(0xD0, 0xD5, 0xDF),
            thumb_bg: Color32::from_rgb(0xE6, 0xE9, 0xEF),
            input_bg: Color32::WHITE,
            input_stroke: Color32::from_rgb(0xC9, 0xCE, 0xD8),
            input_focus: Color32::from_rgb(0x52, 0x62, 0x80),
            btn_bg: Color32::from_rgb(0xEB, 0xED, 0xF1),
            btn_hover: Color32::from_rgb(0xDF, 0xE2, 0xE9),
            btn_stroke: Color32::from_rgb(0xC9, 0xCE, 0xD8),
            primary_bg: Color32::from_rgb(0x1B, 0x1C, 0x24),
            primary_hover: Color32::from_rgb(0x31, 0x33, 0x40),
            primary_fg: Color32::WHITE,
            chip_bg: Color32::from_rgb(0xEC, 0xEE, 0xF2),
            chip_hover: Color32::from_rgb(0xE0, 0xE3, 0xEA),
            chip_stroke: Color32::from_rgb(0xD0, 0xD4, 0xDC),
            chip_sel_bg: Color32::from_rgb(0xF9, 0xDF, 0xE2),
            chip_sel_stroke: Color32::from_rgb(0xD4, 0x88, 0x92),
            chip_sel_fg: Color32::from_rgb(0x6E, 0x1C, 0x26),
            row_hover: Color32::from_rgb(0xED, 0xEF, 0xF3),
            row_sel_bg: Color32::from_rgb(0xF9, 0xE5, 0xE8),
            row_sel_stroke: Color32::from_rgb(0xD6, 0x97, 0xA1),
            icon_fg: Color32::from_rgb(0x41, 0x47, 0x52),
            icon_hover_bg: Color32::from_black_alpha(18),
            danger_bg: Color32::from_rgb(0xB0, 0x2A, 0x43),
            danger_hover: Color32::from_rgb(0x96, 0x20, 0x36),
            danger_stroke: Color32::from_rgb(0xC4, 0x3A, 0x54),
            danger_text: Color32::from_rgb(0xA6, 0x1D, 0x36),
            notice_bg: Color32::from_rgb(0xFF, 0xF6, 0xDF),
            notice_stroke: Color32::from_rgb(0xDC, 0xBA, 0x72),
            notice_fg: Color32::from_rgb(0x6C, 0x49, 0x00),
            divider: Color32::from_rgb(0xD9, 0xDB, 0xE2),
        }
    }
}

#[derive(Clone, Copy)]
enum SGlyph {
    None,
    Search,
    Close,
    Dots,
    Plus,
    Download,
    GridAll,
    User,
    Subs,
    External,
}

fn paint_glyph(p: &egui::Painter, glyph: SGlyph, c: Pos2, sz: f32, col: Color32) {
    let s = sz / 18.0;
    let pt = |x: f32, y: f32| c + vec2((x - 9.0) * s, (y - 9.0) * s);
    let st = Stroke::new((1.6 * s).max(1.2), col);
    match glyph {
        SGlyph::None => {}
        SGlyph::Search => {
            p.circle_stroke(pt(7.8, 7.8), 4.8 * s, st);
            p.line_segment([pt(11.5, 11.5), pt(15.5, 15.5)], st);
        }
        SGlyph::Close => {
            p.line_segment([pt(4.5, 4.5), pt(13.5, 13.5)], st);
            p.line_segment([pt(13.5, 4.5), pt(4.5, 13.5)], st);
        }
        SGlyph::Dots => {
            for x in [4.0, 9.0, 14.0] {
                p.circle_filled(pt(x, 9.0), (1.3 * s).max(1.1), col);
            }
        }
        SGlyph::Plus => {
            p.line_segment([pt(9.0, 3.0), pt(9.0, 15.0)], st);
            p.line_segment([pt(3.0, 9.0), pt(15.0, 9.0)], st);
        }
        SGlyph::Download => {
            p.line_segment([pt(9.0, 2.5), pt(9.0, 11.4)], st);
            p.line_segment([pt(5.2, 7.8), pt(9.0, 11.6)], st);
            p.line_segment([pt(12.8, 7.8), pt(9.0, 11.6)], st);
            p.line_segment([pt(3.0, 12.6), pt(3.0, 15.2)], st);
            p.line_segment([pt(3.0, 15.2), pt(15.0, 15.2)], st);
            p.line_segment([pt(15.0, 15.2), pt(15.0, 12.6)], st);
        }
        SGlyph::GridAll => {
            for (x, y) in [(2.6, 2.6), (10.2, 2.6), (2.6, 10.2), (10.2, 10.2)] {
                let r = Rect::from_min_max(pt(x, y), pt(x + 5.2, y + 5.2));
                p.rect_stroke(r, CornerRadius::same(1), st, egui::StrokeKind::Inside);
            }
        }
        SGlyph::User => {
            p.circle_stroke(pt(9.0, 5.8), 3.0 * s, st);
            let pts = vec![
                pt(3.5, 15.5),
                pt(4.5, 12.2),
                pt(7.0, 10.8),
                pt(11.0, 10.8),
                pt(13.5, 12.2),
                pt(14.5, 15.5),
            ];
            p.add(egui::Shape::line(pts, st));
        }
        SGlyph::Subs => {
            p.line_segment([pt(5.0, 2.8), pt(13.0, 2.8)], st);
            let box_r = Rect::from_min_max(pt(2.4, 5.6), pt(15.6, 15.4));
            p.rect_stroke(box_r, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            let tri = vec![pt(7.4, 8.2), pt(11.6, 10.5), pt(7.4, 12.8)];
            p.add(egui::Shape::convex_polygon(tri, col, Stroke::NONE));
        }
        SGlyph::External => {
            p.line_segment([pt(10.0, 3.0), pt(15.0, 3.0)], st);
            p.line_segment([pt(15.0, 3.0), pt(15.0, 8.0)], st);
            p.line_segment([pt(15.0, 3.0), pt(8.5, 9.5)], st);
            let pts = vec![
                pt(14.8, 10.6),
                pt(14.8, 15.0),
                pt(3.0, 15.0),
                pt(3.0, 3.6),
                pt(7.4, 3.6),
            ];
            p.add(egui::Shape::line(pts, st));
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

#[allow(clippy::too_many_arguments)]
fn draw_subs_button(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    glyph: SGlyph,
    primary: bool,
    danger: bool,
    enabled: bool,
    min_w: Option<f32>,
    pal: &SubsPalette,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), pal.text);
    let icon_gap = if matches!(glyph, SGlyph::None) {
        0.0
    } else {
        22.0
    };
    let natural_w = (galley.size().x + icon_gap + 26.0).max(76.0);
    let w = min_w.map_or(natural_w, |m| m.max(natural_w));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, design::SUBS_BTN_H), sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let hov_t = design::timed_bool(
            ui,
            ui.make_persistent_id(id_salt),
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
        let alpha = if enabled { 1.0 } else { 0.36 };
        let bg = lerp_color(base_bg, hover_bg, hov_t).gamma_multiply(alpha);
        let fg = fg.gamma_multiply(alpha);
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
        let content_w = galley.size().x + icon_gap;
        let mut x = rect.center().x - content_w * 0.5;
        if !matches!(glyph, SGlyph::None) {
            paint_glyph(p, glyph, pos2(x + 7.5, rect.center().y), 15.0, fg);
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

fn draw_subs_chip(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    selected: bool,
    enabled: bool,
    pal: &SubsPalette,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), pal.text);
    let w = (galley.size().x + 24.0).max(48.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, design::SUBS_CHIP_H), sense);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label));
    if ui.is_rect_visible(rect) {
        let hov_t = design::timed_bool(
            ui,
            ui.make_persistent_id(id_salt),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let alpha = if enabled { 1.0 } else { 0.4 };
        let (bg, stroke_c, fg) = if selected {
            (
                pal.chip_sel_bg.gamma_multiply(alpha),
                pal.chip_sel_stroke.gamma_multiply(alpha),
                pal.chip_sel_fg.gamma_multiply(alpha),
            )
        } else {
            (
                lerp_color(pal.chip_bg, pal.chip_hover, hov_t).gamma_multiply(alpha),
                pal.chip_stroke.gamma_multiply(alpha),
                pal.text.gamma_multiply(alpha),
            )
        };
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(8), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, stroke_c),
            egui::StrokeKind::Inside,
        );
        p.text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    }
    if enabled && resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn draw_notice_banner(ui: &mut Ui, text: &str, pal: &SubsPalette) {
    let w = ui.available_width();
    egui::Frame::NONE
        .fill(pal.notice_bg)
        .stroke(Stroke::new(1.0, pal.notice_stroke))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(13, 9))
        .show(ui, |ui| {
            ui.set_width((w - 26.0).max(40.0));
            ui.label(RichText::new(text).size(13.0).color(pal.notice_fg));
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_empty_state(
    ui: &mut Ui,
    glyph: SGlyph,
    title: &str,
    body: &str,
    action_label: Option<&str>,
    action_enabled: bool,
    min_h: f32,
    pal: &SubsPalette,
) -> bool {
    let mut clicked = false;
    let w = ui.available_width().max(140.0);
    egui::Frame::NONE
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0, pal.panel_stroke))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(20, 24))
        .show(ui, |ui| {
            ui.set_width((w - 40.0).max(100.0));
            ui.set_min_height((min_h - 48.0).max(48.0));
            ui.vertical_centered(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                paint_glyph(ui.painter(), glyph, ir.center(), 28.0, pal.muted);
                ui.add_space(6.0);
                ui.label(RichText::new(title).size(17.0).strong().color(pal.text));
                ui.add_space(3.0);
                ui.label(RichText::new(body).size(13.0).color(pal.muted));
                if let Some(lbl) = action_label {
                    ui.add_space(12.0);
                    if draw_subs_button(
                        ui,
                        ("subs-empty-btn", lbl),
                        lbl,
                        SGlyph::None,
                        true,
                        false,
                        action_enabled,
                        None,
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

fn draw_channel_avatar(
    ui: &mut Ui,
    rect: Rect,
    avatar_url: &str,
    name: &str,
    thumbs: &mut ThumbCache,
) {
    if !avatar_url.is_empty()
        && let Some((tex_id, size)) = thumbs.texture(ui, rect, avatar_url)
    {
        let uv = super::pages::square_crop_uv(size);
        egui::Image::new((tex_id, rect.size()))
            .uv(uv)
            .corner_radius(rect.width().min(rect.height()) * 0.5)
            .paint_at(ui, rect);
        return;
    }
    design::paint_initials_avatar(ui, rect, name);
}

#[allow(clippy::too_many_arguments)]
fn draw_subs_video_card(
    ui: &mut Ui,
    card: &VideoCard,
    menu_source: &'static str,
    metrics: SubsGridMetrics,
    card_ctx: &CardViewCtx<'_>,
    thumbs: &mut ThumbCache,
    pal: &SubsPalette,
    acts: &mut Vec<UiAction>,
) {
    let sense = if card.unavailable {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (card_rect, resp) = ui.allocate_exact_size(vec2(metrics.card_w, metrics.card_h), sense);
    if !ui.is_rect_visible(card_rect) {
        return;
    }
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, !card.unavailable, &card.title)
    });
    let menu_open = card_menu_open_for(ui.ctx(), menu_source, &card.id);
    let pointer_in = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| card_rect.contains(p));
    let hovered = !card.unavailable && (resp.hovered() || pointer_in || resp.has_focus());
    let hov_t = design::timed_bool(
        ui,
        resp.id.with((menu_source, "subs-hov")),
        hovered || menu_open,
        CARD_HOVER_SECS,
    );
    if hov_t > 0.01 {
        ui.painter().rect(
            card_rect,
            CornerRadius::same(design::SUBS_CARD_RADIUS as u8),
            pal.card_hover_bg.gamma_multiply(hov_t),
            Stroke::new(
                if resp.has_focus() { 1.5 } else { 1.0 },
                if resp.has_focus() {
                    ui.visuals().selection.stroke.color
                } else {
                    pal.card_hover_stroke.gamma_multiply(hov_t)
                },
            ),
            egui::StrokeKind::Inside,
        );
    }
    if resp.has_focus() {
        design::scroll_focused_into_view(ui, &resp);
    }
    if resp.hovered() && !card.unavailable {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let thumb_rect = Rect::from_min_size(
        card_rect.min + vec2(design::SUBS_CARD_PAD, design::SUBS_CARD_PAD),
        vec2(metrics.thumb_w, metrics.thumb_h),
    );
    paint_card_thumb(ui, thumb_rect, card, card_ctx, Some(thumbs));
    let qa_clicked = paint_hover_quick_actions(ui, thumb_rect, card, resp.id, hovered, acts);

    let info_top = thumb_rect.bottom() + 10.0;
    let av_rect = Rect::from_min_size(
        pos2(thumb_rect.left(), info_top),
        vec2(design::SUBS_CARD_AVATAR, design::SUBS_CARD_AVATAR),
    );
    paint_card_avatar(ui, av_rect, card, Some(thumbs));
    let mut ch_clicked = false;
    if !card.channel_id.is_empty() && is_channel_id(&card.channel_id) {
        let av_resp = ui.interact(av_rect, resp.id.with("subs-av"), Sense::click());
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

    let text_left = av_rect.right() + 9.0;
    let show_dots = !card.unavailable && !card.id.is_empty();
    let dots_rect = Rect::from_min_size(
        pos2(thumb_rect.right() - 28.0, info_top - 2.0),
        vec2(28.0, 30.0),
    );
    let dots_clicked = if show_dots {
        let dr = paint_dots_btn(
            ui,
            dots_rect,
            resp.id.with((menu_source, "subs-dots")),
            &card.title,
            menu_open,
        );
        if dr.clicked() {
            open_card_menu(ui.ctx(), card, dr.rect, None, menu_source);
            true
        } else {
            false
        }
    } else {
        false
    };

    let copy_right = if show_dots {
        dots_rect.left() - 3.0
    } else {
        thumb_rect.right()
    };
    let text_rect = Rect::from_min_max(
        pos2(text_left, info_top),
        pos2(copy_right.max(text_left + 36.0), card_rect.bottom() - 4.0),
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
        metrics.title_size,
        metrics.title_size * 1.32,
        text_rect.width(),
        if card.unavailable {
            pal.muted
        } else {
            pal.text
        },
    );
    if !card.channel.is_empty() {
        let linkable = !card.channel_id.is_empty() && is_channel_id(&card.channel_id);
        let ch_resp = text_ui.add(
            egui::Label::new(
                RichText::new(&card.channel)
                    .size(design::SUBS_META_SIZE)
                    .color(pal.muted),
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
                    .size(design::SUBS_META_SMALL_SIZE)
                    .color(pal.muted),
            )
            .truncate()
            .selectable(false),
        );
    }

    if !card.unavailable && !card.id.is_empty() && resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_card_menu(ui.ctx(), card, card_rect, p, menu_source);
        return;
    }
    if !qa_clicked && !dots_clicked && !ch_clicked && !card.unavailable && resp.clicked() {
        acts.push(card_open_morph_action(card, card_ctx, thumb_rect));
    }
}

fn draw_skeleton_grid(ui: &mut Ui, avail_w: f32, count: usize, pal: &SubsPalette) {
    let m = design::subs_grid_metrics(avail_w);
    let rows = count.div_ceil(m.cols);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = design::SUBS_GRID_GAP_Y;
        for row in 0..rows {
            let start = row * m.cols;
            let end = (start + m.cols).min(count);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = design::SUBS_GRID_GAP_X;
                for _ in start..end {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(m.card_w, m.card_h), Sense::hover());
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let p = ui.painter();
                    let thumb = Rect::from_min_size(
                        rect.min + vec2(design::SUBS_CARD_PAD, design::SUBS_CARD_PAD),
                        vec2(m.thumb_w, m.thumb_h),
                    );
                    p.rect_filled(
                        thumb,
                        CornerRadius::same(design::SUBS_THUMB_RADIUS as u8),
                        pal.thumb_bg,
                    );
                    let av = Rect::from_min_size(
                        pos2(thumb.left(), thumb.bottom() + 10.0),
                        vec2(design::SUBS_CARD_AVATAR, design::SUBS_CARD_AVATAR),
                    );
                    p.circle_filled(av.center(), design::SUBS_CARD_AVATAR * 0.5, pal.thumb_bg);
                    let lx = av.right() + 9.0;
                    let lw = (thumb.right() - lx).max(32.0);
                    p.rect_filled(
                        Rect::from_min_size(pos2(lx, av.top() + 3.0), vec2(lw * 0.85, 11.0)),
                        CornerRadius::same(5),
                        pal.thumb_bg,
                    );
                    p.rect_filled(
                        Rect::from_min_size(pos2(lx, av.top() + 22.0), vec2(lw * 0.55, 10.0)),
                        CornerRadius::same(5),
                        pal.thumb_bg,
                    );
                }
            });
        }
    });
}

// ---------- Account Subscriptions ----------

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_account_subscriptions_page(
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
    let pal = subs_palette(ui);
    let appear = design::timed_appear(
        ui,
        egui::Id::unique("fp45d7b-account-subs-appear"),
        design::SUBS_APPEAR_SECS,
    );
    if appear < 1.0 {
        ui.set_opacity(appear);
    }

    let outer_rect = ui.available_rect_before_wrap();
    let outer_w = outer_rect.width().max(180.0);
    let col_w = outer_w.min(design::SUBS_MAX_WIDTH);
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

        ui.label(
            RichText::new("Subscriptions")
                .size(if col_w < 530.0 {
                    24.0
                } else {
                    design::SUBS_PAGE_TITLE_SIZE
                })
                .strong()
                .color(pal.text),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new("Uploads from your Google account subscriptions.")
                .size(13.0)
                .color(pal.muted),
        );
        if let Some(note) = feed_note {
            ui.add_space(10.0);
            draw_notice_banner(ui, note, &pal);
        }
        ui.add_space(16.0);

        if !signed_in {
            let btn_lbl = if signing_in {
                "Signing in…"
            } else {
                "Sign in with Google"
            };
            if draw_empty_state(
                ui,
                SGlyph::User,
                "Sign in to view subscriptions",
                "Local subscriptions are available without signing in.",
                Some(btn_lbl),
                !signing_in,
                200.0,
                &pal,
            ) {
                acts.push(UiAction::SignIn);
            }
            return;
        }

        if !topic_chips.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(7.0, 7.0);
                for (idx, chip) in topic_chips.iter().enumerate() {
                    if draw_subs_chip(
                        ui,
                        ("acct-subs-chip", idx, &chip.title),
                        &chip.title,
                        chip.selected,
                        !loading,
                        &pal,
                    )
                    .clicked()
                        && !chip.selected
                    {
                        acts.push(UiAction::ApplyChip(chip.clone()));
                    }
                }
            });
            ui.add_space(14.0);
        }

        if !links.is_empty() {
            egui::CollapsingHeader::new(tr!(phase6_channels_playlists))
                .id_salt("account-subs-links")
                .default_open(false)
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("account-subs-links-scroll")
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
            ui.add_space(12.0);
        }

        let grid_w = ui.available_width().max(180.0);
        if loading && cards.is_empty() {
            draw_skeleton_grid(ui, grid_w, 8, &pal);
            return;
        }
        if cards.is_empty() {
            draw_empty_state(
                ui,
                SGlyph::Subs,
                "No subscriptions to show",
                "Check your filters or refresh this feed.",
                None,
                false,
                200.0,
                &pal,
            );
            return;
        }

        let m = design::subs_grid_metrics(grid_w);
        let total_rows = cards.len().div_ceil(m.cols);
        let stride = m.card_h + design::SUBS_GRID_GAP_Y;
        let mut scroll = ScrollArea::vertical()
            .id_salt("account-subs-scroll")
            .auto_shrink([false, false]);
        if let Some(y) = pending_scroll_y {
            scroll = scroll.vertical_scroll_offset(y.max(0.0));
        }
        let out = scroll.show_viewport(ui, |ui, viewport| {
            ui.set_width(grid_w);
            ui.spacing_mut().item_spacing.y = 0.0;
            let first = ((viewport.min.y - 40.0).max(0.0) / stride).floor() as usize;
            let first = first.min(total_rows);
            let end = (((viewport.max.y + 40.0).max(0.0) / stride).ceil() as usize).min(total_rows);
            if first > 0 {
                ui.allocate_exact_size(vec2(grid_w, first as f32 * stride), Sense::hover());
            }
            for r in first..end {
                let start_i = r * m.cols;
                let end_i = (start_i + m.cols).min(cards.len());
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = design::SUBS_GRID_GAP_X;
                    for card in &cards[start_i..end_i] {
                        draw_subs_video_card(
                            ui,
                            card,
                            ACCOUNT_MENU_SRC,
                            m,
                            card_ctx,
                            thumbs,
                            &pal,
                            acts,
                        );
                    }
                });
                ui.allocate_exact_size(vec2(grid_w, design::SUBS_GRID_GAP_Y), Sense::hover());
            }
            if end < total_rows {
                let rem = (total_rows - end) as f32 * stride;
                ui.allocate_exact_size(vec2(grid_w, rem), Sense::hover());
            }
            let footer_text = if loading || in_flight {
                Some(("Loading more…", true))
            } else if pagination_failed {
                Some(("Couldn't load more subscriptions.", false))
            } else if continuation.is_none() {
                Some(("End of subscriptions", false))
            } else {
                None
            };
            if let Some((txt, spin)) = footer_text {
                let (fr, _) = ui.allocate_exact_size(vec2(grid_w, 46.0), Sense::hover());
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
        });

        let offset_y = out.state.clamped_offset().y;
        *scroll_y = offset_y;
        let remaining = out.content_size.y - (offset_y + out.inner_rect.height());
        if let Some(tok) = continuation
            && !pagination_failed
            && !loading
            && !in_flight
            && remaining <= design::SUBS_AUTO_LOAD_PX
        {
            let auto_id = egui::Id::unique("fp45d7b-account-subs-auto");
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
    draw_card_action_menu(ui.ctx(), ACCOUNT_MENU_SRC, card_ctx, acts);
}

// ---------- Local Subscriptions ----------

#[derive(Clone, Default)]
struct LocalSubsUiState {
    open_menu: Option<LocalSubMenuState>,
    dialog: Option<LocalSubDialogState>,
}

#[derive(Clone)]
struct LocalSubMenuState {
    anchor: Rect,
    opened_at: f64,
    channel_id: String,
    channel_name: String,
}

#[derive(Clone)]
struct LocalSubDialogState {
    opened_at: f64,
    focus_requested: bool,
    error: Option<String>,
    kind: LocalSubDialogKind,
}

#[derive(Clone)]
enum LocalSubDialogKind {
    AddChannel {
        channel_id: String,
        channel_name: String,
        group_name: String,
    },
    Unsubscribe {
        channel_id: String,
        channel_name: String,
    },
}

fn local_subs_state_id() -> egui::Id {
    egui::Id::unique("fp45d7b-local-subs-ui-state")
}

fn is_short_feed_item(item: &SubFeedItem) -> bool {
    item.duration.eq_ignore_ascii_case("SHORTS")
        || item.title.to_ascii_lowercase().contains("#shorts")
}

pub(super) fn draw_local_subscriptions_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    card_ctx: &CardViewCtx<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let pal = subs_palette(ui);
    let now = ui.input(|i| i.time);
    let state_id = local_subs_state_id();
    let mut state = ui
        .ctx()
        .data(|d| d.get_temp::<LocalSubsUiState>(state_id))
        .unwrap_or_default();

    let appear = design::timed_appear(
        ui,
        egui::Id::unique(("fp45d7b-local-subs-appear", props.active_profile_id)),
        design::SUBS_APPEAR_SECS,
    );
    if appear < 1.0 {
        ui.set_opacity(appear);
    }

    let outer_rect = ui.available_rect_before_wrap();
    let outer_w = outer_rect.width().max(180.0);
    let col_w = outer_w.min(design::SUBS_MAX_WIDTH);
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

        // Header row: title/subtitle + Add channel button.
        let compact_header = col_w < 640.0;
        if compact_header {
            ui.label(
                RichText::new("Local Subscriptions")
                    .size(if col_w < 530.0 {
                        24.0
                    } else {
                        design::SUBS_PAGE_TITLE_SIZE
                    })
                    .strong()
                    .color(pal.text),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Subscriptions stored on this device, separate from your Google account.",
                )
                .size(13.0)
                .color(pal.muted),
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                draw_header_actions(ui, now, &mut state, &pal);
            });
        } else {
            let hdr_h = 54.0;
            let (hdr_rect, _) = ui.allocate_exact_size(vec2(col_w, hdr_h), Sense::hover());
            let mut right_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_max(
                        pos2(hdr_rect.right() - 180.0, hdr_rect.top()),
                        hdr_rect.max,
                    ))
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            if draw_subs_button(
                &mut right_ui,
                "local-subs-add-ch",
                "Add channel",
                SGlyph::Plus,
                true,
                false,
                true,
                None,
                &pal,
            )
            .clicked()
            {
                open_add_channel_dialog(&mut state, form, now);
            }

            let title_rect = Rect::from_min_max(
                hdr_rect.min,
                pos2(
                    (hdr_rect.right() - 188.0).max(hdr_rect.left() + 120.0),
                    hdr_rect.bottom(),
                ),
            );
            let mut left_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(title_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            left_ui.label(
                RichText::new("Local Subscriptions")
                    .size(design::SUBS_PAGE_TITLE_SIZE)
                    .strong()
                    .color(pal.text),
            );
            left_ui.add_space(4.0);
            left_ui.add(
                egui::Label::new(
                    RichText::new(
                        "Subscriptions stored on this device, separate from your Google account.",
                    )
                    .size(13.0)
                    .color(pal.muted),
                )
                .truncate(),
            );
        }

        if props.private_mode {
            ui.add_space(12.0);
            draw_notice_banner(
                ui,
                "Private session active. Feed refresh is disabled.",
                &pal,
            );
        }
        if let Some(msg) = props.storage_notice {
            ui.add_space(10.0);
            draw_notice_banner(ui, msg, &pal);
        }
        ui.add_space(16.0);

        let filtered_subs: Vec<&LocalSubscription> = props
            .subscriptions
            .iter()
            .filter(|s| form.sub_group_filter.is_empty() || s.group_name == form.sub_group_filter)
            .collect();
        let sub_by_channel: HashMap<&str, (&str, &str)> = props
            .subscriptions
            .iter()
            .map(|s| {
                (
                    s.channel_id.as_str(),
                    (s.channel_name.as_str(), s.avatar_url.as_str()),
                )
            })
            .collect();
        let selected_channel_name = form.sub_channel_filter.as_deref().and_then(|cid| {
            props
                .subscriptions
                .iter()
                .find(|s| s.channel_id == cid)
                .map(|s| s.channel_name.as_str())
        });
        let mut feed_items: Vec<&SubFeedItem> = props
            .sub_feed
            .iter()
            .filter(|item| {
                if let Some(cid) = &form.sub_channel_filter
                    && &item.channel_id != cid
                {
                    return false;
                }
                if form.sub_unwatched_only && props.watched_ids.contains(&item.video_id) {
                    return false;
                }
                if form.sub_hide_shorts && is_short_feed_item(item) {
                    return false;
                }
                true
            })
            .collect();
        feed_items.sort_by_key(|item| crate::storage::models::sub_feed_sort_key(item));

        let body_rect = ui.available_rect_before_wrap();
        ui.allocate_space(body_rect.size());
        if body_rect.width() < design::SUBS_PANEL_STACK_BP {
            // Narrow layout: channel panel stacked above uploads grid inside one ScrollArea.
            let mut body_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(body_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            ScrollArea::vertical()
                .id_salt("local-subs-stacked-scroll")
                .auto_shrink([false, false])
                .show(&mut body_ui, |ui| {
                    let w = ui.available_width().max(180.0);
                    draw_channel_panel(
                        ui,
                        w,
                        Some(230.0),
                        props.subscriptions,
                        &filtered_subs,
                        form,
                        thumbs,
                        now,
                        &mut state,
                        &pal,
                        acts,
                    );
                    ui.add_space(18.0);
                    draw_uploads_column(
                        ui,
                        w,
                        selected_channel_name,
                        props.subscriptions.is_empty(),
                        props.sub_refreshing,
                        &feed_items,
                        &sub_by_channel,
                        form,
                        card_ctx,
                        thumbs,
                        false,
                        &pal,
                        acts,
                    );
                });
        } else {
            let (panel_w, col_gap) = design::subs_channel_panel_metrics(body_rect.width());
            let left_rect = Rect::from_min_max(
                body_rect.min,
                pos2(body_rect.left() + panel_w, body_rect.bottom()),
            );
            let right_rect = Rect::from_min_max(
                pos2(left_rect.right() + col_gap, body_rect.top()),
                body_rect.max,
            );
            let mut left_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(left_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            draw_channel_panel(
                &mut left_ui,
                panel_w,
                None,
                props.subscriptions,
                &filtered_subs,
                form,
                thumbs,
                now,
                &mut state,
                &pal,
                acts,
            );
            let mut right_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            draw_uploads_column(
                &mut right_ui,
                right_rect.width().max(180.0),
                selected_channel_name,
                props.subscriptions.is_empty(),
                props.sub_refreshing,
                &feed_items,
                &sub_by_channel,
                form,
                card_ctx,
                thumbs,
                true,
                &pal,
                acts,
            );
        }
    }

    draw_card_action_menu(ui.ctx(), LOCAL_MENU_SRC, card_ctx, acts);
    draw_channel_menu(ui.ctx(), &mut state, now, &pal, acts);
    draw_local_subs_dialog(ui.ctx(), props.subscriptions, &mut state, now, &pal, acts);
    ui.ctx().data_mut(|d| d.insert_temp(state_id, state));
}

fn draw_header_actions(ui: &mut Ui, now: f64, state: &mut LocalSubsUiState, pal: &SubsPalette) {
    if draw_subs_button(
        ui,
        "local-subs-add-ch-compact",
        "Add channel",
        SGlyph::Plus,
        true,
        false,
        true,
        None,
        pal,
    )
    .clicked()
    {
        state.open_menu = None;
        state.dialog = Some(LocalSubDialogState {
            opened_at: now,
            focus_requested: false,
            error: None,
            kind: LocalSubDialogKind::AddChannel {
                channel_id: String::new(),
                channel_name: String::new(),
                group_name: String::new(),
            },
        });
    }
}

fn open_add_channel_dialog(state: &mut LocalSubsUiState, form: &LibraryFormState, now: f64) {
    state.open_menu = None;
    state.dialog = Some(LocalSubDialogState {
        opened_at: now,
        focus_requested: false,
        error: None,
        kind: LocalSubDialogKind::AddChannel {
            channel_id: form.manual_sub_id.clone(),
            channel_name: form.manual_sub_name.clone(),
            group_name: form.sub_group_input.clone(),
        },
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_channel_panel(
    ui: &mut Ui,
    panel_w: f32,
    list_max_h: Option<f32>,
    all_subs: &[LocalSubscription],
    filtered_subs: &[&LocalSubscription],
    form: &mut LibraryFormState,
    thumbs: &mut ThumbCache,
    now: f64,
    state: &mut LocalSubsUiState,
    pal: &SubsPalette,
    acts: &mut Vec<UiAction>,
) {
    let inner_pad = if panel_w <= design::SUBS_PANEL_COMPACT_MAX_W {
        11.0
    } else {
        13.0
    };
    let inner_w = (panel_w - inner_pad * 2.0).max(120.0);
    let max_frame_h = ui.available_height().max(180.0);
    egui::Frame::NONE
        .fill(pal.panel_bg)
        .stroke(Stroke::new(1.0, pal.panel_stroke))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(inner_pad as i8))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            // Head: Channels + count.
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Channels")
                        .size(16.0)
                        .strong()
                        .color(pal.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let count_lbl = if filtered_subs.len() == 1 {
                        "1 channel".to_owned()
                    } else {
                        format!("{} channels", filtered_subs.len())
                    };
                    ui.label(RichText::new(count_lbl).size(12.0).color(pal.muted));
                });
            });
            ui.add_space(10.0);

            // Rounded channel search field (38px high, 19px radius).
            let (pill, _) =
                ui.allocate_exact_size(vec2(inner_w, design::SUBS_SEARCH_H), Sense::hover());
            let edit_id = ui.make_persistent_id("fp45d7b-sub-channel-search");
            let focused = ui.ctx().memory(|m| m.has_focus(edit_id));
            let p = ui.painter();
            p.rect_filled(
                pill,
                CornerRadius::same(design::SUBS_SEARCH_RADIUS as u8),
                pal.input_bg,
            );
            p.rect_stroke(
                pill,
                CornerRadius::same(design::SUBS_SEARCH_RADIUS as u8),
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
                SGlyph::Search,
                pos2(pill.left() + 18.0, pill.center().y),
                15.0,
                pal.muted,
            );
            let clear_w = if form.sub_filter.is_empty() {
                0.0
            } else {
                26.0
            };
            let edit_rect = Rect::from_min_max(
                pos2(pill.left() + 34.0, pill.top() + 5.0),
                pos2(pill.right() - 10.0 - clear_w, pill.bottom() - 5.0),
            );
            let edit_resp = ui.put(
                edit_rect,
                egui::TextEdit::singleline(&mut form.sub_filter)
                    .id(edit_id)
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(13.0))
                    .text_color(pal.text)
                    .hint_text(RichText::new("Filter channels").size(13.0).color(pal.muted)),
            );
            if edit_resp.changed() {
                acts.push(UiAction::QuerySubscriptions {
                    query: form.sub_filter.clone(),
                    sort: form.sub_sort,
                });
            }
            if !form.sub_filter.is_empty() {
                let clear_rect = Rect::from_center_size(
                    pos2(pill.right() - 18.0, pill.center().y),
                    vec2(24.0, 24.0),
                );
                let cr = ui.interact(
                    clear_rect,
                    ui.make_persistent_id("fp45d7b-clear-sub-search"),
                    Sense::click(),
                );
                cr.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Clear channel filter")
                });
                if cr.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    ui.painter()
                        .rect_filled(clear_rect, CornerRadius::same(12), pal.icon_hover_bg);
                }
                paint_glyph(
                    ui.painter(),
                    SGlyph::Close,
                    clear_rect.center(),
                    13.0,
                    if cr.hovered() { pal.text } else { pal.muted },
                );
                if cr.clicked() {
                    form.sub_filter.clear();
                    acts.push(UiAction::QuerySubscriptions {
                        query: String::new(),
                        sort: form.sub_sort,
                    });
                }
            }
            ui.add_space(9.0);

            // Sort + Group filter row.
            let mut groups: BTreeSet<String> = all_subs
                .iter()
                .map(|s| s.group_name.clone())
                .filter(|g| !g.trim().is_empty())
                .collect();
            if !form.sub_group_filter.is_empty() {
                groups.insert(form.sub_group_filter.clone());
            }
            let dd_w = ((inner_w - 6.0) * 0.5).max(80.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                egui::ComboBox::from_id_salt("fp45d7b-sub-sort")
                    .width(dd_w)
                    .height(32.0)
                    .selected_text(match form.sub_sort {
                        SubscriptionSort::Recent => "Recent",
                        SubscriptionSort::Name => "A–Z",
                    })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(
                                &mut form.sub_sort,
                                SubscriptionSort::Recent,
                                "Recent",
                            )
                            .clicked()
                        {
                            acts.push(UiAction::QuerySubscriptions {
                                query: form.sub_filter.clone(),
                                sort: SubscriptionSort::Recent,
                            });
                        }
                        if ui
                            .selectable_value(&mut form.sub_sort, SubscriptionSort::Name, "A–Z")
                            .clicked()
                        {
                            acts.push(UiAction::QuerySubscriptions {
                                query: form.sub_filter.clone(),
                                sort: SubscriptionSort::Name,
                            });
                        }
                    });
                egui::ComboBox::from_id_salt("fp45d7b-sub-group")
                    .width(dd_w)
                    .height(32.0)
                    .selected_text(if form.sub_group_filter.is_empty() {
                        "All groups"
                    } else {
                        &form.sub_group_filter
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut form.sub_group_filter,
                            String::new(),
                            "All groups",
                        );
                        for g in groups {
                            ui.selectable_value(&mut form.sub_group_filter, g.clone(), g);
                        }
                    });
            });
            ui.add_space(9.0);

            // All channels button.
            let all_selected = form.sub_channel_filter.is_none();
            let (all_rect, all_resp) = ui.allocate_exact_size(vec2(inner_w, 38.0), Sense::click());
            all_resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, all_selected, "All channels")
            });
            let all_hov = design::timed_bool(
                ui,
                all_resp.id.with("all-ch-hov"),
                all_resp.hovered() || all_resp.has_focus(),
                design::SHELL_HOVER_SECS,
            );
            let all_bg = if all_selected {
                pal.row_sel_bg
            } else {
                pal.row_hover.gamma_multiply(all_hov)
            };
            ui.painter()
                .rect_filled(all_rect, CornerRadius::same(8), all_bg);
            if all_selected {
                ui.painter().rect_stroke(
                    all_rect,
                    CornerRadius::same(8),
                    Stroke::new(1.0, pal.row_sel_stroke),
                    egui::StrokeKind::Inside,
                );
            }
            paint_glyph(
                ui.painter(),
                SGlyph::GridAll,
                pos2(all_rect.left() + 18.0, all_rect.center().y),
                15.0,
                if all_selected {
                    pal.chip_sel_fg
                } else {
                    pal.icon_fg
                },
            );
            ui.painter().text(
                pos2(all_rect.left() + 34.0, all_rect.center().y),
                Align2::LEFT_CENTER,
                "All channels",
                FontId::proportional(13.0),
                if all_selected {
                    pal.chip_sel_fg
                } else {
                    pal.text
                },
            );
            if all_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if all_resp.clicked() {
                acts.push(UiAction::FilterSubChannel(None));
            }
            ui.add_space(6.0);

            // Channel list.
            let chrome_reserve = 260.0;
            let list_cap =
                list_max_h.unwrap_or_else(|| (max_frame_h - chrome_reserve).clamp(160.0, 570.0));
            if filtered_subs.is_empty() {
                let (er, _) = ui.allocate_exact_size(vec2(inner_w, 86.0), Sense::hover());
                let title = "No channels";
                let body = if all_subs.is_empty() {
                    "Add a local subscription."
                } else {
                    "Try another filter."
                };
                ui.painter().text(
                    pos2(er.center().x, er.center().y - 10.0),
                    Align2::CENTER_CENTER,
                    title,
                    FontId::proportional(13.0),
                    pal.text,
                );
                ui.painter().text(
                    pos2(er.center().x, er.center().y + 10.0),
                    Align2::CENTER_CENTER,
                    body,
                    FontId::proportional(12.0),
                    pal.muted,
                );
            } else {
                ScrollArea::vertical()
                    .id_salt("fp45d7b-local-subs-channels")
                    .max_height(list_cap)
                    .show_rows(
                        ui,
                        design::SUBS_CHANNEL_ROW_H + 4.0,
                        filtered_subs.len(),
                        |ui, range| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for sub in &filtered_subs[range] {
                                let selected = form.sub_channel_filter.as_deref()
                                    == Some(sub.channel_id.as_str());
                                let menu_open = state
                                    .open_menu
                                    .as_ref()
                                    .is_some_and(|m| m.channel_id == sub.channel_id);
                                let (row_rect, _) = ui.allocate_exact_size(
                                    vec2(inner_w, design::SUBS_CHANNEL_ROW_H),
                                    Sense::hover(),
                                );
                                if !ui.is_rect_visible(row_rect) {
                                    continue;
                                }
                                let dots_rect = Rect::from_center_size(
                                    pos2(row_rect.right() - 19.0, row_rect.center().y),
                                    vec2(30.0, 30.0),
                                );
                                let main_rect = Rect::from_min_max(
                                    row_rect.min,
                                    pos2(dots_rect.left() - 2.0, row_rect.bottom()),
                                );
                                let main_resp = ui.interact(
                                    main_rect,
                                    ui.make_persistent_id(("sub-ch-row", &sub.channel_id)),
                                    Sense::click(),
                                );
                                main_resp.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::Role::Button,
                                        true,
                                        selected,
                                        &sub.channel_name,
                                    )
                                });
                                let dots_resp = ui.interact(
                                    dots_rect,
                                    ui.make_persistent_id(("sub-ch-dots", &sub.channel_id)),
                                    Sense::click(),
                                );
                                dots_resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        format!("Manage {}", sub.channel_name),
                                    )
                                });
                                let row_hov = design::timed_bool(
                                    ui,
                                    main_resp.id.with("hov"),
                                    main_resp.hovered() || dots_resp.hovered() || menu_open,
                                    design::SHELL_HOVER_SECS,
                                );
                                let bg = if selected {
                                    pal.row_sel_bg
                                } else {
                                    pal.row_hover.gamma_multiply(row_hov)
                                };
                                ui.painter()
                                    .rect_filled(row_rect, CornerRadius::same(9), bg);
                                if selected {
                                    ui.painter().rect_stroke(
                                        row_rect,
                                        CornerRadius::same(9),
                                        Stroke::new(1.0, pal.row_sel_stroke),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                let av_rect = Rect::from_center_size(
                                    pos2(
                                        row_rect.left() + 6.0 + design::SUBS_CHANNEL_AVATAR * 0.5,
                                        row_rect.center().y,
                                    ),
                                    vec2(design::SUBS_CHANNEL_AVATAR, design::SUBS_CHANNEL_AVATAR),
                                );
                                draw_channel_avatar(
                                    ui,
                                    av_rect,
                                    &sub.avatar_url,
                                    &sub.channel_name,
                                    thumbs,
                                );
                                let tx = av_rect.right() + 9.0;
                                let tw = (dots_rect.left() - tx - 4.0).max(32.0);
                                let meta = [sub.handle.as_str(), sub.group_name.as_str()]
                                    .into_iter()
                                    .filter(|s| !s.trim().is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" · ");
                                let text_box = Rect::from_min_max(
                                    pos2(
                                        tx,
                                        if meta.is_empty() {
                                            row_rect.center().y - 10.0
                                        } else {
                                            row_rect.center().y - 19.0
                                        },
                                    ),
                                    pos2(tx + tw, row_rect.bottom() - 4.0),
                                );
                                let mut tui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(text_box)
                                        .layout(egui::Layout::top_down(egui::Align::Min)),
                                );
                                tui.set_clip_rect(text_box.intersect(ui.clip_rect()));
                                tui.spacing_mut().item_spacing.y = 2.0;
                                tui.add(
                                    egui::Label::new(
                                        RichText::new(&sub.channel_name)
                                            .size(14.0)
                                            .strong()
                                            .color(pal.text),
                                    )
                                    .truncate()
                                    .selectable(false),
                                );
                                if !meta.is_empty() {
                                    tui.add(
                                        egui::Label::new(
                                            RichText::new(meta).size(11.5).color(pal.muted),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                }
                                if dots_resp.hovered() || menu_open {
                                    ui.painter().rect_filled(
                                        dots_rect,
                                        CornerRadius::same(7),
                                        pal.icon_hover_bg,
                                    );
                                }
                                paint_glyph(
                                    ui.painter(),
                                    SGlyph::Dots,
                                    dots_rect.center(),
                                    16.0,
                                    if dots_resp.hovered() || menu_open {
                                        pal.text
                                    } else {
                                        pal.icon_fg
                                    },
                                );
                                if main_resp.hovered() || dots_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if main_resp.clicked() {
                                    acts.push(UiAction::FilterSubChannel(if selected {
                                        None
                                    } else {
                                        Some(sub.channel_id.clone())
                                    }));
                                }
                                if dots_resp.clicked() {
                                    let toggle_off = state
                                        .open_menu
                                        .as_ref()
                                        .is_some_and(|m| m.channel_id == sub.channel_id);
                                    if toggle_off {
                                        state.open_menu = None;
                                    } else {
                                        state.open_menu = Some(LocalSubMenuState {
                                            anchor: dots_rect,
                                            opened_at: now,
                                            channel_id: sub.channel_id.clone(),
                                            channel_name: sub.channel_name.clone(),
                                        });
                                    }
                                }
                            }
                        },
                    );
            }

            // Footer divider + Export CSV button.
            ui.add_space(10.0);
            let (div, _) = ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
            ui.painter()
                .rect_filled(div, CornerRadius::ZERO, pal.divider);
            ui.add_space(10.0);
            if draw_subs_button(
                ui,
                "local-subs-export-csv",
                "Export CSV",
                SGlyph::Download,
                false,
                false,
                true,
                if list_max_h.is_none() {
                    Some(inner_w)
                } else {
                    None
                },
                pal,
            )
            .clicked()
            {
                acts.push(UiAction::ExportSubscriptionsCsv);
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_uploads_column(
    ui: &mut Ui,
    col_w: f32,
    selected_channel_name: Option<&str>,
    no_channels: bool,
    refreshing: bool,
    feed_items: &[&SubFeedItem],
    sub_by_channel: &HashMap<&str, (&str, &str)>,
    form: &LibraryFormState,
    card_ctx: &CardViewCtx<'_>,
    thumbs: &mut ThumbCache,
    own_scroll: bool,
    pal: &SubsPalette,
    acts: &mut Vec<UiAction>,
) {
    let heading =
        selected_channel_name.map_or_else(|| "Uploads".to_owned(), |n| format!("{n} uploads"));
    let count_lbl = if feed_items.len() == 1 {
        "1 video".to_owned()
    } else {
        format!("{} videos", feed_items.len())
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        ui.label(
            RichText::new(&heading)
                .size(design::SUBS_SECTION_TITLE_SIZE)
                .strong()
                .color(pal.text),
        );
        ui.label(RichText::new(count_lbl).size(12.0).color(pal.muted));
        if refreshing {
            ui.spinner();
        }
        ui.add_space(4.0);
        if draw_subs_chip(
            ui,
            "local-subs-unwatched-chip",
            "Unwatched only",
            form.sub_unwatched_only,
            true,
            pal,
        )
        .clicked()
        {
            acts.push(UiAction::ToggleSubUnwatchedOnly);
        }
        if draw_subs_chip(
            ui,
            "local-subs-shorts-chip",
            "Hide Shorts",
            form.sub_hide_shorts,
            true,
            pal,
        )
        .clicked()
        {
            acts.push(UiAction::ToggleSubHideShorts);
        }
    });
    ui.add_space(14.0);

    if feed_items.is_empty() {
        let body = if no_channels {
            "Add channels to start your local subscription feed."
        } else {
            "Try another filter or wait for uploads to finish loading."
        };
        draw_empty_state(
            ui,
            SGlyph::Subs,
            "No uploads to show",
            body,
            None,
            false,
            200.0,
            pal,
        );
        return;
    }

    let grid_w = ui.available_width().max(col_w).max(180.0);
    let m = design::subs_grid_metrics(grid_w);
    let total_rows = feed_items.len().div_ceil(m.cols);
    let stride = m.card_h + design::SUBS_GRID_GAP_Y;

    let build_card = |item: &SubFeedItem| {
        let (sub_name, sub_avatar) = sub_by_channel
            .get(item.channel_id.as_str())
            .copied()
            .unwrap_or(("", ""));
        let channel = if !sub_name.is_empty() {
            sub_name.to_owned()
        } else {
            item.channel_name.clone()
        };
        let meta = if item.meta.is_empty()
            && !sub_name.is_empty()
            && !item.channel_name.is_empty()
            && item.channel_name != sub_name
        {
            item.channel_name.clone()
        } else {
            item.meta.clone()
        };
        VideoCard {
            id: item.video_id.clone(),
            title: item.title.clone(),
            channel,
            channel_id: item.channel_id.clone(),
            channel_avatar: sub_avatar.to_owned(),
            meta,
            duration: item.duration.clone(),
            thumbnail_url: item.thumb_url.clone(),
            is_short: is_short_feed_item(item),
            ..Default::default()
        }
    };

    if own_scroll {
        ScrollArea::vertical()
            .id_salt("fp45d7b-local-subs-feed")
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                ui.set_width(grid_w);
                ui.spacing_mut().item_spacing.y = 0.0;
                let first = ((viewport.min.y - 40.0).max(0.0) / stride).floor() as usize;
                let first = first.min(total_rows);
                let end =
                    (((viewport.max.y + 40.0).max(0.0) / stride).ceil() as usize).min(total_rows);
                if first > 0 {
                    ui.allocate_exact_size(vec2(grid_w, first as f32 * stride), Sense::hover());
                }
                for r in first..end {
                    let start_i = r * m.cols;
                    let end_i = (start_i + m.cols).min(feed_items.len());
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = design::SUBS_GRID_GAP_X;
                        for item in &feed_items[start_i..end_i] {
                            let card = build_card(item);
                            draw_subs_video_card(
                                ui,
                                &card,
                                LOCAL_MENU_SRC,
                                m,
                                card_ctx,
                                thumbs,
                                pal,
                                acts,
                            );
                        }
                    });
                    ui.allocate_exact_size(vec2(grid_w, design::SUBS_GRID_GAP_Y), Sense::hover());
                }
                if end < total_rows {
                    let rem = (total_rows - end) as f32 * stride;
                    ui.allocate_exact_size(vec2(grid_w, rem), Sense::hover());
                }
            });
    } else {
        ui.spacing_mut().item_spacing.y = 0.0;
        for r in 0..total_rows {
            let start_i = r * m.cols;
            let end_i = (start_i + m.cols).min(feed_items.len());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = design::SUBS_GRID_GAP_X;
                for item in &feed_items[start_i..end_i] {
                    let card = build_card(item);
                    draw_subs_video_card(ui, &card, LOCAL_MENU_SRC, m, card_ctx, thumbs, pal, acts);
                }
            });
            ui.allocate_exact_size(vec2(grid_w, design::SUBS_GRID_GAP_Y), Sense::hover());
        }
    }
}

fn draw_channel_menu(
    ctx: &egui::Context,
    state: &mut LocalSubsUiState,
    now: f64,
    pal: &SubsPalette,
    acts: &mut Vec<UiAction>,
) {
    let Some(menu) = state.open_menu.clone() else {
        return;
    };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.open_menu = None;
        return;
    }
    let reduced = ctx.global_style().animation_time == 0.0;
    let enter_t = if reduced {
        1.0
    } else {
        let elapsed = (now - menu.opened_at).max(0.0);
        if elapsed < design::CHANNEL_MENU_ENTER_SECS as f64 {
            ctx.request_repaint();
            design::ease_out_cubic((elapsed / design::CHANNEL_MENU_ENTER_SECS as f64) as f32)
        } else {
            1.0
        }
    };
    let screen = ctx.content_rect();
    let menu_w = design::SUBS_MENU_W.min((screen.width() - 16.0).max(180.0));
    let can_open = is_channel_id(&menu.channel_id);
    let est_h = if can_open { 86.0 } else { 48.0 };
    let px = (menu.anchor.right() - menu_w)
        .max(screen.left() + 8.0)
        .min((screen.right() - menu_w - 8.0).max(screen.left() + 8.0));
    let py = (menu.anchor.bottom() + 6.0)
        .max(screen.top() + 8.0)
        .min((screen.bottom() - est_h - 8.0).max(screen.top() + 8.0))
        + (1.0 - enter_t) * -4.0;
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let dark = ctx.global_style().visuals.dark_mode;
    let pp = design::PopupPalette::for_theme(dark);
    let mut close_now = false;
    let mut popup_rect = Rect::NOTHING;
    egui::Area::new(egui::Id::unique("fp45d7b-local-sub-channel-menu"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos2(px, py))
        .show(ctx, |ui| {
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(fade(design::shell_popup_bg(dark)))
                .stroke(Stroke::new(1.0, fade(pp.border)))
                .corner_radius(CornerRadius::same(design::SUBS_MENU_RADIUS as u8))
                .shadow(Shadow {
                    offset: [0, 13],
                    blur: 32,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(165)),
                })
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    let row_w = menu_w - 10.0;
                    ui.set_width(row_w);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if can_open
                        && draw_menu_item(
                            ui,
                            "sub-menu-open",
                            SGlyph::External,
                            "Open channel",
                            pp.text,
                            row_w,
                        )
                    {
                        acts.push(UiAction::OpenRemote(RemoteTarget::Channel(
                            menu.channel_id.clone(),
                        )));
                        close_now = true;
                    }
                    if draw_menu_item(
                        ui,
                        "sub-menu-unsub",
                        SGlyph::Close,
                        "Unsubscribe locally",
                        pal.danger_text,
                        row_w,
                    ) {
                        state.dialog = Some(LocalSubDialogState {
                            opened_at: now,
                            focus_requested: false,
                            error: None,
                            kind: LocalSubDialogKind::Unsubscribe {
                                channel_id: menu.channel_id.clone(),
                                channel_name: menu.channel_name.clone(),
                            },
                        });
                        close_now = true;
                    }
                });
            popup_rect = frame.response.rect;
        });
    let clicked_outside = !close_now
        && (design::scrolled_outside(ctx, popup_rect)
            || ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !popup_rect.contains(p) && !menu.anchor.contains(p))
            }));
    if close_now || clicked_outside {
        state.open_menu = None;
    }
}

fn draw_menu_item(
    ui: &mut Ui,
    id_salt: &str,
    glyph: SGlyph,
    label: &str,
    fg: Color32,
    row_w: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(row_w, 35.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, label));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov = design::timed_bool(
        ui,
        ui.make_persistent_id(id_salt),
        resp.hovered() || resp.has_focus(),
        design::SHELL_HOVER_SECS,
    );
    if hov > 0.01 {
        let hover_bg = if ui.visuals().dark_mode {
            Color32::from_white_alpha((24.0 * hov).round() as u8)
        } else {
            design::PopupPalette::from_ui(ui)
                .hover_bg
                .gamma_multiply(hov)
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), hover_bg);
    }
    paint_glyph(
        ui.painter(),
        glyph,
        pos2(rect.left() + 18.0, rect.center().y),
        16.0,
        fg,
    );
    ui.painter().text(
        pos2(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        fg,
    );
    resp.clicked()
}

fn draw_local_subs_dialog(
    ctx: &egui::Context,
    subs: &[LocalSubscription],
    state: &mut LocalSubsUiState,
    now: f64,
    pal: &SubsPalette,
    acts: &mut Vec<UiAction>,
) {
    let Some(mut dlg) = state.dialog.clone() else {
        return;
    };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.dialog = None;
        return;
    }
    let reduced = ctx.global_style().animation_time == 0.0;
    let enter_t = if reduced {
        1.0
    } else {
        let elapsed = (now - dlg.opened_at).max(0.0);
        if elapsed < 0.16 {
            ctx.request_repaint();
            design::ease_out_cubic((elapsed / 0.16) as f32)
        } else {
            1.0
        }
    };
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("fp45d7b-local-subs-dialog-backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (_, back_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_black_alpha((150.0 * enter_t).round() as u8),
            );
            if back_resp.clicked() {
                state.dialog = None;
            }
        });
    if state.dialog.is_none() {
        return;
    }
    let dlg_w = design::SUBS_DIALOG_W.min((screen.width() - 24.0).max(260.0));
    let mut keep_open = true;
    egui::Area::new(egui::Id::unique("fp45d7b-local-subs-dialog"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, (1.0 - enter_t) * 6.0))
        .show(ctx, |ui| {
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let bg = if ui.visuals().dark_mode {
                Color32::from_rgb(0x17, 0x18, 0x1D)
            } else {
                Color32::WHITE
            };
            let stroke_c = if ui.visuals().dark_mode {
                Color32::from_rgb(0x3D, 0x3E, 0x47)
            } else {
                pal.panel_stroke
            };
            egui::Frame::NONE
                .fill(bg)
                .stroke(Stroke::new(1.0, stroke_c))
                .corner_radius(CornerRadius::same(design::SUBS_DIALOG_RADIUS as u8))
                .shadow(Shadow {
                    offset: [0, 16],
                    blur: 52,
                    spread: 0,
                    color: Color32::from_black_alpha(180),
                })
                .inner_margin(egui::Margin::same(21))
                .show(ui, |ui| {
                    let inner_w = dlg_w - 42.0;
                    ui.set_width(inner_w);
                    match &mut dlg.kind {
                        LocalSubDialogKind::AddChannel {
                            channel_id,
                            channel_name,
                            group_name,
                        } => {
                            ui.label(
                                RichText::new("Add local subscription")
                                    .size(20.0)
                                    .strong()
                                    .color(pal.text),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(
                                    "Enter the channel ID and name to subscribe on this device. No Google account changes are made.",
                                )
                                .size(13.0)
                                .color(pal.muted),
                            );
                            ui.add_space(16.0);
                            let draw_field = |ui: &mut Ui,
                                                  label: &str,
                                                  id_str: &str,
                                                  hint: &str,
                                                  val: &mut String,
                                                  focus_first: bool| {
                                ui.label(RichText::new(label).size(12.0).color(pal.muted));
                                ui.add_space(4.0);
                                let resp = ui.add_sized(
                                    vec2(inner_w, design::SUBS_SEARCH_H),
                                    egui::TextEdit::singleline(val)
                                        .id(ui.make_persistent_id(id_str))
                                        .hint_text(hint)
                                        .margin(egui::Margin::symmetric(11, 8)),
                                );
                                if focus_first {
                                    resp.request_focus();
                                }
                                ui.add_space(10.0);
                            };
                            let focus_id = !dlg.focus_requested;
                            dlg.focus_requested = true;
                            draw_field(
                                ui,
                                "Channel ID",
                                "fp45d7b-dlg-ch-id",
                                "UC…",
                                channel_id,
                                focus_id,
                            );
                            draw_field(
                                ui,
                                "Channel name",
                                "fp45d7b-dlg-ch-name",
                                "Channel name",
                                channel_name,
                                false,
                            );
                            draw_field(
                                ui,
                                "Group (optional)",
                                "fp45d7b-dlg-ch-group",
                                "Technology, Travel, etc.",
                                group_name,
                                false,
                            );
                            if let Some(err) = &dlg.error {
                                ui.label(RichText::new(err).size(12.0).color(pal.danger_text));
                                ui.add_space(8.0);
                            }
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        if draw_subs_button(
                                            ui,
                                            "dlg-add-confirm",
                                            "Add channel",
                                            SGlyph::None,
                                            true,
                                            false,
                                            true,
                                            None,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            let cid = channel_id.trim();
                                            let cname = channel_name.trim();
                                            let grp = group_name.trim();
                                            if cid.is_empty() || cname.is_empty() {
                                                dlg.error = Some(
                                                    "Enter both a channel ID and a channel name."
                                                        .to_owned(),
                                                );
                                            } else if subs.iter().any(|s| s.channel_id == cid) {
                                                dlg.error = Some(
                                                    "This channel is already in local subscriptions."
                                                        .to_owned(),
                                                );
                                            } else {
                                                acts.push(UiAction::AddManualSubscription {
                                                    channel_id: cid.to_owned(),
                                                    channel_name: cname.to_owned(),
                                                    group_name: grp.to_owned(),
                                                });
                                                keep_open = false;
                                            }
                                        }
                                        if draw_subs_button(
                                            ui,
                                            "dlg-add-cancel",
                                            "Cancel",
                                            SGlyph::None,
                                            false,
                                            false,
                                            true,
                                            None,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            keep_open = false;
                                        }
                                    },
                                );
                            });
                        }
                        LocalSubDialogKind::Unsubscribe {
                            channel_id,
                            channel_name,
                        } => {
                            ui.label(
                                RichText::new("Unsubscribe locally?")
                                    .size(20.0)
                                    .strong()
                                    .color(pal.text),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!(
                                    "{channel_name} will be removed from your local subscriptions. Google account subscriptions are unchanged."
                                ))
                                .size(13.0)
                                .color(pal.muted),
                            );
                            ui.add_space(20.0);
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        if draw_subs_button(
                                            ui,
                                            "dlg-unsub-confirm",
                                            "Unsubscribe",
                                            SGlyph::None,
                                            false,
                                            true,
                                            true,
                                            None,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            acts.push(UiAction::UnsubscribeChannel(
                                                channel_id.clone(),
                                            ));
                                            keep_open = false;
                                        }
                                        if draw_subs_button(
                                            ui,
                                            "dlg-unsub-cancel",
                                            "Cancel",
                                            SGlyph::None,
                                            false,
                                            false,
                                            true,
                                            None,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            keep_open = false;
                                        }
                                    },
                                );
                            });
                        }
                    }
                });
        });
    state.dialog = if keep_open { Some(dlg) } else { None };
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::mpv::AudioDeviceEntry;
    use crate::platform::PortableStatus;
    use crate::platform::events::PlatformCapabilities;
    use crate::storage::{AutoplayPolicy, GlobalConfig, StorageStats};
    use crate::ui::helpers::LibrarySection;

    fn make_thumbs() -> (tokio::runtime::Runtime, ThumbCache) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        (rt, thumbs)
    }

    fn collect_labels(out: &egui::FullOutput) -> HashSet<String> {
        let mut labels = HashSet::new();
        if let Some(u) = &out.platform_output.accesskit_update {
            for (_, n) in &u.nodes {
                if let Some(lbl) = n.label() {
                    labels.insert(lbl.to_owned());
                }
            }
        }
        labels
    }

    fn find_label_center(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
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

    fn collect_texts(out: &egui::FullOutput) -> Vec<String> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect()
    }

    fn click_at(
        ctx: &egui::Context,
        size: egui::Vec2,
        pos: Pos2,
        mut draw: impl FnMut(&mut Ui),
    ) -> egui::FullOutput {
        let mut last = None;
        for events in [
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                &mut draw,
            );
            out.textures_delta.clear();
            last = Some(out);
        }
        last.unwrap()
    }

    #[allow(clippy::too_many_arguments)]
    fn base_props<'a>(
        global_cfg: &'a GlobalConfig,
        stats: &'a StorageStats,
        portable: &'a PortableStatus,
        watched_ids: &'a HashSet<String>,
        subs: &'a [LocalSubscription],
        feed: &'a [SubFeedItem],
        private_mode: bool,
        sub_refreshing: bool,
    ) -> LibraryPageProps<'a> {
        static AUDIO: &[AudioDeviceEntry] = &[];
        LibraryPageProps {
            section: LibrarySection::Subscriptions,
            downloads: None,
            active_profile_id: 1,
            profiles: &[],
            private_mode,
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
            persist_queue: false,
            autoplay_policy: AutoplayPolicy::Off,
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
            subscriptions: subs,
            sub_feed: feed,
            sub_refreshing,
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
            desktop_caps: PlatformCapabilities::detect(),
            shortcuts: &[],
            shortcut_conflicts: &[],
            rebinding_action_id: None,
            audio_devices: AUDIO,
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
    fn fp45d7b_design_metrics_match_spec() {
        assert_eq!(design::SUBS_PAGE_TITLE_SIZE, 28.0);
        assert_eq!(design::SUBS_SECTION_TITLE_SIZE, 18.0);
        assert_eq!(design::SUBS_CHANNEL_AVATAR, 40.0);
        assert_eq!(design::SUBS_CHANNEL_ROW_H, 62.0);
        assert_eq!(design::SUBS_CARD_AVATAR, 36.0);
        assert_eq!(design::SUBS_THUMB_RADIUS, 10.0);
        assert_eq!(design::SUBS_GRID_GAP_X, 16.0);
        assert_eq!(design::SUBS_GRID_GAP_Y, 24.0);
        assert_eq!(design::SUBS_BTN_H, 36.0);
        assert_eq!(design::SUBS_CHIP_H, 32.0);
        assert_eq!(design::SUBS_SEARCH_H, 38.0);
        assert_eq!(design::SUBS_SEARCH_RADIUS, 19.0);
        assert_eq!(design::SUBS_MENU_RADIUS, 11.0);
        assert_eq!(design::SUBS_AUTO_LOAD_PX, 420.0);

        let (wide_w, wide_gap) = design::subs_channel_panel_metrics(1280.0);
        assert!((256.0..=296.0).contains(&wide_w));
        assert_eq!(wide_gap, 23.0);

        let (cmp_w, cmp_gap) = design::subs_channel_panel_metrics(900.0);
        assert!((216.0..=250.0).contains(&cmp_w));
        assert_eq!(cmp_gap, 16.0);

        let m_wide = design::subs_grid_metrics(1000.0);
        assert!(!m_wide.compact);
        assert_eq!(m_wide.title_size, 15.0);
        assert!(m_wide.card_w >= 234.0);
        assert!((m_wide.thumb_w * 9.0 / 16.0 - m_wide.thumb_h).abs() <= 1.0);

        let m_cmp = design::subs_grid_metrics(480.0);
        assert!(m_cmp.compact);
        assert_eq!(m_cmp.title_size, 14.0);
        assert!(m_cmp.card_w >= 212.0);
    }

    #[test]
    fn fp45d7b_account_subs_signed_out_gate_and_auto_load_guards() {
        let (_rt, mut thumbs) = make_thumbs();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let card_ctx = CardViewCtx::default();

        // Signed-out gate.
        let mut acts = Vec::new();
        let mut scroll_y = 0.0;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                draw_account_subscriptions_page(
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
        out.textures_delta.clear();
        assert!(collect_labels(&out).contains("Sign in with Google"));

        // Signed-in with continuation near bottom auto-loads without Load More button.
        let cards = vec![VideoCard {
            id: "vid1".into(),
            title: "Sub Video 1".into(),
            channel: "Chan".into(),
            channel_id: "UC0000000000000000000001".into(),
            meta: "10K views".into(),
            duration: "10:00".into(),
            ..Default::default()
        }];
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| {
                draw_account_subscriptions_page(
                    ui,
                    true,
                    false,
                    None,
                    false,
                    &cards,
                    &[],
                    &[],
                    Some("tok-1"),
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
        assert!(
            !collect_texts(&out).iter().any(|t| t == "Load more"),
            "no manual Load more button allowed"
        );
        assert!(
            acts.iter().any(|a| matches!(a, UiAction::LoadMoreBrowse)),
            "expected automatic LoadMoreBrowse near bottom, got {acts:?}"
        );

        // Guard: pagination_failed stops auto-load.
        let mut acts_fail = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                time: Some(10.0),
                ..Default::default()
            },
            |ui| {
                draw_account_subscriptions_page(
                    ui,
                    true,
                    false,
                    None,
                    false,
                    &cards,
                    &[],
                    &[],
                    Some("tok-failed"),
                    false,
                    true,
                    &card_ctx,
                    &mut scroll_y,
                    None,
                    &mut thumbs,
                    &mut acts_fail,
                );
            },
        );
        out.textures_delta.clear();
        assert!(acts_fail.is_empty(), "failed continuation must not retry");
        assert!(
            collect_texts(&out)
                .iter()
                .any(|t| t.contains("Couldn't load more subscriptions"))
        );
    }

    #[test]
    fn fp45d7b_local_subs_heading_filters_refresh_gate_and_actions() {
        let (_rt, mut thumbs) = make_thumbs();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let mut watched = HashSet::new();
        watched.insert("v2".to_owned());
        let subs = vec![
            LocalSubscription {
                channel_id: "UC0000000000000000000001".into(),
                channel_name: "Alpha".into(),
                avatar_url: String::new(),
                handle: "@alpha".into(),
                group_name: "Tech".into(),
                subscribed_at: 100,
                last_checked_at: 0,
                latest_video_id: None,
                latest_title: None,
            },
            LocalSubscription {
                channel_id: "UC0000000000000000000002".into(),
                channel_name: "Beta".into(),
                avatar_url: String::new(),
                handle: "@beta".into(),
                group_name: "Travel".into(),
                subscribed_at: 90,
                last_checked_at: 0,
                latest_video_id: None,
                latest_title: None,
            },
        ];
        let feed = vec![
            SubFeedItem {
                video_id: "v1".into(),
                channel_id: "UC0000000000000000000001".into(),
                title: "Regular Upload".into(),
                channel_name: "Alpha".into(),
                meta: "10K views".into(),
                duration: "12:00".into(),
                thumb_url: String::new(),
                discovered_at: 100,
            },
            SubFeedItem {
                video_id: "v2".into(),
                channel_id: "UC0000000000000000000001".into(),
                title: "Watched Upload".into(),
                channel_name: "Alpha".into(),
                meta: "8K views".into(),
                duration: "09:00".into(),
                thumb_url: String::new(),
                discovered_at: 95,
            },
            SubFeedItem {
                video_id: "v3".into(),
                channel_id: "UC0000000000000000000002".into(),
                title: "Quick Tip #shorts".into(),
                channel_name: "Beta".into(),
                meta: "5K views".into(),
                duration: "SHORTS".into(),
                thumb_url: String::new(),
                discovered_at: 90,
            },
        ];
        let props = base_props(&cfg, &stats, &portable, &watched, &subs, &feed, true, false);
        let mut form = LibraryFormState {
            sub_unwatched_only: true,
            sub_hide_shorts: true,
            ..Default::default()
        };
        let card_ctx = CardViewCtx {
            watched_ids: &watched,
            ..Default::default()
        };
        let size = vec2(1280.0, 820.0);
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            },
            |ui| {
                draw_local_subscriptions_section(
                    ui,
                    &props,
                    &mut form,
                    &card_ctx,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();
        let texts = collect_texts(&out);
        assert!(
            texts.iter().any(|t| t == "Uploads"),
            "expected 'Uploads' heading, got {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Cached uploads")),
            "must rename 'Cached uploads' to 'Uploads'"
        );
        assert!(texts.iter().any(|t| t == "Regular Upload"));
        assert!(!texts.iter().any(|t| t == "Watched Upload"));
        assert!(!texts.iter().any(|t| t == "Quick Tip #shorts"));

        // Manual Refresh feeds button is completely removed.
        assert!(
            find_label_center(&out, "Refresh feeds").is_none(),
            "Refresh feeds button must be removed"
        );
        assert!(
            !texts.iter().any(|t| t == "Refresh feeds"),
            "Refresh feeds text must not appear"
        );

        // Channel filter click in left panel dispatches FilterSubChannel.
        let alpha_pos = out
            .platform_output
            .accesskit_update
            .as_ref()
            .and_then(|u| {
                u.nodes.iter().find_map(|(_, n)| {
                    if n.label() != Some("Alpha") {
                        return None;
                    }
                    let b = n.bounds()?;
                    (b.x0 < 320.0).then(|| {
                        pos2(
                            (b.x0 as f32 + b.x1 as f32) * 0.5,
                            (b.y0 as f32 + b.y1 as f32) * 0.5,
                        )
                    })
                })
            })
            .expect("Alpha channel row in left panel");
        click_at(&ctx, size, alpha_pos, |ui| {
            draw_local_subscriptions_section(
                ui,
                &props,
                &mut form,
                &card_ctx,
                &mut thumbs,
                &mut acts,
            );
        });
        assert!(
            acts.iter().any(|a| matches!(
                a,
                UiAction::FilterSubChannel(Some(id)) if id == "UC0000000000000000000001"
            )),
            "expected FilterSubChannel for Alpha, got {acts:?}"
        );

        // CSV export click dispatches ExportSubscriptionsCsv.
        let csv_pos = find_label_center(&out, "Export CSV").expect("Export CSV button");
        click_at(&ctx, size, csv_pos, |ui| {
            draw_local_subscriptions_section(
                ui,
                &props,
                &mut form,
                &card_ctx,
                &mut thumbs,
                &mut acts,
            );
        });
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::ExportSubscriptionsCsv)),
            "expected ExportSubscriptionsCsv, got {acts:?}"
        );
    }

    #[test]
    fn local_subs_card_repairs_legacy_view_count_channel_name() {
        let (_rt, mut thumbs) = make_thumbs();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let subs = vec![LocalSubscription {
            channel_id: "UC0000000000000000000001".into(),
            channel_name: "Taarak Channel".into(),
            avatar_url: String::new(),
            handle: String::new(),
            group_name: String::new(),
            subscribed_at: 100,
            last_checked_at: 100,
            latest_video_id: None,
            latest_title: None,
        }];
        let feed = vec![SubFeedItem {
            video_id: "v1".into(),
            channel_id: "UC0000000000000000000001".into(),
            title: "Episode 1".into(),
            channel_name: "10K views · 59 minutes ago".into(),
            meta: String::new(),
            duration: "38:29".into(),
            thumb_url: String::new(),
            discovered_at: 100,
        }];
        let props = base_props(
            &cfg, &stats, &portable, &watched, &subs, &feed, false, false,
        );
        let mut form = LibraryFormState::default();
        let card_ctx = CardViewCtx {
            watched_ids: &watched,
            ..Default::default()
        };
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 820.0))),
                ..Default::default()
            },
            |ui| {
                draw_local_subscriptions_section(
                    ui,
                    &props,
                    &mut form,
                    &card_ctx,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();
        let texts = collect_texts(&out);
        assert!(texts.iter().any(|t| t == "Taarak Channel"));
        assert!(texts.iter().any(|t| t == "10K views · 59 minutes ago"));
        assert!(
            !texts.iter().any(|t| t == "1"),
            "avatar fallback must use channel initial, not '1': {texts:?}"
        );
    }

    #[test]
    fn local_subs_all_channels_sorts_mixed_uploads_newest_first() {
        let (_rt, mut thumbs) = make_thumbs();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let subs = vec![
            LocalSubscription {
                channel_id: "UC0000000000000000000001".into(),
                channel_name: "Alpha".into(),
                avatar_url: String::new(),
                handle: "@alpha".into(),
                group_name: String::new(),
                subscribed_at: 100,
                last_checked_at: 100,
                latest_video_id: None,
                latest_title: None,
            },
            LocalSubscription {
                channel_id: "UC0000000000000000000002".into(),
                channel_name: "Beta".into(),
                avatar_url: String::new(),
                handle: "@beta".into(),
                group_name: String::new(),
                subscribed_at: 90,
                last_checked_at: 200,
                latest_video_id: None,
                latest_title: None,
            },
        ];
        // Beta was fetched later (discovered_at = 200) than Alpha (100), so an unsorted
        // feed groups both Beta items ahead of Alpha's newer "1 hour ago" upload.
        let feed = vec![
            SubFeedItem {
                video_id: "b_old".into(),
                channel_id: "UC0000000000000000000002".into(),
                title: "Beta Old".into(),
                channel_name: "Beta".into(),
                meta: "50K views · 2 days ago".into(),
                duration: "10:00".into(),
                thumb_url: String::new(),
                discovered_at: 200,
            },
            SubFeedItem {
                video_id: "b_new".into(),
                channel_id: "UC0000000000000000000002".into(),
                title: "Beta New".into(),
                channel_name: "Beta".into(),
                meta: "1K views · 10 minutes ago".into(),
                duration: "06:00".into(),
                thumb_url: String::new(),
                discovered_at: 200,
            },
            SubFeedItem {
                video_id: "a_mid".into(),
                channel_id: "UC0000000000000000000001".into(),
                title: "Alpha Mid".into(),
                channel_name: "Alpha".into(),
                meta: "5K views · 1 hour ago".into(),
                duration: "12:00".into(),
                thumb_url: String::new(),
                discovered_at: 100,
            },
            SubFeedItem {
                video_id: "a_yr".into(),
                channel_id: "UC0000000000000000000001".into(),
                title: "Alpha Old".into(),
                channel_name: "Alpha".into(),
                meta: "900K views · 3 weeks ago".into(),
                duration: "20:00".into(),
                thumb_url: String::new(),
                discovered_at: 100,
            },
        ];
        let props = base_props(
            &cfg, &stats, &portable, &watched, &subs, &feed, false, false,
        );
        let mut form = LibraryFormState::default();
        let card_ctx = CardViewCtx {
            watched_ids: &watched,
            ..Default::default()
        };
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 820.0))),
                ..Default::default()
            },
            |ui| {
                draw_local_subscriptions_section(
                    ui,
                    &props,
                    &mut form,
                    &card_ctx,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();
        let pos = |title: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == title => {
                        Some((t.pos.y.round() as i32, t.pos.x.round() as i32))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing rendered title {title}"))
        };
        let mut ordered = vec!["Beta New", "Alpha Mid", "Beta Old", "Alpha Old"];
        ordered.sort_by_key(|t| pos(t));
        assert_eq!(
            ordered,
            vec!["Beta New", "Alpha Mid", "Beta Old", "Alpha Old"]
        );
    }
}
