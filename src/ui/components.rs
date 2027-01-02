use std::collections::HashSet;
use std::time::Duration;

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, vec2,
};

use crate::api::{
    Chapter, DiscoveryLink, FeedEntry, RemoteTarget, RichToken, VideoCard, parse_rich_tokens,
};
use crate::storage::{CollectionKind, CollectionSummary};
use crate::thumbs::ThumbCache;

use super::helpers::UiAction;

pub struct CardViewCtx<'a> {
    pub playlists: &'a [CollectionSummary],
    pub watched_ids: &'a HashSet<String>,
    pub signed_in: bool,
    pub remote_playlist_id: Option<&'a str>,
    pub account_playlists: Option<&'a super::account_library::AccountPlaylistMenuCtx<'a>>,
    pub download_private: bool,
    /// Explicit backend download authorization flag (`None` until backend
    /// provides a per-video authorization contract).
    pub download_authorized: Option<bool>,
    /// D2B: the active profile's remembered external download folder
    /// (empty = none) — prefilled by the Download dialog it opens.
    pub downloads_external_dir: &'a str,
}

impl Default for CardViewCtx<'_> {
    fn default() -> Self {
        static EMPTY_WATCHED: std::sync::LazyLock<HashSet<String>> =
            std::sync::LazyLock::new(HashSet::new);
        Self {
            playlists: &[],
            watched_ids: &EMPTY_WATCHED,
            signed_in: false,
            remote_playlist_id: None,
            account_playlists: None,
            download_private: false,
            download_authorized: None,
            downloads_external_dir: "",
        }
    }
}

pub(super) const HOME_GAP_X: f32 = 17.0;
pub(super) const HOME_GAP_Y: f32 = 21.0;
pub(super) const HOME_THUMB_RADIUS: f32 = 10.0;
pub(super) const HOME_CARD_RADIUS: f32 = 12.0;
pub(super) const HOME_AVATAR_SIZE: f32 = 33.0;
pub(super) const SEARCH_AVATAR_SIZE: f32 = 24.0;
pub(super) const HOME_TITLE_SIZE: f32 = 14.0;
pub(super) const SEARCH_TITLE_SIZE: f32 = 17.0;
pub(super) const CARD_HOVER_SECS: f32 = 0.14;
pub(super) const MENU_ENTER_SECS: f64 = 0.15;
pub(super) const CONTENT_FADE_SECS: f32 = 0.18;
pub(super) const SKELETON_SHIMMER_SECS: f64 = 1.2;
const HOME_CARD_PAD: f32 = 6.0;
const HOME_CARD_META: f32 = 96.0;
const SEARCH_MAX_WIDTH: f32 = 1600.0;
const SEARCH_ROW_GAP: f32 = 12.0;
const SEARCH_SHELF_GAP: f32 = 22.0;
const SEARCH_SHORTS_HEADER_H: f32 = 42.0;
const SEARCH_SHORTS_META_H: f32 = 66.0;
const SEARCH_SHORTS_THUMB_RADIUS: u8 = 12;
const SEARCH_ARROW_W: f32 = 30.0;
const SEARCH_ARROW_H: f32 = 30.0;
const SEARCH_STACK_TOP_PAD: f32 = 4.0;

/// FP4.5D.5: shared with the channel community post attachment thumbnail.
pub(super) fn draw_duration_badge_styled(
    ui: &Ui,
    thumb_rect: Rect,
    card: &VideoCard,
    watched: bool,
    inset: f32,
    dur_radius: u8,
) {
    let label = if card.is_live {
        "LIVE"
    } else if card.is_upcoming {
        "UPCOMING"
    } else if !card.duration.is_empty() {
        card.duration.as_str()
    } else if card.is_short {
        "SHORT"
    } else {
        ""
    };
    if !label.is_empty() {
        let font = FontId::proportional(11.0);
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), font, Color32::WHITE);
        let pad = vec2(6.0, 2.5);
        let badge_size = galley.size() + pad * 2.0;
        let badge_rect =
            Rect::from_min_size(thumb_rect.max - badge_size - vec2(inset, inset), badge_size);
        let fill = if card.is_live {
            Color32::from_rgb(184, 31, 67)
        } else {
            Color32::from_rgba_unmultiplied(16, 20, 25, 223)
        };
        ui.painter()
            .rect_filled(badge_rect, CornerRadius::same(dur_radius), fill);
        ui.painter()
            .galley(badge_rect.min + pad, galley, Color32::WHITE);
    }
    if watched || card.is_short {
        let top_txt = match (card.is_short, watched) {
            (true, true) => "SHORT · WATCHED",
            (true, false) if !label.eq_ignore_ascii_case("SHORT") => "SHORT",
            (_, true) => "WATCHED",
            _ => "",
        };
        if !top_txt.is_empty() {
            let font = FontId::proportional(10.0);
            let galley =
                ui.painter()
                    .layout_no_wrap(top_txt.to_owned(), font, Color32::from_gray(238));
            let pad = vec2(5.5, 2.0);
            let sz = galley.size() + pad * 2.0;
            let r = Rect::from_min_size(thumb_rect.min + vec2(inset, inset), sz);
            ui.painter().rect_filled(
                r,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(17, 23, 29, 221),
            );
            ui.painter()
                .galley(r.min + pad, galley, Color32::from_gray(238));
        }
    }
}

fn draw_duration_badge(ui: &Ui, thumb_rect: Rect, card: &VideoCard, watched: bool) {
    draw_duration_badge_styled(ui, thumb_rect, card, watched, 6.0, 4);
}

fn paint_card_text(
    ui: &mut Ui,
    text_rect: Rect,
    card: &VideoCard,
    title_size: f32,
    wrap_title: bool,
) {
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 2.0;
    let title_color = if card.unavailable {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    let title = egui::Label::new(
        RichText::new(&card.title)
            .size(title_size)
            .strong()
            .color(title_color),
    );
    text_ui.add(if wrap_title {
        title.wrap()
    } else {
        title.truncate()
    });
    if !card.channel.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(&card.channel)
                    .size(12.0)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate(),
        );
    }
    if !card.meta.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(&card.meta)
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate(),
        );
    }
}

fn paint_card_menu_items(
    ui: &mut Ui,
    card: &VideoCard,
    ctx: &CardViewCtx<'_>,
    account_liked: bool,
    acts: &mut Vec<UiAction>,
) -> bool {
    let mut close = false;
    for (label, next) in [
        (tr!(phase6_play_next), true),
        (tr!(library_add_to_queue), false),
    ] {
        if ui.button(label).clicked() {
            acts.push(UiAction::EnqueueCard {
                card: card.clone(),
                next,
            });
            close = true;
        }
    }
    if !card.channel_id.is_empty() && ui.button("Open Channel").clicked() {
        acts.push(UiAction::OpenRemote(crate::api::RemoteTarget::Channel(
            card.channel_id.clone(),
        )));
        close = true;
    }
    ui.separator();
    for (label, kind) in [
        (tr!(phase6_toggle_watch_later), CollectionKind::WatchLater),
        (tr!(phase6_toggle_favorite), CollectionKind::Favorites),
    ] {
        if ui.button(label).clicked() {
            acts.push(UiAction::SaveVideo {
                card: card.clone(),
                kind,
            });
            close = true;
        }
    }
    let user_playlists: Vec<_> = ctx
        .playlists
        .iter()
        .filter(|c| c.kind == CollectionKind::Playlist)
        .collect();
    if !user_playlists.is_empty() || ctx.account_playlists.is_some() {
        ui.menu_button(tr!(library_add_to_playlist), |ui| {
            let muted = ui.visuals().weak_text_color();
            if !user_playlists.is_empty() {
                if ctx.account_playlists.is_some() {
                    ui.label(
                        RichText::new("ON THIS DEVICE")
                            .size(10.0)
                            .strong()
                            .color(muted),
                    );
                }
                for pl in &user_playlists {
                    if ui.button(&pl.name).clicked() {
                        acts.push(UiAction::AddCardToPlaylist {
                            collection_id: pl.id,
                            card: card.clone(),
                        });
                        ui.close();
                        close = true;
                    }
                }
            }
            if let Some(ap) = ctx.account_playlists {
                if !user_playlists.is_empty() {
                    ui.separator();
                }
                if super::account_library::draw_account_playlist_submenu_items(
                    ui, ap, &card.id, acts,
                ) {
                    ui.close();
                    close = true;
                }
            }
        });
    }
    if account_liked
        && let Some(ap) = ctx.account_playlists
        && crate::api::is_video_id(&card.id)
    {
        let enabled = !ap.mutation_in_flight;
        if ui
            .add_enabled(enabled, egui::Button::new("Remove from Liked videos"))
            .clicked()
        {
            acts.push(UiAction::AccountRemoveFromLikedVideos {
                video_id: card.id.clone(),
            });
            close = true;
        }
    }
    let is_watched = ctx.watched_ids.contains(&card.id);
    let mark_label = if is_watched {
        "Mark Unwatched"
    } else {
        "Mark Watched"
    };
    if ui.button(mark_label).clicked() {
        acts.push(UiAction::MarkWatched {
            card: card.clone(),
            watched: !is_watched,
        });
        close = true;
    }
    if crate::api::is_video_id(&card.id) && !card.is_live && !card.is_upcoming {
        let dl_authorized =
            super::downloads::is_download_source_authorized(ctx.download_authorized);
        let dl_enabled = dl_authorized && !ctx.download_private;
        let dl_hint = if ctx.download_private {
            "Downloads are disabled during private sessions."
        } else {
            super::downloads::DOWNLOAD_AUTH_BLOCKER_NOTE
        };
        let resp = ui
            .add_enabled(dl_enabled, egui::Button::new("Download"))
            .on_disabled_hover_text(dl_hint);
        if resp.clicked() {
            super::downloads::open_download_dialog(
                ui.ctx(),
                super::downloads::DownloadDialogInit {
                    video_id: card.id.clone(),
                    title: card.title.clone(),
                    channel_name: card.channel.clone(),
                    thumb_url: card.thumbnail_url.clone(),
                    initial_options: Vec::new(),
                    source_authorized: ctx.download_authorized,
                    remembered_external_dir: ctx.downloads_external_dir.to_owned(),
                },
            );
            close = true;
        }
    }
    ui.separator();
    if ui.button(tr!(phase6_copy_link)).clicked() {
        acts.push(UiAction::CopyVideoLink {
            video_id: card.id.clone(),
            start: None,
        });
        close = true;
    }
    if ui.button("Copy Title").clicked() {
        acts.push(UiAction::CopyText(card.title.clone()));
        close = true;
    }
    if ui.button("Copy Video ID").clicked() {
        acts.push(UiAction::CopyText(card.id.clone()));
        close = true;
    }
    if ui.button(tr!(phase6_open_browser)).clicked() {
        acts.push(UiAction::OpenVideoInBrowser(card.id.clone()));
        close = true;
    }
    ui.separator();
    if ui.button("Hide Locally").clicked() {
        acts.push(UiAction::HideVideoLocally(card.id.clone()));
        close = true;
    }
    let blk_key = if !card.channel_id.is_empty() {
        Some(card.channel_id.clone())
    } else if !card.channel.trim().is_empty() {
        Some(card.channel.trim().to_owned())
    } else {
        None
    };
    if let Some(ch_key) = blk_key
        && ui.button("Block Channel Locally").clicked()
    {
        acts.push(UiAction::BlockChannel(ch_key));
        close = true;
    }
    close
}

pub fn video_context_menu(
    response: &egui::Response,
    card: &VideoCard,
    ctx: &CardViewCtx<'_>,
    acts: &mut Vec<UiAction>,
) {
    if card.unavailable || card.id.is_empty() {
        return;
    }
    response.context_menu(|ui| {
        if paint_card_menu_items(ui, card, ctx, false, acts) {
            ui.close();
        }
    });
}

#[derive(Clone)]
struct CardMenuState {
    card: VideoCard,
    anchor: Rect,
    pointer_pos: Option<Pos2>,
    opened_at: f64,
    source: &'static str,
}

fn card_menu_id() -> egui::Id {
    egui::Id::unique("fp45d3-card-action-menu-state")
}

pub(super) fn open_card_menu(
    ctx: &egui::Context,
    card: &VideoCard,
    anchor: Rect,
    pointer_pos: Option<Pos2>,
    source: &'static str,
) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        let cur = d.get_temp::<CardMenuState>(card_menu_id());
        // Clicking the same three-dot button again toggles the menu closed.
        if pointer_pos.is_none()
            && cur.is_some_and(|s| s.source == source && s.card.id == card.id && s.anchor == anchor)
        {
            d.remove::<CardMenuState>(card_menu_id());
        } else {
            d.insert_temp(
                card_menu_id(),
                CardMenuState {
                    card: card.clone(),
                    anchor,
                    pointer_pos,
                    opened_at: now,
                    source,
                },
            );
        }
    });
}

pub(super) fn card_menu_open_for(ctx: &egui::Context, source: &'static str, card_id: &str) -> bool {
    ctx.data(|d| {
        d.get_temp::<CardMenuState>(card_menu_id())
            .is_some_and(|s| s.source == source && s.card.id == card_id)
    })
}

/// Renders the near-black (`RGB(8, 8, 8)`, alpha `212`) anchored/pointer context menu
/// shared by FP4.5D.3 Home and Search cards outside `ScrollArea` clip bounds.
pub fn draw_card_action_menu(
    ctx: &egui::Context,
    source: &'static str,
    card_ctx: &CardViewCtx<'_>,
    acts: &mut Vec<UiAction>,
) {
    let Some(state) = ctx.data(|d| d.get_temp::<CardMenuState>(card_menu_id())) else {
        return;
    };
    if state.source != source {
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<CardMenuState>(card_menu_id()));
        return;
    }
    let now = ctx.input(|i| i.time);
    let reduced = ctx.global_style().animation_time == 0.0;
    let enter_t = if reduced {
        1.0
    } else {
        let elapsed = (now - state.opened_at).max(0.0);
        if elapsed < MENU_ENTER_SECS {
            ctx.request_repaint();
            super::design::ease_out_cubic((elapsed / MENU_ENTER_SECS) as f32)
        } else {
            1.0
        }
    };
    let screen = ctx.content_rect();
    let menu_w = 242.0_f32.min((screen.width() - 16.0).max(170.0));
    let raw_x = state
        .pointer_pos
        .map_or(state.anchor.right() - menu_w, |p| p.x);
    let raw_y = state
        .pointer_pos
        .map_or(state.anchor.bottom() + 5.0, |p| p.y);
    let est_h = 340.0_f32.min((screen.height() - 22.0).max(160.0));
    let pos_x = raw_x
        .max(screen.left() + 8.0)
        .min((screen.right() - menu_w - 8.0).max(screen.left() + 8.0));
    let pos_y = raw_y
        .max(screen.top() + 8.0)
        .min((screen.bottom() - est_h - 8.0).max(screen.top() + 8.0))
        + (1.0 - enter_t) * 5.0;
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let dark = ctx.global_style().visuals.dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
    let menu_fill = if matches!(
        source,
        "search"
            | "account-history"
            | "account-subs"
            | "local-subs"
            | "account-watch-later"
            | "account-liked"
    ) {
        super::design::shell_popup_bg(dark)
    } else {
        super::design::menu_bg(dark)
    };
    let mut close_now = false;
    let mut popup_rect = Rect::NOTHING;
    let menu_style = {
        let mut mv = (*super::design::popup_menu_style(ctx, dark, menu_fill)).clone();
        mv.spacing.button_padding = vec2(10.0, 6.0);
        mv.spacing.item_spacing = vec2(4.0, 2.0);
        std::sync::Arc::new(mv)
    };

    // WIN-FP4.5D6-001: `Order::Foreground` (not `Order::Tooltip`) is required because the
    // "Add to Playlist" submenu inside `paint_card_menu_items` is an `egui::menu` popup,
    // which egui draws in `Order::Foreground`. A `Tooltip`-order parent menu is hit-tested
    // above `Foreground` submenus, so clicks on playlist entries in any overlapping region
    // were swallowed by this menu (e.g. landing on "Mark Watched") and never dispatched
    // `UiAction::AddCardToPlaylist`.
    egui::Area::new(egui::Id::unique("fp45d3-card-action-menu-area"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(pos_x, pos_y))
        .show(ctx, |ui| {
            ui.set_style(menu_style);
            ui.set_width(menu_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let menu_radius = if source == "account-history" || source == "account-watch-later" {
                super::design::HISTORY_MENU_RADIUS as u8
            } else if source == "account-subs" || source == "local-subs" {
                super::design::SUBS_MENU_RADIUS as u8
            } else {
                10
            };
            let frame = egui::Frame::NONE
                .fill(fade(menu_fill))
                .stroke(Stroke::new(1.0, fade(pp.border)))
                .corner_radius(CornerRadius::same(menu_radius))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(160)),
                })
                .inner_margin(egui::Margin::symmetric(5, 5))
                .show(ui, |ui| {
                    ui.set_width(menu_w - 10.0);
                    egui::ScrollArea::vertical()
                        .id_salt("fp45d3-card-action-menu-scroll")
                        .max_height((screen.height() - 24.0).max(150.0))
                        .show(ui, |ui| {
                            ui.with_layout(
                                egui::Layout::top_down_justified(egui::Align::LEFT),
                                |ui| {
                                    if paint_card_menu_items(
                                        ui,
                                        &state.card,
                                        card_ctx,
                                        source == "account-liked",
                                        acts,
                                    ) {
                                        close_now = true;
                                    }
                                },
                            );
                        });
                });
            popup_rect = frame.response.rect;
        });
    let outside = !egui::Popup::is_any_open(ctx)
        && (super::design::scrolled_outside(ctx, popup_rect)
            || ctx.input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer.press_origin().is_some_and(|p| {
                        !popup_rect.contains(p)
                            && (state.pointer_pos.is_some() || !state.anchor.contains(p))
                    })
            }));
    if close_now || outside {
        ctx.data_mut(|d| d.remove::<CardMenuState>(card_menu_id()));
    }
}

