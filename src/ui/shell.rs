use super::{LibrarySection, UiAction, design, icons::Icon};
use crate::{
    backend::BrowseTab,
    storage::{ProfileSummary, SearchHistoryItem},
};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Key, Margin, Rect, Sense, Shadow, Stroke,
    StrokeKind, Ui, pos2, vec2,
};

pub struct NavBarProps<'a> {
    pub recent: &'a [SearchHistoryItem],
    pub queue: bool,
    pub expanded: bool,
    pub can_back: bool,
    pub can_forward: bool,
    pub active_tab: Option<BrowseTab>,
    pub active_library: Option<LibrarySection>,
    pub active_profile_id: i64,
    pub profiles: &'a [ProfileSummary],
    pub private_mode: bool,
    pub safe_mode: bool,
    pub hwdec_on: bool,
    pub signed_in: bool,
    pub signing_in: bool,
    pub account_name: Option<&'a str>,
    pub suggestions: &'a [String],
    pub focus_search: bool,
    pub always_on_top: bool,
    pub can_refresh: bool,
    pub loading: bool,
}

#[derive(Clone, Copy)]
struct ShellPalette {
    header_bg: Color32,
    rail_bg: Color32,
    border: Color32,
    search_bg: Color32,
    search_focus_bg: Color32,
    search_border: Color32,
    search_focus_border: Color32,
    submit_bg: Color32,
    submit_hover_bg: Color32,
    submit_border: Color32,
    icon_hover: Color32,
    icon_fg: Color32,
    icon_disabled_fg: Color32,
    brand_fg: Color32,
    nav_hover: Color32,
    nav_active: Color32,
    nav_fg: Color32,
    nav_active_fg: Color32,
    rail_label: Color32,
    private_bg: Color32,
    private_border: Color32,
    private_fg: Color32,
    avatar_border: Color32,
    avatar_ring: Color32,
    text_fg: Color32,
    hint_fg: Color32,
    focus_ring: Color32,
}

impl ShellPalette {
    fn from_visuals(v: &egui::Visuals) -> Self {
        if !v.dark_mode {
            return Self {
                header_bg: v.window_fill,
                rail_bg: v.faint_bg_color,
                border: v.window_stroke.color,
                search_bg: v.faint_bg_color,
                search_focus_bg: v.window_fill,
                search_border: v.window_stroke.color,
                search_focus_border: v.hyperlink_color,
                submit_bg: v.faint_bg_color,
                submit_hover_bg: v.widgets.hovered.bg_fill,
                submit_border: v.window_stroke.color,
                icon_hover: Color32::from_black_alpha(16),
                icon_fg: v.text_color(),
                icon_disabled_fg: v.weak_text_color().gamma_multiply(0.55),
                brand_fg: v.text_color(),
                nav_hover: v.widgets.hovered.bg_fill,
                nav_active: v.selection.bg_fill,
                nav_fg: v.text_color(),
                nav_active_fg: v.text_color(),
                rail_label: v.weak_text_color(),
                private_bg: Color32::from_rgb(0xED, 0xE7, 0xF6),
                private_border: Color32::from_rgb(0xB3, 0x9D, 0xDB),
                private_fg: Color32::from_rgb(0x4A, 0x37, 0x75),
                avatar_border: v.window_stroke.color,
                avatar_ring: Color32::from_black_alpha(24),
                text_fg: v.text_color(),
                hint_fg: v.weak_text_color(),
                focus_ring: v.selection.stroke.color,
            };
        }
        let black = v.panel_fill == Color32::BLACK;
        if black {
            return Self {
                header_bg: Color32::from_rgb(0x0A, 0x0A, 0x0C),
                rail_bg: Color32::from_rgb(0x05, 0x05, 0x07),
                border: Color32::from_rgb(0x26, 0x26, 0x2B),
                search_bg: Color32::from_rgb(0x14, 0x14, 0x18),
                search_focus_bg: Color32::from_rgb(0x1A, 0x1A, 0x20),
                search_border: Color32::from_rgb(0x32, 0x32, 0x3B),
                search_focus_border: Color32::from_rgb(0x7F, 0x98, 0xB2),
                submit_bg: Color32::from_rgb(0x19, 0x19, 0x20),
                submit_hover_bg: Color32::from_rgb(0x27, 0x27, 0x31),
                submit_border: Color32::from_rgb(0x32, 0x32, 0x3B),
                icon_hover: Color32::from_white_alpha(20),
                icon_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC),
                icon_disabled_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC).gamma_multiply(0.35),
                brand_fg: Color32::from_rgb(0xF0, 0xF3, 0xF6),
                nav_hover: Color32::from_rgb(0x1D, 0x1D, 0x24),
                nav_active: Color32::from_rgb(0x25, 0x25, 0x2D),
                nav_fg: Color32::from_rgb(0xD0, 0xD6, 0xDE),
                nav_active_fg: Color32::WHITE,
                rail_label: Color32::from_rgb(0x9C, 0xA6, 0xB0),
                private_bg: Color32::from_rgb(0x2B, 0x24, 0x38),
                private_border: Color32::from_rgb(0x58, 0x4F, 0x6E),
                private_fg: Color32::from_rgb(0xD4, 0xCA, 0xEA),
                avatar_border: Color32::from_rgb(0x6B, 0x80, 0x90),
                avatar_ring: Color32::from_white_alpha(24),
                text_fg: Color32::from_rgb(0xF0, 0xF3, 0xF6),
                hint_fg: Color32::from_rgb(0x95, 0xA0, 0xAC),
                focus_ring: Color32::from_rgb(0xA2, 0xCB, 0xFD),
            };
        }
        Self {
            header_bg: Color32::from_rgb(0x20, 0x23, 0x28),
            rail_bg: Color32::from_rgb(0x1C, 0x20, 0x25),
            border: Color32::from_rgb(0x36, 0x3D, 0x45),
            search_bg: Color32::from_rgb(0x27, 0x2C, 0x33),
            search_focus_bg: Color32::from_rgb(0x2A, 0x31, 0x39),
            search_border: Color32::from_rgb(0x41, 0x4A, 0x54),
            search_focus_border: Color32::from_rgb(0x7F, 0x98, 0xB2),
            submit_bg: Color32::from_rgb(0x2C, 0x33, 0x3C),
            submit_hover_bg: Color32::from_rgb(0x3A, 0x44, 0x4F),
            submit_border: Color32::from_rgb(0x40, 0x49, 0x53),
            icon_hover: Color32::from_white_alpha(20),
            icon_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC),
            icon_disabled_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC).gamma_multiply(0.35),
            brand_fg: Color32::from_rgb(0xF0, 0xF3, 0xF6),
            nav_hover: Color32::from_rgb(0x2E, 0x36, 0x3E),
            nav_active: Color32::from_rgb(0x32, 0x3A, 0x44),
            nav_fg: Color32::from_rgb(0xD0, 0xD6, 0xDE),
            nav_active_fg: Color32::WHITE,
            rail_label: Color32::from_rgb(0x9C, 0xA6, 0xB0),
            private_bg: Color32::from_rgb(0x36, 0x30, 0x44),
            private_border: Color32::from_rgb(0x58, 0x4F, 0x6E),
            private_fg: Color32::from_rgb(0xD4, 0xCA, 0xEA),
            avatar_border: Color32::from_rgb(0x7B, 0x95, 0xA5),
            avatar_ring: Color32::from_white_alpha(22),
            text_fg: Color32::from_rgb(0xF0, 0xF3, 0xF6),
            hint_fg: Color32::from_rgb(0x9C, 0xA6, 0xB0),
            focus_ring: Color32::from_rgb(0xA2, 0xCB, 0xFD),
        }
    }
}

