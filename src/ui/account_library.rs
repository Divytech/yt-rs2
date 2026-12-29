//! Google account library — Playlists & Liked videos frontend pages.
//!
//! Connects `Route::AccountPlaylists` and `Route::AccountLikedVideos` to the
//! existing playlist card grid (`discovery.rs`) and Favorites / Watch Later
//! row list (`collections.rs`), preserving strict separation from local
//! collections and exposing zero unsupported remote mutations.

use eframe::egui::{
    self, Color32, CornerRadius, Id, Layout, RichText, ScrollArea, Sense, Stroke, Ui, vec2,
};

use crate::api::{PlaylistEntry, VideoCard};
use crate::thumbs::ThumbCache;

use super::components::CardViewCtx;
use super::design;
use super::helpers::UiAction;

const ACCOUNT_PLAYLISTS_MENU_KEY: &str = "account-playlists";

pub struct AccountPlaylistsPageProps<'a> {
    pub signed_in: bool,
    pub private_mode: bool,
    pub signing_in: bool,
    pub loading: bool,
    pub in_flight: bool,
    pub loaded: bool,
    pub failed: bool,
    pub capped: bool,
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
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(12.0),
                muted,
            );
        }
    }
}

/// Renders `Route::AccountPlaylists` reusing the existing playlist card grid,
/// shimmer skeleton, and read-only card menu (`Open playlist` / `Open in browser`).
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

    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2};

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

        // Signed-out and private states never show Retry or playlist items.
        let private_props = AccountPlaylistsPageProps {
            signed_in: true,
            private_mode: true,
            signing_in: false,
            loading: false,
            in_flight: false,
            loaded: false,
            failed: true,
            capped: false,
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
