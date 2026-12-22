//! Original 18-point line art. Each control exposes its name even in compact mode.
use super::design::motion;
use eframe::egui::{self, Rect, Stroke, Ui, vec2};

#[derive(Clone, Copy)]
pub enum Icon {
    Menu,
    Back,
    Next,
    Home,
    Subs,
    Music,
    Game,
    Live,
    Mic,
    Clock,
    Later,
    List,
    Star,
    Folder,
    Drive,
    Settings,
    Search,
    Close,
    Paste,
    #[allow(dead_code)]
    Play,
    #[allow(dead_code)]
    Pause,
    #[allow(dead_code)]
    Stop,
    PrevTrack,
    NextTrack,
    Refresh,
    Heart,
    User,
    Private,
    Pin,
    Chip,
    Check,
}

impl Icon {
    fn path(self) -> &'static [&'static [(i8, i8)]] {
        match self {
            Self::Menu => &[&[(2, 4), (16, 4)], &[(2, 9), (16, 9)], &[(2, 14), (16, 14)]],
            Self::Back => &[&[(12, 3), (6, 9), (12, 15)]],
            Self::Next => &[&[(6, 3), (12, 9), (6, 15)]],
            Self::Home => &[&[
                (2, 8),
                (9, 2),
                (16, 8),
                (16, 16),
                (11, 16),
                (11, 11),
                (7, 11),
                (7, 16),
                (2, 16),
                (2, 8),
            ]],
            Self::Subs => &[
                &[(2, 6), (16, 6), (16, 16), (2, 16), (2, 6)],
                &[(4, 3), (14, 3)],
                &[(8, 9), (11, 11), (8, 13), (8, 9)],
            ],
            Self::Music => &[&[(6, 14), (6, 4), (15, 2), (15, 12)], &[(6, 7), (15, 5)]],
            Self::Game => &[
                &[
                    (1, 14),
                    (3, 5),
                    (5, 4),
                    (13, 4),
                    (15, 5),
                    (17, 14),
                    (14, 14),
                    (12, 11),
                    (6, 11),
                    (4, 14),
                    (1, 14),
                ],
                &[(5, 8), (8, 8)],
                &[(6, 7), (6, 9)],
                &[(12, 8), (13, 8)],
            ],
            Self::Live => &[
                &[(4, 3), (1, 6), (1, 12), (4, 15)],
                &[(14, 3), (17, 6), (17, 12), (14, 15)],
                &[(6, 6), (5, 9), (6, 12)],
                &[(12, 6), (13, 9), (12, 12)],
            ],
            Self::Mic => &[
                &[
                    (6, 4),
                    (8, 2),
                    (10, 2),
                    (12, 4),
                    (12, 9),
                    (10, 11),
                    (8, 11),
                    (6, 9),
                    (6, 4),
                ],
                &[(3, 8), (4, 12), (7, 14), (11, 14), (14, 12), (15, 8)],
                &[(9, 14), (9, 17)],
            ],
            Self::Clock => &[&[(9, 5), (9, 9), (12, 11)]],
            Self::Later => &[&[(4, 2), (14, 2), (14, 16), (9, 12), (4, 16), (4, 2)]],
            Self::List => &[
                &[(2, 4), (15, 4)],
                &[(2, 9), (9, 9)],
                &[(2, 14), (8, 14)],
                &[(12, 9), (17, 12), (12, 15), (12, 9)],
            ],
            Self::Star => &[&[
                (9, 1),
                (11, 6),
                (17, 7),
                (13, 11),
                (14, 16),
                (9, 13),
                (4, 16),
                (5, 11),
                (1, 7),
                (7, 6),
                (9, 1),
            ]],
            Self::Folder => &[&[(1, 4), (7, 4), (9, 6), (17, 6), (17, 15), (1, 15), (1, 4)]],
            Self::Drive => &[
                &[
                    (1, 10),
                    (4, 3),
                    (14, 3),
                    (17, 10),
                    (17, 15),
                    (1, 15),
                    (1, 10),
                    (17, 10),
                ],
                &[(12, 12), (14, 12)],
            ],
            Self::Settings => &[
                &[(2, 5), (4, 5)],
                &[(10, 5), (16, 5)],
                &[(2, 13), (8, 13)],
                &[(14, 13), (16, 13)],
            ],
            Self::Search => &[&[(12, 12), (16, 16)]],
            Self::Close => &[&[(4, 4), (14, 14)], &[(4, 14), (14, 4)]],
            Self::Paste => &[
                &[(6, 4), (3, 4), (3, 16), (15, 16), (15, 4), (12, 4)],
                &[(6, 2), (12, 2), (12, 6), (6, 6), (6, 2)],
            ],
            Self::Play => &[&[(4, 2), (15, 9), (4, 16), (4, 2)]],
            Self::Pause => &[&[(6, 3), (6, 15)], &[(12, 3), (12, 15)]],
            Self::Stop => &[&[(3, 3), (15, 3), (15, 15), (3, 15), (3, 3)]],
            Self::PrevTrack => &[&[(4, 3), (4, 15)], &[(14, 3), (5, 9), (14, 15), (14, 3)]],
            Self::NextTrack => &[&[(14, 3), (14, 15)], &[(4, 3), (13, 9), (4, 15), (4, 3)]],
            Self::Refresh => &[&[(11, 2), (14, 5), (10, 6)]],
            Self::Heart => &[&[
                (9, 15),
                (3, 9),
                (2, 6),
                (4, 3),
                (7, 3),
                (9, 5),
                (11, 3),
                (14, 3),
                (16, 6),
                (15, 9),
                (9, 15),
            ]],
            Self::User => &[&[(3, 16), (4, 13), (7, 11), (11, 11), (14, 13), (15, 16)]],
            Self::Private => &[
                &[(2, 8), (16, 8)],
                &[(4, 8), (6, 3), (12, 3), (14, 8)],
                &[(8, 12), (10, 12)],
            ],
            Self::Pin => &[
                &[(6, 2), (12, 2), (11, 7), (14, 10), (4, 10), (7, 7), (6, 2)],
                &[(9, 10), (9, 16)],
            ],
            Self::Chip => &[
                &[(5, 5), (13, 5), (13, 13), (5, 13), (5, 5)],
                &[(7, 7), (11, 7), (11, 11), (7, 11), (7, 7)],
                &[(7, 2), (7, 5)],
                &[(11, 2), (11, 5)],
                &[(7, 13), (7, 16)],
                &[(11, 13), (11, 16)],
                &[(2, 7), (5, 7)],
                &[(2, 11), (5, 11)],
                &[(13, 7), (16, 7)],
                &[(13, 11), (16, 11)],
            ],
            Self::Check => &[&[(4, 9), (7, 13), (14, 5)]],
        }
    }

    /// Draws this 18-point vector icon centered at `center` without allocating a widget.
    pub fn paint_at(self, p: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
        let origin = center - vec2(9.0, 9.0);
        let stroke = Stroke::new(1.6, color);
        let pt = |(x, y): (i8, i8)| origin + vec2(x as f32, y as f32);
        for path in self.path() {
            for line in path.windows(2) {
                p.line_segment([pt(line[0]), pt(line[1])], stroke);
            }
        }
        match self {
            Self::Clock => {
                p.circle_stroke(center, 7.0, stroke);
            }
            Self::Search => {
                p.circle_stroke(pt((7, 7)), 5.5, stroke);
            }
            Self::Live => {
                p.circle_filled(center, 1.6, color);
            }
            Self::Music => {
                p.circle_filled(pt((4, 14)), 2.3, color);
                p.circle_filled(pt((13, 12)), 2.3, color);
            }
            Self::Settings => {
                p.circle_stroke(pt((7, 5)), 2.5, stroke);
                p.circle_stroke(pt((11, 13)), 2.5, stroke);
            }
            Self::Refresh => {
                let r = 5.8_f32;
                let start = -0.35_f32;
                let end = std::f32::consts::TAU - 1.25;
                let pts: Vec<_> = (0..=14)
                    .map(|i| {
                        let a = start + (end - start) * (i as f32 / 14.0);
                        center + vec2(a.cos() * r, a.sin() * r)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, stroke));
            }
            Self::User => {
                p.circle_stroke(pt((9, 6)), 3.2, stroke);
            }
            Self::Private => {
                p.circle_stroke(pt((6, 13)), 2.3, stroke);
                p.circle_stroke(pt((12, 13)), 2.3, stroke);
            }
            _ => {}
        }
    }

    pub fn button(self, ui: &mut Ui, label: &str) -> bool {
        self.item(ui, label, 32.0, false, false, true)
    }

    pub fn item(
        self,
        ui: &mut Ui,
        label: &str,
        width: f32,
        show: bool,
        selected: bool,
        enabled: bool,
    ) -> bool {
        let (r, resp) = ui.allocate_exact_size(
            vec2(width, 32.0),
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label)
        });
        if ui.is_rect_visible(r) {
            let v = ui.visuals();
            let t = motion(ui, resp.id, enabled && (resp.hovered() || resp.has_focus()));
            let bg = if selected {
                v.selection.bg_fill
            } else {
                v.widgets.hovered.bg_fill.gamma_multiply(t)
            };
            let color = if selected {
                v.selection.stroke.color
            } else if enabled {
                v.text_color()
            } else {
                v.weak_text_color().gamma_multiply(0.55)
            };
            let p = ui.painter();
            p.rect_filled(r, 7, bg);
            if resp.has_focus() {
                p.rect_stroke(r, 7, v.selection.stroke, egui::StrokeKind::Inside);
            }
            let center = egui::pos2(
                r.left() + 16.0,
                r.center().y + f32::from(resp.is_pointer_button_down_on()),
            );
            self.paint_at(p, center, color);
            if show {
                let clip = Rect::from_min_max(r.min + vec2(34.0, 0.0), r.max);
                p.with_clip_rect(clip).text(
                    clip.left_center(),
                    egui::Align2::LEFT_CENTER,
                    label,
                    egui::TextStyle::Button.resolve(ui.style()),
                    color,
                );
            }
        }
        enabled && resp.on_hover_text(label).clicked()
    }
}
