//! Presentation-only timing and paint ranges. Never retain a second interactive UI.
use super::design::smoothstep;
use eframe::egui::{
    self, Context, Id, LayerId, Rect, Ui, Vec2, emath::TSTransform, epaint::ClippedShape,
};
use std::sync::Arc;

pub fn metadata(u: f32) -> f32 {
    smoothstep((u - 0.11) / 0.78)
}

/// Linear phase, so a reversal retraces the same easing curve at the same speed.
#[derive(Clone, Copy)]
struct Phase {
    at: f64,
    value: f32,
    goal: bool,
}

impl Phase {
    fn sample(&mut self, now: f64, goal: bool, seconds: f32) -> f32 {
        let distance = ((now - self.at).max(0.0) as f32) / seconds;
        let value = (self.value + if self.goal { distance } else { -distance }).clamp(0.0, 1.0);
        if self.goal != goal {
            *self = Self {
                at: now,
                value,
                goal,
            };
        }
        value
    }
}

pub fn phase(ui: &Ui, id: Id, goal: bool, seconds: f32) -> f32 {
    if ui.style().animation_time <= 0.0 || seconds <= 0.0 {
        ui.data_mut(|d| d.remove::<Phase>(id));
        return f32::from(goal);
    }
    linear(ui.ctx(), id, goal, goal, seconds)
}

fn linear(ctx: &Context, id: Id, goal: bool, initial: bool, seconds: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let value = ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || Phase {
            at: now,
            value: f32::from(initial),
            goal: initial,
        })
        .sample(now, goal, seconds)
    });
    if value != f32::from(goal) {
        ctx.request_repaint();
    }
    value
}

pub fn rect(from: Rect, to: Rect, t: f32) -> Rect {
    Rect::from_min_max(from.min.lerp(to.min, t), from.max.lerp(to.max, t))
}

pub fn record_surface(ctx: &Context, rect: Rect, radius: f32) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("last-media"), (rect, radius)));
}

pub fn last_surface(ctx: &Context) -> Option<(Rect, f32)> {
    ctx.data(|d| d.get_temp(Id::unique("last-media")))
}

/// A paint-only child avoids Area's invisible first sizing pass and scroll clipping.
pub fn surface_ui(ui: &mut Ui, rect: Rect) -> Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layer_id(LayerId::new(
        egui::Order::Tooltip,
        Id::unique("moving-media"),
    )));
    child.set_clip_rect(ui.ctx().content_rect());
    child
}

#[derive(Clone, Copy)]
pub struct PaintStart(LayerId, usize);

impl PaintStart {
    pub fn here(ui: &Ui) -> Self {
        let layer = ui.layer_id();
        Self(
            layer,
            ui.ctx()
                .graphics(|g| g.get(layer).map_or(0, |l| l.next_idx().0)),
        )
    }

    pub fn effect(self, ctx: &Context, offset: Vec2, opacity: f32) {
        ctx.graphics_mut(|g| {
            let list = g.entry(self.0);
            for i in self.1..list.next_idx().0 {
                list.mutate_shape(egui::layers::ShapeIdx(i), |s| {
                    apply_effect(s, offset, opacity)
                });
            }
        });
    }

    pub fn capture(self, ctx: &Context, end: usize) -> Snapshot {
        ctx.graphics(|g| {
            Snapshot(
                g.get(self.0)
                    .map(|l| l.all_entries().take(end).skip(self.1).cloned().collect())
                    .unwrap_or_default(),
            )
        })
    }
}

fn apply_effect(s: &mut ClippedShape, offset: Vec2, opacity: f32) {
    // Generic shape transforms copy every glyph mesh. Translation and opacity
    // are already represented on TextShape itself.
    if let egui::Shape::Text(text) = &mut s.shape {
        text.pos += offset;
        text.opacity_factor *= opacity;
        s.clip_rect = s.clip_rect.translate(offset);
        return;
    }
    if offset != Vec2::ZERO {
        s.transform(TSTransform::from_translation(offset));
    }
    if opacity < 1.0 {
        egui::epaint::shape_transform::adjust_colors(&mut s.shape, move |c| {
            if *c != egui::Color32::PLACEHOLDER {
                *c = c.gamma_multiply(opacity);
            }
        });
    }
}

/// Paint-only copy, with shared text galleys and no widget responses.
#[derive(Clone, Default)]
pub struct Snapshot(Arc<[ClippedShape]>);

impl Snapshot {
    pub fn paint(&self, ctx: &Context, layer: LayerId, offset: Vec2, opacity: f32) {
        if opacity <= 0.0 {
            return;
        }
        ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            for mut s in self.0.iter().cloned() {
                apply_effect(&mut s, offset, opacity);
                list.add(s.clip_rect, s.shape);
            }
        });
    }
}

pub fn mark_metadata(ui: &Ui) {
    let mark = PaintStart::here(ui);
    ui.data_mut(|d| d.insert_temp(Id::unique("watch-metadata-start"), mark));
}