const POPUP_BORDER: Color32 = Color32::from_rgb(0x48, 0x51, 0x5C);
const POPUP_TEXT: Color32 = Color32::from_rgb(0xE2, 0xE7, 0xEE);
const POPUP_MUTED: Color32 = Color32::from_rgb(0xA1, 0xAD, 0xBA);
const POPUP_SUBTEXT: Color32 = Color32::from_rgb(0x9A, 0xA8, 0xB5);
const POPUP_ICON: Color32 = Color32::from_rgb(0xA9, 0xB7, 0xC3);
const POPUP_ROW_SELECTED: Color32 = Color32::from_rgb(0x34, 0x3D, 0x49);
const POPUP_CHECK: Color32 = Color32::from_rgb(0xB2, 0xD9, 0xBF);
const SWITCH_OFF_BG: Color32 = Color32::from_rgb(0x3A, 0x42, 0x4B);
const SWITCH_OFF_BORDER: Color32 = Color32::from_rgb(0x62, 0x6D, 0x79);
const SWITCH_OFF_KNOB: Color32 = Color32::from_rgb(0xD3, 0xD9, 0xDE);
const SWITCH_ON_BG: Color32 = Color32::from_rgb(0x9C, 0x29, 0x4B);
const SWITCH_ON_BORDER: Color32 = Color32::from_rgb(0xBD, 0x53, 0x6E);

fn popup_row_hover() -> Color32 {
    Color32::from_white_alpha(20)
}

fn popup_divider_color() -> Color32 {
    Color32::from_white_alpha(29)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn header_icon_btn(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    tooltip: &str,
    enabled: bool,
    pal: ShellPalette,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(
        vec2(34.0, 34.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(r) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("hdr-hover"),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let p = ui.painter();
        if hover_t > 0.0 {
            p.rect_filled(
                r,
                CornerRadius::same(6),
                pal.icon_hover.gamma_multiply(hover_t),
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                r,
                CornerRadius::same(6),
                Stroke::new(1.5, pal.focus_ring),
                StrokeKind::Inside,
            );
        }
        let fg = if enabled {
            pal.icon_fg
        } else {
            pal.icon_disabled_fg
        };
        let center = pos2(
            r.center().x,
            r.center().y + f32::from(enabled && resp.is_pointer_button_down_on()),
        );
        icon.paint_at(p, center, fg);
    }
    resp.on_hover_text(tooltip).clicked() && enabled
}

fn action_box_btn(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    size: egui::Vec2,
    pal: ShellPalette,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(r) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("box-hover"),
            resp.hovered() || resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        let fill = lerp_color(pal.submit_bg, pal.submit_hover_bg, hover_t);
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same(9), fill);
        p.rect_stroke(
            r,
            CornerRadius::same(9),
            Stroke::new(1.0, pal.submit_border),
            StrokeKind::Inside,
        );
        if resp.has_focus() {
            p.rect_stroke(
                r,
                CornerRadius::same(9),
                Stroke::new(1.5, pal.focus_ring),
                StrokeKind::Inside,
            );
        }
        let center = pos2(
            r.center().x,
            r.center().y + f32::from(resp.is_pointer_button_down_on()),
        );
        icon.paint_at(p, center, pal.icon_fg);
    }
    resp.on_hover_text(label).clicked()
}

fn popup_enter_progress(ctx: &egui::Context, opened_at: f64) -> f32 {
    if ctx.global_style().animation_time == 0.0 {
        return 1.0;
    }
    let elapsed = (ctx.input(|i| i.time) - opened_at).max(0.0) as f32;
    if elapsed < design::SHELL_POPUP_ANIM_SECS {
        let remaining = (design::SHELL_POPUP_ANIM_SECS - elapsed).max(0.001);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
        design::ease_out_cubic(elapsed / design::SHELL_POPUP_ANIM_SECS)
    } else {
        1.0
    }
}

fn account_popup_id() -> egui::Id {
    egui::Id::unique("fp45d4-account-popup-open")
}

fn suggestions_dismissed_id() -> egui::Id {
    egui::Id::unique("fp45d4-suggestions-dismissed")
}

fn active_profile_name<'a>(p: &'a NavBarProps<'_>) -> &'a str {
    p.profiles
        .iter()
        .find(|pr| pr.id == p.active_profile_id)
        .map(|pr| pr.name.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| p.account_name.filter(|s| !s.trim().is_empty()))
        .unwrap_or("")
}

