use std::collections::HashSet;

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, vec2,
};

use crate::api::{Chapter, RichToken, VideoCard, parse_rich_tokens};
use crate::storage::{CollectionKind, CollectionSummary};
use crate::thumbs::ThumbCache;

use super::helpers::UiAction;

pub struct CardViewCtx<'a> {
    pub playlists: &'a [CollectionSummary],
    pub watched_ids: &'a HashSet<String>,
    pub signed_in: bool,
    pub remote_playlist_id: Option<&'a str>,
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
        }
    }
}

fn draw_duration_badge(ui: &Ui, thumb_rect: Rect, card: &VideoCard, watched: bool) {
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
        let pad = vec2(6.0, 2.0);
        let badge_size = galley.size() + pad * 2.0;
        let badge_rect =
            Rect::from_min_size(thumb_rect.max - badge_size - vec2(6.0, 6.0), badge_size);
        let fill = if card.is_live {
            Color32::from_rgb(185, 40, 40)
        } else {
            Color32::from_black_alpha(205)
        };
        ui.painter()
            .rect_filled(badge_rect, CornerRadius::same(4), fill);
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
                    .layout_no_wrap(top_txt.to_owned(), font, Color32::from_gray(235));
            let pad = vec2(5.0, 1.5);
            let sz = galley.size() + pad * 2.0;
            let r = Rect::from_min_size(thumb_rect.min + vec2(6.0, 6.0), sz);
            ui.painter()
                .rect_filled(r, CornerRadius::same(4), Color32::from_black_alpha(195));
            ui.painter()
                .galley(r.min + pad, galley, Color32::from_gray(235));
        }
    }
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
        for (label, next) in [
            (tr!(phase6_play_next), true),
            (tr!(library_add_to_queue), false),
        ] {
            if ui.button(label).clicked() {
                acts.push(UiAction::EnqueueCard {
                    card: card.clone(),
                    next,
                });
                ui.close();
            }
        }
        if !card.channel_id.is_empty() && ui.button("Open Channel").clicked() {
            acts.push(UiAction::OpenRemote(crate::api::RemoteTarget::Channel(
                card.channel_id.clone(),
            )));
            ui.close();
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
                ui.close();
            }
        }
        let user_playlists: Vec<_> = ctx
            .playlists
            .iter()
            .filter(|c| c.kind == CollectionKind::Playlist)
            .collect();
        if !user_playlists.is_empty() {
            ui.menu_button(tr!(library_add_to_playlist), |ui| {
                for pl in user_playlists {
                    if ui.button(&pl.name).clicked() {
                        acts.push(UiAction::AddCardToPlaylist {
                            collection_id: pl.id,
                            card: card.clone(),
                        });
                        ui.close();
                    }
                }
            });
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
            ui.close();
        }
        ui.separator();
        if ui.button(tr!(phase6_copy_link)).clicked() {
            acts.push(UiAction::CopyVideoLink {
                video_id: card.id.clone(),
                start: None,
            });
            ui.close();
        }
        if ui.button("Copy Title").clicked() {
            acts.push(UiAction::CopyText(card.title.clone()));
            ui.close();
        }
        if ui.button("Copy Video ID").clicked() {
            acts.push(UiAction::CopyText(card.id.clone()));
            ui.close();
        }
        if ui.button(tr!(phase6_open_browser)).clicked() {
            acts.push(UiAction::OpenVideoInBrowser(card.id.clone()));
            ui.close();
        }
        ui.separator();
        if ui.button("Hide Locally").clicked() {
            acts.push(UiAction::HideVideoLocally(card.id.clone()));
            ui.close();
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
            ui.close();
        }
    });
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

fn paint_related_row(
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

pub fn related_list_scrolled(
    ui: &mut Ui,
    cards: &[VideoCard],
    card_ctx: &CardViewCtx<'_>,
    mut thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    let (thumb_w, thumb_h) = if avail_w >= 460.0 {
        (160.0, 90.0)
    } else if avail_w >= 305.0 {
        (128.0, 72.0)
    } else {
        (105.0, 59.0)
    };
    let row_h = thumb_h + 14.0;
    egui::ScrollArea::vertical()
        .id_salt("related-scroll")
        .show_rows(ui, row_h, cards.len(), |ui, row_range| {
            ui.spacing_mut().item_spacing.y = 5.0;
            for card in &cards[row_range] {
                if let Some(act) = paint_related_row(
                    ui,
                    card,
                    card_ctx,
                    thumbs.as_deref_mut(),
                    thumb_w,
                    thumb_h,
                    acts,
                ) {
                    acts.push(act);
                }
            }
        });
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
