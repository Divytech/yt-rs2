//! Adaptive navigation sidebar shared by the browse panel and watch-page overlay drawer.
//! Follows the supplied visual reference strictly: no fixture data, no backend changes,
//! and no new animation timings.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    pos2, vec2,
};

use super::design;
use super::helpers::{LibrarySection, UiAction};
use super::shell::NavBarProps;
use crate::backend::BrowseTab;

const ROW_GAP: f32 = 2.0;
const GROUP_HEADER_H: f32 = 32.0;
const GROUP_PAD_X: f32 = 10.0;
const GROUP_RADIUS: u8 = 7;
const ITEM_PAD_X: f32 = 11.0;
const ITEM_ICON_LABEL_GAP: f32 = 12.0;
const ITEM_FONT_SIZE: f32 = 14.0;
const FOOTER_FONT_SIZE: f32 = 13.5;
const GROUP_FONT_SIZE: f32 = 12.0;
const BADGE_FONT_SIZE: f32 = 10.0;
const CHEVRON_SIZE: f32 = 15.0;
const DISABLED_ALPHA: f32 = 0.56;

#[derive(Clone, Copy)]
pub(super) struct SidebarPalette {
    pub bg: Color32,
    pub border: Color32,
    pub nav_hover: Color32,
    pub nav_active: Color32,
    pub nav_fg: Color32,
    pub nav_active_fg: Color32,
    pub label_fg: Color32,
    pub focus_ring: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SidebarGroupState {
    guest_device: bool,
    guest_explore: bool,
    account_device: bool,
    account_explore: bool,
}

impl Default for SidebarGroupState {
    fn default() -> Self {
        Self {
            guest_device: true,
            guest_explore: false,
            account_device: false,
            account_explore: false,
        }
    }
}

impl SidebarGroupState {
    fn is_open(self, signed_in: bool, group: SidebarGroup) -> bool {
        match (signed_in, group) {
            (false, SidebarGroup::Device) => self.guest_device,
            (false, SidebarGroup::Explore) => self.guest_explore,
            (true, SidebarGroup::Device) => self.account_device,
            (true, SidebarGroup::Explore) => self.account_explore,
        }
    }

