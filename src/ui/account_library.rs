//! Google account library — state-honest placeholder surfaces.
//!
//! Backend-phase rendering for `Route::AccountPlaylists` /
//! `Route::AccountLikedVideos` (see `docs/ACCOUNT_LIBRARY_BACKEND_HANDOFF.md`):
//! the loading, empty, failed/retry and unavailable states render as honest
//! centered surfaces (the same state contract as the dedicated Shorts feed's
//! placeholder page), and settled content renders as a minimal navigable
//! list — playlist rows open the existing playlist-detail functionality
//! (`UiAction::OpenRemote(RemoteTarget::Playlist(id))`), liked rows open the
//! existing Watch / Shorts players (`UiAction::OpenWatch(id)` — a liked
//! Short routes to the immersive Shorts player with the liked list as its
//! player context, classified structurally by upstream metadata).
//!
//! This is deliberately NOT the designed page: the frontend phase replaces
//! these surfaces with the real renderer. No sidebar enabling, no playlist
//! page redesign, no local library changes.

use eframe::egui::{Align, Button, Color32, Layout, RichText, ScrollArea, Sense, TextWrapMode, Ui};

use crate::api::{PlaylistEntry, VideoCard};
use crate::ui::UiAction;

/// The honest state surface shared by both account-library routes.
enum AccountLibrarySurface {
    /// The initial page is in flight.
    Loading,
    /// The last step failed (Retry re-arms the same genuine step).
    Failed,
    /// No account session / private session: the honest unavailable state
    /// (no credentialed request is ever made).
    Unavailable,
    /// Settled with genuinely no content (an empty account).
    Empty,
}

fn surface(
    loading: bool,
    failed: bool,
    unavailable: bool,
    loaded: bool,
    has_content: bool,
) -> AccountLibrarySurface {
    if loading {
        AccountLibrarySurface::Loading
    } else if unavailable {
        AccountLibrarySurface::Unavailable
    } else if failed && !loaded {
        AccountLibrarySurface::Failed
    } else if loaded && !has_content {
        AccountLibrarySurface::Empty
    } else if failed {
        // Content settled earlier; the failed step is a pagination failure —
        // the list stays and the renderer's retry affordance re-arms it.
        AccountLibrarySurface::Failed
    } else {
        AccountLibrarySurface::Empty
    }
}

/// Renders one centered state surface (spinner / retry / unavailable / empty).
fn state_view(
    ui: &mut Ui,
    state: AccountLibrarySurface,
    empty_label: &str,
    retry: UiAction,
    acts: &mut Vec<UiAction>,
) {
    let avail = ui.available_rect_before_wrap();
    ui.allocate_exact_size(avail.size(), Sense::hover());
    ui.scope_builder(
        eframe::egui::UiBuilder::new()
            .max_rect(avail)
            .layout(Layout::top_down(Align::Center)),
        |ui| {
            ui.add_space((avail.height() * 0.5 - 38.0).max(0.0));
            match state {
                AccountLibrarySurface::Loading => {
                    ui.spinner();
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Loading…")
                            .size(14.0)
                            .color(Color32::from_rgba_unmultiplied(240, 242, 246, 215)),
                    );
                }
                AccountLibrarySurface::Failed => {
                    ui.label(
                        RichText::new("Unable to load this list")
                            .size(15.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.add_space(10.0);
                    if ui.button("Retry").clicked() {
                        acts.push(retry);
                    }
                }
                AccountLibrarySurface::Unavailable => {
                    ui.label(
                        RichText::new("Sign in with a Google account to use this list.")
                            .size(14.0)
                            .color(Color32::from_rgba_unmultiplied(220, 224, 232, 215)),
                    );
                }
                AccountLibrarySurface::Empty => {
                    ui.label(
                        RichText::new(empty_label)
                            .size(14.0)
                            .color(Color32::from_rgba_unmultiplied(220, 224, 232, 215)),
                    );
                }
            }
        },
    );
}

/// `Route::AccountPlaylists` surface: the playlists session's honest states,
/// or the minimal navigable list of the account's playlists (each row opens
/// the existing playlist-detail functionality unchanged).
pub fn account_playlists_state_view(
    ui: &mut Ui,
    loading: bool,
    failed: bool,
    unavailable: bool,
    loaded: bool,
    entries: &[PlaylistEntry],
    acts: &mut Vec<UiAction>,
) {
    let has_content = loaded && !entries.is_empty();
    if !has_content {
        let state = surface(loading, failed, unavailable, loaded, has_content);
        state_view(
            ui,
            state,
            "No playlists yet.",
            UiAction::RetryAccountPlaylists,
            acts,
        );
        return;
    }
    ScrollArea::vertical()
        .id_salt("account-playlists-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(10.0);
            for entry in entries {
                let label = if entry.link.video_count.is_empty() {
                    format!("{}  ·  {}", entry.link.title, entry.link.owner)
                        .trim_end_matches("  ·  ")
                        .to_owned()
                } else {
                    format!(
                        "{}  ·  {}  ·  {}",
                        entry.link.title, entry.link.video_count, entry.link.owner
                    )
                    .trim_end_matches("  ·  ")
                    .to_owned()
                };
                let label = if entry.is_mix {
                    format!("{label}  ·  Mix")
                } else {
                    label
                };
                let width = ui.available_size().x;
                if ui
                    .add_sized(
                        [width, 26.0],
                        Button::new(RichText::new(label).size(13.0))
                            .wrap_mode(TextWrapMode::Truncate),
                    )
                    .clicked()
                {
                    acts.push(UiAction::OpenRemote(entry.link.target.clone()));
                }
            }
            ui.add_space(10.0);
        });
}

/// `Route::AccountLikedVideos` surface: the liked session's honest states, or
/// the minimal navigable list (each row opens the existing Watch player; a
/// liked Short opens the immersive Shorts player with the liked list as its
/// context — structural upstream classification).
pub fn account_liked_state_view(
    ui: &mut Ui,
    loading: bool,
    failed: bool,
    unavailable: bool,
    loaded: bool,
    entries: &[VideoCard],
    acts: &mut Vec<UiAction>,
) {
    let has_content = loaded && !entries.is_empty();
    if !has_content {
        let state = surface(loading, failed, unavailable, loaded, has_content);
        state_view(
            ui,
            state,
            "No liked videos yet.",
            UiAction::RetryAccountLikedVideos,
            acts,
        );
        return;
    }
    ScrollArea::vertical()
        .id_salt("account-liked-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(10.0);
            for card in entries {
                let meta = [&card.channel, &card.duration]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.as_str())
                    .collect::<Vec<&str>>()
                    .join("  ·  ");
                let label = if meta.is_empty() {
                    card.title.clone()
                } else {
                    format!("{}  ·  {}", card.title, meta)
                };
                let label = if card.is_short {
                    format!("{label}  ·  Short")
                } else if card.unavailable {
                    format!("{label}  ·  Unavailable")
                } else {
                    label
                };
                let width = ui.available_size().x;
                if ui
                    .add_sized(
                        [width, 26.0],
                        Button::new(RichText::new(label).size(13.0))
                            .wrap_mode(TextWrapMode::Truncate),
                    )
                    .clicked()
                {
                    // The same action every grid uses: `open_watch` routes a
                    // structurally-classified Short to the immersive player
                    // with this list as its player context.
                    acts.push(UiAction::OpenWatch(card.id.clone()));
                }
            }
            ui.add_space(10.0);
        });
}