fn card_click_action(card: &VideoCard, card_ctx: &CardViewCtx<'_>) -> UiAction {
    if let Some(pl_id) = card_ctx.remote_playlist_id {
        UiAction::PlayRemotePlaylistFrom {
            playlist_id: pl_id.to_owned(),
            start_video_id: card.id.clone(),
        }
    } else {
        UiAction::OpenWatch(card.id.clone())
    }
}

fn paint_card(
    ui: &mut Ui,
    card: &VideoCard,
    card_ctx: &CardViewCtx<'_>,
    thumbs: Option<&mut ThumbCache>,
    width: f32,
    acts: &mut Vec<UiAction>,
) -> Option<UiAction> {
    let thumb_h = (width * 9.0 / 16.0).round();
    let card_h = thumb_h + super::design::CARD_META;
    let sense = if card.unavailable {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (card_rect, resp) = ui.allocate_exact_size(vec2(width, card_h), sense);
    if !ui.is_rect_visible(card_rect) {
        return None;
    }
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, !card.unavailable, &card.title)
    });
    if resp.hovered() && !card.unavailable {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            card_rect.expand(4.0),
            CornerRadius::same(8),
            ui.visuals().faint_bg_color,
        );
    }

    if resp.has_focus() {
        ui.painter().rect_stroke(
            card_rect.expand(4.0),
            8,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Inside,
        );
        // Bring focused cards into view (keyboard navigation accessibility).
        super::design::scroll_focused_into_view(ui, &resp);
    }
    let thumb_rect = Rect::from_min_size(card_rect.min, vec2(width, thumb_h));
    let hide_thumb = ui
        .ctx()
        .data(|d| d.get_temp::<String>(egui::Id::unique("morph-hide-card-id")))
        .is_some_and(|id| id == card.id);
    if card.unavailable || card.thumbnail_url.is_empty() || hide_thumb {
        ui.painter().rect_filled(
            thumb_rect,
            CornerRadius::same(8),
            ui.visuals().faint_bg_color,
        );
    } else if let Some(cache) = thumbs {
        cache.paint(ui, thumb_rect, &card.thumbnail_url, 8.0);
    } else {
        ui.painter().rect_filled(
            thumb_rect,
            CornerRadius::same(8),
            ui.visuals().faint_bg_color,
        );
    }
    if !card.unavailable {
        ui.ctx().data_mut(|d| {
            let key = egui::Id::unique("visible-card-rects");
            let mut map = d
                .get_temp::<std::collections::HashMap<String, Rect>>(key)
                .unwrap_or_default();
            map.insert(card.id.clone(), thumb_rect);
            d.insert_temp(key, map);
        });
    }
    draw_duration_badge(
        ui,
        thumb_rect,
        card,
        card_ctx.watched_ids.contains(&card.id),
    );

    let text_rect = Rect::from_min_max(
        Pos2::new(card_rect.min.x, thumb_rect.max.y + 6.0),
        card_rect.max,
    );
    paint_card_text(ui, text_rect, card, 15.0, false);

    video_context_menu(&resp, card, card_ctx, acts);
    let clicked = !card.unavailable && resp.on_hover_text(&card.title).clicked();
    if !clicked {
        return None;
    }
    // Card clicks carry the thumbnail rect + already-cached URL for the
    // shared-element morph into the watch viewport (FixPhase 4).
    Some(match card_click_action(card, card_ctx) {
        UiAction::OpenWatch(id) if !card.thumbnail_url.is_empty() => UiAction::OpenWatchMorph {
            id,
            thumb_url: card.thumbnail_url.clone(),
            from: thumb_rect,
        },
        act => act,
    })
}

fn grid_layout(ui: &Ui) -> (f32, usize, f32) {
    let gap = super::design::GAP;
    let avail = ui.available_width().max(260.0);
    let cols = ((avail + gap) / (254.0 + gap)).floor().clamp(1.0, 9.0) as usize;
    (gap, cols, (avail - gap * (cols - 1) as f32) / cols as f32)
}

pub fn skeleton(ui: &mut Ui) {
    let (gap, cols, width) = grid_layout(ui);
    let top = ui.cursor().min;
    let h = (width * 9.0 / 16.0).round();
    for row in 0..3 {
        for col in 0..cols {
            let origin = top
                + vec2(
                    col as f32 * (width + gap),
                    row as f32 * (h + super::design::CARD_META + ui.spacing().item_spacing.y),
                );
            let tile = Rect::from_min_size(origin, vec2(width, h));
            if ui.is_rect_visible(tile) {
                let fill = ui.visuals().faint_bg_color;
                ui.painter().rect_filled(tile, 8, fill);
                for (dy, w) in [(10.0, 0.85), (30.0, 0.55)] {
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            tile.left_bottom() + vec2(0.0, dy),
                            vec2(w * width, 10.0),
                        ),
                        4,
                        fill,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
pub fn video_grid(
    ui: &mut Ui,
    cards: &[VideoCard],
    mut thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let card_ctx = CardViewCtx::default();
    let (gap, cols, card_w) = grid_layout(ui);

    for row in cards.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for card in row {
                if let Some(act) =
                    paint_card(ui, card, &card_ctx, thumbs.as_deref_mut(), card_w, acts)
                {
                    acts.push(act);
                }
            }
        });
        ui.add_space(10.0);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn video_grid_scrolled(
    ui: &mut Ui,
    id_salt: &str,
    cards: &[VideoCard],
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    mut thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let (gap, cols, card_w) = grid_layout(ui);
    let thumb_h = (card_w * 9.0 / 16.0).round();
    let card_h = thumb_h + super::design::CARD_META;
    let total_rows = cards.len().div_ceil(cols);

    let mut scroll = egui::ScrollArea::vertical().id_salt(id_salt);
    if let Some(y) = pending_scroll_y {
        scroll = scroll.vertical_scroll_offset(y.max(0.0));
    }
    let out = scroll.show_rows(ui, card_h, total_rows, |ui, row_range| {
        for r in row_range {
            let start = r * cols;
            let end = (start + cols).min(cards.len());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for card in &cards[start..end] {
                    if let Some(act) =
                        paint_card(ui, card, card_ctx, thumbs.as_deref_mut(), card_w, acts)
                    {
                        acts.push(act);
                    }
                }
            });
        }
    });
    *scroll_y = out.state.clamped_offset().y;
}

pub(super) fn shimmer_color(ui: &Ui, base: Color32, phase: f32) -> Color32 {
    if ui.style().animation_time == 0.0 {
        return base;
    }
    let hi = ui.visuals().widgets.hovered.bg_fill;
    let wave = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * wave * 0.65) as u8;
    Color32::from_rgba_unmultiplied(
        mix(base.r(), hi.r()),
        mix(base.g(), hi.g()),
        mix(base.b(), hi.b()),
        base.a(),
    )
}

pub(super) fn shimmer_phase(ui: &Ui, offset: f32) -> f32 {
    if ui.style().animation_time == 0.0 {
        return 0.0;
    }
    let now = ui.input(|i| i.time);
    ui.ctx().request_repaint_after(Duration::from_millis(33));
    ((now / SKELETON_SHIMMER_SECS) as f32 + offset).fract()
}

fn home_grid_layout(ui: &Ui) -> (usize, f32) {
    let avail = ui.available_width().max(240.0);
    let cols = ((avail + HOME_GAP_X) / (238.0 + HOME_GAP_X))
        .floor()
        .clamp(1.0, 9.0) as usize;
    let card_w = (avail - HOME_GAP_X * (cols - 1) as f32) / cols as f32;
    (cols, card_w)
}

pub fn skeleton_home(ui: &mut Ui) {
    let (cols, card_w) = home_grid_layout(ui);
    let top = ui.cursor().min;
    let thumb_w = (card_w - HOME_CARD_PAD * 2.0).max(80.0);
    let thumb_h = (thumb_w * 9.0 / 16.0).round();
    let card_h = thumb_h + HOME_CARD_META + HOME_CARD_PAD * 2.0;
    let base = ui.visuals().faint_bg_color;
    for row in 0..2 {
        for col in 0..cols {
            let origin = top
                + vec2(
                    col as f32 * (card_w + HOME_GAP_X) + HOME_CARD_PAD,
                    row as f32 * (card_h + HOME_GAP_Y) + HOME_CARD_PAD,
                );
            let tile = Rect::from_min_size(origin, vec2(thumb_w, thumb_h));
            if ui.is_rect_visible(tile) {
                let p = shimmer_color(ui, base, shimmer_phase(ui, (col + row * 2) as f32 * 0.11));
                ui.painter().rect_filled(tile, HOME_THUMB_RADIUS, p);
                let av = Rect::from_min_size(
                    tile.left_bottom() + vec2(0.0, 12.0),
                    vec2(HOME_AVATAR_SIZE, HOME_AVATAR_SIZE),
                );
                ui.painter()
                    .circle_filled(av.center(), HOME_AVATAR_SIZE * 0.5, p);
                let lx = av.right() + 9.0;
                let lw = (thumb_w - HOME_AVATAR_SIZE - 9.0).max(30.0);
                for (dy, frac) in [(0.0, 0.96), (18.0, 0.7), (36.0, 0.5)] {
                    ui.painter().rect_filled(
                        Rect::from_min_size(Pos2::new(lx, av.top() + dy), vec2(lw * frac, 11.0)),
                        4,
                        p,
                    );
                }
            }
        }
    }
}

pub fn skeleton_search(ui: &mut Ui) {
    let full_w = ui.available_width().max(240.0);
    let (avail, narrow, pad, gap, thumb_w, thumb_h, row_h) = search_row_metrics(full_w);
    let left_pad = ((full_w - avail) * 0.5).max(0.0);
    let top = ui.cursor().min + vec2(left_pad, 0.0);
    let base = ui.visuals().faint_bg_color;
    let av_sz = if narrow { 20.0 } else { SEARCH_AVATAR_SIZE };
    for idx in 0..5 {
        let origin = top + vec2(pad, idx as f32 * (row_h + SEARCH_ROW_GAP) + pad);
        let tile = Rect::from_min_size(origin, vec2(thumb_w, thumb_h));
        if ui.is_rect_visible(tile) {
            let p = shimmer_color(ui, base, shimmer_phase(ui, idx as f32 * 0.14));
            ui.painter().rect_filled(tile, HOME_THUMB_RADIUS, p);
            let lx = tile.right() + gap;
            let lw = (avail - thumb_w - gap - pad * 2.0).max(60.0);
            ui.painter().rect_filled(
                Rect::from_min_size(Pos2::new(lx, tile.top() + 4.0), vec2(lw * 0.85, 14.0)),
                4,
                p,
            );
            ui.painter().rect_filled(
                Rect::from_min_size(Pos2::new(lx, tile.top() + 28.0), vec2(lw * 0.45, 10.0)),
                4,
                p,
            );
            let av_c = Pos2::new(lx + av_sz * 0.5, tile.top() + 58.0);
            ui.painter().circle_filled(av_c, av_sz * 0.5, p);
            ui.painter().rect_filled(
                Rect::from_min_size(
                    Pos2::new(lx + av_sz + 7.0, av_c.y - 5.0),
                    vec2((lw * 0.35).min(180.0), 10.0),
                ),
                4,
                p,
            );
        }
    }
}

/// Shimmering skeleton rows matching `related_list_scrolled` geometry while Watch loads.
pub(super) fn skeleton_related(ui: &mut Ui, count: usize) {
    let avail_w = ui.available_width().max(220.0);
    let (thumb_w, thumb_h) = if avail_w >= 460.0 {
        (160.0, 90.0)
    } else if avail_w >= 305.0 {
        (128.0, 72.0)
    } else {
        (105.0, 59.0)
    };
    let row_h = thumb_h + 14.0;
    let base = ui.visuals().faint_bg_color;
    let corner = CornerRadius::same(7);
    for idx in 0..count {
        let (rect, _) = ui.allocate_exact_size(vec2(avail_w, row_h), Sense::hover());
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let p = shimmer_color(ui, base, shimmer_phase(ui, idx as f32 * 0.12));
        let thumb_rect = Rect::from_min_size(rect.min + vec2(4.0, 7.0), vec2(thumb_w, thumb_h));
        ui.painter().rect_filled(thumb_rect, corner, p);
        let lx = thumb_rect.right() + 10.0;
        let lw = (rect.right() - lx - 6.0).max(40.0);
        ui.painter().rect_filled(
            Rect::from_min_size(Pos2::new(lx, thumb_rect.top() + 3.0), vec2(lw * 0.92, 12.0)),
            4,
            p,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(lx, thumb_rect.top() + 20.0),
                vec2(lw * 0.68, 12.0),
            ),
            4,
            p,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(lx, thumb_rect.top() + 40.0),
                vec2(lw * 0.50, 10.0),
            ),
            4,
            p,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(Pos2::new(lx, thumb_rect.top() + 55.0), vec2(lw * 0.36, 9.0)),
            4,
            p,
        );
        ui.add_space(5.0);
    }
}

fn paint_quick_action_btn(
    ui: &mut Ui,
    rect: Rect,
    id: egui::Id,
    alpha: f32,
    tooltip: &str,
    interactive: bool,
    is_clock: bool,
) -> bool {
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, id, sense);
    if interactive {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    let fade = |c: Color32| {
        if alpha >= 1.0 {
            c
        } else {
            c.gamma_multiply(alpha)
        }
    };
    let bg = if interactive && (resp.hovered() || resp.has_focus()) {
        fade(Color32::from_rgb(137, 64, 92))
    } else {
        fade(Color32::from_rgba_unmultiplied(16, 22, 26, 221))
    };
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(7),
        bg,
        Stroke::new(1.0, fade(Color32::from_white_alpha(40))),
        egui::StrokeKind::Inside,
    );
    let c = rect.center();
    let fg = fade(Color32::WHITE);
    let st = Stroke::new(1.5, fg);
    if is_clock {
        p.circle_stroke(c, 6.2, st);
        p.line_segment([c + vec2(0.0, -3.5), c], st);
        p.line_segment([c, c + vec2(2.8, 1.8)], st);
    } else {
        p.line_segment([c + vec2(-6.5, -4.0), c + vec2(3.0, -4.0)], st);
        p.line_segment([c + vec2(-6.5, 0.0), c + vec2(3.0, 0.0)], st);
        p.line_segment([c + vec2(-6.5, 4.0), c + vec2(-1.0, 4.0)], st);
        p.add(egui::Shape::convex_polygon(
            vec![c + vec2(1.8, 0.8), c + vec2(6.8, 3.8), c + vec2(1.8, 6.8)],
            fg,
            Stroke::NONE,
        ));
    }
    interactive && resp.on_hover_text(tooltip).clicked()
}

