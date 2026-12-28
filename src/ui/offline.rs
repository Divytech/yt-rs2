//! Inline offline state displayed inside the current route's content area
//! (keeping header, search bar, sidebar, and route history intact) when an
//! internet/connection error occurs and the page has no content to display.

use std::time::Instant;
#[cfg(not(windows))]
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, vec2,
};

use super::design;

pub const OFFLINE_HEADING: &str = "Connect to the internet";
pub const OFFLINE_SUBTITLE_IDLE: &str = "You're offline. Check your connection.";
pub const OFFLINE_SUBTITLE_RELOADING: &str = "Back online. Reloading...";
pub const OFFLINE_TRY_AGAIN: &str = "Try again";
pub const OFFLINE_DETAILS: &str = "Details";
pub const OFFLINE_ICON_SIZE: f32 = 56.0;
pub const OFFLINE_BTN_H: f32 = 38.0;
pub const OFFLINE_BTN_RADIUS: u8 = 19;
pub const OFFLINE_DETAILS_MAX_W: f32 = 320.0;
pub const OFFLINE_RETRY_SECS: u64 = 1;

pub const OFFLINE_TIPS: [&str; 3] = [
    "Turn airplane mode on, then off",
    "Connect to Wi-Fi or Ethernet",
    "Turn off VPN or private DNS",
];

#[derive(Debug, Clone, Default)]
pub struct OfflineUiState {
    pub expanded: bool,
    pub checking: bool,
    pub back_online: bool,
    pub last_checked_at: Option<Instant>,
    pub last_checked_label: String,
}

impl OfflineUiState {
    pub fn reset_probe(&mut self) {
        self.checking = false;
        self.back_online = false;
        self.last_checked_at = None;
    }

    pub fn mark_checked_now(&mut self) {
        self.last_checked_at = Some(Instant::now());
        self.last_checked_label = format_checked_label();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineAction {
    None,
    TryAgain,
    ToggleDetails,
}

/// Formats a 24-hour clock time as `Checked HH:MM:SS AM/PM`.
pub(crate) fn format_clock_12h(hour24: u16, minute: u16, second: u16) -> String {
    let (suffix, hour12) = match hour24 {
        0 => ("AM", 12),
        1..=11 => ("AM", hour24),
        12 => ("PM", 12),
        _ => ("PM", hour24 - 12),
    };
    format!("Checked {hour12:02}:{minute:02}:{second:02} {suffix}")
}

#[cfg(windows)]
fn local_hms() -> (u16, u16, u16) {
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
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(st: *mut SystemTimeWin);
    }
    let mut st = SystemTimeWin::default();
    // SAFETY: `st` is a valid initialized `SYSTEMTIME` output buffer.
    unsafe { GetLocalTime(&mut st) };
    (st.hour, st.minute, st.second)
}

#[cfg(not(windows))]
fn local_hms() -> (u16, u16, u16) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let tod = secs % 86_400;
    (
        (tod / 3600) as u16,
        ((tod % 3600) / 60) as u16,
        (tod % 60) as u16,
    )
}

pub fn format_checked_label() -> String {
    let (h, m, s) = local_hms();
    format_clock_12h(h, m, s)
}

/// W3C SVG F.6.5 endpoint-to-center parameterization for circular arcs (`rx == ry == r`).
fn svg_arc_points(
    p1: (f32, f32),
    p2: (f32, f32),
    r: f32,
    large_arc: bool,
    sweep: bool,
    steps: usize,
) -> Vec<(f32, f32)> {
    let dx = (p1.0 - p2.0) * 0.5;
    let dy = (p1.1 - p2.1) * 0.5;
    let d2 = dx * dx + dy * dy;
    let r = r.max(d2.sqrt());
    let r2 = r * r;
    let num = (r2 - d2).max(0.0);
    let factor = if d2 > 1e-6 { (num / d2).sqrt() } else { 0.0 };
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let cx = (p1.0 + p2.0) * 0.5 + sign * factor * dy;
    let cy = (p1.1 + p2.1) * 0.5 + sign * factor * (-dx);

    let a1 = (p1.1 - cy).atan2(p1.0 - cx);
    let a2 = (p2.1 - cy).atan2(p2.0 - cx);
    let mut delta = a2 - a1;
    let tau = std::f32::consts::TAU;
    if sweep && delta < 0.0 {
        delta += tau;
    } else if !sweep && delta > 0.0 {
        delta -= tau;
    }

    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let a = a1 + delta * (i as f32 / steps as f32);
        pts.push((cx + r * a.cos(), cy + r * a.sin()));
    }
    pts
}

