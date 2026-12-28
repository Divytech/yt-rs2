//! Signed-out Home Feed — Part C: minimal empty-state welcome screen.
//!
//! Displayed inside the Home content area only when the backend contract
//! [`crate::app::YtApp::guest_home_empty`] is true (signed out, Home settled
//! without errors, and both local watch history and local subscriptions are
//! genuinely empty). The existing header (with search bar) and sidebar remain
//! untouched outside this content area.

use eframe::egui::{self, Align, Layout, RichText, Ui};

pub const WELCOME_HEADING: &str = "Start watching to discover more";
pub const WELCOME_SUBTITLE: &str = "Search for videos to build your personalized feed.";
pub const WELCOME_MAX_WIDTH: f32 = 440.0;
pub const WELCOME_HEADING_SIZE: f32 = 24.0;
pub const WELCOME_SUBTITLE_SIZE: f32 = 14.0;
pub const WELCOME_GAP_Y: f32 = 8.0;

/// Renders the centered, minimal signed-out welcome message within the
/// available Home content area.
pub(super) fn draw_guest_welcome(ui: &mut Ui) {
    let avail = ui.available_size();
    let max_w = WELCOME_MAX_WIDTH.min((avail.x - 32.0).max(160.0));
    let heading_galley = ui.painter().layout(
        WELCOME_HEADING.to_owned(),
        egui::FontId::proportional(WELCOME_HEADING_SIZE),
        ui.visuals().text_color(),
        max_w,
    );
    let subtitle_galley = ui.painter().layout(
        WELCOME_SUBTITLE.to_owned(),
        egui::FontId::proportional(WELCOME_SUBTITLE_SIZE),
        ui.visuals().weak_text_color(),
        max_w,
    );
    let content_h = heading_galley.size().y + WELCOME_GAP_Y + subtitle_galley.size().y;
    let top_pad = ((avail.y - content_h) * 0.5).max(24.0);

    ui.allocate_ui_with_layout(
        egui::vec2(avail.x.max(max_w), avail.y.max(content_h + top_pad * 2.0)),
        Layout::top_down(Align::Center),
        |ui| {
            ui.add_space(top_pad);
            ui.allocate_ui_with_layout(
                egui::vec2(max_w, content_h),
                Layout::top_down(Align::Center),
                |ui| {
                    ui.set_max_width(max_w);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(
                        RichText::new(WELCOME_HEADING)
                            .size(WELCOME_HEADING_SIZE)
                            .color(ui.visuals().text_color())
                            .strong(),
                    );
                    ui.add_space(WELCOME_GAP_Y);
                    ui.label(
                        RichText::new(WELCOME_SUBTITLE)
                            .size(WELCOME_SUBTITLE_SIZE)
                            .color(ui.visuals().weak_text_color()),
                    );
                },
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Pos2, RawInput, Rect, vec2};

    fn text_rects(out: &egui::FullOutput, needle: &str) -> Vec<Rect> {
        let mut hits = Vec::new();
        for shape in &out.shapes {
            if let egui::epaint::Shape::Text(t) = &shape.shape
                && t.galley.job.text.contains(needle)
            {
                hits.push(t.visual_bounding_rect());
            }
        }
        hits
    }

    fn render_welcome(size: egui::Vec2, dark: bool) -> egui::FullOutput {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, draw_guest_welcome);
            },
        );
        out.textures_delta.clear();
        out
    }

    #[test]
    fn guest_welcome_renders_exact_copy_centered_within_440px_in_dark_and_light() {
        for dark in [true, false] {
            let out = render_welcome(vec2(1280.0, 720.0), dark);
            let h_rects = text_rects(&out, WELCOME_HEADING);
            let s_rects = text_rects(&out, WELCOME_SUBTITLE);
            assert_eq!(h_rects.len(), 1, "expected heading once (dark={dark})");
            assert_eq!(s_rects.len(), 1, "expected subtitle once (dark={dark})");
            let hr = h_rects[0];
            let sr = s_rects[0];
            assert!(hr.width() <= WELCOME_MAX_WIDTH + 1.0);
            assert!(sr.width() <= WELCOME_MAX_WIDTH + 1.0);
            assert!((hr.center().x - 640.0).abs() < 4.0);
            assert!((sr.center().x - 640.0).abs() < 4.0);
            assert!((hr.bottom() + WELCOME_GAP_Y - sr.top()).abs() < 6.0);
            let mid_y = (hr.top() + sr.bottom()) * 0.5;
            assert!((mid_y - 360.0).abs() < 40.0);
            // No extra search box or button inside the welcome screen.
            if let Some(a11y) = &out.platform_output.accesskit_update {
                assert!(
                    !a11y.nodes.iter().any(|(_, n)| {
                        matches!(
                            n.role(),
                            egui::accesskit::Role::Button | egui::accesskit::Role::TextInput
                        )
                    }),
                    "welcome screen must not add buttons or search inputs"
                );
            }
        }
    }

    #[test]
    fn guest_welcome_adapts_cleanly_to_narrow_windows() {
        let out = render_welcome(vec2(360.0, 600.0), true);
        let h_rects = text_rects(&out, WELCOME_HEADING);
        let s_rects = text_rects(&out, WELCOME_SUBTITLE);
        assert_eq!(h_rects.len(), 1);
        assert_eq!(s_rects.len(), 1);
        assert!(h_rects[0].left() >= 0.0 && h_rects[0].right() <= 360.0);
        assert!(s_rects[0].left() >= 0.0 && s_rects[0].right() <= 360.0);
    }
}