pub(super) fn paint_hover_quick_actions(
    ui: &mut Ui,
    thumb_rect: Rect,
    card: &VideoCard,
    card_id: egui::Id,
    show_actions: bool,
    acts: &mut Vec<UiAction>,
) -> bool {
    if card.unavailable || card.id.is_empty() {
        return false;
    }
    let t = super::design::timed_bool(ui, card_id.with("qa-fade"), show_actions, CARD_HOVER_SECS);
    if t <= 0.01 {
        return false;
    }
    let slide = (1.0 - t) * -3.0;
    let btn_sz = 32.0;
    let wl_rect = Rect::from_min_size(
        Pos2::new(
            thumb_rect.right() - 7.0 - btn_sz,
            thumb_rect.top() + 7.0 + slide,
        ),
        vec2(btn_sz, btn_sz),
    );
    let q_rect = Rect::from_min_size(
        Pos2::new(wl_rect.left(), wl_rect.bottom() + 5.0),
        vec2(btn_sz, btn_sz),
    );
    let mut hit = false;
    if paint_quick_action_btn(
        ui,
        wl_rect,
        card_id.with("qa-wl"),
        t,
        "Watch later",
        show_actions,
        true,
    ) {
        acts.push(UiAction::SaveVideo {
            card: card.clone(),
            kind: CollectionKind::WatchLater,
        });
        hit = true;
    }
    if paint_quick_action_btn(
        ui,
        q_rect,
        card_id.with("qa-q"),
        t,
        "Add to queue",
        show_actions,
        false,
    ) {
        acts.push(UiAction::EnqueueCard {
            card: card.clone(),
            next: false,
        });
        hit = true;
    }
    hit
}

pub(super) fn paint_dots_btn(
    ui: &mut Ui,
    rect: Rect,
    id: egui::Id,
    title: &str,
    expanded: bool,
) -> egui::Response {
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            expanded,
            format!("More actions for {title}"),
        )
    });
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.hovered() || resp.has_focus() || expanded {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            ui.visuals().widgets.hovered.bg_fill,
        );
    }
    let col = if resp.hovered() || expanded {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let c = rect.center();
    for dx in [-5.5_f32, 0.0, 5.5] {
        ui.painter().circle_filled(c + vec2(dx, 0.0), 1.45, col);
    }
    resp.on_hover_text("More actions")
}

pub(super) fn paint_card_thumb(
    ui: &mut Ui,
    thumb_rect: Rect,
    card: &VideoCard,
    card_ctx: &CardViewCtx<'_>,
    thumbs: Option<&mut ThumbCache>,
) {
    let hide_thumb = ui
        .ctx()
        .data(|d| d.get_temp::<String>(egui::Id::unique("morph-hide-card-id")))
        .is_some_and(|id| id == card.id);
    if !card.unavailable
        && !card.thumbnail_url.is_empty()
        && !hide_thumb
        && let Some(cache) = thumbs
    {
        cache.paint(ui, thumb_rect, &card.thumbnail_url, HOME_THUMB_RADIUS);
    } else {
        ui.painter().rect_filled(
            thumb_rect,
            CornerRadius::same(HOME_THUMB_RADIUS as u8),
            ui.visuals().faint_bg_color,
        );
    }
    if !card.unavailable {
        ui.ctx().data_mut(|d| {
            let key = egui::Id::unique("visible-card-rects");
            let mut map = d
                .get_temp::<std::collections::HashMap<String, Rect>>(key)
                .unwrap_or_default();
            map.insert(card.id.clone(), thumb_rect);
            d.insert_temp(key, map);
        });
    }
    draw_duration_badge_styled(
        ui,
        thumb_rect,
        card,
        card_ctx.watched_ids.contains(&card.id),
        7.0,
        5,
    );
}

pub(super) fn paint_clamped_title(
    ui: &mut Ui,
    text: &str,
    size: f32,
    line_h: f32,
    max_width: f32,
    color: Color32,
) {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat {
            font_id: FontId::proportional(size),
            color,
            line_height: Some(line_h),
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(30.0),
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    ui.add(egui::Label::new(job).selectable(false));
}

pub(super) fn card_open_morph_action(
    card: &VideoCard,
    card_ctx: &CardViewCtx<'_>,
    thumb_rect: Rect,
) -> UiAction {
    match card_click_action(card, card_ctx) {
        UiAction::OpenWatch(id) if !card.thumbnail_url.is_empty() => UiAction::OpenWatchMorph {
            id,
            thumb_url: card.thumbnail_url.clone(),
            from: thumb_rect,
        },
        act => act,
    }
}

pub(super) fn paint_card_avatar(
    ui: &mut Ui,
    rect: Rect,
    card: &VideoCard,
    thumbs: Option<&mut ThumbCache>,
) {
    if !card.channel_avatar.is_empty()
        && let Some(cache) = thumbs
        && let Some((tex_id, size)) = cache.texture(ui, rect, &card.channel_avatar)
    {
        let uv = super::pages::square_crop_uv(size);
        egui::Image::new((tex_id, rect.size()))
            .uv(uv)
            .corner_radius(rect.width().min(rect.height()) * 0.5)
            .paint_at(ui, rect);
        return;
    }
    super::design::paint_initials_avatar(ui, rect, &card.channel);
}

fn paint_home_card(
    ui: &mut Ui,
    card: &VideoCard,
    card_ctx: &CardViewCtx<'_>,
    mut thumbs: Option<&mut ThumbCache>,
    card_w: f32,
    show_avatar: bool,
    acts: &mut Vec<UiAction>,
) -> Option<UiAction> {
    let thumb_w = (card_w - HOME_CARD_PAD * 2.0).max(80.0);
    let thumb_h = (thumb_w * 9.0 / 16.0).round();
    let card_h = thumb_h + HOME_CARD_META + HOME_CARD_PAD * 2.0;
    let sense = if card.unavailable {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), sense);
    if !ui.is_rect_visible(card_rect) {
        return None;
    }
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, !card.unavailable, &card.title)
    });
    let menu_open = card_menu_open_for(ui.ctx(), "home", &card.id);
    let pointer_in = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| card_rect.contains(p));
    let hovered = !card.unavailable && (resp.hovered() || pointer_in || resp.has_focus());
    let hov_t = super::design::timed_bool(
        ui,
        resp.id.with("home-hov"),
        hovered || menu_open,
        CARD_HOVER_SECS,
    );
    if hov_t > 0.01 {
        let bg = ui.visuals().window_fill.gamma_multiply(hov_t);
        let stroke_col = if resp.has_focus() {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().window_stroke.color.gamma_multiply(hov_t)
        };
        ui.painter().rect(
            card_rect,
            CornerRadius::same(HOME_CARD_RADIUS as u8),
            bg,
            Stroke::new(if resp.has_focus() { 1.5 } else { 1.0 }, stroke_col),
            egui::StrokeKind::Inside,
        );
    }
    if resp.has_focus() {
        super::design::scroll_focused_into_view(ui, &resp);
    }
    if resp.hovered() && !card.unavailable {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let thumb_rect = Rect::from_min_size(
        card_rect.min + vec2(HOME_CARD_PAD, HOME_CARD_PAD),
        vec2(thumb_w, thumb_h),
    );
    paint_card_thumb(ui, thumb_rect, card, card_ctx, thumbs.as_deref_mut());
    let qa_clicked = paint_hover_quick_actions(ui, thumb_rect, card, resp.id, hovered, acts);

    let info_top = thumb_rect.bottom() + 12.0;
    let mut ch_clicked = false;
    let text_left = if show_avatar {
        let av_rect = Rect::from_min_size(
            Pos2::new(thumb_rect.left(), info_top),
            vec2(HOME_AVATAR_SIZE, HOME_AVATAR_SIZE),
        );
        paint_card_avatar(ui, av_rect, card, thumbs);
        if !card.channel_id.is_empty() {
            let av_resp = ui.interact(av_rect, resp.id.with("home-av"), Sense::click());
            if av_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if !card.channel.is_empty() {
                av_resp.clone().on_hover_text(&card.channel);
            }
            if av_resp.clicked() {
                acts.push(UiAction::OpenRemote(crate::api::RemoteTarget::Channel(
                    card.channel_id.clone(),
                )));
                ch_clicked = true;
            }
        }
        av_rect.right() + 9.0
    } else {
        thumb_rect.left()
    };

    let show_dots = !card.unavailable && !card.id.is_empty();
    let dots_rect = Rect::from_min_size(
        Pos2::new(thumb_rect.right() - 29.0, info_top - 2.0),
        vec2(29.0, 29.0),
    );
    let dots_clicked = if show_dots {
        let dr = paint_dots_btn(
            ui,
            dots_rect,
            resp.id.with("home-dots"),
            &card.title,
            menu_open,
        );
        if dr.clicked() {
            open_card_menu(ui.ctx(), card, dr.rect, None, "home");
            true
        } else {
            false
        }
    } else {
        false
    };

    let copy_right = if show_dots {
        dots_rect.left() - 4.0
    } else {
        thumb_rect.right()
    };
    let text_rect = Rect::from_min_max(
        Pos2::new(text_left, info_top),
        Pos2::new(copy_right.max(text_left + 40.0), card_rect.bottom() - 4.0),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 3.0;
    let title_color = if card.unavailable {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    paint_clamped_title(
        &mut text_ui,
        &card.title,
        HOME_TITLE_SIZE,
        19.3,
        text_rect.width(),
        title_color,
    );
    if !card.channel.is_empty() {
        let linkable = show_avatar && !card.channel_id.is_empty();
        let ch_sense = if linkable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let ch_resp = text_ui.add(
            egui::Label::new(
                RichText::new(&card.channel)
                    .size(12.0)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false)
            .sense(ch_sense),
        );
        if linkable {
            if ch_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if ch_resp.clicked() {
                acts.push(UiAction::OpenRemote(crate::api::RemoteTarget::Channel(
                    card.channel_id.clone(),
                )));
                ch_clicked = true;
            }
        }
    }
    if !card.meta.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(&card.meta)
                    .size(12.0)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }

    if !card.unavailable && !card.id.is_empty() && resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_card_menu(ui.ctx(), card, card_rect, p, "home");
        return None;
    }
    if !qa_clicked && !dots_clicked && !ch_clicked && !card.unavailable && resp.clicked() {
        return Some(card_open_morph_action(card, card_ctx, thumb_rect));
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn home_grid_scrolled(
    ui: &mut Ui,
    id_salt: &str,
    cards: &[VideoCard],
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    mut thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let (cols, card_w) = home_grid_layout(ui);
    let thumb_w = (card_w - HOME_CARD_PAD * 2.0).max(80.0);
    let thumb_h = (thumb_w * 9.0 / 16.0).round();
    let card_h = thumb_h + HOME_CARD_META + HOME_CARD_PAD * 2.0;
    let total_rows = cards.len().div_ceil(cols);

    let mut scroll = egui::ScrollArea::vertical().id_salt(id_salt);
    if let Some(y) = pending_scroll_y {
        scroll = scroll.vertical_scroll_offset(y.max(0.0));
    }
    let out = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = HOME_GAP_Y;
            scroll.show_rows(ui, card_h, total_rows, |ui, row_range| {
                for r in row_range {
                    let start = r * cols;
                    let end = (start + cols).min(cards.len());
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = HOME_GAP_X;
                        for card in &cards[start..end] {
                            if let Some(act) = paint_home_card(
                                ui,
                                card,
                                card_ctx,
                                thumbs.as_deref_mut(),
                                card_w,
                                true,
                                acts,
                            ) {
                                acts.push(act);
                            }
                        }
                    });
                }
            })
        })
        .inner;
    *scroll_y = out.state.clamped_offset().y;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SearchScrollState {
    pub content_h: f32,
    pub offset_y: f32,
    pub viewport_h: f32,
}

#[derive(Clone)]
struct SearchLinkMenuState {
    target: RemoteTarget,
    anchor: Rect,
    pointer_pos: Option<Pos2>,
    opened_at: f64,
}

fn search_link_menu_id() -> egui::Id {
    egui::Id::unique("fp45d6b2-search-link-menu")
}

pub(super) fn open_search_link_menu(
    ctx: &egui::Context,
    target: &RemoteTarget,
    anchor: Rect,
    pointer_pos: Option<Pos2>,
) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        d.insert_temp(
            search_link_menu_id(),
            SearchLinkMenuState {
                target: target.clone(),
                anchor,
                pointer_pos,
                opened_at: now,
            },
        );
    });
}

pub(super) fn search_link_menu_open_for(ctx: &egui::Context, target: &RemoteTarget) -> bool {
    ctx.data(|d| d.get_temp::<SearchLinkMenuState>(search_link_menu_id()))
        .is_some_and(|s| s.target == *target)
}

/// Anchored `•••`/context menu for Playlist and Channel rows inside mixed Search results
/// (`RGBA(8, 8, 8, 240)` with `150ms` entrance animation).
pub fn draw_search_link_menu(ctx: &egui::Context, acts: &mut Vec<UiAction>) {
    let Some(state) = ctx.data(|d| d.get_temp::<SearchLinkMenuState>(search_link_menu_id())) else {
        return;
    };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<SearchLinkMenuState>(search_link_menu_id()));
        return;
    }
    let now = ctx.input(|i| i.time);
    let reduced = ctx.global_style().animation_time == 0.0;
    let enter_t = if reduced {
        1.0
    } else {
        let elapsed = (now - state.opened_at).max(0.0);
        if elapsed < MENU_ENTER_SECS {
            ctx.request_repaint();
            super::design::ease_out_cubic((elapsed / MENU_ENTER_SECS) as f32)
        } else {
            1.0
        }
    };
    let screen = ctx.content_rect();
    let menu_w = 216.0_f32.min((screen.width() - 16.0).max(160.0));
    let raw_x = state
        .pointer_pos
        .map_or(state.anchor.right() - menu_w, |p| p.x);
    let raw_y = state
        .pointer_pos
        .map_or(state.anchor.bottom() + 5.0, |p| p.y);
    let est_h = 88.0_f32.min((screen.height() - 22.0).max(60.0));
    let pos_x = raw_x
        .max(screen.left() + 8.0)
        .min((screen.right() - menu_w - 8.0).max(screen.left() + 8.0));
    let pos_y = raw_y
        .max(screen.top() + 8.0)
        .min((screen.bottom() - est_h - 8.0).max(screen.top() + 8.0))
        + (1.0 - enter_t) * 5.0;
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let dark = ctx.global_style().visuals.dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
    let menu_fill = super::design::shell_popup_bg(dark);
    let mut close_now = false;
    let mut popup_rect = Rect::NOTHING;
    let menu_style = {
        let mut mv = (*super::design::popup_menu_style(ctx, dark, menu_fill)).clone();
        mv.spacing.button_padding = vec2(10.0, 6.0);
        std::sync::Arc::new(mv)
    };
    let open_label = match state.target {
        RemoteTarget::Playlist(_) => "Open playlist",
        RemoteTarget::Channel(_) => "Open channel",
    };
    egui::Area::new(search_link_menu_id().with("area"))
        .order(egui::Order::Tooltip)
        .fixed_pos(Pos2::new(pos_x, pos_y))
        .show(ctx, |ui| {
            ui.set_style(menu_style);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let inner = egui::Frame::NONE
                .fill(fade(menu_fill))
                .stroke(Stroke::new(1.0, fade(pp.border)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    let row_w = menu_w - 12.0;
                    ui.set_width(row_w);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if ui
                        .add_sized(
                            vec2(row_w, 30.0),
                            egui::Button::new(RichText::new(open_label).size(13.0)),
                        )
                        .clicked()
                    {
                        acts.push(UiAction::OpenRemote(state.target.clone()));
                        close_now = true;
                    }
                    if ui
                        .add_sized(
                            vec2(row_w, 30.0),
                            egui::Button::new(RichText::new("Open in browser").size(13.0)),
                        )
                        .clicked()
                    {
                        acts.push(UiAction::OpenExternalUrl(state.target.url()));
                        close_now = true;
                    }
                });
            popup_rect = inner.response.rect;
        });
    let clicked_outside = !close_now
        && (super::design::scrolled_outside(ctx, popup_rect)
            || ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !popup_rect.contains(p) && !state.anchor.contains(p))
            }));
    if close_now || clicked_outside {
        ctx.data_mut(|d| d.remove::<SearchLinkMenuState>(search_link_menu_id()));
    }
}

fn search_row_metrics(avail_w: f32) -> (f32, bool, f32, f32, f32, f32, f32) {
    let row_w = avail_w.clamp(240.0, SEARCH_MAX_WIDTH);
    let narrow = row_w < 530.0;
    let pad = if narrow { 5.0 } else { 8.0 };
    let gap = if narrow { 9.0 } else { 16.0 };
    let thumb_w = if narrow {
        (row_w * 0.43).clamp(125.0, 220.0)
    } else {
        (row_w * 0.36).clamp(185.0, 360.0)
    };
    let thumb_h = (thumb_w * 9.0 / 16.0).round();
    let row_h = (thumb_h + pad * 2.0).max(if narrow { 90.0 } else { 130.0 });
    (row_w, narrow, pad, gap, thumb_w, thumb_h, row_h)
}

