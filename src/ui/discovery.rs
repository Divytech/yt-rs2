use eframe::egui::{self, RichText};

use crate::api::{
    AccountActionKind, BrowsePage, CaptionCue, ChipOption, CommunityPost, PlaylistAction,
    RemoteTarget, SearchFilter, SearchGroup,
};
use crate::storage::{AutoplayPolicy, LocalSubscription, QueueEntry, RepeatMode};
use crate::thumbs::ThumbCache;

use super::components::{CardViewCtx, paint_rich_text_interactive, video_grid_scrolled};
use super::helpers::UiAction;

#[derive(Clone, Default)]
struct TranscriptView {
    open: bool,
    filter: String,
    matches: std::sync::Arc<[usize]>,
    cue_count: usize,
    follow: bool,
    last_active: Option<usize>,
}

pub fn transcript(
    ui: &mut egui::Ui,
    video_id: &str,
    track: Option<usize>,
    cues: &[CaptionCue],
    position: f64,
    acts: &mut Vec<UiAction>,
) {
    let id = ui.make_persistent_id(("caption-transcript", video_id, track));
    let mut state = ui
        .data_mut(|data| data.get_temp::<TranscriptView>(id))
        .unwrap_or_default();
    let fade_t = super::design::timed_bool(ui, id.with("open-fade"), state.open, 0.18);
    let chev_t = super::design::timed_bool(ui, id.with("open-chev"), state.open, 0.18);
    let card_fill = ui.visuals().faint_bg_color;
    let card_stroke = egui::Stroke::new(1.0, ui.visuals().window_stroke.color);

    egui::Frame::NONE
        .fill(card_fill)
        .stroke(card_stroke)
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(13, 2))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (hdr_rect, hdr_resp) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::click());
            if hdr_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ui.painter().text(
                egui::pos2(hdr_rect.left(), hdr_rect.center().y),
                egui::Align2::LEFT_CENTER,
                tr!(phase6_transcript),
                egui::FontId::proportional(13.0),
                ui.visuals().text_color(),
            );
            // Smooth chevron rotation (down when closed, up when expanded).
            let cx = hdr_rect.right() - 8.0;
            let cy = hdr_rect.center().y;
            let dir = 1.0 - 2.0 * chev_t;
            let s = egui::Stroke::new(1.6, ui.visuals().weak_text_color());
            ui.painter().line_segment(
                [
                    egui::pos2(cx - 4.5, cy - 2.0 * dir),
                    egui::pos2(cx, cy + 2.5 * dir),
                ],
                s,
            );
            ui.painter().line_segment(
                [
                    egui::pos2(cx, cy + 2.5 * dir),
                    egui::pos2(cx + 4.5, cy - 2.0 * dir),
                ],
                s,
            );
            hdr_resp.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::Button,
                    true,
                    state.open,
                    tr!(phase6_transcript),
                )
            });
            if hdr_resp.clicked() {
                state.open = !state.open;
            }

            if fade_t > 0.01 {
                ui.scope(|ui| {
                    if fade_t < 1.0 {
                        ui.multiply_opacity(fade_t);
                    }
                    let active = cues
                        .partition_point(|cue| cue.start_ms <= (position * 1000.0) as u64)
                        .checked_sub(1)
                        .filter(|&idx| cues[idx].end_ms > (position * 1000.0) as u64);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let search_w = (ui.available_width() - 280.0).clamp(120.0, 260.0);
                        let changed = ui
                            .add_sized(
                                egui::vec2(search_w, 30.0),
                                egui::TextEdit::singleline(&mut state.filter)
                                    .hint_text(tr!(phase6_search_transcript)),
                            )
                            .changed();
                        if changed || state.cue_count != cues.len() {
                            state.cue_count = cues.len();
                            let filter = state.filter.trim().to_lowercase();
                            state.matches = if filter.is_empty() {
                                Default::default()
                            } else {
                                cues.iter()
                                    .enumerate()
                                    .filter_map(|(index, cue)| {
                                        cue.text.to_lowercase().contains(&filter).then_some(index)
                                    })
                                    .collect()
                            };
                        }
                        let follow_btn = egui::Button::selectable(
                            state.follow,
                            RichText::new(tr!(phase6_follow_transcript)).size(12.0),
                        )
                        .corner_radius(egui::CornerRadius::same(7));
                        if ui.add_sized(egui::vec2(0.0, 30.0), follow_btn).clicked() {
                            state.follow = !state.follow;
                            state.last_active = None;
                        }
                        let copy_btn = egui::Button::new(RichText::new("Copy Text").size(12.0))
                            .corner_radius(egui::CornerRadius::same(7));
                        if ui.add_sized(egui::vec2(0.0, 30.0), copy_btn).clicked() {
                            acts.push(UiAction::CopyTranscript {
                                with_timestamps: false,
                            });
                        }
                        let copy_t_btn =
                            egui::Button::new(RichText::new("Copy w/ Time").size(12.0))
                                .corner_radius(egui::CornerRadius::same(7));
                        if ui.add_sized(egui::vec2(0.0, 30.0), copy_t_btn).clicked() {
                            acts.push(UiAction::CopyTranscript {
                                with_timestamps: true,
                            });
                        }
                    });
                    ui.add_space(4.0);
                    let filtered = !state.filter.trim().is_empty();
                    let count = if filtered {
                        state.matches.len()
                    } else {
                        cues.len()
                    };
                    if filtered {
                        ui.label(
                            RichText::new(format!("{count} matches"))
                                .size(11.0)
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                    let row_height = 26.0;
                    let mut scroll = egui::ScrollArea::vertical().id_salt(id).max_height(190.0);
                    if state.follow
                        && !filtered
                        && state.last_active != active
                        && let Some(index) = active
                    {
                        scroll = scroll.vertical_scroll_offset(
                            (index.saturating_sub(3) as f32)
                                * (row_height + ui.spacing().item_spacing.y),
                        );
                    }
                    state.last_active = active;
                    scroll.show_rows(ui, row_height, count, |ui, range| {
                        for row in range {
                            let index = if filtered { state.matches[row] } else { row };
                            let cue = &cues[index];
                            let seconds = cue.start_ms as f64 / 1000.0;
                            let is_active = active == Some(index);
                            ui.horizontal(|ui| {
                                let ts_btn = egui::Button::selectable(
                                    is_active,
                                    RichText::new(super::helpers::fmt_time(seconds))
                                        .size(11.5)
                                        .color(ui.visuals().hyperlink_color),
                                )
                                .corner_radius(egui::CornerRadius::same(5));
                                if ui.add_sized(egui::vec2(48.0, 22.0), ts_btn).clicked() {
                                    acts.push(UiAction::Seek(seconds));
                                }
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(cue.text.replace('\n', " "))
                                            .size(12.0)
                                            .color(if is_active {
                                                ui.visuals().text_color()
                                            } else {
                                                ui.visuals().weak_text_color()
                                            }),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&cue.text);
                            });
                        }
                    });
                    ui.add_space(6.0);
                });
            }
        });
    ui.data_mut(|data| data.insert_temp(id, state));
}

pub fn browse_controls(
    ui: &mut egui::Ui,
    page: &BrowsePage,
    loading: bool,
    acts: &mut Vec<UiAction>,
) {
    if page.continuation.is_some() || loading {
        ui.horizontal(|ui| {
            if page.continuation.is_some()
                && ui
                    .add_enabled(!loading, egui::Button::new(tr!(phase6_more)))
                    .clicked()
            {
                acts.push(UiAction::LoadMoreBrowse);
            }
            if loading {
                ui.spinner();
            }
        });
    }
    if !page.topic_chips.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for chip in &page.topic_chips {
                if ui
                    .add_enabled(
                        !loading,
                        egui::Button::selectable(chip.selected, &chip.title),
                    )
                    .clicked()
                    && !chip.selected
                {
                    acts.push(UiAction::ApplyChip(chip.clone()));
                }
            }
        });
    }
    if !page.links.is_empty() {
        egui::CollapsingHeader::new(tr!(phase6_channels_playlists))
            .default_open(false)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("discovery_links")
                    .max_height(165.0)
                    .show(ui, |ui| {
                        for link in &page.links {
                            ui.horizontal(|ui| {
                                let kind = match link.target {
                                    RemoteTarget::Channel(_) => tr!(phase6_channel),
                                    RemoteTarget::Playlist(_) => tr!(phase6_playlist),
                                };
                                if ui.link(&link.title).clicked() {
                                    acts.push(UiAction::OpenRemote(link.target.clone()));
                                }
                                ui.weak(kind);
                            });
                        }
                    });
            });
    }
}

fn search_chip_button(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let text_color = if selected {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let fill = if selected {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().faint_bg_color
    };
    let stroke = if selected {
        ui.visuals().selection.stroke
    } else {
        ui.visuals().window_stroke
    };
    let resp = ui.add(
        egui::Button::new(egui::RichText::new(label).size(12.5).color(text_color))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(egui::CornerRadius::same(8))
            .min_size(egui::vec2(0.0, 34.0)),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn search_filter(
    ui: &mut egui::Ui,
    selected: SearchFilter,
    advanced: bool,
    groups: &[SearchGroup],
    chips: &[ChipOption],
    acts: &mut Vec<UiAction>,
) {
    let popup_state_id = egui::Id::unique("fp45d3-search-filter-popup-open");
    let mut toggle_rect = egui::Rect::NOTHING;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for filter in SearchFilter::ALL {
            let label = match filter {
                SearchFilter::All => tr!(phase6_all),
                SearchFilter::Videos => tr!(phase6_videos),
                SearchFilter::Channels => tr!(phase6_channels),
                SearchFilter::Playlists => tr!(library_playlists),
                SearchFilter::Live => tr!(phase6_live),
            };
            let is_sel = filter == selected && !advanced;
            if search_chip_button(ui, label, is_sel).clicked() && (filter != selected || advanced) {
                acts.push(UiAction::FilterSearch(filter));
            }
        }
        for chip in chips {
            if chip.search_params.is_some()
                && search_chip_button(ui, &chip.title, chip.selected).clicked()
            {
                acts.push(UiAction::ApplyChip(chip.clone()));
            }
        }
        if !groups.is_empty() {
            let open_at = ui.ctx().data(|d| d.get_temp::<f64>(popup_state_id));
            let is_open = open_at.is_some();
            let resp = search_chip_button(
                ui,
                &format!("{} ▾", tr!(phase6_search_filters)),
                is_open || advanced,
            );
            toggle_rect = resp.rect;
            if resp.clicked() {
                let now = ui.input(|i| i.time);
                ui.ctx().data_mut(|d| {
                    if is_open {
                        d.remove::<f64>(popup_state_id);
                    } else {
                        d.insert_temp(popup_state_id, now);
                    }
                });
            }
        }
    });

    if groups.is_empty() {
        ui.ctx().data_mut(|d| d.remove::<f64>(popup_state_id));
        return;
    }
    let Some(opened_at) = ui.ctx().data(|d| d.get_temp::<f64>(popup_state_id)) else {
        return;
    };
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<f64>(popup_state_id));
        return;
    }
    let now = ctx.input(|i| i.time);
    let reduced = ctx.global_style().animation_time == 0.0;
    let enter_t = if reduced {
        1.0
    } else {
        let elapsed = (now - opened_at).max(0.0);
        if elapsed < super::components::MENU_ENTER_SECS {
            ctx.request_repaint();
            super::design::ease_out_cubic((elapsed / super::components::MENU_ENTER_SECS) as f32)
        } else {
            1.0
        }
    };
    let fade = |c: egui::Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let popup_w = 270.0_f32.min((screen.width() - 16.0).max(180.0));
    let raw_x = toggle_rect.left();
    let raw_y = toggle_rect.bottom() + 6.0;
    let est_h = 340.0_f32.min((screen.height() - 24.0).max(160.0));
    let pos_x = raw_x
        .max(screen.left() + 8.0)
        .min((screen.right() - popup_w - 8.0).max(screen.left() + 8.0));
    let pos_y = raw_y
        .max(screen.top() + 8.0)
        .min((screen.bottom() - est_h - 8.0).max(screen.top() + 8.0))
        + (1.0 - enter_t) * 5.0;

    let menu_style = {
        let mut mv = (*ctx.style_of(egui::Theme::Dark)).clone();
        mv.visuals.override_text_color = Some(egui::Color32::from_rgb(230, 237, 243));
        mv.visuals.window_fill = super::design::menu_bg();
        mv.visuals.window_stroke = egui::Stroke::new(1.0, super::design::MENU_BORDER);
        mv.visuals.widgets.inactive.bg_fill = egui::Color32::TRANSPARENT;
        mv.visuals.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        mv.visuals.widgets.hovered.bg_fill = egui::Color32::from_white_alpha(24);
        mv.visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_white_alpha(24);
        mv.visuals.widgets.hovered.bg_stroke = egui::Stroke::NONE;
        mv.visuals.widgets.active.bg_fill = egui::Color32::from_white_alpha(38);
        mv.visuals.widgets.active.weak_bg_fill = egui::Color32::from_white_alpha(38);
        mv.visuals.widgets.active.bg_stroke = egui::Stroke::NONE;
        mv.visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
        mv.visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
        mv.spacing.button_padding = egui::vec2(10.0, 5.0);
        mv.spacing.item_spacing = egui::vec2(4.0, 2.0);
        std::sync::Arc::new(mv)
    };
    let mut close_now = false;
    let mut popup_rect = egui::Rect::NOTHING;
    egui::Area::new(egui::Id::unique("fp45d3-search-filter-popup-area"))
        .order(egui::Order::Tooltip)
        .fixed_pos(egui::pos2(pos_x, pos_y))
        .show(&ctx, |ui| {
            ui.set_style(menu_style);
            ui.set_width(popup_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(fade(super::design::menu_bg()))
                .stroke(egui::Stroke::new(1.0, fade(super::design::MENU_BORDER)))
                .corner_radius(egui::CornerRadius::same(12))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 0,
                    color: fade(egui::Color32::from_black_alpha(160)),
                })
                .inner_margin(egui::Margin::symmetric(8, 8))
                .show(ui, |ui| {
                    ui.set_width(popup_w - 16.0);
                    egui::ScrollArea::vertical()
                        .id_salt("fp45d3-search-filter-popup-scroll")
                        .max_height((screen.height() - 32.0).max(150.0))
                        .show(ui, |ui| {
                            ui.with_layout(
                                egui::Layout::top_down_justified(egui::Align::LEFT),
                                |ui| {
                                    for (gi, group) in groups.iter().enumerate() {
                                        if gi > 0 {
                                            ui.separator();
                                        }
                                        if !group.title.is_empty() {
                                            ui.label(
                                                egui::RichText::new(&group.title)
                                                    .size(11.5)
                                                    .strong()
                                                    .color(egui::Color32::from_rgb(175, 184, 193)),
                                            );
                                        }
                                        for option in &group.options {
                                            let row_fill = if option.selected {
                                                egui::Color32::from_white_alpha(28)
                                            } else {
                                                egui::Color32::TRANSPARENT
                                            };
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new(&option.title)
                                                            .size(13.0)
                                                            .color(egui::Color32::from_rgb(
                                                                230, 237, 243,
                                                            )),
                                                    )
                                                    .fill(row_fill)
                                                    .corner_radius(egui::CornerRadius::same(6)),
                                                )
                                                .clicked()
                                            {
                                                acts.push(UiAction::FilterSearchParams(
                                                    option.params.clone(),
                                                ));
                                                close_now = true;
                                            }
                                        }
                                    }
                                },
                            );
                        });
                });
            popup_rect = frame.response.rect;
        });
    let outside = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .press_origin()
                .is_some_and(|p| !popup_rect.contains(p) && !toggle_rect.contains(p))
    });
    if close_now || outside {
        ctx.data_mut(|d| d.remove::<f64>(popup_state_id));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn remote_page(
    ui: &mut egui::Ui,
    target: &RemoteTarget,
    page: &BrowsePage,
    loading: bool,
    subscriptions: &[LocalSubscription],
    channel_search_query: &mut String,
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    // FP4.5D.5: channel pages render the redesigned channel layout. Playlists keep
    // the legacy remote layout below, byte-for-byte unchanged in behaviour.
    if matches!(target, RemoteTarget::Channel(_)) {
        channel_page(
            ui,
            target,
            page,
            loading,
            subscriptions,
            channel_search_query,
            card_ctx,
            scroll_y,
            pending_scroll_y,
            thumbs,
            acts,
        );
        return;
    }
    if let RemoteTarget::Playlist(playlist_id) = target {
        remote_playlist_page(
            ui,
            target,
            playlist_id,
            page,
            loading,
            scroll_y,
            pending_scroll_y,
            thumbs,
            acts,
        );
        return;
    }
    if let Some(banner) = &page.banner {
        let w = ui.available_width().clamp(240.0, 960.0);
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(w, (w * 0.16).min(140.0)), egui::Sense::hover());
        thumbs.paint(ui, rect, banner, 6.0);
    }
    ui.horizontal(|ui| {
        if let Some(artwork) = &page.artwork {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), egui::Sense::hover());
            thumbs.paint(ui, rect, artwork, 6.0);
        }
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                if !page.title.is_empty() {
                    ui.heading(&page.title);
                }
                if page.verified {
                    ui.label(
                        RichText::new("[Verified]")
                            .size(11.5)
                            .strong()
                            .color(ui.visuals().hyperlink_color),
                    );
                }
                if !page.privacy.is_empty() {
                    ui.label(
                        RichText::new(format!("[{}]", page.privacy))
                            .size(11.5)
                            .color(ui.visuals().weak_text_color()),
                    );
                }
            });
            ui.horizontal_wrapped(|ui| {
                if !page.handle.is_empty() {
                    ui.weak(&page.handle);
                }
                if !page.byline.is_empty() {
                    ui.label(&page.byline);
                }
            });
        });
    });
    if !page.description.is_empty() || page.about.is_some() {
        egui::CollapsingHeader::new(tr!(phase6_description)).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("remote_description")
                .max_height(150.0)
                .show(ui, |ui| {
                    if !page.description.is_empty() {
                        paint_rich_text_interactive(ui, &page.description, acts);
                    }
                    if let Some(about) = &page.about {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            for field in [
                                &about.joined,
                                &about.country,
                                &about.total_views,
                                &about.video_count,
                            ] {
                                if !field.is_empty() {
                                    ui.label(
                                        RichText::new(field)
                                            .size(11.5)
                                            .color(ui.visuals().weak_text_color()),
                                    );
                                }
                            }
                        });
                        if !about.external_links.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.weak("Links:");
                                for link in &about.external_links {
                                    if ui.link(&link.title).on_hover_text(&link.url).clicked() {
                                        acts.push(UiAction::OpenExternalUrl(link.url.clone()));
                                    }
                                }
                            });
                        }
                    }
                });
        });
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr!(phase6_open_browser)).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(target.url()));
        }
        if let Some(id) = &page.channel_id
            && !page.title.is_empty()
        {
            let subscribed = subscriptions.iter().any(|sub| sub.channel_id == *id);
            if ui
                .selectable_label(
                    subscribed,
                    if subscribed {
                        tr!(library_subscribed_local)
                    } else {
                        tr!(library_subscribe_local)
                    },
                )
                .clicked()
            {
                if subscribed {
                    acts.push(UiAction::UnsubscribeChannel(id.clone()));
                } else {
                    acts.push(UiAction::AddManualSubscription {
                        channel_id: id.clone(),
                        channel_name: page.title.clone(),
                        group_name: String::new(),
                    });
                }
            }
            if card_ctx.signed_in {
                if ui.button("Subscribe (Account)").clicked() {
                    acts.push(UiAction::AccountPerform(
                        AccountActionKind::SubscribeChannel(id.clone()),
                    ));
                }
                if ui.button("Unsubscribe (Account)").clicked() {
                    acts.push(UiAction::AccountPerform(
                        AccountActionKind::UnsubscribeChannel(id.clone()),
                    ));
                }
            }
        }
        if matches!(target, RemoteTarget::Playlist(_)) && !page.videos.is_empty() {
            for (action, label) in [
                (PlaylistAction::Play, tr!(phase6_play_playlist)),
                (PlaylistAction::Enqueue, tr!(library_add_to_queue)),
                (PlaylistAction::Shuffle, tr!(phase6_shuffle_playlist)),
                (PlaylistAction::SaveLocal, tr!(phase6_save_local)),
            ] {
                if ui.add_enabled(!loading, egui::Button::new(label)).clicked() {
                    acts.push(UiAction::RemotePlaylist(action));
                }
            }
        }
        for tab in &page.tabs {
            if ui
                .add_enabled(!loading, egui::Button::selectable(tab.selected, &tab.title))
                .clicked()
                && !tab.selected
            {
                acts.push(UiAction::OpenChannelTab(target.clone(), tab.params.clone()));
            }
        }
        if let (Some(cid), Some(params)) = (&page.channel_id, &page.channel_search_params) {
            let edit = ui.add(
                egui::TextEdit::singleline(channel_search_query)
                    .desired_width(140.0)
                    .hint_text("Search channel..."),
            );
            let go = ui.button("Go").clicked()
                || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if go && !channel_search_query.trim().is_empty() {
                acts.push(UiAction::SearchChannel {
                    channel_id: cid.clone(),
                    params: Some(params.clone()),
                    query: channel_search_query.trim().to_owned(),
                });
            }
        }
    });
    browse_controls(ui, page, loading, acts);
    if !loading
        && page.videos.is_empty()
        && page.links.is_empty()
        && page.posts.is_empty()
        && !page.title.is_empty()
    {
        ui.label(tr!(phase6_empty_page));
    }
    if !page.posts.is_empty() && page.videos.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("channel-posts-scroll")
            .show(ui, |ui| {
                for post in &page.posts {
                    egui::Frame::NONE
                        .fill(ui.visuals().faint_bg_color)
                        .stroke(egui::Stroke::new(1.0, ui.visuals().window_stroke.color))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if !post.author_avatar.is_empty() {
                                    let (r, _) = ui.allocate_exact_size(
                                        egui::vec2(24.0, 24.0),
                                        egui::Sense::hover(),
                                    );
                                    thumbs.paint(ui, r, &post.author_avatar, 12.0);
                                }
                                ui.strong(&post.author);
                                ui.weak(&post.published);
                                if !post.likes.is_empty() {
                                    ui.label(format!("👍 {}", post.likes));
                                }
                            });
                            if !post.text.is_empty() {
                                paint_rich_text_interactive(ui, &post.text, acts);
                            }
                            if let Some(img) = &post.image_url {
                                let (r, _) = ui.allocate_exact_size(
                                    egui::vec2(280.0, 160.0),
                                    egui::Sense::hover(),
                                );
                                thumbs.paint(ui, r, img, 6.0);
                            }
                            if !post.poll_choices.is_empty() {
                                ui.add_space(4.0);
                                for choice in &post.poll_choices {
                                    ui.horizontal(|ui| {
                                        ui.weak("•");
                                        ui.label(&choice.text);
                                        if !choice.votes.is_empty() {
                                            ui.strong(&choice.votes);
                                        }
                                    });
                                }
                                if !post.poll_total_votes.is_empty() {
                                    ui.weak(&post.poll_total_votes);
                                }
                            }
                            if let Some(vid) = &post.attached_video
                                && ui
                                    .link(format!("Video: {} ({})", vid.title, vid.duration))
                                    .clicked()
                            {
                                acts.push(UiAction::OpenWatch(vid.id.clone()));
                            }
                        });
                    ui.add_space(6.0);
                }
            });
    } else {
        video_grid_scrolled(
            ui,
            "remote-grid",
            &page.videos,
            card_ctx,
            scroll_y,
            pending_scroll_y,
            Some(thumbs),
            acts,
        );
    }
}

