use super::{LibrarySection, UiAction, design, icons::Icon};
use crate::{
    backend::BrowseTab,
    storage::{ProfileSummary, SearchHistoryItem},
};
use eframe::egui::{self, Key, Ui};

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

pub fn nav_bar(ui: &mut Ui, p: &NavBarProps<'_>, input: &mut String, acts: &mut Vec<UiAction>) {
    let wide = ui.available_width() >= design::RAIL_BREAKPOINT;
    egui::Panel::top("nav-bar")
        .frame(
            egui::Frame::NONE
                .fill(ui.visuals().window_fill)
                .inner_margin(9),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if wide && Icon::Menu.button(ui, "Toggle navigation") {
                    acts.push(UiAction::ToggleSidebar);
                }
                if ui.available_width() > 690.0 {
                    ui.label(egui::RichText::new("yt-rs").strong().size(18.0));
                    ui.add_space(10.0);
                }
                if Icon::Back.item(ui, "Back", 32.0, false, false, p.can_back) {
                    acts.push(UiAction::Back);
                }
                if Icon::Next.item(ui, "Forward", 32.0, false, false, p.can_forward) {
                    acts.push(UiAction::Forward);
                }
                let remaining = ui.available_width();
                let reserved = 259.0;
                let field = (remaining - reserved).clamp(72.0, 640.0);
                let pad = ((remaining - field - reserved) * 0.5).max(0.0);
                ui.add_space(pad);
                if Icon::Refresh.item(
                    ui,
                    tr!(phase6_refresh),
                    32.0,
                    false,
                    false,
                    p.can_refresh && !p.loading,
                ) {
                    acts.push(UiAction::RefreshBrowse);
                }
                search(ui, p, input, field, acts);
                ui.add_space(pad);
                ui.menu_button(if p.private_mode { "Private" } else { "Account" }, |ui| {
                    ui.set_max_width(285.0);
                    ui.strong("Google account");
                    if p.signed_in {
                        ui.label(p.account_name.unwrap_or("Signed in"));
                        if ui.button("Sign out").clicked() {
                            acts.push(UiAction::SignOut);
                            ui.close();
                        }
                    } else if ui
                        .add_enabled(
                            !p.signing_in,
                            egui::Button::new(if p.signing_in {
                                "Signing in…"
                            } else {
                                "Sign in"
                            }),
                        )
                        .clicked()
                    {
                        acts.push(UiAction::SignIn);
                        ui.close();
                    }
                    ui.separator();
                    ui.strong("Local profile");
                    for profile in p.profiles {
                        if ui
                            .selectable_label(profile.id == p.active_profile_id, &profile.name)
                            .clicked()
                        {
                            acts.push(UiAction::SwitchProfile(profile.id));
                            ui.close();
                        }
                    }
                    if ui.button("Manage profiles and data").clicked() {
                        acts.push(UiAction::OpenLibrary(LibrarySection::Storage));
                        ui.close();
                    }
                    if ui
                        .selectable_label(p.private_mode, "Private session")
                        .clicked()
                    {
                        acts.push(UiAction::TogglePrivateSession);
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .selectable_label(p.always_on_top, "Always on top")
                        .clicked()
                    {
                        acts.push(UiAction::ToggleAlwaysOnTop);
                    }
                    if ui
                        .add_enabled(
                            !p.safe_mode,
                            egui::Button::selectable(p.hwdec_on, "Hardware decoding"),
                        )
                        .on_disabled_hover_text("Disabled in safe mode")
                        .clicked()
                    {
                        acts.push(UiAction::ToggleHwdec);
                    }
                    if ui.button("Settings").clicked() {
                        acts.push(UiAction::OpenLibrary(LibrarySection::Desktop));
                        ui.close();
                    }
                });
            });
        });
    let t = design::motion(ui, egui::Id::unique("rail-open"), wide && p.expanded);
    let width = 36.0 + 142.0 * t;
    egui::Panel::left("navigation")
        .resizable(false)
        .exact_size(width + 16.0)
        .frame(
            egui::Frame::NONE
                .inner_margin(8)
                .fill(ui.visuals().window_fill),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("rail-scroll")
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let show = t > 0.1;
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
                        if icon.item(ui, label, width, show, p.active_tab == Some(tab), true) {
                            acts.push(UiAction::SelectTab(tab));
                        }
                    }
                    ui.separator();
                    if t > 0.8 {
                        ui.weak("On this device");
                    }
                    if Icon::List.item(ui, "Queue", width, show, p.queue, true) {
                        acts.push(UiAction::OpenQueue);
                    }
                    for section in LibrarySection::ALL {
                        let (icon, label) = match section {
                            LibrarySection::History => (Icon::Clock, "Local history"),
                            LibrarySection::Subscriptions => (Icon::Subs, "Local subscriptions"),
                            LibrarySection::Favorites => (Icon::Star, "Favorites"),
                            LibrarySection::Playlists => (Icon::Folder, "Playlists"),
                            LibrarySection::WatchLater => (Icon::Later, "Local watch later"),
                            LibrarySection::Storage => (Icon::Drive, "Storage and privacy"),
                            LibrarySection::Desktop => (Icon::Settings, "Settings"),
                        };
                        if icon.item(
                            ui,
                            label,
                            width,
                            show,
                            p.active_library == Some(section),
                            true,
                        ) {
                            acts.push(UiAction::OpenLibrary(section));
                        }
                    }
                });
        });
}