fn search_link_meta_line(link: &DiscoveryLink) -> String {
    let mut parts = Vec::new();
    if !link.owner.trim().is_empty() {
        parts.push(link.owner.trim());
    }
    if !link.video_count.trim().is_empty() {
        parts.push(link.video_count.trim());
    }
    parts.join(" · ")
}

fn paint_search_tag(text_ui: &mut Ui, label: &str) {
    text_ui.add_space(2.0);
    let tag_gal = text_ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(11.0),
        text_ui.visuals().weak_text_color(),
    );
    let tag_pad = vec2(6.0, 2.5);
    let (tr_rect, _) = text_ui.allocate_exact_size(tag_gal.size() + tag_pad * 2.0, Sense::hover());
    text_ui.painter().rect_filled(
        tr_rect,
        CornerRadius::same(5),
        text_ui.visuals().faint_bg_color,
    );
    text_ui.painter().galley(
        tr_rect.min + tag_pad,
        tag_gal,
        text_ui.visuals().weak_text_color(),
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchLinkKind {
    Playlist,
    Mix,
    Channel,
}

fn paint_playlist_bars_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let s = Stroke::new((size * 0.14).max(1.2), color);
    let half = size * 0.5;
    for row in 0..3 {
        let y = center.y - half * 0.6 + row as f32 * (half * 0.6);
        let right = if row == 2 {
            center.x + half * 0.3
        } else {
            center.x + half
        };
        painter.line_segment([Pos2::new(center.x - half, y), Pos2::new(right, y)], s);
    }
}

fn paint_collection_glyph(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    color: Color32,
    is_mix: bool,
) {
    if is_mix {
        let s = Stroke::new((size * 0.14).max(1.2), color);
        let half = size * 0.5;
        for (idx, h) in [0.45_f32, 0.85, 0.65].iter().enumerate() {
            let x = center.x + (idx as f32 - 1.0) * (half * 0.68);
            painter.line_segment(
                [
                    Pos2::new(x, center.y - half * h),
                    Pos2::new(x, center.y + half * h),
                ],
                s,
            );
        }
    } else {
        paint_playlist_bars_icon(painter, center, size, color);
    }
}

fn paint_search_playlist_thumb(
    ui: &mut Ui,
    thumb_rect: Rect,
    link: &DiscoveryLink,
    is_mix: bool,
    thumbs: Option<&mut ThumbCache>,
) {
    // Stacked cover lip inside the existing horizontal thumbnail slot so row stride stays intact.
    let stack_inset = (thumb_rect.width() * 0.08).round();
    let stack_rect = Rect::from_min_max(
        Pos2::new(thumb_rect.left() + stack_inset, thumb_rect.top()),
        Pos2::new(thumb_rect.right() - stack_inset, thumb_rect.top() + 12.0),
    );
    let (stack_bg, stack_stroke) = if ui.visuals().dark_mode {
        (
            Color32::from_rgb(0x3B, 0x45, 0x51),
            Color32::from_rgb(0x4F, 0x5A, 0x67),
        )
    } else {
        (
            ui.visuals().widgets.inactive.bg_fill,
            ui.visuals().window_stroke.color,
        )
    };
    ui.painter().rect(
        stack_rect,
        CornerRadius::same(6),
        stack_bg,
        Stroke::new(1.0, stack_stroke),
        egui::StrokeKind::Inside,
    );
    let cover_rect = Rect::from_min_max(
        Pos2::new(thumb_rect.left(), thumb_rect.top() + SEARCH_STACK_TOP_PAD),
        thumb_rect.max,
    );
    if !link.thumb_url.is_empty()
        && let Some(cache) = thumbs
    {
        cache.paint(ui, cover_rect, &link.thumb_url, HOME_THUMB_RADIUS);
    } else {
        ui.painter().rect_filled(
            cover_rect,
            CornerRadius::same(HOME_THUMB_RADIUS as u8),
            ui.visuals().faint_bg_color,
        );
        paint_collection_glyph(
            ui.painter(),
            cover_rect.center(),
            (cover_rect.height() * 0.24).clamp(16.0, 28.0),
            ui.visuals().weak_text_color(),
            is_mix,
        );
    }
    let badge_text = if is_mix {
        if link.video_count.trim().is_empty() {
            "Mix".to_owned()
        } else {
            format!("Mix · {}", link.video_count.trim())
        }
    } else if link.video_count.trim().is_empty() {
        tr!(phase6_playlist).to_owned()
    } else {
        link.video_count.trim().to_owned()
    };
    let fg = Color32::WHITE;
    let gal = ui
        .painter()
        .layout_no_wrap(badge_text, FontId::proportional(11.0), fg);
    let icon_w = 11.0;
    let pad = vec2(6.0, 3.0);
    let pill_sz = vec2(
        icon_w + 4.0 + gal.size().x + pad.x * 2.0,
        gal.size().y + pad.y * 2.0,
    );
    let pill_rect = Rect::from_min_size(
        Pos2::new(
            cover_rect.right() - 7.0 - pill_sz.x,
            cover_rect.bottom() - 7.0 - pill_sz.y,
        ),
        pill_sz,
    );
    ui.painter().rect_filled(
        pill_rect,
        CornerRadius::same(5),
        Color32::from_rgba_unmultiplied(0, 0, 0, 205),
    );
    paint_collection_glyph(
        ui.painter(),
        Pos2::new(
            pill_rect.left() + pad.x + icon_w * 0.5,
            pill_rect.center().y,
        ),
        9.0,
        fg,
        is_mix,
    );
    ui.painter().galley(
        Pos2::new(
            pill_rect.left() + pad.x + icon_w + 4.0,
            pill_rect.center().y - gal.size().y * 0.5,
        ),
        gal,
        fg,
    );
}

fn paint_search_channel_avatar(
    ui: &mut Ui,
    thumb_rect: Rect,
    link: &DiscoveryLink,
    thumbs: Option<&mut ThumbCache>,
) {
    let avatar_d = (thumb_rect.height() * 0.72).clamp(64.0, 128.0);
    let av_rect = Rect::from_center_size(thumb_rect.center(), vec2(avatar_d, avatar_d));
    if !link.thumb_url.is_empty()
        && let Some(cache) = thumbs
        && let Some((tex_id, size)) = cache.texture(ui, av_rect, &link.thumb_url)
    {
        let uv = super::pages::square_crop_uv(size);
        egui::Image::new((tex_id, av_rect.size()))
            .uv(uv)
            .corner_radius(avatar_d * 0.5)
            .paint_at(ui, av_rect);
        return;
    }
    super::design::paint_initials_avatar(ui, av_rect, &link.title);
}

fn paint_search_link_row(
    ui: &mut Ui,
    link: &DiscoveryLink,
    kind: SearchLinkKind,
    thumbs: Option<&mut ThumbCache>,
    row_w: f32,
) -> Option<UiAction> {
    let (row_w, narrow, pad, gap, thumb_w, thumb_h, row_h) = search_row_metrics(row_w);
    let mid = row_w < 850.0;
    let (card_rect, resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::click());
    if !ui.is_rect_visible(card_rect) {
        return None;
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &link.title));
    let menu_open = search_link_menu_open_for(ui.ctx(), &link.target);
    let pointer_in = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| card_rect.contains(p));
    let hovered = resp.hovered() || pointer_in || resp.has_focus();
    let hov_t = super::design::timed_bool(
        ui,
        resp.id.with("srch-link-hov"),
        hovered || menu_open,
        CARD_HOVER_SECS,
    );
    if hov_t > 0.01 {
        let bg = ui.visuals().window_fill.gamma_multiply(hov_t);
        let stroke_col = if resp.has_focus() {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().window_stroke.color.gamma_multiply(hov_t)
        };
        ui.painter().rect(
            card_rect,
            CornerRadius::same(HOME_CARD_RADIUS as u8),
            bg,
            Stroke::new(if resp.has_focus() { 1.5 } else { 1.0 }, stroke_col),
            egui::StrokeKind::Inside,
        );
    }
    if resp.has_focus() {
        super::design::scroll_focused_into_view(ui, &resp);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let thumb_rect = Rect::from_min_size(card_rect.min + vec2(pad, pad), vec2(thumb_w, thumb_h));
    match kind {
        SearchLinkKind::Playlist => {
            paint_search_playlist_thumb(ui, thumb_rect, link, false, thumbs)
        }
        SearchLinkKind::Mix => paint_search_playlist_thumb(ui, thumb_rect, link, true, thumbs),
        SearchLinkKind::Channel => paint_search_channel_avatar(ui, thumb_rect, link, thumbs),
    }

    let dots_sz = if narrow { 25.0 } else { 29.0 };
    let dots_rect = Rect::from_min_size(
        Pos2::new(card_rect.right() - pad - dots_sz, card_rect.top() + pad),
        vec2(dots_sz, dots_sz),
    );
    let dr = paint_dots_btn(
        ui,
        dots_rect,
        resp.id.with("srch-link-dots"),
        &link.title,
        menu_open,
    );
    let dots_clicked = if dr.clicked() {
        open_search_link_menu(ui.ctx(), &link.target, dr.rect, None);
        true
    } else {
        false
    };

    let copy_right = dots_rect.left() - 6.0;
    let text_rect = Rect::from_min_max(
        Pos2::new(thumb_rect.right() + gap, card_rect.top() + pad + 2.0),
        Pos2::new(
            copy_right.max(thumb_rect.right() + 60.0),
            card_rect.bottom() - pad,
        ),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = if narrow { 3.0 } else { 6.0 };
    let (title_sz, title_lh, meta_sz) = if narrow {
        (13.0, 17.5, 11.0)
    } else if mid {
        (15.0, 20.5, 12.5)
    } else {
        (SEARCH_TITLE_SIZE, 23.0, 13.0)
    };
    paint_clamped_title(
        &mut text_ui,
        &link.title,
        title_sz,
        title_lh,
        text_rect.width(),
        ui.visuals().text_color(),
    );
    let meta = search_link_meta_line(link);
    if !meta.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(meta)
                    .size(meta_sz)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }
    paint_search_tag(
        &mut text_ui,
        match kind {
            SearchLinkKind::Playlist => tr!(phase6_playlist),
            SearchLinkKind::Mix => "Mix",
            SearchLinkKind::Channel => tr!(phase6_channel),
        },
    );

    if resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_search_link_menu(ui.ctx(), &link.target, card_rect, p);
        return None;
    }
    if !dots_clicked && resp.clicked() {
        return Some(UiAction::OpenRemote(link.target.clone()));
    }
    None
}

fn paint_search_card(
    ui: &mut Ui,
    card: &VideoCard,
    card_ctx: &CardViewCtx<'_>,
    mut thumbs: Option<&mut ThumbCache>,
    row_w: f32,
    acts: &mut Vec<UiAction>,
) -> Option<UiAction> {
    let (row_w, narrow, pad, gap, thumb_w, thumb_h, row_h) = search_row_metrics(row_w);
    let mid = row_w < 850.0;
    let sense = if card.unavailable {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (card_rect, resp) = ui.allocate_exact_size(vec2(row_w, row_h), sense);
    if !ui.is_rect_visible(card_rect) {
        return None;
    }
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, !card.unavailable, &card.title)
    });
    let menu_open = card_menu_open_for(ui.ctx(), "search", &card.id);
    let pointer_in = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| card_rect.contains(p));
    let hovered = !card.unavailable && (resp.hovered() || pointer_in || resp.has_focus());
    let hov_t = super::design::timed_bool(
        ui,
        resp.id.with("srch-hov"),
        hovered || menu_open,
        CARD_HOVER_SECS,
    );
    if hov_t > 0.01 {
        let bg = ui.visuals().window_fill.gamma_multiply(hov_t);
        let stroke_col = if resp.has_focus() {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().window_stroke.color.gamma_multiply(hov_t)
        };
        ui.painter().rect(
            card_rect,
            CornerRadius::same(HOME_CARD_RADIUS as u8),
            bg,
            Stroke::new(if resp.has_focus() { 1.5 } else { 1.0 }, stroke_col),
            egui::StrokeKind::Inside,
        );
    }
    if resp.has_focus() {
        super::design::scroll_focused_into_view(ui, &resp);
    }
    if resp.hovered() && !card.unavailable {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let thumb_rect = Rect::from_min_size(card_rect.min + vec2(pad, pad), vec2(thumb_w, thumb_h));
    paint_card_thumb(ui, thumb_rect, card, card_ctx, thumbs.as_deref_mut());
    let qa_clicked = if narrow {
        false
    } else {
        paint_hover_quick_actions(ui, thumb_rect, card, resp.id, hovered, acts)
    };

    let show_dots = !card.unavailable && !card.id.is_empty();
    let dots_sz = if narrow { 25.0 } else { 29.0 };
    let dots_rect = Rect::from_min_size(
        Pos2::new(card_rect.right() - pad - dots_sz, card_rect.top() + pad),
        vec2(dots_sz, dots_sz),
    );
    let dots_clicked = if show_dots {
        let dr = paint_dots_btn(
            ui,
            dots_rect,
            resp.id.with("srch-dots"),
            &card.title,
            menu_open,
        );
        if dr.clicked() {
            open_card_menu(ui.ctx(), card, dr.rect, None, "search");
            true
        } else {
            false
        }
    } else {
        false
    };

    let copy_right = if show_dots {
        dots_rect.left() - 6.0
    } else {
        card_rect.right() - pad
    };
    let text_rect = Rect::from_min_max(
        Pos2::new(thumb_rect.right() + gap, card_rect.top() + pad + 2.0),
        Pos2::new(
            copy_right.max(thumb_rect.right() + 60.0),
            card_rect.bottom() - pad,
        ),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = if narrow { 3.0 } else { 6.0 };
    let (title_sz, title_lh, meta_sz, av_sz) = if narrow {
        (13.0, 17.5, 11.0, 20.0)
    } else if mid {
        (15.0, 20.5, 12.5, SEARCH_AVATAR_SIZE)
    } else {
        (SEARCH_TITLE_SIZE, 23.0, 13.0, SEARCH_AVATAR_SIZE)
    };
    let title_color = if card.unavailable {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    // Exact FP4.5D.3 order: (1) Title, (2) Views & date, (3) Avatar + Channel name, (4) Description (if present).
    paint_clamped_title(
        &mut text_ui,
        &card.title,
        title_sz,
        title_lh,
        text_rect.width(),
        title_color,
    );
    if !card.meta.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(&card.meta)
                    .size(meta_sz)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }
    let mut ch_clicked = false;
    if !card.channel.is_empty() {
        text_ui.add_space(if narrow { 1.0 } else { 3.0 });
        text_ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = if narrow { 5.0 } else { 7.0 };
            let av_sense = if card.channel_id.is_empty() {
                Sense::hover()
            } else {
                Sense::click()
            };
            let (av_rect, av_resp) = ui.allocate_exact_size(vec2(av_sz, av_sz), av_sense);
            paint_card_avatar(ui, av_rect, card, thumbs);
            let ch_resp = ui.add(
                egui::Label::new(
                    RichText::new(&card.channel)
                        .size(meta_sz)
                        .color(ui.visuals().weak_text_color()),
                )
                .truncate()
                .selectable(false)
                .sense(av_sense),
            );
            if !card.channel_id.is_empty() {
                if av_resp.hovered() || ch_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if av_resp.clicked() || ch_resp.clicked() {
                    acts.push(UiAction::OpenRemote(crate::api::RemoteTarget::Channel(
                        card.channel_id.clone(),
                    )));
                    ch_clicked = true;
                }
            }
        });
    }
    if let Some(kind_tag) = if card.is_live {
        Some("Live")
    } else if card.is_upcoming {
        Some("Upcoming")
    } else if card.is_short {
        Some("Short")
    } else {
        None
    } {
        text_ui.add_space(2.0);
        let tag_gal = text_ui.painter().layout_no_wrap(
            kind_tag.to_owned(),
            FontId::proportional(11.0),
            ui.visuals().weak_text_color(),
        );
        let tag_pad = vec2(6.0, 2.5);
        let (tr_rect, _) =
            text_ui.allocate_exact_size(tag_gal.size() + tag_pad * 2.0, Sense::hover());
        text_ui
            .painter()
            .rect_filled(tr_rect, CornerRadius::same(5), ui.visuals().faint_bg_color);
        text_ui.painter().galley(
            tr_rect.min + tag_pad,
            tag_gal,
            ui.visuals().weak_text_color(),
        );
    }

    if !card.unavailable && !card.id.is_empty() && resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_card_menu(ui.ctx(), card, card_rect, p, "search");
        return None;
    }
    if !qa_clicked && !dots_clicked && !ch_clicked && !card.unavailable && resp.clicked() {
        return Some(card_open_morph_action(card, card_ctx, thumb_rect));
    }
    None
}