// ---------------------------------------------------------------------------
// FP4.5D.6 Part B — Online playlist detail redesign
//
// Scoped exclusively to `RemoteTarget::Playlist` using the approved HTML
// prototype (`yt-rs-playlists-queue-reference.html`) and existing `design::`
// playlist tokens. Automatic pagination is deferred to FP4.5D.6B: manual
// `Load More` (`UiAction::LoadMoreBrowse`) is preserved verbatim.
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct RemotePlaylistMenuState {
    anchor: egui::Rect,
    opened_at: f64,
    kind: RemotePlaylistMenuKind,
}

#[derive(Clone)]
enum RemotePlaylistMenuKind {
    Summary,
    Row(crate::api::VideoCard),
}

struct RemotePlaylistPalette {
    text: egui::Color32,
    muted: egui::Color32,
    surface_hover: egui::Color32,
    surface_stroke: egui::Color32,
    summary_bg: egui::Color32,
    summary_stroke: egui::Color32,
    stack_bg: egui::Color32,
    stack_stroke: egui::Color32,
    cover_empty_bg: egui::Color32,
    cover_empty_stroke: egui::Color32,
    cover_empty_icon: egui::Color32,
    btn_bg: egui::Color32,
    btn_hover: egui::Color32,
    btn_stroke: egui::Color32,
    btn_hover_stroke: egui::Color32,
    primary_bg: egui::Color32,
    primary_hover: egui::Color32,
    primary_fg: egui::Color32,
    icon_fg: egui::Color32,
    icon_hover_bg: egui::Color32,
    unavailable_fg: egui::Color32,
    dashed_stroke: egui::Color32,
}

