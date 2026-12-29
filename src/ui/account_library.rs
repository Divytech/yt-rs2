//! Google account library — Playlists & Liked videos frontend pages and
//! account playlist management dialogs/menus (Create · Add · Remove).
//!
//! Connects `Route::AccountPlaylists` and `Route::AccountLikedVideos` to the
//! existing playlist card grid (`discovery.rs`) and Favorites / Watch Later
//! row list (`collections.rs`), keeping strict separation from local
//! collections.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Id, Layout, RichText, ScrollArea, Sense, Shadow,
    Stroke, Ui, vec2,
};

use crate::api::{PlaylistEntry, PlaylistPrivacy, VideoCard, is_video_id};
use crate::thumbs::ThumbCache;

use super::components::CardViewCtx;
use super::design;
use super::helpers::UiAction;

const ACCOUNT_PLAYLISTS_MENU_KEY: &str = "account-playlists";
const ACCOUNT_LAZY_LOAD_COOLDOWN_SECS: f64 = 2.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountPlaylistCandidate {
    pub playlist_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AccountPlaylistMenuCtx<'a> {
    pub items: &'a [AccountPlaylistCandidate],
    pub in_flight: bool,
    pub loaded: bool,
    pub failed: bool,
    pub dirty: bool,
    pub mutation_in_flight: bool,
    pub account_epoch: u64,
}

pub struct AccountPlaylistsPageProps<'a> {
    pub signed_in: bool,
    pub private_mode: bool,
    pub signing_in: bool,
    pub loading: bool,
    pub in_flight: bool,
    pub loaded: bool,
    pub failed: bool,
    pub capped: bool,
    pub mutation_in_flight: bool,
    pub account_epoch: u64,
    pub entries: &'a [PlaylistEntry],
    pub continuation: Option<&'a str>,
}

pub struct AccountLikedPageProps<'a> {
    pub signed_in: bool,
    pub private_mode: bool,
    pub signing_in: bool,
    pub loading: bool,
    pub in_flight: bool,
    pub loaded: bool,
    pub failed: bool,
    pub capped: bool,
    pub entries: &'a [VideoCard],
    pub continuation: Option<&'a str>,
    pub card_ctx: &'a CardViewCtx<'a>,
}

#[derive(Clone, Debug)]
struct AccountCreateDialogState {
    account_epoch: u64,
    input: String,
    privacy: PlaylistPrivacy,
    error: Option<String>,
    focus_requested: bool,
    opened_at: f64,
    pending: bool,
}

#[derive(Clone, Debug)]
struct AccountRemoveDialogState {
    account_epoch: u64,
    playlist_id: String,
    set_video_id: String,
    video_title: String,
    opened_at: f64,
}

fn create_dialog_id() -> Id {
    Id::unique("account-create-playlist-dialog")
}

fn remove_dialog_id() -> Id {
    Id::unique("account-remove-playlist-item-dialog")
}

fn lazy_load_id() -> Id {
    Id::unique("account-playlists-lazy-load")
}

pub fn clear_account_playlist_dialogs(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<AccountCreateDialogState>(create_dialog_id());
        d.remove::<AccountRemoveDialogState>(remove_dialog_id());
    });
}

pub(super) fn open_account_create_playlist_dialog(ctx: &egui::Context, account_epoch: u64) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        d.insert_temp(
            create_dialog_id(),
            AccountCreateDialogState {
                account_epoch,
                input: String::new(),
                privacy: PlaylistPrivacy::Private,
                error: None,
                focus_requested: false,
                opened_at: now,
                pending: false,
            },
        );
    });
}

pub(super) fn open_account_remove_item_dialog(
    ctx: &egui::Context,
    account_epoch: u64,
    playlist_id: &str,
    set_video_id: &str,
    video_title: &str,
) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        d.insert_temp(
            remove_dialog_id(),
            AccountRemoveDialogState {
                account_epoch,
                playlist_id: playlist_id.to_owned(),
                set_video_id: set_video_id.to_owned(),
                video_title: video_title.to_owned(),
                opened_at: now,
            },
        );
    });
}

fn maybe_request_account_playlists_load(
    ctx: &egui::Context,
    ap: &AccountPlaylistMenuCtx<'_>,
    acts: &mut Vec<UiAction>,
) {
    if (ap.loaded && !ap.dirty) || ap.in_flight || ap.failed {
        return;
    }
    let now = ctx.input(|i| i.time);
    let prev = ctx.data(|d| d.get_temp::<f64>(lazy_load_id()));
    if prev.is_none_or(|at| (now - at).abs() >= ACCOUNT_LAZY_LOAD_COOLDOWN_SECS) {
        ctx.data_mut(|d| d.insert_temp(lazy_load_id(), now));
        acts.push(UiAction::RefreshAccountPlaylists);
    }
}