pub fn finish_metadata(ui: &Ui, leaving: bool, incoming: Option<f32>, outgoing: Option<f32>) {
    let ctx = ui.ctx();
    let id = Id::unique("watch-metadata-out");
    let mark = ctx.data_mut(|d| {
        let key = Id::unique("watch-metadata-start");
        let mark = d.get_temp::<PaintStart>(key);
        d.remove::<PaintStart>(key);
        mark
    });
    let resume = id.with("resume");
    let incoming = incoming.map(|t| {
        egui::lerp(
            ctx.data(|d| d.get_temp::<f32>(resume)).unwrap_or(0.0)..=1.0,
            t,
        )
    });
    if let Some(mark) = mark {
        if leaving {
            let snap = mark.capture(ctx, usize::MAX);
            ctx.data_mut(|d| d.insert_temp(id, (snap, incoming.unwrap_or(1.0))));
        }
        if let Some(a) = incoming {
            mark.effect(ctx, egui::vec2(0.0, 17.0 * (1.0 - a)), a);
        }
    }
    if let Some(t) = outgoing {
        if let Some((snap, start)) = ctx.data(|d| d.get_temp::<(Snapshot, f32)>(id)) {
            let a = start * (1.0 - t);
            ctx.data_mut(|d| d.insert_temp(resume, a));
            snap.paint(ctx, ui.layer_id(), egui::vec2(0.0, 17.0 * (1.0 - a)), a);
        }
    } else if !leaving {
        ctx.data_mut(|d| {
            d.remove::<(Snapshot, f32)>(id);
            if incoming.is_none() {
                d.remove::<f32>(resume);
            }
        });
    }
}

/// Fullscreen changes the window immediately. Carry only the previous header
/// artwork across the boundary, never its buttons, hit map or video surface.
pub fn fullscreen_header(
    ui: &Ui,
    header: PaintStart,
    end: PaintStart,
    entering: bool,
    fullscreen: bool,
    progress: Option<f32>,
) {
    let key = Id::unique("fullscreen-header");
    let ctx = ui.ctx();
    if entering {
        let art = header.capture(ctx, end.1);
        ctx.data_mut(|d| d.insert_temp(key, art));
    } else if fullscreen && let Some(t) = progress {
        if let Some(art) = ctx.data(|d| d.get_temp::<Snapshot>(key)) {
            art.paint(ctx, ui.layer_id(), Vec2::ZERO, 1. - t);
        }
    } else {
        ctx.data_mut(|d| d.remove::<Snapshot>(key));
    }
}

/// Layer transforms keep the painted menu and its input coordinates together.
fn anchored(anchor: egui::Pos2, t: f32, reach: f32) -> TSTransform {
    // AccessKit exposes layout-space row centers. Limit travel on tall menus
    // so the original center stays within the same clickable row throughout.
    let shrink = (10.0 / reach.max(1.0)).min(0.07);
    let scale = egui::lerp((1.0 - shrink)..=1.0, t);
    TSTransform::new(anchor.to_vec2() * (1.0 - scale), scale)
}

pub struct Popover {
    layer: LayerId,
    transform: TSTransform,
    anchor: egui::Pos2,
    opacity: f32,
}

impl Popover {
    pub fn identity(ctx: &Context, id: Id, identity: Id) {
        ctx.data_mut(|d| {
            let key = id.with("menu-identity");
            if d.get_temp::<Id>(key) != Some(identity) {
                d.insert_temp(key, identity);
                d.remove::<(Id, Snapshot)>(id);
                d.remove::<Phase>(id.with("menu-phase"));
            }
        });
    }

    pub fn begin(ctx: &Context, id: Id, anchor: egui::Pos2, open: bool) -> Self {
        let layer = LayerId::new(egui::Order::Tooltip, id);
        let key = id.with("menu-phase");
        let t = if ctx.global_style().animation_time == 0.0 {
            ctx.data_mut(|d| d.remove::<Phase>(key));
            f32::from(open)
        } else {
            smoothstep(linear(
                ctx,
                key,
                open,
                false,
                super::design::ANCHORED_MENU_SECS,
            ))
        };
        let transform = if t == 0.0 && !open {
            TSTransform::IDENTITY
        } else {
            anchored(
                anchor,
                t,
                ctx.data(|d| d.get_temp::<f32>(id.with("reach")))
                    .unwrap_or_default(),
            )
        };
        ctx.set_transform_layer(layer, transform);
        if !open {
            if t > 0.0 {
                if let Some((_, snap)) = ctx.data(|d| d.get_temp::<(Id, Snapshot)>(id)) {
                    snap.paint(ctx, layer, Vec2::ZERO, t);
                }
            } else {
                ctx.data_mut(|d| d.remove::<(Id, Snapshot)>(id));
            }
        }
        Self {
            layer,
            transform,
            anchor,
            opacity: t,
        }
    }