/// Paints the user's cloud-off SVG icon (`viewBox="0 0 24 24"`, 3 stroked paths):
/// - `M2 2l20 20`
/// - `M9.1 4.6A6.5 6.5 0 0 1 18.7 10.5A4.5 4.5 0 0 1 21.5 17.6`
/// - `M4.8 8.7A5.5 5.5 0 0 0 6.5 19H15`
pub fn draw_cloud_off_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let scale = rect.width().min(rect.height()) / 24.0;
    let origin = rect.center() - vec2(12.0 * scale, 12.0 * scale);
    let map = |(x, y): (f32, f32)| Pos2::new(origin.x + x * scale, origin.y + y * scale);
    let sw = (2.0 * scale).max(1.5);
    let stroke = Stroke::new(sw, color);
    let cap_r = sw * 0.5;

    let paint_path = |raw: &[(f32, f32)]| {
        if raw.len() < 2 {
            return;
        }
        let pts: Vec<Pos2> = raw.iter().copied().map(map).collect();
        painter.add(egui::Shape::line(pts.clone(), stroke));
        // Emulate SVG `stroke-linecap="round"` cleanly.
        painter.circle_filled(pts[0], cap_r, color);
        if let Some(&last) = pts.last() {
            painter.circle_filled(last, cap_r, color);
        }
    };

    // Path 1: diagonal slash `M2 2l20 20`
    paint_path(&[(2.0, 2.0), (22.0, 22.0)]);

    // Path 2: upper-right cloud arcs
    let mut upper = svg_arc_points((9.1, 4.6), (18.7, 10.5), 6.5, false, true, 16);
    let upper2 = svg_arc_points((18.7, 10.5), (21.5, 17.6), 4.5, false, true, 12);
    upper.extend_from_slice(&upper2[1..]);
    paint_path(&upper);

    // Path 3: lower-left cloud arc + base line
    let mut lower = svg_arc_points((4.8, 8.7), (6.5, 19.0), 5.5, false, false, 16);
    lower.push((15.0, 19.0));
    paint_path(&lower);
}

fn draw_pill_button(
    ui: &mut Ui,
    label: &str,
    filled: bool,
    active: bool,
    dark: bool,
) -> egui::Response {
    let font = FontId::proportional(14.0);
    let text_galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE);
    let w = (text_galley.size().x + 40.0).max(88.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, OFFLINE_BTN_H), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.to_owned()));

    let hover_t = design::timed_bool(
        ui,
        resp.id.with("hov"),
        resp.hovered() || resp.has_focus(),
        design::SHELL_HOVER_SECS,
    );
    let (bg, fg, border) = if filled {
        if dark {
            let base = Color32::from_rgb(0xF1, 0xF1, 0xF1);
            let hov = Color32::from_rgb(0xD9, 0xD9, 0xD9);
            (
                lerp_rgb(base, hov, hover_t),
                Color32::from_rgb(0x0F, 0x0F, 0x0F),
                Color32::TRANSPARENT,
            )
        } else {
            let base = Color32::from_rgb(0x0F, 0x0F, 0x0F);
            let hov = Color32::from_rgb(0x2A, 0x2A, 0x2A);
            (
                lerp_rgb(base, hov, hover_t),
                Color32::WHITE,
                Color32::TRANSPARENT,
            )
        }
    } else if dark {
        let base_a = if active { 32u8 } else { 14u8 };
        let hov_a = 44u8;
        let a = (base_a as f32 + (hov_a as f32 - base_a as f32) * hover_t).round() as u8;
        let stroke_a = if active { 96u8 } else { 52u8 };
        (
            Color32::from_white_alpha(a),
            Color32::from_rgb(0xF1, 0xF1, 0xF1),
            Color32::from_white_alpha(stroke_a),
        )
    } else {
        let base_a = if active { 26u8 } else { 10u8 };
        let hov_a = 36u8;
        let a = (base_a as f32 + (hov_a as f32 - base_a as f32) * hover_t).round() as u8;
        let stroke_a = if active { 80u8 } else { 44u8 };
        (
            Color32::from_black_alpha(a),
            Color32::from_rgb(0x0F, 0x0F, 0x0F),
            Color32::from_black_alpha(stroke_a),
        )
    };

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let rad = CornerRadius::same(OFFLINE_BTN_RADIUS);
        p.rect_filled(rect, rad, bg);
        if border.a() > 0 {
            p.rect_stroke(rect, rad, Stroke::new(1.0, border), StrokeKind::Inside);
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect.expand(1.5),
                CornerRadius::same(OFFLINE_BTN_RADIUS + 1),
                ui.visuals().selection.stroke,
                StrokeKind::Inside,
            );
        }
        let g = p.layout_no_wrap(label.to_owned(), font, fg);
        p.galley(rect.center() - g.size() * 0.5, g, fg);
    }
    if resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    resp
}