fn remote_playlist_palette(ui: &egui::Ui) -> RemotePlaylistPalette {
    if ui.visuals().dark_mode {
        RemotePlaylistPalette {
            text: egui::Color32::from_rgb(0xF0, 0xF3, 0xF6),
            muted: egui::Color32::from_rgb(0xA5, 0xAD, 0xB7),
            surface_hover: egui::Color32::from_rgb(0x21, 0x27, 0x2E),
            surface_stroke: egui::Color32::from_rgb(0x34, 0x3F, 0x4B),
            summary_bg: egui::Color32::from_rgb(0x22, 0x2A, 0x33),
            summary_stroke: egui::Color32::from_rgb(0x3A, 0x44, 0x4F),
            stack_bg: egui::Color32::from_rgb(0x41, 0x4B, 0x56),
            stack_stroke: egui::Color32::from_rgb(0x53, 0x5E, 0x6A),
            cover_empty_bg: egui::Color32::from_rgb(0x23, 0x2A, 0x32),
            cover_empty_stroke: egui::Color32::from_rgb(0x3A, 0x44, 0x4D),
            cover_empty_icon: egui::Color32::from_rgb(0x72, 0x7F, 0x8B),
            btn_bg: egui::Color32::from_rgb(0x25, 0x2C, 0x34),
            btn_hover: egui::Color32::from_rgb(0x34, 0x3E, 0x49),
            btn_stroke: egui::Color32::from_rgb(0x3A, 0x44, 0x4F),
            btn_hover_stroke: egui::Color32::from_rgb(0x58, 0x64, 0x73),
            primary_bg: egui::Color32::from_rgb(0xE8, 0xED, 0xF1),
            primary_hover: egui::Color32::WHITE,
            primary_fg: egui::Color32::from_rgb(0x1C, 0x22, 0x29),
            icon_fg: egui::Color32::from_rgb(0xC9, 0xD2, 0xDC),
            icon_hover_bg: egui::Color32::from_white_alpha(21),
            unavailable_fg: egui::Color32::from_rgb(0xD7, 0xB3, 0x8E),
            dashed_stroke: egui::Color32::from_rgb(0x39, 0x46, 0x53),
        }
    } else {
        let v = ui.visuals();
        RemotePlaylistPalette {
            text: v.strong_text_color(),
            muted: v.weak_text_color(),
            surface_hover: v.widgets.hovered.bg_fill,
            surface_stroke: v.window_stroke.color,
            summary_bg: v.extreme_bg_color,
            summary_stroke: v.window_stroke.color,
            stack_bg: v.widgets.inactive.bg_fill,
            stack_stroke: v.window_stroke.color,
            cover_empty_bg: v.faint_bg_color,
            cover_empty_stroke: v.window_stroke.color,
            cover_empty_icon: v.weak_text_color(),
            btn_bg: v.widgets.inactive.bg_fill,
            btn_hover: v.widgets.hovered.bg_fill,
            btn_stroke: v.window_stroke.color,
            btn_hover_stroke: v.widgets.hovered.bg_stroke.color,
            primary_bg: v.strong_text_color(),
            primary_hover: v.strong_text_color().gamma_multiply(0.88),
            primary_fg: v.panel_fill,
            icon_fg: v.text_color(),
            icon_hover_bg: egui::Color32::from_black_alpha(18),
            unavailable_fg: egui::Color32::from_rgb(0x8A, 0x52, 0x16),
            dashed_stroke: v.window_stroke.color,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RpGlyph {
    None,
    Back,
    Play,
    Queue,
    Shuffle,
    Save,
    External,
    Dots,
    Folder,
    Alert,
}

fn rp_lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    egui::Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

fn paint_rp_glyph(p: &egui::Painter, glyph: RpGlyph, c: egui::Pos2, sz: f32, col: egui::Color32) {
    let s = sz / 18.0;
    let pt = |x: f32, y: f32| c + egui::vec2((x - 9.0) * s, (y - 9.0) * s);
    let st = egui::Stroke::new((1.65 * s).max(1.2), col);
    match glyph {
        RpGlyph::None => {}
        RpGlyph::Back => {
            p.line_segment([pt(11.5, 3.5), pt(6.0, 9.0)], st);
            p.line_segment([pt(6.0, 9.0), pt(11.5, 14.5)], st);
        }
        RpGlyph::Play => {
            let pts = vec![pt(5.5, 3.5), pt(14.5, 9.0), pt(5.5, 14.5)];
            p.add(egui::Shape::convex_polygon(pts, col, egui::Stroke::NONE));
        }
        RpGlyph::Queue => {
            p.line_segment([pt(2.0, 4.0), pt(13.0, 4.0)], st);
            p.line_segment([pt(2.0, 8.5), pt(10.0, 8.5)], st);
            p.line_segment([pt(2.0, 13.0), pt(8.0, 13.0)], st);
            let pts = vec![pt(11.5, 9.0), pt(16.5, 12.0), pt(11.5, 15.0)];
            p.add(egui::Shape::convex_polygon(pts, col, egui::Stroke::NONE));
        }
        RpGlyph::Shuffle => {
            p.line_segment([pt(2.5, 5.0), pt(6.5, 5.0)], st);
            p.line_segment([pt(6.5, 5.0), pt(11.5, 13.0)], st);
            p.line_segment([pt(11.5, 13.0), pt(15.5, 13.0)], st);
            p.line_segment([pt(13.2, 10.7), pt(15.5, 13.0)], st);
            p.line_segment([pt(13.2, 15.3), pt(15.5, 13.0)], st);
            p.line_segment([pt(2.5, 13.0), pt(6.5, 13.0)], st);
            p.line_segment([pt(6.5, 13.0), pt(8.3, 10.2)], st);
            p.line_segment([pt(9.7, 7.8), pt(11.5, 5.0)], st);
            p.line_segment([pt(11.5, 5.0), pt(15.5, 5.0)], st);
            p.line_segment([pt(13.2, 2.7), pt(15.5, 5.0)], st);
            p.line_segment([pt(13.2, 7.3), pt(15.5, 5.0)], st);
        }
        RpGlyph::Save => {
            p.line_segment([pt(9.0, 2.5), pt(9.0, 11.5)], st);
            p.line_segment([pt(5.2, 7.8), pt(9.0, 11.6)], st);
            p.line_segment([pt(12.8, 7.8), pt(9.0, 11.6)], st);
            p.line_segment([pt(3.0, 12.5), pt(3.0, 15.2)], st);
            p.line_segment([pt(3.0, 15.2), pt(15.0, 15.2)], st);
            p.line_segment([pt(15.0, 15.2), pt(15.0, 12.5)], st);
        }
        RpGlyph::External => {
            p.line_segment([pt(3.0, 5.5), pt(3.0, 15.0)], st);
            p.line_segment([pt(3.0, 15.0), pt(12.5, 15.0)], st);
            p.line_segment([pt(12.5, 15.0), pt(12.5, 11.0)], st);
            p.line_segment([pt(3.0, 5.5), pt(7.0, 5.5)], st);
            p.line_segment([pt(8.0, 10.0), pt(15.0, 3.0)], st);
            p.line_segment([pt(10.5, 3.0), pt(15.0, 3.0)], st);
            p.line_segment([pt(15.0, 3.0), pt(15.0, 7.5)], st);
        }
        RpGlyph::Dots => {
            for x in [4.0, 9.0, 14.0] {
                p.circle_filled(pt(x, 9.0), (1.3 * s).max(1.1), col);
            }
        }
        RpGlyph::Folder => {
            let pts = vec![
                pt(2.0, 4.5),
                pt(7.2, 4.5),
                pt(9.0, 6.4),
                pt(16.0, 6.4),
                pt(16.0, 14.0),
                pt(2.0, 14.0),
            ];
            p.add(egui::Shape::closed_line(pts, st));
        }
        RpGlyph::Alert => {
            p.circle_stroke(pt(9.0, 9.0), 6.5 * s, st);
            p.line_segment([pt(9.0, 5.4), pt(9.0, 9.8)], st);
            p.circle_filled(pt(9.0, 12.6), (1.0 * s).max(0.95), col);
        }
    }
}

fn remote_playlist_summary_width(avail_w: f32) -> f32 {
    (avail_w * 0.27).clamp(
        super::design::PLAYLIST_SUMMARY_MIN_W,
        super::design::PLAYLIST_SUMMARY_MAX_W,
    )
}

fn remote_playlist_menu_id(playlist_id: &str) -> egui::Id {
    egui::Id::unique(("fp45d6-remote-pl-menu", playlist_id.to_owned()))
}

fn remote_playlist_video_count_label(loaded: usize, has_more: bool) -> String {
    if loaded == 0 {
        return String::new();
    }
    let noun = if loaded == 1 { "video" } else { "videos" };
    if has_more {
        format!("{loaded}+ {noun}")
    } else {
        format!("{loaded} {noun}")
    }
}

fn remote_playlist_appear(ui: &egui::Ui, playlist_id: &str) -> f32 {
    let secs = super::design::PLAYLIST_APPEAR_SECS;
    if ui.style().animation_time == 0.0 || secs <= 0.0 {
        return 1.0;
    }
    let now = ui.input(|i| i.time);
    let slot = egui::Id::unique(("fp45d6-remote-pl-appear", playlist_id.to_owned()));
    let started = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(slot, || now));
    let t = ((now - started) as f32 / secs).clamp(0.0, 1.0);
    if t < 1.0 {
        let remaining = (secs * (1.0 - t)).max(0.001);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
    }
    super::design::ease_out_cubic(t)
}

fn rp_popup_enter(ctx: &egui::Context, opened_at: f64, now: f64) -> f32 {
    let dur = super::design::SHELL_POPUP_ANIM_SECS;
    if ctx.global_style().animation_time == 0.0 || dur <= 0.0 {
        return 1.0;
    }
    let elapsed = (now - opened_at).max(0.0) as f32;
    if elapsed < dur {
        let remaining = (dur - elapsed).max(0.001);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
        super::design::ease_out_cubic(elapsed / dur)
    } else {
        1.0
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rp_btn(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    glyph: RpGlyph,
    primary: bool,
    enabled: bool,
    fill_width: Option<f32>,
    pal: &RemotePlaylistPalette,
) -> egui::Response {
    let font = egui::FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), pal.text);
    let has_icon = glyph != RpGlyph::None;
    let icon_w = if has_icon { 21.0 } else { 0.0 };
    let w = fill_width.unwrap_or(galley.size().x + icon_w + 24.0);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(w.max(40.0), super::design::PLAYLIST_BUTTON_H),
        sense,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let hover_t = super::design::timed_bool(
        ui,
        ui.make_persistent_id(("rp-btn-hov", id_salt, label)),
        enabled && (resp.hovered() || resp.has_focus()),
        super::design::SHELL_HOVER_SECS,
    );
    if ui.is_rect_visible(rect) {
        let alpha = if enabled { 1.0 } else { 0.38 };
        let bg = if primary {
            rp_lerp_color(pal.primary_bg, pal.primary_hover, hover_t)
        } else {
            rp_lerp_color(pal.btn_bg, pal.btn_hover, hover_t)
        }
        .gamma_multiply(alpha);
        let fg = if primary { pal.primary_fg } else { pal.text }.gamma_multiply(alpha);
        let stroke_c = if primary {
            egui::Color32::TRANSPARENT
        } else {
            rp_lerp_color(pal.btn_stroke, pal.btn_hover_stroke, hover_t)
        }
        .gamma_multiply(alpha);
        let p = ui.painter();
        p.rect_filled(rect, egui::CornerRadius::same(8), bg);
        if stroke_c != egui::Color32::TRANSPARENT {
            p.rect_stroke(
                rect,
                egui::CornerRadius::same(8),
                egui::Stroke::new(1.0, stroke_c),
                egui::StrokeKind::Inside,
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                egui::CornerRadius::same(8),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let content_w = galley.size().x + icon_w;
        let mut x = rect.center().x - content_w * 0.5;
        if has_icon {
            paint_rp_glyph(p, glyph, egui::pos2(x + 7.5, rect.center().y), 15.0, fg);
            x += icon_w;
        }
        p.text(
            egui::pos2(x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rp_icon_btn<S: std::hash::Hash + std::fmt::Debug>(
    ui: &mut egui::Ui,
    id_salt: S,
    glyph: RpGlyph,
    label: &str,
    size: f32,
    active: bool,
    pal: &RemotePlaylistPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let hover_t = super::design::timed_bool(
        ui,
        ui.make_persistent_id(("rp-ic-hov", id_salt)),
        active || resp.hovered() || resp.has_focus(),
        super::design::SHELL_HOVER_SECS,
    );
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if hover_t > 0.01 {
            p.rect_filled(
                rect,
                egui::CornerRadius::same(7),
                pal.icon_hover_bg.gamma_multiply(hover_t),
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                egui::CornerRadius::same(7),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let fg = if active || resp.hovered() {
            pal.text
        } else {
            pal.icon_fg
        };
        paint_rp_glyph(p, glyph, rect.center(), 16.5, fg);
    }
    resp.on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[allow(clippy::too_many_arguments)]
fn draw_rp_cover(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    url: &str,
    radius: f32,
    badge: Option<&str>,
    unavailable: bool,
    stack: bool,
    thumbs: &mut ThumbCache,
    pal: &RemotePlaylistPalette,
) {
    if stack {
        let inset = rect.width() * 0.06;
        let cap = egui::Rect::from_min_max(
            egui::pos2(rect.left() + inset, rect.top() - 6.0),
            egui::pos2(rect.right() - inset, rect.top() + 18.0),
        );
        ui.painter()
            .rect_filled(cap, egui::CornerRadius::same(11), pal.stack_bg);
        ui.painter().rect_stroke(
            cap,
            egui::CornerRadius::same(11),
            egui::Stroke::new(1.0, pal.stack_stroke),
            egui::StrokeKind::Inside,
        );
    }
    let has_img = !unavailable && !url.is_empty();
    if has_img {
        thumbs.paint(ui, rect, url, radius);
        let scrim = egui::Rect::from_min_max(
            egui::pos2(rect.left(), rect.top() + rect.height() * 0.63),
            rect.right_bottom(),
        );
        ui.painter().rect_filled(
            scrim,
            egui::CornerRadius {
                nw: 0,
                ne: 0,
                sw: radius as u8,
                se: radius as u8,
            },
            egui::Color32::from_black_alpha(102),
        );
    } else {
        let p = ui.painter();
        p.rect_filled(
            rect,
            egui::CornerRadius::same(radius as u8),
            pal.cover_empty_bg,
        );
        p.rect_stroke(
            rect,
            egui::CornerRadius::same(radius as u8),
            egui::Stroke::new(1.0, pal.cover_empty_stroke),
            egui::StrokeKind::Inside,
        );
        let icon_sz = (rect.height() * 0.38).clamp(18.0, 34.0);
        paint_rp_glyph(
            p,
            if unavailable {
                RpGlyph::Alert
            } else {
                RpGlyph::Folder
            },
            rect.center(),
            icon_sz,
            pal.cover_empty_icon,
        );
    }
    if let Some(txt) = badge
        && !txt.is_empty()
    {
        let font = egui::FontId::proportional(if rect.width() < 130.0 { 10.0 } else { 11.0 });
        let galley =
            ui.painter()
                .layout_no_wrap(txt.to_owned(), font.clone(), egui::Color32::WHITE);
        let icon_w = if stack { 16.0 } else { 0.0 };
        let pad_x = 6.0;
        let pad_y = 3.5;
        let bw = galley.size().x + icon_w + pad_x * 2.0;
        let bh = galley.size().y + pad_y * 2.0;
        let margin = if rect.width() < 130.0 { 4.0 } else { 6.0 };
        let b_rect = egui::Rect::from_min_size(
            egui::pos2(rect.right() - margin - bw, rect.bottom() - margin - bh),
            egui::vec2(bw, bh),
        );
        ui.painter().rect_filled(
            b_rect,
            egui::CornerRadius::same(5),
            egui::Color32::from_rgba_unmultiplied(16, 20, 25, 232),
        );
        if stack {
            paint_rp_glyph(
                ui.painter(),
                RpGlyph::Queue,
                egui::pos2(b_rect.left() + pad_x + 6.0, b_rect.center().y),
                12.5,
                egui::Color32::WHITE,
            );
        }
        ui.painter().galley(
            egui::pos2(
                b_rect.left() + pad_x + icon_w,
                b_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            egui::Color32::WHITE,
        );
    }
}

fn draw_rp_dashed_rect(p: &egui::Painter, rect: egui::Rect, stroke: egui::Stroke, dash: f32) {
    let corners = [
        (rect.left_top(), rect.right_top()),
        (rect.right_top(), rect.right_bottom()),
        (rect.right_bottom(), rect.left_bottom()),
        (rect.left_bottom(), rect.left_top()),
    ];
    for (a, b) in corners {
        let len = (b - a).length();
        if len <= 1.0 {
            continue;
        }
        let dir = (b - a) / len;
        let mut t = 0.0;
        while t < len {
            let end = (t + dash).min(len);
            p.line_segment([a + dir * t, a + dir * end], stroke);
            t += dash * 1.8;
        }
    }
}

fn draw_rp_menu_item(
    ui: &mut egui::Ui,
    width: f32,
    glyph: RpGlyph,
    label: &str,
    enabled: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(width, 34.0),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if enabled && (resp.hovered() || resp.has_focus()) {
            p.rect_filled(
                rect,
                egui::CornerRadius::same(6),
                egui::Color32::from_white_alpha(21),
            );
        }
        let alpha = if enabled { 1.0 } else { 0.38 };
        let fg = egui::Color32::from_rgb(0xEC, 0xF0, 0xF4).gamma_multiply(alpha);
        let ic_col = egui::Color32::from_rgb(0xAA, 0xB9, 0xC8).gamma_multiply(alpha);
        paint_rp_glyph(
            p,
            glyph,
            egui::pos2(rect.left() + 18.0, rect.center().y),
            16.0,
            ic_col,
        );
        p.text(
            egui::pos2(rect.left() + 36.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.5),
            fg,
        );
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    } else {
        false
    }
}

fn draw_rp_menu_divider(ui: &mut egui::Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 9.0), egui::Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + 3.0, rect.center().y),
            egui::pos2(rect.right() - 3.0, rect.center().y),
        ],
        egui::Stroke::new(1.0, egui::Color32::from_rgb(0x35, 0x3B, 0x43)),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_remote_playlist_menu(
    ui: &mut egui::Ui,
    target: &RemoteTarget,
    playlist_id: &str,
    page: &BrowsePage,
    loading: bool,
    menu: &RemotePlaylistMenuState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    let menu_id = remote_playlist_menu_id(playlist_id);
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<RemotePlaylistMenuState>(menu_id));
        return;
    }
    let enter_t = rp_popup_enter(&ctx, menu.opened_at, now);
    let fade = |c: egui::Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let pop_w = super::design::PLAYLIST_MENU_W.min((screen.width() - 16.0).max(160.0));
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - pop_w - 8.0).max(min_x);
    let pos_x = (menu.anchor.right() - pop_w).clamp(min_x, max_x);
    let est_h = match menu.kind {
        RemotePlaylistMenuKind::Summary => 210.0,
        RemotePlaylistMenuKind::Row(_) => 200.0,
    };
    let base_y = if menu.anchor.bottom() + 5.0 + est_h > screen.bottom() - 8.0 {
        (menu.anchor.top() - est_h - 5.0).max(screen.top() + 8.0)
    } else {
        (menu.anchor.bottom() + 5.0).max(screen.top() + 8.0)
    };
    let pos_y = base_y - (1.0 - enter_t) * 5.0;

    let has_any = !page.videos.is_empty();
    let has_playable = page
        .videos
        .iter()
        .any(|v| !v.unavailable && !v.id.is_empty());
    let mut close_now = false;
    let mut popup_rect = egui::Rect::NOTHING;
    egui::Area::new(menu_id.with("area"))
        .order(egui::Order::Tooltip)
        .fixed_pos(egui::pos2(pos_x, pos_y))
        .show(&ctx, |ui| {
            ui.set_width(pop_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(fade(super::design::shell_popup_bg()))
                .stroke(egui::Stroke::new(1.0, fade(super::design::MENU_BORDER)))
                .corner_radius(egui::CornerRadius::same(
                    super::design::PLAYLIST_MENU_RADIUS as u8,
                ))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 35,
                    spread: 0,
                    color: fade(egui::Color32::from_black_alpha(153)),
                })
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    let iw = pop_w - 10.0;
                    ui.set_width(iw);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    match &menu.kind {
                        RemotePlaylistMenuKind::Summary => {
                            if draw_rp_menu_item(
                                ui,
                                iw,
                                RpGlyph::Play,
                                "Play all",
                                !loading && has_playable,
                            ) {
                                acts.push(UiAction::RemotePlaylist(PlaylistAction::Play));
                                close_now = true;
                            }
                            if draw_rp_menu_item(
                                ui,
                                iw,
                                RpGlyph::Queue,
                                "Add to queue",
                                !loading && has_playable,
                            ) {
                                acts.push(UiAction::RemotePlaylist(PlaylistAction::Enqueue));
                                close_now = true;
                            }
                            if draw_rp_menu_item(
                                ui,
                                iw,
                                RpGlyph::Shuffle,
                                "Shuffle playlist",
                                !loading && has_playable,
                            ) {
                                acts.push(UiAction::RemotePlaylist(PlaylistAction::Shuffle));
                                close_now = true;
                            }
                            if draw_rp_menu_item(
                                ui,
                                iw,
                                RpGlyph::Save,
                                "Save locally",
                                !loading && has_any,
                            ) {
                                acts.push(UiAction::RemotePlaylist(PlaylistAction::SaveLocal));
                                close_now = true;
                            }
                            draw_rp_menu_divider(ui, iw);
                            if draw_rp_menu_item(ui, iw, RpGlyph::External, "Open in browser", true)
                            {
                                ctx.open_url(egui::OpenUrl::new_tab(target.url()));
                                close_now = true;
                            }
                        }
                        RemotePlaylistMenuKind::Row(card) => {
                            let can_play = !card.unavailable && !card.id.is_empty();
                            if draw_rp_menu_item(ui, iw, RpGlyph::Play, "Play now", can_play) {
                                acts.push(UiAction::PlayRemotePlaylistFrom {
                                    playlist_id: playlist_id.to_owned(),
                                    start_video_id: card.id.clone(),
                                });
                                close_now = true;
                            }
                            if draw_rp_menu_item(ui, iw, RpGlyph::Queue, "Add to queue", can_play) {
                                acts.push(UiAction::EnqueueCard {
                                    card: card.clone(),
                                    next: false,
                                });
                                close_now = true;
                            }
                            if draw_rp_menu_item(ui, iw, RpGlyph::Queue, "Play next", can_play) {
                                acts.push(UiAction::EnqueueCard {
                                    card: card.clone(),
                                    next: true,
                                });
                                close_now = true;
                            }
                            draw_rp_menu_divider(ui, iw);
                            if draw_rp_menu_item(ui, iw, RpGlyph::External, "Open video", can_play)
                            {
                                acts.push(UiAction::OpenWatch(card.id.clone()));
                                close_now = true;
                            }
                            if draw_rp_menu_item(
                                ui,
                                iw,
                                RpGlyph::External,
                                "Open in browser",
                                !card.id.is_empty(),
                            ) {
                                ctx.open_url(egui::OpenUrl::new_tab(format!(
                                    "https://www.youtube.com/watch?v={}",
                                    card.id
                                )));
                                close_now = true;
                            }
                        }
                    }
                });
            popup_rect = frame.response.rect;
        });

    let outside = ctx.input(|i| {
        i.pointer.primary_clicked()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !popup_rect.contains(p) && !menu.anchor.contains(p))
    });
    if close_now || outside {
        ctx.data_mut(|d| d.remove::<RemotePlaylistMenuState>(menu_id));
    }
}

fn toggle_remote_playlist_menu(
    ctx: &egui::Context,
    playlist_id: &str,
    anchor: egui::Rect,
    now: f64,
    kind: RemotePlaylistMenuKind,
) {
    let id = remote_playlist_menu_id(playlist_id);
    let same = ctx
        .data(|d| d.get_temp::<RemotePlaylistMenuState>(id))
        .is_some_and(|m| m.anchor == anchor);
    ctx.data_mut(|d| {
        if same {
            d.remove::<RemotePlaylistMenuState>(id);
        } else {
            d.insert_temp(
                id,
                RemotePlaylistMenuState {
                    anchor,
                    opened_at: now,
                    kind,
                },
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_remote_playlist_meta_and_actions(
    ui: &mut egui::Ui,
    target: &RemoteTarget,
    playlist_id: &str,
    page: &BrowsePage,
    loading: bool,
    w: f32,
    pal: &RemotePlaylistPalette,
    open_menu: Option<&RemotePlaylistMenuState>,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let has_any = !page.videos.is_empty();
    let has_playable = page
        .videos
        .iter()
        .any(|v| !v.unavailable && !v.id.is_empty());

    if !page.title.is_empty() {
        ui.label(
            RichText::new(&page.title)
                .size(24.0)
                .strong()
                .color(pal.text),
        );
    }

    let owner_privacy = [page.byline.trim(), page.privacy.trim()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let count_txt =
        remote_playlist_video_count_label(page.videos.len(), page.continuation.is_some());
    if !owner_privacy.is_empty() || !count_txt.is_empty() {
        ui.add_space(5.0);
        if !owner_privacy.is_empty() {
            ui.label(
                RichText::new(owner_privacy)
                    .size(super::design::PLAYLIST_META_SIZE)
                    .color(pal.muted),
            );
        }
        if !count_txt.is_empty() {
            ui.label(
                RichText::new(count_txt)
                    .size(super::design::PLAYLIST_META_SIZE)
                    .color(pal.muted),
            );
        }
    }

    if !page.description.is_empty() {
        ui.add_space(10.0);
        egui::ScrollArea::vertical()
            .id_salt(("fp45d6-rp-desc", playlist_id))
            .max_height(110.0)
            .show(ui, |ui| {
                ui.style_mut().override_font_id = Some(egui::FontId::proportional(12.5));
                paint_rich_text_interactive(ui, &page.description, acts);
            });
    }

    ui.add_space(14.0);
    let menu_open = open_menu.is_some_and(|m| matches!(m.kind, RemotePlaylistMenuKind::Summary));
    let play_w = (w - super::design::PLAYLIST_BUTTON_H - 7.0).max(90.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let play_resp = draw_rp_btn(
            ui,
            playlist_id,
            "Play all",
            RpGlyph::Play,
            true,
            !loading && has_playable,
            Some(play_w),
            pal,
        )
        .on_hover_text(tr!(phase6_play_playlist));
        if play_resp.clicked() {
            acts.push(UiAction::RemotePlaylist(PlaylistAction::Play));
        }
        let more_resp = draw_rp_icon_btn(
            ui,
            ("rp-summary-more", playlist_id),
            RpGlyph::Dots,
            "More playlist actions",
            super::design::PLAYLIST_BUTTON_H,
            menu_open,
            pal,
        );
        if more_resp.clicked() {
            toggle_remote_playlist_menu(
                ui.ctx(),
                playlist_id,
                more_resp.rect,
                now,
                RemotePlaylistMenuKind::Summary,
            );
        }
    });

    ui.add_space(7.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(7.0, 7.0);
        if draw_rp_btn(
            ui,
            playlist_id,
            "Add to queue",
            RpGlyph::Queue,
            false,
            !loading && has_playable,
            None,
            pal,
        )
        .on_hover_text(tr!(library_add_to_queue))
        .clicked()
        {
            acts.push(UiAction::RemotePlaylist(PlaylistAction::Enqueue));
        }
        if draw_rp_btn(
            ui,
            playlist_id,
            "Shuffle",
            RpGlyph::Shuffle,
            false,
            !loading && has_playable,
            None,
            pal,
        )
        .on_hover_text(tr!(phase6_shuffle_playlist))
        .clicked()
        {
            acts.push(UiAction::RemotePlaylist(PlaylistAction::Shuffle));
        }
        if draw_rp_btn(
            ui,
            playlist_id,
            "Save locally",
            RpGlyph::Save,
            false,
            !loading && has_any,
            None,
            pal,
        )
        .on_hover_text(tr!(phase6_save_local))
        .clicked()
        {
            acts.push(UiAction::RemotePlaylist(PlaylistAction::SaveLocal));
        }
        if draw_rp_btn(
            ui,
            playlist_id,
            "Open in browser",
            RpGlyph::External,
            false,
            true,
            None,
            pal,
        )
        .on_hover_text(tr!(phase6_open_browser))
        .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(target.url()));
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_remote_playlist_summary_panel(
    ui: &mut egui::Ui,
    target: &RemoteTarget,
    playlist_id: &str,
    page: &BrowsePage,
    loading: bool,
    width: f32,
    compact_horizontal: bool,
    thumbs: &mut ThumbCache,
    pal: &RemotePlaylistPalette,
    open_menu: Option<&RemotePlaylistMenuState>,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let cover_url = page
        .artwork
        .as_deref()
        .filter(|u| !u.is_empty())
        .or_else(|| {
            page.videos
                .iter()
                .find(|v| !v.unavailable && !v.thumbnail_url.is_empty())
                .map(|v| v.thumbnail_url.as_str())
        })
        .unwrap_or("");
    let badge = remote_playlist_video_count_label(page.videos.len(), page.continuation.is_some());

    egui::Frame::NONE
        .fill(pal.summary_bg)
        .stroke(egui::Stroke::new(1.0, pal.summary_stroke))
        .corner_radius(egui::CornerRadius::same(
            super::design::PLAYLIST_SUMMARY_RADIUS as u8,
        ))
        .inner_margin(egui::Margin::same(15))
        .show(ui, |ui| {
            let inner_w = (width - 30.0).max(160.0);
            ui.set_width(inner_w);
            if compact_horizontal {
                let cov_w = 180.0_f32.min(inner_w * 0.42);
                let cov_h = (cov_w * 9.0 / 16.0).round();
                let meta_w = (inner_w - cov_w - 14.0).max(120.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(cov_w, cov_h + 8.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.add_space(8.0);
                            let (cov_r, _) = ui.allocate_exact_size(
                                egui::vec2(cov_w, cov_h),
                                egui::Sense::hover(),
                            );
                            draw_rp_cover(
                                ui,
                                cov_r,
                                cover_url,
                                super::design::PLAYLIST_COVER_RADIUS,
                                (!badge.is_empty()).then_some(badge.as_str()),
                                false,
                                true,
                                thumbs,
                                pal,
                            );
                        },
                    );
                    ui.vertical(|ui| {
                        ui.set_width(meta_w);
                        draw_remote_playlist_meta_and_actions(
                            ui,
                            target,
                            playlist_id,
                            page,
                            loading,
                            meta_w,
                            pal,
                            open_menu,
                            now,
                            acts,
                        );
                    });
                });
            } else {
                let cov_w = inner_w.min(280.0);
                let cov_h = (cov_w * 9.0 / 16.0).round();
                ui.add_space(8.0);
                let (cov_r, _) =
                    ui.allocate_exact_size(egui::vec2(cov_w, cov_h), egui::Sense::hover());
                draw_rp_cover(
                    ui,
                    cov_r,
                    cover_url,
                    super::design::PLAYLIST_COVER_RADIUS,
                    (!badge.is_empty()).then_some(badge.as_str()),
                    false,
                    true,
                    thumbs,
                    pal,
                );
                ui.add_space(14.0);
                draw_remote_playlist_meta_and_actions(
                    ui,
                    target,
                    playlist_id,
                    page,
                    loading,
                    inner_w,
                    pal,
                    open_menu,
                    now,
                    acts,
                );
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_remote_playlist_row(
    ui: &mut egui::Ui,
    playlist_id: &str,
    index: usize,
    card: &crate::api::VideoCard,
    thumbs: &mut ThumbCache,
    pal: &RemotePlaylistPalette,
    open_menu: Option<&RemotePlaylistMenuState>,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let row_w = ui.available_width().max(200.0);
    let narrow = row_w < 460.0;
    let thumb_w = if narrow {
        80.0
    } else {
        super::design::PLAYLIST_ROW_THUMB_W
    };
    let thumb_h = if narrow {
        45.0
    } else {
        super::design::PLAYLIST_ROW_THUMB_H
    };
    let thumb_r = if narrow {
        8.0
    } else {
        super::design::PLAYLIST_COVER_RADIUS
    };
    let row_h = if narrow {
        64.0
    } else {
        super::design::PLAYLIST_ROW_MIN_H
    };
    let index_w = if narrow { 21.0 } else { 29.0 };
    let gap = if narrow { 7.0 } else { 12.0 };
    let icon_sz = super::design::PLAYLIST_ICON_BTN;
    let can_play = !card.unavailable && !card.id.is_empty();

    let (row_rect, row_resp) =
        ui.allocate_exact_size(egui::vec2(row_w, row_h), egui::Sense::hover());
    let index_rect = egui::Rect::from_min_size(
        egui::pos2(row_rect.left() + 6.0, row_rect.center().y - 16.0),
        egui::vec2(index_w, 32.0),
    );
    let thumb_rect = egui::Rect::from_min_size(
        egui::pos2(
            index_rect.right() + gap,
            row_rect.center().y - thumb_h * 0.5,
        ),
        egui::vec2(thumb_w, thumb_h),
    );
    let click_sense = if can_play {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let thumb_resp = ui.interact(
        thumb_rect,
        ui.make_persistent_id(("rp-row-thumb", playlist_id, index, &card.id)),
        click_sense,
    );
    let tools_left = (row_rect.right() - 8.0 - icon_sz).max(thumb_rect.right() + gap + 48.0);
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(thumb_rect.right() + gap, row_rect.top() + 8.0),
        egui::pos2(
            (tools_left - gap).max(thumb_rect.right() + gap + 20.0),
            row_rect.bottom() - 8.0,
        ),
    );
    let text_resp = ui.interact(
        text_rect,
        ui.make_persistent_id(("rp-row-text", playlist_id, index, &card.id)),
        click_sense,
    );
    let menu_open = open_menu.is_some_and(|m| match &m.kind {
        RemotePlaylistMenuKind::Row(mc) => {
            mc.id == card.id && m.anchor.center().y == row_rect.center().y
        }
        RemotePlaylistMenuKind::Summary => false,
    });
    let hovered = row_resp.hovered()
        || thumb_resp.hovered()
        || text_resp.hovered()
        || menu_open
        || ui.rect_contains_pointer(row_rect);
    let hover_t = super::design::timed_bool(
        ui,
        ui.make_persistent_id(("rp-row-hov", playlist_id, index, &card.id)),
        hovered,
        super::design::SHELL_HOVER_SECS,
    );

    if ui.is_rect_visible(row_rect) {
        if hover_t > 0.01 {
            let p = ui.painter();
            p.rect_filled(
                row_rect,
                egui::CornerRadius::same(super::design::PLAYLIST_ROW_RADIUS as u8),
                pal.surface_hover.gamma_multiply(hover_t),
            );
            p.rect_stroke(
                row_rect,
                egui::CornerRadius::same(super::design::PLAYLIST_ROW_RADIUS as u8),
                egui::Stroke::new(1.0, pal.surface_stroke.gamma_multiply(hover_t)),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            index_rect.center(),
            egui::Align2::CENTER_CENTER,
            format!("{}", index + 1),
            egui::FontId::proportional(super::design::PLAYLIST_META_SIZE),
            pal.muted,
        );

        let badge = if card.unavailable {
            None
        } else if card.is_live {
            Some("LIVE")
        } else if !card.duration.is_empty() {
            Some(card.duration.as_str())
        } else {
            None
        };
        draw_rp_cover(
            ui,
            thumb_rect,
            &card.thumbnail_url,
            thumb_r,
            badge,
            card.unavailable,
            false,
            thumbs,
            pal,
        );

        let mut text_y = text_rect.top() + 2.0;
        if card.unavailable {
            ui.painter().text(
                egui::pos2(text_rect.left(), text_y),
                egui::Align2::LEFT_TOP,
                "Unavailable",
                egui::FontId::proportional(10.5),
                pal.unavailable_fg,
            );
            text_y += 16.0;
        }
        let title_str = if card.title.is_empty() {
            if card.unavailable {
                "Unavailable video"
            } else {
                card.id.as_str()
            }
        } else {
            card.title.as_str()
        };
        let mut title_job = egui::text::LayoutJob::single_section(
            title_str.to_owned(),
            egui::TextFormat {
                font_id: egui::FontId::proportional(if narrow {
                    12.5
                } else {
                    super::design::PLAYLIST_TITLE_SIZE
                }),
                color: if card.unavailable {
                    pal.muted
                } else {
                    pal.text
                },
                line_height: Some(if narrow { 16.5 } else { 19.0 }),
                ..Default::default()
            },
        );
        title_job.wrap = egui::text::TextWrapping {
            max_width: text_rect.width().max(32.0),
            max_rows: 2,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        let title_g = ui.painter().layout_job(title_job);
        let title_h = title_g.size().y;
        ui.painter()
            .galley(egui::pos2(text_rect.left(), text_y), title_g, pal.text);

        let mut meta_parts = Vec::new();
        if !card.channel.trim().is_empty() {
            meta_parts.push(card.channel.trim());
        }
        if !card.meta.trim().is_empty() {
            meta_parts.push(card.meta.trim());
        } else if !card.duration.trim().is_empty() && !card.unavailable {
            meta_parts.push(card.duration.trim());
        }
        if !meta_parts.is_empty() {
            let meta_line = meta_parts.join(" · ");
            let mut meta_job = egui::text::LayoutJob::single_section(
                meta_line,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(if narrow {
                        11.0
                    } else {
                        super::design::PLAYLIST_META_SIZE
                    }),
                    color: pal.muted,
                    ..Default::default()
                },
            );
            meta_job.wrap = egui::text::TextWrapping {
                max_width: text_rect.width().max(32.0),
                max_rows: 1,
                break_anywhere: false,
                overflow_character: Some('…'),
            };
            let meta_g = ui.painter().layout_job(meta_job);
            ui.painter().galley(
                egui::pos2(text_rect.left(), text_y + title_h + 4.0),
                meta_g,
                pal.muted,
            );
        }
    }

    let more_rect = egui::Rect::from_min_size(
        egui::pos2(tools_left, row_rect.center().y - icon_sz * 0.5),
        egui::vec2(icon_sz, icon_sz),
    );
    let more_resp = ui
        .scope_builder(egui::UiBuilder::new().max_rect(more_rect), |ui| {
            draw_rp_icon_btn(
                ui,
                ("rp-row-more", playlist_id, index, &card.id),
                RpGlyph::Dots,
                "More actions",
                icon_sz,
                menu_open,
                pal,
            )
        })
        .inner;
    if more_resp.clicked() {
        toggle_remote_playlist_menu(
            ui.ctx(),
            playlist_id,
            more_resp.rect,
            now,
            RemotePlaylistMenuKind::Row(card.clone()),
        );
    }

    if can_play {
        let play_thumb = thumb_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
        let play_text = text_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(
                [
                    card.title.as_str(),
                    card.channel.as_str(),
                    card.duration.as_str(),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            )
            .clicked();
        if play_thumb || play_text {
            acts.push(UiAction::PlayRemotePlaylistFrom {
                playlist_id: playlist_id.to_owned(),
                start_video_id: card.id.clone(),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_remote_playlist_videos_pane(
    ui: &mut egui::Ui,
    playlist_id: &str,
    page: &BrowsePage,
    loading: bool,
    thumbs: &mut ThumbCache,
    pal: &RemotePlaylistPalette,
    open_menu: Option<&RemotePlaylistMenuState>,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Videos").size(16.0).strong().color(pal.text));
        let count_txt =
            remote_playlist_video_count_label(page.videos.len(), page.continuation.is_some());
        if !count_txt.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(count_txt)
                    .size(super::design::PLAYLIST_META_SIZE)
                    .color(pal.muted),
            );
        }
    });
    ui.add_space(10.0);

    if loading && page.videos.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new("Loading playlist videos...").color(pal.muted));
        });
        return;
    }

    if page.videos.is_empty() {
        let w = ui.available_width().max(220.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 128.0), egui::Sense::hover());
        let p = ui.painter();
        draw_rp_dashed_rect(p, rect, egui::Stroke::new(1.0, pal.dashed_stroke), 6.0);
        paint_rp_glyph(
            p,
            RpGlyph::Folder,
            egui::pos2(rect.center().x, rect.top() + 40.0),
            28.0,
            pal.muted,
        );
        p.text(
            egui::pos2(rect.center().x, rect.top() + 82.0),
            egui::Align2::CENTER_CENTER,
            tr!(phase6_empty_page),
            egui::FontId::proportional(13.0),
            pal.muted,
        );
        return;
    }

    for (index, card) in page.videos.iter().enumerate() {
        draw_remote_playlist_row(
            ui,
            playlist_id,
            index,
            card,
            thumbs,
            pal,
            open_menu,
            now,
            acts,
        );
        ui.add_space(3.0);
    }

    if page.continuation.is_some() || loading {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if page.continuation.is_some()
                && ui
                    .add_enabled(!loading, egui::Button::new(tr!(phase6_more)))
                    .clicked()
            {
                acts.push(UiAction::LoadMoreBrowse);
            }
            if loading {
                ui.spinner();
            }
        });
    }

    if !page.links.is_empty() {
        ui.add_space(10.0);
        egui::CollapsingHeader::new(tr!(phase6_channels_playlists))
            .default_open(false)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("fp45d6-rp-links", playlist_id))
                    .max_height(165.0)
                    .show(ui, |ui| {
                        for link in &page.links {
                            ui.horizontal(|ui| {
                                let kind = match link.target {
                                    RemoteTarget::Channel(_) => tr!(phase6_channel),
                                    RemoteTarget::Playlist(_) => tr!(phase6_playlist),
                                };
                                if ui.link(&link.title).clicked() {
                                    acts.push(UiAction::OpenRemote(link.target.clone()));
                                }
                                ui.weak(kind);
                            });
                        }
                    });
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn remote_playlist_page(
    ui: &mut egui::Ui,
    target: &RemoteTarget,
    playlist_id: &str,
    page: &BrowsePage,
    loading: bool,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    let pal = remote_playlist_palette(ui);
    let appear_t = remote_playlist_appear(ui, playlist_id);
    let now = ctx.input(|i| i.time);
    let menu_id = remote_playlist_menu_id(playlist_id);
    let open_menu = ctx.data(|d| d.get_temp::<RemotePlaylistMenuState>(menu_id));

    let avail_w = ui.available_width().max(260.0);
    let pad_x = if avail_w <= 620.0 {
        6.0
    } else if avail_w <= 1100.0 {
        16.0
    } else {
        24.0
    };
    let inner_w = (avail_w - pad_x * 2.0).max(240.0);
    let wide = inner_w >= super::design::PLAYLIST_DETAIL_BREAKPOINT;

    if appear_t < 1.0 {
        ui.multiply_opacity(appear_t);
    }

    // Breadcrumb row.
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(pad_x);
        let back_font = egui::FontId::proportional(12.5);
        let back_g = ui
            .painter()
            .layout_no_wrap("Back".to_owned(), back_font, pal.muted);
        let (back_r, back_resp) = ui.allocate_exact_size(
            egui::vec2(back_g.size().x + 22.0, 24.0),
            egui::Sense::click(),
        );
        let back_fg = if back_resp.hovered() {
            pal.text
        } else {
            pal.muted
        };
        paint_rp_glyph(
            ui.painter(),
            RpGlyph::Back,
            egui::pos2(back_r.left() + 7.0, back_r.center().y),
            14.0,
            back_fg,
        );
        ui.painter().galley(
            egui::pos2(
                back_r.left() + 18.0,
                back_r.center().y - back_g.size().y * 0.5,
            ),
            back_g,
            back_fg,
        );
        back_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Back"));
        if back_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            acts.push(UiAction::Back);
        }
        if !page.title.is_empty() {
            ui.label(RichText::new("/").size(12.5).color(pal.muted));
            ui.add(
                egui::Label::new(RichText::new(&page.title).size(12.5).color(pal.muted)).truncate(),
            );
        }
    });
    ui.add_space(12.0);

    if wide {
        let sum_w = remote_playlist_summary_width(inner_w);
        let gap = 24.0;
        let list_w = (inner_w - sum_w - gap).max(240.0);
        ui.horizontal_top(|ui| {
            ui.add_space(pad_x);
            ui.allocate_ui_with_layout(
                egui::vec2(sum_w, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(sum_w);
                    draw_remote_playlist_summary_panel(
                        ui,
                        target,
                        playlist_id,
                        page,
                        loading,
                        sum_w,
                        false,
                        thumbs,
                        &pal,
                        open_menu.as_ref(),
                        now,
                        acts,
                    );
                },
            );
            ui.add_space(gap);
            ui.allocate_ui_with_layout(
                egui::vec2(list_w, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(list_w);
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt(("fp45d6-rp-rows", playlist_id))
                        .auto_shrink([false, false]);
                    if let Some(y) = pending_scroll_y {
                        scroll = scroll.vertical_scroll_offset(y.max(0.0));
                    }
                    let out = scroll.show(ui, |ui| {
                        draw_remote_playlist_videos_pane(
                            ui,
                            playlist_id,
                            page,
                            loading,
                            thumbs,
                            &pal,
                            open_menu.as_ref(),
                            now,
                            acts,
                        );
                        ui.add_space(28.0);
                    });
                    *scroll_y = out.state.clamped_offset().y;
                },
            );
        });
    } else {
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("fp45d6-rp-stack", playlist_id))
            .auto_shrink([false, false]);
        if let Some(y) = pending_scroll_y {
            scroll = scroll.vertical_scroll_offset(y.max(0.0));
        }
        let out = scroll.show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: pad_x as i8,
                    right: pad_x as i8,
                    top: 0,
                    bottom: 28,
                })
                .show(ui, |ui| {
                    let compact_h = inner_w >= 620.0;
                    draw_remote_playlist_summary_panel(
                        ui,
                        target,
                        playlist_id,
                        page,
                        loading,
                        inner_w,
                        compact_h,
                        thumbs,
                        &pal,
                        open_menu.as_ref(),
                        now,
                        acts,
                    );
                    ui.add_space(18.0);
                    draw_remote_playlist_videos_pane(
                        ui,
                        playlist_id,
                        page,
                        loading,
                        thumbs,
                        &pal,
                        open_menu.as_ref(),
                        now,
                        acts,
                    );
                });
        });
        *scroll_y = out.state.clamped_offset().y;
    }

    if let Some(menu) = open_menu {
        draw_remote_playlist_menu(ui, target, playlist_id, page, loading, &menu, now, acts);
    }
}