    fn set_open(&mut self, signed_in: bool, group: SidebarGroup, open: bool) {
        match (signed_in, group) {
            (false, SidebarGroup::Device) => self.guest_device = open,
            (false, SidebarGroup::Explore) => self.guest_explore = open,
            (true, SidebarGroup::Device) => self.account_device = open,
            (true, SidebarGroup::Explore) => self.account_explore = open,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidebarGroup {
    Device,
    Explore,
}

pub(super) fn sidebar_groups_state_id() -> egui::Id {
    egui::Id::unique("yt-rs-sidebar-groups")
}

/// 20 logical px outline icons scaled from the reference 24x24 viewBox.
/// Uses the neutral outline Shorts icon (never the colored shelf SVG).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidebarIcon {
    Home,
    Shorts,
    History,
    Subscriptions,
    Playlists,
    WatchLater,
    Liked,
    Downloads,
    Favorites,
    Queue,
    Music,
    Gaming,
    Live,
    Podcasts,
    Storage,
    Settings,
    Device,
    Explore,
}

pub(super) fn paint_liked_icon(p: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    SidebarIcon::Liked.paint(p, center, size, color);
}

impl SidebarIcon {
    fn paint(self, p: &egui::Painter, center: Pos2, size: f32, color: Color32) {
        let s = size / 24.0;
        let stroke = Stroke::new((1.7 * s).max(1.2), color);
        let pt = |x: f32, y: f32| center + vec2((x - 12.0) * s, (y - 12.0) * s);
        let line = |pts: &[(f32, f32)]| {
            let v: Vec<Pos2> = pts.iter().map(|&(x, y)| pt(x, y)).collect();
            p.add(Shape::line(v, stroke));
        };
        let rrect = |x0: f32, y0: f32, x1: f32, y1: f32, rx: f32| {
            p.rect_stroke(
                Rect::from_min_max(pt(x0, y0), pt(x1, y1)),
                CornerRadius::same((rx * s).round().clamp(0.0, 255.0) as u8),
                stroke,
                StrokeKind::Middle,
            );
        };
        let arc = |cx: f32, cy: f32, r: f32, a0_deg: f32, a1_deg: f32, segs: usize| {
            let pts: Vec<Pos2> = (0..=segs)
                .map(|i| {
                    let t = i as f32 / segs as f32;
                    let a = (a0_deg + (a1_deg - a0_deg) * t).to_radians();
                    pt(cx + a.cos() * r, cy + a.sin() * r)
                })
                .collect();
            p.add(Shape::line(pts, stroke));
        };

        match self {
            Self::Home => line(&[
                (3.0, 10.0),
                (12.0, 3.0),
                (21.0, 10.0),
                (21.0, 20.0),
                (14.0, 20.0),
                (14.0, 14.0),
                (10.0, 14.0),
                (10.0, 20.0),
                (3.0, 20.0),
                (3.0, 10.0),
            ]),
            // Neutral outline Shorts icon strictly from yt-rs-sidebar-adaptive-reference.html.
            Self::Shorts => {
                rrect(6.5, 2.5, 17.5, 21.5, 3.0);
                line(&[(10.0, 8.5), (15.0, 12.0), (10.0, 15.5), (10.0, 8.5)]);
            }
            Self::History => {
                p.circle_stroke(pt(12.0, 12.0), 9.0 * s, stroke);
                line(&[(12.0, 7.0), (12.0, 12.0), (15.0, 14.0)]);
            }
            Self::Subscriptions => {
                rrect(3.0, 7.0, 21.0, 21.0, 2.0);
                line(&[(7.0, 3.0), (17.0, 3.0)]);
                line(&[(10.0, 11.0), (15.0, 14.0), (10.0, 17.0), (10.0, 11.0)]);
            }
            Self::Playlists => line(&[
                (3.0, 6.0),
                (10.0, 6.0),
                (12.0, 8.0),
                (21.0, 8.0),
                (21.0, 20.0),
                (3.0, 20.0),
                (3.0, 6.0),
            ]),
            Self::WatchLater => line(&[
                (6.0, 3.0),
                (18.0, 3.0),
                (18.0, 21.0),
                (12.0, 17.0),
                (6.0, 21.0),
                (6.0, 3.0),
            ]),
            Self::Liked => {
                line(&[
                    (7.0, 10.0),
                    (7.0, 21.0),
                    (3.0, 21.0),
                    (3.0, 10.0),
                    (7.0, 10.0),
                ]);
                line(&[
                    (7.0, 19.0),
                    (18.0, 19.0),
                    (20.0, 17.3),
                    (21.0, 10.3),
                    (20.2, 8.6),
                    (19.0, 8.0),
                    (14.0, 8.0),
                    (15.0, 4.0),
                    (14.7, 2.8),
                    (13.0, 2.0),
                    (7.0, 10.0),
                ]);
            }
            Self::Downloads => {
                line(&[(12.0, 3.0), (12.0, 15.0)]);
                line(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]);
                line(&[(4.0, 16.0), (4.0, 21.0), (20.0, 21.0), (20.0, 16.0)]);
            }
            Self::Favorites => {
                arc(8.2, 8.6, 4.4, 145.0, 345.0, 10);
                arc(15.8, 8.6, 4.4, 195.0, 395.0, 10);
                line(&[(4.5, 11.2), (12.0, 20.6), (19.5, 11.2)]);
            }
            Self::Queue => {
                line(&[(3.0, 5.0), (19.0, 5.0)]);
                line(&[(3.0, 11.0), (15.0, 11.0)]);
                line(&[(3.0, 17.0), (11.0, 17.0)]);
                line(&[(16.0, 14.0), (22.0, 18.0), (16.0, 22.0), (16.0, 14.0)]);
            }
            Self::Music => {
                line(&[(9.0, 18.0), (9.0, 5.0), (19.0, 3.0), (19.0, 16.0)]);
                p.circle_stroke(pt(6.0, 18.0), 3.0 * s, stroke);
                p.circle_stroke(pt(16.0, 16.0), 3.0 * s, stroke);
            }
            Self::Gaming => {
                rrect(2.0, 7.0, 22.0, 18.0, 5.0);
                line(&[(5.5, 12.5), (10.5, 12.5)]);
                line(&[(8.0, 10.0), (8.0, 15.0)]);
                p.circle_filled(pt(16.0, 11.5), 1.1 * s, color);
                p.circle_filled(pt(18.5, 14.0), 1.1 * s, color);
            }
            Self::Live => {
                p.circle_stroke(pt(12.0, 12.0), 2.0 * s, stroke);
                arc(12.0, 12.0, 6.2, 135.0, 225.0, 8);
                arc(12.0, 12.0, 6.2, -45.0, 45.0, 8);
                arc(12.0, 12.0, 10.2, 135.0, 225.0, 10);
                arc(12.0, 12.0, 10.2, -45.0, 45.0, 10);
            }
            Self::Podcasts => {
                p.circle_stroke(pt(12.0, 9.0), 3.0 * s, stroke);
                line(&[
                    (9.0, 17.0),
                    (10.0, 14.0),
                    (14.0, 14.0),
                    (15.0, 17.0),
                    (14.0, 22.0),
                    (10.0, 22.0),
                    (9.0, 17.0),
                ]);
                arc(12.0, 9.0, 7.2, 135.0, 405.0, 14);
            }
            Self::Storage => {
                rrect(3.0, 4.0, 21.0, 20.0, 2.0);
                line(&[(3.0, 14.0), (21.0, 14.0)]);
                p.circle_filled(pt(15.5, 17.0), 1.0 * s, color);
                p.circle_filled(pt(18.0, 17.0), 1.0 * s, color);
            }
            Self::Settings => {
                p.circle_stroke(pt(12.0, 12.0), 7.0 * s, stroke);
                p.circle_stroke(pt(12.0, 12.0), 3.0 * s, stroke);
                for deg in (0..360).step_by(45) {
                    let a = (deg as f32).to_radians();
                    line(&[
                        (12.0 + a.cos() * 7.0, 12.0 + a.sin() * 7.0),
                        (12.0 + a.cos() * 10.0, 12.0 + a.sin() * 10.0),
                    ]);
                }
            }
            Self::Device => {
                rrect(3.0, 4.0, 21.0, 17.0, 2.0);
                line(&[(8.0, 21.0), (16.0, 21.0)]);
                line(&[(12.0, 17.0), (12.0, 21.0)]);
            }
            Self::Explore => {
                p.circle_stroke(pt(12.0, 12.0), 9.0 * s, stroke);
                line(&[
                    (15.5, 8.5),
                    (13.5, 13.5),
                    (8.5, 15.5),
                    (10.5, 10.5),
                    (15.5, 8.5),
                ]);
            }
        }
    }

    fn paint_chevron(p: &egui::Painter, center: Pos2, size: f32, expanded: bool, color: Color32) {
        let s = size / 24.0;
        let stroke = Stroke::new((1.8 * s).max(1.2), color);
        let flip = if expanded { -1.0 } else { 1.0 };
        let pt = |x: f32, y: f32| center + vec2((x - 12.0) * s, (y - 12.0) * s * flip);
        p.add(Shape::line(
            vec![pt(6.0, 9.0), pt(12.0, 15.0), pt(18.0, 9.0)],
            stroke,
        ));
    }
}

struct NavEntry {
    icon: SidebarIcon,
    label: &'static str,
    accessible_label: &'static str,
    badge: Option<&'static str>,
    selected: bool,
    action: Option<UiAction>,
    font_size: f32,
}

#[derive(Clone, Copy)]
pub(super) struct SidebarLayout {
    pub scroll_salt: &'static str,
    pub item_w: f32,
    pub total_h: f32,
    pub expand_t: f32,
    pub wide_browse: bool,
    pub pal: SidebarPalette,
}

/// Renders the adaptive sidebar (scrollable groups above a pinned footer).
/// Returns `true` when the user clicked an enabled destination (used to close the watch drawer).
pub(super) fn draw_sidebar_contents(
    ui: &mut Ui,
    p: &NavBarProps<'_>,
    layout: SidebarLayout,
    acts: &mut Vec<UiAction>,
) -> bool {
    let SidebarLayout {
        scroll_salt,
        item_w,
        total_h,
        expand_t,
        wide_browse,
        pal,
    } = layout;
    let ctx = ui.ctx().clone();
    let mut state = ctx
        .data(|d| d.get_temp::<SidebarGroupState>(sidebar_groups_state_id()))
        .unwrap_or_default();
    let state_before = state;
    // Keep destinations available to keyboard and AccessKit from the first
    // expansion frame, even when labels are still transparent.
    let show_children = expand_t > 0.05 || (wide_browse && p.expanded);

    // Pinned footer reserves exact height at the bottom so Storage & privacy and Settings
    // stay visible regardless of how many sections are expanded.
    let footer_sep_h = 7.0 + 1.0 + 8.0; // margin-top 7 + 1px divider + padding-top 8
    let footer_rows_h = design::NAV_ITEM_HEIGHT * 3.0 + ROW_GAP * 2.0;
    let footer_h = footer_sep_h + footer_rows_h;
    let scroll_h = (total_h - footer_h).max(60.0);

    let mut picked_destination = false;
    // Keep vertical spacing explicit (0.0) outside ScrollArea too so theme item_spacing.y
    // never adds hidden gaps above or inside the pinned footer.
    ui.spacing_mut().item_spacing.y = 0.0;
    let scroll_start_y = ui.cursor().top();
    egui::ScrollArea::vertical()
        .id_salt(scroll_salt)
        .max_height(scroll_h)
        .show(ui, |ui| {
            ui.set_width(item_w);
            ui.spacing_mut().item_spacing.y = 0.0;

            // 1. Primary navigation (always shown in both guest and signed-in modes).
            let primary = [
                NavEntry {
                    icon: SidebarIcon::Home,
                    label: "Home",
                    accessible_label: "Home",
                    badge: None,
                    selected: p.active_tab == Some(BrowseTab::Home),
                    action: Some(UiAction::SelectTab(BrowseTab::Home)),
                    font_size: ITEM_FONT_SIZE,
                },
                NavEntry {
                    icon: SidebarIcon::Shorts,
                    label: "Shorts",
                    accessible_label: "Shorts",
                    badge: None,
                    selected: p.shorts_active,
                    action: Some(UiAction::OpenShortsFeed),
                    font_size: ITEM_FONT_SIZE,
                },
            ];
            picked_destination |= draw_entries(ui, &primary, item_w, expand_t, pal, acts);

            // 2. Your account (active account browsing only, non-collapsible).
            // Browsing identities: the Google-account destinations are
            // account-only routes — a connected account without active
            // account browsing (a local profile or private session) keeps
            // them inaccessible. The account popup (sign-in/out, profiles,
            // private toggle) stays available through `signed_in`.
            if p.signed_in && p.account_browsing {
                draw_section_divider(ui, item_w, expand_t, pal);
                draw_static_group_title(ui, "Your account", item_w, expand_t, pal);
                let account_items = [
                    NavEntry {
                        icon: SidebarIcon::History,
                        label: "History",
                        accessible_label: "History · Google account",
                        badge: None,
                        selected: p.active_tab == Some(BrowseTab::History),
                        action: Some(UiAction::SelectTab(BrowseTab::History)),
                        font_size: ITEM_FONT_SIZE,
                    },
                    NavEntry {
                        icon: SidebarIcon::Subscriptions,
                        label: "Subscriptions",
                        accessible_label: "Subscriptions · Google account",
                        badge: None,
                        selected: p.active_tab == Some(BrowseTab::Subscriptions),
                        action: Some(UiAction::SelectTab(BrowseTab::Subscriptions)),
                        font_size: ITEM_FONT_SIZE,
                    },
                    NavEntry {
                        icon: SidebarIcon::Playlists,
                        label: "Playlists",
                        accessible_label: "Playlists · Google account",
                        badge: None,
                        selected: p.account_playlists_active,
                        action: Some(UiAction::OpenAccountPlaylists),
                        font_size: ITEM_FONT_SIZE,
                    },
                    NavEntry {
                        icon: SidebarIcon::WatchLater,
                        label: "Watch later",
                        accessible_label: "Watch later · Google account",
                        badge: None,
                        selected: p.active_tab == Some(BrowseTab::WatchLater),
                        action: Some(UiAction::SelectTab(BrowseTab::WatchLater)),
                        font_size: ITEM_FONT_SIZE,
                    },
                    NavEntry {
                        icon: SidebarIcon::Liked,
                        label: "Liked videos",
                        accessible_label: "Liked videos · Google account",
                        badge: None,
                        selected: p.account_liked_active,
                        action: Some(UiAction::OpenAccountLikedVideos),
                        font_size: ITEM_FONT_SIZE,
                    },
                ];
                picked_destination |= draw_entries(ui, &account_items, item_w, expand_t, pal, acts);
            }

            // 3. On this device (expanded by default in guest mode, collapsed by default signed in).
            let device_items = [
                NavEntry {
                    icon: SidebarIcon::History,
                    label: "Local History",
                    accessible_label: "Local History · On this device",
                    badge: None,
                    selected: p.active_library == Some(LibrarySection::History),
                    action: Some(UiAction::OpenLibrary(LibrarySection::History)),
                    font_size: ITEM_FONT_SIZE,
                },
                NavEntry {
                    icon: SidebarIcon::Subscriptions,
                    label: "Local Subscriptions",
                    accessible_label: "Local Subscriptions · On this device",
                    badge: None,
                    selected: p.active_library == Some(LibrarySection::Subscriptions),
                    action: Some(UiAction::OpenLibrary(LibrarySection::Subscriptions)),
                    font_size: ITEM_FONT_SIZE,
                },
                NavEntry {
                    icon: SidebarIcon::Playlists,
                    label: "Local Playlists",
                    accessible_label: "Local Playlists · On this device",
                    badge: None,
                    selected: p.active_library == Some(LibrarySection::Playlists),
                    action: Some(UiAction::OpenLibrary(LibrarySection::Playlists)),
                    font_size: ITEM_FONT_SIZE,
                },
                NavEntry {
                    icon: SidebarIcon::WatchLater,
                    label: "Local Watch Later",
                    accessible_label: "Local Watch Later · On this device",
                    badge: None,
                    selected: p.active_library == Some(LibrarySection::WatchLater),
                    action: Some(UiAction::OpenLibrary(LibrarySection::WatchLater)),
                    font_size: ITEM_FONT_SIZE,
                },
                NavEntry {
                    icon: SidebarIcon::Favorites,
                    label: "Local Favorites",
                    accessible_label: "Local Favorites · On this device",
                    badge: None,
                    selected: p.active_library == Some(LibrarySection::Favorites),
                    action: Some(UiAction::OpenLibrary(LibrarySection::Favorites)),
                    font_size: ITEM_FONT_SIZE,
                },
                NavEntry {
                    icon: SidebarIcon::Queue,
                    label: "Queue",
                    accessible_label: "Queue · On this device",
                    badge: None,
                    selected: p.queue,
                    action: Some(UiAction::OpenQueue),
                    font_size: ITEM_FONT_SIZE,
                },
            ];
            let account_mode = p.signed_in && p.account_browsing;
            let device_contains_active = device_items.iter().any(|it| it.selected);
            draw_section_divider(ui, item_w, expand_t, pal);
            let device_open = state.is_open(account_mode, SidebarGroup::Device);
            if draw_group_toggle(
                ui,
                "sidebar-group-device",
                SidebarIcon::Device,
                "On this device",
                item_w,
                expand_t,
                device_open,
                device_contains_active,
                pal,
            ) {
                toggle_group(&mut state, p, SidebarGroup::Device, wide_browse, acts);
            }
            if state.is_open(account_mode, SidebarGroup::Device) && show_children {
                ui.add_space(4.0);
                picked_destination |= draw_entries(ui, &device_items, item_w, expand_t, pal, acts);
            }

            // 4. Explore (collapsed by default in both modes).
            let explore_items = [
                NavEntry {
                    icon: SidebarIcon::Music,
                    label: "Music",
                    accessible_label: "Music",
                    badge: None,
                    selected: p.active_tab == Some(BrowseTab::Music),
                    action: Some(UiAction::SelectTab(BrowseTab::Music)),
                    font_size: ITEM_FONT_SIZE,
                },
                NavEntry {
                    icon: SidebarIcon::Gaming,
                    label: "Gaming",
                    accessible_label: "Gaming",
                    badge: None,
                    selected: p.active_tab == Some(BrowseTab::Gaming),
                    action: Some(UiAction::SelectTab(BrowseTab::Gaming)),
                    font_size: ITEM_FONT_SIZE,
                },
                NavEntry {
                    icon: SidebarIcon::Live,
                    label: "Live",
                    accessible_label: "Live",
                    badge: None,
                    selected: p.active_tab == Some(BrowseTab::Live),
                    action: Some(UiAction::SelectTab(BrowseTab::Live)),
                    font_size: ITEM_FONT_SIZE,
                },
                NavEntry {
                    icon: SidebarIcon::Podcasts,
                    label: "Podcasts",
                    accessible_label: "Podcasts",
                    badge: None,
                    selected: p.active_tab == Some(BrowseTab::Podcasts),
                    action: Some(UiAction::SelectTab(BrowseTab::Podcasts)),
                    font_size: ITEM_FONT_SIZE,
                },
            ];
            let explore_contains_active = explore_items.iter().any(|it| it.selected);
            draw_section_divider(ui, item_w, expand_t, pal);
            let explore_open = state.is_open(account_mode, SidebarGroup::Explore);
            if draw_group_toggle(
                ui,
                "sidebar-group-explore",
                SidebarIcon::Explore,
                "Explore",
                item_w,
                expand_t,
                explore_open,
                explore_contains_active,
                pal,
            ) {
                toggle_group(&mut state, p, SidebarGroup::Explore, wide_browse, acts);
            }
            if state.is_open(account_mode, SidebarGroup::Explore) && show_children {
                ui.add_space(4.0);
                picked_destination |= draw_entries(ui, &explore_items, item_w, expand_t, pal, acts);
            }
        });

    if state != state_before {
        ctx.data_mut(|d| d.insert_temp(sidebar_groups_state_id(), state));
    }

    // Spacer pushes footer cleanly to the bottom even when groups are collapsed.
    // Use cursor delta rather than `min_rect()` so Panel/Area top offsets never skew it.
    let used_h = (ui.cursor().top() - scroll_start_y).max(0.0);
    let extra = (total_h - footer_h - used_h).max(0.0);
    if extra > 0.0 {
        ui.add_space(extra);
    }

    // 5. Pinned footer (always accessible at the bottom).
    ui.add_space(7.0);
    let (sep_r, _) = ui.allocate_exact_size(vec2(item_w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(sep_r.left() + 2.0, sep_r.center().y),
            pos2(sep_r.right() - 2.0, sep_r.center().y),
        ],
        Stroke::new(1.0, pal.border),
    );
    ui.add_space(8.0);
    let footer = [
        NavEntry {
            icon: SidebarIcon::Downloads,
            label: "Downloads",
            accessible_label: "Downloads · On this device",
            badge: None,
            selected: p.active_library == Some(LibrarySection::Downloads),
            action: Some(UiAction::OpenLibrary(LibrarySection::Downloads)),
            font_size: FOOTER_FONT_SIZE,
        },
        NavEntry {
            icon: SidebarIcon::Storage,
            label: "Storage & privacy",
            accessible_label: "Storage & privacy",
            badge: None,
            selected: p.active_library == Some(LibrarySection::Storage),
            action: Some(UiAction::OpenLibrary(LibrarySection::Storage)),
            font_size: FOOTER_FONT_SIZE,
        },
        NavEntry {
            icon: SidebarIcon::Settings,
            label: "Settings",
            accessible_label: "Settings",
            badge: None,
            selected: p.active_library == Some(LibrarySection::Desktop),
            action: Some(UiAction::OpenLibrary(LibrarySection::Desktop)),
            font_size: FOOTER_FONT_SIZE,
        },
    ];
    picked_destination |= draw_entries(ui, &footer, item_w, expand_t, pal, acts);

    picked_destination
}

fn toggle_group(
    state: &mut SidebarGroupState,
    p: &NavBarProps<'_>,
    group: SidebarGroup,
    wide_browse: bool,
    acts: &mut Vec<UiAction>,
) {
    // Matches reference: clicking a collapsed rail group icon expands the sidebar and opens that group.
    let account_mode = p.signed_in && p.account_browsing;
    if wide_browse && !p.expanded {
        state.set_open(account_mode, group, true);
        acts.push(UiAction::ToggleSidebar);
    } else {
        let next = !state.is_open(account_mode, group);
        state.set_open(account_mode, group, next);
    }
}

fn draw_section_divider(ui: &mut Ui, item_w: f32, expand_t: f32, pal: SidebarPalette) {
    let top_gap = 8.0 + (design::NAV_SECTION_GAP - 8.0) * expand_t;
    let bot_gap = 7.0 + 2.0 * expand_t;
    ui.add_space(top_gap);
    let (r, _) = ui.allocate_exact_size(vec2(item_w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(r.left() + 2.0, r.center().y),
            pos2(r.right() - 2.0, r.center().y),
        ],
        Stroke::new(1.0, pal.border),
    );
    ui.add_space(bot_gap);
}

fn draw_static_group_title(
    ui: &mut Ui,
    title: &str,
    item_w: f32,
    expand_t: f32,
    pal: SidebarPalette,
) {
    if expand_t <= 0.05 {
        return;
    }
    let h = GROUP_HEADER_H * expand_t;
    let (r, _) = ui.allocate_exact_size(vec2(item_w, h), Sense::hover());
    let clip = r.intersect(ui.clip_rect());
    ui.painter().with_clip_rect(clip).text(
        pos2(r.left() + GROUP_PAD_X, r.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(GROUP_FONT_SIZE),
        pal.label_fg.gamma_multiply(expand_t),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_group_toggle(
    ui: &mut Ui,
    id_salt: &'static str,
    icon: SidebarIcon,
    title: &str,
    item_w: f32,
    expand_t: f32,
    expanded: bool,
    contains_active: bool,
    pal: SidebarPalette,
) -> bool {
    let h = design::NAV_ITEM_HEIGHT + (GROUP_HEADER_H - design::NAV_ITEM_HEIGHT) * expand_t;
    let (r, resp) = ui.allocate_exact_size(vec2(item_w, h), Sense::click());
    let id = ui.make_persistent_id(id_salt);
    let resp = resp.with_new_rect(r);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, expanded, title));
    if ui.is_rect_visible(r) {
        let hover_t = design::timed_bool(
            ui,
            id.with("grp-hover"),
            resp.hovered() || resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        let p = ui.painter();
        if hover_t > 0.0 {
            p.rect_filled(
                r,
                CornerRadius::same(GROUP_RADIUS),
                pal.nav_hover.gamma_multiply(hover_t),
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                r,
                CornerRadius::same(GROUP_RADIUS),
                Stroke::new(1.5, pal.focus_ring),
                StrokeKind::Inside,
            );
        }
        let fg = if contains_active || resp.hovered() {
            pal.nav_active_fg
        } else {
            pal.label_fg
        };
        if expand_t > 0.05 {
            let text_right = r.right() - GROUP_PAD_X - CHEVRON_SIZE - 4.0;
            let text_clip = Rect::from_min_max(
                pos2(r.left() + GROUP_PAD_X, r.top()),
                pos2(text_right.max(r.left() + GROUP_PAD_X), r.bottom()),
            )
            .intersect(ui.clip_rect());
            p.with_clip_rect(text_clip).text(
                text_clip.left_center(),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(GROUP_FONT_SIZE),
                fg.gamma_multiply(expand_t),
            );
            SidebarIcon::paint_chevron(
                p,
                pos2(r.right() - GROUP_PAD_X - CHEVRON_SIZE * 0.5, r.center().y),
                CHEVRON_SIZE,
                expanded,
                pal.label_fg.gamma_multiply(expand_t),
            );
        } else {
            if contains_active {
                let strip = Rect::from_min_size(
                    pos2(r.left(), r.center().y - 10.0),
                    vec2(design::NAV_ACCENT_STRIP_W, 20.0),
                );
                p.rect_filled(
                    strip,
                    CornerRadius {
                        nw: 0,
                        ne: 3,
                        sw: 0,
                        se: 3,
                    },
                    design::SEEKBAR_COLOR,
                );
            }
            icon.paint(p, r.center(), design::NAV_ICON_SIZE, fg);
        }
    }
    resp.on_hover_text(title).clicked()
}

fn draw_entries(
    ui: &mut Ui,
    entries: &[NavEntry],
    item_w: f32,
    expand_t: f32,
    pal: SidebarPalette,
    acts: &mut Vec<UiAction>,
) -> bool {
    let mut picked = false;
    for (idx, entry) in entries.iter().enumerate() {
        if idx > 0 {
            ui.add_space(ROW_GAP);
        }
        if draw_nav_row(ui, entry, item_w, expand_t, pal)
            && let Some(action) = entry.action.clone()
        {
            acts.push(action);
            picked = true;
        }
    }
    picked
}

fn draw_nav_row(
    ui: &mut Ui,
    entry: &NavEntry,
    width: f32,
    expand_t: f32,
    pal: SidebarPalette,
) -> bool {
    let enabled = entry.action.is_some();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (r, resp) = ui.allocate_exact_size(vec2(width, design::NAV_ITEM_HEIGHT), sense);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            enabled,
            entry.selected,
            entry.accessible_label,
        )
    });
    if ui.is_rect_visible(r) {
        let hover_t = if enabled {
            design::timed_bool(
                ui,
                resp.id.with("nav-hover"),
                resp.hovered() || resp.has_focus(),
                design::SHELL_HOVER_SECS,
            )
        } else {
            0.0
        };
        let active_t = if enabled {
            design::timed_bool(
                ui,
                resp.id.with("nav-active"),
                entry.selected,
                design::SHELL_HOVER_SECS,
            )
        } else {
            0.0
        };
        let p = ui.painter();
        if entry.selected && enabled {
            p.rect_filled(
                r,
                CornerRadius::same(design::NAV_ITEM_RADIUS),
                pal.nav_active,
            );
        } else if hover_t > 0.0 {
            p.rect_filled(
                r,
                CornerRadius::same(design::NAV_ITEM_RADIUS),
                pal.nav_hover.gamma_multiply(hover_t),
            );
        }
        if resp.has_focus() && enabled {
            p.rect_stroke(
                r,
                CornerRadius::same(design::NAV_ITEM_RADIUS),
                Stroke::new(1.5, pal.focus_ring),
                StrokeKind::Inside,
            );
        }
        if active_t > 0.0 {
            let strip_h = 19.0;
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
        let base_fg = if enabled && (entry.selected || resp.hovered()) {
            pal.nav_active_fg
        } else {
            pal.nav_fg
        };
        let fg = if enabled {
            base_fg
        } else {
            base_fg.gamma_multiply(DISABLED_ALPHA)
        };
        let expanded_icon_x = r.left() + ITEM_PAD_X + design::NAV_ICON_SIZE * 0.5;
        let icon_x = r.center().x + (expanded_icon_x - r.center().x) * expand_t;
        let icon_y = r.center().y + f32::from(enabled && resp.is_pointer_button_down_on());
        entry
            .icon
            .paint(p, pos2(icon_x, icon_y), design::NAV_ICON_SIZE, fg);

        if expand_t > 0.05 {
            let mut label_right = r.right() - ITEM_PAD_X;
            if let Some(badge) = entry.badge {
                let badge_col = pal.label_fg.gamma_multiply(expand_t);
                let gal = p.layout_no_wrap(
                    badge.to_owned(),
                    FontId::proportional(BADGE_FONT_SIZE),
                    badge_col,
                );
                let bw = gal.size().x;
                let bx = r.right() - ITEM_PAD_X - bw;
                p.with_clip_rect(r.intersect(ui.clip_rect())).galley(
                    pos2(bx, r.center().y - gal.size().y * 0.5),
                    gal,
                    badge_col,
                );
                label_right = (bx - 6.0).max(r.left());
            }
            let label_left = r.left() + ITEM_PAD_X + design::NAV_ICON_SIZE + ITEM_ICON_LABEL_GAP;
            let label_clip = Rect::from_min_max(
                pos2(label_left, r.top()),
                pos2(label_right.max(label_left), r.bottom()),
            )
            .intersect(ui.clip_rect());
            if label_clip.width() > 2.0 {
                p.with_clip_rect(label_clip).text(
                    label_clip.left_center(),
                    Align2::LEFT_CENTER,
                    entry.label,
                    FontId::proportional(entry.font_size),
                    fg.gamma_multiply(expand_t),
                );
            }
        }
    }
    let resp = resp.on_hover_text(entry.accessible_label);
    enabled && resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::global::Scheme;
    use crate::storage::models::ProfileSummary;
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput};