fn lerp_rgb(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Renders the inline offline UI centered in the available content area.
pub fn draw_offline_view(ui: &mut Ui, state: &mut OfflineUiState) -> OfflineAction {
    let mut action = OfflineAction::None;
    let dark = ui.visuals().dark_mode;
    let avail = ui.available_size();
    let max_w = OFFLINE_DETAILS_MAX_W.min((avail.x - 32.0).max(200.0));

    let raw_t = design::timed_bool(
        ui,
        egui::Id::unique("offline-details-morph"),
        state.expanded,
        design::MORPH_SECS,
    );
    // Smoothstep easing for the Details card morph (snaps cleanly when animation_time == 0).
    let morph_t = raw_t * raw_t * (3.0 - 2.0 * raw_t);

    let full_details_h = 84.0;
    let details_h = full_details_h * morph_t;
    let details_gap = 16.0 * morph_t;
    let checked_h = if state.last_checked_label.is_empty() {
        0.0
    } else {
        42.0
    };
    let content_h = OFFLINE_ICON_SIZE
        + 18.0
        + 30.0
        + 8.0
        + 22.0
        + 22.0
        + OFFLINE_BTN_H
        + details_gap
        + details_h
        + checked_h;
    let top_pad = ((avail.y - content_h) * 0.5).max(24.0);

    let icon_color = if dark {
        Color32::from_rgb(0x8E, 0x91, 0x96)
    } else {
        Color32::from_rgb(0x5E, 0x64, 0x6E)
    };
    let subtitle = if state.back_online {
        OFFLINE_SUBTITLE_RELOADING
    } else {
        OFFLINE_SUBTITLE_IDLE
    };

    ui.allocate_ui_with_layout(
        vec2(avail.x.max(max_w), avail.y.max(content_h + top_pad * 2.0)),
        Layout::top_down(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(top_pad);

            // Cloud-off icon
            let (icon_rect, _) =
                ui.allocate_exact_size(vec2(OFFLINE_ICON_SIZE, OFFLINE_ICON_SIZE), Sense::hover());
            if ui.is_rect_visible(icon_rect) {
                draw_cloud_off_icon(ui.painter(), icon_rect, icon_color);
            }
            ui.add_space(18.0);

            // Heading
            ui.label(
                RichText::new(OFFLINE_HEADING)
                    .size(22.0)
                    .strong()
                    .color(ui.visuals().text_color()),
            );
            ui.add_space(8.0);

            // Subtitle
            ui.label(
                RichText::new(subtitle)
                    .size(14.0)
                    .color(ui.visuals().weak_text_color()),
            );
            ui.add_space(22.0);

            // Centered pill buttons: Try again | Details
            let try_w = ui
                .painter()
                .layout_no_wrap(
                    OFFLINE_TRY_AGAIN.to_owned(),
                    FontId::proportional(14.0),
                    Color32::WHITE,
                )
                .size()
                .x
                + 40.0;
            let det_w = ui
                .painter()
                .layout_no_wrap(
                    OFFLINE_DETAILS.to_owned(),
                    FontId::proportional(14.0),
                    Color32::WHITE,
                )
                .size()
                .x
                + 40.0;
            let btn_gap = 12.0;
            let row_w = try_w.max(88.0) + btn_gap + det_w.max(88.0);
            ui.allocate_ui_with_layout(
                vec2(row_w, OFFLINE_BTN_H),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = btn_gap;
                    if draw_pill_button(ui, OFFLINE_TRY_AGAIN, true, false, dark).clicked() {
                        action = OfflineAction::TryAgain;
                    }
                    if draw_pill_button(ui, OFFLINE_DETAILS, false, state.expanded, dark).clicked()
                    {
                        action = OfflineAction::ToggleDetails;
                    }
                },
            );

            // Morphing Details troubleshooting panel (3 concise lines)
            if morph_t > 0.005 {
                ui.add_space(details_gap);
                let (box_rect, _) = ui.allocate_exact_size(vec2(max_w, details_h), Sense::hover());
                let prev_clip = ui.clip_rect();
                ui.set_clip_rect(prev_clip.intersect(box_rect));
                let slide_y = (1.0 - morph_t) * 8.0;
                let inner_rect = Rect::from_min_size(
                    Pos2::new(box_rect.left(), box_rect.top() + slide_y),
                    vec2(max_w, full_details_h),
                );
                let card_bg = if dark {
                    Color32::from_white_alpha((14.0 * morph_t).round() as u8)
                } else {
                    Color32::from_black_alpha((12.0 * morph_t).round() as u8)
                };
                let card_border = if dark {
                    Color32::from_white_alpha((34.0 * morph_t).round() as u8)
                } else {
                    Color32::from_black_alpha((28.0 * morph_t).round() as u8)
                };
                ui.painter()
                    .rect_filled(inner_rect, CornerRadius::same(12), card_bg);
                ui.painter().rect_stroke(
                    inner_rect,
                    CornerRadius::same(12),
                    Stroke::new(1.0, card_border),
                    StrokeKind::Inside,
                );
                let tip_color = ui.visuals().weak_text_color().gamma_multiply(morph_t);
                let tip_font = FontId::proportional(13.0);
                let mut y = inner_rect.top() + 14.0;
                for tip in OFFLINE_TIPS {
                    let line = format!("• {tip}");
                    let g = ui
                        .painter()
                        .layout_no_wrap(line, tip_font.clone(), tip_color);
                    ui.painter()
                        .galley(Pos2::new(inner_rect.left() + 16.0, y), g, tip_color);
                    y += 20.0;
                }
                ui.set_clip_rect(prev_clip);
            }

            // Footer timestamp
            if !state.last_checked_label.is_empty() {
                ui.add_space(26.0);
                ui.label(
                    RichText::new(&state.last_checked_label)
                        .size(12.0)
                        .color(ui.visuals().weak_text_color().gamma_multiply(0.8)),
                );
            }
        },
    );

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput};

    fn find_label(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
        let a11y = out.platform_output.accesskit_update.as_ref()?;
        for (_, node) in &a11y.nodes {
            if node.label() == Some(label)
                && let Some(b) = node.bounds()
            {
                return Some(Pos2::new(
                    (b.x0 as f32 + b.x1 as f32) * 0.5,
                    (b.y0 as f32 + b.y1 as f32) * 0.5,
                ));
            }
        }
        None
    }

    fn has_text(out: &egui::FullOutput, needle: &str) -> bool {
        fn visit(shape: &egui::Shape, needle: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.job.text.contains(needle),
                egui::Shape::Vec(vs) => vs.iter().any(|s| visit(s, needle)),
                _ => false,
            }
        }
        out.shapes.iter().any(|s| visit(&s.shape, needle))
    }

    fn run_frame(
        ctx: &egui::Context,
        time: f64,
        events: Vec<Event>,
        state: &mut OfflineUiState,
    ) -> (egui::FullOutput, OfflineAction) {
        let mut act = OfflineAction::None;
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 720.0))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        act = draw_offline_view(ui, state);
                    });
            },
        );
        out.textures_delta.clear();
        (out, act)
    }

    #[test]
    fn formats_12_hour_checked_timestamps_correctly() {
        assert_eq!(format_clock_12h(0, 5, 9), "Checked 12:05:09 AM");
        assert_eq!(format_clock_12h(11, 59, 59), "Checked 11:59:59 AM");
        assert_eq!(format_clock_12h(12, 0, 0), "Checked 12:00:00 PM");
        assert_eq!(format_clock_12h(18, 30, 6), "Checked 06:30:06 PM");
    }

    #[test]
    fn svg_arc_points_start_and_end_at_exact_endpoints() {
        let pts = svg_arc_points((9.1, 4.6), (18.7, 10.5), 6.5, false, true, 16);
        assert_eq!(pts.len(), 17);
        assert!((pts[0].0 - 9.1).abs() < 1e-3 && (pts[0].1 - 4.6).abs() < 1e-3);
        assert!((pts[16].0 - 18.7).abs() < 1e-3 && (pts[16].1 - 10.5).abs() < 1e-3);
        // Verify outward curvature (W3C SVG F.6.5): top dome bows upward, right/left lobes bow outward.
        assert!(
            pts[8].1 < 5.0,
            "upper dome should bow upward, got {:?}",
            pts[8]
        );
        let right = svg_arc_points((18.7, 10.5), (21.5, 17.6), 4.5, false, true, 12);
        assert!(
            right[6].0 > 21.0,
            "right lobe should bow rightward, got {:?}",
            right[6]
        );
        let left = svg_arc_points((4.8, 8.7), (6.5, 19.0), 5.5, false, false, 16);
        assert!(
            left[8].0 < 3.0,
            "left lobe should bow leftward, got {:?}",
            left[8]
        );
    }

    #[test]
    fn offline_view_renders_copy_buttons_and_morphs_details() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut st = OfflineUiState {
            last_checked_label: "Checked 06:30:06 PM".into(),
            ..Default::default()
        };

        let (out0, _) = run_frame(&ctx, 1.0, vec![], &mut st);
        assert!(has_text(&out0, OFFLINE_HEADING));
        assert!(has_text(&out0, OFFLINE_SUBTITLE_IDLE));
        assert!(has_text(&out0, "Checked 06:30:06 PM"));
        assert!(!has_text(&out0, OFFLINE_TIPS[0]));

        // Click Details pill button
        let det_pos = find_label(&out0, OFFLINE_DETAILS).expect("Details button missing");
        let _ = run_frame(&ctx, 1.05, vec![Event::PointerMoved(det_pos)], &mut st);
        let _ = run_frame(
            &ctx,
            1.1,
            vec![
                Event::PointerMoved(det_pos),
                Event::PointerButton {
                    pos: det_pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut st,
        );
        let (_, act) = run_frame(
            &ctx,
            1.12,
            vec![
                Event::PointerMoved(det_pos),
                Event::PointerButton {
                    pos: det_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut st,
        );
        assert_eq!(act, OfflineAction::ToggleDetails);
        st.expanded = true;

        // Mid-animation frame renders details progressively, settled frame shows all 3 tips.
        let (_mid, _) = run_frame(&ctx, 1.25, vec![], &mut st);
        let (settled, _) = run_frame(&ctx, 1.6, vec![], &mut st);
        for tip in OFFLINE_TIPS {
            assert!(has_text(&settled, tip), "missing tip: {tip}");
        }

        // Back online subtitle switch
        st.back_online = true;
        let (reloading, _) = run_frame(&ctx, 1.7, vec![], &mut st);
        assert!(has_text(&reloading, OFFLINE_SUBTITLE_RELOADING));

        // Click Try again pill button
        let try_pos = find_label(&reloading, OFFLINE_TRY_AGAIN).expect("Try again button missing");
        let _ = run_frame(&ctx, 1.72, vec![Event::PointerMoved(try_pos)], &mut st);
        let _ = run_frame(
            &ctx,
            1.74,
            vec![
                Event::PointerMoved(try_pos),
                Event::PointerButton {
                    pos: try_pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut st,
        );
        let (_, try_act) = run_frame(
            &ctx,
            1.76,
            vec![
                Event::PointerMoved(try_pos),
                Event::PointerButton {
                    pos: try_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut st,
        );
        assert_eq!(try_act, OfflineAction::TryAgain);
    }

    #[test]
    fn offline_details_snaps_instantly_when_reduced_motion_is_enabled() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let mut st = OfflineUiState {
            expanded: true,
            last_checked_label: "Checked 06:30:06 PM".into(),
            ..Default::default()
        };
        let (out, _) = run_frame(&ctx, 1.0, vec![], &mut st);
        for tip in OFFLINE_TIPS {
            assert!(has_text(&out, tip));
        }
    }
}