/// Renders Google account destination rows inside the card context menu
/// (`"Add to playlist"` submenu). Returns `true` when the parent menu should close.
pub(super) fn draw_account_playlist_submenu_items(
    ui: &mut Ui,
    ap: &AccountPlaylistMenuCtx<'_>,
    video_id: &str,
    acts: &mut Vec<UiAction>,
) -> bool {
    let muted = ui.visuals().weak_text_color();
    ui.label(
        RichText::new("GOOGLE ACCOUNT")
            .size(10.0)
            .strong()
            .color(muted),
    );
    if !is_video_id(video_id) {
        return false;
    }
    maybe_request_account_playlists_load(ui.ctx(), ap, acts);
    if ap.in_flight && !ap.loaded {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new("Loading playlists…").size(12.0).color(muted));
        });
        return false;
    }
    if ap.failed && !ap.loaded {
        ui.label(
            RichText::new("Couldn't load account playlists.")
                .size(11.5)
                .color(muted),
        );
        if ui.button("Retry").clicked() {
            acts.push(UiAction::RefreshAccountPlaylists);
        }
        return false;
    }
    if ap.items.is_empty() {
        ui.label(
            RichText::new("No eligible playlists found.")
                .size(11.5)
                .color(muted),
        );
        if ui
            .add_enabled(!ap.in_flight, egui::Button::new("Refresh"))
            .clicked()
        {
            acts.push(UiAction::RefreshAccountPlaylists);
        }
        return false;
    }
    ui.label(
        RichText::new("Edit permission checked by YouTube")
            .size(10.5)
            .color(muted),
    );
    let mut clicked = false;
    let enabled = !ap.mutation_in_flight;
    let mut render_list = |ui: &mut Ui, clicked: &mut bool| {
        for item in ap.items {
            let label = if item.title.trim().is_empty() {
                item.playlist_id.as_str()
            } else {
                item.title.as_str()
            };
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                acts.push(UiAction::AccountAddVideoToPlaylist {
                    playlist_id: item.playlist_id.clone(),
                    video_id: video_id.to_owned(),
                });
                *clicked = true;
            }
        }
    };
    if ap.items.len() > 6 {
        ScrollArea::vertical()
            .id_salt("acct-pl-submenu-scroll")
            .max_height(190.0)
            .show(ui, |ui| render_list(ui, &mut clicked));
    } else {
        render_list(ui, &mut clicked);
    }
    if ap.mutation_in_flight {
        ui.label(RichText::new("Saving…").size(11.0).color(muted));
    }
    clicked
}

/// Renders Google account destination rows inside Watch / Shorts Save popovers.
pub(super) fn draw_account_playlist_pop_items(
    ui: &mut Ui,
    ap: &AccountPlaylistMenuCtx<'_>,
    video_id: &str,
    acts: &mut Vec<UiAction>,
    close: &mut bool,
) {
    if !is_video_id(video_id) {
        return;
    }
    maybe_request_account_playlists_load(ui.ctx(), ap, acts);
    if ap.in_flight && !ap.loaded {
        super::pages::watch_pop_status(ui, "Loading playlists…", false);
        return;
    }
    if ap.failed && !ap.loaded {
        super::pages::watch_pop_status(ui, "Couldn't load account playlists.", false);
        if super::pages::watch_pop_item(ui, "Retry account playlists", false) {
            acts.push(UiAction::RefreshAccountPlaylists);
        }
        return;
    }
    if ap.items.is_empty() {
        super::pages::watch_pop_status(ui, "No eligible playlists found.", false);
        if !ap.in_flight && super::pages::watch_pop_item(ui, "Refresh playlists", false) {
            acts.push(UiAction::RefreshAccountPlaylists);
        }
        return;
    }
    super::pages::watch_pop_status(ui, "Edit permission checked by YouTube", false);
    if ap.mutation_in_flight {
        super::pages::watch_pop_status(ui, "Playlist update in progress…", false);
    }
    let enabled = !ap.mutation_in_flight;
    let mut render_items = |ui: &mut Ui, close: &mut bool| {
        for item in ap.items {
            let title = if item.title.trim().is_empty() {
                item.playlist_id.as_str()
            } else {
                item.title.as_str()
            };
            let label = format!("Add to · {title}");
            if ui
                .add_enabled_ui(enabled, |ui| {
                    super::pages::watch_pop_item(ui, &label, false)
                })
                .inner
            {
                acts.push(UiAction::AccountAddVideoToPlaylist {
                    playlist_id: item.playlist_id.clone(),
                    video_id: video_id.to_owned(),
                });
                *close = true;
            }
        }
    };
    if ap.items.len() > 5 {
        ScrollArea::vertical()
            .id_salt("acct-pl-pop-scroll")
            .max_height(180.0)
            .show(ui, |ui| render_items(ui, close));
    } else {
        render_items(ui, close);
    }
}

fn dialog_button(
    ui: &mut Ui,
    label: &str,
    primary: bool,
    danger: bool,
    enabled: bool,
) -> egui::Response {
    let (bg, fg, stroke) = if primary {
        (
            Color32::from_rgb(0xE8, 0xED, 0xF1),
            Color32::from_rgb(0x1C, 0x22, 0x29),
            Stroke::NONE,
        )
    } else if danger {
        (
            Color32::from_rgb(0x86, 0x27, 0x3F),
            Color32::from_rgb(0xEC, 0xED, 0xF0),
            Stroke::new(1.0, Color32::from_rgb(0xA4, 0x3C, 0x53)),
        )
    } else {
        (
            Color32::from_rgb(0x25, 0x2C, 0x34),
            Color32::from_rgb(0xEC, 0xED, 0xF0),
            Stroke::new(1.0, Color32::from_rgb(0x3A, 0x44, 0x4F)),
        )
    };
    let btn = egui::Button::new(RichText::new(label).size(13.0).color(fg))
        .fill(bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(9))
        .min_size(vec2(76.0, 34.0));
    ui.add_enabled(enabled, btn)
}