// ---------------------------------------------------------------------------
// FP4.5D.5 — Channel page redesign
//
// Approved frontend reference only (`yt-rs-channel-page-reference.html`): compact
// rounded banner, circular avatar with initials fallback, verified/handle/stat
// metadata, separate local and Google account subscription actions, brief
// description with an expandable About dialog, underlined backend-provided
// navigation tabs, expandable search-within-channel, the existing Home
// video-card grid, and a community post column. All fields, tabs, posts, poll
// data and actions come from `BrowsePage` — nothing is fabricated.
// ---------------------------------------------------------------------------

fn channel_state_key(target: &RemoteTarget) -> String {
    match target {
        RemoteTarget::Channel(id) => format!("fp45d5-chan:{id}"),
        RemoteTarget::Playlist(id) => format!("fp45d5-pl:{id}"),
    }
}

/// Circular channel avatar: square-cropped cached artwork with initials fallback.
fn paint_channel_avatar(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    url: &str,
    name: &str,
    thumbs: &mut ThumbCache,
) {
    if !url.is_empty()
        && let Some((tex_id, size)) = thumbs.texture(ui, rect, url)
    {
        let uv = super::pages::square_crop_uv(size);
        egui::Image::new((tex_id, rect.size()))
            .uv(uv)
            .corner_radius(rect.width().min(rect.height()) * 0.5)
            .paint_at(ui, rect);
        return;
    }
    super::design::paint_initials_avatar(ui, rect, name);
}

#[derive(Clone, Copy)]
enum ChannelActionIcon {
    /// Person glyph for the Google account subscription split button.
    Account,
    /// Small external-link arrow for "Open in browser".
    External,
}

fn paint_channel_action_glyph(
    p: &egui::Painter,
    kind: ChannelActionIcon,
    center: egui::Pos2,
    color: egui::Color32,
) {
    match kind {
        ChannelActionIcon::Account => super::icons::Icon::User.paint_at(p, center, color),
        ChannelActionIcon::External => {
            let stroke = egui::Stroke::new(1.5, color);
            // Open corner bracket.
            p.line_segment(
                [
                    center + egui::vec2(-6.0, 1.0),
                    center + egui::vec2(-6.0, 6.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    center + egui::vec2(-6.0, 6.0),
                    center + egui::vec2(6.0, 6.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    center + egui::vec2(-6.0, 6.0),
                    center + egui::vec2(6.0, -6.0),
                ],
                stroke,
            );
            // Diagonal arrow.
            p.line_segment(
                [
                    center + egui::vec2(-1.0, -6.0),
                    center + egui::vec2(6.0, -6.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    center + egui::vec2(6.0, -6.0),
                    center + egui::vec2(6.0, 1.0),
                ],
                stroke,
            );
        }
    }
}

/// Channel pill action button, 37px tall (32px narrow) — same visual language as
/// the Watch page subscribe button. `pressed` marks the subscribed state.
fn channel_action_btn(
    ui: &mut egui::Ui,
    pressed: bool,
    label: &str,
    h: f32,
    icon: Option<ChannelActionIcon>,
    chevron: bool,
) -> egui::Response {
    let font = egui::FontId::proportional(12.5);
    let (base_fill, hover_fill, text_col, border) = if pressed {
        (
            ui.visuals().faint_bg_color,
            ui.visuals().widgets.hovered.bg_fill,
            ui.visuals().text_color(),
            egui::Stroke::new(1.0, ui.visuals().window_stroke.color),
        )
    } else {
        let fg = ui.visuals().strong_text_color();
        let bg = ui.visuals().panel_fill;
        (fg, fg.gamma_multiply(0.88), bg, egui::Stroke::NONE)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_col);
    let mut w = galley.size().x + 26.0;
    if icon.is_some() {
        w += 20.0;
    }
    if chevron {
        w += 12.0;
    }
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w.max(60.0), h), egui::Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov = super::design::timed_bool(
        ui,
        resp.id.with("chan-act-hov"),
        resp.hovered() || resp.has_focus(),
        0.14,
    );
    let fill = if hov > 0.5 { hover_fill } else { base_fill };
    let stroke = if resp.has_focus() {
        ui.visuals().selection.stroke
    } else {
        border
    };
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(9),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let mut x = rect.left() + 13.0;
    if let Some(kind) = icon {
        paint_channel_action_glyph(
            ui.painter(),
            kind,
            egui::pos2(x + 6.0, rect.center().y),
            text_col,
        );
        x += 20.0;
    }
    ui.painter().galley(
        egui::pos2(x, rect.center().y - galley.size().y * 0.5),
        galley,
        text_col,
    );
    if chevron {
        ui.painter().text(
            egui::pos2(rect.right() - 11.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "▾",
            egui::FontId::proportional(10.0),
            text_col,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, pressed, label));
    resp
}

/// "More" link that opens the channel About dialog (underline on hover).
fn channel_more_link(ui: &mut egui::Ui) -> bool {
    let font = egui::FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap("More".to_owned(), font, ui.visuals().text_color());
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(galley.size().x + 4.0, galley.size().y + 4.0),
        egui::Sense::click(),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let pos = rect.left_top() + egui::vec2(2.0, 2.0);
    let galley_size = galley.size();
    ui.painter().galley(pos, galley, ui.visuals().text_color());
    if resp.hovered() || resp.has_focus() {
        ui.painter().line_segment(
            [
                egui::pos2(pos.x, pos.y + galley_size.y + 1.5),
                egui::pos2(pos.x + galley_size.x, pos.y + galley_size.y + 1.5),
            ],
            egui::Stroke::new(1.0, ui.visuals().text_color()),
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More"));
    resp.clicked()
}

/// Compact channel head: avatar, title + verified, handle/stats, description
/// preview with About dialog entry, and the subscription action row.
#[allow(clippy::too_many_arguments)]
fn channel_head(
    ui: &mut egui::Ui,
    target: &RemoteTarget,
    page: &BrowsePage,
    subscriptions: &[LocalSubscription],
    card_ctx: &CardViewCtx<'_>,
    compact: bool,
    narrow: bool,
    thumbs: &mut ThumbCache,
    account_anchor: &mut egui::Rect,
    acts: &mut Vec<UiAction>,
) {
    let avail = ui.available_width();
    let avatar_sz = if narrow {
        super::design::CHANNEL_AVATAR_NARROW
    } else if compact {
        super::design::CHANNEL_AVATAR_COMPACT
    } else {
        super::design::CHANNEL_AVATAR_SIZE
    };
    let title_size = if narrow {
        super::design::CHANNEL_TITLE_NARROW
    } else if compact {
        super::design::CHANNEL_TITLE_COMPACT
    } else {
        (avail * super::design::CHANNEL_TITLE_VW).clamp(
            super::design::CHANNEL_TITLE_MIN_SIZE,
            super::design::CHANNEL_TITLE_MAX_SIZE,
        )
    };
    let action_h = if narrow {
        super::design::CHANNEL_ACTION_H_NARROW
    } else {
        super::design::CHANNEL_ACTION_H
    };
    let key = channel_state_key(target);
    let about_id = egui::Id::unique(("fp45d5-about", key.clone()));
    let acct_id = egui::Id::unique(("fp45d5-acct-menu", key.clone()));
    let about = page.about.as_ref();
    let video_count = about.map(|a| a.video_count.as_str()).unwrap_or("");

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = if narrow { 10.0 } else { 18.0 };
        let (av_rect, _) =
            ui.allocate_exact_size(egui::vec2(avatar_sz, avatar_sz), egui::Sense::hover());
        paint_channel_avatar(
            ui,
            av_rect,
            page.artwork.as_deref().unwrap_or(""),
            &page.title,
            thumbs,
        );

        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = if narrow { 3.0 } else { 5.0 };

            // Title + verified badge.
            if !page.title.is_empty() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 9.0;
                    ui.label(RichText::new(&page.title).size(title_size).strong());
                    if page.verified {
                        ui.label(
                            RichText::new("✓")
                                .size(if narrow { 11.0 } else { 14.0 })
                                .strong()
                                .color(ui.visuals().hyperlink_color),
                        )
                        .on_hover_text("Verified channel");
                    }
                });
            }

            // Handle + available statistics (never fabricated).
            let meta_color = ui.visuals().weak_text_color();
            let mut meta = Vec::new();
            if !page.handle.is_empty() {
                meta.push(
                    RichText::new(&page.handle)
                        .size(12.5)
                        .color(ui.visuals().text_color().gamma_multiply(0.9)),
                );
            }
            if !page.byline.is_empty() {
                meta.push(RichText::new(&page.byline).size(12.5).color(meta_color));
            }
            if !video_count.is_empty() {
                meta.push(RichText::new(video_count).size(12.5).color(meta_color));
            }
            if !page.privacy.is_empty() {
                meta.push(RichText::new(&page.privacy).size(12.5).color(meta_color));
            }
            if !meta.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = if narrow { 6.0 } else { 11.0 };
                    for item in meta {
                        ui.label(item);
                    }
                });
            }

            // Brief description preview + About dialog entry. The preview is a
            // fixed-width single-line ellipsis so the "More" link stays beside it.
            if !page.description.is_empty() || page.about.is_some() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let more_w = 44.0;
                    if !page.description.is_empty() {
                        let desc_w = (ui.available_width() - more_w).max(60.0);
                        ui.allocate_ui(egui::vec2(desc_w, 20.0), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&page.description)
                                        .size(if narrow { 11.5 } else { 13.0 })
                                        .color(ui.visuals().text_color().gamma_multiply(0.85)),
                                )
                                .truncate()
                                .selectable(false),
                            );
                        });
                    }
                    if channel_more_link(ui) {
                        let now = ui.input(|i| i.time);
                        ui.ctx().data_mut(|d| {
                            d.remove::<f64>(acct_id);
                            d.insert_temp(about_id, now);
                        });
                    }
                });
            }

            // Subscription actions: local library vs Google account, plus browser.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                if let Some(id) = &page.channel_id
                    && !page.title.is_empty()
                {
                    let subscribed = subscriptions.iter().any(|sub| sub.channel_id == *id);
                    let label = if subscribed {
                        tr!(library_subscribed_local)
                    } else {
                        tr!(library_subscribe_local)
                    };
                    if channel_action_btn(ui, subscribed, label, action_h, None, false)
                        .on_hover_text("Local library subscription")
                        .clicked()
                    {
                        if subscribed {
                            acts.push(UiAction::UnsubscribeChannel(id.clone()));
                        } else {
                            acts.push(UiAction::AddManualSubscription {
                                channel_id: id.clone(),
                                channel_name: page.title.clone(),
                                group_name: String::new(),
                            });
                        }
                    }
                    if card_ctx.signed_in {
                        let resp = channel_action_btn(
                            ui,
                            false,
                            "Google account",
                            action_h,
                            Some(ChannelActionIcon::Account),
                            true,
                        )
                        .on_hover_text("Google account subscription");
                        *account_anchor = resp.rect;
                        let open = ui.ctx().data(|d| d.get_temp::<f64>(acct_id)).is_some();
                        if resp.clicked() {
                            let now = ui.input(|i| i.time);
                            ui.ctx().data_mut(|d| {
                                if open {
                                    d.remove::<f64>(acct_id);
                                } else {
                                    d.insert_temp(acct_id, now);
                                }
                            });
                        }
                    }
                }
                if channel_action_btn(
                    ui,
                    false,
                    tr!(phase6_open_browser),
                    action_h,
                    Some(ChannelActionIcon::External),
                    false,
                )
                .clicked()
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(target.url()));
                }
            });
        });
    });
}