pub fn nav_bar(ui: &mut Ui, p: &NavBarProps<'_>, input: &mut String, acts: &mut Vec<UiAction>) {
    let pal = ShellPalette::from_visuals(ui.visuals());
    let avail_w = ui.available_width();
    let wide = avail_w > design::RAIL_BREAKPOINT;
    let compact_header = avail_w <= design::HEADER_COMPACT_BREAKPOINT;
    let header_h = if compact_header {
        design::HEADER_COMPACT_HEIGHT
    } else {
        design::HEADER_HEIGHT
    };

    let header_resp = egui::Panel::top("nav-bar")
        .exact_size(header_h)
        .frame(egui::Frame::NONE.fill(pal.header_bg))
        .show(ui, |ui| {
            let full = ui.max_rect();
            let pad_x = if compact_header {
                9.0
            } else if !wide {
                10.0
            } else {
                16.0
            };
            let show_private_text = p.private_mode && wide;
            let private_chip_w = if p.private_mode {
                if show_private_text { 76.0 } else { 28.0 }
            } else {
                0.0
            };
            let right_w = design::ACCOUNT_AVATAR_SIZE
                + if private_chip_w > 0.0 {
                    private_chip_w + 8.0
                } else {
                    0.0
                };
            let brand_w = if full.width() >= 360.0 {
                let sz = if wide { 19.0 } else { 16.0 };
                let g = ui.painter().layout_no_wrap(
                    "yt-rs".to_owned(),
                    FontId::proportional(sz),
                    pal.brand_fg,
                );
                g.size().x + if wide { 10.0 } else { 4.0 }
            } else {
                0.0
            };
            let left_gap = if !wide { 3.0 } else { 8.0 };
            let left_w = 34.0 * 4.0
                + left_gap * 3.0
                + if brand_w > 0.0 {
                    brand_w + left_gap
                } else {
                    0.0
                };

            let (left_rect, right_rect, search_rect) = if compact_header {
                let row1_y = full.top() + (47.0 - 36.0) * 0.5;
                let lr = Rect::from_min_size(
                    pos2(full.left() + pad_x, row1_y),
                    vec2(
                        left_w.min((full.width() - right_w - pad_x * 2.0 - 8.0).max(0.0)),
                        36.0,
                    ),
                );
                let rr = Rect::from_min_size(
                    pos2(full.right() - pad_x - right_w, row1_y),
                    vec2(right_w, 36.0),
                );
                let sr = Rect::from_min_size(
                    pos2(full.left() + pad_x, full.top() + 52.0),
                    vec2(
                        (full.width() - pad_x * 2.0).max(160.0),
                        design::SEARCH_INPUT_HEIGHT,
                    ),
                );
                (lr, rr, sr)
            } else {
                let row_y = full.center().y - design::SEARCH_INPUT_HEIGHT * 0.5;
                let inner_left = full.left() + pad_x;
                let inner_right = full.right() - pad_x;
                let gap = if wide { 18.0 } else { 9.0 };
                let side_max = left_w.max(right_w);
                let centered_w =
                    (inner_right - inner_left - (side_max + gap) * 2.0).clamp(0.0, 680.0);
                let free_w =
                    (inner_right - inner_left - left_w - right_w - gap * 2.0).clamp(120.0, 680.0);
                let (search_x, search_w) = if centered_w >= 260.0 || centered_w >= free_w {
                    let w = centered_w.max(free_w.min(260.0));
                    (full.center().x - w * 0.5, w)
                } else {
                    let avail_mid = (inner_right - right_w - gap) - (inner_left + left_w + gap);
                    let w = avail_mid.clamp(120.0, 680.0);
                    let x = inner_left + left_w + gap + ((avail_mid - w) * 0.5).max(0.0);
                    (x, w)
                };
                let lr = Rect::from_min_size(pos2(inner_left, row_y), vec2(left_w, 38.0));
                let rr =
                    Rect::from_min_size(pos2(inner_right - right_w, row_y), vec2(right_w, 38.0));
                let sr = Rect::from_min_size(
                    pos2(search_x, row_y),
                    vec2(search_w, design::SEARCH_INPUT_HEIGHT),
                );
                (lr, rr, sr)
            };

            // Left cluster: toggle menu, brand, back, forward, refresh.
            let mut left_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(left_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            left_ui.spacing_mut().item_spacing.x = left_gap;
            let toggle_tip = if !wide {
                "Navigation is compact at this width"
            } else if p.expanded {
                "Collapse navigation"
            } else {
                "Expand navigation"
            };
            if header_icon_btn(
                &mut left_ui,
                Icon::Menu,
                "Toggle navigation",
                toggle_tip,
                true,
                pal,
            ) && wide
            {
                acts.push(UiAction::ToggleSidebar);
            }
            if brand_w > 0.0 {
                let sz = if wide { 19.0 } else { 16.0 };
                left_ui.label(
                    egui::RichText::new("yt-rs")
                        .strong()
                        .size(sz)
                        .color(pal.brand_fg),
                );
                left_ui.add_space(if wide { 6.0 } else { 2.0 });
            }
            if header_icon_btn(
                &mut left_ui,
                Icon::Back,
                "Back",
                "Back (Alt+Left)",
                p.can_back,
                pal,
            ) {
                acts.push(UiAction::Back);
            }
            if header_icon_btn(
                &mut left_ui,
                Icon::Next,
                "Forward",
                "Forward (Alt+Right)",
                p.can_forward,
                pal,
            ) {
                acts.push(UiAction::Forward);
            }
            if header_icon_btn(
                &mut left_ui,
                Icon::Refresh,
                tr!(phase6_refresh),
                tr!(phase6_refresh),
                p.can_refresh && !p.loading,
                pal,
            ) {
                acts.push(UiAction::RefreshBrowse);
            }

            // Center cluster: pill search field + submit + paste.
            let mut search_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(search_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            search_box(&mut search_ui, p, input, search_rect.width(), pal, acts);

            // Right cluster: optional Private badge + 36px circular account avatar.
            let mut right_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            right_ui.spacing_mut().item_spacing.x = 8.0;
            let avatar_rect = paint_account_avatar_button(&mut right_ui, p, pal);
            if p.private_mode {
                let chip_size = vec2(private_chip_w, 26.0);
                let (cr, _) = right_ui.allocate_exact_size(chip_size, Sense::hover());
                let cp = right_ui.painter();
                cp.rect_filled(cr, CornerRadius::same(6), pal.private_bg);
                cp.rect_stroke(
                    cr,
                    CornerRadius::same(6),
                    Stroke::new(1.0, pal.private_border),
                    StrokeKind::Inside,
                );
                if show_private_text {
                    Icon::Private.paint_at(
                        cp,
                        pos2(cr.left() + 13.0, cr.center().y),
                        pal.private_fg,
                    );
                    cp.text(
                        pos2(cr.left() + 26.0, cr.center().y),
                        Align2::LEFT_CENTER,
                        "Private",
                        FontId::proportional(11.5),
                        pal.private_fg,
                    );
                } else {
                    Icon::Private.paint_at(cp, cr.center(), pal.private_fg);
                }
            }
            account_popup(ui.ctx(), avatar_rect, p, acts);
        });
    let hr = header_resp.response.rect;
    ui.painter().line_segment(
        [
            pos2(hr.left(), hr.bottom() - 0.5),
            pos2(hr.right(), hr.bottom() - 0.5),
        ],
        Stroke::new(1.0, pal.border),
    );

    // Sidebar with smooth 220ms width animation (56px collapsed -> 190px expanded).
    let t = design::timed_bool(
        ui,
        egui::Id::unique("rail-open"),
        wide && p.expanded,
        design::SIDEBAR_ANIM_SECS,
    );
    let rail_w = design::SIDEBAR_COLLAPSED_W
        + (design::SIDEBAR_EXPANDED_W - design::SIDEBAR_COLLAPSED_W) * t;
    let pad_x = 6.0 + t;
    let item_w = (rail_w - pad_x * 2.0).max(38.0);
    let nav_resp = egui::Panel::left("navigation")
        .resizable(false)
        .exact_size(rail_w)
        .frame(
            egui::Frame::NONE
                .fill(pal.rail_bg)
                .inner_margin(Margin::symmetric(pad_x.round() as i8, 10)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("rail-scroll")
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for tab in BrowseTab::ALL {
                        let icon = match tab {
                            BrowseTab::Home => Icon::Home,
                            BrowseTab::Subscriptions => Icon::Subs,
                            BrowseTab::Music => Icon::Music,
                            BrowseTab::Gaming => Icon::Game,
                            BrowseTab::Live => Icon::Live,
                            BrowseTab::Podcasts => Icon::Mic,
                            BrowseTab::History => Icon::Clock,
                            BrowseTab::WatchLater => Icon::Later,
                        };
                        let label = if tab == BrowseTab::Subscriptions {
                            "Subscriptions"
                        } else {
                            tab.label()
                        };
                        if nav_item(ui, icon, label, item_w, t, p.active_tab == Some(tab), pal) {
                            acts.push(UiAction::SelectTab(tab));
                        }
                    }
                    ui.add_space(6.0);
                    let (div_r, _) = ui.allocate_exact_size(vec2(item_w, 1.0), Sense::hover());
                    ui.painter().line_segment(
                        [
                            pos2(div_r.left() + 3.0, div_r.center().y),
                            pos2(div_r.right() - 3.0, div_r.center().y),
                        ],
                        Stroke::new(1.0, pal.border),
                    );
                    ui.add_space(4.0);
                    if t > 0.05 {
                        let lh = 26.0 * t;
                        let (lr, _) = ui.allocate_exact_size(vec2(item_w, lh), Sense::hover());
                        let clip = lr.intersect(ui.clip_rect());
                        ui.painter().with_clip_rect(clip).text(
                            pos2(lr.left() + 10.0, lr.center().y),
                            Align2::LEFT_CENTER,
                            "On this device",
                            FontId::proportional(11.0),
                            pal.rail_label.gamma_multiply(t),
                        );
                    }
                    if nav_item(ui, Icon::List, "Queue", item_w, t, p.queue, pal) {
                        acts.push(UiAction::OpenQueue);
                    }
                    for section in LibrarySection::ALL {
                        let (icon, label) = match section {
                            LibrarySection::History => (Icon::Clock, "Local history"),
                            LibrarySection::Subscriptions => (Icon::Subs, "Local subscriptions"),
                            LibrarySection::Favorites => (Icon::Heart, "Favorites"),
                            LibrarySection::Playlists => (Icon::Folder, "Playlists"),
                            LibrarySection::WatchLater => (Icon::Later, "Local watch later"),
                            LibrarySection::Storage => (Icon::Drive, "Storage and privacy"),
                            LibrarySection::Desktop => (Icon::Settings, "Settings"),
                        };
                        if nav_item(
                            ui,
                            icon,
                            label,
                            item_w,
                            t,
                            p.active_library == Some(section),
                            pal,
                        ) {
                            acts.push(UiAction::OpenLibrary(section));
                        }
                    }
                });
        });
    let nr = nav_resp.response.rect;
    ui.painter().line_segment(
        [
            pos2(nr.right() - 0.5, nr.top()),
            pos2(nr.right() - 0.5, nr.bottom()),
        ],
        Stroke::new(1.0, pal.border),
    );
}