fn dialog_enter_t(ctx: &egui::Context, opened_at: f64) -> f32 {
    if ctx.global_style().animation_time == 0.0 {
        return 1.0;
    }
    let now = ctx.input(|i| i.time);
    let elapsed = (now - opened_at).max(0.0);
    if elapsed < 0.16 {
        ctx.request_repaint();
        design::ease_out_cubic((elapsed / 0.16) as f32)
    } else {
        1.0
    }
}

fn draw_account_create_playlist_dialog(
    ctx: &egui::Context,
    props: &AccountPlaylistsPageProps<'_>,
    acts: &mut Vec<UiAction>,
) {
    let Some(mut dlg) = ctx.data(|d| d.get_temp::<AccountCreateDialogState>(create_dialog_id()))
    else {
        return;
    };
    if !props.signed_in || props.private_mode || dlg.account_epoch != props.account_epoch {
        ctx.data_mut(|d| d.remove::<AccountCreateDialogState>(create_dialog_id()));
        return;
    }
    if dlg.pending && !props.mutation_in_flight {
        ctx.data_mut(|d| d.remove::<AccountCreateDialogState>(create_dialog_id()));
        return;
    }
    if !dlg.pending && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<AccountCreateDialogState>(create_dialog_id()));
        return;
    }

    let enter_t = dialog_enter_t(ctx, dlg.opened_at);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let dlg_w = design::PLAYLIST_DIALOG_W.min((screen.width() - 32.0).max(260.0));
    let text_col = Color32::from_rgb(0xEC, 0xED, 0xF0);
    let muted_col = Color32::from_rgb(0xA4, 0xAF, 0xBA);
    let input_bg = Color32::from_rgb(0x20, 0x26, 0x2D);
    let input_stroke = Color32::from_rgb(0x41, 0x4D, 0x5A);

    let mut close_dialog = false;
    let mut submitted = false;
    let in_flight = dlg.pending || props.mutation_in_flight;

    egui::Area::new(Id::unique("account-create-playlist-backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, fade(Color32::from_black_alpha(136)));
            if resp.clicked() && !in_flight {
                close_dialog = true;
            }
        });

    let center_y = screen.center().y - (1.0 - enter_t) * 5.0;
    egui::Area::new(Id::unique("account-create-playlist-card"))
        .order(egui::Order::Foreground)
        .anchor(
            Align2::CENTER_CENTER,
            vec2(0.0, center_y - screen.center().y),
        )
        .show(ctx, |ui| {
            ui.set_width(dlg_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            egui::Frame::NONE
                .fill(fade(design::shell_popup_bg()))
                .stroke(Stroke::new(1.0, fade(design::MENU_BORDER)))
                .corner_radius(CornerRadius::same(design::PLAYLIST_DIALOG_RADIUS as u8))
                .shadow(Shadow {
                    offset: [0, 18],
                    blur: 52,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(170)),
                })
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    let iw = dlg_w - 40.0;
                    ui.set_width(iw);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Create playlist")
                                .size(18.0)
                                .strong()
                                .color(text_col),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let close_btn =
                                egui::Button::new(RichText::new("×").size(18.0).color(muted_col))
                                    .frame(false)
                                    .min_size(vec2(28.0, 28.0));
                            if ui
                                .add_enabled(!in_flight, close_btn)
                                .on_hover_text("Close")
                                .clicked()
                            {
                                close_dialog = true;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    ui.label(RichText::new("Name").size(12.5).color(muted_col));
                    ui.add_space(6.0);
                    let input_id = Id::unique("account-create-playlist-name-input");
                    let (in_rect, _) = ui.allocate_exact_size(vec2(iw, 38.0), Sense::hover());
                    ui.painter()
                        .rect_filled(in_rect, CornerRadius::same(8), input_bg);
                    ui.painter().rect_stroke(
                        in_rect,
                        CornerRadius::same(8),
                        Stroke::new(1.0, input_stroke),
                        egui::StrokeKind::Inside,
                    );
                    let inner_r = in_rect.shrink2(vec2(10.0, 6.0));
                    let edit = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(inner_r), |ui| {
                            let r = ui.add_enabled(
                                !in_flight,
                                egui::TextEdit::singleline(&mut dlg.input)
                                    .id(input_id)
                                    .desired_width(inner_r.width())
                                    .char_limit(150)
                                    .frame(egui::Frame::NONE)
                                    .text_color(text_col)
                                    .hint_text("Playlist name"),
                            );
                            if !dlg.focus_requested {
                                r.request_focus();
                                dlg.focus_requested = true;
                            }
                            r
                        })
                        .inner;
                    if edit.changed() {
                        dlg.error = None;
                    }
                    if !in_flight && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submitted = true;
                    }
                    ui.add_space(12.0);
                    ui.label(RichText::new("Privacy").size(12.5).color(muted_col));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let opt_w = ((iw - 12.0) / 3.0).max(70.0);
                        for (privacy, label) in [
                            (PlaylistPrivacy::Private, "Private"),
                            (PlaylistPrivacy::Unlisted, "Unlisted"),
                            (PlaylistPrivacy::Public, "Public"),
                        ] {
                            let selected = dlg.privacy == privacy;
                            let (bg, fg, stroke) = if selected {
                                (
                                    Color32::from_rgb(0x36, 0x3F, 0x4B),
                                    text_col,
                                    Stroke::new(1.0, Color32::from_rgb(0x78, 0x86, 0x97)),
                                )
                            } else {
                                (input_bg, muted_col, Stroke::new(1.0, input_stroke))
                            };
                            let btn = egui::Button::new(RichText::new(label).size(12.5).color(fg))
                                .fill(bg)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(8))
                                .min_size(vec2(opt_w, 32.0));
                            if ui.add_enabled(!in_flight, btn).clicked() {
                                dlg.privacy = privacy;
                            }
                        }
                    });

                    if let Some(err) = &dlg.error {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(err)
                                .size(12.0)
                                .color(Color32::from_rgb(0xFF, 0xA4, 0xB8)),
                        );
                    }
                    if in_flight {
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Creating playlist…")
                                    .size(12.0)
                                    .color(muted_col),
                            );
                        });
                    }
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            let create_lbl = if in_flight { "Creating…" } else { "Create" };
                            if dialog_button(ui, create_lbl, true, false, !in_flight).clicked() {
                                submitted = true;
                            }
                            if dialog_button(ui, "Cancel", false, false, !in_flight).clicked() {
                                close_dialog = true;
                            }
                        });
                    });
                });
        });

    if submitted && !in_flight {
        let trimmed = dlg.input.trim();
        if trimmed.is_empty() {
            dlg.error = Some("Enter a playlist name.".to_owned());
            ctx.request_repaint();
        } else if trimmed.chars().count() > 150 {
            dlg.error = Some("Playlist name must be 150 characters or fewer.".to_owned());
            ctx.request_repaint();
        } else {
            dlg.error = None;
            dlg.pending = true;
            acts.push(UiAction::AccountCreatePlaylist {
                title: trimmed.to_owned(),
                privacy: dlg.privacy,
            });
            ctx.request_repaint();
        }
    }

    if close_dialog {
        ctx.data_mut(|d| d.remove::<AccountCreateDialogState>(create_dialog_id()));
    } else {
        ctx.data_mut(|d| d.insert_temp(create_dialog_id(), dlg));
    }
}

