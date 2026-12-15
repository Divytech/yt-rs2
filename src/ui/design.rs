//! Shared palette, type scale, focus treatment and motion policy.
use crate::storage::global::Scheme;
use eframe::egui::{self, Color32, FontId, Stroke, TextStyle, Theme, Ui, vec2};

pub const GAP: f32 = 14.0;
pub const CARD_META: f32 = 80.0;
pub const RAIL_BREAKPOINT: f32 = 1060.0;
pub const WATCH_BREAKPOINT: f32 = 920.0;

pub fn install(ctx: &egui::Context, scheme: Scheme, reduced_motion: bool) {
    ctx.set_theme(match scheme {
        Scheme::System => egui::ThemePreference::System,
        Scheme::Light => egui::ThemePreference::Light,
        Scheme::Dark | Scheme::Black => egui::ThemePreference::Dark,
    });
    for theme in [Theme::Dark, Theme::Light] {
        ctx.style_mut_of(theme, |style| {
            let dark = theme == Theme::Dark;
            let pair = |night, day| Color32::from_hex(if dark { night } else { day }).unwrap();
            let ink = pair("#ecedf0", "#1b1c24");
            let muted = pair("#afb2be", "#565965");
            let accent = pair("#ff8882", "#ae2929");
            let panel = if dark && scheme == Scheme::Black {
                Color32::BLACK
            } else {
                pair("#131417", "#f9f9fb")
            };
            let surface = pair("#202126", "#ffffff");
            let raised = pair("#292b31", "#ebedf1");
            let hover = pair("#363840", "#dfe2e9");
            let selected = pair("#512b30", "#ffded9");
            let edge = pair("#373941", "#d9dbe2");
            let v = &mut style.visuals;
            v.panel_fill = panel;
            v.window_fill = surface;
            v.extreme_bg_color = surface;
            v.faint_bg_color = raised;
            v.weak_text_color = Some(muted);
            v.hyperlink_color = pair("#8dcaff", "#125c98");
            v.error_fg_color = accent;
            v.warn_fg_color = pair("#ffca7d", "#854700");
            v.selection.bg_fill = selected;
            v.selection.stroke = Stroke::new(1.5, accent);
            v.window_stroke = Stroke::new(1.0, edge);
            let w = &mut v.widgets;
            for (state, fill) in [
                (&mut w.noninteractive, surface),
                (&mut w.inactive, raised),
                (&mut w.hovered, hover),
                (&mut w.active, selected),
                (&mut w.open, selected),
            ] {
                state.bg_fill = fill;
                state.weak_bg_fill = fill;
                state.bg_stroke = Stroke::NONE;
                state.fg_stroke = Stroke::new(1.5, ink);
                state.corner_radius = 6.into();
                state.expansion = 0.0;
            }
            w.noninteractive.bg_stroke = Stroke::new(1.0, edge);
            w.active.bg_stroke = v.selection.stroke;
            w.hovered.bg_stroke = Stroke::new(1.0, muted);
            style.spacing.item_spacing = vec2(7.0, 6.0);
            style.spacing.button_padding = vec2(9.0, 4.0);
            style.spacing.interact_size.y = 27.0;
            style.animation_time = if reduced_motion { 0.0 } else { 0.15 };
            for (kind, size) in [
                (TextStyle::Body, 14.0),
                (TextStyle::Button, 14.0),
                (TextStyle::Heading, 19.0),
                (TextStyle::Small, 12.0),
            ] {
                style.text_styles.insert(kind, FontId::proportional(size));
            }
        });
    }
    ctx.request_repaint();
}

pub fn motion(ui: &Ui, id: egui::Id, active: bool) -> f32 {
    if ui.style().animation_time == 0.0 {
        return f32::from(active);
    }
    ui.ctx().animate_bool_responsive(id, active)
}