    fn test_profiles() -> Vec<ProfileSummary> {
        vec![ProfileSummary {
            id: 1,
            name: "Default".into(),
            created_at: 0,
        }]
    }

    fn base_props<'a>(profiles: &'a [ProfileSummary], signed_in: bool) -> NavBarProps<'a> {
        NavBarProps {
            recent: &[],
            queue: false,
            expanded: true,
            can_back: false,
            can_forward: false,
            active_tab: Some(BrowseTab::Home),
            active_library: None,
            active_profile_id: 1,
            profiles,
            private_mode: false,
            safe_mode: false,
            hwdec_on: true,
            signed_in,
            signing_in: false,
            account_name: signed_in.then_some("Test User"),
            account_avatar: None,
            suggestions: &[],
            focus_search: false,
            always_on_top: false,
            can_refresh: true,
            loading: false,
            maximized: false,
            window_controls: false,
            watch_mode: false,
            shorts_active: false,
            account_playlists_active: false,
            account_liked_active: false,
            account_browsing: signed_in,
        }
    }

    fn run_nav(
        ctx: &egui::Context,
        screen: Rect,
        time: f64,
        events: Vec<Event>,
        props: &NavBarProps<'_>,
        acts: &mut Vec<UiAction>,
    ) -> (egui::FullOutput, Rect) {
        let mut input = String::new();
        let mut avail = Rect::NOTHING;
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                super::super::shell::nav_bar(ui, props, &mut input, acts);
                avail = ui.available_rect_before_wrap();
            },
        );
        out.textures_delta.clear();
        (out, avail)
    }

    fn node_by_label(out: &egui::FullOutput, label: &str) -> Option<(Pos2, Rect, bool)> {
        out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes.iter().find_map(|(_, n)| {
                if n.label() != Some(label) {
                    return None;
                }
                let b = n.bounds()?;
                let rect = Rect::from_min_max(
                    pos2(b.x0 as f32, b.y0 as f32),
                    pos2(b.x1 as f32, b.y1 as f32),
                );
                Some((rect.center(), rect, n.is_disabled()))
            })
        })
    }

    fn has_text(out: &egui::FullOutput, needle: &str) -> bool {
        fn visit(shape: &Shape, needle: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.job.text == needle,
                Shape::Vec(vs) => vs.iter().any(|s| visit(s, needle)),
                _ => false,
            }
        }
        out.shapes.iter().any(|cs| visit(&cs.shape, needle))
    }

    fn click_point(
        ctx: &egui::Context,
        screen: Rect,
        pos: Pos2,
        t: &mut f64,
        props: &NavBarProps<'_>,
        acts: &mut Vec<UiAction>,
    ) -> egui::FullOutput {
        *t += 0.02;
        let _ = run_nav(
            ctx,
            screen,
            *t,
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
            acts,
        );
        *t += 0.02;
        let _ = run_nav(
            ctx,
            screen,
            *t,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            props,
            acts,
        );
        *t += 0.02;
        run_nav(ctx, screen, *t, Vec::new(), props, acts).0
    }

    fn has_red_stroke_in_rect(out: &egui::FullOutput, area: Rect) -> bool {
        fn visit(shape: &Shape, area: Rect) -> bool {
            match shape {
                Shape::LineSegment { points, stroke } => {
                    let c = stroke.color;
                    points.iter().any(|p| area.contains(*p)) && c.r() > 180 && c.g() < 80
                }
                Shape::Path(ps) => {
                    let is_red = matches!(
                        ps.stroke.color,
                        eframe::epaint::ColorMode::Solid(c) if c.r() > 180 && c.g() < 80
                    );
                    ps.points.iter().any(|p| area.contains(*p)) && is_red
                }
                Shape::Rect(r) => {
                    let sc = r.stroke.color;
                    let fc = r.fill;
                    area.intersects(r.rect)
                        && ((sc.r() > 180 && sc.g() < 80 && r.stroke.width > 0.0)
                            || (fc.r() > 180 && fc.g() < 80 && fc.a() > 0))
                }
                Shape::Vec(vs) => vs.iter().any(|s| visit(s, area)),
                _ => false,
            }
        }
        out.shapes.iter().any(|cs| visit(&cs.shape, area))
    }

    #[test]
    fn signed_in_expanded_footer_fits_at_1240_by_760() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let profiles = test_profiles();
        let props = base_props(&profiles, true);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0));
        let mut acts = Vec::new();
        let mut t = 0.0;
        let (out, _) = run_nav(&ctx, screen, t, Vec::new(), &props, &mut acts);
        let (pos, _, _) = node_by_label(&out, "On this device").unwrap();
        let open = click_point(&ctx, screen, pos, &mut t, &props, &mut acts);
        assert!(node_by_label(&open, "Local History · On this device").is_some());
        let (target, downloads, disabled) =
            node_by_label(&open, "Downloads · On this device").unwrap();
        let (_, storage, _) = node_by_label(&open, "Storage & privacy").unwrap();
        let (_, settings, _) = node_by_label(&open, "Settings").unwrap();
        for row in [downloads, storage, settings] {
            assert!(screen.contains_rect(row));
            assert!(row.height() >= design::NAV_ITEM_HEIGHT - 0.5);
        }
        assert!(downloads.bottom() <= storage.top());
        assert!(storage.bottom() <= settings.top());
        assert!(!disabled);
        let _ = click_point(&ctx, screen, target, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::OpenLibrary(LibrarySection::Downloads)]);
    }

    #[test]
    fn guest_sidebar_layout_defaults_and_neutral_shorts_icon() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let profiles = test_profiles();
        let props = base_props(&profiles, false);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 760.0));
        let mut acts = Vec::new();
        let (out, avail) = run_nav(&ctx, screen, 0.0, Vec::new(), &props, &mut acts);

        assert!(
            (avail.left() - 224.0).abs() < 1.0,
            "expected 224px sidebar, got {}",
            avail.left()
        );
        // Guest shows Primary + expanded On this device ("Local" prefixes) + collapsed Explore + footer.
        for label in [
            "Home",
            "Shorts",
            "Local History · On this device",
            "Local Subscriptions · On this device",
            "Local Playlists · On this device",
            "Local Watch Later · On this device",
            "Local Favorites · On this device",
            "Queue · On this device",
            "Downloads · On this device",
            "Storage & privacy",
            "Settings",
        ] {
            assert!(
                node_by_label(&out, label).is_some(),
                "missing guest item: {label}"
            );
        }
        for forbidden in ["Your account", "Liked videos"] {
            assert!(
                !has_text(&out, forbidden),
                "guest sidebar must hide: {forbidden}"
            );
        }
        let (guest_dl_pos, guest_dl_rect, guest_dl_disabled) =
            node_by_label(&out, "Downloads · On this device").expect("guest Downloads missing");
        let (_, guest_st_rect, _) =
            node_by_label(&out, "Storage & privacy").expect("guest Storage & privacy missing");
        let (_, guest_set_rect, _) =
            node_by_label(&out, "Settings").expect("guest Settings missing");
        assert!(
            guest_dl_rect.bottom() <= guest_st_rect.top()
                && guest_st_rect.bottom() <= guest_set_rect.top(),
            "Downloads must sit immediately above Storage & privacy and Settings"
        );
        assert!(!guest_dl_disabled, "guest Downloads must be enabled");
        let mut guest_t = 0.0;
        let _ = click_point(&ctx, screen, guest_dl_pos, &mut guest_t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::OpenLibrary(LibrarySection::Downloads)]);
        acts.clear();
        // Explore starts collapsed in guest mode.
        assert!(node_by_label(&out, "Music").is_none());

        // Shorts is enabled, keeps the neutral outline icon (never red Shorts SVG),
        // and opens the dedicated Shorts feed player directly.
        let (shorts_pos, shorts_rect, shorts_disabled) =
            node_by_label(&out, "Shorts").expect("Shorts missing");
        assert!(!shorts_disabled, "Shorts must be enabled");
        assert!(
            !has_red_stroke_in_rect(&out, shorts_rect),
            "Shorts sidebar icon must be neutral outline, not red"
        );
        let mut t = 0.0;
        let _ = click_point(&ctx, screen, shorts_pos, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::OpenShortsFeed]);
        acts.clear();

        // Active Shorts highlight renders on Shorts when shorts_active is true.
        let mut active_shorts_props = base_props(&profiles, false);
        active_shorts_props.active_tab = None;
        active_shorts_props.shorts_active = true;
        let (out_active, _) = run_nav(
            &ctx,
            screen,
            t + 0.05,
            Vec::new(),
            &active_shorts_props,
            &mut acts,
        );
        let (_, active_shorts_rect, _) =
            node_by_label(&out_active, "Shorts").expect("Shorts missing");
        assert!(
            has_red_stroke_in_rect(&out_active, active_shorts_rect),
            "active Shorts item must render red accent strip"
        );
        let (_, home_rect, _) = node_by_label(&out_active, "Home").expect("Home missing");
        assert!(
            !has_red_stroke_in_rect(&out_active, home_rect),
            "Home must not stay highlighted while Shorts feed is active"
        );

        // Footer sits pinned cleanly at the bottom (respecting 8px bottom margin) without clipping.
        let (_, settings_rect, _) = node_by_label(&out, "Settings").expect("Settings missing");
        assert!(
            settings_rect.bottom() >= 748.0 && settings_rect.bottom() <= 754.0,
            "Settings must pin cleanly inside bottom margin: {settings_rect:?}"
        );
    }

    #[test]
    fn signed_in_sidebar_routes_separation_and_disabled_downloads() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let profiles = test_profiles();
        let props = base_props(&profiles, true);
        // Use a tall test viewport so all expanded `On this device` rows sit above
        // the pinned footer (at 760 px the 14th row scrolls behind `Storage & privacy`).
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 960.0));
        let mut acts = Vec::new();
        let mut t = 0.0;
        let (out, _) = run_nav(&ctx, screen, t, Vec::new(), &props, &mut acts);

        assert!(has_text(&out, "Your account"));
        for label in [
            "Home",
            "Shorts",
            "History · Google account",
            "Subscriptions · Google account",
            "Playlists · Google account",
            "Watch later · Google account",
            "Liked videos · Google account",
            "On this device",
            "Explore",
            "Storage & privacy",
            "Settings",
        ] {
            assert!(
                node_by_label(&out, label).is_some(),
                "missing signed-in item: {label}"
            );
        }
        // On this device starts collapsed when signed in.
        assert!(node_by_label(&out, "Local History · On this device").is_none());
        let (_, signed_dl_rect, _) =
            node_by_label(&out, "Downloads · On this device").expect("signed-in Downloads missing");
        let (_, signed_st_rect, _) =
            node_by_label(&out, "Storage & privacy").expect("signed-in Storage & privacy missing");
        let (_, signed_set_rect, _) =
            node_by_label(&out, "Settings").expect("signed-in Settings missing");
        assert!(
            signed_dl_rect.bottom() <= signed_st_rect.top()
                && signed_st_rect.bottom() <= signed_set_rect.top(),
            "signed-in Downloads must sit directly above Storage & privacy and Settings"
        );

        // Shorts is enabled and opens the dedicated Shorts feed player.
        let (shorts_pos, _, shorts_disabled) = node_by_label(&out, "Shorts").unwrap();
        assert!(!shorts_disabled, "Shorts must be enabled when signed in");
        let _ = click_point(&ctx, screen, shorts_pos, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::OpenShortsFeed]);
        acts.clear();

        // Account Playlists and Liked videos are enabled and emit dedicated account actions.
        let (acct_pl_pos, _, acct_pl_disabled) =
            node_by_label(&out, "Playlists · Google account").unwrap();
        assert!(!acct_pl_disabled, "Account Playlists must be enabled");
        let _ = click_point(&ctx, screen, acct_pl_pos, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::OpenAccountPlaylists]);
        acts.clear();

        let (acct_lk_pos, _, acct_lk_disabled) =
            node_by_label(&out, "Liked videos · Google account").unwrap();
        assert!(!acct_lk_disabled, "Account Liked videos must be enabled");
        let _ = click_point(&ctx, screen, acct_lk_pos, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::OpenAccountLikedVideos]);
        acts.clear();

        // Active highlights render on account Playlists / Liked videos without lighting Home.
        let mut active_pl = base_props(&profiles, true);
        active_pl.active_tab = None;
        active_pl.account_playlists_active = true;
        let (out_pl, _) = run_nav(&ctx, screen, t + 0.05, Vec::new(), &active_pl, &mut acts);
        let (_, pl_rect, _) = node_by_label(&out_pl, "Playlists · Google account").unwrap();
        assert!(has_red_stroke_in_rect(&out_pl, pl_rect));
        let (_, home_rect, _) = node_by_label(&out_pl, "Home").unwrap();
        assert!(!has_red_stroke_in_rect(&out_pl, home_rect));

        let mut active_lk = base_props(&profiles, true);
        active_lk.active_tab = None;
        active_lk.account_liked_active = true;
        let (out_lk, _) = run_nav(&ctx, screen, t + 0.10, Vec::new(), &active_lk, &mut acts);
        let (_, lk_rect, _) = node_by_label(&out_lk, "Liked videos · Google account").unwrap();
        assert!(has_red_stroke_in_rect(&out_lk, lk_rect));
        let (_, home_rect, _) = node_by_label(&out_lk, "Home").unwrap();
        assert!(!has_red_stroke_in_rect(&out_lk, home_rect));

        // Account History emits SelectTab(BrowseTab::History), NOT local LibrarySection::History.
        let (acc_hist_pos, _, _) = node_by_label(&out, "History · Google account").unwrap();
        let _ = click_point(&ctx, screen, acc_hist_pos, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::SelectTab(BrowseTab::History)]);
        acts.clear();

        // Expand On this device while signed in and verify local routes stay strictly separate.
        let (dev_pos, _, _) = node_by_label(&out, "On this device").unwrap();
        let out_expanded = click_point(&ctx, screen, dev_pos, &mut t, &props, &mut acts);
        assert!(acts.is_empty());
        let (loc_hist_pos, _, _) = node_by_label(&out_expanded, "Local History · On this device")
            .expect("local history missing");
        let _ = click_point(&ctx, screen, loc_hist_pos, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::OpenLibrary(LibrarySection::History)]);
        acts.clear();

        let (loc_dl_pos, _, loc_dl_disabled) =
            node_by_label(&out_expanded, "Downloads · On this device")
                .expect("device Downloads missing");
        assert!(!loc_dl_disabled, "device Downloads must be enabled");
        let _ = click_point(&ctx, screen, loc_dl_pos, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::OpenLibrary(LibrarySection::Downloads)]);
        acts.clear();

        let (loc_pl_pos, _, _) =
            node_by_label(&out_expanded, "Local Playlists · On this device").unwrap();
        let _ = click_point(&ctx, screen, loc_pl_pos, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::OpenLibrary(LibrarySection::Playlists)]);
    }

    #[test]
    fn expandable_sections_and_account_switching_preserve_independent_state() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let profiles = test_profiles();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 760.0));
        let mut acts = Vec::new();
        let mut t = 0.0;

        // Guest: Device starts open, Explore starts closed -> expand Explore.
        let guest = base_props(&profiles, false);
        let (g0, _) = run_nav(&ctx, screen, t, Vec::new(), &guest, &mut acts);
        assert!(node_by_label(&g0, "Local History · On this device").is_some());
        let (exp_pos, _, _) = node_by_label(&g0, "Explore").unwrap();
        let g1 = click_point(&ctx, screen, exp_pos, &mut t, &guest, &mut acts);
        for cat in ["Music", "Gaming", "Live", "Podcasts"] {
            assert!(node_by_label(&g1, cat).is_some(), "Explore missing {cat}");
        }

        // Switch to Signed in: Your account appears, BOTH account groups stay at their own defaults (collapsed).
        let signed = base_props(&profiles, true);
        t += 0.02;
        let (s0, _) = run_nav(&ctx, screen, t, Vec::new(), &signed, &mut acts);
        assert!(has_text(&s0, "Your account"));
        assert!(node_by_label(&s0, "Local History · On this device").is_none());
        assert!(node_by_label(&s0, "Music").is_none());

        // Open On this device while signed in.
        let (dev_pos, _, _) = node_by_label(&s0, "On this device").unwrap();
        let s1 = click_point(&ctx, screen, dev_pos, &mut t, &signed, &mut acts);
        assert!(node_by_label(&s1, "Local History · On this device").is_some());

        // Switch back to Guest: Your account hides, guest Explore stays open independently!
        t += 0.02;
        let (g2, _) = run_nav(&ctx, screen, t, Vec::new(), &guest, &mut acts);
        assert!(!has_text(&g2, "Your account"));
        assert!(node_by_label(&g2, "Local History · On this device").is_some());
        assert!(node_by_label(&g2, "Music").is_some());
    }

    #[test]
    fn collapsed_sidebar_is_56px_hides_badges_and_expands_group_on_click() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let profiles = test_profiles();
        let mut props = base_props(&profiles, true);
        props.expanded = false;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 760.0));
        let mut acts = Vec::new();
        let mut t = 0.0;
        let (out, avail) = run_nav(&ctx, screen, t, Vec::new(), &props, &mut acts);

        assert!(
            (avail.left() - 56.0).abs() < 1.0,
            "collapsed rail must be 56px, got {}",
            avail.left()
        );
        assert!(
            !has_text(&out, "Upcoming"),
            "collapsed rail must hide Upcoming badge"
        );
        assert!(
            !has_text(&out, "Unavailable"),
            "collapsed rail must hide Unavailable badge"
        );
        // Footer remains usable in icon-only mode with accessible label.
        assert!(node_by_label(&out, "Settings").is_some());
        assert!(node_by_label(&out, "Storage & privacy").is_some());

        // Clicking Explore icon in collapsed browse mode requests ToggleSidebar and opens Explore.
        let (exp_pos, _, _) = node_by_label(&out, "Explore").expect("Explore rail icon missing");
        let _ = click_point(&ctx, screen, exp_pos, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::ToggleSidebar]);
        let st = ctx
            .data(|d| d.get_temp::<SidebarGroupState>(sidebar_groups_state_id()))
            .unwrap();
        assert!(st.is_open(true, SidebarGroup::Explore));
    }

    #[test]
    fn watch_overlay_drawer_keeps_video_width_and_closes_only_on_enabled_item() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let profiles = test_profiles();
        let mut props = base_props(&profiles, true);
        props.watch_mode = true;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 760.0));
        let mut acts = Vec::new();
        let mut t = 0.0;

        // Open drawer immediately (animation_time = 0 via reduced motion).
        let drawer_id = egui::Id::unique("watch-overlay-nav-open");
        ctx.data_mut(|d| d.insert_temp(drawer_id, true));
        let _ = run_nav(&ctx, screen, t, Vec::new(), &props, &mut acts);
        t += 0.02;
        let (out, avail) = run_nav(&ctx, screen, t, Vec::new(), &props, &mut acts);
        assert!(
            (avail.width() - 1280.0).abs() < 0.5,
            "drawer must not resize watch content"
        );
        assert!(has_text(&out, "Your account"));
        // Clicking enabled Watch later emits account WatchLater and closes drawer.
        let (wl_pos, _, _) = node_by_label(&out, "Watch later · Google account").unwrap();
        let _ = click_point(&ctx, screen, wl_pos, &mut t, &props, &mut acts);
        assert_eq!(acts, vec![UiAction::SelectTab(BrowseTab::WatchLater)]);
        assert!(!ctx.data(|d| d.get_temp::<bool>(drawer_id).unwrap_or(false)));
    }

    #[test]
    fn sidebar_respects_light_dark_and_black_theme_palettes() {
        let profiles = test_profiles();
        let props = base_props(&profiles, false);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 760.0));
        let mut bgs = Vec::new();
        for scheme in [Scheme::Light, Scheme::Dark, Scheme::Black] {
            let ctx = egui::Context::default();
            design::install(&ctx, scheme, true);
            let mut acts = Vec::new();
            let (out, _) = run_nav(&ctx, screen, 0.0, Vec::new(), &props, &mut acts);
            let bg = out.shapes.iter().find_map(|cs| match &cs.shape {
                Shape::Rect(r)
                    if (r.rect.width() - 224.0).abs() < 1.5 && r.rect.height() > 500.0 =>
                {
                    Some(r.fill)
                }
                _ => None,
            });
            bgs.push((scheme, bg.expect("sidebar bg rect missing")));
        }
        assert_ne!(bgs[0].1, bgs[1].1, "Light and Dark sidebars must differ");
        assert_ne!(bgs[1].1, bgs[2].1, "Dark and Black sidebars must differ");
    }

    #[test]
    fn local_browsing_with_connected_account_uses_guest_sidebar() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let profiles = test_profiles();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 760.0));
        let mut acts = Vec::new();
        let mut t = 0.0;

        // Connected account, browsing locally: Your account is hidden and On this device opens.
        let mut local = base_props(&profiles, true);
        local.account_browsing = false;
        let (o_local, _) = run_nav(&ctx, screen, t, Vec::new(), &local, &mut acts);
        assert!(!has_text(&o_local, "Your account"));
        assert!(node_by_label(&o_local, "Local History · On this device").is_some());

        // Switching to account identity shows Your account and uses its collapsed default.
        let acct = base_props(&profiles, true);
        t += 0.02;
        let (o_acct, _) = run_nav(&ctx, screen, t, Vec::new(), &acct, &mut acts);
        assert!(has_text(&o_acct, "Your account"));
        assert!(node_by_label(&o_acct, "Local History · On this device").is_none());

        // Private mode hides Your account; exiting restores account browsing sidebar.
        let mut priv_props = base_props(&profiles, true);
        priv_props.private_mode = true;
        priv_props.account_browsing = false;
        t += 0.02;
        let (o_priv, _) = run_nav(&ctx, screen, t, Vec::new(), &priv_props, &mut acts);
        assert!(!has_text(&o_priv, "Your account"));
        assert!(node_by_label(&o_priv, "Local History · On this device").is_some());

        t += 0.02;
        let (o_back, _) = run_nav(&ctx, screen, t, Vec::new(), &acct, &mut acts);
        assert!(has_text(&o_back, "Your account"));
        assert!(node_by_label(&o_back, "Local History · On this device").is_none());
    }
}