/// Underlined channel navigation tabs (backend-supplied only) with the
/// expandable search-within-channel field on the right.
#[allow(clippy::too_many_arguments)]
fn channel_tab_bar(
    ui: &mut egui::Ui,
    target: &RemoteTarget,
    page: &BrowsePage,
    loading: bool,
    channel_search_query: &mut String,
    compact: bool,
    narrow: bool,
    key: &str,
    acts: &mut Vec<UiAction>,
) {
    let tab_h = if narrow {
        super::design::CHANNEL_TAB_H_NARROW
    } else {
        super::design::CHANNEL_TAB_H
    };
    let bar_h = if narrow {
        tab_h
    } else {
        super::design::CHANNEL_TAB_BAR_H
    };
    let full_w = ui.available_width();
    let (bar_rect, _) = ui.allocate_exact_size(egui::vec2(full_w, bar_h), egui::Sense::hover());

    let search_supported = page.channel_id.is_some() && page.channel_search_params.is_some();
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Max)),
    );
    child.spacing_mut().item_spacing.x = if narrow {
        14.0
    } else if compact {
        15.0
    } else {
        21.0
    };
    for (idx, tab) in page.tabs.iter().enumerate() {
        let tid = child.make_persistent_id(("fp45d5-tab", key, idx));
        let font = egui::FontId::proportional(13.0);
        let color = if tab.selected {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        let galley = child
            .painter()
            .layout_no_wrap(tab.title.clone(), font, color);
        let w = galley.size().x + 4.0;
        let (rect, resp) = child.allocate_exact_size(egui::vec2(w, tab_h), egui::Sense::click());
        if resp.hovered() {
            child.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let sel_t = super::design::timed_bool(
            &child,
            tid,
            tab.selected,
            super::design::CHANNEL_TAB_UNDERLINE_SECS,
        );
        child.painter().galley(
            egui::pos2(rect.min.x + 2.0, rect.center().y - galley.size().y * 0.5),
            galley,
            color,
        );
        if sel_t > 0.01 {
            let uw = rect.width() * (0.4 + 0.6 * sel_t);
            let cx = rect.center().x;
            let ur = egui::Rect::from_min_size(
                egui::pos2(
                    cx - uw * 0.5,
                    rect.bottom() - super::design::CHANNEL_TAB_UNDERLINE_H,
                ),
                egui::vec2(uw, super::design::CHANNEL_TAB_UNDERLINE_H),
            );
            child.painter().rect_filled(
                ur,
                egui::CornerRadius {
                    nw: 3,
                    ne: 3,
                    sw: 0,
                    se: 0,
                },
                super::design::SEEKBAR_COLOR.gamma_multiply(sel_t),
            );
        }
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, tab.selected, &tab.title)
        });
        if resp.clicked() && !tab.selected && !loading {
            acts.push(UiAction::OpenChannelTab(target.clone(), tab.params.clone()));
        }
    }
    if search_supported {
        child.add_space(8.0);
        channel_search_wrap(&mut child, page, channel_search_query, compact, key, acts);
    }

    // Hairline under the whole tab bar; the 3px accent underline sits flush on it.
    ui.painter().line_segment(
        [
            egui::pos2(bar_rect.left(), bar_rect.bottom() - 0.5),
            egui::pos2(bar_rect.right(), bar_rect.bottom() - 0.5),
        ],
        egui::Stroke::new(1.0, ui.visuals().window_stroke.color),
    );
}

/// Expandable search-within-channel field: 34px toggle + pill input that grows
/// over 180ms. Submitting runs the existing `SearchChannel` action.
fn channel_search_wrap(
    ui: &mut egui::Ui,
    page: &BrowsePage,
    channel_search_query: &mut String,
    compact: bool,
    key: &str,
    acts: &mut Vec<UiAction>,
) {
    let Some(cid) = page.channel_id.clone() else {
        return;
    };
    let Some(params) = page.channel_search_params.clone() else {
        return;
    };
    let id = ui.make_persistent_id(("fp45d5-chan-search", key));
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let t = super::design::timed_bool(
        ui,
        id.with("expand"),
        open,
        super::design::CHANNEL_SEARCH_EXPAND_SECS,
    );

    // Toggle icon button (34x34).
    let (tg_rect, tg_resp) = ui.allocate_exact_size(
        egui::vec2(
            super::design::CHANNEL_SEARCH_TOGGLE,
            super::design::CHANNEL_SEARCH_TOGGLE,
        ),
        egui::Sense::click(),
    );
    if tg_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov = super::design::timed_bool(ui, tg_resp.id.with("hov"), tg_resp.hovered(), 0.14);
    let bg = ui.visuals().widgets.hovered.bg_fill.gamma_multiply(hov);
    let stroke_col = if open || tg_resp.hovered() || tg_resp.has_focus() {
        ui.visuals().window_stroke.color
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter().rect(
        tg_rect,
        egui::CornerRadius::same(8),
        bg,
        egui::Stroke::new(1.0, stroke_col),
        egui::StrokeKind::Inside,
    );
    let icon_col = if open {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    super::icons::Icon::Search.paint_at(ui.painter(), tg_rect.center(), icon_col);
    tg_resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, open, "Search this channel")
    });
    if tg_resp.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }

    // Expanding pill input, revealed left-to-right like the CSS max-width transition.
    let final_w = if compact {
        super::design::CHANNEL_SEARCH_INPUT_W_COMPACT
    } else {
        super::design::CHANNEL_SEARCH_INPUT_W
    };
    let full_w = final_w + 6.0 + 32.0;
    let vis_w = full_w * t;
    if vis_w < 1.0 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(vis_w, 34.0), egui::Sense::hover());
    let pill = egui::Rect::from_min_size(rect.min, egui::vec2(final_w, 34.0));
    if pill.width() > vis_w {
        ui.painter().rect(
            egui::Rect::from_min_size(rect.min, egui::vec2(vis_w, 34.0)),
            egui::CornerRadius {
                nw: 17,
                ne: if vis_w >= 34.0 {
                    17
                } else {
                    (vis_w * 0.5) as u8
                },
                sw: 17,
                se: if vis_w >= 34.0 {
                    17
                } else {
                    (vis_w * 0.5) as u8
                },
            },
            ui.visuals().faint_bg_color,
            egui::Stroke::new(1.0, ui.visuals().window_stroke.color),
            egui::StrokeKind::Inside,
        );
    } else {
        ui.painter().rect(
            pill,
            egui::CornerRadius::same(17),
            ui.visuals().faint_bg_color,
            egui::Stroke::new(1.0, ui.visuals().window_stroke.color),
            egui::StrokeKind::Inside,
        );
    }
    let mut submit = false;
    if open {
        let inner = egui::Rect::from_min_max(
            egui::pos2(pill.left() + 11.0, pill.min.y),
            egui::pos2(pill.right() - 6.0, pill.max.y),
        );
        let mut field = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        field.set_clip_rect(rect);
        let edit = field.add(
            egui::TextEdit::singleline(channel_search_query)
                .desired_width((inner.width()).max(20.0))
                .hint_text("Search channel…")
                .frame(egui::Frame::NONE)
                .font(egui::TextStyle::Small),
        );
        if edit.lost_focus() && field.input(|i| i.key_pressed(egui::Key::Enter)) {
            submit = true;
        }

        // Go button (32x32) at the fixed right end of the expanded field.
        let go = egui::Rect::from_min_size(
            egui::pos2(rect.left() + final_w + 6.0, rect.min.y + 1.0),
            egui::vec2(32.0, 32.0),
        );
        let go_resp = ui.interact(go, id.with("go"), egui::Sense::click());
        if go_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let go_hov = super::design::timed_bool(ui, id.with("go-hov"), go_resp.hovered(), 0.14);
        ui.painter().rect(
            go,
            egui::CornerRadius::same(8),
            ui.visuals().widgets.hovered.bg_fill.gamma_multiply(go_hov),
            egui::Stroke::NONE,
            egui::StrokeKind::Inside,
        );
        super::icons::Icon::Next.paint_at(ui.painter(), go.center(), ui.visuals().text_color());
        go_resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Run channel search")
        });
        if go_resp.clicked() {
            submit = true;
        }
    }
    if submit && !channel_search_query.trim().is_empty() {
        acts.push(UiAction::SearchChannel {
            channel_id: cid,
            params: Some(params),
            query: channel_search_query.trim().to_owned(),
        });
    }
}

/// Parses a returned poll percentage string ("46%") into a width fraction.
/// Empty or non-numeric values render as text-only rows (no invented bars).
fn poll_percent(votes: &str) -> Option<f32> {
    let raw = votes.trim().trim_end_matches('%');
    let pct: f32 = raw.trim().parse().ok()?;
    (0.0..=100.0).contains(&pct).then_some(pct / 100.0)
}

/// Near-black anchored Google-account subscription menu (150ms entrance).
fn channel_account_menu(
    ui: &mut egui::Ui,
    target: &RemoteTarget,
    page: &BrowsePage,
    anchor: egui::Rect,
    acts: &mut Vec<UiAction>,
) {
    let id = egui::Id::unique(("fp45d5-acct-menu", channel_state_key(target)));
    let Some(opened_at) = ui.ctx().data(|d| d.get_temp::<f64>(id)) else {
        return;
    };
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<f64>(id));
        return;
    }
    let reduced = ctx.global_style().animation_time == 0.0;
    let enter_t = if reduced {
        1.0
    } else {
        let elapsed = (ctx.input(|i| i.time) - opened_at).max(0.0) as f32;
        if elapsed < super::design::CHANNEL_MENU_ENTER_SECS {
            let remaining = (super::design::CHANNEL_MENU_ENTER_SECS - elapsed).max(0.001);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
            super::design::ease_out_cubic(elapsed / super::design::CHANNEL_MENU_ENTER_SECS)
        } else {
            1.0
        }
    };
    let fade = |c: egui::Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let Some(cid) = page.channel_id.clone() else {
        ctx.data_mut(|d| d.remove::<f64>(id));
        return;
    };
    let screen = ctx.content_rect();
    let pop_w = super::design::CHANNEL_MENU_W.min((screen.width() - 20.0).max(180.0));
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - pop_w - 8.0).max(min_x);
    let pos_x = anchor.left().clamp(min_x, max_x);
    let pos_y = (anchor.bottom() + 7.0).max(screen.top() + 8.0) + (1.0 - enter_t) * 5.0;

    let text_col = egui::Color32::from_rgb(230, 237, 243);
    let mut close_now = false;
    let mut popup_rect = egui::Rect::NOTHING;
    egui::Area::new(id.with("area"))
        .order(egui::Order::Tooltip)
        .fixed_pos(egui::pos2(pos_x, pos_y))
        .show(&ctx, |ui| {
            ui.set_width(pop_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(fade(super::design::shell_popup_bg()))
                .stroke(egui::Stroke::new(1.0, fade(super::design::MENU_BORDER)))
                .corner_radius(egui::CornerRadius::same(
                    super::design::CHANNEL_MENU_RADIUS as u8,
                ))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 0,
                    color: fade(egui::Color32::from_black_alpha(150)),
                })
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    let inner_w = pop_w - 12.0;
                    ui.set_width(inner_w);
                    let (sec_r, _) =
                        ui.allocate_exact_size(egui::vec2(inner_w, 24.0), egui::Sense::hover());
                    ui.painter().text(
                        sec_r.left_top() + egui::vec2(6.0, 12.0),
                        egui::Align2::LEFT_CENTER,
                        "Google account",
                        egui::FontId::proportional(10.5),
                        egui::Color32::from_rgb(161, 173, 186),
                    );
                    let mut item = |label: &str, act: &mut bool| {
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(inner_w, 34.0), egui::Sense::click());
                        if resp.hovered() || resp.has_focus() {
                            ui.painter().rect_filled(
                                rect,
                                egui::CornerRadius::same(6),
                                egui::Color32::from_white_alpha(24),
                            );
                        }
                        ui.painter().text(
                            egui::pos2(rect.left() + 10.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            label,
                            egui::FontId::proportional(12.5),
                            text_col,
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, label)
                        });
                        if resp.clicked() {
                            *act = true;
                        }
                    };
                    let mut subscribe = false;
                    let mut unsubscribe = false;
                    item("Subscribe (Account)", &mut subscribe);
                    item("Unsubscribe (Account)", &mut unsubscribe);
                    if subscribe {
                        acts.push(UiAction::AccountPerform(
                            AccountActionKind::SubscribeChannel(cid.clone()),
                        ));
                        close_now = true;
                    }
                    if unsubscribe {
                        acts.push(UiAction::AccountPerform(
                            AccountActionKind::UnsubscribeChannel(cid),
                        ));
                        close_now = true;
                    }
                });
            popup_rect = frame.response.rect;
        });
    let outside = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .press_origin()
                .is_some_and(|p| !popup_rect.contains(p) && !anchor.contains(p))
    });
    if close_now || outside {
        ctx.data_mut(|d| d.remove::<f64>(id));
    }
}

/// Modal About dialog: full description, external links and channel details.
fn channel_about_dialog(
    ui: &mut egui::Ui,
    target: &RemoteTarget,
    page: &BrowsePage,
    acts: &mut Vec<UiAction>,
) {
    let id = egui::Id::unique(("fp45d5-about", channel_state_key(target)));
    let Some(opened_at) = ui.ctx().data(|d| d.get_temp::<f64>(id)) else {
        return;
    };
    let ctx = ui.ctx().clone();
    let close = |ctx: &egui::Context| ctx.data_mut(|d| d.remove::<f64>(id));
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close(&ctx);
        return;
    }
    let reduced = ctx.global_style().animation_time == 0.0;
    let enter_t = if reduced {
        1.0
    } else {
        let elapsed = (ctx.input(|i| i.time) - opened_at).max(0.0) as f32;
        if elapsed < super::design::CHANNEL_ABOUT_ENTER_SECS {
            let remaining = (super::design::CHANNEL_ABOUT_ENTER_SECS - elapsed).max(0.001);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
            super::design::ease_out_cubic(elapsed / super::design::CHANNEL_ABOUT_ENTER_SECS)
        } else {
            1.0
        }
    };
    let screen = ctx.content_rect();
    let w = super::design::CHANNEL_ABOUT_W.min((screen.width() - 32.0).max(280.0));
    let max_body_h = (screen.height() * 0.85 - 56.0).max(140.0);

    let about = page.about.as_ref();
    let has_body = !page.description.is_empty()
        || !page.byline.is_empty()
        || !page.handle.is_empty()
        || about.is_some_and(|a| {
            !a.external_links.is_empty()
                || !a.joined.is_empty()
                || !a.country.is_empty()
                || !a.total_views.is_empty()
                || !a.video_count.is_empty()
                || !a.subscriber_count.is_empty()
                || !a.phone_verified.is_empty()
                || !a.display_url.is_empty()
                || !a.canonical_url.is_empty()
        });
    if !has_body {
        close(&ctx);
        return;
    }

    // Dark popover style so text stays legible on the near-black dialog in every theme.
    let menu_style = {
        let mut mv = (*ctx.style_of(egui::Theme::Dark)).clone();
        mv.visuals.override_text_color = Some(egui::Color32::from_rgb(226, 232, 239));
        mv.visuals.widgets.inactive.bg_fill = egui::Color32::TRANSPARENT;
        mv.visuals.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        mv.visuals.widgets.hovered.bg_fill = egui::Color32::from_white_alpha(24);
        mv.visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_white_alpha(24);
        mv.visuals.widgets.hovered.bg_stroke = egui::Stroke::NONE;
        mv.visuals.widgets.active.bg_fill = egui::Color32::from_white_alpha(38);
        mv.visuals.widgets.active.weak_bg_fill = egui::Color32::from_white_alpha(38);
        std::sync::Arc::new(mv)
    };

    let mut closed = false;
    let mut dialog_acts: Vec<UiAction> = Vec::new();
    // Backdrop: dims and blocks interaction with the page behind (modal).
    egui::Area::new(id.with("backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(&ctx, |ui| {
            let resp = ui.allocate_rect(screen, egui::Sense::click());
            ui.painter().rect_filled(
                screen,
                0,
                egui::Color32::from_black_alpha(((128.0 * enter_t) as u8).clamp(0, 128)),
            );
            if resp.clicked() {
                closed = true;
            }
        });
    egui::Area::new(id.with("dialog"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(&ctx, |ui| {
            ui.set_style(menu_style);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            ui.set_width(w);
            egui::Frame::NONE
                .fill(super::design::channel_about_bg())
                .stroke(egui::Stroke::new(
                    1.0,
                    egui::Color32::from_rgb(0x47, 0x51, 0x5B),
                ))
                .corner_radius(egui::CornerRadius::same(
                    super::design::CHANNEL_ABOUT_RADIUS as u8,
                ))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 48,
                    spread: 0,
                    color: egui::Color32::from_black_alpha(150),
                })
                .show(ui, |ui| {
                    ui.set_width(w);
                    // Header.
                    let (hdr, _hdr_resp) =
                        ui.allocate_exact_size(egui::vec2(w, 52.0), egui::Sense::hover());
                    let mut title_job = egui::text::LayoutJob::single_section(
                        format!("About {}", page.title),
                        egui::TextFormat {
                            font_id: egui::FontId::proportional(17.5),
                            color: egui::Color32::from_rgb(237, 241, 246),
                            ..Default::default()
                        },
                    );
                    title_job.wrap = egui::text::TextWrapping {
                        max_width: (w - 72.0).max(120.0),
                        max_rows: 1,
                        break_anywhere: false,
                        overflow_character: Some('…'),
                    };
                    let title_galley = ui.painter().layout_job(title_job);
                    ui.painter().galley(
                        egui::pos2(
                            hdr.left() + 20.0,
                            hdr.center().y - title_galley.size().y * 0.5,
                        ),
                        title_galley,
                        egui::Color32::from_rgb(237, 241, 246),
                    );
                    let close_btn = egui::Rect::from_min_size(
                        egui::pos2(hdr.right() - 44.0, hdr.min.y + 9.0),
                        egui::vec2(32.0, 34.0),
                    );
                    let cb_resp = ui.interact(close_btn, id.with("close"), egui::Sense::click());
                    if cb_resp.hovered() {
                        ui.painter().rect_filled(
                            close_btn,
                            egui::CornerRadius::same(7),
                            egui::Color32::from_white_alpha(24),
                        );
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    super::icons::Icon::Close.paint_at(
                        ui.painter(),
                        close_btn.center(),
                        egui::Color32::from_rgb(230, 237, 243),
                    );
                    cb_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, "Close About")
                    });
                    if cb_resp.clicked() {
                        closed = true;
                    }
                    ui.painter().line_segment(
                        [
                            egui::pos2(hdr.left(), hdr.bottom()),
                            egui::pos2(hdr.right(), hdr.bottom()),
                        ],
                        egui::Stroke::new(1.0, egui::Color32::from_rgb(51, 60, 69)),
                    );
                    // Body with proper horizontal & bottom padding.
                    egui::ScrollArea::vertical()
                        .id_salt("fp45d5-about-body")
                        .max_height(max_body_h)
                        .min_scrolled_height(max_body_h.min(460.0))
                        .show(ui, |ui| {
                            egui::Frame::NONE
                                .inner_margin(egui::Margin {
                                    left: 20,
                                    right: 20,
                                    top: 8,
                                    bottom: 16,
                                })
                                .show(ui, |ui| {
                                    ui.set_width((w - 40.0).max(200.0));
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    ui.spacing_mut().interact_size.y = 20.0;
                                    let heading = |ui: &mut egui::Ui, text: &str| {
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(text)
                                                .size(14.0)
                                                .strong()
                                                .color(egui::Color32::from_rgb(237, 241, 246)),
                                        );
                                    };
                                    let section_rule = |ui: &mut egui::Ui| {
                                        ui.add_space(2.0);
                                        let r = ui
                                            .allocate_exact_size(
                                                egui::vec2(ui.available_width(), 1.0),
                                                egui::Sense::hover(),
                                            )
                                            .0;
                                        ui.painter().line_segment(
                                            [r.left_center(), r.right_center()],
                                            egui::Stroke::new(
                                                1.0,
                                                egui::Color32::from_rgb(46, 54, 62),
                                            ),
                                        );
                                    };
                                    let mut wrote_section = false;
                                    if !page.description.is_empty() {
                                        heading(ui, "Description");
                                        paint_rich_text_interactive(
                                            ui,
                                            &page.description,
                                            &mut dialog_acts,
                                        );
                                        wrote_section = true;
                                    }
                                    if let Some(about) = about
                                        && !about.external_links.is_empty()
                                    {
                                        if wrote_section {
                                            section_rule(ui);
                                        }
                                        heading(ui, "Links");
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 6.0;
                                            for link in &about.external_links {
                                                let link_display = link
                                                    .url
                                                    .trim_start_matches("https://")
                                                    .trim_end_matches('/');
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    if ui
                                                        .link(
                                                            RichText::new(&link.title)
                                                                .size(13.0)
                                                                .strong()
                                                                .color(egui::Color32::from_rgb(
                                                                    155, 197, 236,
                                                                )),
                                                        )
                                                        .on_hover_text(&link.url)
                                                        .clicked()
                                                    {
                                                        dialog_acts.push(
                                                            UiAction::OpenExternalUrl(
                                                                link.url.clone(),
                                                            ),
                                                        );
                                                    }
                                                    ui.label(
                                                        RichText::new(link_display)
                                                            .size(11.5)
                                                            .color(egui::Color32::from_rgb(
                                                                154, 166, 178,
                                                            )),
                                                    );
                                                });
                                            }
                                        });
                                        wrote_section = true;
                                    }
                                    let phone_verified =
                                        about.map(|a| a.phone_verified.as_str()).unwrap_or("");
                                    let display_url = about
                                        .map(|a| {
                                            if !a.display_url.is_empty() {
                                                a.display_url.as_str()
                                            } else {
                                                a.canonical_url
                                                    .trim_start_matches("https://")
                                                    .trim_end_matches('/')
                                            }
                                        })
                                        .unwrap_or("");
                                    let canonical_url =
                                        about.map(|a| a.canonical_url.as_str()).unwrap_or("");
                                    let country = about.map(|a| a.country.as_str()).unwrap_or("");
                                    let joined = about.map(|a| a.joined.as_str()).unwrap_or("");
                                    let subscribers = about
                                        .filter(|a| !a.subscriber_count.is_empty())
                                        .map(|a| a.subscriber_count.as_str())
                                        .unwrap_or(page.byline.as_str());
                                    let video_count =
                                        about.map(|a| a.video_count.as_str()).unwrap_or("");
                                    let total_views =
                                        about.map(|a| a.total_views.as_str()).unwrap_or("");
                                    let handle_fallback = if display_url.is_empty() {
                                        page.handle.as_str()
                                    } else {
                                        ""
                                    };
                                    let has_fields = !phone_verified.is_empty()
                                        || !display_url.is_empty()
                                        || !handle_fallback.is_empty()
                                        || !country.is_empty()
                                        || !joined.is_empty()
                                        || !subscribers.is_empty()
                                        || !video_count.is_empty()
                                        || !total_views.is_empty();
                                    if has_fields {
                                        if wrote_section {
                                            section_rule(ui);
                                        }
                                        heading(ui, "More info");
                                        let icon_col = egui::Color32::from_rgb(161, 173, 186);
                                        let value_col = egui::Color32::from_rgb(220, 226, 234);
                                        let info_row =
                                            |ui: &mut egui::Ui,
                                             icon: super::icons::Icon,
                                             text: &str| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 10.0;
                                                    let (r, _) = ui.allocate_exact_size(
                                                        egui::vec2(22.0, 22.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    icon.paint_at(
                                                        ui.painter(),
                                                        r.center(),
                                                        icon_col,
                                                    );
                                                    ui.label(
                                                        RichText::new(text)
                                                            .size(13.0)
                                                            .color(value_col),
                                                    );
                                                });
                                            };
                                        if !phone_verified.is_empty() {
                                            info_row(ui, super::icons::Icon::Check, phone_verified);
                                        }
                                        if !display_url.is_empty() {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 10.0;
                                                let (r, _) = ui.allocate_exact_size(
                                                    egui::vec2(22.0, 22.0),
                                                    egui::Sense::hover(),
                                                );
                                                super::icons::Icon::User.paint_at(
                                                    ui.painter(),
                                                    r.center(),
                                                    icon_col,
                                                );
                                                if !canonical_url.is_empty() {
                                                    if ui
                                                        .link(
                                                            RichText::new(display_url)
                                                                .size(13.0)
                                                                .color(egui::Color32::from_rgb(
                                                                    155, 197, 236,
                                                                )),
                                                        )
                                                        .on_hover_text(canonical_url)
                                                        .clicked()
                                                    {
                                                        dialog_acts.push(
                                                            UiAction::OpenExternalUrl(
                                                                canonical_url.to_owned(),
                                                            ),
                                                        );
                                                    }
                                                } else {
                                                    ui.label(
                                                        RichText::new(display_url)
                                                            .size(13.0)
                                                            .color(value_col),
                                                    );
                                                }
                                            });
                                        } else if !handle_fallback.is_empty() {
                                            info_row(ui, super::icons::Icon::User, handle_fallback);
                                        }
                                        if !country.is_empty() {
                                            info_row(ui, super::icons::Icon::Pin, country);
                                        }
                                        if !joined.is_empty() {
                                            info_row(ui, super::icons::Icon::Clock, joined);
                                        }
                                        if !subscribers.is_empty() {
                                            info_row(ui, super::icons::Icon::Subs, subscribers);
                                        }
                                        if !video_count.is_empty() {
                                            info_row(ui, super::icons::Icon::Play, video_count);
                                        }
                                        if !total_views.is_empty() {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 10.0;
                                                let (r, _) = ui.allocate_exact_size(
                                                    egui::vec2(22.0, 22.0),
                                                    egui::Sense::hover(),
                                                );
                                                let p = ui.painter();
                                                let eye = egui::Rect::from_center_size(
                                                    r.center(),
                                                    egui::vec2(14.0, 9.0),
                                                );
                                                p.rect_stroke(
                                                    eye,
                                                    egui::CornerRadius::same(5),
                                                    egui::Stroke::new(1.4, icon_col),
                                                    egui::StrokeKind::Inside,
                                                );
                                                p.circle_filled(r.center(), 2.2, icon_col);
                                                ui.label(
                                                    RichText::new(total_views)
                                                        .size(13.0)
                                                        .color(value_col),
                                                );
                                            });
                                        }
                                    }
                                });
                        });
                });
        });
    if closed {
        close(&ctx);
    }
    acts.extend(dialog_acts);
}