/// Renders the confirmation modal for removing one specific playlist occurrence
/// (`set_video_id`) from a Google account playlist.
pub(super) fn draw_account_remove_item_dialog(
    ctx: &egui::Context,
    card_ctx: &CardViewCtx<'_>,
    acts: &mut Vec<UiAction>,
) {
    let Some(dlg) = ctx.data(|d| d.get_temp::<AccountRemoveDialogState>(remove_dialog_id())) else {
        return;
    };
    let Some(ap) = card_ctx.account_playlists else {
        ctx.data_mut(|d| d.remove::<AccountRemoveDialogState>(remove_dialog_id()));
        return;
    };
    if dlg.account_epoch != ap.account_epoch {
        ctx.data_mut(|d| d.remove::<AccountRemoveDialogState>(remove_dialog_id()));
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<AccountRemoveDialogState>(remove_dialog_id()));
        return;
    }

    let enter_t = dialog_enter_t(ctx, dlg.opened_at);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let dlg_w = design::PLAYLIST_DIALOG_W.min((screen.width() - 32.0).max(260.0));
    let text_col = Color32::from_rgb(0xEC, 0xED, 0xF0);
    let muted_col = Color32::from_rgb(0xA4, 0xAF, 0xBA);
    let mut close_dialog = false;

    egui::Area::new(Id::unique("account-remove-item-backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, fade(Color32::from_black_alpha(136)));
            if resp.clicked() {
                close_dialog = true;
            }
        });

    let center_y = screen.center().y - (1.0 - enter_t) * 5.0;
    egui::Area::new(Id::unique("account-remove-item-card"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, center_y - screen.center().y))
        .show(ctx, |ui| {
            ui.set_width(dlg_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            egui::Frame::NONE
                .fill(fade(design::shell_popup_bg()))
                .stroke(Stroke::new(1.0, fade(design::MENU_BORDER)))
                .corner_radius(CornerRadius::same(design::PLAYLIST_DIALOG_RADIUS as u8))
                .shadow(Shadow {
                    offset: [0, 18],
                    blur: 52,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(170)),
                })
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    let iw = dlg_w - 40.0;
                    ui.set_width(iw);
                    ui.label(
                        RichText::new("Remove from playlist?")
                            .size(18.0)
                            .strong()
                            .color(text_col),
                    );
                    ui.add_space(10.0);
                    let title = if dlg.video_title.trim().is_empty() {
                        "this video"
                    } else {
                        dlg.video_title.as_str()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "Remove only this occurrence of “{title}” from your Google account playlist?"
                            ))
                            .size(13.0)
                            .color(muted_col),
                        )
                        .wrap()
                        .selectable(false),
                    );
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            let rm_btn =
                                dialog_button(ui, "Remove", false, true, !ap.mutation_in_flight);
                            if rm_btn.clicked() {
                                acts.push(UiAction::AccountRemovePlaylistItem {
                                    playlist_id: dlg.playlist_id.clone(),
                                    set_video_id: dlg.set_video_id.clone(),
                                });
                                close_dialog = true;
                            }
                            if dialog_button(ui, "Cancel", false, false, true).clicked() {
                                close_dialog = true;
                            }
                        });
                    });
                });
        });

    if close_dialog {
        ctx.data_mut(|d| d.remove::<AccountRemoveDialogState>(remove_dialog_id()));
    }
}

