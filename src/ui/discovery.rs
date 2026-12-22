use eframe::egui::{self, RichText};

use crate::api::{
    AccountActionKind, BrowsePage, CaptionCue, ChipOption, PlaylistAction, RemoteTarget,
    SearchFilter, SearchGroup,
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
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!loading, egui::Button::new(tr!(phase6_refresh)))
            .clicked()
        {
            acts.push(UiAction::RefreshBrowse);
        }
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