fn nav_item(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    width: f32,
    expand_t: f32,
    selected: bool,
    pal: ShellPalette,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, design::NAV_ITEM_HEIGHT), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    if ui.is_rect_visible(r) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("nav-hover"),
            resp.hovered() || resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        let active_t = design::timed_bool(
            ui,
            resp.id.with("nav-active"),
            selected,
            design::SHELL_HOVER_SECS,
        );
        let p = ui.painter();
        if selected {
            p.rect_filled(r, CornerRadius::same(7), pal.nav_active);
        } else if hover_t > 0.0 {
            p.rect_filled(
                r,
                CornerRadius::same(7),
                pal.nav_hover.gamma_multiply(hover_t),
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                r,
                CornerRadius::same(7),
                Stroke::new(1.5, pal.focus_ring),
                StrokeKind::Inside,
            );
        }
        if active_t > 0.0 {
            let strip_h = 20.0 + 2.0 * expand_t;
            let strip = Rect::from_min_size(
                pos2(r.left(), r.center().y - strip_h * 0.5),
                vec2(design::NAV_ACCENT_STRIP_W, strip_h),
            );
            p.rect_filled(
                strip,
                CornerRadius {
                    nw: 0,
                    ne: 3,
                    sw: 0,
                    se: 3,
                },
                design::SEEKBAR_COLOR.gamma_multiply(active_t),
            );
        }
        let fg = if selected {
            pal.nav_active_fg
        } else {
            pal.nav_fg
        };
        let icon_center = pos2(
            r.left() + 22.0,
            r.center().y + f32::from(resp.is_pointer_button_down_on()),
        );
        icon.paint_at(p, icon_center, fg);
        if expand_t > 0.05 {
            let label_clip = Rect::from_min_max(
                pos2(r.left() + 42.0, r.top()),
                pos2(r.right() - 8.0, r.bottom()),
            );
            if label_clip.width() > 2.0 {
                let text_col = fg.gamma_multiply(expand_t);
                p.with_clip_rect(label_clip).text(
                    label_clip.left_center(),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.0),
                    text_col,
                );
            }
        }
    }
    resp.on_hover_text(label).clicked()
}