fn playlist_count_subtitle(count: usize, loaded: bool) -> String {
    if !loaded {
        "Playlists saved to your Google account".to_owned()
    } else if count == 1 {
        "1 playlist · Google account".to_owned()
    } else {
        format!("{count} playlists · Google account")
    }
}

fn playlists_state_card(
    ui: &mut Ui,
    title: &str,
    body: &str,
    button_label: Option<&str>,
    spinning: bool,
    action: Option<UiAction>,
    acts: &mut Vec<UiAction>,
) {
    let (fill, stroke_col, weak) = {
        let visuals = ui.visuals();
        (
            visuals.faint_bg_color,
            visuals.window_stroke.color,
            visuals.weak_text_color(),
        )
    };
    egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke_col))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(24, 34))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(title).size(17.0).strong());
                ui.add_space(4.0);
                ui.label(RichText::new(body).size(13.0).color(weak));
                if spinning {
                    ui.add_space(12.0);
                    ui.spinner();
                } else if let (Some(label), Some(act)) = (button_label, action) {
                    ui.add_space(14.0);
                    let btn = egui::Button::new(RichText::new(label).size(13.0))
                        .corner_radius(CornerRadius::same(9))
                        .min_size(vec2(96.0, design::COLLECTION_BTN_H));
                    if ui.add(btn).clicked() {
                        acts.push(act);
                    }
                }
            });
        });
}

fn draw_playlists_footer(
    ui: &mut Ui,
    width: f32,
    loading_more: bool,
    failed_more: bool,
    capped: bool,
    exhausted: bool,
    acts: &mut Vec<UiAction>,
) {
    let muted = ui.visuals().weak_text_color();
    if loading_more {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
        if ui.is_rect_visible(rect) {
            let mut fui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
            );
            fui.horizontal(|ui| {
                ui.spinner();
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Loading more playlists…")
                        .size(12.0)
                        .color(muted),
                );
            });
        }
    } else if failed_more {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
        if ui.is_rect_visible(rect) {
            let mut fui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
            );
            fui.horizontal(|ui| {
                ui.label(
                    RichText::new("Couldn't load more playlists.")
                        .size(12.0)
                        .color(muted),
                );
                ui.add_space(8.0);
                if ui.small_button("Retry").clicked() {
                    acts.push(UiAction::RetryAccountPlaylists);
                }
            });
        }
    } else if capped || exhausted {
        let text = if capped {
            "Showing the first 512 playlists."
        } else {
            "End of list"
        };
        let (rect, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
        if ui.is_rect_visible(rect) {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(12.0),
                muted,
            );
        }
    }
}