/// Community post column rendered directly inside the unified channel `ScrollArea`.
fn channel_community_posts(
    ui: &mut egui::Ui,
    page: &BrowsePage,
    card_ctx: &CardViewCtx<'_>,
    narrow: bool,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let max_w = super::design::COMMUNITY_MAX_W.min(ui.available_width());
    ui.scope(|ui| {
        ui.set_max_width(max_w);
        ui.spacing_mut().item_spacing.y = super::design::COMMUNITY_GAP;
        for post in &page.posts {
            let t = super::design::timed_appear(
                ui,
                ui.make_persistent_id(("fp45d5-post", &post.id)),
                super::design::CHANNEL_APPEAR_SECS,
            );
            egui::Frame::NONE
                .fill(ui.visuals().faint_bg_color)
                .stroke(egui::Stroke::new(1.0, ui.visuals().window_stroke.color))
                .corner_radius(egui::CornerRadius::same(
                    super::design::COMMUNITY_CARD_RADIUS as u8,
                ))
                .inner_margin(egui::Margin::symmetric(
                    if narrow { 12 } else { 16 },
                    if narrow { 12 } else { 16 },
                ))
                .show(ui, |ui| {
                    if t < 1.0 {
                        ui.multiply_opacity(t);
                    }
                    paint_community_card(ui, post, card_ctx, narrow, thumbs, acts);
                });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn paint_community_card(
    ui: &mut egui::Ui,
    post: &CommunityPost,
    card_ctx: &CardViewCtx<'_>,
    narrow: bool,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let inner_w = ui.available_width();

    // Post header: 36px avatar + author + published time.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (av, _) = ui.allocate_exact_size(
            egui::vec2(
                super::design::COMMUNITY_AVATAR,
                super::design::COMMUNITY_AVATAR,
            ),
            egui::Sense::hover(),
        );
        paint_channel_avatar(ui, av, &post.author_avatar, &post.author, thumbs);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(&post.author).size(13.0).strong());
            if !post.published.is_empty() {
                ui.label(
                    RichText::new(&post.published)
                        .size(11.0)
                        .color(ui.visuals().weak_text_color()),
                );
            }
        });
    });

    if !post.text.is_empty() {
        ui.add_space(6.0);
        paint_rich_text_interactive(ui, &post.text, acts);
    }

    // Post image (16:9, capped width).
    if let Some(img) = &post.image_url {
        ui.add_space(6.0);
        let w = inner_w.min(560.0);
        let (r, _) = ui.allocate_exact_size(
            egui::vec2(w, (w * 9.0 / 16.0).round()),
            egui::Sense::hover(),
        );
        thumbs.paint(ui, r, img, 9.0);
    }

    // Poll: rows with returned percentage bars (text-only when unavailable).
    if !post.poll_choices.is_empty() {
        ui.add_space(8.0);
        let poll_w = inner_w.min(450.0);
        for (idx, choice) in post.poll_choices.iter().enumerate() {
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(poll_w, 38.0), egui::Sense::hover());
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Label,
                    true,
                    format!("{} {}", choice.text, choice.votes),
                )
            });
            ui.painter().rect(
                rect,
                egui::CornerRadius::same(8),
                ui.visuals().widgets.inactive.bg_fill,
                egui::Stroke::new(1.0, ui.visuals().window_stroke.color),
                egui::StrokeKind::Inside,
            );
            let pct = poll_percent(&choice.votes);
            if let Some(frac) = pct {
                let bar = egui::Rect::from_min_size(
                    rect.min,
                    egui::vec2(rect.width() * frac, rect.height()),
                );
                ui.painter().rect_filled(
                    bar,
                    egui::CornerRadius {
                        nw: 8,
                        sw: 8,
                        ne: 0,
                        se: 0,
                    },
                    ui.visuals().widgets.hovered.bg_fill.gamma_multiply(0.75),
                );
            }
            ui.painter().text(
                egui::pos2(
                    rect.left() + 10.0,
                    rect.center().y - if pct.is_some() { 7.0 } else { 0.0 },
                ),
                if pct.is_some() {
                    egui::Align2::LEFT_TOP
                } else {
                    egui::Align2::LEFT_CENTER
                },
                &choice.text,
                egui::FontId::proportional(12.5),
                ui.visuals().text_color(),
            );
            if !choice.votes.is_empty() {
                ui.painter().text(
                    egui::pos2(
                        rect.right() - 10.0,
                        rect.center().y - if pct.is_some() { 7.0 } else { 0.0 },
                    ),
                    if pct.is_some() {
                        egui::Align2::RIGHT_TOP
                    } else {
                        egui::Align2::RIGHT_CENTER
                    },
                    &choice.votes,
                    egui::FontId::proportional(11.5),
                    ui.visuals().weak_text_color(),
                );
            }
            if idx + 1 < post.poll_choices.len() {
                ui.add_space(7.0);
            }
        }
        if !post.poll_total_votes.is_empty() {
            ui.label(
                RichText::new(&post.poll_total_votes)
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            );
        }
    }

    // Attached video card.
    if let Some(vid) = &post.attached_video {
        ui.add_space(6.0);
        let card_w = inner_w.min(440.0);
        let thumb_w: f32 = if narrow { 105.0 } else { 130.0 };
        let thumb_h = (thumb_w * 9.0 / 16.0).round();
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(card_w, thumb_h + 14.0), egui::Sense::click());
        let hovered = resp.hovered() || resp.has_focus();
        let hov = super::design::timed_bool(
            ui,
            ui.make_persistent_id(("fp45d5-post-vid", &post.id)),
            hovered,
            0.14,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let fill = if hov > 0.5 {
            ui.visuals().widgets.hovered.bg_fill
        } else {
            ui.visuals().faint_bg_color
        };
        ui.painter().rect(
            rect,
            egui::CornerRadius::same(9),
            fill,
            egui::Stroke::new(1.0, ui.visuals().window_stroke.color),
            egui::StrokeKind::Inside,
        );
        let thumb = egui::Rect::from_min_size(
            rect.min + egui::vec2(7.0, 7.0),
            egui::vec2(thumb_w, thumb_h),
        );
        thumbs.paint(ui, thumb, &vid.thumbnail_url, 6.0);
        super::components::draw_duration_badge_styled(
            ui,
            thumb,
            vid,
            card_ctx.watched_ids.contains(&vid.id),
            6.0,
            4,
        );
        let title_font = egui::FontId::proportional(13.0);
        let galley = ui.painter().layout(
            vid.title.clone(),
            title_font,
            ui.visuals().text_color(),
            (rect.width() - thumb_w - 24.0).max(40.0),
        );
        ui.painter().galley(
            egui::pos2(
                thumb.right() + 10.0,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            ui.visuals().text_color(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, !vid.unavailable, &vid.title)
        });
        if resp.clicked() && !vid.unavailable {
            acts.push(UiAction::OpenWatch(vid.id.clone()));
        }
    }

    // Post meta: likes (heart glyph) and reply count.
    if !post.likes.is_empty() || !post.reply_count.is_empty() {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            let mut parts = Vec::new();
            if !post.likes.is_empty() {
                parts.push(format!(
                    "{} {}",
                    post.likes,
                    if post.likes == "1" { "like" } else { "likes" }
                ));
            }
            if !post.reply_count.is_empty() {
                parts.push(post.reply_count.clone());
            }
            let text = parts.join(" · ");
            let (r, _) = ui.allocate_exact_size(egui::vec2(17.0, 17.0), egui::Sense::hover());
            super::icons::Icon::Heart.paint_at(
                ui.painter(),
                r.center(),
                ui.visuals().weak_text_color(),
            );
            ui.label(
                RichText::new(text)
                    .size(12.0)
                    .color(ui.visuals().weak_text_color()),
            );
        });
    }
}

fn channel_head_skeleton(ui: &mut egui::Ui, avail_w: f32, compact: bool, narrow: bool) {
    let base = ui.visuals().faint_bg_color;
    let p = |ui: &egui::Ui, offset: f32| {
        super::components::shimmer_color(ui, base, super::components::shimmer_phase(ui, offset))
    };
    let banner_h = (avail_w * super::design::CHANNEL_BANNER_VW).clamp(
        super::design::CHANNEL_BANNER_MIN_H,
        super::design::CHANNEL_BANNER_MAX_H,
    );
    let (banner_r, _) = ui.allocate_exact_size(egui::vec2(avail_w, banner_h), egui::Sense::hover());
    ui.painter().rect_filled(
        banner_r,
        egui::CornerRadius::same(super::design::CHANNEL_BANNER_RADIUS as u8),
        p(ui, 0.0),
    );
    ui.add_space(if narrow { 8.0 } else { 12.0 });

    let avatar_sz = if narrow {
        super::design::CHANNEL_AVATAR_NARROW
    } else if compact {
        super::design::CHANNEL_AVATAR_COMPACT
    } else {
        super::design::CHANNEL_AVATAR_SIZE
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = if narrow { 10.0 } else { 18.0 };
        let (av_r, _) =
            ui.allocate_exact_size(egui::vec2(avatar_sz, avatar_sz), egui::Sense::hover());
        ui.painter()
            .circle_filled(av_r.center(), avatar_sz * 0.5, p(ui, 0.08));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = if narrow { 5.0 } else { 7.0 };
            let col_w = ui.available_width().clamp(120.0, 460.0);
            for (frac, h, off) in [
                (0.46, if narrow { 20.0 } else { 26.0 }, 0.14),
                (0.62, 13.0, 0.20),
                (0.84, 13.0, 0.26),
            ] {
                let (r, _) =
                    ui.allocate_exact_size(egui::vec2(col_w * frac, h), egui::Sense::hover());
                ui.painter()
                    .rect_filled(r, egui::CornerRadius::same(5), p(ui, off));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let btn_h = if narrow {
                    super::design::CHANNEL_ACTION_H_NARROW
                } else {
                    super::design::CHANNEL_ACTION_H
                };
                for (w, off) in [(132.0, 0.32), (124.0, 0.38)] {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(w, btn_h), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(r, egui::CornerRadius::same(9), p(ui, off));
                }
            });
        });
    });

    ui.add_space(if narrow { 8.0 } else { 14.0 });
    let bar_h = if narrow {
        super::design::CHANNEL_TAB_H_NARROW
    } else {
        super::design::CHANNEL_TAB_BAR_H
    };
    let (bar_r, _) = ui.allocate_exact_size(egui::vec2(avail_w, bar_h), egui::Sense::hover());
    let mut tx = bar_r.left();
    for (idx, w) in [58.0, 62.0, 56.0, 48.0, 74.0].into_iter().enumerate() {
        let r =
            egui::Rect::from_min_size(egui::pos2(tx, bar_r.center().y - 7.0), egui::vec2(w, 14.0));
        ui.painter().rect_filled(
            r,
            egui::CornerRadius::same(5),
            p(ui, 0.42 + idx as f32 * 0.05),
        );
        tx += w + if narrow { 14.0 } else { 21.0 };
    }
    ui.painter().line_segment(
        [
            egui::pos2(bar_r.left(), bar_r.bottom() - 0.5),
            egui::pos2(bar_r.right(), bar_r.bottom() - 0.5),
        ],
        egui::Stroke::new(1.0, ui.visuals().window_stroke.color),
    );
}

fn channel_empty_message(page: &BrowsePage) -> &'static str {
    let tab = page
        .tabs
        .iter()
        .find(|t| t.selected)
        .map(|t| t.title.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if tab.contains("short") {
        "No shorts"
    } else if tab.contains("post") || tab.contains("community") {
        "No posts"
    } else if tab.contains("live") || tab.contains("stream") {
        "No live streams"
    } else if tab.contains("playlist") {
        "No playlists"
    } else if tab.contains("release") {
        "No releases"
    } else if tab.contains("podcast") {
        "No podcasts"
    } else if tab.contains("course") {
        "No courses"
    } else if tab.contains("video") {
        "No videos"
    } else {
        "No items"
    }
}