fn paint_account_avatar_button(ui: &mut Ui, p: &NavBarProps<'_>, pal: ShellPalette) -> Rect {
    let size = design::ACCOUNT_AVATAR_SIZE;
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let tip = if p.private_mode {
        "Private session · account and profile"
    } else {
        "Account and profile"
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Account and profile"));
    let open = ui
        .ctx()
        .data(|d| d.get_temp::<f64>(account_popup_id()))
        .is_some();
    if ui.is_rect_visible(r) {
        let ring_t = design::timed_bool(
            ui,
            resp.id.with("avatar-ring"),
            open || resp.hovered() || resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        let painter = ui.painter();
        let radius = size * 0.5;
        if ring_t > 0.0 {
            painter.circle_stroke(
                r.center(),
                radius + 1.5,
                Stroke::new(3.0, pal.avatar_ring.gamma_multiply(ring_t)),
            );
        }
        if p.private_mode {
            painter.circle_filled(r.center(), radius, pal.private_bg);
            Icon::Private.paint_at(painter, r.center(), pal.private_fg);
        } else {
            let name = active_profile_name(p);
            if name.is_empty() {
                painter.circle_filled(r.center(), radius, Color32::from_rgb(0x48, 0x67, 0x77));
                Icon::User.paint_at(painter, r.center(), Color32::from_rgb(0xE3, 0xF3, 0xF8));
            } else {
                design::paint_initials_avatar(ui, r, name);
            }
        }
        painter.circle_stroke(
            r.center(),
            radius,
            Stroke::new(
                1.0,
                if resp.has_focus() {
                    pal.focus_ring
                } else if p.private_mode {
                    pal.private_border
                } else {
                    pal.avatar_border
                },
            ),
        );
    }
    if resp.on_hover_text(tip).clicked() {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        ctx.data_mut(|d| {
            if open {
                d.remove::<f64>(account_popup_id());
            } else {
                d.insert_temp(account_popup_id(), now);
                d.insert_temp(suggestions_dismissed_id(), true);
            }
        });
    }
    r
}

fn account_popup(ctx: &egui::Context, anchor: Rect, p: &NavBarProps<'_>, acts: &mut Vec<UiAction>) {
    let Some(opened_at) = ctx.data(|d| d.get_temp::<f64>(account_popup_id())) else {
        return;
    };
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        ctx.data_mut(|d| d.remove::<f64>(account_popup_id()));
        return;
    }
    let enter_t = popup_enter_progress(ctx, opened_at);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let popup_w = 288.0_f32.min((screen.width() - 20.0).max(190.0));
    let raw_x = anchor.right() - popup_w;
    let raw_y = anchor.bottom() + 9.0;
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - popup_w - 8.0).max(min_x);
    let pos_x = raw_x.clamp(min_x, max_x);
    let pos_y = raw_y.max(screen.top() + 8.0) + (1.0 - enter_t) * 5.0;
    let max_h = (screen.bottom() - pos_y - 12.0).max(140.0);

    let mut close_now = false;
    let mut popup_rect = Rect::NOTHING;
    egui::Area::new(egui::Id::unique("fp45d4-account-popup-area"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos2(pos_x, pos_y))
        .show(ctx, |ui| {
            ui.set_width(popup_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(fade(design::shell_popup_bg()))
                .stroke(Stroke::new(1.0, fade(POPUP_BORDER)))
                .corner_radius(CornerRadius::same(design::SHELL_POPUP_RADIUS as u8))
                .shadow(Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(150)),
                })
                .inner_margin(Margin::same(7))
                .show(ui, |ui| {
                    let inner_w = popup_w - 14.0;
                    ui.set_width(inner_w);
                    egui::ScrollArea::vertical()
                        .id_salt("fp45d4-account-popup-scroll")
                        .max_height(max_h)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            account_section_label(ui, "Google account");
                            let (sum_r, _) =
                                ui.allocate_exact_size(vec2(inner_w, 34.0), Sense::hover());
                            let sp = ui.painter();
                            let title = if p.signed_in {
                                p.account_name.unwrap_or("Signed in")
                            } else {
                                "Signed out"
                            };
                            let desc = if p.signed_in {
                                "Connected to Google account"
                            } else {
                                "Sign in to access Google account features"
                            };
                            sp.text(
                                pos2(sum_r.left() + 10.0, sum_r.top() + 8.0),
                                Align2::LEFT_CENTER,
                                title,
                                FontId::proportional(13.0),
                                POPUP_TEXT,
                            );
                            sp.text(
                                pos2(sum_r.left() + 10.0, sum_r.top() + 24.0),
                                Align2::LEFT_CENTER,
                                desc,
                                FontId::proportional(11.0),
                                POPUP_SUBTEXT,
                            );
                            if p.signed_in {
                                if account_row(
                                    ui,
                                    inner_w,
                                    Some(Icon::User),
                                    None,
                                    "Sign out",
                                    true,
                                    false,
                                    None,
                                    None,
                                ) {
                                    acts.push(UiAction::SignOut);
                                    close_now = true;
                                }
                            } else {
                                let label = if p.signing_in {
                                    "Signing in…"
                                } else {
                                    "Sign in"
                                };
                                if account_row(
                                    ui,
                                    inner_w,
                                    Some(Icon::User),
                                    None,
                                    label,
                                    !p.signing_in,
                                    false,
                                    None,
                                    None,
                                ) {
                                    acts.push(UiAction::SignIn);
                                    close_now = true;
                                }
                            }
                            popup_divider(ui, inner_w);
                            account_section_label(ui, "Local profile");
                            for profile in p.profiles {
                                let active = profile.id == p.active_profile_id;
                                if account_row(
                                    ui,
                                    inner_w,
                                    None,
                                    Some(profile.name.as_str()),
                                    &profile.name,
                                    true,
                                    active,
                                    None,
                                    None,
                                ) {
                                    acts.push(UiAction::SwitchProfile(profile.id));
                                    close_now = true;
                                }
                            }
                            if account_row(
                                ui,
                                inner_w,
                                Some(Icon::Drive),
                                None,
                                "Manage profiles and data",
                                true,
                                false,
                                None,
                                None,
                            ) {
                                acts.push(UiAction::OpenLibrary(LibrarySection::Storage));
                                close_now = true;
                            }
                            if account_row(
                                ui,
                                inner_w,
                                Some(Icon::Private),
                                None,
                                "Private session",
                                true,
                                p.private_mode,
                                Some(p.private_mode),
                                None,
                            ) {
                                acts.push(UiAction::TogglePrivateSession);
                            }
                            popup_divider(ui, inner_w);
                            if account_row(
                                ui,
                                inner_w,
                                Some(Icon::Pin),
                                None,
                                "Always on top",
                                true,
                                p.always_on_top,
                                Some(p.always_on_top),
                                None,
                            ) {
                                acts.push(UiAction::ToggleAlwaysOnTop);
                            }
                            if account_row(
                                ui,
                                inner_w,
                                Some(Icon::Chip),
                                None,
                                "Hardware decoding",
                                !p.safe_mode,
                                p.hwdec_on,
                                Some(p.hwdec_on),
                                Some("Disabled in safe mode"),
                            ) {
                                acts.push(UiAction::ToggleHwdec);
                            }
                            if account_row(
                                ui,
                                inner_w,
                                Some(Icon::Settings),
                                None,
                                "Settings",
                                true,
                                false,
                                None,
                                None,
                            ) {
                                acts.push(UiAction::OpenLibrary(LibrarySection::Desktop));
                                close_now = true;
                            }
                        });
                });
            popup_rect = frame.response.rect;
        });

    let outside = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .press_origin()
                .is_some_and(|pt| !popup_rect.contains(pt) && !anchor.contains(pt))
    });
    if close_now || outside {
        ctx.data_mut(|d| d.remove::<f64>(account_popup_id()));
    }
}

fn account_section_label(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    ui.painter().text(
        pos2(r.left() + 10.0, r.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(11.0),
        POPUP_MUTED,
    );
}

fn popup_divider(ui: &mut Ui, width: f32) {
    ui.add_space(3.0);
    let (r, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(r.left() + 3.0, r.center().y),
            pos2(r.right() - 3.0, r.center().y),
        ],
        Stroke::new(1.0, popup_divider_color()),
    );
    ui.add_space(3.0);
}