#[derive(Debug)]
enum SearchBlock<'a> {
    Row(&'a FeedEntry),
    ShortsShelf {
        title: &'a str,
        videos: Vec<&'a VideoCard>,
    },
    Shelf {
        title: &'a str,
        blocks: Vec<SearchBlock<'a>>,
    },
}

/// Groups ordered Search `FeedEntry` items into layout blocks while strictly
/// preserving upstream ordering and explicit shelf boundaries. Consecutive
/// standalone `Short` items form a single portrait Shorts shelf without crossing
/// any intervening content type or explicit shelf boundary.
fn group_search_entries(entries: &[FeedEntry]) -> Vec<SearchBlock<'_>> {
    fn flush_shorts<'a>(shorts: &mut Vec<&'a VideoCard>, out: &mut Vec<SearchBlock<'a>>) {
        if !shorts.is_empty() {
            out.push(SearchBlock::ShortsShelf {
                title: "Shorts",
                videos: std::mem::take(shorts),
            });
        }
    }

    let mut out = Vec::new();
    let mut loose_shorts: Vec<&VideoCard> = Vec::new();
    for entry in entries {
        match entry {
            FeedEntry::Short(card) => loose_shorts.push(card),
            FeedEntry::ShortsShelf(shelf) => {
                flush_shorts(&mut loose_shorts, &mut out);
                if !shelf.videos.is_empty() {
                    out.push(SearchBlock::ShortsShelf {
                        title: shelf.title.as_str(),
                        videos: shelf.videos.iter().collect(),
                    });
                }
            }
            FeedEntry::Shelf(shelf) => {
                flush_shorts(&mut loose_shorts, &mut out);
                let inner = group_search_entries(&shelf.entries);
                if !inner.is_empty() {
                    out.push(SearchBlock::Shelf {
                        title: shelf.title.as_str(),
                        blocks: inner,
                    });
                }
            }
            FeedEntry::Video(_)
            | FeedEntry::Live(_)
            | FeedEntry::Playlist(_)
            | FeedEntry::Mix(_)
            | FeedEntry::Channel(_) => {
                flush_shorts(&mut loose_shorts, &mut out);
                out.push(SearchBlock::Row(entry));
            }
        }
    }
    flush_shorts(&mut loose_shorts, &mut out);
    out
}

fn search_shorts_arrow_visibility(scroll_x: f32, content_w: f32, avail_w: f32) -> (bool, bool) {
    if content_w <= avail_w + 1.0 {
        return (false, false);
    }
    let max_scroll = (content_w - avail_w).max(0.0);
    (scroll_x > 1.0, scroll_x < max_scroll - 1.0)
}

fn search_block_gap(prev: &SearchBlock<'_>, next: &SearchBlock<'_>) -> f32 {
    if matches!(prev, SearchBlock::Row(_)) && matches!(next, SearchBlock::Row(_)) {
        SEARCH_ROW_GAP
    } else {
        SEARCH_SHELF_GAP
    }
}

fn search_shorts_shelf_height(avail_w: f32) -> f32 {
    let (_, _, card_w) = super::home::home_shorts_shelf_metrics(avail_w);
    let thumb_h = (card_w * 1.5).round();
    SEARCH_SHORTS_HEADER_H + thumb_h + 10.0 + SEARCH_SHORTS_META_H
}

fn search_block_height(block: &SearchBlock<'_>, row_w: f32, row_h: f32) -> f32 {
    match block {
        SearchBlock::Row(_) => row_h,
        SearchBlock::ShortsShelf { .. } => search_shorts_shelf_height(row_w),
        SearchBlock::Shelf { title, blocks } => {
            let hdr = if title.trim().is_empty() { 0.0 } else { 28.0 };
            let mut body = 0.0;
            for (i, child) in blocks.iter().enumerate() {
                if i > 0 {
                    body += search_block_gap(&blocks[i - 1], child);
                }
                body += search_block_height(child, row_w, row_h);
            }
            hdr + body
        }
    }
}

fn paint_search_arrow_btn(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    right: bool,
    tooltip: &str,
) -> bool {
    let resp = ui.interact(rect, id, Sense::click()).on_hover_text(tooltip);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fill = if resp.hovered() || resp.has_focus() {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        ui.visuals().window_fill
    };
    let stroke = Stroke::new(
        if resp.has_focus() { 1.5 } else { 1.0 },
        if resp.has_focus() {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().window_stroke.color
        },
    );
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(8),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let c = rect.center();
    let dir = if right { 1.0 } else { -1.0 };
    let st = Stroke::new(1.7, ui.visuals().text_color());
    p.line_segment([c + vec2(-2.5 * dir, -4.5), c + vec2(2.5 * dir, 0.0)], st);
    p.line_segment([c + vec2(2.5 * dir, 0.0), c + vec2(-2.5 * dir, 4.5)], st);
    resp.clicked()
}

fn draw_search_short_card(
    ui: &mut Ui,
    card: &VideoCard,
    card_w: f32,
    narrow: bool,
    thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let thumb_h = (card_w * 1.5).round();
    let card_h = thumb_h + 10.0 + SEARCH_SHORTS_META_H;
    let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    if !ui.is_rect_visible(card_rect) {
        return;
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &card.title));
    let menu_open = card_menu_open_for(ui.ctx(), "search", &card.id);
    let pointer_in = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| card_rect.contains(p));
    let hovered = !card.unavailable && (resp.hovered() || pointer_in || resp.has_focus());
    let hov_t = super::design::timed_bool(
        ui,
        resp.id.with("sshort-hov"),
        hovered || menu_open,
        CARD_HOVER_SECS,
    );
    if resp.has_focus() {
        super::design::scroll_focused_into_view(ui, &resp);
    }
    if resp.hovered() && !card.unavailable {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if hov_t > 0.01 {
        let bg = ui.visuals().window_fill.gamma_multiply(hov_t * 0.65);
        ui.painter().rect_filled(
            card_rect.expand(3.0),
            CornerRadius::same(HOME_CARD_RADIUS as u8),
            bg,
        );
    }

    let thumb_rect = Rect::from_min_size(card_rect.min, vec2(card_w, thumb_h));
    let mut painted = false;
    if !card.unavailable
        && let Some(cache) = thumbs
    {
        let candidates = super::shorts::shorts_thumb_candidates(&card.id, &card.thumbnail_url);
        let tex = cache.texture_hq(ui, &candidates).or_else(|| {
            (!card.thumbnail_url.is_empty())
                .then(|| cache.texture(ui, thumb_rect, &card.thumbnail_url))
                .flatten()
        });
        if let Some((tid, tex_size)) = tex {
            egui::Image::new(egui::load::SizedTexture::new(tid, thumb_rect.size()))
                .uv(super::shorts::cover_uv(tex_size, thumb_rect.size()))
                .corner_radius(CornerRadius::same(SEARCH_SHORTS_THUMB_RADIUS))
                .paint_at(ui, thumb_rect);
            painted = true;
        }
    }
    if !painted {
        ui.painter().rect_filled(
            thumb_rect,
            CornerRadius::same(SEARCH_SHORTS_THUMB_RADIUS),
            ui.visuals().faint_bg_color,
        );
    }

    let info_top = thumb_rect.bottom() + 10.0;
    let dots_rect = Rect::from_min_size(
        Pos2::new(thumb_rect.right() - 27.0, info_top - 2.0),
        vec2(27.0, 28.0),
    );
    let dr = paint_dots_btn(
        ui,
        dots_rect,
        resp.id.with("sshort-dots"),
        &card.title,
        menu_open,
    );
    let dots_clicked = if dr.clicked() {
        open_card_menu(ui.ctx(), card, dr.rect, None, "search");
        true
    } else {
        false
    };

    let text_rect = Rect::from_min_max(
        Pos2::new(thumb_rect.left(), info_top),
        Pos2::new(
            (dots_rect.left() - 2.0).max(thumb_rect.left() + 40.0),
            card_rect.bottom(),
        ),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 3.0;
    let (title_sz, title_lh, meta_sz) = if narrow {
        (13.0, 17.5, 11.0)
    } else {
        (14.0, 19.0, 12.0)
    };
    paint_clamped_title(
        &mut text_ui,
        &card.title,
        title_sz,
        title_lh,
        text_rect.width(),
        if card.unavailable {
            ui.visuals().weak_text_color()
        } else {
            ui.visuals().text_color()
        },
    );
    if !card.meta.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(&card.meta)
                    .size(meta_sz)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }

    if !card.unavailable && !card.id.is_empty() && resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_card_menu(ui.ctx(), card, card_rect, p, "search");
        return;
    }
    if !dots_clicked && !card.unavailable && resp.clicked() {
        acts.push(UiAction::OpenWatch(card.id.clone()));
    }
}

fn draw_search_shorts_shelf(
    ui: &mut Ui,
    shelf_id: usize,
    title: &str,
    videos: &[&VideoCard],
    row_w: f32,
    mut thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    if videos.is_empty() {
        return;
    }
    let narrow = row_w < 560.0;
    let (visible, gap, card_w) = super::home::home_shorts_shelf_metrics(row_w);
    let content_w = videos.len() as f32 * card_w + videos.len().saturating_sub(1) as f32 * gap;
    let max_scroll = (content_w - row_w).max(0.0);

    let scroll_key = videos
        .first()
        .map(|v| v.id.as_str())
        .unwrap_or(title)
        .to_owned();
    let scroll_id = egui::Id::unique(("search-shorts-scroll-x", shelf_id, scroll_key.clone()));
    let mut scroll_x = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(scroll_id))
        .unwrap_or(0.0)
        .clamp(0.0, max_scroll);
    let mut jumped_x: Option<f32> = None;

    ui.allocate_ui_with_layout(
        vec2(row_w, SEARCH_ARROW_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(row_w);
            let (icon_rect, _) = ui.allocate_exact_size(
                vec2(
                    super::home::HOME_SHORTS_ICON_SIZE,
                    super::home::HOME_SHORTS_ICON_SIZE,
                ),
                Sense::hover(),
            );
            super::home::paint_shorts_brand_icon(ui.painter(), icon_rect);
            ui.add_space(4.0);
            let heading = if title.trim().is_empty() {
                "Shorts"
            } else {
                title
            };
            ui.label(
                RichText::new(heading)
                    .size(18.0)
                    .strong()
                    .color(ui.visuals().text_color()),
            );
            let (show_left, show_right) =
                search_shorts_arrow_visibility(scroll_x, content_w, row_w);
            if show_left || show_right {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let step = (card_w + gap) * visible.saturating_sub(1).max(1) as f32;
                    if show_right {
                        let (rr, _) = ui.allocate_exact_size(
                            vec2(SEARCH_ARROW_W, SEARCH_ARROW_H),
                            Sense::hover(),
                        );
                        if paint_search_arrow_btn(
                            ui,
                            egui::Id::unique(("search-shorts-next", shelf_id, scroll_key.clone())),
                            rr,
                            true,
                            "Next Shorts",
                        ) {
                            let target = (scroll_x + step).min(max_scroll);
                            scroll_x = target;
                            jumped_x = Some(target);
                        }
                    }
                    if show_left {
                        let (lr, _) = ui.allocate_exact_size(
                            vec2(SEARCH_ARROW_W, SEARCH_ARROW_H),
                            Sense::hover(),
                        );
                        if paint_search_arrow_btn(
                            ui,
                            egui::Id::unique(("search-shorts-prev", shelf_id, scroll_key.clone())),
                            lr,
                            false,
                            "Previous Shorts",
                        ) {
                            let target = (scroll_x - step).max(0.0);
                            scroll_x = target;
                            jumped_x = Some(target);
                        }
                    }
                });
            }
        },
    );
    ui.allocate_exact_size(vec2(row_w, 12.0), Sense::hover());

    let mut hscroll = egui::ScrollArea::horizontal()
        .id_salt(("search-shorts-hscroll", shelf_id, scroll_key))
        .max_width(row_w)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(tx) = jumped_x {
        hscroll = hscroll.horizontal_scroll_offset(tx);
    }
    let out = hscroll.show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for card in videos {
                draw_search_short_card(ui, card, card_w, narrow, thumbs.as_deref_mut(), acts);
            }
        });
    });
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            scroll_id,
            out.state.clamped_offset().x.clamp(0.0, max_scroll),
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_search_blocks(
    ui: &mut Ui,
    blocks: &[SearchBlock<'_>],
    row_w: f32,
    row_h: f32,
    card_ctx: &CardViewCtx<'_>,
    shelf_seq: &mut usize,
    mut thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    for (idx, block) in blocks.iter().enumerate() {
        if idx > 0 {
            let gap = search_block_gap(&blocks[idx - 1], block);
            ui.allocate_exact_size(vec2(row_w, gap), Sense::hover());
        }
        let h = search_block_height(block, row_w, row_h);
        let y_top = ui.cursor().top();
        let clip = ui.clip_rect();
        if y_top + h < clip.min.y - 80.0 || y_top > clip.max.y + 80.0 {
            if matches!(block, SearchBlock::ShortsShelf { .. }) {
                *shelf_seq += 1;
            }
            ui.allocate_exact_size(vec2(row_w, h), Sense::hover());
            continue;
        }
        match block {
            SearchBlock::Row(entry) => {
                let act = match entry {
                    FeedEntry::Video(card) | FeedEntry::Live(card) | FeedEntry::Short(card) => {
                        paint_search_card(ui, card, card_ctx, thumbs.as_deref_mut(), row_w, acts)
                    }
                    FeedEntry::Playlist(link) => paint_search_link_row(
                        ui,
                        link,
                        SearchLinkKind::Playlist,
                        thumbs.as_deref_mut(),
                        row_w,
                    ),
                    FeedEntry::Mix(link) => paint_search_link_row(
                        ui,
                        link,
                        SearchLinkKind::Mix,
                        thumbs.as_deref_mut(),
                        row_w,
                    ),
                    FeedEntry::Channel(link) => paint_search_link_row(
                        ui,
                        link,
                        SearchLinkKind::Channel,
                        thumbs.as_deref_mut(),
                        row_w,
                    ),
                    FeedEntry::ShortsShelf(_) | FeedEntry::Shelf(_) => None,
                };
                if let Some(act) = act {
                    acts.push(act);
                }
            }
            SearchBlock::ShortsShelf { title, videos } => {
                let sid = *shelf_seq;
                *shelf_seq += 1;
                draw_search_shorts_shelf(
                    ui,
                    sid,
                    title,
                    videos,
                    row_w,
                    thumbs.as_deref_mut(),
                    acts,
                );
            }
            SearchBlock::Shelf {
                title,
                blocks: inner,
            } => {
                if !title.trim().is_empty() {
                    ui.allocate_ui_with_layout(
                        vec2(row_w, 28.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(*title)
                                    .size(18.0)
                                    .strong()
                                    .color(ui.visuals().text_color()),
                            );
                        },
                    );
                }
                draw_search_blocks(
                    ui,
                    inner,
                    row_w,
                    row_h,
                    card_ctx,
                    shelf_seq,
                    thumbs.as_deref_mut(),
                    acts,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn search_entries_scrolled(
    ui: &mut Ui,
    id_salt: &str,
    entries: &[FeedEntry],
    card_ctx: &CardViewCtx<'_>,
    loading: bool,
    pagination_failed: bool,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) -> SearchScrollState {
    let full_w = ui.available_width().max(240.0);
    let (row_w, _, _, _, _, _, row_h) = search_row_metrics(full_w);
    let left_pad = ((full_w - row_w) * 0.5).max(0.0);
    let blocks = group_search_entries(entries);
    let count = entries.len();
    let mut scroll = egui::ScrollArea::vertical().id_salt(id_salt);
    if let Some(y) = pending_scroll_y {
        scroll = scroll.vertical_scroll_offset(y.max(0.0));
    }
    let out = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll.show_viewport(ui, |ui, _viewport| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if left_pad > 0.0 {
                        ui.add_space(left_pad);
                    }
                    ui.vertical(|ui| {
                        ui.set_width(row_w);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let mut shelf_seq = 0usize;
                        draw_search_blocks(
                            ui,
                            &blocks,
                            row_w,
                            row_h,
                            card_ctx,
                            &mut shelf_seq,
                            thumbs,
                            acts,
                        );
                        if loading && count > 0 {
                            ui.allocate_exact_size(vec2(row_w, 8.0), Sense::hover());
                            let (foot_rect, _) =
                                ui.allocate_exact_size(vec2(row_w, 32.0), Sense::hover());
                            let mut foot_ui =
                                ui.new_child(egui::UiBuilder::new().max_rect(foot_rect).layout(
                                    egui::Layout::centered_and_justified(
                                        egui::Direction::LeftToRight,
                                    ),
                                ));
                            foot_ui.spinner();
                        } else if pagination_failed {
                            ui.allocate_exact_size(vec2(row_w, 8.0), Sense::hover());
                            let (foot_rect, _) =
                                ui.allocate_exact_size(vec2(row_w, 28.0), Sense::hover());
                            let mut foot_ui =
                                ui.new_child(egui::UiBuilder::new().max_rect(foot_rect).layout(
                                    egui::Layout::centered_and_justified(
                                        egui::Direction::LeftToRight,
                                    ),
                                ));
                            foot_ui.label(
                                RichText::new("Couldn't load more results. Refresh to try again.")
                                    .size(12.0)
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                    });
                });
            })
        })
        .inner;
    let offset_y = out.state.clamped_offset().y;
    *scroll_y = offset_y;
    SearchScrollState {
        content_h: out.content_size.y,
        offset_y,
        viewport_h: out.inner_rect.height(),
    }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn search_results_scrolled(
    ui: &mut Ui,
    id_salt: &str,
    cards: &[VideoCard],
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    mut thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let (row_w, _, _, _, _, _, row_h) = search_row_metrics(ui.available_width());

    let mut scroll = egui::ScrollArea::vertical().id_salt(id_salt);
    if let Some(y) = pending_scroll_y {
        scroll = scroll.vertical_scroll_offset(y.max(0.0));
    }
    let out = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = SEARCH_ROW_GAP;
            scroll.show_rows(ui, row_h, cards.len(), |ui, row_range| {
                for card in &cards[row_range] {
                    if let Some(act) =
                        paint_search_card(ui, card, card_ctx, thumbs.as_deref_mut(), row_w, acts)
                    {
                        acts.push(act);
                    }
                }
            })
        })
        .inner;
    *scroll_y = out.state.clamped_offset().y;
}

pub(super) fn paint_related_row(
    ui: &mut Ui,
    card: &VideoCard,
    card_ctx: &CardViewCtx<'_>,
    thumbs: Option<&mut ThumbCache>,
    thumb_w: f32,
    thumb_h: f32,
    acts: &mut Vec<UiAction>,
) -> Option<UiAction> {
    let row_w = ui.available_width().max(220.0);
    let row_h = thumb_h + 14.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::click());
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let hovered = resp.hovered() || resp.has_focus();
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov_t = super::design::timed_bool(ui, resp.id.with("rel-hov"), hovered, 0.14);
    if hov_t > 0.01 {
        let bg = ui.visuals().widgets.hovered.bg_fill.gamma_multiply(hov_t);
        let stroke_col = ui.visuals().window_stroke.color.gamma_multiply(hov_t);
        ui.painter().rect(
            rect,
            CornerRadius::same(9),
            bg,
            Stroke::new(1.0, stroke_col),
            egui::StrokeKind::Inside,
        );
    }

    let thumb_rect = Rect::from_min_size(rect.min + vec2(4.0, 7.0), vec2(thumb_w, thumb_h));
    let hide_thumb = ui
        .ctx()
        .data(|d| d.get_temp::<String>(egui::Id::unique("morph-hide-card-id")))
        .is_some_and(|id| id == card.id);
    if !hide_thumb
        && !card.thumbnail_url.is_empty()
        && let Some(cache) = thumbs
    {
        cache.paint(ui, thumb_rect, &card.thumbnail_url, 7.0);
    } else {
        ui.painter().rect_filled(
            thumb_rect,
            CornerRadius::same(7),
            ui.visuals().faint_bg_color,
        );
    }
    ui.ctx().data_mut(|d| {
        let key = egui::Id::unique("visible-card-rects");
        let mut map = d
            .get_temp::<std::collections::HashMap<String, Rect>>(key)
            .unwrap_or_default();
        map.insert(card.id.clone(), thumb_rect);
        d.insert_temp(key, map);
    });
    draw_duration_badge(
        ui,
        thumb_rect,
        card,
        card_ctx.watched_ids.contains(&card.id),
    );

    let text_rect = Rect::from_min_max(
        Pos2::new(thumb_rect.max.x + 10.0, thumb_rect.min.y),
        Pos2::new(rect.max.x - 6.0, rect.max.y - 6.0),
    );
    paint_related_text(ui, text_rect, card);
    video_context_menu(&resp, card, card_ctx, acts);
    if !resp.clicked() {
        return None;
    }
    Some(if card.thumbnail_url.is_empty() {
        UiAction::OpenWatch(card.id.clone())
    } else {
        UiAction::OpenWatchMorph {
            id: card.id.clone(),
            thumb_url: card.thumbnail_url.clone(),
            from: thumb_rect,
        }
    })
}