/// The redesigned channel page entry point (FP4.5D.5).
/// Banner, channel metadata, tabs, sort chips, and videos/posts share one
/// outer `ScrollArea` and auto-load more items as the user scrolls near the bottom.
#[allow(clippy::too_many_arguments)]
fn channel_page(
    ui: &mut egui::Ui,
    target: &RemoteTarget,
    page: &BrowsePage,
    loading: bool,
    subscriptions: &[LocalSubscription],
    channel_search_query: &mut String,
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let key = channel_state_key(target);
    let mut account_anchor = egui::Rect::NOTHING;
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(("channel-page-scroll", &key))
        .auto_shrink([false, false]);
    if let Some(y) = pending_scroll_y {
        scroll = scroll.vertical_scroll_offset(y.max(0.0));
    }

    let out = scroll.show(ui, |ui| {
        let avail_w = ui.available_width();
        let compact = avail_w <= super::design::RAIL_BREAKPOINT;
        let narrow = avail_w <= super::design::HEADER_COMPACT_BREAKPOINT;

        if loading && page.title.is_empty() {
            channel_head_skeleton(ui, avail_w, compact, narrow);
            ui.add_space(12.0);
            super::components::skeleton_home_inline(ui, false, 2);
            return;
        }

        // Compact rounded banner — only when the backend returned one.
        if let Some(banner) = &page.banner {
            let h = (avail_w * super::design::CHANNEL_BANNER_VW).clamp(
                super::design::CHANNEL_BANNER_MIN_H,
                super::design::CHANNEL_BANNER_MAX_H,
            );
            let (rect, _) = ui.allocate_exact_size(egui::vec2(avail_w, h), egui::Sense::hover());
            thumbs.paint(ui, rect, banner, super::design::CHANNEL_BANNER_RADIUS);
            ui.add_space(if narrow { 8.0 } else { 12.0 });
        }

        channel_head(
            ui,
            target,
            page,
            subscriptions,
            card_ctx,
            compact,
            narrow,
            thumbs,
            &mut account_anchor,
            acts,
        );
        ui.add_space(if narrow { 8.0 } else { 14.0 });
        channel_tab_bar(
            ui,
            target,
            page,
            loading,
            channel_search_query,
            compact,
            narrow,
            &key,
            acts,
        );

        // Sort/filter chips (e.g. Latest / Popular / Oldest) right below the tab bar.
        if !page.topic_chips.is_empty() {
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                for chip in &page.topic_chips {
                    if ui
                        .add_enabled_ui(!loading, |ui| {
                            search_chip_button(ui, &chip.title, chip.selected)
                        })
                        .inner
                        .clicked()
                        && !chip.selected
                    {
                        acts.push(UiAction::ApplyChip(chip.clone()));
                    }
                }
            });
        }

        if !page.links.is_empty() {
            ui.add_space(8.0);
            egui::CollapsingHeader::new(tr!(phase6_channels_playlists))
                .default_open(false)
                .show(ui, |ui| {
                    for link in &page.links {
                        ui.horizontal(|ui| {
                            let kind = match link.target {
                                RemoteTarget::Channel(_) => tr!(phase6_channel),
                                RemoteTarget::Playlist(_) => tr!(phase6_playlist),
                            };
                            if ui.link(&link.title).clicked() {
                                acts.push(UiAction::OpenRemote(link.target.clone()));
                            }
                            ui.weak(kind);
                        });
                    }
                });
        }

        ui.add_space(12.0);
        if !loading
            && page.videos.is_empty()
            && page.links.is_empty()
            && page.posts.is_empty()
            && !page.title.is_empty()
        {
            ui.add_space(18.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(channel_empty_message(page))
                        .size(14.0)
                        .color(ui.visuals().weak_text_color()),
                );
            });
            ui.add_space(18.0);
        }

        if !page.posts.is_empty() && page.videos.is_empty() {
            channel_community_posts(ui, page, card_ctx, narrow, thumbs, acts);
        } else if loading && page.videos.is_empty() && page.links.is_empty() {
            super::components::skeleton_home_inline(ui, false, 2);
        } else {
            super::components::home_grid_inline(ui, &page.videos, card_ctx, Some(thumbs), acts);
        }

        if loading && !page.videos.is_empty() {
            ui.add_space(12.0);
            super::components::skeleton_home_inline(ui, false, 1);
        } else if loading && !page.posts.is_empty() {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| {
                ui.spinner();
            });
            ui.add_space(10.0);
        }
    });

    *scroll_y = out.state.clamped_offset().y;

    // Infinite scroll: auto-fetch the next page near the bottom instead of showing a Load More button.
    let has_content = !page.videos.is_empty() || !page.posts.is_empty();
    let remaining = out.content_size.y - (out.state.clamped_offset().y + out.inner_rect.height());
    let auto_id = ui.make_persistent_id(("channel-auto-load", &key));
    if let Some(tok) = page.continuation.as_deref() {
        let now = ui.input(|i| i.time);
        let prev = ui.ctx().data(|d| d.get_temp::<(String, f64)>(auto_id));
        let cooled_down = prev
            .as_ref()
            .is_none_or(|(last_tok, at)| last_tok != tok || (now - *at) >= 2.0);
        if !loading && has_content && remaining <= 420.0 && cooled_down {
            ui.ctx()
                .data_mut(|d| d.insert_temp(auto_id, (tok.to_owned(), now)));
            acts.push(UiAction::LoadMoreBrowse);
        }
    } else {
        ui.ctx().data_mut(|d| d.remove::<(String, f64)>(auto_id));
    }

    // Anchored card 3-dot/context menu, Google-account menu, and the About dialog.
    super::components::draw_card_action_menu(ui.ctx(), "home", card_ctx, acts);
    channel_account_menu(ui, target, page, account_anchor, acts);
    channel_about_dialog(ui, target, page, acts);
}

pub struct QueuePageProps<'a> {
    pub queue: &'a [QueueEntry],
    pub active: Option<usize>,
    pub repeat_mode: RepeatMode,
    pub autoplay_policy: AutoplayPolicy,
    pub autoplay_queue: bool,
    pub persist_queue: bool,
    pub has_saved_queue: bool,
}

struct QueueDrag {
    index: usize,
    id: String,
}

pub fn queue_page(
    ui: &mut egui::Ui,
    props: &QueuePageProps<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                !props.queue.is_empty(),
                egui::Button::new(tr!(phase6_shuffle)),
            )
            .clicked()
        {
            acts.push(UiAction::ShuffleQueue);
        }
        if ui
            .selectable_label(props.autoplay_queue, tr!(phase6_autoplay_queue))
            .clicked()
        {
            acts.push(UiAction::AutoplayQueue);
        }
        if ui.button(props.repeat_mode.label()).clicked() {
            acts.push(UiAction::CycleRepeatMode);
        }
        egui::ComboBox::from_id_salt("queue-autoplay-policy")
            .selected_text(format!("Autoplay: {}", props.autoplay_policy.label()))
            .show_ui(ui, |ui| {
                for pol in [
                    AutoplayPolicy::Off,
                    AutoplayPolicy::QueueOrPlaylist,
                    AutoplayPolicy::Related,
                    AutoplayPolicy::QueueThenRelated,
                ] {
                    if ui
                        .selectable_label(props.autoplay_policy == pol, pol.label())
                        .clicked()
                    {
                        acts.push(UiAction::SetAutoplayPolicy(pol));
                    }
                }
            });
        let mut persist = props.persist_queue;
        if ui.checkbox(&mut persist, "Persist Queue").changed() {
            acts.push(UiAction::SetPersistQueue(persist));
        }
        if props.queue.is_empty() && props.has_saved_queue && ui.button("Restore Queue").clicked() {
            acts.push(UiAction::PlayQueued(0));
        }
        if !props.queue.is_empty() && ui.button(tr!(phase6_clear)).clicked() {
            acts.push(UiAction::ClearQueue);
        }
        if ui
            .add_enabled(
                props
                    .active
                    .is_some_and(|i| i > 0 || props.repeat_mode == RepeatMode::All),
                egui::Button::new(tr!(library_previous)),
            )
            .clicked()
        {
            acts.push(UiAction::PrevQueue);
        }
        if ui
            .add_enabled(
                !props.queue.is_empty(),
                egui::Button::new(tr!(library_next_2)),
            )
            .clicked()
        {
            acts.push(UiAction::NextQueue);
        }
    });
    if props.queue.is_empty() {
        ui.add_space(6.0);
        ui.label(tr!(phase6_empty_queue));
        return;
    }
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("playback-queue")
        .show_rows(ui, 46.0, props.queue.len(), |ui, range| {
            for index in range {
                let entry = &props.queue[index];
                let active = props.active == Some(index);
                let label = if entry.title.is_empty() {
                    entry.video_id.as_str()
                } else {
                    entry.title.as_str()
                };
                let row = ui
                    .horizontal(|ui| {
                        let (r, handle) =
                            ui.allocate_exact_size(egui::vec2(64.0, 36.0), egui::Sense::drag());
                        if handle.drag_started() {
                            handle.dnd_set_drag_payload(QueueDrag {
                                index,
                                id: entry.video_id.clone(),
                            });
                        }
                        handle
                            .on_hover_cursor(egui::CursorIcon::Grab)
                            .on_hover_text("Drag to reorder");
                        if !entry.thumb_url.is_empty() {
                            thumbs.paint(ui, r, &entry.thumb_url, 4.0);
                        } else {
                            ui.painter()
                                .rect_filled(r, 4.0, ui.visuals().faint_bg_color);
                        }
                        let text_width = (ui.available_width() - 176.0).max(60.0);
                        let title = if active {
                            format!("Current - {label}")
                        } else if entry.unavailable {
                            format!("Unavailable - {label}")
                        } else {
                            label.to_owned()
                        };
                        let info = format!(
                            "{}  {}  {}  {}",
                            label,
                            entry.channel_name,
                            entry.duration,
                            if entry.manual { "Manual" } else { "" }
                        );
                        let button = egui::Button::selectable(active, title).truncate();
                        let response = ui
                            .add_enabled_ui(!entry.unavailable, |ui| {
                                ui.add_sized([text_width, 32.0], button)
                            })
                            .inner;
                        if response.on_hover_text(info).clicked() {
                            acts.push(UiAction::PlayQueued(index));
                        }
                        if ui
                            .add_enabled(index > 0, egui::Button::new(tr!(library_up)).small())
                            .clicked()
                        {
                            acts.push(UiAction::MoveQueued { index, up: true });
                        }
                        if ui
                            .add_enabled(
                                index + 1 < props.queue.len(),
                                egui::Button::new(tr!(library_down)).small(),
                            )
                            .clicked()
                        {
                            acts.push(UiAction::MoveQueued { index, up: false });
                        }
                        if ui.small_button(tr!(library_remove)).clicked() {
                            acts.push(UiAction::RemoveQueued(index));
                        }
                    })
                    .response;
                if row.dnd_hover_payload::<QueueDrag>().is_some() {
                    ui.painter().rect_stroke(
                        row.rect,
                        5,
                        ui.visuals().selection.stroke,
                        egui::StrokeKind::Inside,
                    );
                }
                if let Some(source) = row.dnd_release_payload::<QueueDrag>()
                    && props
                        .queue
                        .get(source.index)
                        .is_some_and(|q| q.video_id == source.id)
                {
                    acts.push(UiAction::ReorderQueue {
                        from: source.index,
                        to: index,
                    });
                }
            }
        });
}

#[cfg(test)]
mod fp45d5_tests {
    use super::*;
    use crate::api::{ChannelAbout, ChannelExternalLink, ChannelTab, PollChoice, VideoCard};
    use eframe::egui::{Color32, Pos2, Rect, Shape, vec2};