#[allow(clippy::too_many_arguments)]
fn account_row(
    ui: &mut Ui,
    width: f32,
    icon: Option<Icon>,
    avatar_name: Option<&str>,
    label: &str,
    enabled: bool,
    active: bool,
    switch_on: Option<bool>,
    disabled_tip: Option<&str>,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(
        vec2(width, 36.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, label));
    if ui.is_rect_visible(r) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("acct-hover"),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let painter = ui.painter();
        if active && switch_on.is_none() {
            painter.rect_filled(r, CornerRadius::same(7), Color32::from_white_alpha(12));
        }
        if hover_t > 0.0 {
            painter.rect_filled(
                r,
                CornerRadius::same(7),
                popup_row_hover().gamma_multiply(hover_t),
            );
        }
        let fg = if enabled {
            POPUP_TEXT
        } else {
            POPUP_TEXT.gamma_multiply(0.45)
        };
        let mut text_x = r.left() + 10.0;
        if let Some(av_name) = avatar_name {
            let av_rect =
                Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(25.0, 25.0));
            design::paint_initials_avatar(ui, av_rect, av_name);
            text_x = r.left() + 44.0;
        } else if let Some(ic) = icon {
            ic.paint_at(
                painter,
                pos2(r.left() + 19.0, r.center().y),
                if enabled {
                    POPUP_ICON
                } else {
                    POPUP_ICON.gamma_multiply(0.45)
                },
            );
            text_x = r.left() + 36.0;
        }
        let right_reserve = if switch_on.is_some() {
            46.0
        } else if active {
            28.0
        } else {
            10.0
        };
        let text_clip = Rect::from_min_max(
            pos2(text_x, r.top()),
            pos2(r.right() - right_reserve, r.bottom()),
        );
        painter.with_clip_rect(text_clip).text(
            text_clip.left_center(),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            fg,
        );
        if let Some(on) = switch_on {
            let st = design::timed_bool(ui, resp.id.with("acct-sw"), on, design::SHELL_HOVER_SECS);
            let sw = Rect::from_center_size(pos2(r.right() - 24.5, r.center().y), vec2(29.0, 17.0));
            painter.rect_filled(
                sw,
                CornerRadius::same(9),
                lerp_color(SWITCH_OFF_BG, SWITCH_ON_BG, st),
            );
            painter.rect_stroke(
                sw,
                CornerRadius::same(9),
                Stroke::new(1.0, lerp_color(SWITCH_OFF_BORDER, SWITCH_ON_BORDER, st)),
                StrokeKind::Inside,
            );
            let knob_x = sw.left() + 8.0 + 13.0 * st;
            painter.circle_filled(
                pos2(knob_x, sw.center().y),
                5.5,
                lerp_color(SWITCH_OFF_KNOB, Color32::WHITE, st),
            );
        } else if active {
            Icon::Check.paint_at(painter, pos2(r.right() - 18.0, r.center().y), POPUP_CHECK);
        }
    }
    let clicked = enabled && resp.clicked();
    if !enabled && let Some(tip) = disabled_tip {
        resp.on_hover_text(tip);
    }
    clicked
}