/// Renders `Route::AccountPlaylists` reusing the existing playlist card grid,
/// shimmer skeleton, read-only card menu, Refresh button, and Create dialog.
pub fn account_playlists_page(
    ui: &mut Ui,
    props: &AccountPlaylistsPageProps<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let appear = design::timed_appear(
        ui,
        Id::unique("account-playlists-appear"),
        design::COLLECTION_APPEAR_SECS,
    );
    if appear < 1.0 {
        ui.set_opacity(appear);
    }

    let avail_w = ui.available_width().max(180.0);
    let pad_x = if avail_w <= 620.0 {
        6.0
    } else if avail_w <= 1100.0 {
        16.0
    } else {
        24.0
    };
    let text_col = if ui.visuals().dark_mode {
        Color32::from_rgb(0xEC, 0xED, 0xF0)
    } else {
        Color32::from_rgb(0x16, 0x18, 0x1D)
    };
    let muted_col = ui.visuals().weak_text_color();

    let scroll = ScrollArea::vertical()
        .id_salt("account-playlists-scroll")
        .auto_shrink([false, false]);
    let out = scroll.show(ui, |ui| {
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: pad_x as i8,
                right: pad_x as i8,
                top: 8,
                bottom: 24,
            })
            .show(ui, |ui| {
                let inner_w = ui.available_width().max(150.0);
                ui.set_width(inner_w);

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(
                            RichText::new("Playlists")
                                .size(design::HISTORY_PAGE_TITLE_SIZE)
                                .strong()
                                .color(text_col),
                        );
                        ui.label(
                            RichText::new(playlist_count_subtitle(
                                props.entries.len(),
                                props.loaded && props.signed_in && !props.private_mode,
                            ))
                            .size(design::PLAYLIST_META_SIZE)
                            .color(muted_col),
                        );
                    });
                    if props.signed_in && !props.private_mode {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let create_btn =
                                egui::Button::new(RichText::new("Create playlist").size(13.0))
                                    .corner_radius(CornerRadius::same(9))
                                    .min_size(vec2(118.0, design::COLLECTION_BTN_H));
                            if ui
                                .add_enabled(!props.mutation_in_flight, create_btn)
                                .clicked()
                            {
                                open_account_create_playlist_dialog(ui.ctx(), props.account_epoch);
                            }
                            let refresh_btn =
                                egui::Button::new(RichText::new("Refresh").size(13.0))
                                    .corner_radius(CornerRadius::same(9))
                                    .min_size(vec2(76.0, design::COLLECTION_BTN_H));
                            if ui.add_enabled(!props.in_flight, refresh_btn).clicked() {
                                acts.push(UiAction::RefreshAccountPlaylists);
                            }
                        });
                    }
                });
                ui.add_space(18.0);

                if props.private_mode {
                    playlists_state_card(
                        ui,
                        "Unavailable in private session",
                        "Exit private session to view your Google account's playlists.",
                        None,
                        false,
                        None,
                        acts,
                    );
                    return;
                }
                if !props.signed_in {
                    let (btn, act) = if props.signing_in {
                        (None, None)
                    } else {
                        (Some("Sign in with Google"), Some(UiAction::SignIn))
                    };
                    playlists_state_card(
                        ui,
                        "Sign in to view Playlists",
                        "Your local Playlists remain available without signing in.",
                        btn,
                        props.signing_in,
                        act,
                        acts,
                    );
                    return;
                }
                if props.loading && props.entries.is_empty() {
                    super::discovery::draw_account_playlists_skeleton(ui, inner_w, 2);
                    return;
                }
                if props.failed && !props.loaded {
                    playlists_state_card(
                        ui,
                        "Unable to load Playlists",
                        "Check your connection and try again.",
                        Some("Retry"),
                        false,
                        Some(UiAction::RetryAccountPlaylists),
                        acts,
                    );
                    return;
                }
                if props.entries.is_empty() {
                    playlists_state_card(
                        ui,
                        "No playlists yet",
                        "Playlists on your Google account will appear here.",
                        None,
                        false,
                        None,
                        acts,
                    );
                    return;
                }

                super::discovery::draw_account_playlists_grid(
                    ui,
                    ACCOUNT_PLAYLISTS_MENU_KEY,
                    props.entries,
                    thumbs,
                    acts,
                );
                draw_playlists_footer(
                    ui,
                    inner_w,
                    props.in_flight && props.loaded,
                    props.failed && props.loaded,
                    props.capped,
                    props.continuation.is_none(),
                    acts,
                );
            });
    });

    if props.signed_in && !props.private_mode {
        super::discovery::draw_account_playlists_menu(ui, ACCOUNT_PLAYLISTS_MENU_KEY, acts);
        draw_account_create_playlist_dialog(ui.ctx(), props, acts);
        let offset_y = out.state.clamped_offset().y;
        let remaining = out.content_size.y - (offset_y + out.inner_rect.height());
        if let Some(tok) = props.continuation
            && props.loaded
            && !props.failed
            && !props.capped
            && !props.loading
            && !props.in_flight
            && !props.entries.is_empty()
            && remaining <= design::COLLECTION_AUTO_LOAD_PX
        {
            let auto_id = Id::unique("account-playlists-auto-load");
            let now = ui.input(|i| i.time);
            let prev = ui.ctx().data(|d| d.get_temp::<(String, f64)>(auto_id));
            let cooled_down = prev
                .as_ref()
                .is_none_or(|(last, at)| last != tok || (now - *at) >= 2.0);
            if cooled_down {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(auto_id, (tok.to_owned(), now)));
                acts.push(UiAction::LoadMoreAccountPlaylists);
            }
        }
    } else {
        clear_account_playlist_dialogs(ui.ctx());
    }
}