fn search(
    ui: &mut Ui,
    p: &NavBarProps<'_>,
    input: &mut String,
    width: f32,
    acts: &mut Vec<UiAction>,
) {
    ui.visuals_mut().extreme_bg_color = ui.visuals().faint_bg_color;
    let edit = ui.add(
        egui::TextEdit::singleline(input)
            .margin(egui::Margin::symmetric(9, 7))
            .desired_width((width - 14.0).max(50.0))
            .hint_text("Search or paste a link")
            .id_salt("main-search"),
    );
    if p.focus_search {
        edit.request_focus();
    }
    let id = edit.id.with("choice");
    let mut pick = ui.data(|d| d.get_temp::<usize>(id));
    if edit.changed() {
        pick = None;
        acts.push(UiAction::EditSearch);
    }
    let recent = input.is_empty() && !p.private_mode;
    let choices: Vec<&str> = if recent {
        p.recent.iter().take(6).map(|s| s.query.as_str()).collect()
    } else if !edit.changed() {
        p.suggestions.iter().take(8).map(String::as_str).collect()
    } else {
        vec![]
    };
    pick = pick.filter(|&i| i < choices.len());
    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let mut submit = None;
    if (edit.has_focus() || edit.lost_focus()) && !choices.is_empty() {
        if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
            pick = Some(pick.map_or(0, |v| (v + 1) % choices.len()));
        }
        if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
            pick = Some((pick.unwrap_or(0) + choices.len() - 1) % choices.len());
        }
        egui::Popup::from_response(&edit)
            .open(true)
            .width(edit.rect.width().max(180.0))
            .show(|ui| {
                if recent {
                    ui.weak("Recent searches");
                }
                for (i, &choice) in choices.iter().enumerate() {
                    if ui.selectable_label(pick == Some(i), choice).clicked() {
                        submit = Some(choice.to_owned());
                    }
                }
            });
    }
    if Icon::Close.item(ui, "Clear search", 32.0, false, false, !input.is_empty()) {
        input.clear();
        edit.request_focus();
        acts.push(UiAction::EditSearch);
    }
    if Icon::Search.button(ui, "Search") || enter {
        submit = Some(
            pick.filter(|_| enter)
                .map_or(input.trim(), |i| choices[i])
                .to_owned(),
        );
    }
    if Icon::Paste.button(ui, "Paste and open link") {
        acts.push(UiAction::PasteAndOpenLink);
    }
    if let Some(value) = submit.filter(|s| !s.trim().is_empty()) {
        input.clone_from(&value);
        acts.push(UiAction::SubmitSearch(value));
        edit.surrender_focus();
    }
    let focused = edit.has_focus();
    ui.data_mut(|d| {
        if let Some(i) = pick.filter(|_| focused) {
            d.insert_temp(id, i);
        } else {
            d.remove::<usize>(id);
        }
    });
}