    fn screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 900.0))
    }

    fn test_cache() -> (tokio::runtime::Runtime, ThumbCache) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        let cache = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        (rt, cache)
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

    fn sample_channel_page() -> BrowsePage {
        BrowsePage {
            title: "Northbound".to_owned(),
            description:
                "Slow journeys, quiet landscapes, and places worth taking the long way to."
                    .to_owned(),
            channel_id: Some("UC123456789".to_owned()),
            handle: "@northbound".to_owned(),
            verified: true,
            byline: "184K subscribers".to_owned(),
            artwork: Some("https://example.test/avatar.jpg".to_owned()),
            banner: Some("https://example.test/banner.jpg".to_owned()),
            tabs: vec![
                ChannelTab {
                    title: "Home".to_owned(),
                    params: Some("params-home".to_owned()),
                    selected: true,
                },
                ChannelTab {
                    title: "Videos".to_owned(),
                    params: Some("params-videos".to_owned()),
                    selected: false,
                },
                ChannelTab {
                    title: "Community".to_owned(),
                    params: Some("params-community".to_owned()),
                    selected: false,
                },
            ],
            channel_search_params: Some("search-params".to_owned()),
            about: Some(ChannelAbout {
                country: "United Kingdom".to_owned(),
                joined: "Joined 8 September 2021".to_owned(),
                total_views: "12,804,612 views".to_owned(),
                video_count: "128 videos".to_owned(),
                subscriber_count: "184K subscribers".to_owned(),
                phone_verified: "Phone verified".to_owned(),
                display_url: "www.youtube.com/@northbound".to_owned(),
                canonical_url: "https://www.youtube.com/@northbound".to_owned(),
                external_links: vec![ChannelExternalLink {
                    title: "Northbound journal".to_owned(),
                    url: "https://example.test/journal".to_owned(),
                }],
            }),
            videos: vec![],
            ..BrowsePage::default()
        }
    }

    fn sample_video(id: &str) -> VideoCard {
        VideoCard {
            id: id.to_owned(),
            title: "Along the northern coast".to_owned(),
            channel: "Northbound".to_owned(),
            channel_id: "UC123456789".to_owned(),
            channel_avatar: String::new(),
            meta: "126K views · 2 weeks ago".to_owned(),
            duration: "14:00".to_owned(),
            thumbnail_url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
            is_short: false,
            is_live: false,
            is_upcoming: false,
            unavailable: false,
        }
    }

    fn text_pos(out: &egui::FullOutput, needle: &str) -> Option<Pos2> {
        out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.job.text.contains(needle) => Some(t.pos),
            _ => None,
        })
    }

    fn shape_has_fill(shape: &Shape, want: Color32) -> bool {
        match shape {
            Shape::Rect(r) => r.fill == want,
            Shape::Vec(v) => v.iter().any(|s| shape_has_fill(s, want)),
            _ => false,
        }
    }

    fn rect_shapes(out: &egui::FullOutput) -> Vec<Rect> {
        let mut rects = Vec::new();
        for s in &out.shapes {
            collect_rects(&s.shape, &mut rects);
        }
        rects
    }

    fn collect_rects(shape: &Shape, out: &mut Vec<Rect>) {
        match shape {
            Shape::Rect(r) if r.fill != Color32::TRANSPARENT => out.push(r.rect),
            Shape::Vec(v) => {
                for s in v {
                    collect_rects(s, out);
                }
            }
            _ => {}
        }
    }

    fn circles(out: &egui::FullOutput, radius: f32) -> Vec<Pos2> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Circle(c) if (c.radius - radius).abs() < 0.6 => Some(c.center),
                _ => None,
            })
            .collect()
    }

    fn click_events(pos: Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    fn move_and_press(pos: Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn run_remote(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        target: &RemoteTarget,
        page: &BrowsePage,
        card_ctx: &CardViewCtx<'_>,
        query: &mut String,
        thumbs: &mut ThumbCache,
        acts: &mut Vec<UiAction>,
    ) -> egui::FullOutput {
        let mut scroll_y = 0.0;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen()),
                events,
                ..Default::default()
            },
            |ui| {
                remote_page(
                    ui,
                    target,
                    page,
                    false,
                    &[],
                    query,
                    card_ctx,
                    &mut scroll_y,
                    None,
                    thumbs,
                    acts,
                );
            },
        );
        out.textures_delta.clear();
        out
    }

    #[test]
    fn fp45d5_design_tokens_exact() {
        use super::super::design::{
            CHANNEL_ABOUT_RADIUS, CHANNEL_ACTION_H, CHANNEL_AVATAR_SIZE, CHANNEL_BANNER_MAX_H,
            CHANNEL_BANNER_MIN_H, CHANNEL_BANNER_RADIUS, CHANNEL_BANNER_VW,
            CHANNEL_MENU_ENTER_SECS, CHANNEL_SEARCH_EXPAND_SECS, CHANNEL_TAB_UNDERLINE_H,
            COMMUNITY_CARD_RADIUS, SEEKBAR_COLOR, channel_about_bg, shell_popup_bg,
        };
        assert_eq!(CHANNEL_BANNER_MAX_H, 152.0);
        assert_eq!(CHANNEL_BANNER_MIN_H, 86.0);
        assert!((CHANNEL_BANNER_VW - 0.13).abs() < f32::EPSILON);
        assert_eq!(CHANNEL_BANNER_RADIUS, 12.0);
        assert_eq!(CHANNEL_AVATAR_SIZE, 80.0);
        assert_eq!(CHANNEL_ACTION_H, 37.0);
        assert_eq!(CHANNEL_TAB_UNDERLINE_H, 3.0);
        assert_eq!(SEEKBAR_COLOR, Color32::from_rgb(0xFF, 0x00, 0x33));
        assert!((CHANNEL_SEARCH_EXPAND_SECS - 0.18).abs() < f32::EPSILON);
        assert!((CHANNEL_MENU_ENTER_SECS - 0.15).abs() < f32::EPSILON);
        assert_eq!(COMMUNITY_CARD_RADIUS, 12.0);
        assert_eq!(CHANNEL_ABOUT_RADIUS, 13.0);
        assert_eq!(
            shell_popup_bg(),
            Color32::from_rgba_unmultiplied(8, 8, 8, 240)
        );
        assert_eq!(
            channel_about_bg(),
            Color32::from_rgba_unmultiplied(12, 12, 12, 245)
        );
    }

    #[test]
    fn fp45d5_channel_banner_avatar_title_and_signed_out_actions() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let page = sample_channel_page();
        let card_ctx = CardViewCtx::default(); // signed out
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let out = run_remote(
            &ctx,
            Vec::new(),
            &RemoteTarget::Channel("UC123456789".to_owned()),
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );

        // Banner: clamp(86, 13vw, 152) -> 152px at ~1224px content width, full width.
        let banner = rect_shapes(&out)
            .into_iter()
            .find(|r| r.width() > 900.0 && (r.height() - 152.0).abs() < 1.5)
            .expect("compact rounded channel banner missing");
        assert!(
            banner.top() < 10.0,
            "banner must sit at the very top: {banner:?}"
        );

        // 80px circular avatar with initials fallback (no network in tests).
        let avatar = circles(&out, 40.0)
            .into_iter()
            .find(|c| c.y > banner.bottom() && c.y < banner.bottom() + 80.0)
            .expect("80px channel avatar initials fallback missing");

        // Title, verified badge, handle, stats and description preview.
        let title = text_pos(&out, "Northbound").expect("channel title missing");
        assert!(title.y > avatar.y - 60.0 && title.y < avatar.y + 40.0);
        assert!(text_pos(&out, "✓").is_some(), "verified badge missing");
        assert!(text_pos(&out, "@northbound").is_some(), "handle missing");
        assert!(
            text_pos(&out, "184K subscribers").is_some(),
            "subscriber byline missing"
        );
        assert!(
            text_pos(&out, "128 videos").is_some(),
            "video count missing"
        );
        assert!(
            text_pos(&out, "Slow journeys").is_some(),
            "description preview missing"
        );

        // 37px local subscription button, no Google account actions while signed out.
        let sub = find_ak_rect(&out, "Subscribe (Local)").expect("local subscribe button missing");
        assert!(
            (sub.height() - 37.0).abs() < 1.5,
            "subscribe button must be 37px, got {:?}",
            sub.height()
        );
        assert!(
            find_ak_rect(&out, "Google account").is_none(),
            "signed-out channel must not offer account subscriptions"
        );
        assert!(
            find_ak_rect(&out, "Open in Browser").is_some(),
            "open-in-browser action missing"
        );
    }

    #[test]
    fn fp45d5_channel_no_banner_no_avatar_fallbacks() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Light, true);
        let mut page = sample_channel_page();
        page.banner = None;
        page.artwork = None;
        page.verified = false;
        let card_ctx = CardViewCtx::default();
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let out = run_remote(
            &ctx,
            Vec::new(),
            &RemoteTarget::Channel("UC123456789".to_owned()),
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );

        // No banner: no large top rectangle; the avatar starts near the top.
        assert!(
            rect_shapes(&out)
                .into_iter()
                .all(|r| !(r.top() < 10.0 && r.height() >= 86.0 && r.width() > 900.0)),
            "no fabricated banner or reserved empty space allowed"
        );
        let avatar = circles(&out, 40.0)
            .into_iter()
            .find(|c| c.y < 90.0)
            .expect("initials avatar must appear at the top without a banner");
        assert!(avatar.y > 8.0, "avatar must not float in reserved space");
        assert!(
            text_pos(&out, "✓").is_none(),
            "verified badge must be absent"
        );
    }

    #[test]
    fn fp45d5_channel_backend_tabs_only_and_accent_underline() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let page = sample_channel_page();
        let card_ctx = CardViewCtx::default();
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let target = RemoteTarget::Channel("UC123456789".to_owned());
        let out = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );

        // Exactly the three backend tabs; prototype tabs must never appear.
        for present in ["Home", "Videos", "Community"] {
            assert!(text_pos(&out, present).is_some(), "{present} tab missing");
        }
        for absent in ["Shorts", "Playlists"] {
            assert!(text_pos(&out, absent).is_none(), "{absent} tab fabricated");
        }

        // 3px #FF0033 underline under the selected tab.
        let underline = out
            .shapes
            .iter()
            .find_map(|s| find_accent_rect(&s.shape))
            .expect("3px accent underline missing on the selected tab");
        let home = text_pos(&out, "Home").expect("Home tab text missing");
        assert!(
            underline.min.x <= home.x && underline.max.x >= home.x,
            "underline must span the selected tab: {underline:?} vs {home:?}"
        );

        // Clicking an unselected tab runs the existing OpenChannelTab request.
        let tab_rect = find_ak_rect(&out, "Videos").expect("Videos tab hit target missing");
        let click = tab_rect.center();
        run_remote(
            &ctx,
            move_and_press(click),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        run_remote(
            &ctx,
            click_events(click, false),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(
            acts.iter().any(|a| matches!(
                a,
                UiAction::OpenChannelTab(RemoteTarget::Channel(id), Some(p))
                    if id == "UC123456789" && p == "params-videos"
            )),
            "expected OpenChannelTab for the Videos tab, got {acts:?}"
        );
    }

    fn find_accent_rect(shape: &Shape) -> Option<Rect> {
        let accent = |q: &Shape| {
            if let Shape::Rect(r) = q {
                (r.fill == super::super::design::SEEKBAR_COLOR
                    && (r.rect.height() - 3.0).abs() < 0.2)
                    .then_some(r.rect)
            } else {
                None
            }
        };
        match shape {
            Shape::Rect(_) => accent(shape),
            Shape::Vec(v) => v.iter().find_map(find_accent_rect),
            _ => None,
        }
    }

    #[test]
    fn fp45d5_channel_search_expand_and_submit() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let page = sample_channel_page();
        let card_ctx = CardViewCtx::default();
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let target = RemoteTarget::Channel("UC123456789".to_owned());
        let out = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );

        // Collapsed initially: no channel search input text.
        assert!(
            find_ak_rect(&out, "Run channel search").is_none(),
            "search field must be collapsed before expanding"
        );

        // Expand via the toggle (reduced motion = instant 180ms expansion).
        let toggle = find_ak_rect(&out, "Search this channel").expect("search toggle missing");
        let click = toggle.center();
        run_remote(
            &ctx,
            move_and_press(click),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        run_remote(
            &ctx,
            click_events(click, false),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        let out = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(
            find_ak_rect(&out, "Run channel search").is_some(),
            "expanded search field must expose the go button"
        );
        assert!(
            text_pos(&out, "Search channel…").is_some(),
            "expanded search hint missing"
        );

        // Submit through the existing SearchChannel action.
        query = "coast".to_owned();
        let go = find_ak_rect(&out, "Run channel search").expect("go button missing");
        let go_click = go.center();
        run_remote(
            &ctx,
            move_and_press(go_click),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        run_remote(
            &ctx,
            click_events(go_click, false),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(
            acts.iter().any(|a| matches!(
                a,
                UiAction::SearchChannel { channel_id, params, query }
                    if channel_id == "UC123456789"
                        && params.as_deref() == Some("search-params")
                        && query == "coast"
            )),
            "expected SearchChannel for the channel, got {acts:?}"
        );
    }

    #[test]
    fn fp45d5_channel_about_dialog_shows_real_fields_and_closes() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Light, true);
        let page = sample_channel_page();
        let card_ctx = CardViewCtx::default();
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let target = RemoteTarget::Channel("UC123456789".to_owned());

        // Open the About dialog through the "More" link.
        let more = find_ak_rect(
            &run_remote(
                &ctx,
                Vec::new(),
                &target,
                &page,
                &card_ctx,
                &mut query,
                &mut thumbs,
                &mut acts,
            ),
            "More",
        )
        .expect("More link missing");
        let click = more.center();
        run_remote(
            &ctx,
            move_and_press(click),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        run_remote(
            &ctx,
            click_events(click, false),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        let _ = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        let out = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );

        // Dialog shows only returned fields: title, description, links, details.
        assert!(
            text_pos(&out, "About Northbound").is_some(),
            "dialog title missing"
        );
        assert!(
            text_pos(&out, "places worth taking the long way").is_some(),
            "full description missing inside About"
        );
        assert!(
            text_pos(&out, "Northbound journal").is_some(),
            "external link missing"
        );
        assert!(
            text_pos(&out, "Joined 8 September 2021").is_some(),
            "joined field missing"
        );
        assert!(
            text_pos(&out, "United Kingdom").is_some(),
            "country field missing"
        );
        assert!(
            text_pos(&out, "12,804,612 views").is_some(),
            "views field missing"
        );
        assert!(
            text_pos(&out, "128 videos").is_some(),
            "video count field missing"
        );
        assert!(
            text_pos(&out, "More info").is_some(),
            "More info heading missing"
        );
        assert!(
            text_pos(&out, "Phone verified").is_some(),
            "phone verified label missing"
        );
        assert!(
            text_pos(&out, "www.youtube.com/@northbound").is_some(),
            "display URL missing"
        );
        assert!(
            text_pos(&out, "184K subscribers").is_some(),
            "subscriber count missing inside About"
        );
        let dialog_rect = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r) if r.fill == super::super::design::channel_about_bg() => {
                    Some(r.rect)
                }
                Shape::Vec(v) => v.iter().find_map(|inner| match inner {
                    Shape::Rect(r) if r.fill == super::super::design::channel_about_bg() => {
                        Some(r.rect)
                    }
                    _ => None,
                }),
                _ => None,
            })
            .expect("About dialog rect missing");
        let desc_pos = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t)
                    if t.galley
                        .job
                        .text
                        .contains("places worth taking the long way") =>
                {
                    Some(t.pos)
                }
                _ => None,
            })
            .next_back()
            .expect("dialog description missing");
        assert!(
            desc_pos.x >= dialog_rect.left() + 18.0,
            "About body text must have left padding (text x={}, dialog left={})",
            desc_pos.x,
            dialog_rect.left()
        );
        assert!(
            out.shapes
                .iter()
                .any(|s| shape_has_fill(&s.shape, super::super::design::channel_about_bg())),
            "near-black dialog background missing"
        );
        assert!(
            find_ak_rect(&out, "Close About").is_some(),
            "close button missing"
        );

        // Escape closes the dialog.
        let out = run_remote(
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(
            text_pos(&out, "About Northbound").is_none(),
            "About dialog must close on Escape"
        );
    }

    #[test]
    fn fp45d5_signed_in_account_menu_subscribes() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let page = sample_channel_page();
        let card_ctx = CardViewCtx {
            signed_in: true,
            ..CardViewCtx::default()
        };
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let target = RemoteTarget::Channel("UC123456789".to_owned());

        let out = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        let acct = find_ak_rect(&out, "Google account").expect("account split button missing");
        let click = acct.center();
        run_remote(
            &ctx,
            move_and_press(click),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        run_remote(
            &ctx,
            click_events(click, false),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        let out = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        // Near-black anchored menu with the account subscription items.
        assert!(
            out.shapes
                .iter()
                .any(|s| shape_has_fill(&s.shape, super::super::design::shell_popup_bg())),
            "near-black account menu background missing"
        );
        assert!(
            text_pos(&out, "Subscribe (Account)").is_some(),
            "account subscribe item missing"
        );
        let item = find_ak_rect(&out, "Subscribe (Account)").expect("item hit target missing");
        let item_click = item.center();
        run_remote(
            &ctx,
            move_and_press(item_click),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        run_remote(
            &ctx,
            click_events(item_click, false),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(
            acts.iter().any(|a| matches!(
                a,
                UiAction::AccountPerform(AccountActionKind::SubscribeChannel(id))
                    if id == "UC123456789"
            )),
            "expected account SubscribeChannel action, got {acts:?}"
        );
    }

    #[test]
    fn fp45d5_community_post_layout_poll_and_attached_video() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let mut page = sample_channel_page();
        page.posts = vec![CommunityPost {
            id: "post1".to_owned(),
            author: "Northbound".to_owned(),
            author_avatar: String::new(),
            published: "1 week ago".to_owned(),
            text: "Which place should we visit next?".to_owned(),
            likes: "162".to_owned(),
            reply_count: "14 comments".to_owned(),
            image_url: None,
            poll_total_votes: "1,842 votes".to_owned(),
            poll_choices: vec![
                PollChoice {
                    text: "Coastal trails".to_owned(),
                    votes: "46%".to_owned(),
                },
                PollChoice {
                    text: "Quiet country roads".to_owned(),
                    votes: "22%".to_owned(),
                },
            ],
            attached_video: Some(sample_video("vid9")),
        }];
        let card_ctx = CardViewCtx::default();
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let target = RemoteTarget::Channel("UC123456789".to_owned());
        let out = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );

        // Community card: post header, text, likes/replies metadata.
        assert!(
            text_pos(&out, "1 week ago").is_some(),
            "post published missing"
        );
        assert!(
            text_pos(&out, "Which place should we visit next?").is_some(),
            "post text missing"
        );
        assert!(text_pos(&out, "162 likes").is_some(), "post likes missing");
        assert!(
            text_pos(&out, "14 comments").is_some(),
            "post replies missing"
        );

        // Poll: returned options, percentages and total votes; no voting UI.
        assert!(
            text_pos(&out, "Coastal trails").is_some(),
            "poll option missing"
        );
        assert!(text_pos(&out, "46%").is_some(), "poll percentage missing");
        assert!(
            text_pos(&out, "22%").is_some(),
            "second poll percentage missing"
        );
        assert!(
            text_pos(&out, "1,842 votes").is_some(),
            "poll total votes missing"
        );
        // 46% of the 450px poll row => bar width ~207px (tracks returned data).
        let bar = rect_shapes(&out)
            .into_iter()
            .find(|r| (r.height() - 38.0).abs() < 1.0 && (r.width() - 207.0).abs() < 4.0)
            .expect("46% poll bar missing (width must track returned data)");
        assert!(
            bar.width() > 150.0,
            "poll bar width must reflect 46%: {bar:?}"
        );

        // Attached video card opens the video through the existing action.
        assert!(
            text_pos(&out, "Along the northern coast").is_some(),
            "attached video title missing"
        );
        let vid = find_ak_rect(&out, "Along the northern coast")
            .expect("attached video hit target missing");
        let click = vid.center();
        run_remote(
            &ctx,
            move_and_press(click),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        run_remote(
            &ctx,
            click_events(click, false),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::OpenWatch(id) if id == "vid9")),
            "expected OpenWatch for the attached video, got {acts:?}"
        );
    }

    #[test]
    fn fp45d5_channel_scrolls_header_auto_loads_chips_and_short_empty_text() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let mut page = sample_channel_page();
        page.videos = (0..16)
            .map(|i| sample_video(&format!("vid{i:08}")))
            .collect();
        page.continuation = Some("next-tok-1".to_owned());
        page.topic_chips = vec![
            crate::api::ChipOption {
                title: "Latest".to_owned(),
                continuation: Some("tok-lat".to_owned()),
                browse_params: None,
                search_params: None,
                selected: true,
            },
            crate::api::ChipOption {
                title: "Popular".to_owned(),
                continuation: Some("tok-pop".to_owned()),
                browse_params: None,
                search_params: None,
                selected: false,
            },
        ];
        let card_ctx = CardViewCtx::default();
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let target = RemoteTarget::Channel("UC123456789".to_owned());

        // Frame 1 at top: no Load More button, sort chips visible, header at top.
        let top_out = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(
            find_ak_rect(&top_out, "Load More").is_none(),
            "channel page must not render a Load More button"
        );
        assert!(text_pos(&top_out, "Latest").is_some());
        let pop_rect = find_ak_rect(&top_out, "Popular").expect("Popular chip missing");
        let banner_top_y = rect_shapes(&top_out)
            .into_iter()
            .find(|r| r.width() > 900.0 && (r.height() - 152.0).abs() < 1.5)
            .expect("banner missing")
            .top();

        // Clicking Popular emits ApplyChip.
        let pop_click = pop_rect.center();
        run_remote(
            &ctx,
            move_and_press(pop_click),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        run_remote(
            &ctx,
            click_events(pop_click, false),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::ApplyChip(c) if c.title == "Popular")),
            "expected ApplyChip(Popular), got {acts:?}"
        );
        acts.clear();

        // Scrolling down moves the banner/header upward and triggers infinite scroll near bottom.
        let mut scroll_y = 0.0f32;
        let mut run_scrolled = |pending: Option<f32>, acts: &mut Vec<UiAction>| {
            let raw = egui::RawInput {
                screen_rect: Some(screen()),
                time: Some(2.0),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                remote_page(
                    ui,
                    &target,
                    &page,
                    false,
                    &[],
                    &mut query,
                    &card_ctx,
                    &mut scroll_y,
                    pending,
                    &mut thumbs,
                    acts,
                );
            });
            out.textures_delta.clear();
            out
        };
        let scrolled_out = run_scrolled(Some(900.0), &mut acts);
        let _ = run_scrolled(None, &mut acts);
        assert!(
            scroll_y > 100.0,
            "channel outer scroll area should advance, got {scroll_y}"
        );
        let banner_after = rect_shapes(&scrolled_out)
            .into_iter()
            .find(|r| r.width() > 900.0 && (r.height() - 152.0).abs() < 1.5);
        assert!(
            banner_after.is_none_or(|r| r.top() < banner_top_y - 50.0),
            "banner must scroll away with videos (before={banner_top_y}, after={banner_after:?})"
        );
        assert!(
            acts.iter().any(|a| matches!(a, UiAction::LoadMoreBrowse)),
            "expected automatic LoadMoreBrowse near bottom, got {acts:?}"
        );

        // Clean empty-state messages per tab.
        let empty_ctx = egui::Context::default();
        empty_ctx.enable_accesskit();
        super::super::design::install(&empty_ctx, crate::storage::global::Scheme::Dark, true);
        let mut empty_shorts = sample_channel_page();
        empty_shorts.videos.clear();
        empty_shorts.posts.clear();
        empty_shorts.tabs = vec![ChannelTab {
            title: "Shorts".to_owned(),
            params: None,
            selected: true,
        }];
        let out_shorts = run_remote(
            &empty_ctx,
            Vec::new(),
            &target,
            &empty_shorts,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(text_pos(&out_shorts, "No shorts").is_some());
        assert!(text_pos(&out_shorts, "YouTube returned").is_none());

        empty_shorts.tabs[0].title = "Posts".to_owned();
        let out_posts = run_remote(
            &empty_ctx,
            Vec::new(),
            &target,
            &empty_shorts,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(text_pos(&out_posts, "No posts").is_some());
        assert!(text_pos(&out_posts, "YouTube returned").is_none());
    }

    #[test]
    fn fp45d5_channel_cards_omit_avatar_open_dots_menu_and_show_tab_skeleton() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let mut page = sample_channel_page();
        let mut card = sample_video("vid00000001");
        card.channel = "14K views".to_owned(); // mimics channel Videos tab missing channel name
        page.videos = vec![card];
        let card_ctx = CardViewCtx::default();
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let target = RemoteTarget::Channel("UC123456789".to_owned());

        let out = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        // No bogus `1` initial avatar circle on channel video cards.
        assert!(
            text_pos(&out, "1").is_none_or(|p| p.y < 280.0),
            "unexpected numeric avatar badge on channel video card"
        );
        assert!(
            circles(&out, 16.5).is_empty(),
            "channel video cards must not render 33px avatar circles"
        );

        // Clicking the card's 3-dot button opens the near-black card action menu.
        let dots = find_ak_rect(&out, "More actions").expect("card 3-dot button missing");
        let click = dots.center();
        run_remote(
            &ctx,
            move_and_press(click),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        run_remote(
            &ctx,
            click_events(click, false),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        let menu_out = run_remote(
            &ctx,
            Vec::new(),
            &target,
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(
            menu_out
                .shapes
                .iter()
                .any(|s| shape_has_fill(&s.shape, super::super::design::menu_bg())),
            "clicking 3-dot button on channel card must open the card action menu"
        );
        assert!(
            text_pos(&menu_out, "Play Next").is_some(),
            "card action menu missing Play Next"
        );

        // Loading tab state keeps the channel header visible and shows skeleton cards below.
        let loading_ctx = egui::Context::default();
        loading_ctx.enable_accesskit();
        super::super::design::install(&loading_ctx, crate::storage::global::Scheme::Dark, true);
        let mut loading_page = sample_channel_page();
        loading_page.videos.clear();
        let mut load_out = loading_ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen()),
                ..Default::default()
            },
            |ui| {
                remote_page(
                    ui,
                    &target,
                    &loading_page,
                    true,
                    &[],
                    &mut query,
                    &card_ctx,
                    &mut 0.0,
                    None,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        load_out.textures_delta.clear();
        assert!(
            text_pos(&load_out, "Northbound").is_some(),
            "channel header must remain visible while tab loads"
        );
        assert!(
            text_pos(&load_out, "No items").is_none(),
            "empty text must stay hidden during tab loading"
        );
        assert!(
            rect_shapes(&load_out).len() >= 10,
            "expected shimmering skeleton card rects while tab loads"
        );

        // Initial channel load (title empty) renders full banner/avatar/tab/grid skeleton.
        let init_ctx = egui::Context::default();
        super::super::design::install(&init_ctx, crate::storage::global::Scheme::Dark, true);
        let blank_page = BrowsePage::default();
        let mut init_out = init_ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen()),
                ..Default::default()
            },
            |ui| {
                remote_page(
                    ui,
                    &target,
                    &blank_page,
                    true,
                    &[],
                    &mut query,
                    &card_ctx,
                    &mut 0.0,
                    None,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        init_out.textures_delta.clear();
        assert!(
            !circles(&init_out, 40.0).is_empty(),
            "expected 80px shimmering avatar circle on initial channel load"
        );
        assert!(
            rect_shapes(&init_out)
                .into_iter()
                .any(|r| r.width() > 900.0 && (r.height() - 152.0).abs() < 1.5),
            "expected shimmering banner skeleton on initial channel load"
        );
    }

    #[test]
    fn fp45d6b_online_playlist_summary_width_and_actions_match_spec() {
        assert!((remote_playlist_summary_width(1240.0) - 300.0).abs() < 0.01);
        assert!((remote_playlist_summary_width(920.0) - 248.4).abs() < 0.01);
        assert!((remote_playlist_summary_width(600.0) - 238.0).abs() < 0.01);
        assert_eq!(remote_playlist_video_count_label(0, false), "");
        assert_eq!(remote_playlist_video_count_label(1, false), "1 video");
        assert_eq!(remote_playlist_video_count_label(5, true), "5+ videos");
        assert_eq!(
            super::super::design::shell_popup_bg(),
            Color32::from_rgba_unmultiplied(8, 8, 8, 240)
        );
        assert!((super::super::design::SHELL_POPUP_ANIM_SECS - 0.15).abs() < 0.001);

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let page = BrowsePage {
            title: "Coastal Walks".to_owned(),
            byline: "Northbound".to_owned(),
            privacy: "Public".to_owned(),
            description: "Quiet landscapes and coastal paths.".to_owned(),
            videos: vec![sample_video("pl1"), sample_video("pl2")],
            continuation: Some("tok-next".to_owned()),
            ..BrowsePage::default()
        };
        let card_ctx = CardViewCtx::default();
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let mut out = run_remote(
            &ctx,
            Vec::new(),
            &RemoteTarget::Playlist("PL123456".to_owned()),
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );

        assert!(find_ak_rect(&out, "Play all").is_some(), "Play all missing");
        assert!(
            find_ak_rect(&out, "Add to queue").is_some(),
            "Add to queue missing"
        );
        assert!(find_ak_rect(&out, "Shuffle").is_some(), "Shuffle missing");
        assert!(
            find_ak_rect(&out, "Save locally").is_some(),
            "Save locally missing"
        );
        assert!(
            find_ak_rect(&out, "Open in browser").is_some(),
            "Open in browser missing"
        );
        assert!(
            find_ak_rect(&out, "Load More").is_some(),
            "manual Load More pagination must remain until D.6B"
        );
        assert!(
            text_pos(&out, "Northbound · Public").is_some(),
            "owner and privacy line missing"
        );
        assert!(
            text_pos(&out, "2+ videos").is_some(),
            "honest count with continuation marker missing"
        );
        assert!(
            out.shapes.iter().any(|s| matches!(
                &s.shape,
                Shape::Rect(r)
                    if (r.rect.width() - 112.0).abs() < 0.5 && (r.rect.height() - 63.0).abs() < 0.5
            )),
            "expected 112x63 video row thumbnail"
        );
        assert!(
            out.shapes
                .iter()
                .all(|s| find_accent_rect(&s.shape).is_none()),
            "channel tab underline must not appear on playlists"
        );
        out.textures_delta.clear();
    }

    #[test]
    fn fp45d6b_online_playlist_omits_missing_metadata_and_handles_unavailable_and_menu() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::super::design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let mut unavailable = sample_video("bad1");
        unavailable.title = String::new();
        unavailable.channel = String::new();
        unavailable.duration = String::new();
        unavailable.meta = String::new();
        unavailable.unavailable = true;

        let page = BrowsePage {
            title: "Minimal Playlist".to_owned(),
            videos: vec![unavailable],
            ..BrowsePage::default()
        };
        let card_ctx = CardViewCtx::default();
        let mut query = String::new();
        let mut acts = Vec::new();
        let (_rt, mut thumbs) = test_cache();
        let menu_id = remote_playlist_menu_id("PL_MIN");
        ctx.data_mut(|d| {
            d.insert_temp(
                menu_id,
                RemotePlaylistMenuState {
                    anchor: Rect::from_min_size(Pos2::new(260.0, 320.0), vec2(36.0, 36.0)),
                    opened_at: 0.0,
                    kind: RemotePlaylistMenuKind::Summary,
                },
            );
        });
        // Hidden first-frame Area sizing pass before asserting popup fill.
        let mut warm = run_remote(
            &ctx,
            Vec::new(),
            &RemoteTarget::Playlist("PL_MIN".to_owned()),
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        warm.textures_delta.clear();
        let mut out = run_remote(
            &ctx,
            Vec::new(),
            &RemoteTarget::Playlist("PL_MIN".to_owned()),
            &page,
            &card_ctx,
            &mut query,
            &mut thumbs,
            &mut acts,
        );
        assert!(
            text_pos(&out, "Unavailable").is_some(),
            "unavailable row status missing"
        );
        assert!(
            text_pos(&out, " · ").is_none(),
            "missing owner/privacy must not leave orphan separator"
        );
        assert!(
            out.shapes
                .iter()
                .any(|s| shape_has_fill(&s.shape, super::super::design::shell_popup_bg())),
            "expected RGBA(8,8,8,240) playlist menu background"
        );
        out.textures_delta.clear();
    }
}