fn paint_related_text(ui: &mut Ui, text_rect: Rect, card: &VideoCard) {
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 3.0;
    let title_color = if card.unavailable {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    let mut job = egui::text::LayoutJob::single_section(
        card.title.clone(),
        egui::TextFormat {
            font_id: FontId::proportional(12.5),
            color: title_color,
            line_height: Some(17.0),
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: text_rect.width().max(40.0),
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    text_ui.add(egui::Label::new(job).selectable(false));
    if !card.channel.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(&card.channel)
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }
    if !card.meta.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(&card.meta)
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }
}

#[cfg(test)]
pub fn paint_caption_overlay(ui: &Ui, rect: Rect, text: &str) {
    paint_caption_overlay_styled(ui, rect, text, 1.0, 20.0, 205);
}

pub fn paint_caption_overlay_styled(
    ui: &Ui,
    rect: Rect,
    text: &str,
    font_scale: f32,
    bottom_margin: f32,
    bg_alpha: u8,
) {
    if text.trim().is_empty() || rect.width() < 120.0 || rect.height() < 60.0 {
        return;
    }
    let px = (rect.height() * 0.036 * font_scale.clamp(0.6, 2.0)).clamp(11.0, 38.0);
    let font = FontId::proportional(px);
    let max_w = (rect.width() * 0.84).max(100.0);
    let galley = ui
        .painter()
        .layout(text.to_owned(), font, Color32::WHITE, max_w);
    let pad = vec2(12.0, 6.0);
    let box_size = galley.size() + pad * 2.0;
    let min = Pos2::new(
        rect.center().x - box_size.x * 0.5,
        (rect.max.y - box_size.y - bottom_margin.clamp(4.0, rect.height() * 0.6))
            .max(rect.min.y + 8.0),
    );
    let bg = Rect::from_min_size(min, box_size);
    ui.painter().rect_filled(
        bg,
        CornerRadius::same(6),
        Color32::from_black_alpha(bg_alpha),
    );
    ui.painter().galley(bg.min + pad, galley, Color32::WHITE);
}

#[cfg(test)]
pub fn chapters_bar(ui: &mut Ui, chapters: &[Chapter], current_pos: f64, acts: &mut Vec<UiAction>) {
    chapters_bar_with_source(ui, chapters, false, current_pos, acts);
}

pub fn chapters_bar_with_source(
    ui: &mut Ui,
    chapters: &[Chapter],
    official: bool,
    current_pos: f64,
    acts: &mut Vec<UiAction>,
) {
    if chapters.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(if official {
                "Chapters (Official)"
            } else {
                "Chapters (Description)"
            })
            .size(11.5)
            .color(ui.visuals().weak_text_color()),
        );
        if ui.small_button("< Ch").clicked() {
            acts.push(UiAction::ChapterStep(false));
        }
        if ui.small_button("Ch >").clicked() {
            acts.push(UiAction::ChapterStep(true));
        }
        for (idx, ch) in chapters.iter().enumerate() {
            let next_secs = chapters.get(idx + 1).map_or(f64::INFINITY, |n| n.secs);
            let active = current_pos >= ch.secs && current_pos < next_secs;
            let text = RichText::new(format!("{} {}", ch.label, ch.title)).size(12.0);
            let btn = egui::Button::new(text)
                .fill(if active {
                    ui.visuals().selection.bg_fill
                } else {
                    ui.visuals().faint_bg_color
                })
                .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color));
            if ui.add(btn).clicked() {
                acts.push(UiAction::Seek(ch.secs));
            }
        }
    });
}