/// Renders `Route::AccountLikedVideos` reusing the existing Favorites / Watch
/// Later list design (virtualized rows, thumbnails, badges, and safe local card menu).
pub fn account_liked_page(
    ui: &mut Ui,
    props: &AccountLikedPageProps<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    super::collections::draw_account_liked_page(
        ui,
        props.signed_in,
        props.private_mode,
        props.signing_in,
        props.loading,
        props.in_flight,
        props.loaded,
        props.failed,
        props.capped,
        props.entries,
        props.continuation,
        props.card_ctx,
        thumbs,
        acts,
    );
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2};

    use super::*;
    use crate::api::{DiscoveryLink, RemoteTarget};

    fn center_for_label(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
        out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes.iter().find_map(|(_, n)| {
                (n.label() == Some(label) || n.value() == Some(label))
                    .then_some(n.bounds()?)
                    .map(|b| pos2(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32))
            })
        })
    }

    fn all_text(out: &egui::FullOutput) -> Vec<String> {
        out.shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect()
    }

    fn click_at(ctx: &egui::Context, screen: Rect, pos: Pos2, mut draw: impl FnMut(&mut Ui)) {
        for (time, events) in [
            (
                1.05,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
            ),
            (
                1.10,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            ),
        ] {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                &mut draw,
            );
            out.textures_delta.clear();
        }
    }

    #[test]
    fn account_playlists_page_states_cards_and_auto_load() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0));
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut acts = Vec::new();

        // Signed-out and private states never show Retry, Create, or playlist items.
        let private_props = AccountPlaylistsPageProps {
            signed_in: true,
            private_mode: true,
            signing_in: false,
            loading: false,
            in_flight: false,
            loaded: false,
            failed: true,
            capped: false,
            mutation_in_flight: false,
            account_epoch: 1,
            entries: &[],
            continuation: None,
        };
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| account_playlists_page(ui, &private_props, &mut thumbs, &mut acts),
        );
        out.textures_delta.clear();
        assert!(all_text(&out).iter().any(|t| t.contains("private session")));
        assert!(center_for_label(&out, "Retry").is_none());
        assert!(center_for_label(&out, "Create playlist").is_none());

        // Initial failure renders Retry action.
        let fail_props = AccountPlaylistsPageProps {
            signed_in: true,
            private_mode: false,
            signing_in: false,
            loading: false,
            in_flight: false,
            loaded: false,
            failed: true,
            capped: false,
            mutation_in_flight: false,
            account_epoch: 1,
            entries: &[],
            continuation: None,
        };
        let mut fail_out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| account_playlists_page(ui, &fail_props, &mut thumbs, &mut acts),
        );
        let retry_pos = center_for_label(&fail_out, "Retry").expect("Retry button missing");
        fail_out.textures_delta.clear();
        click_at(&ctx, screen, retry_pos, |ui| {
            account_playlists_page(ui, &fail_props, &mut thumbs, &mut acts);
        });
        assert_eq!(acts, vec![UiAction::RetryAccountPlaylists]);
        acts.clear();

        // Settled entries render Mix metadata, emit OpenRemote, and auto-load when near bottom.
        let entries = vec![PlaylistEntry {
            link: DiscoveryLink {
                title: "Private Favorites Mix".into(),
                target: RemoteTarget::Playlist("PLPRIVATE01".into()),
                owner: "You".into(),
                video_count: "12 videos".into(),
                thumb_url: String::new(),
            },
            is_mix: true,
        }];
        let loaded_props = AccountPlaylistsPageProps {
            signed_in: true,
            private_mode: false,
            signing_in: false,
            loading: false,
            in_flight: false,
            loaded: true,
            failed: false,
            capped: false,
            mutation_in_flight: false,
            account_epoch: 1,
            entries: &entries,
            continuation: Some("tok-page-2"),
        };
        let mut list_out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(2.0),
                ..Default::default()
            },
            |ui| account_playlists_page(ui, &loaded_props, &mut thumbs, &mut acts),
        );
        let texts = all_text(&list_out);
        assert!(texts.iter().any(|t| t.contains("Private Favorites Mix")));
        assert!(texts.iter().any(|t| t.contains("12 videos · You · Mix")));
        assert!(
            acts.contains(&UiAction::LoadMoreAccountPlaylists),
            "short page with continuation should auto-request next page"
        );
        acts.clear();
        let open_pos = center_for_label(&list_out, "Open Private Favorites Mix")
            .expect("playlist card click target missing");
        list_out.textures_delta.clear();
        click_at(&ctx, screen, open_pos, |ui| {
            account_playlists_page(ui, &loaded_props, &mut thumbs, &mut acts);
        });
        assert!(acts.contains(&UiAction::OpenRemote(RemoteTarget::Playlist(
            "PLPRIVATE01".into()
        ))));
    }

    #[test]
    fn create_dialog_defaults_private_validates_and_clears_on_epoch_change() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0));
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut acts = Vec::new();
        let props = AccountPlaylistsPageProps {
            signed_in: true,
            private_mode: false,
            signing_in: false,
            loading: false,
            in_flight: false,
            loaded: true,
            failed: false,
            capped: false,
            mutation_in_flight: false,
            account_epoch: 5,
            entries: &[],
            continuation: None,
        };

        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| account_playlists_page(ui, &props, &mut thumbs, &mut acts),
        );
        let create_pos =
            center_for_label(&out, "Create playlist").expect("Create playlist button missing");
        out.textures_delta.clear();
        click_at(&ctx, screen, create_pos, |ui| {
            account_playlists_page(ui, &props, &mut thumbs, &mut acts);
        });

        let dlg = ctx
            .data(|d| d.get_temp::<AccountCreateDialogState>(create_dialog_id()))
            .expect("create dialog should open");
        assert_eq!(dlg.privacy, PlaylistPrivacy::Private);

        // Blank submit validates locally without emitting AccountCreatePlaylist.
        let mut o2 = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(1.2),
                events: vec![Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| account_playlists_page(ui, &props, &mut thumbs, &mut acts),
        );
        o2.textures_delta.clear();
        // Validation error is stored after the Area renders and drawn on the next frame.
        let mut o2b = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(1.25),
                ..Default::default()
            },
            |ui| account_playlists_page(ui, &props, &mut thumbs, &mut acts),
        );
        o2b.textures_delta.clear();
        assert!(
            all_text(&o2b)
                .iter()
                .any(|t| t.contains("Enter a playlist name."))
        );
        assert!(acts.is_empty());

        // Account change invalidates and closes the open dialog.
        let switched = AccountPlaylistsPageProps {
            account_epoch: 6,
            ..props
        };
        let mut o3 = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(1.4),
                ..Default::default()
            },
            |ui| account_playlists_page(ui, &switched, &mut thumbs, &mut acts),
        );
        o3.textures_delta.clear();
        assert!(
            ctx.data(|d| d.get_temp::<AccountCreateDialogState>(create_dialog_id()))
                .is_none()
        );
    }

    #[test]
    fn remove_confirm_dialog_dispatches_single_occurrence_and_account_menu_lazy_loads_once() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0));
        let mut acts = Vec::new();
        let ap = AccountPlaylistMenuCtx {
            items: &[],
            in_flight: false,
            loaded: false,
            failed: false,
            dirty: false,
            mutation_in_flight: false,
            account_epoch: 2,
        };
        let card_ctx = CardViewCtx {
            account_playlists: Some(&ap),
            signed_in: true,
            ..Default::default()
        };

        // Opening the account submenu twice in quick succession requests load only once.
        for t in [1.0, 1.1] {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    time: Some(t),
                    ..Default::default()
                },
                |ui| {
                    let _ = draw_account_playlist_submenu_items(ui, &ap, "dQw4w9WgXcQ", &mut acts);
                },
            );
            out.textures_delta.clear();
        }
        assert_eq!(acts, vec![UiAction::RefreshAccountPlaylists]);
        acts.clear();

        // Confirming removal dispatches the exact set_video_id.
        open_account_remove_item_dialog(&ctx, 2, "PLTEST12345", "SETVID_OCC_2", "Demo Video");
        let mut out1 = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(1.5),
                ..Default::default()
            },
            |ui| {
                draw_account_remove_item_dialog(ui.ctx(), &card_ctx, &mut acts);
            },
        );
        out1.textures_delta.clear();
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(1.55),
                ..Default::default()
            },
            |ui| {
                draw_account_remove_item_dialog(ui.ctx(), &card_ctx, &mut acts);
            },
        );
        let rm_pos = center_for_label(&out, "Remove");
        out.textures_delta.clear();
        let rm_pos = rm_pos.expect("Remove button missing");
        click_at(&ctx, screen, rm_pos, |ui| {
            draw_account_remove_item_dialog(ui.ctx(), &card_ctx, &mut acts);
        });
        assert_eq!(
            acts,
            vec![UiAction::AccountRemovePlaylistItem {
                playlist_id: "PLTEST12345".into(),
                set_video_id: "SETVID_OCC_2".into(),
            }]
        );
    }

    #[test]
    fn account_liked_page_preserves_repeats_routes_watch_and_auto_loads() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0));
        let watched = HashSet::new();
        let card_ctx = CardViewCtx {
            playlists: &[],
            watched_ids: &watched,
            signed_in: true,
            remote_playlist_id: None,
            account_playlists: None,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut acts = Vec::new();

        // Repeated entries keep unique widget IDs and Short renders its badge.
        let entries = vec![
            VideoCard {
                id: "VIDNORMAL01".into(),
                title: "First Liked".into(),
                channel: "Channel A".into(),
                duration: "10:00".into(),
                ..Default::default()
            },
            VideoCard {
                id: "VIDNORMAL01".into(),
                title: "First Liked".into(),
                channel: "Channel A".into(),
                duration: "10:00".into(),
                ..Default::default()
            },
            VideoCard {
                id: "SHORTLIKE01".into(),
                title: "Liked Short".into(),
                channel: "Channel B".into(),
                is_short: true,
                ..Default::default()
            },
        ];
        let props = AccountLikedPageProps {
            signed_in: true,
            private_mode: false,
            signing_in: false,
            loading: false,
            in_flight: false,
            loaded: true,
            failed: false,
            capped: false,
            entries: &entries,
            continuation: Some("tok-liked-2"),
            card_ctx: &card_ctx,
        };
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| account_liked_page(ui, &props, &mut thumbs, &mut acts),
        );
        let texts = all_text(&out);
        assert!(texts.iter().any(|t| t.contains("Liked videos")));
        assert!(texts.iter().any(|t| t.contains("Liked Short")));
        assert!(texts.iter().any(|t| t == "SHORT"));
        assert!(acts.contains(&UiAction::LoadMoreAccountLikedVideos));
        acts.clear();

        let short_pos =
            center_for_label(&out, "Open Liked Short").expect("Short row target missing");
        out.textures_delta.clear();
        click_at(&ctx, screen, short_pos, |ui| {
            account_liked_page(ui, &props, &mut thumbs, &mut acts);
        });
        assert!(acts.contains(&UiAction::OpenWatch("SHORTLIKE01".into())));
    }
}