fn search_box(
    ui: &mut Ui,
    p: &NavBarProps<'_>,
    input: &mut String,
    width: f32,
    pal: ShellPalette,
    acts: &mut Vec<UiAction>,
) {
    let gap = 6.0;
    let submit_w = 39.0;
    let paste_w = 38.0;
    let field_w = (width - submit_w - paste_w - gap * 2.0).max(90.0);
    let field_h = design::SEARCH_INPUT_HEIGHT;
    let pill_r = CornerRadius::same(design::SEARCH_INPUT_RADIUS as u8);

    ui.spacing_mut().item_spacing.x = gap;
    let (field_rect, _) = ui.allocate_exact_size(vec2(field_w, field_h), Sense::hover());

    let focus_id = egui::Id::unique("fp45d4-search-pill-focus");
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
    let fp = ui.painter();
    fp.rect_filled(
        field_rect,
        pill_r,
        lerp_color(pal.search_bg, pal.search_focus_bg, focus_t),
    );
    fp.rect_stroke(
        field_rect,
        pill_r,
        Stroke::new(
            1.0,
            lerp_color(pal.search_border, pal.search_focus_border, focus_t),
        ),
        StrokeKind::Inside,
    );

    let clear_size = 30.0;
    let edit_left = field_rect.left() + 15.0;
    let edit_right = field_rect.right() - clear_size - 6.0;
    let edit_rect = Rect::from_min_max(
        pos2(edit_left, field_rect.center().y - 10.0),
        pos2(
            edit_right.max(edit_left + 32.0),
            field_rect.center().y + 10.0,
        ),
    );
    let mut edit_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(edit_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    edit_ui.visuals_mut().override_text_color = Some(pal.text_fg);
    edit_ui.visuals_mut().widgets.inactive.fg_stroke = Stroke::new(1.0, pal.hint_fg);
    let edit = edit_ui.add(
        egui::TextEdit::singleline(input)
            .frame(egui::Frame::NONE)
            .margin(Margin::ZERO)
            .desired_width(edit_rect.width())
            .hint_text("Search or paste a link")
            .id_salt("main-search"),
    );
    if p.focus_search {
        edit.request_focus();
        ui.ctx().data_mut(|d| {
            d.insert_temp(suggestions_dismissed_id(), false);
            d.remove::<f64>(account_popup_id());
        });
    }

    // Clear button nested inside the right end of the pill.
    let clear_rect = Rect::from_center_size(
        pos2(
            field_rect.right() - clear_size * 0.5 - 4.0,
            field_rect.center().y,
        ),
        vec2(clear_size, clear_size),
    );
    let clear_enabled = !input.is_empty();
    let clear_resp = ui.interact(
        clear_rect,
        edit.id.with("clear-btn"),
        if clear_enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    clear_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, clear_enabled, "Clear search")
    });
    let clear_hover = design::timed_bool(
        ui,
        clear_resp.id.with("hover"),
        clear_enabled && (clear_resp.hovered() || clear_resp.has_focus()),
        design::SHELL_HOVER_SECS,
    );
    if clear_hover > 0.0 {
        ui.painter().circle_filled(
            clear_rect.center(),
            clear_size * 0.5 - 1.0,
            pal.icon_hover.gamma_multiply(clear_hover),
        );
    }
    Icon::Close.paint_at(
        ui.painter(),
        clear_rect.center(),
        if clear_enabled {
            pal.icon_fg
        } else {
            pal.icon_disabled_fg
        },
    );
    let clear_clicked = clear_resp.on_hover_text("Clear search").clicked() && clear_enabled;

    let submit_clicked = action_box_btn(ui, Icon::Search, "Search", vec2(submit_w, field_h), pal);
    let paste_clicked = action_box_btn(
        ui,
        Icon::Paste,
        "Paste and open link",
        vec2(paste_w, field_h),
        pal,
    );
    if paste_clicked {
        acts.push(UiAction::PasteAndOpenLink);
    }

    // Suggestion state & keyboard handling (no nested ui.input / ui.data_mut).
    let choice_id = edit.id.with("choice");
    let open_at_id = edit.id.with("sug-opened-at");
    let rect_id = edit.id.with("sug-rect");
    let mut pick = ui.ctx().data(|d| d.get_temp::<usize>(choice_id));
    let mut dismissed = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(suggestions_dismissed_id()))
        .unwrap_or(false);
    let prev_rect = ui.ctx().data(|d| d.get_temp::<Rect>(rect_id));
    let (key_down, key_up, key_enter, key_esc, ptr_in_prev) = ui.input(|i| {
        let down = i.key_pressed(Key::ArrowDown);
        let up = i.key_pressed(Key::ArrowUp);
        let enter = i.key_pressed(Key::Enter);
        let esc = i.key_pressed(Key::Escape);
        let inside = prev_rect.is_some_and(|r| {
            (i.pointer.primary_down() || i.pointer.primary_released())
                && i.pointer.interact_pos().is_some_and(|pt| r.contains(pt))
        });
        (down, up, enter, esc, inside)
    });

    if edit.changed() {
        pick = None;
        dismissed = false;
        acts.push(UiAction::EditSearch);
    }
    if edit.gained_focus() {
        dismissed = false;
        ui.ctx().data_mut(|d| d.remove::<f64>(account_popup_id()));
    }
    if clear_clicked {
        input.clear();
        pick = None;
        dismissed = false;
        edit.request_focus();
        acts.push(UiAction::EditSearch);
    }
    if key_esc && (edit.has_focus() || edit.lost_focus()) {
        dismissed = true;
        pick = None;
    }

    let recent = input.is_empty() && !p.private_mode;
    let choices: Vec<&str> = if recent {
        p.recent.iter().take(6).map(|s| s.query.as_str()).collect()
    } else if !edit.changed() {
        p.suggestions.iter().take(8).map(String::as_str).collect()
    } else {
        Vec::new()
    };
    pick = pick.filter(|&i| i < choices.len());

    let enter = edit.lost_focus() && key_enter;
    let mut submit = None;
    let show_popup =
        !dismissed && !choices.is_empty() && (edit.has_focus() || edit.lost_focus() || ptr_in_prev);

    if show_popup {
        if key_down {
            pick = Some(pick.map_or(0, |v| (v + 1) % choices.len()));
        }
        if key_up {
            pick = Some((pick.unwrap_or(0) + choices.len() - 1) % choices.len());
        }
        let now = ui.input(|i| i.time);
        let opened_at = ui
            .ctx()
            .data_mut(|d| *d.get_temp_mut_or_insert_with(open_at_id, || now));
        let enter_t = popup_enter_progress(ui.ctx(), opened_at);
        let fade = |c: Color32| {
            if enter_t >= 1.0 {
                c
            } else {
                c.gamma_multiply(enter_t)
            }
        };
        let screen = ui.ctx().content_rect();
        let max_pop_w = (screen.width() - 16.0).max(160.0);
        let min_pop_w = 220.0_f32.min(max_pop_w);
        let pop_w = field_rect.width().clamp(min_pop_w, max_pop_w);
        let min_x = screen.left() + 8.0;
        let max_x = (screen.right() - pop_w - 8.0).max(min_x);
        let pop_x = field_rect.left().clamp(min_x, max_x);
        let pop_y = field_rect.bottom() + 7.0 + (1.0 - enter_t) * 5.0;
        let max_h = 340.0_f32.min((screen.bottom() - pop_y - 12.0).max(120.0));
        let mut drawn_rect = Rect::NOTHING;

        egui::Area::new(egui::Id::unique("fp45d4-suggestions-area"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos2(pop_x, pop_y))
            .show(ui.ctx(), |ui| {
                ui.set_width(pop_w);
                if enter_t < 1.0 {
                    ui.multiply_opacity(enter_t);
                }
                let frame = egui::Frame::NONE
                    .fill(fade(design::shell_popup_bg()))
                    .stroke(Stroke::new(1.0, fade(POPUP_BORDER)))
                    .corner_radius(CornerRadius::same(design::SHELL_POPUP_RADIUS as u8))
                    .shadow(Shadow {
                        offset: [0, 12],
                        blur: 32,
                        spread: 0,
                        color: fade(Color32::from_black_alpha(150)),
                    })
                    .inner_margin(Margin::same(7))
                    .show(ui, |ui| {
                        let inner_w = pop_w - 14.0;
                        ui.set_width(inner_w);
                        egui::ScrollArea::vertical()
                            .id_salt("fp45d4-suggestions-scroll")
                            .max_height(max_h)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                if recent {
                                    account_section_label(ui, "Recent searches");
                                }
                                let row_icon = if recent { Icon::Clock } else { Icon::Search };
                                for (i, &choice) in choices.iter().enumerate() {
                                    let (rr, rresp) =
                                        ui.allocate_exact_size(vec2(inner_w, 36.0), Sense::click());
                                    rresp.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::Role::Button,
                                            true,
                                            pick == Some(i),
                                            choice,
                                        )
                                    });
                                    let sel = pick == Some(i);
                                    let hover_t = design::timed_bool(
                                        ui,
                                        rresp.id.with("sug-hover"),
                                        rresp.hovered(),
                                        design::SHELL_HOVER_SECS,
                                    );
                                    let p_sug = ui.painter();
                                    if sel {
                                        p_sug.rect_filled(
                                            rr,
                                            CornerRadius::same(6),
                                            POPUP_ROW_SELECTED,
                                        );
                                    } else if hover_t > 0.0 {
                                        p_sug.rect_filled(
                                            rr,
                                            CornerRadius::same(6),
                                            POPUP_ROW_SELECTED.gamma_multiply(hover_t),
                                        );
                                    }
                                    row_icon.paint_at(
                                        p_sug,
                                        pos2(rr.left() + 18.0, rr.center().y),
                                        if sel { Color32::WHITE } else { POPUP_ICON },
                                    );
                                    let t_clip = Rect::from_min_max(
                                        pos2(rr.left() + 36.0, rr.top()),
                                        pos2(rr.right() - 10.0, rr.bottom()),
                                    );
                                    p_sug.with_clip_rect(t_clip).text(
                                        t_clip.left_center(),
                                        Align2::LEFT_CENTER,
                                        choice,
                                        FontId::proportional(13.0),
                                        if sel { Color32::WHITE } else { POPUP_TEXT },
                                    );
                                    if rresp.clicked() {
                                        submit = Some(choice.to_owned());
                                    }
                                }
                            });
                    });
                drawn_rect = frame.response.rect;
            });
        ui.ctx().data_mut(|d| d.insert_temp(rect_id, drawn_rect));
    } else {
        ui.ctx().data_mut(|d| {
            d.remove::<f64>(open_at_id);
            d.remove::<Rect>(rect_id);
        });
    }

    if submit_clicked || enter {
        submit = Some(
            pick.filter(|_| enter)
                .map_or(input.trim(), |i| choices[i])
                .to_owned(),
        );
    }
    if let Some(value) = submit.filter(|s| !s.trim().is_empty()) {
        input.clone_from(&value);
        acts.push(UiAction::SubmitSearch(value));
        edit.surrender_focus();
        pick = None;
        dismissed = true;
    }

    let focused = edit.has_focus();
    ui.ctx().data_mut(|d| {
        d.insert_temp(focus_id, focused);
        d.insert_temp(suggestions_dismissed_id(), dismissed);
        if let Some(i) = pick.filter(|_| show_popup) {
            d.insert_temp(choice_id, i);
        } else {
            d.remove::<usize>(choice_id);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, Pos2, RawInput};

    fn sample_profiles() -> Vec<ProfileSummary> {
        vec![
            ProfileSummary {
                id: 1,
                name: "Default".into(),
                created_at: 0,
            },
            ProfileSummary {
                id: 2,
                name: "Work".into(),
                created_at: 1,
            },
        ]
    }

    fn sample_props<'a>(
        profiles: &'a [ProfileSummary],
        recent: &'a [SearchHistoryItem],
        suggestions: &'a [String],
    ) -> NavBarProps<'a> {
        NavBarProps {
            recent,
            queue: false,
            expanded: true,
            can_back: true,
            can_forward: false,
            active_tab: Some(BrowseTab::Home),
            active_library: None,
            active_profile_id: 1,
            profiles,
            private_mode: false,
            safe_mode: false,
            hwdec_on: true,
            signed_in: false,
            signing_in: false,
            account_name: None,
            suggestions,
            focus_search: false,
            always_on_top: false,
            can_refresh: true,
            loading: false,
        }
    }

    fn shape_has_rect(
        shapes: &[egui::epaint::ClippedShape],
        pred: impl Fn(&egui::epaint::RectShape) -> bool,
    ) -> bool {
        fn visit(shape: &egui::Shape, pred: &impl Fn(&egui::epaint::RectShape) -> bool) -> bool {
            match shape {
                egui::Shape::Rect(r) => pred(r),
                egui::Shape::Vec(vs) => vs.iter().any(|s| visit(s, pred)),
                _ => false,
            }
        }
        shapes.iter().any(|cs| visit(&cs.shape, &pred))
    }

    fn center_for_label(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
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

    #[test]
    fn fp45d4_tokens_and_pill_radius_match_spec() {
        assert_eq!(design::HEADER_HEIGHT, 60.0);
        assert_eq!(design::SIDEBAR_EXPANDED_W, 190.0);
        assert_eq!(design::SIDEBAR_COLLAPSED_W, 56.0);
        assert_eq!(design::SIDEBAR_ANIM_SECS, 0.22);
        assert_eq!(design::NAV_ITEM_HEIGHT, 38.0);
        assert_eq!(design::SEARCH_INPUT_HEIGHT, 38.0);
        assert_eq!(design::SEARCH_INPUT_RADIUS, 19.0);
        assert_eq!(design::ACCOUNT_AVATAR_SIZE, 36.0);
        assert_eq!(design::SHELL_POPUP_RADIUS, 12.0);
        assert_eq!(design::SHELL_POPUP_ANIM_SECS, 0.15);
        assert_eq!(design::SHELL_HOVER_SECS, 0.14);
        assert_eq!(design::NAV_ACCENT_STRIP_W, 3.0);
        assert_eq!(design::SEEKBAR_COLOR, Color32::from_rgb(0xFF, 0x00, 0x33));
        assert_eq!(
            design::shell_popup_bg(),
            Color32::from_rgba_unmultiplied(8, 8, 8, 240)
        );
    }

    #[test]
    fn fp45d4_pill_search_sidebar_accent_and_auto_collapse() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let profiles = sample_profiles();
        let props = sample_props(&profiles, &[], &[]);
        let mut input = String::new();
        let mut acts = Vec::new();

        // Wide window: expanded 190px sidebar, 38px pill with 19px radius, 3px #FF0033 strip.
        let mut wide_out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0))),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        wide_out.textures_delta.clear();
        assert!(shape_has_rect(&wide_out.shapes, |r| {
            (r.rect.height() - 38.0).abs() < 0.5 && r.corner_radius == CornerRadius::same(19)
        }));
        assert!(shape_has_rect(&wide_out.shapes, |r| {
            (r.rect.width() - 3.0).abs() < 0.5 && r.fill == design::SEEKBAR_COLOR
        }));
        let home_wide = center_for_label(&wide_out, "Home").expect("Home missing");
        assert!(home_wide.x < 190.0);

        // Narrow window: auto-collapses to 56px without mutating `props.expanded`.
        let mut narrow_out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        narrow_out.textures_delta.clear();
        let home_narrow = center_for_label(&narrow_out, "Home").expect("Home missing narrow");
        assert!(
            home_narrow.x < 56.0,
            "expected collapsed rail < 56px, got {}",
            home_narrow.x
        );
        assert!(props.expanded);
    }

    #[test]
    fn fp45d4_account_avatar_opens_near_black_popup_with_all_options() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let profiles = sample_profiles();
        let props = sample_props(&profiles, &[], &[]);
        let mut input = String::new();
        let mut acts = Vec::new();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0));

        let mut init = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        init.textures_delta.clear();
        let av = center_for_label(&init, "Account and profile").expect("avatar missing");
        for ev in [
            vec![
                Event::PointerMoved(av),
                Event::PointerButton {
                    pos: av,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![Event::PointerButton {
                pos: av,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        ] {
            let mut o = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events: ev,
                    ..Default::default()
                },
                |ui| nav_bar(ui, &props, &mut input, &mut acts),
            );
            o.textures_delta.clear();
        }
        let mut pop_out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        pop_out.textures_delta.clear();
        assert!(shape_has_rect(&pop_out.shapes, |r| {
            r.fill == design::shell_popup_bg() && r.corner_radius == CornerRadius::same(12)
        }));
        for label in [
            "Sign in",
            "Default",
            "Work",
            "Manage profiles and data",
            "Private session",
            "Always on top",
            "Hardware decoding",
            "Settings",
        ] {
            assert!(
                center_for_label(&pop_out, label).is_some(),
                "missing account popup item: {label}"
            );
        }

        // Escape closes the account popup.
        let mut after_esc = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events: vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        after_esc.textures_delta.clear();
        assert!(center_for_label(&after_esc, "Manage profiles and data").is_none());
    }

    #[test]
    fn fp45d4_recent_searches_shown_when_empty_and_suppressed_in_private_mode() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let profiles = sample_profiles();
        let recent = vec![SearchHistoryItem {
            query: "rust desktop".into(),
            searched_at: 0,
        }];
        let mut props = sample_props(&profiles, &recent, &[]);
        props.focus_search = true;
        let mut input = String::new();
        let mut acts = Vec::new();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0));

        let mut o1 = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        o1.textures_delta.clear();
        props.focus_search = false;
        let mut o2 = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        o2.textures_delta.clear();
        assert!(
            center_for_label(&o2, "rust desktop").is_some(),
            "recent search missing when empty & focused"
        );

        // Private mode suppresses recent searches immediately.
        props.private_mode = true;
        let mut o3 = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        o3.textures_delta.clear();
        assert!(
            center_for_label(&o3, "rust desktop").is_none(),
            "recent search must be suppressed in private mode"
        );
    }
}