pub fn paint_rich_text_interactive(ui: &mut Ui, text: &str, acts: &mut Vec<UiAction>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for tok in parse_rich_tokens(text) {
            match tok {
                RichToken::Text(t) => {
                    for part in t.split('\n') {
                        if !part.is_empty() {
                            ui.label(
                                RichText::new(part)
                                    .size(12.5)
                                    .color(ui.visuals().text_color()),
                            );
                        }
                    }
                }
                RichToken::Timestamp { label, secs } => {
                    if ui.small_button(label).clicked() {
                        acts.push(UiAction::Seek(secs));
                    }
                }
                RichToken::Hashtag(tag) => {
                    if ui.link(tag.clone()).clicked() {
                        acts.push(UiAction::SubmitSearch(tag));
                    }
                }
                RichToken::YouTube { display, raw } => {
                    if ui
                        .link(display)
                        .on_hover_text("Open inside yt-rs")
                        .clicked()
                    {
                        acts.push(UiAction::OpenYouTubeInput(raw));
                    }
                }
                RichToken::Url { display, target } => {
                    if ui
                        .link(display)
                        .on_hover_text(format!("Open in browser: {target}"))
                        .clicked()
                    {
                        acts.push(UiAction::OpenExternalUrl(target));
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod fp45d3_tests {
    use super::*;
    use crate::api::{ChipOption, SearchFilter, SearchGroup};

    fn sample_card(id: &str) -> VideoCard {
        VideoCard {
            id: id.to_owned(),
            title: "Rust Async Patterns Explained".to_owned(),
            channel: "Systems Lab".to_owned(),
            channel_id: "UC123456".to_owned(),
            channel_avatar: String::new(),
            meta: "42K views · 3 days ago".to_owned(),
            duration: "12:34".to_owned(),
            thumbnail_url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
            is_short: false,
            is_live: false,
            is_upcoming: false,
            unavailable: false,
            set_video_id: None,
        }
    }

    fn find_ak_rect(out: &egui::FullOutput, needle: &str) -> Option<Rect> {
        let up = out.platform_output.accesskit_update.as_ref()?;
        up.nodes.iter().find_map(|(_, node)| {
            let label = node.label()?;
            if label.contains(needle) {
                let b = node.bounds()?;
                Some(Rect::from_min_max(
                    Pos2::new(b.x0 as f32, b.y0 as f32),
                    Pos2::new(b.x1 as f32, b.y1 as f32),
                ))
            } else {
                None
            }
        })
    }

    fn shape_has_fill(shape: &egui::Shape, want: Color32) -> bool {
        match shape {
            egui::Shape::Rect(r) => r.fill == want,
            egui::Shape::Vec(v) => v.iter().any(|s| shape_has_fill(s, want)),
            _ => false,
        }
    }

    fn collect_rect_fills(shape: &egui::Shape, out: &mut Vec<Color32>) {
        match shape {
            egui::Shape::Rect(r) if r.fill != Color32::TRANSPARENT => out.push(r.fill),
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_rect_fills(s, out);
                }
            }
            _ => {}
        }
    }

    fn has_menu_bg(out: &egui::FullOutput, dark: bool) -> bool {
        let want = super::super::design::menu_bg(dark);
        out.shapes.iter().any(|s| shape_has_fill(&s.shape, want))
    }

    fn rect_fills_debug(out: &egui::FullOutput) -> Vec<Color32> {
        let mut fills = Vec::new();
        for s in &out.shapes {
            collect_rect_fills(&s.shape, &mut fills);
        }
        fills
    }

    #[test]
    fn fp45d3_design_tokens_exact() {
        assert_eq!(HOME_THUMB_RADIUS, 10.0);
        assert_eq!(HOME_CARD_RADIUS, 12.0);
        assert_eq!(HOME_GAP_X, 17.0);
        assert_eq!(HOME_GAP_Y, 21.0);
        assert_eq!(HOME_AVATAR_SIZE, 33.0);
        assert_eq!(SEARCH_AVATAR_SIZE, 24.0);
        assert_eq!(HOME_TITLE_SIZE, 14.0);
        assert_eq!(SEARCH_TITLE_SIZE, 17.0);
        assert!((CARD_HOVER_SECS - 0.14).abs() < f32::EPSILON);
        assert!((MENU_ENTER_SECS - 0.15).abs() < f64::EPSILON);
        assert!((CONTENT_FADE_SECS - 0.18).abs() < f32::EPSILON);
        assert!((SKELETON_SHIMMER_SECS - 1.2).abs() < f64::EPSILON);
        assert_eq!(
            super::super::design::menu_bg(true),
            Color32::from_rgba_unmultiplied(8, 8, 8, 212)
        );
        assert_eq!(
            super::super::design::menu_bg(false),
            Color32::from_rgba_unmultiplied(248, 248, 248, 212)
        );
    }

    #[test]
    fn fp45d3_search_card_metadata_order_and_click() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let card = sample_card("srch1");
        let card_ctx = CardViewCtx::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 500.0));
        let mut scroll_y = 0.0;
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                search_results_scrolled(
                    ui,
                    "t-search",
                    std::slice::from_ref(&card),
                    &card_ctx,
                    &mut scroll_y,
                    None,
                    None,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();
        let text_pos = |needle: &str| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text.contains(needle) => Some(t.pos),
                _ => None,
            })
        };
        let title_p = text_pos("Rust Async").expect("search title missing");
        let meta_p = text_pos("42K views").expect("search meta missing");
        let ch_p = text_pos("Systems Lab").expect("search channel missing");
        assert!(
            title_p.y < meta_p.y,
            "title must precede meta: {title_p:?} vs {meta_p:?}"
        );
        assert!(
            meta_p.y < ch_p.y,
            "meta must precede channel: {meta_p:?} vs {ch_p:?}"
        );

        let av_circle = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Circle(c) if (c.radius - SEARCH_AVATAR_SIZE * 0.5).abs() < 0.6 => {
                    Some(c)
                }
                _ => None,
            })
            .next()
            .expect("24px search avatar circle missing");
        assert!(
            av_circle.center.x < ch_p.x,
            "avatar must sit immediately before channel name"
        );
        assert!(
            (av_circle.center.y - (ch_p.y + 8.0)).abs() < 12.0,
            "avatar must align with channel row, not title ({:?} vs {:?})",
            av_circle.center,
            ch_p
        );

        let click_pos = Pos2::new(title_p.x + 12.0, title_p.y + 6.0);
        let mut run_ev = |events| {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    search_results_scrolled(
                        ui,
                        "t-search",
                        std::slice::from_ref(&card),
                        &card_ctx,
                        &mut scroll_y,
                        None,
                        None,
                        &mut acts,
                    );
                },
            );
            o.textures_delta.clear();
        };
        run_ev(vec![
            egui::Event::PointerMoved(click_pos),
            egui::Event::PointerButton {
                pos: click_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        run_ev(vec![egui::Event::PointerButton {
            pos: click_pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::OpenWatchMorph { id, .. } if id == "srch1")),
            "expected OpenWatchMorph for srch1, got {acts:?}"
        );
    }

    #[test]
    fn fp45d3_home_dots_menu_near_black_and_action() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Light, true);
        let card = sample_card("home1");
        let card_ctx = CardViewCtx::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 620.0));
        let mut scroll_y = 0.0;
        let mut acts = Vec::new();
        let mut run_home = |events, acts: &mut Vec<UiAction>| {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    home_grid_scrolled(
                        ui,
                        "t-home",
                        std::slice::from_ref(&card),
                        &card_ctx,
                        &mut scroll_y,
                        None,
                        None,
                        acts,
                    );
                    draw_card_action_menu(ui.ctx(), "home", &card_ctx, acts);
                },
            );
            o.textures_delta.clear();
            o
        };
        let o0 = run_home(vec![], &mut acts);
        let dots_rect = find_ak_rect(&o0, "More actions for Rust Async").expect("dots missing");
        let dp = dots_rect.center();
        run_home(
            vec![
                egui::Event::PointerMoved(dp),
                egui::Event::PointerButton {
                    pos: dp,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut acts,
        );
        run_home(
            vec![egui::Event::PointerButton {
                pos: dp,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut acts,
        );
        assert!(
            acts.is_empty(),
            "opening dots menu must not open Watch: {acts:?}"
        );
        // Two warmup frames so egui::Area bounds settle before click.
        let _ = run_home(vec![], &mut acts);
        let o_open = run_home(vec![], &mut acts);
        assert!(
            has_menu_bg(&o_open, false),
            "home menu in Light mode must use RGBA(248,248,248,212): open={}, fills={:?}",
            card_menu_open_for(&ctx, "home", "home1"),
            rect_fills_debug(&o_open)
        );
        let item_rect = find_ak_rect(&o_open, "Copy Video ID").expect("Copy Video ID missing");
        let ip = item_rect.center();
        run_home(
            vec![
                egui::Event::PointerMoved(ip),
                egui::Event::PointerButton {
                    pos: ip,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut acts,
        );
        run_home(
            vec![egui::Event::PointerButton {
                pos: ip,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut acts,
        );
        assert!(
            acts.contains(&UiAction::CopyText("home1".to_owned())),
            "expected CopyText(home1), got {acts:?}"
        );
        assert!(!card_menu_open_for(&ctx, "home", "home1"));
    }

    fn click_at(
        pos: Pos2,
        run: &mut dyn FnMut(Vec<egui::Event>, &mut Vec<UiAction>) -> egui::FullOutput,
        acts: &mut Vec<UiAction>,
    ) {
        run(
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            acts,
        );
        let mut o = run(
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            acts,
        );
        o.textures_delta.clear();
    }

    #[test]
    fn fp45d6_add_to_playlist_submenu_dispatches_action() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Light, true);
        let card = sample_card("plvid1");
        let playlists = [CollectionSummary {
            id: 7,
            kind: CollectionKind::Playlist,
            name: "Road Trip Mix".to_owned(),
            item_count: 0,
            updated_at: 0,
            cover_thumb_url: String::new(),
        }];
        let card_ctx = CardViewCtx {
            playlists: &playlists,
            ..Default::default()
        };
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 620.0));
        let mut scroll_y = 0.0;
        let mut acts = Vec::new();
        let mut run_home = |events, acts: &mut Vec<UiAction>| {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    home_grid_scrolled(
                        ui,
                        "t-pl",
                        std::slice::from_ref(&card),
                        &card_ctx,
                        &mut scroll_y,
                        None,
                        None,
                        acts,
                    );
                    draw_card_action_menu(ui.ctx(), "home", &card_ctx, acts);
                },
            );
            o.textures_delta.clear();
            o
        };
        // Open the three-dot card menu.
        let o0 = run_home(vec![], &mut acts);
        let dots_rect = find_ak_rect(&o0, "More actions for Rust Async").expect("dots missing");
        click_at(dots_rect.center(), &mut run_home, &mut acts);
        let _ = run_home(vec![], &mut acts);
        let o_open = run_home(vec![], &mut acts);
        assert!(
            card_menu_open_for(&ctx, "home", "plvid1"),
            "dots menu should be open"
        );
        // Click the "Add to Playlist" submenu button in the open card menu.
        let sub_rect = find_ak_rect(&o_open, "Add to Playlist").expect("Add to Playlist missing");
        click_at(sub_rect.center(), &mut run_home, &mut acts);
        // Warmup frames: the popup runs an invisible sizing pass when it opens.
        let _ = run_home(vec![], &mut acts);
        let o_sub = run_home(vec![], &mut acts);
        // Click the playlist name inside the opened submenu.
        let pl_rect = find_ak_rect(&o_sub, "Road Trip Mix").expect("playlist entry missing");
        click_at(pl_rect.center(), &mut run_home, &mut acts);
        let _ = run_home(vec![], &mut acts);
        assert!(
            acts.iter().any(
                |a| matches!(a, UiAction::AddCardToPlaylist { collection_id, card }
                    if *collection_id == 7 && card.id == "plvid1")
            ),
            "expected AddCardToPlaylist(collection 7, plvid1), got {acts:?}"
        );
    }

    #[test]
    fn fp45d3_search_filter_popup_near_black_and_chip() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Light, true);
        let groups = vec![SearchGroup {
            title: "Upload date".to_owned(),
            options: vec![],
        }];
        let chips = vec![ChipOption {
            title: "Music".to_owned(),
            continuation: None,
            browse_params: None,
            search_params: Some("EgIQAQ%3D%3D".to_owned()),
            selected: false,
        }];
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(960.0, 540.0));
        let mut acts = Vec::new();
        let run_f = |events, acts: &mut Vec<UiAction>| {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    super::super::discovery::search_filter(
                        ui,
                        SearchFilter::All,
                        false,
                        &groups,
                        &chips,
                        acts,
                    );
                },
            );
            o.textures_delta.clear();
            o
        };
        let o0 = run_f(vec![], &mut acts);
        let trig = find_ak_rect(&o0, tr!(phase6_search_filters)).expect("filters trigger missing");
        let tp = trig.center();
        run_f(
            vec![
                egui::Event::PointerMoved(tp),
                egui::Event::PointerButton {
                    pos: tp,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut acts,
        );
        run_f(
            vec![egui::Event::PointerButton {
                pos: tp,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut acts,
        );
        let _ = run_f(vec![], &mut acts);
        let o_open = run_f(vec![], &mut acts);
        assert!(
            has_menu_bg(&o_open, false),
            "search filter popup in Light mode must use RGBA(248,248,248,212): fills={:?}",
            rect_fills_debug(&o_open)
        );
        assert!(
            o_open.shapes.iter().any(|s| match &s.shape {
                egui::Shape::Text(t) => t.galley.job.text.contains("Upload date"),
                _ => false,
            }),
            "search filter popup should render group header"
        );
        run_f(
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut acts,
        );
        let o_closed = run_f(vec![], &mut acts);
        assert!(
            !has_menu_bg(&o_closed, false),
            "Escape must close filter popup"
        );
        let chip_rect = find_ak_rect(&o_closed, "Music").expect("Music chip missing");
        let cp = chip_rect.center();
        run_f(
            vec![
                egui::Event::PointerMoved(cp),
                egui::Event::PointerButton {
                    pos: cp,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut acts,
        );
        run_f(
            vec![egui::Event::PointerButton {
                pos: cp,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut acts,
        );
        assert!(
            acts.iter().any(|a| matches!(a, UiAction::ApplyChip(_))),
            "expected ApplyChip, got {acts:?}"
        );
    }

    #[test]
    fn fp45d3_channel_click_opens_channel_on_home_and_search() {
        for is_search in [false, true] {
            let ctx = egui::Context::default();
            super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
            let card = sample_card("chclk1");
            let card_ctx = CardViewCtx::default();
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 520.0));
            let mut scroll_y = 0.0;
            let mut acts = Vec::new();
            let mut run = |events, acts: &mut Vec<UiAction>| {
                let mut o = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if is_search {
                            search_results_scrolled(
                                ui,
                                "t-ch-s",
                                std::slice::from_ref(&card),
                                &card_ctx,
                                &mut scroll_y,
                                None,
                                None,
                                acts,
                            );
                        } else {
                            home_grid_scrolled(
                                ui,
                                "t-ch-h",
                                std::slice::from_ref(&card),
                                &card_ctx,
                                &mut scroll_y,
                                None,
                                None,
                                acts,
                            );
                        }
                    },
                );
                o.textures_delta.clear();
                o
            };
            let o0 = run(vec![], &mut acts);
            let ch_pos = o0
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text.contains("Systems Lab") => {
                        Some(t.pos + vec2(8.0, 6.0))
                    }
                    _ => None,
                })
                .expect("channel label missing");
            run(
                vec![
                    egui::Event::PointerMoved(ch_pos),
                    egui::Event::PointerButton {
                        pos: ch_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                &mut acts,
            );
            run(
                vec![egui::Event::PointerButton {
                    pos: ch_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                &mut acts,
            );
            let want = UiAction::OpenRemote(crate::api::RemoteTarget::Channel("UC123456".into()));
            assert!(acts.contains(&want), "search={is_search}: got {acts:?}");
            assert!(
                !acts
                    .iter()
                    .any(|a| matches!(a, UiAction::OpenWatch(_) | UiAction::OpenWatchMorph { .. })),
                "search={is_search}: channel click must not open Watch: {acts:?}"
            );
        }
    }

    #[test]
    fn fp45d6b2_mixed_search_preserves_order_and_routes_links() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let entries = vec![
            FeedEntry::Video(VideoCard {
                id: "vid_a_00001".into(),
                title: "Video A Title".into(),
                channel: "Channel A".into(),
                meta: "10K views".into(),
                duration: "5:00".into(),
                ..Default::default()
            }),
            FeedEntry::Playlist(DiscoveryLink {
                title: "Playlist B Title".into(),
                target: RemoteTarget::Playlist("PL123456".into()),
                owner: "Owner B".into(),
                video_count: "14 videos".into(),
                thumb_url: String::new(),
            }),
            FeedEntry::Video(VideoCard {
                id: "vid_c_00002".into(),
                title: "Video C Title".into(),
                channel: "Channel C".into(),
                meta: "2K views".into(),
                duration: "3:30".into(),
                ..Default::default()
            }),
            FeedEntry::Channel(DiscoveryLink {
                title: "Channel D Title".into(),
                target: RemoteTarget::Channel("UC987654".into()),
                owner: "@chand".into(),
                video_count: "100K subscribers".into(),
                thumb_url: String::new(),
            }),
        ];
        let card_ctx = CardViewCtx::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 900.0));
        let mut scroll_y = 0.0;
        let mut acts = Vec::new();
        let mut run = |events, acts: &mut Vec<UiAction>| {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    search_entries_scrolled(
                        ui,
                        "t-mixed-search",
                        &entries,
                        &card_ctx,
                        false,
                        false,
                        &mut scroll_y,
                        None,
                        None,
                        acts,
                    );
                    draw_search_link_menu(ui.ctx(), acts);
                },
            );
            o.textures_delta.clear();
            o
        };
        let o0 = run(vec![], &mut acts);
        let y_of = |needle: &str| {
            o0.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text.contains(needle) => Some(t.pos.y),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing text {needle}"))
        };
        let ya = y_of("Video A Title");
        let yb = y_of("Playlist B Title");
        let yc = y_of("Video C Title");
        let yd = y_of("Channel D Title");
        assert!(
            ya < yb && yb < yc && yc < yd,
            "order broken: A={ya} B={yb} C={yc} D={yd}"
        );
        // Verify playlist metadata and no overlap between adjacent rows.
        assert!(o0.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.job.text.contains("Owner B · 14 videos"),
            _ => false,
        }));
        let (_, _, _, _, _, _, row_h) = search_row_metrics(screen.width());
        let stride = row_h + SEARCH_ROW_GAP;
        assert!(
            ((yb - ya) - stride).abs() < 1.0 && ((yc - yb) - stride).abs() < 1.0,
            "uniform stride expected ({stride}): A={ya} B={yb} C={yc}"
        );

        type Runner<'a> =
            &'a mut dyn FnMut(Vec<egui::Event>, &mut Vec<UiAction>) -> egui::FullOutput;
        let click = |pos: Pos2, run: Runner<'_>, acts: &mut Vec<UiAction>| {
            run(
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                acts,
            );
            run(
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                acts,
            );
        };
        let pl_pos = Pos2::new(480.0, yb + 12.0);
        click(pl_pos, &mut run, &mut acts);
        assert!(
            acts.contains(&UiAction::OpenRemote(RemoteTarget::Playlist(
                "PL123456".into()
            ))),
            "playlist click failed: {acts:?}"
        );
        acts.clear();

        let ch_pos = Pos2::new(480.0, yd + 12.0);
        click(ch_pos, &mut run, &mut acts);
        assert!(
            acts.contains(&UiAction::OpenRemote(RemoteTarget::Channel(
                "UC987654".into()
            ))),
            "channel click failed: {acts:?}"
        );
        acts.clear();

        // Open playlist 3-dot menu and assert RGBA(8,8,8,240) background.
        let pl_dots = find_ak_rect(&o0, "More actions for Playlist B Title")
            .expect("playlist 3-dot button missing");
        click(pl_dots.center(), &mut run, &mut acts);
        let _ = run(vec![], &mut acts);
        let o_menu = run(vec![], &mut acts);
        let want_bg = Color32::from_rgba_unmultiplied(8, 8, 8, 240);
        assert!(
            o_menu
                .shapes
                .iter()
                .any(|s| shape_has_fill(&s.shape, want_bg)),
            "search link menu must use RGBA(8,8,8,240): fills={:?}",
            rect_fills_debug(&o_menu)
        );
    }

    #[test]
    fn fp45d6b2_search_playlist_only_and_auto_pagination_guards() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let entries = vec![FeedEntry::Playlist(DiscoveryLink {
            title: "Only Playlist".into(),
            target: RemoteTarget::Playlist("PLonly01".into()),
            owner: "Curator".into(),
            video_count: "7 videos".into(),
            thumb_url: String::new(),
        })];
        let card_ctx = CardViewCtx::default();
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut scroll_y = 0.0;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        let mut run_page = |time: f64,
                            cont: Option<&str>,
                            in_flight: bool,
                            failed: bool,
                            acts: &mut Vec<UiAction>| {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    super::super::pages::search_page(
                        ui,
                        &super::super::pages::SearchPageProps {
                            query: "only playlists",
                            loading: false,
                            offline_note: None,
                            recent_searches: &[],
                            entries: &entries,
                            continuation: cont,
                            in_flight,
                            pagination_failed: failed,
                            card_ctx: &card_ctx,
                        },
                        &mut scroll_y,
                        None,
                        &mut thumbs,
                        acts,
                    );
                },
            );
            o.textures_delta.clear();
            o
        };

        let mut acts = Vec::new();
        let o0 = run_page(1.0, Some("tok_1"), false, false, &mut acts);
        assert!(find_ak_rect(&o0, "Load More").is_none());
        assert!(!o0.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.job.text.contains("No matching results"),
            _ => false,
        }));
        assert!(
            acts.contains(&UiAction::LoadMoreBrowse),
            "expected auto-load on short playlist-only page: {acts:?}"
        );

        // In-flight guard prevents duplicate fetch.
        acts.clear();
        let _ = run_page(1.2, Some("tok_1"), true, false, &mut acts);
        assert!(acts.is_empty(), "in_flight must suppress LoadMoreBrowse");

        // Cooldown prevents immediate retry within 2.0s for the same token.
        let _ = run_page(1.5, Some("tok_1"), false, false, &mut acts);
        assert!(acts.is_empty(), "cooldown must suppress repeat token");

        // Failure stops auto-retry even after cooldown expires.
        let o_err = run_page(10.0, Some("tok_1"), false, true, &mut acts);
        assert!(acts.is_empty(), "failed continuation must not auto-retry");
        assert!(o_err.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.job.text.contains("Couldn't load more results"),
            _ => false,
        }));

        // Terminal page (None) stops cleanly.
        let _ = run_page(20.0, None, false, false, &mut acts);
        assert!(
            acts.is_empty(),
            "terminal page must not emit LoadMoreBrowse"
        );
    }

    #[test]
    fn fp45d6b2_search_auto_pagination_threshold_and_scroll_preserved() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let mut entries: Vec<FeedEntry> = (0..20)
            .map(|i| {
                FeedEntry::Video(VideoCard {
                    id: format!("vid_{i:06}"),
                    title: format!("Result {i}"),
                    channel: "Channel".into(),
                    meta: "1K views".into(),
                    duration: "2:00".into(),
                    ..Default::default()
                })
            })
            .collect();
        let card_ctx = CardViewCtx::default();
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut scroll_y = 0.0;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 500.0));
        let mut run_p = |time: f64,
                         list: &[FeedEntry],
                         pending: Option<f32>,
                         cont: Option<&str>,
                         acts: &mut Vec<UiAction>| {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    super::super::pages::search_page(
                        ui,
                        &super::super::pages::SearchPageProps {
                            query: "scroll test",
                            loading: false,
                            offline_note: None,
                            recent_searches: &[],
                            entries: list,
                            continuation: cont,
                            in_flight: false,
                            pagination_failed: false,
                            card_ctx: &card_ctx,
                        },
                        &mut scroll_y,
                        pending,
                        &mut thumbs,
                        acts,
                    );
                },
            );
            o.textures_delta.clear();
            scroll_y
        };

        let mut acts = Vec::new();
        // Far from bottom: no auto-load triggered.
        let saved_scroll = run_p(1.0, &entries, Some(400.0), Some("tok_a"), &mut acts);
        assert!(
            acts.is_empty(),
            "far from bottom must not trigger LoadMoreBrowse: {acts:?}"
        );
        assert!(
            saved_scroll > 300.0,
            "expected scrolled offset, got {saved_scroll}"
        );

        // Appending more entries preserves scroll position without resetting to 0.
        for i in 20..25 {
            entries.push(FeedEntry::Video(VideoCard {
                id: format!("vid_{i:06}"),
                title: format!("Result {i}"),
                channel: "Channel".into(),
                meta: "1K views".into(),
                duration: "2:00".into(),
                ..Default::default()
            }));
        }
        let after_append = run_p(2.0, &entries, None, Some("tok_b"), &mut acts);
        assert!(
            (after_append - saved_scroll).abs() < 1.0,
            "append reset scroll: before={saved_scroll} after={after_append}"
        );

        // Scrolling near the bottom (within 420px) triggers auto-load.
        let _ = run_p(3.0, &entries, Some(99999.0), Some("tok_b"), &mut acts);
        assert!(
            acts.contains(&UiAction::LoadMoreBrowse),
            "near bottom must trigger LoadMoreBrowse: {acts:?}"
        );
    }

    #[test]
    fn fp45d11a2b_search_groups_preserve_order_multiple_shelves_and_loose_shorts() {
        let vid = |id: &str| {
            FeedEntry::Video(VideoCard {
                id: id.into(),
                title: format!("Video {id}"),
                ..Default::default()
            })
        };
        let short = |id: &str| {
            FeedEntry::Short(VideoCard {
                id: id.into(),
                title: format!("Short {id}"),
                is_short: true,
                ..Default::default()
            })
        };
        let pl = |id: &str| {
            FeedEntry::Playlist(DiscoveryLink {
                title: format!("Playlist {id}"),
                target: RemoteTarget::Playlist(id.into()),
                owner: "Owner".into(),
                video_count: "12 videos".into(),
                thumb_url: String::new(),
            })
        };
        let mix = |id: &str| {
            FeedEntry::Mix(DiscoveryLink {
                title: format!("Mix {id}"),
                target: RemoteTarget::Playlist(id.into()),
                owner: String::new(),
                video_count: String::new(),
                thumb_url: String::new(),
            })
        };
        let ch = |id: &str| {
            FeedEntry::Channel(DiscoveryLink {
                title: format!("Channel {id}"),
                target: RemoteTarget::Channel(id.into()),
                owner: "@chan".into(),
                video_count: "50K subscribers".into(),
                thumb_url: String::new(),
            })
        };
        let shelf = |title: &str, ids: &[&str]| {
            FeedEntry::ShortsShelf(crate::api::ShortsShelf {
                title: title.into(),
                videos: ids
                    .iter()
                    .map(|id| VideoCard {
                        id: (*id).into(),
                        title: format!("Shelf Short {id}"),
                        is_short: true,
                        ..Default::default()
                    })
                    .collect(),
            })
        };

        // Interleaved order with two explicit Shorts shelves and two separate loose Short runs.
        let entries = vec![
            vid("v1"),
            shelf("Shorts", &["s1", "s2"]),
            pl("PL001"),
            vid("v2"),
            mix("RD001"),
            short("ls1"),
            short("ls2"),
            ch("UC001"),
            short("ls3"),
            shelf("More Shorts", &["s3"]),
        ];
        let blocks = group_search_entries(&entries);
        assert_eq!(blocks.len(), 9);
        assert!(matches!(blocks[0], SearchBlock::Row(FeedEntry::Video(_))));
        assert!(matches!(
            &blocks[1],
            SearchBlock::ShortsShelf { title: "Shorts", videos } if videos.len() == 2
        ));
        assert!(matches!(
            blocks[2],
            SearchBlock::Row(FeedEntry::Playlist(_))
        ));
        assert!(matches!(blocks[3], SearchBlock::Row(FeedEntry::Video(_))));
        assert!(matches!(blocks[4], SearchBlock::Row(FeedEntry::Mix(_))));
        assert!(matches!(
            &blocks[5],
            SearchBlock::ShortsShelf { title: "Shorts", videos }
                if videos.iter().map(|v| v.id.as_str()).collect::<Vec<_>>() == ["ls1", "ls2"]
        ));
        assert!(matches!(blocks[6], SearchBlock::Row(FeedEntry::Channel(_))));
        assert!(matches!(
            &blocks[7],
            SearchBlock::ShortsShelf { title: "Shorts", videos }
                if videos.iter().map(|v| v.id.as_str()).collect::<Vec<_>>() == ["ls3"]
        ));
        assert!(matches!(
            &blocks[8],
            SearchBlock::ShortsShelf { title: "More Shorts", videos }
                if videos.iter().map(|v| v.id.as_str()).collect::<Vec<_>>() == ["s3"]
        ));
    }

    #[test]
    fn fp45d11a2b_search_shorts_arrows_and_breakpoints_match_spec() {
        let (c5, _, _) = super::super::home::home_shorts_shelf_metrics(1300.0);
        let (c4, _, _) = super::super::home::home_shorts_shelf_metrics(1000.0);
        let (c3, _, _) = super::super::home::home_shorts_shelf_metrics(700.0);
        let (c2, _, _) = super::super::home::home_shorts_shelf_metrics(400.0);
        let (c1, _, _) = super::super::home::home_shorts_shelf_metrics(260.0);
        assert_eq!([c5, c4, c3, c2, c1], [5, 4, 3, 2, 1]);

        assert_eq!(
            search_shorts_arrow_visibility(0.0, 600.0, 800.0),
            (false, false)
        );
        assert_eq!(
            search_shorts_arrow_visibility(0.0, 1200.0, 800.0),
            (false, true)
        );
        assert_eq!(
            search_shorts_arrow_visibility(200.0, 1200.0, 800.0),
            (true, true)
        );
        assert_eq!(
            search_shorts_arrow_visibility(400.0, 1200.0, 800.0),
            (true, false)
        );
    }

    #[test]
    fn fp45d11a2b_search_renders_shorts_shelf_mix_playlist_and_channel_in_order() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let entries = vec![
            FeedEntry::Video(VideoCard {
                id: "vid_1".into(),
                title: "First Normal Video".into(),
                channel: "Alpha Channel".into(),
                meta: "50K views · 2 days ago".into(),
                duration: "8:10".into(),
                ..Default::default()
            }),
            FeedEntry::ShortsShelf(crate::api::ShortsShelf {
                title: "Shorts".into(),
                videos: (0..6)
                    .map(|i| VideoCard {
                        id: format!("sh_{i}"),
                        title: format!("Portrait Short {i}"),
                        meta: format!("{}K views", i + 1),
                        is_short: true,
                        ..Default::default()
                    })
                    .collect(),
            }),
            FeedEntry::Mix(DiscoveryLink {
                title: "Radio Mix One".into(),
                target: RemoteTarget::Playlist("RDmix001".into()),
                owner: String::new(),
                video_count: String::new(),
                thumb_url: String::new(),
            }),
            FeedEntry::Playlist(DiscoveryLink {
                title: "Study Playlist One".into(),
                target: RemoteTarget::Playlist("PLstudy01".into()),
                owner: "Tutor".into(),
                video_count: "18 videos".into(),
                thumb_url: String::new(),
            }),
            FeedEntry::Channel(DiscoveryLink {
                title: "Creator Channel One".into(),
                target: RemoteTarget::Channel("UCcreator01".into()),
                owner: "@creator".into(),
                video_count: "120K subscribers".into(),
                thumb_url: String::new(),
            }),
        ];
        let card_ctx = CardViewCtx::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 1400.0));
        let mut scroll_y = 0.0;
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                search_entries_scrolled(
                    ui,
                    "t-fp45d11a2b-mixed",
                    &entries,
                    &card_ctx,
                    false,
                    false,
                    &mut scroll_y,
                    None,
                    None,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();
        let y_of = |needle: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text.contains(needle) => Some(t.pos.y),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing text {needle}"))
        };
        let y_vid = y_of("First Normal Video");
        let y_shorts_hdr = y_of("Shorts");
        let y_short_0 = y_of("Portrait Short 0");
        let y_mix = y_of("Radio Mix One");
        let y_pl = y_of("Study Playlist One");
        let y_ch = y_of("Creator Channel One");
        assert!(
            y_vid < y_shorts_hdr
                && y_shorts_hdr < y_short_0
                && y_short_0 < y_mix
                && y_mix < y_pl
                && y_pl < y_ch,
            "mixed order wrong: vid={y_vid} hdr={y_shorts_hdr} sh0={y_short_0} mix={y_mix} pl={y_pl} ch={y_ch}"
        );
        // 6 shorts in a 4-column shelf overflow horizontally: right arrow shown, left arrow hidden.
        assert!(find_ak_rect(&out, "Next Shorts").is_some());
        assert!(find_ak_rect(&out, "Previous Shorts").is_none());

        // Clicking a Mix routes to RemoteTarget::Playlist, never enqueued as a video.
        let click_mix = find_ak_rect(&out, "Radio Mix One").expect("mix row missing");
        let mut click = |pos: Pos2, acts: &mut Vec<UiAction>| {
            for events in [
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            ] {
                let mut o = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        search_entries_scrolled(
                            ui,
                            "t-fp45d11a2b-mixed",
                            &entries,
                            &card_ctx,
                            false,
                            false,
                            &mut scroll_y,
                            None,
                            None,
                            acts,
                        );
                    },
                );
                o.textures_delta.clear();
            }
        };
        click(click_mix.center(), &mut acts);
        assert!(
            acts.contains(&UiAction::OpenRemote(RemoteTarget::Playlist(
                "RDmix001".into()
            ))),
            "mix click must open playlist target: {acts:?}"
        );
        acts.clear();

        // Clicking a Short card emits OpenWatch(id) for the Shorts context handler.
        let sh_rect = find_ak_rect(&out, "Portrait Short 0").expect("short card missing");
        click(sh_rect.center(), &mut acts);
        assert!(
            acts.contains(&UiAction::OpenWatch("sh_0".into())),
            "short click must emit OpenWatch: {acts:?}"
        );
    }

    #[test]
    fn fp45d11a2b_search_honest_filters_omit_fake_shorts_filter() {
        assert!(
            !crate::api::SearchFilter::ALL
                .iter()
                .any(|f| format!("{f:?}").eq_ignore_ascii_case("shorts")),
            "backend SearchFilter must not invent an unverified Shorts filter"
        );
    }

    #[test]
    fn card_and_search_link_menus_follow_theme_with_preserved_alpha() {
        let ctx = egui::Context::default();
        let card = sample_card("theme1");
        let card_ctx = CardViewCtx::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 600.0));
        let anchor = Rect::from_min_size(egui::pos2(200.0, 100.0), vec2(28.0, 28.0));

        let text_lum = |c: Color32| {
            let [r, g, b, _] = c.to_srgba_unmultiplied();
            0.2126 * (r as f32 / 255.0) + 0.7152 * (g as f32 / 255.0) + 0.0722 * (b as f32 / 255.0)
        };
        let collect_text_colors = |out: &egui::FullOutput, needle: &str| -> Vec<Color32> {
            fn walk(s: &egui::Shape, needle: &str, out: &mut Vec<Color32>) {
                match s {
                    egui::Shape::Text(t) if t.galley.job.text.contains(needle) => {
                        for sec in &t.galley.job.sections {
                            out.push(sec.format.color);
                        }
                    }
                    egui::Shape::Vec(v) => {
                        for inner in v {
                            walk(inner, needle, out);
                        }
                    }
                    _ => {}
                }
            }
            let mut cols = Vec::new();
            for s in &out.shapes {
                walk(&s.shape, needle, &mut cols);
            }
            cols
        };

        for (scheme, dark, want_home, want_search) in [
            (
                crate::storage::global::Scheme::Light,
                false,
                Color32::from_rgba_unmultiplied(248, 248, 248, 212),
                Color32::from_rgba_unmultiplied(248, 248, 248, 240),
            ),
            (
                crate::storage::global::Scheme::Dark,
                true,
                Color32::from_rgba_unmultiplied(8, 8, 8, 212),
                Color32::from_rgba_unmultiplied(8, 8, 8, 240),
            ),
        ] {
            super::super::design::install(&ctx, scheme, true);

            // Home 3-dot menu (alpha 212). Run a sizing frame before reading painted shapes.
            ctx.data_mut(|d| d.remove::<CardMenuState>(card_menu_id()));
            open_card_menu(&ctx, &card, anchor, None, "home");
            let mut acts = Vec::new();
            let mut o_home = egui::FullOutput::default();
            for t in [0.99, 1.0] {
                o_home = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(t),
                        ..Default::default()
                    },
                    |_| draw_card_action_menu(&ctx, "home", &card_ctx, &mut acts),
                );
                o_home.textures_delta.clear();
            }
            assert!(
                o_home
                    .shapes
                    .iter()
                    .any(|s| shape_has_fill(&s.shape, want_home)),
                "dark={dark} home menu missing {want_home:?}"
            );
            let cols = collect_text_colors(&o_home, "Play Next");
            assert!(!cols.is_empty(), "dark={dark} home menu missing Play Next");
            for c in cols {
                assert!(
                    if dark {
                        text_lum(c) > 0.6
                    } else {
                        text_lum(c) < 0.25
                    },
                    "dark={dark} unreadable home menu text {c:?}"
                );
            }

            // Search 3-dot menu (alpha 240).
            ctx.data_mut(|d| d.remove::<CardMenuState>(card_menu_id()));
            open_card_menu(&ctx, &card, anchor, None, "search");
            let mut o_search = egui::FullOutput::default();
            for t in [1.99, 2.0] {
                o_search = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(t),
                        ..Default::default()
                    },
                    |_| draw_card_action_menu(&ctx, "search", &card_ctx, &mut acts),
                );
                o_search.textures_delta.clear();
            }
            assert!(
                o_search
                    .shapes
                    .iter()
                    .any(|s| shape_has_fill(&s.shape, want_search)),
                "dark={dark} search menu missing {want_search:?}"
            );

            // Search playlist link 3-dot menu (alpha 240).
            open_search_link_menu(
                &ctx,
                &RemoteTarget::Playlist("PLtheme1".into()),
                anchor,
                None,
            );
            let mut o_link = egui::FullOutput::default();
            for t in [2.99, 3.0] {
                o_link = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(t),
                        ..Default::default()
                    },
                    |_| draw_search_link_menu(&ctx, &mut acts),
                );
                o_link.textures_delta.clear();
            }
            assert!(
                o_link
                    .shapes
                    .iter()
                    .any(|s| shape_has_fill(&s.shape, want_search)),
                "dark={dark} search link menu missing {want_search:?}"
            );
            let lcols = collect_text_colors(&o_link, "Open playlist");
            assert!(!lcols.is_empty(), "dark={dark} link menu missing label");
            for c in lcols {
                assert!(
                    if dark {
                        text_lum(c) > 0.6
                    } else {
                        text_lum(c) < 0.25
                    },
                    "dark={dark} unreadable link menu text {c:?}"
                );
            }
        }
    }

    #[test]
    fn card_menu_closes_on_scroll_outside_but_stays_open_scrolling_inside() {
        let ctx = egui::Context::default();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Light, true);
        let card = sample_card("scroll1");
        let card_ctx = CardViewCtx::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 600.0));
        let anchor = Rect::from_min_size(egui::pos2(200.0, 100.0), vec2(28.0, 28.0));
        let mut acts = Vec::new();

        open_card_menu(&ctx, &card, anchor, None, "home");
        for t in [0.9, 1.0] {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(t),
                    ..Default::default()
                },
                |_| draw_card_action_menu(&ctx, "home", &card_ctx, &mut acts),
            );
            o.textures_delta.clear();
        }
        assert!(card_menu_open_for(&ctx, "home", "scroll1"));

        // Scrolling inside the open menu keeps it open.
        let mut o_in = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.1),
                events: vec![
                    egui::Event::PointerMoved(egui::pos2(120.0, 160.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, -40.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |_| draw_card_action_menu(&ctx, "home", &card_ctx, &mut acts),
        );
        o_in.textures_delta.clear();
        assert!(
            card_menu_open_for(&ctx, "home", "scroll1"),
            "scrolling inside the menu must keep it open"
        );

        // Scrolling outside the menu dismisses it instead of leaving it stuck.
        let mut o_out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.2),
                events: vec![
                    egui::Event::PointerMoved(egui::pos2(900.0, 400.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, -60.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |_| draw_card_action_menu(&ctx, "home", &card_ctx, &mut acts),
        );
        o_out.textures_delta.clear();
        assert!(
            !card_menu_open_for(&ctx, "home", "scroll1"),
            "scrolling outside the menu must dismiss it"
        );
    }
}