    pub fn finish(&self, ctx: &Context, bounds: Rect, content: Id) -> Rect {
        let id = self.layer.id;
        let reach = (self.anchor.y - bounds.top())
            .abs()
            .max((self.anchor.y - bounds.bottom()).abs());
        ctx.data_mut(|d| d.insert_temp(id.with("reach"), reach));
        let start = PaintStart(self.layer, 0);
        if ctx.global_style().animation_time > 0.0 && self.opacity > 0.0 {
            let revision = content.with((
                bounds.min.x.to_bits(),
                bounds.min.y.to_bits(),
                self.opacity == 1.0,
            ));
            let changed = ctx.data(|d| {
                d.get_temp::<(Id, Snapshot)>(id)
                    .is_none_or(|(old, _)| old != revision)
            });
            if changed
                || ctx.input(|i| i.pointer.any_pressed() || i.smooth_scroll_delta != Vec2::ZERO)
            {
                let snap = start.capture(ctx, usize::MAX);
                ctx.data_mut(|d| d.insert_temp(id, (revision, snap)));
            }
        }
        if self.opacity < 1.0 {
            start.effect(ctx, Vec2::ZERO, self.opacity);
        }
        self.transform * bounds
    }
}

/// One clock per visible content region. Changing the key restarts only this region.
pub fn enter(ui: &Ui, id: Id, key: Id, seconds: f32) -> f32 {
    let now = ui.input(|i| i.time);
    let start = ui.data_mut(|d| {
        let state = d.get_temp_mut_or_insert_with(id, || (key, now));
        if state.0 != key {
            *state = (key, now);
        }
        if ui.style().animation_time <= 0.0 {
            state.1 = now - f64::from(seconds);
        }
        state.1
    });
    let u = ((now - start) as f32 / seconds).clamp(0., 1.);
    if u < 1. {
        ui.ctx().request_repaint();
    }
    u
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};
    #[test]
    fn anchored_popup_scales_in_place_and_clears_input_transform_on_close() {
        let ctx = Context::default();
        let id = Id::unique("test-menu");
        let anchor = pos2(314., 82.);
        let sample = |time, open| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    Popover::begin(ui.ctx(), id, anchor, open);
                },
            );
            out.textures_delta.clear();
            ctx.layer_transform_to_global(LayerId::new(egui::Order::Tooltip, id))
        };
        let first = sample(0.0, true).unwrap();
        assert_eq!(first.scaling, 0.93);
        assert!((first * anchor).distance(anchor) < 0.001);
        let mid = sample(0.09, true).unwrap();
        assert!((mid.scaling - 0.965).abs() < 0.001);
        assert_eq!(sample(0.09, false), Some(mid));
        assert!(sample(0.19, false).is_none());
    }

    #[test]
    fn media_geometry_reverses_and_uses_resized_destination() {
        let card = Rect::from_min_size(pos2(25., 48.), vec2(320., 180.));
        let watch = Rect::from_min_size(pos2(10., 60.), vec2(960., 540.));
        let resized = Rect::from_min_size(pos2(70., 70.), vec2(640., 360.));
        assert_eq!(rect(card, watch, 0.), card);
        assert_eq!(rect(card, watch, 1.), watch);
        let mid = rect(card, watch, 0.5);
        assert_eq!(mid, rect(watch, card, 0.5));
        assert_eq!(rect(mid, card, 0.), mid);
        assert_eq!(rect(mid, resized, 1.), resized);
        for t in [0.1, 0.25, 0.8] {
            let r = rect(mid, resized, t);
            assert!((r.aspect_ratio() - 16. / 9.).abs() < 0.0001);
        }
        assert_eq!(metadata(0.11), 0.0);
        assert!((metadata(0.5) - 0.5).abs() < 0.0001);
        assert_eq!(metadata(0.89), 1.0);
    }

    #[test]
    fn phase_reverses_without_jumping_then_sleeps_and_respects_reduced_motion() {
        let ctx = Context::default();
        let frame = |time, goal, reduced| {
            let mut v = 0.;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    if reduced {
                        ui.style_mut().animation_time = 0.;
                    }
                    v = phase(ui, Id::unique("test"), goal, 0.28);
                },
            );
            out.textures_delta.clear();
            (
                v,
                out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            )
        };
        assert_eq!(frame(0., false, false).0, 0.);
        assert_eq!(frame(1., true, false).0, 0.);
        let half = frame(1.14, false, false);
        assert!((half.0 - 0.5).abs() < 0.0001);
        assert_eq!(half.1, std::time::Duration::ZERO);
        assert!((frame(1.21, false, false).0 - 0.25).abs() < 0.0001);
        assert_eq!(frame(1.29, false, false).0, 0.);
        frame(1.30, false, false);
        assert_eq!(frame(1.31, false, false).1, std::time::Duration::MAX);
        assert_eq!(frame(2., true, true).0, 1.);
        assert_eq!(frame(2.01, false, true).0, 0.);
    }
}
