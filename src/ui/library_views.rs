use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;

use eframe::egui::{self, RichText, ScrollArea, Ui};

use crate::api::{VideoCard, is_channel_id};
use crate::mpv::AudioDeviceEntry;
use crate::platform::events::PlatformCapabilities;
use crate::storage::models::CollectionMove;
use crate::storage::{
    AutoplayPolicy, BackupSummary, COLLECTION_PAGE_SIZE, CloseBehavior, CollectionItem,
    CollectionKind, CollectionSummary, GlobalConfig, HistoryEntry, LocalSubscription,
    ProfileSummary, SearchHistoryItem, StorageStats, SubFeedItem, SubscriptionSort,
};
use crate::thumbs::ThumbCache;

use super::components::{CardViewCtx, video_context_menu};
use super::helpers::{LibraryFormState, LibrarySection, UiAction, fmt_time};

pub struct LibraryPageProps<'a> {
    pub section: LibrarySection,
    pub active_profile_id: i64,
    pub profiles: &'a [ProfileSummary],
    pub private_mode: bool,
    pub record_watch_history: bool,
    pub record_search_history: bool,
    pub auto_resume: bool,
    pub ready: bool,
    pub storage_failed: bool,
    pub history_retention_days: Option<u32>,
    pub search_history_limit: usize,
    pub background_playback: bool,
    pub ryd_enabled: bool,
    pub dearrow_enabled: bool,
    pub persist_queue: bool,
    pub autoplay_policy: AutoplayPolicy,
    pub hide_shorts: bool,
    pub hide_watched: bool,
    pub hide_upcoming: bool,
    pub blocked_channels: &'a [String],
    pub blocked_keywords: &'a [String],
    pub watched_ids: &'a HashSet<String>,
    pub global_cfg: &'a GlobalConfig,
    pub history_items: &'a [HistoryEntry],
    pub history_has_next: bool,
    pub search_history: &'a [SearchHistoryItem],
    pub subscriptions: &'a [LocalSubscription],
    pub sub_feed: &'a [SubFeedItem],
    pub sub_refreshing: bool,
    pub collections: &'a [CollectionSummary],
    pub active_collection_id: Option<i64>,
    pub collection_items: &'a [CollectionItem],
    pub collection_has_next: bool,
    pub stats: &'a StorageStats,
    pub thumb_hit_stats: (u64, u64, u64, u64),
    pub backups: &'a [BackupSummary],
    pub exports_dir: Option<&'a PathBuf>,
    pub storage_notice: Option<&'a str>,
    pub desktop_caps: PlatformCapabilities,
    pub shortcuts: &'a [(String, String, String)],
    pub shortcut_conflicts: &'a [(String, String, String)],
    pub rebinding_action_id: Option<&'a str>,
    pub audio_devices: &'a [AudioDeviceEntry],
    pub selected_audio_device: &'a str,
    pub always_on_top: bool,
    pub audio_only: bool,
    pub startup_os_enabled: bool,
    pub protocol_os_registered: bool,
    pub safe_mode: bool,
    pub portable_status: &'a crate::platform::PortableStatus,
    pub update_status: Option<&'a str>,
    pub checking_updates: bool,
}

pub fn library_page(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    card_ctx: &CardViewCtx<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    if !props.ready {
        ui.label(if props.storage_failed {
            tr!(library_local_storage_is_unavailable)
        } else {
            tr!(library_loading_local_library)
        });
        return;
    }
    if props.section != LibrarySection::Playlists {
        ui.horizontal_wrapped(|ui| {
            ui.heading(props.section.label());
            if props.private_mode {
                ui.label(
                    RichText::new(tr!(library_private_session_active))
                        .size(12.0)
                        .color(ui.visuals().warn_fg_color),
                );
            }
        });
        if let Some(msg) = props.storage_notice {
            ui.label(
                RichText::new(msg)
                    .size(12.0)
                    .color(ui.visuals().hyperlink_color),
            );
        }
        ui.separator();
    }

    match props.section {
        LibrarySection::History => draw_history_section(ui, props, form, thumbs, acts),
        LibrarySection::Subscriptions => {
            draw_subscriptions_section(ui, props, form, card_ctx, thumbs, acts)
        }
        LibrarySection::Playlists => draw_playlists_section(ui, props, form, thumbs, acts),
        LibrarySection::WatchLater | LibrarySection::Favorites => {
            draw_collections_section(ui, props, form, acts);
        }
        LibrarySection::Storage => draw_storage_section(ui, props, form, acts),
        LibrarySection::Desktop => draw_desktop_section(ui, props, &mut form.settings_search, acts),
    }
}

fn confirmed(ui: &mut Ui, label: &str) -> bool {
    ui.menu_button(label, |ui| {
        ui.label("This cannot be undone.");
        if ui
            .button(egui::RichText::new(label).color(ui.visuals().error_fg_color))
            .clicked()
        {
            ui.close();
            return true;
        }
        if ui.button(tr!(library_cancel)).clicked() {
            ui.close();
        }
        false
    })
    .inner
    .unwrap_or(false)
}

fn draw_history_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    ui.label(
        RichText::new(tr!(
            library_local_watch_history_stored_on_this_device_separate_from
        ))
        .size(12.0)
        .color(ui.visuals().weak_text_color()),
    );
    ui.horizontal_wrapped(|ui| {
        let edit = ui.add(
            egui::TextEdit::singleline(&mut form.history_query)
                .desired_width(220.0)
                .hint_text(tr!(library_search_local_history)),
        );
        if ui.button(tr!(library_filter)).clicked() || edit.changed() {
            form.history_offset = 0;
            acts.push(UiAction::QueryHistory {
                query: form.history_query.clone(),
                offset: 0,
            });
        }
        if ui
            .add_enabled(
                form.history_offset > 0,
                egui::Button::new(tr!(library_prev)),
            )
            .clicked()
        {
            form.history_offset = form.history_offset.saturating_sub(form.history_limit);
            acts.push(UiAction::QueryHistory {
                query: form.history_query.clone(),
                offset: form.history_offset,
            });
        }
        if ui
            .add_enabled(props.history_has_next, egui::Button::new(tr!(library_next)))
            .clicked()
        {
            form.history_offset += form.history_limit;
            acts.push(UiAction::QueryHistory {
                query: form.history_query.clone(),
                offset: form.history_offset,
            });
        }
        ui.separator();
        ui.add(
            egui::DragValue::new(&mut form.clear_days_input)
                .range(1..=3650)
                .suffix(tr!(library_d)),
        );
        if confirmed(ui, tr!(library_delete_recent_history)) {
            acts.push(UiAction::DeleteHistoryRangeDays(form.clear_days_input));
        }
        if confirmed(ui, tr!(library_clear_all_history)) {
            acts.push(UiAction::ClearAllHistory);
        }
    });
    ui.add_space(6.0);

    let total_h = ui.available_height();
    let list_h = if props.search_history.is_empty() {
        total_h
    } else {
        (total_h * 0.72).max(180.0)
    };
    ScrollArea::vertical()
        .id_salt("lib-history-scroll")
        .max_height(list_h)
        .show_rows(ui, 56.0, props.history_items.len(), |ui, range| {
            for entry in &props.history_items[range] {
                ui.horizontal(|ui| {
                    let (t_rect, _) =
                        ui.allocate_exact_size(egui::vec2(88.0, 49.0), egui::Sense::hover());
                    thumbs.paint(ui, t_rect, &entry.thumb_url, 4.0);
                    ui.vertical(|ui| {
                        if ui.link(RichText::new(&entry.title).strong()).clicked() {
                            acts.push(UiAction::OpenWatch(entry.video_id.clone()));
                        }
                        let pct = (entry.progress * 100.0).round() as u32;
                        let pos_txt = if entry.completed {
                            tr!(library_watched).to_owned()
                        } else if entry.position_secs >= 1.0 {
                            format!(
                                "{} / {} ({pct}%)",
                                fmt_time(entry.position_secs),
                                fmt_time(entry.duration_secs)
                            )
                        } else {
                            fmt_time(entry.duration_secs)
                        };
                        ui.label(
                            RichText::new(format!(
                                "{}  •  {pos_txt}  •  {}x watched",
                                entry.channel_name, entry.watch_count
                            ))
                            .size(11.5)
                            .color(ui.visuals().weak_text_color()),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tr!(library_delete)).clicked() {
                            acts.push(UiAction::DeleteHistoryEntry(entry.video_id.clone()));
                        }
                    });
                });
                ui.separator();
            }
        });

    if !props.search_history.is_empty() {
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!(library_local_search_history)).strong());
            if confirmed(ui, tr!(library_clear_searches)) {
                acts.push(UiAction::ClearSearchHistory);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for s in props.search_history.iter().take(25) {
                if ui.button(&s.query).clicked() {
                    acts.push(UiAction::SubmitSearch(s.query.clone()));
                }
                if ui
                    .small_button(tr!(library_x))
                    .on_hover_text(tr!(library_remove_search_entry))
                    .clicked()
                {
                    acts.push(UiAction::DeleteSearchEntry(s.query.clone()));
                }
            }
        });
    }
}

fn draw_subscriptions_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    card_ctx: &CardViewCtx<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    ui.label(
        RichText::new(tr!(
            library_local_subscriptions_stored_locally_on_this_device_does_n
        ))
        .size(12.0)
        .color(ui.visuals().weak_text_color()),
    );
    ui.horizontal_wrapped(|ui| {
        let edit = ui.add(
            egui::TextEdit::singleline(&mut form.sub_filter)
                .desired_width(180.0)
                .hint_text(tr!(library_filter_channels)),
        );
        if edit.changed() {
            acts.push(UiAction::QuerySubscriptions {
                query: form.sub_filter.clone(),
                sort: form.sub_sort,
            });
        }
        if ui
            .selectable_label(
                form.sub_sort == SubscriptionSort::Recent,
                tr!(library_recent),
            )
            .clicked()
        {
            form.sub_sort = SubscriptionSort::Recent;
            acts.push(UiAction::QuerySubscriptions {
                query: form.sub_filter.clone(),
                sort: form.sub_sort,
            });
        }
        if ui
            .selectable_label(form.sub_sort == SubscriptionSort::Name, tr!(library_a_z))
            .clicked()
        {
            form.sub_sort = SubscriptionSort::Name;
            acts.push(UiAction::QuerySubscriptions {
                query: form.sub_filter.clone(),
                sort: form.sub_sort,
            });
        }
        let mut groups = BTreeSet::new();
        for s in props.subscriptions {
            if !s.group_name.trim().is_empty() {
                groups.insert(s.group_name.as_str());
            }
        }
        egui::ComboBox::from_id_salt("sub-group-filter")
            .selected_text(if form.sub_group_filter.is_empty() {
                tr!(library_all_groups)
            } else {
                &form.sub_group_filter
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut form.sub_group_filter,
                    String::new(),
                    tr!(library_all_groups),
                );
                for g in groups {
                    ui.selectable_value(&mut form.sub_group_filter, g.to_owned(), g);
                }
            });
        if ui
            .add_enabled(
                !props.private_mode && !props.sub_refreshing,
                egui::Button::new(tr!(library_refresh_feeds)),
            )
            .clicked()
        {
            acts.push(UiAction::RefreshSubscriptions);
        }
        if ui.button(tr!(library_export_csv)).clicked() {
            acts.push(UiAction::ExportSubscriptionsCsv);
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut form.manual_sub_id)
                .desired_width(170.0)
                .hint_text(tr!(library_channel_id_uc)),
        );
        ui.add(
            egui::TextEdit::singleline(&mut form.manual_sub_name)
                .desired_width(140.0)
                .hint_text(tr!(library_channel_name)),
        );
        ui.add(
            egui::TextEdit::singleline(&mut form.sub_group_input)
                .desired_width(100.0)
                .hint_text(tr!(library_group_optional)),
        );
        if ui.button(tr!(library_subscribe_locally)).clicked()
            && !form.manual_sub_id.trim().is_empty()
            && !form.manual_sub_name.trim().is_empty()
        {
            acts.push(UiAction::AddManualSubscription {
                channel_id: form.manual_sub_id.trim().to_owned(),
                channel_name: form.manual_sub_name.trim().to_owned(),
                group_name: form.sub_group_input.trim().to_owned(),
            });
            form.manual_sub_id.clear();
            form.manual_sub_name.clear();
        }
    });
    ui.separator();

    let filtered_subs: Vec<&LocalSubscription> = props
        .subscriptions
        .iter()
        .filter(|s| form.sub_group_filter.is_empty() || s.group_name == form.sub_group_filter)
        .collect();

    ui.columns(2, |cols| {
        cols[0].horizontal(|ui| {
            ui.label(RichText::new(format!(tr!(library_channels), filtered_subs.len())).strong());
            if form.sub_channel_filter.is_some() && ui.small_button("Show All").clicked() {
                acts.push(UiAction::FilterSubChannel(None));
            }
        });
        ScrollArea::vertical()
            .id_salt("lib-subs-channels")
            .show_rows(&mut cols[0], 34.0, filtered_subs.len(), |ui, range| {
                for s in &filtered_subs[range] {
                    ui.horizontal(|ui| {
                        let ch_sel =
                            form.sub_channel_filter.as_deref() == Some(s.channel_id.as_str());
                        if ui
                            .selectable_label(ch_sel, RichText::new(&s.channel_name).strong())
                            .on_hover_text("Filter uploads to this channel")
                            .clicked()
                        {
                            acts.push(UiAction::FilterSubChannel(if ch_sel {
                                None
                            } else {
                                Some(s.channel_id.clone())
                            }));
                        }
                        if !s.group_name.is_empty() {
                            ui.label(
                                RichText::new(format!(tr!(library_text), s.group_name))
                                    .size(11.0)
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                        if is_channel_id(&s.channel_id) && ui.small_button("Open").clicked() {
                            acts.push(UiAction::OpenRemote(crate::api::RemoteTarget::Channel(
                                s.channel_id.clone(),
                            )));
                        }
                        if ui.small_button(tr!(library_unsubscribe)).clicked() {
                            acts.push(UiAction::UnsubscribeChannel(s.channel_id.clone()));
                        }
                    });
                }
            });

        let feed_items: Vec<&SubFeedItem> = props
            .sub_feed
            .iter()
            .filter(|item| {
                if let Some(cid) = &form.sub_channel_filter
                    && &item.channel_id != cid
                {
                    return false;
                }
                if form.sub_unwatched_only && props.watched_ids.contains(&item.video_id) {
                    return false;
                }
                if form.sub_hide_shorts
                    && (item.duration.eq_ignore_ascii_case("SHORTS")
                        || item.title.to_ascii_lowercase().contains("#shorts"))
                {
                    return false;
                }
                true
            })
            .collect();
        cols[1].horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(tr!(library_cached_uploads), feed_items.len())).strong(),
            );
            if ui
                .selectable_label(form.sub_unwatched_only, "Unwatched only")
                .clicked()
            {
                acts.push(UiAction::ToggleSubUnwatchedOnly);
            }
            if ui
                .selectable_label(form.sub_hide_shorts, "Hide Shorts")
                .clicked()
            {
                acts.push(UiAction::ToggleSubHideShorts);
            }
        });
        ScrollArea::vertical().id_salt("lib-subs-feed").show_rows(
            &mut cols[1],
            56.0,
            feed_items.len(),
            |ui, range| {
                for item in &feed_items[range] {
                    let watched = props.watched_ids.contains(&item.video_id);
                    ui.horizontal(|ui| {
                        let (r, _) =
                            ui.allocate_exact_size(egui::vec2(84.0, 47.0), egui::Sense::hover());
                        thumbs.paint(ui, r, &item.thumb_url, 4.0);
                        ui.vertical(|ui| {
                            let link = ui.link(RichText::new(&item.title).strong());
                            if link.clicked() {
                                acts.push(UiAction::OpenWatch(item.video_id.clone()));
                            }
                            let card = VideoCard {
                                id: item.video_id.clone(),
                                title: item.title.clone(),
                                channel: item.channel_name.clone(),
                                channel_id: item.channel_id.clone(),
                                meta: item.meta.clone(),
                                duration: item.duration.clone(),
                                thumbnail_url: item.thumb_url.clone(),
                                ..Default::default()
                            };
                            video_context_menu(&link, &card, card_ctx, acts);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        tr!(library_text_2),
                                        item.channel_name, item.duration
                                    ))
                                    .size(11.5)
                                    .color(ui.visuals().weak_text_color()),
                                );
                                if watched {
                                    ui.label(
                                        RichText::new("[Watched]")
                                            .size(11.0)
                                            .color(ui.visuals().hyperlink_color),
                                    );
                                }
                            });
                        });
                    });
                    ui.separator();
                }
            },
        );
    });
}

struct CollectionDrag {
    collection_id: i64,
    video_id: String,
}

fn draw_collections_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    acts: &mut Vec<UiAction>,
) {
    ui.label(
        RichText::new(tr!(
            library_local_collections_playlists_local_favorites_watch_later
        ))
        .size(12.0)
        .color(ui.visuals().weak_text_color()),
    );
    if props.section == LibrarySection::Playlists {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut form.new_playlist_name)
                    .desired_width(180.0)
                    .hint_text(tr!(library_new_playlist_name)),
            );
            if ui.button(tr!(library_create_playlist)).clicked()
                && !form.new_playlist_name.trim().is_empty()
            {
                acts.push(UiAction::CreatePlaylist(
                    form.new_playlist_name.trim().to_owned(),
                ));
                form.new_playlist_name.clear();
            }
        });
    }
    ui.separator();

    ui.horizontal_wrapped(|ui| {
        for c in props
            .collections
            .iter()
            .filter(|c| Some(c.kind) == props.section.collection_kind())
        {
            let selected = props.active_collection_id == Some(c.id);
            let tag = match c.kind {
                CollectionKind::WatchLater => format!(tr!(library_watch_later), c.item_count),
                CollectionKind::Favorites => format!(tr!(library_favorites), c.item_count),
                CollectionKind::Playlist => format!(tr!(library_text_3), c.name, c.item_count),
            };
            if ui.selectable_label(selected, tag).clicked() {
                acts.push(UiAction::SelectCollection(c.id));
            }
        }
    });
    ui.separator();

    let Some(active_id) = props.active_collection_id else {
        ui.label(tr!(library_select_or_create_a_playlist));
        return;
    };
    let active_summary = props.collections.iter().find(|c| c.id == active_id);

    ui.horizontal_wrapped(|ui| {
        let search = ui.add(
            egui::TextEdit::singleline(&mut form.collection_search)
                .desired_width(180.0)
                .hint_text(tr!(library_search_items_in_collection)),
        );
        if search.changed() {
            acts.push(UiAction::QueryCollectionItems {
                collection_id: active_id,
                query: form.collection_search.clone(),
                offset: 0,
            });
        }
        for (label, enabled, offset) in [
            (
                tr!(library_previous),
                form.collection_offset > 0,
                form.collection_offset.saturating_sub(COLLECTION_PAGE_SIZE),
            ),
            (
                tr!(library_next_2),
                props.collection_has_next,
                form.collection_offset + COLLECTION_PAGE_SIZE,
            ),
        ] {
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                acts.push(UiAction::QueryCollectionItems {
                    collection_id: active_id,
                    query: form.collection_search.clone(),
                    offset,
                });
            }
        }
        if ui
            .add_enabled(
                active_summary.is_some_and(|c| c.item_count > 0),
                egui::Button::new(tr!(library_play_playlist)),
            )
            .clicked()
        {
            acts.push(UiAction::PlayCollection {
                collection_id: active_id,
                start_video_id: None,
            });
        }
        if ui
            .add_enabled(
                active_summary.is_some_and(|c| c.item_count > 0),
                egui::Button::new(tr!(library_add_to_queue)),
            )
            .clicked()
        {
            acts.push(UiAction::QueueCollection(active_id));
        }
        if ui.button(tr!(library_export_csv)).clicked() {
            acts.push(UiAction::ExportPlaylistCsv(active_id));
        }
        if active_summary.is_some_and(|c| c.kind == CollectionKind::Playlist) {
            ui.add(
                egui::TextEdit::singleline(&mut form.rename_playlist_name)
                    .desired_width(140.0)
                    .hint_text(tr!(library_rename_playlist)),
            );
            if ui.button(tr!(library_rename)).clicked()
                && !form.rename_playlist_name.trim().is_empty()
            {
                acts.push(UiAction::RenamePlaylist {
                    id: active_id,
                    name: form.rename_playlist_name.trim().to_owned(),
                });
                form.rename_playlist_name.clear();
            }
            if confirmed(ui, tr!(library_delete_playlist)) {
                acts.push(UiAction::DeletePlaylist(active_id));
            }
        }
    });
    ui.add_space(4.0);

    let len = props.collection_items.len();
    let targets: Vec<(i64, &str)> = props
        .collections
        .iter()
        .filter(|c| c.id != active_id)
        .map(|c| (c.id, c.name.as_str()))
        .collect();
    ScrollArea::vertical()
        .id_salt((
            "lib-collection-items",
            active_id,
            form.collection_offset,
            &form.collection_search,
        ))
        .show_rows(ui, 38.0, len, |ui, range| {
            for item in &props.collection_items[range] {
                let row = ui
                    .horizontal(|ui| {
                        let handle = ui.add(
                            egui::Label::new(
                                RichText::new(format!(tr!(library_text_4), item.position + 1))
                                    .color(ui.visuals().weak_text_color()),
                            )
                            .sense(egui::Sense::drag()),
                        );
                        if handle.drag_started() {
                            handle.dnd_set_drag_payload(CollectionDrag {
                                collection_id: active_id,
                                video_id: item.video_id.clone(),
                            });
                        }
                        handle
                            .on_hover_cursor(egui::CursorIcon::Grab)
                            .on_hover_text("Drag to reorder");
                        let label = if item.title.is_empty() {
                            &item.video_id
                        } else {
                            &item.title
                        };
                        let width = (ui.available_width() - 272.0).max(60.0);
                        let title = ui.add_sized(
                            [width, 30.0],
                            egui::Button::new(RichText::new(label).strong())
                                .frame(false)
                                .truncate(),
                        );
                        if title
                            .on_hover_text(format!(
                                "{label}\n{}  {}",
                                item.channel_name, item.duration
                            ))
                            .clicked()
                        {
                            acts.push(UiAction::PlayCollection {
                                collection_id: active_id,
                                start_video_id: Some(item.video_id.clone()),
                            });
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(tr!(library_remove)).clicked() {
                                acts.push(UiAction::RemoveCollectionItem {
                                    collection_id: active_id,
                                    video_id: item.video_id.clone(),
                                });
                            }
                            if ui
                                .add_enabled(
                                    active_summary
                                        .is_some_and(|c| item.position + 1 < c.item_count as i64),
                                    egui::Button::new(tr!(library_down)).small(),
                                )
                                .clicked()
                            {
                                acts.push(UiAction::MoveCollectionItem {
                                    collection_id: active_id,
                                    video_id: item.video_id.clone(),
                                    destination: CollectionMove::Down,
                                });
                            }
                            if ui
                                .add_enabled(
                                    item.position > 0,
                                    egui::Button::new(tr!(library_up)).small(),
                                )
                                .clicked()
                            {
                                acts.push(UiAction::MoveCollectionItem {
                                    collection_id: active_id,
                                    video_id: item.video_id.clone(),
                                    destination: CollectionMove::Up,
                                });
                            }
                            if !targets.is_empty() {
                                ui.menu_button(tr!(library_copy_move), |ui| {
                                    for (tid, tname) in &targets {
                                        if ui.button(format!("Copy -> {tname}")).clicked() {
                                            acts.push(UiAction::TransferCollectionItem {
                                                from_collection_id: active_id,
                                                to_collection_id: *tid,
                                                video_id: item.video_id.clone(),
                                                move_item: false,
                                            });
                                            ui.close();
                                        }
                                        if ui.button(format!("Move -> {tname}")).clicked() {
                                            acts.push(UiAction::TransferCollectionItem {
                                                from_collection_id: active_id,
                                                to_collection_id: *tid,
                                                video_id: item.video_id.clone(),
                                                move_item: true,
                                            });
                                            ui.close();
                                        }
                                    }
                                });
                            }
                        });
                    })
                    .response;
                if row
                    .dnd_hover_payload::<CollectionDrag>()
                    .is_some_and(|src| {
                        src.collection_id == active_id && src.video_id != item.video_id
                    })
                {
                    ui.painter().rect_stroke(
                        row.rect,
                        5,
                        ui.visuals().selection.stroke,
                        egui::StrokeKind::Inside,
                    );
                }
                if let Some(src) = row.dnd_release_payload::<CollectionDrag>()
                    && src.collection_id == active_id
                    && src.video_id != item.video_id
                {
                    acts.push(UiAction::MoveCollectionItem {
                        collection_id: active_id,
                        video_id: src.video_id.clone(),
                        destination: CollectionMove::Onto(item.video_id.clone()),
                    });
                }
                ui.separator();
            }
        });
}

// ---------- FP4.5D.6 Local Playlists Redesign (Part A only) ----------

use super::design;
use eframe::egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shadow, Stroke, vec2,
};

#[derive(Clone, Default)]
struct PlaylistViewState {
    detail_id: Option<i64>,
    open_menu: Option<PlaylistMenuState>,
    dialog: Option<PlaylistDialogState>,
    pending_create_ids: Option<HashSet<i64>>,
}

#[derive(Clone)]
struct PlaylistMenuState {
    anchor: Rect,
    opened_at: f64,
    kind: PlaylistMenuKind,
}

#[derive(Clone)]
enum PlaylistMenuKind {
    Collection(i64),
    Row {
        collection_id: i64,
        video_id: String,
        title: String,
        position: i64,
        item_count: usize,
    },
}

#[derive(Clone)]
struct PlaylistDialogState {
    opened_at: f64,
    focus_requested: bool,
    input: String,
    error: Option<String>,
    kind: PlaylistDialogKind,
}

#[derive(Clone)]
enum PlaylistDialogKind {
    Create,
    Rename {
        id: i64,
    },
    Delete {
        id: i64,
        name: String,
    },
    Transfer {
        from_id: i64,
        video_id: String,
        title: String,
        move_item: bool,
        target_id: i64,
    },
}

struct PlaylistPalette {
    text: Color32,
    muted: Color32,
    surface: Color32,
    surface_stroke: Color32,
    summary_bg: Color32,
    summary_stroke: Color32,
    stack_bg: Color32,
    stack_stroke: Color32,
    cover_empty_bg: Color32,
    cover_empty_stroke: Color32,
    cover_empty_icon: Color32,
    btn_bg: Color32,
    btn_hover: Color32,
    btn_stroke: Color32,
    btn_hover_stroke: Color32,
    primary_bg: Color32,
    primary_hover: Color32,
    primary_fg: Color32,
    danger_bg: Color32,
    danger_hover: Color32,
    danger_stroke: Color32,
    icon_fg: Color32,
    icon_hover_bg: Color32,
    input_bg: Color32,
    input_stroke: Color32,
    dashed_stroke: Color32,
    drop_accent: Color32,
}

fn playlist_palette(ui: &Ui) -> PlaylistPalette {
    let v = ui.visuals();
    let dark = v.dark_mode;
    if dark {
        PlaylistPalette {
            text: Color32::from_rgb(0xF0, 0xF3, 0xF6),
            muted: Color32::from_rgb(0xA5, 0xAD, 0xB7),
            surface: Color32::from_rgb(0x20, 0x26, 0x2E),
            surface_stroke: Color32::from_rgb(0x35, 0x40, 0x4A),
            summary_bg: Color32::from_rgb(0x22, 0x2A, 0x33),
            summary_stroke: Color32::from_rgb(0x3A, 0x44, 0x4F),
            stack_bg: Color32::from_rgb(0x41, 0x4B, 0x56),
            stack_stroke: Color32::from_rgb(0x53, 0x5E, 0x6A),
            cover_empty_bg: Color32::from_rgb(0x23, 0x2A, 0x32),
            cover_empty_stroke: Color32::from_rgb(0x3A, 0x44, 0x4D),
            cover_empty_icon: Color32::from_rgb(0x72, 0x7F, 0x8B),
            btn_bg: Color32::from_rgb(0x25, 0x2C, 0x34),
            btn_hover: Color32::from_rgb(0x34, 0x3E, 0x49),
            btn_stroke: Color32::from_rgb(0x3A, 0x44, 0x4F),
            btn_hover_stroke: Color32::from_rgb(0x58, 0x64, 0x73),
            primary_bg: Color32::from_rgb(0xE8, 0xED, 0xF1),
            primary_hover: Color32::WHITE,
            primary_fg: Color32::from_rgb(0x1C, 0x22, 0x29),
            danger_bg: Color32::from_rgb(0x86, 0x27, 0x3F),
            danger_hover: Color32::from_rgb(0xA2, 0x33, 0x4F),
            danger_stroke: Color32::from_rgb(0xA4, 0x3C, 0x53),
            icon_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC),
            icon_hover_bg: Color32::from_white_alpha(24),
            input_bg: Color32::from_rgb(0x1E, 0x24, 0x2B),
            input_stroke: Color32::from_rgb(0x3A, 0x44, 0x4F),
            dashed_stroke: Color32::from_rgb(0x39, 0x46, 0x53),
            drop_accent: Color32::from_rgb(0xA6, 0xC2, 0xE0),
        }
    } else {
        PlaylistPalette {
            text: v.text_color(),
            muted: v.weak_text_color(),
            surface: Color32::WHITE,
            surface_stroke: Color32::from_rgb(0xD2, 0xD6, 0xDE),
            summary_bg: Color32::WHITE,
            summary_stroke: Color32::from_rgb(0xD2, 0xD6, 0xDE),
            stack_bg: Color32::from_rgb(0xCF, 0xD5, 0xDF),
            stack_stroke: Color32::from_rgb(0xB8, 0xC0, 0xCC),
            cover_empty_bg: Color32::from_rgb(0xE8, 0xEB, 0xF1),
            cover_empty_stroke: Color32::from_rgb(0xD0, 0xD5, 0xDF),
            cover_empty_icon: Color32::from_rgb(0x6D, 0x76, 0x84),
            btn_bg: Color32::from_rgb(0xEB, 0xED, 0xF1),
            btn_hover: Color32::from_rgb(0xDF, 0xE2, 0xE9),
            btn_stroke: Color32::from_rgb(0xC9, 0xCE, 0xD8),
            btn_hover_stroke: Color32::from_rgb(0x98, 0xA2, 0xB3),
            primary_bg: Color32::from_rgb(0x1B, 0x1C, 0x24),
            primary_hover: Color32::from_rgb(0x31, 0x33, 0x40),
            primary_fg: Color32::WHITE,
            danger_bg: Color32::from_rgb(0xB0, 0x2A, 0x43),
            danger_hover: Color32::from_rgb(0x96, 0x20, 0x36),
            danger_stroke: Color32::from_rgb(0xC4, 0x3A, 0x54),
            icon_fg: Color32::from_rgb(0x41, 0x47, 0x52),
            icon_hover_bg: Color32::from_black_alpha(18),
            input_bg: Color32::WHITE,
            input_stroke: Color32::from_rgb(0xC9, 0xCE, 0xD8),
            dashed_stroke: Color32::from_rgb(0xC0, 0xC6, 0xD2),
            drop_accent: Color32::from_rgb(0x12, 0x5C, 0x98),
        }
    }
}

fn playlist_state_id() -> egui::Id {
    egui::Id::unique("fp45d6-local-playlists-state")
}

fn playlist_video_count_label(n: usize) -> String {
    if n == 1 {
        "1 video".to_owned()
    } else {
        format!("{n} videos")
    }
}

fn playlist_count_label(n: usize) -> String {
    if n == 1 {
        "1 playlist".to_owned()
    } else {
        format!("{n} playlists")
    }
}

fn playlist_grid_columns(avail_w: f32) -> (usize, f32) {
    let gap = design::PLAYLIST_CARD_COL_GAP;
    let safe_w = avail_w.max(120.0);
    let cols = ((safe_w + gap) / (design::PLAYLIST_CARD_MIN_W + gap))
        .floor()
        .max(1.0) as usize;
    let card_w = ((safe_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(120.0);
    (cols, card_w)
}

fn playlist_summary_width(avail_w: f32) -> f32 {
    (avail_w * 0.27).clamp(
        design::PLAYLIST_SUMMARY_MIN_W,
        design::PLAYLIST_SUMMARY_MAX_W,
    )
}

fn playlist_appear(ui: &Ui, page_key: i64) -> f32 {
    let secs = design::PLAYLIST_APPEAR_SECS;
    if ui.style().animation_time == 0.0 || secs <= 0.0 {
        return 1.0;
    }
    let now = ui.input(|i| i.time);
    let started = ui.data_mut(|d| {
        let slot = egui::Id::unique("fp45d6-playlist-page-appear");
        let entry = d.get_temp_mut_or_insert_with(slot, || (page_key, now));
        if entry.0 != page_key {
            *entry = (page_key, now);
        }
        entry.1
    });
    let t = ((now - started) as f32 / secs).clamp(0.0, 1.0);
    if t < 1.0 {
        let remaining = (secs * (1.0 - t)).max(0.001);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
    }
    design::ease_out_cubic(t)
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_btn(
    ui: &mut Ui,
    label: &str,
    icon_kind: PlGlyph,
    primary: bool,
    danger: bool,
    enabled: bool,
    min_w: Option<f32>,
    pal: &PlaylistPalette,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), pal.text);
    let text_w = galley.size().x;
    let icon_gap = if matches!(icon_kind, PlGlyph::None) {
        0.0
    } else {
        22.0
    };
    let natural_w = (text_w + icon_gap + 24.0).max(68.0);
    let w = min_w.map_or(natural_w, |m| m.max(natural_w));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, design::PLAYLIST_BUTTON_H), sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("pl-btn-h"),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let (base_bg, hover_bg, fg, base_stroke, hover_stroke) = if primary {
            (
                pal.primary_bg,
                pal.primary_hover,
                pal.primary_fg,
                Color32::TRANSPARENT,
                Color32::TRANSPARENT,
            )
        } else if danger {
            (
                pal.danger_bg,
                pal.danger_hover,
                Color32::WHITE,
                pal.danger_stroke,
                pal.danger_stroke,
            )
        } else {
            (
                pal.btn_bg,
                pal.btn_hover,
                pal.text,
                pal.btn_stroke,
                pal.btn_hover_stroke,
            )
        };
        let alpha = if enabled { 1.0 } else { 0.38 };
        let lerp_c = |a: Color32, b: Color32, t: f32| {
            Color32::from_rgba_unmultiplied(
                (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
                (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
                (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
                (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
            )
        };
        let bg = lerp_c(base_bg, hover_bg, hover_t).gamma_multiply(alpha);
        let stroke_c = lerp_c(base_stroke, hover_stroke, hover_t).gamma_multiply(alpha);
        let fg = fg.gamma_multiply(alpha);
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(8), bg);
        if stroke_c.a() > 0 {
            p.rect_stroke(
                rect,
                CornerRadius::same(8),
                Stroke::new(1.0, stroke_c),
                egui::StrokeKind::Inside,
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(8),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let content_w = text_w + icon_gap;
        let mut x = rect.center().x - content_w * 0.5;
        if !matches!(icon_kind, PlGlyph::None) {
            paint_pl_glyph(p, icon_kind, egui::pos2(x + 7.5, rect.center().y), 15.0, fg);
            x += icon_gap;
        }
        p.text(
            egui::pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    }
    if enabled && resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_icon_btn(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    glyph: PlGlyph,
    tooltip: &str,
    size: f32,
    enabled: bool,
    active: bool,
    pal: &PlaylistPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(size, size),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
    if ui.is_rect_visible(rect) {
        let hover_t = design::timed_bool(
            ui,
            ui.make_persistent_id(id_salt),
            enabled && (resp.hovered() || resp.has_focus() || active),
            design::SHELL_HOVER_SECS,
        );
        let p = ui.painter();
        if hover_t > 0.01 {
            p.rect_filled(
                rect,
                CornerRadius::same(7),
                pal.icon_hover_bg.gamma_multiply(hover_t),
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(7),
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let fg = if !enabled {
            pal.icon_fg.gamma_multiply(0.36)
        } else if resp.hovered() || active {
            pal.text
        } else {
            pal.icon_fg
        };
        paint_pl_glyph(p, glyph, rect.center(), (size * 0.54).clamp(14.0, 18.0), fg);
    }
    let resp = resp.on_hover_text(tooltip);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

#[derive(Clone, Copy)]
enum PlGlyph {
    None,
    Plus,
    Play,
    Queue,
    Dots,
    Back,
    Search,
    Folder,
    Grip,
    Up,
    Down,
    Edit,
    Download,
    Trash,
    Copy,
    Move,
    Close,
}

fn paint_pl_glyph(p: &egui::Painter, glyph: PlGlyph, c: Pos2, sz: f32, col: Color32) {
    let s = sz / 18.0;
    let pt = |x: f32, y: f32| c + vec2((x - 9.0) * s, (y - 9.0) * s);
    let st = Stroke::new((1.65 * s).max(1.2), col);
    match glyph {
        PlGlyph::None => {}
        PlGlyph::Plus => {
            p.line_segment([pt(9.0, 3.0), pt(9.0, 15.0)], st);
            p.line_segment([pt(3.0, 9.0), pt(15.0, 9.0)], st);
        }
        PlGlyph::Play => {
            let pts = vec![pt(5.5, 3.5), pt(14.5, 9.0), pt(5.5, 14.5)];
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        PlGlyph::Queue => {
            p.line_segment([pt(2.0, 4.0), pt(13.0, 4.0)], st);
            p.line_segment([pt(2.0, 8.5), pt(10.0, 8.5)], st);
            p.line_segment([pt(2.0, 13.0), pt(8.0, 13.0)], st);
            let pts = vec![pt(11.5, 9.0), pt(16.5, 12.0), pt(11.5, 15.0)];
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        PlGlyph::Dots => {
            for x in [4.0, 9.0, 14.0] {
                p.circle_filled(pt(x, 9.0), (1.3 * s).max(1.1), col);
            }
        }
        PlGlyph::Back => {
            p.line_segment([pt(11.5, 3.5), pt(6.0, 9.0)], st);
            p.line_segment([pt(6.0, 9.0), pt(11.5, 14.5)], st);
        }
        PlGlyph::Search => {
            p.circle_stroke(pt(7.8, 7.8), 4.8 * s, st);
            p.line_segment([pt(11.5, 11.5), pt(15.5, 15.5)], st);
        }
        PlGlyph::Folder => {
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
        PlGlyph::Grip => {
            let r = (1.15 * s).max(1.0);
            for x in [6.8, 11.2] {
                for y in [4.5, 9.0, 13.5] {
                    p.circle_filled(pt(x, y), r, col);
                }
            }
        }
        PlGlyph::Up => {
            p.line_segment([pt(4.5, 11.5), pt(9.0, 6.8)], st);
            p.line_segment([pt(9.0, 6.8), pt(13.5, 11.5)], st);
        }
        PlGlyph::Down => {
            p.line_segment([pt(4.5, 6.8), pt(9.0, 11.5)], st);
            p.line_segment([pt(9.0, 11.5), pt(13.5, 6.8)], st);
        }
        PlGlyph::Edit => {
            let pts = vec![
                pt(3.0, 12.2),
                pt(12.2, 3.0),
                pt(15.0, 5.8),
                pt(5.8, 15.0),
                pt(3.0, 15.0),
            ];
            p.add(egui::Shape::closed_line(pts, st));
            p.line_segment([pt(10.0, 5.2), pt(12.8, 8.0)], st);
        }
        PlGlyph::Download => {
            p.line_segment([pt(9.0, 2.5), pt(9.0, 11.5)], st);
            p.line_segment([pt(5.2, 7.8), pt(9.0, 11.6)], st);
            p.line_segment([pt(12.8, 7.8), pt(9.0, 11.6)], st);
            p.line_segment([pt(3.0, 12.5), pt(3.0, 15.2)], st);
            p.line_segment([pt(3.0, 15.2), pt(15.0, 15.2)], st);
            p.line_segment([pt(15.0, 15.2), pt(15.0, 12.5)], st);
        }
        PlGlyph::Trash => {
            p.line_segment([pt(3.0, 5.5), pt(15.0, 5.5)], st);
            p.line_segment([pt(6.8, 3.0), pt(11.2, 3.0)], st);
            p.line_segment([pt(6.8, 3.0), pt(6.8, 5.5)], st);
            p.line_segment([pt(11.2, 3.0), pt(11.2, 5.5)], st);
            p.line_segment([pt(4.5, 5.5), pt(5.3, 15.0)], st);
            p.line_segment([pt(5.3, 15.0), pt(12.7, 15.0)], st);
            p.line_segment([pt(12.7, 15.0), pt(13.5, 5.5)], st);
            p.line_segment([pt(7.6, 8.5), pt(7.6, 12.2)], st);
            p.line_segment([pt(10.4, 8.5), pt(10.4, 12.2)], st);
        }
        PlGlyph::Copy => {
            let front = Rect::from_min_max(pt(6.0, 6.0), pt(15.0, 15.0));
            p.rect_stroke(front, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            p.line_segment([pt(6.0, 12.0), pt(3.0, 12.0)], st);
            p.line_segment([pt(3.0, 12.0), pt(3.0, 3.0)], st);
            p.line_segment([pt(3.0, 3.0), pt(12.0, 3.0)], st);
            p.line_segment([pt(12.0, 3.0), pt(12.0, 6.0)], st);
        }
        PlGlyph::Move => {
            p.line_segment([pt(3.0, 5.5), pt(14.5, 5.5)], st);
            p.line_segment([pt(11.5, 2.8), pt(14.5, 5.5)], st);
            p.line_segment([pt(11.5, 8.2), pt(14.5, 5.5)], st);
            p.line_segment([pt(15.0, 12.5), pt(3.5, 12.5)], st);
            p.line_segment([pt(6.5, 9.8), pt(3.5, 12.5)], st);
            p.line_segment([pt(6.5, 15.2), pt(3.5, 12.5)], st);
        }
        PlGlyph::Close => {
            p.line_segment([pt(4.5, 4.5), pt(13.5, 13.5)], st);
            p.line_segment([pt(13.5, 4.5), pt(4.5, 13.5)], st);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_cover(
    ui: &mut Ui,
    thumbs: &mut ThumbCache,
    rect: Rect,
    thumb_url: &str,
    badge: Option<&str>,
    with_stack: bool,
    with_queue_icon: bool,
    pal: &PlaylistPalette,
) {
    let p = ui.painter();
    if with_stack {
        let inset = rect.width() * 0.06;
        let stack_rect = Rect::from_min_max(
            egui::pos2(rect.left() + inset, rect.top() - 6.0),
            egui::pos2(rect.right() - inset, (rect.top() + 18.0).min(rect.bottom())),
        );
        p.rect_filled(stack_rect, CornerRadius::same(11), pal.stack_bg);
        p.rect_stroke(
            stack_rect,
            CornerRadius::same(11),
            Stroke::new(1.0, pal.stack_stroke),
            egui::StrokeKind::Inside,
        );
    }
    let radius = design::PLAYLIST_COVER_RADIUS;
    let has_url = !thumb_url.is_empty() && thumb_url.starts_with("https://");
    if has_url {
        thumbs.paint(ui, rect, thumb_url, radius);
        // Subtle bottom scrim so count/duration badges stay crisp over bright images.
        let scrim_h = (rect.height() * 0.36).max(20.0);
        let scrim = Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - scrim_h), rect.max);
        ui.painter().rect_filled(
            scrim,
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: radius as u8,
                se: radius as u8,
            },
            Color32::from_black_alpha(102),
        );
    } else {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(radius as u8), pal.cover_empty_bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(radius as u8),
            Stroke::new(1.0, pal.cover_empty_stroke),
            egui::StrokeKind::Inside,
        );
        let icon_sz = (rect.height() * 0.36).clamp(18.0, 34.0);
        paint_pl_glyph(
            p,
            PlGlyph::Folder,
            rect.center(),
            icon_sz,
            pal.cover_empty_icon,
        );
    }
    if let Some(txt) = badge
        && !txt.is_empty()
    {
        let font = FontId::proportional(if rect.width() < 130.0 { 10.0 } else { 11.0 });
        let galley = ui
            .painter()
            .layout_no_wrap(txt.to_owned(), font.clone(), Color32::WHITE);
        let icon_w = if with_queue_icon { 16.0 } else { 0.0 };
        let pad_x = 6.0;
        let pad_y = 3.5;
        let bw = galley.size().x + icon_w + pad_x * 2.0;
        let bh = galley.size().y + pad_y * 2.0;
        let margin = if rect.width() < 130.0 { 4.0 } else { 6.0 };
        let b_rect = Rect::from_min_size(
            egui::pos2(rect.right() - bw - margin, rect.bottom() - bh - margin),
            vec2(bw, bh),
        );
        let p = ui.painter();
        p.rect_filled(
            b_rect,
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(16, 20, 25, 232),
        );
        let mut tx = b_rect.left() + pad_x;
        if with_queue_icon {
            paint_pl_glyph(
                p,
                PlGlyph::Queue,
                egui::pos2(tx + 5.5, b_rect.center().y),
                12.5,
                Color32::WHITE,
            );
            tx += icon_w;
        }
        p.text(
            egui::pos2(tx, b_rect.center().y),
            Align2::LEFT_CENTER,
            txt,
            font,
            Color32::WHITE,
        );
    }
}

fn draw_dashed_rect(p: &egui::Painter, rect: Rect, rounding: f32, stroke: Stroke) {
    let r = rounding.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let dash = 6.0;
    let gap = 5.0;
    let step = dash + gap;
    let mut x = rect.left() + r;
    while x < rect.right() - r {
        let x2 = (x + dash).min(rect.right() - r);
        p.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x2, rect.top())],
            stroke,
        );
        p.line_segment(
            [egui::pos2(x, rect.bottom()), egui::pos2(x2, rect.bottom())],
            stroke,
        );
        x += step;
    }
    let mut y = rect.top() + r;
    while y < rect.bottom() - r {
        let y2 = (y + dash).min(rect.bottom() - r);
        p.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.left(), y2)],
            stroke,
        );
        p.line_segment(
            [egui::pos2(rect.right(), y), egui::pos2(rect.right(), y2)],
            stroke,
        );
        y += step;
    }
}

fn draw_playlist_empty_state(
    ui: &mut Ui,
    title: &str,
    desc: &str,
    action_label: Option<&str>,
    pal: &PlaylistPalette,
) -> bool {
    let mut clicked = false;
    let w = ui.available_width().max(220.0);
    let h = if action_label.is_some() { 188.0 } else { 140.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    draw_dashed_rect(
        ui.painter(),
        rect,
        design::PLAYLIST_CARD_RADIUS,
        Stroke::new(1.0, pal.dashed_stroke),
    );
    let mut y = rect.top() + 34.0;
    paint_pl_glyph(
        ui.painter(),
        PlGlyph::Folder,
        egui::pos2(rect.center().x, y),
        30.0,
        pal.muted,
    );
    y += 28.0;
    ui.painter().text(
        egui::pos2(rect.center().x, y),
        Align2::CENTER_TOP,
        title,
        FontId::proportional(16.0),
        pal.text,
    );
    y += 26.0;
    let mut desc_job = egui::text::LayoutJob::single_section(
        desc.to_owned(),
        egui::TextFormat {
            font_id: FontId::proportional(13.0),
            color: pal.muted,
            ..Default::default()
        },
    );
    desc_job.wrap = egui::text::TextWrapping {
        max_width: (w - 36.0).max(160.0),
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let desc_g = ui.painter().layout_job(desc_job);
    ui.painter().galley(
        egui::pos2(rect.center().x - desc_g.size().x * 0.5, y),
        desc_g,
        pal.muted,
    );
    if let Some(lbl) = action_label {
        let btn_rect = Rect::from_center_size(
            egui::pos2(rect.center().x, rect.bottom() - 36.0),
            vec2(160.0, design::PLAYLIST_BUTTON_H),
        );
        let resp = ui.scope_builder(egui::UiBuilder::new().max_rect(btn_rect), |ui| {
            draw_playlist_btn(ui, lbl, PlGlyph::Plus, true, false, true, Some(150.0), pal)
        });
        clicked = resp.inner.clicked();
    }
    clicked
}

fn draw_playlists_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    let sid = playlist_state_id();
    let mut state = ctx
        .data(|d| d.get_temp::<PlaylistViewState>(sid))
        .unwrap_or_default();

    let playlists: Vec<&CollectionSummary> = props
        .collections
        .iter()
        .filter(|c| c.kind == CollectionKind::Playlist)
        .collect();

    // Open newly created playlist detail automatically once the worker confirms it.
    if let Some(prev_ids) = state.pending_create_ids.clone()
        && let Some(created) = playlists.iter().find(|c| !prev_ids.contains(&c.id))
    {
        state.pending_create_ids = None;
        state.detail_id = Some(created.id);
        acts.push(UiAction::SelectCollection(created.id));
    }

    // If the currently viewed playlist was deleted or belongs to another profile, return to grid.
    if let Some(did) = state.detail_id
        && !playlists.iter().any(|c| c.id == did)
    {
        state.detail_id = None;
    }

    let pal = playlist_palette(ui);
    let page_key = state.detail_id.unwrap_or(-1);
    let appear_t = playlist_appear(ui, page_key);
    let now = ctx.input(|i| i.time);

    if props.private_mode || props.storage_notice.is_some() {
        ui.horizontal_wrapped(|ui| {
            if props.private_mode {
                ui.label(
                    RichText::new(tr!(library_private_session_active))
                        .size(12.0)
                        .color(ui.visuals().warn_fg_color),
                );
            }
            if let Some(msg) = props.storage_notice {
                ui.label(
                    RichText::new(msg)
                        .size(12.0)
                        .color(ui.visuals().hyperlink_color),
                );
            }
        });
        ui.add_space(4.0);
    }

    ui.scope(|ui| {
        if appear_t < 1.0 {
            ui.multiply_opacity(appear_t);
        }
        if let Some(detail_id) = state.detail_id
            && let Some(summary) = playlists.iter().copied().find(|c| c.id == detail_id)
        {
            if props.active_collection_id != Some(detail_id) {
                acts.push(UiAction::SelectCollection(detail_id));
            }
            draw_playlist_detail(
                ui, props, form, thumbs, summary, &pal, &mut state, now, acts,
            );
        } else {
            draw_playlists_grid(ui, &playlists, thumbs, &pal, &mut state, now, acts);
        }
    });

    if let Some(menu) = state.open_menu.clone() {
        draw_playlist_menu(ui, props, &playlists, &menu, &mut state, now, acts);
    }
    if state.dialog.is_some() {
        draw_playlist_dialog(ui, props, &mut state, now, acts);
    }

    ctx.data_mut(|d| d.insert_temp(sid, state));
}

fn draw_playlists_grid(
    ui: &mut Ui,
    playlists: &[&CollectionSummary],
    thumbs: &mut ThumbCache,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    ScrollArea::vertical()
        .id_salt("lib-playlists-grid-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let pad_x = if ui.available_width() <= 620.0 {
                6.0
            } else {
                14.0
            };
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: pad_x as i8,
                    right: pad_x as i8,
                    top: 10,
                    bottom: 28,
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let h_size = if ui.available_width() <= 620.0 {
                                22.0
                            } else {
                                27.0
                            };
                            ui.label(
                                RichText::new("Playlists")
                                    .size(h_size)
                                    .strong()
                                    .color(pal.text),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} · On this device",
                                    playlist_count_label(playlists.len())
                                ))
                                .size(design::PLAYLIST_META_SIZE)
                                .color(pal.muted),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_playlist_btn(
                                ui,
                                "Create playlist",
                                PlGlyph::Plus,
                                true,
                                false,
                                true,
                                None,
                                pal,
                            )
                            .clicked()
                            {
                                state.open_menu = None;
                                state.dialog = Some(PlaylistDialogState {
                                    opened_at: now,
                                    focus_requested: false,
                                    input: String::new(),
                                    error: None,
                                    kind: PlaylistDialogKind::Create,
                                });
                            }
                        });
                    });
                    ui.add_space(18.0);

                    if playlists.is_empty() {
                        if draw_playlist_empty_state(
                            ui,
                            "No playlists",
                            "Create a playlist to start organizing your videos.",
                            Some("Create playlist"),
                            pal,
                        ) {
                            state.open_menu = None;
                            state.dialog = Some(PlaylistDialogState {
                                opened_at: now,
                                focus_requested: false,
                                input: String::new(),
                                error: None,
                                kind: PlaylistDialogKind::Create,
                            });
                        }
                        return;
                    }

                    let avail_w = ui.available_width().max(120.0);
                    let (cols, card_w) = playlist_grid_columns(avail_w);
                    for row in playlists.chunks(cols) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = design::PLAYLIST_CARD_COL_GAP;
                            for p in row {
                                draw_playlist_card(ui, p, card_w, thumbs, pal, state, now, acts);
                            }
                        });
                        ui.add_space(design::PLAYLIST_CARD_ROW_GAP);
                    }
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_card(
    ui: &mut Ui,
    pl: &CollectionSummary,
    card_w: f32,
    thumbs: &mut ThumbCache,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let pad = 7.0;
    let inner_w = (card_w - pad * 2.0).max(80.0);
    let cover_h = inner_w * 9.0 / 16.0;
    let stack_headroom = 8.0;
    let info_gap = 10.0;
    let info_h = 42.0;
    let card_h = pad + stack_headroom + cover_h + info_gap + info_h + pad;

    let (card_rect, _) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::hover());
    let cover_rect = Rect::from_min_size(
        egui::pos2(
            card_rect.left() + pad,
            card_rect.top() + pad + stack_headroom,
        ),
        vec2(inner_w, cover_h),
    );
    let hit_cover_id = ui.make_persistent_id(("pl-card-cover", pl.id));
    let cover_resp = ui.interact(cover_rect, hit_cover_id, Sense::click());

    let info_top = cover_rect.bottom() + info_gap;
    let menu_sz = design::PLAYLIST_ICON_BTN;
    let menu_rect = Rect::from_min_size(
        egui::pos2(card_rect.right() - pad - menu_sz, info_top),
        vec2(menu_sz, menu_sz),
    );
    let name_rect = Rect::from_min_max(
        egui::pos2(card_rect.left() + pad, info_top),
        egui::pos2(
            (menu_rect.left() - 6.0).max(card_rect.left() + pad + 20.0),
            info_top + info_h,
        ),
    );
    let hit_name_id = ui.make_persistent_id(("pl-card-name", pl.id));
    let name_resp = ui.interact(name_rect, hit_name_id, Sense::click());
    let menu_hit_id = ui.make_persistent_id(("pl-card-menu", pl.id));
    let menu_resp = ui.interact(menu_rect, menu_hit_id, Sense::click());
    menu_resp
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Playlist actions"));

    let menu_open = state
        .open_menu
        .as_ref()
        .is_some_and(|m| matches!(m.kind, PlaylistMenuKind::Collection(id) if id == pl.id));
    let hovered = cover_resp.hovered()
        || name_resp.hovered()
        || menu_resp.hovered()
        || cover_resp.has_focus()
        || name_resp.has_focus()
        || menu_resp.has_focus()
        || menu_open;
    let hover_t = design::timed_bool(
        ui,
        ui.make_persistent_id(("pl-card-hover", pl.id)),
        hovered,
        design::SHELL_HOVER_SECS,
    );

    if ui.is_rect_visible(card_rect) {
        let p = ui.painter();
        if hover_t > 0.01 {
            p.rect_filled(
                card_rect,
                CornerRadius::same(design::PLAYLIST_CARD_RADIUS as u8),
                pal.surface.gamma_multiply(hover_t),
            );
            p.rect_stroke(
                card_rect,
                CornerRadius::same(design::PLAYLIST_CARD_RADIUS as u8),
                Stroke::new(1.0, pal.surface_stroke.gamma_multiply(hover_t)),
                egui::StrokeKind::Inside,
            );
        }

        let badge = playlist_video_count_label(pl.item_count);
        draw_playlist_cover(
            ui,
            thumbs,
            cover_rect,
            &pl.cover_thumb_url,
            Some(&badge),
            true,
            true,
            pal,
        );

        let mut title_job = egui::text::LayoutJob::single_section(
            pl.name.clone(),
            egui::TextFormat {
                font_id: FontId::proportional(15.0),
                color: pal.text,
                ..Default::default()
            },
        );
        title_job.wrap = egui::text::TextWrapping {
            max_width: name_rect.width().max(24.0),
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        let title_g = ui.painter().layout_job(title_job);
        ui.painter().galley(
            egui::pos2(name_rect.left(), name_rect.top() + 1.0),
            title_g,
            pal.text,
        );
        ui.painter().text(
            egui::pos2(name_rect.left(), name_rect.top() + 24.0),
            Align2::LEFT_TOP,
            format!("{badge} · Local"),
            FontId::proportional(design::PLAYLIST_META_SIZE),
            pal.muted,
        );

        let p = ui.painter();
        let m_hover_t = design::timed_bool(
            ui,
            ui.make_persistent_id(("pl-card-menu-hover", pl.id)),
            menu_resp.hovered() || menu_resp.has_focus() || menu_open,
            design::SHELL_HOVER_SECS,
        );
        if m_hover_t > 0.01 {
            p.rect_filled(
                menu_rect,
                CornerRadius::same(7),
                pal.icon_hover_bg.gamma_multiply(m_hover_t),
            );
        }
        paint_pl_glyph(
            p,
            PlGlyph::Dots,
            menu_rect.center(),
            17.0,
            if menu_resp.hovered() || menu_open {
                pal.text
            } else {
                pal.icon_fg
            },
        );
    }

    if cover_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        || name_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        state.open_menu = None;
        state.detail_id = Some(pl.id);
        acts.push(UiAction::SelectCollection(pl.id));
    }
    if menu_resp
        .on_hover_text("Playlist actions")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        if menu_open {
            state.open_menu = None;
        } else {
            state.open_menu = Some(PlaylistMenuState {
                anchor: menu_rect,
                opened_at: now,
                kind: PlaylistMenuKind::Collection(pl.id),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_detail(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    thumbs: &mut ThumbCache,
    summary: &CollectionSummary,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let pad_x = if ui.available_width() <= 620.0 {
        6.0
    } else {
        14.0
    };
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(pad_x);
        let back_r = ui.horizontal(|ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(88.0, 26.0), Sense::click());
            let fg = if resp.hovered() || resp.has_focus() {
                pal.text
            } else {
                pal.muted
            };
            paint_pl_glyph(
                ui.painter(),
                PlGlyph::Back,
                egui::pos2(rect.left() + 8.0, rect.center().y),
                15.0,
                fg,
            );
            ui.painter().text(
                egui::pos2(rect.left() + 22.0, rect.center().y),
                Align2::LEFT_CENTER,
                "Playlists",
                FontId::proportional(12.5),
                fg,
            );
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Back to Playlists")
            });
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        });
        if back_r.inner.clicked() {
            state.detail_id = None;
            state.open_menu = None;
        }
        ui.label(RichText::new("/").size(12.5).color(pal.muted));
        ui.add(
            egui::Label::new(RichText::new(&summary.name).size(12.5).color(pal.muted))
                .truncate()
                .selectable(false),
        );
    });
    ui.add_space(12.0);

    let inner_w = (ui.available_width() - pad_x * 2.0).max(200.0);
    let wide = inner_w > design::PLAYLIST_DETAIL_BREAKPOINT;
    let cover_url = if !summary.cover_thumb_url.is_empty() {
        summary.cover_thumb_url.as_str()
    } else {
        props
            .collection_items
            .iter()
            .find(|i| !i.thumb_url.is_empty())
            .map_or("", |i| i.thumb_url.as_str())
    };

    if wide {
        let sum_w = playlist_summary_width(inner_w);
        let gap = 24.0;
        let list_w = (inner_w - sum_w - gap).max(240.0);
        ui.horizontal_top(|ui| {
            ui.add_space(pad_x);
            ui.allocate_ui_with_layout(
                vec2(sum_w, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(sum_w);
                    draw_playlist_summary_panel(
                        ui, summary, cover_url, sum_w, false, thumbs, pal, state, now, acts,
                    );
                },
            );
            ui.add_space(gap);
            ui.allocate_ui_with_layout(
                vec2(list_w, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(list_w);
                    ScrollArea::vertical()
                        .id_salt((
                            "lib-playlist-detail-rows",
                            summary.id,
                            form.collection_offset,
                            &form.collection_search,
                        ))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            draw_playlist_videos_pane(
                                ui, props, form, summary, thumbs, pal, state, now, acts,
                            );
                            ui.add_space(28.0);
                        });
                },
            );
        });
    } else {
        ScrollArea::vertical()
            .id_salt((
                "lib-playlist-detail-narrow",
                summary.id,
                form.collection_offset,
                &form.collection_search,
            ))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: pad_x as i8,
                        right: pad_x as i8,
                        top: 0,
                        bottom: 28,
                    })
                    .show(ui, |ui| {
                        let w = ui.available_width().max(200.0);
                        draw_playlist_summary_panel(
                            ui,
                            summary,
                            cover_url,
                            w,
                            w >= 500.0,
                            thumbs,
                            pal,
                            state,
                            now,
                            acts,
                        );
                        ui.add_space(18.0);
                        draw_playlist_videos_pane(
                            ui, props, form, summary, thumbs, pal, state, now, acts,
                        );
                    });
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_summary_panel(
    ui: &mut Ui,
    summary: &CollectionSummary,
    cover_url: &str,
    panel_w: f32,
    compact_side_by_side: bool,
    thumbs: &mut ThumbCache,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let has_items = summary.item_count > 0;
    let count_txt = playlist_video_count_label(summary.item_count);
    let menu_open = state
        .open_menu
        .as_ref()
        .is_some_and(|m| matches!(m.kind, PlaylistMenuKind::Collection(id) if id == summary.id));

    egui::Frame::NONE
        .fill(pal.summary_bg)
        .stroke(Stroke::new(1.0, pal.summary_stroke))
        .corner_radius(CornerRadius::same(design::PLAYLIST_SUMMARY_RADIUS as u8))
        .inner_margin(egui::Margin::same(15))
        .show(ui, |ui| {
            let content_w = (panel_w - 30.0).max(160.0);
            ui.set_width(content_w);

            let mut draw_info = |ui: &mut Ui, w: f32| {
                ui.set_width(w);
                ui.add(
                    egui::Label::new(
                        RichText::new(&summary.name)
                            .size(22.0)
                            .strong()
                            .color(pal.text),
                    )
                    .wrap()
                    .selectable(false),
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new(format!("On this device\n{count_txt}"))
                        .size(design::PLAYLIST_META_SIZE)
                        .color(pal.muted),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let play_w = (w - design::PLAYLIST_BUTTON_H - 7.0).max(90.0);
                    if draw_playlist_btn(
                        ui,
                        "Play all",
                        PlGlyph::Play,
                        true,
                        false,
                        has_items,
                        Some(play_w),
                        pal,
                    )
                    .clicked()
                    {
                        acts.push(UiAction::PlayCollection {
                            collection_id: summary.id,
                            start_video_id: None,
                        });
                    }
                    let more_r = draw_playlist_icon_btn(
                        ui,
                        ("pl-summary-menu", summary.id),
                        PlGlyph::Dots,
                        "More playlist actions",
                        design::PLAYLIST_BUTTON_H,
                        true,
                        menu_open,
                        pal,
                    );
                    if more_r.clicked() {
                        if menu_open {
                            state.open_menu = None;
                        } else {
                            state.open_menu = Some(PlaylistMenuState {
                                anchor: more_r.rect,
                                opened_at: now,
                                kind: PlaylistMenuKind::Collection(summary.id),
                            });
                        }
                    }
                });
                ui.add_space(7.0);
                if draw_playlist_btn(
                    ui,
                    "Add to queue",
                    PlGlyph::Queue,
                    false,
                    false,
                    has_items,
                    Some(w),
                    pal,
                )
                .clicked()
                {
                    acts.push(UiAction::QueueCollection(summary.id));
                }
            };

            if compact_side_by_side {
                let cw = 180.0_f32.min(content_w * 0.42);
                let ch = cw * 9.0 / 16.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let (cr, _) = ui.allocate_exact_size(vec2(cw, ch), Sense::hover());
                    draw_playlist_cover(
                        ui,
                        thumbs,
                        cr,
                        cover_url,
                        Some(&count_txt),
                        false,
                        true,
                        pal,
                    );
                    let info_w = (content_w - cw - 14.0).max(120.0);
                    ui.vertical(|ui| draw_info(ui, info_w));
                });
            } else {
                let ch = content_w * 9.0 / 16.0;
                let (cr, _) = ui.allocate_exact_size(vec2(content_w, ch), Sense::hover());
                draw_playlist_cover(
                    ui,
                    thumbs,
                    cr,
                    cover_url,
                    Some(&count_txt),
                    false,
                    true,
                    pal,
                );
                ui.add_space(15.0);
                draw_info(ui, content_w);
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_videos_pane(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    summary: &CollectionSummary,
    thumbs: &mut ThumbCache,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Videos").size(16.0).strong().color(pal.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let search_w = 220.0_f32.min(ui.available_width().max(130.0));
            let (pill_rect, _) =
                ui.allocate_exact_size(vec2(search_w, design::PLAYLIST_BUTTON_H), Sense::hover());
            let edit_id = ui.make_persistent_id(("pl-detail-search", summary.id));
            let focused = ui.ctx().memory(|m| m.has_focus(edit_id));
            let p = ui.painter();
            p.rect_filled(pill_rect, CornerRadius::same(18), pal.input_bg);
            p.rect_stroke(
                pill_rect,
                CornerRadius::same(18),
                Stroke::new(
                    1.0,
                    if focused {
                        pal.drop_accent
                    } else {
                        pal.input_stroke
                    },
                ),
                egui::StrokeKind::Inside,
            );
            paint_pl_glyph(
                p,
                PlGlyph::Search,
                egui::pos2(pill_rect.left() + 18.0, pill_rect.center().y),
                15.0,
                pal.muted,
            );
            let edit_rect = Rect::from_min_max(
                egui::pos2(pill_rect.left() + 34.0, pill_rect.top() + 4.0),
                egui::pos2(pill_rect.right() - 12.0, pill_rect.bottom() - 4.0),
            );
            let changed = ui
                .scope_builder(egui::UiBuilder::new().max_rect(edit_rect), |ui| {
                    ui.add_sized(
                        edit_rect.size(),
                        egui::TextEdit::singleline(&mut form.collection_search)
                            .id(edit_id)
                            .frame(egui::Frame::NONE)
                            .hint_text("Search in playlist"),
                    )
                    .changed()
                })
                .inner;
            if changed {
                acts.push(UiAction::QueryCollectionItems {
                    collection_id: summary.id,
                    query: form.collection_search.clone(),
                    offset: 0,
                });
            }
        });
    });
    ui.add_space(10.0);

    if props.collection_items.is_empty() {
        let (title, desc) = if summary.item_count == 0 {
            (
                "This playlist is empty",
                "Add videos using the playlist action on video cards.",
            )
        } else if !form.collection_search.trim().is_empty() {
            ("No matching videos", "Try another search.")
        } else {
            ("No videos on this page", "Use pagination controls below.")
        };
        draw_playlist_empty_state(ui, title, desc, None, pal);
    } else {
        // Zero item_spacing.y so row height + 3px gap match rendered height exactly.
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for item in props.collection_items {
                draw_playlist_video_row(ui, summary, item, thumbs, pal, state, now, acts);
                ui.add_space(3.0);
            }
        });
    }

    // Preserve existing local collection pagination controls.
    if form.collection_offset > 0 || props.collection_has_next {
        ui.add_space(16.0);
        let page_num = form.collection_offset / COLLECTION_PAGE_SIZE + 1;
        ui.horizontal(|ui| {
            let total_w = 240.0_f32.min(ui.available_width());
            let pad = ((ui.available_width() - total_w) * 0.5).max(0.0);
            ui.add_space(pad);
            if draw_playlist_btn(
                ui,
                tr!(library_previous),
                PlGlyph::None,
                false,
                false,
                form.collection_offset > 0,
                Some(88.0),
                pal,
            )
            .clicked()
            {
                acts.push(UiAction::QueryCollectionItems {
                    collection_id: summary.id,
                    query: form.collection_search.clone(),
                    offset: form.collection_offset.saturating_sub(COLLECTION_PAGE_SIZE),
                });
            }
            ui.label(
                RichText::new(format!("Page {page_num}"))
                    .size(design::PLAYLIST_META_SIZE)
                    .color(pal.muted),
            );
            if draw_playlist_btn(
                ui,
                tr!(library_next_2),
                PlGlyph::None,
                false,
                false,
                props.collection_has_next,
                Some(76.0),
                pal,
            )
            .clicked()
            {
                acts.push(UiAction::QueryCollectionItems {
                    collection_id: summary.id,
                    query: form.collection_search.clone(),
                    offset: form.collection_offset + COLLECTION_PAGE_SIZE,
                });
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_video_row(
    ui: &mut Ui,
    summary: &CollectionSummary,
    item: &CollectionItem,
    thumbs: &mut ThumbCache,
    pal: &PlaylistPalette,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let row_w = ui.available_width().max(200.0);
    let narrow = row_w < 460.0;
    let (row_h, thumb_w, thumb_h) = design::playlist_detail_row_metrics(row_w);
    let drag_w = 28.0;
    let drag_gap = if narrow { 6.0 } else { 10.0 };
    let text_gap = design::PLAYLIST_DETAIL_ROW_TEXT_GAP;
    let icon_sz = design::PLAYLIST_ICON_BTN;
    let tools_w = if narrow { icon_sz } else { icon_sz * 3.0 + 4.0 };

    let (row_rect, row_resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::hover());

    let drag_rect = Rect::from_min_size(
        egui::pos2(row_rect.left() + 6.0, row_rect.center().y - 22.0),
        vec2(drag_w, 44.0),
    );
    let drag_id = ui.make_persistent_id(("pl-row-drag", summary.id, &item.video_id));
    let drag_resp = ui.interact(drag_rect, drag_id, Sense::drag());

    let thumb_rect = Rect::from_min_size(
        egui::pos2(
            drag_rect.right() + drag_gap,
            row_rect.center().y - thumb_h * 0.5,
        ),
        vec2(thumb_w, thumb_h),
    );
    let thumb_resp = ui.interact(
        thumb_rect,
        ui.make_persistent_id(("pl-row-thumb", summary.id, &item.video_id)),
        Sense::click(),
    );

    let tools_left = (row_rect.right() - 8.0 - tools_w).max(thumb_rect.right() + text_gap + 60.0);
    let text_left = thumb_rect.right() + text_gap;
    let text_rect = Rect::from_min_max(
        egui::pos2(text_left, row_rect.top() + 4.0),
        egui::pos2(
            (tools_left - text_gap).max(text_left + 20.0),
            row_rect.bottom() - 4.0,
        ),
    );
    let text_resp = ui.interact(
        text_rect,
        ui.make_persistent_id(("pl-row-text", summary.id, &item.video_id)),
        Sense::click(),
    );

    let menu_open = state.open_menu.as_ref().is_some_and(|m| {
        matches!(
            &m.kind,
            PlaylistMenuKind::Row { collection_id, video_id, .. }
                if *collection_id == summary.id && video_id == &item.video_id
        )
    });

    let hovered = row_resp.hovered()
        || drag_resp.hovered()
        || thumb_resp.hovered()
        || text_resp.hovered()
        || menu_open
        || ui.rect_contains_pointer(row_rect);

    let is_drop_target = row_resp
        .dnd_hover_payload::<CollectionDrag>()
        .is_some_and(|src| src.collection_id == summary.id && src.video_id != item.video_id);
    let is_dragging = drag_resp.dragged();

    if ui.is_rect_visible(row_rect) {
        let p = ui.painter();
        if is_drop_target {
            p.rect_stroke(
                row_rect,
                CornerRadius::same(design::PLAYLIST_ROW_RADIUS as u8),
                Stroke::new(1.5, pal.drop_accent),
                egui::StrokeKind::Inside,
            );
            p.line_segment(
                [
                    egui::pos2(row_rect.left() + 8.0, row_rect.top() + 1.0),
                    egui::pos2(row_rect.right() - 8.0, row_rect.top() + 1.0),
                ],
                Stroke::new(2.5, pal.drop_accent),
            );
        }

        // Drag grip / position index.
        if hovered || is_dragging || drag_resp.has_focus() {
            paint_pl_glyph(p, PlGlyph::Grip, drag_rect.center(), 16.0, pal.muted);
        } else {
            p.text(
                drag_rect.center(),
                Align2::CENTER_CENTER,
                format!("{}", item.position + 1),
                FontId::proportional(design::PLAYLIST_META_SIZE),
                pal.muted,
            );
        }

        // Responsive 16:9 thumbnail (genuine URL only; neutral placeholder otherwise).
        let dur_badge = (!item.duration.trim().is_empty()).then_some(item.duration.as_str());
        draw_playlist_cover(
            ui,
            thumbs,
            thumb_rect,
            &item.thumb_url,
            dur_badge,
            false,
            false,
            pal,
        );

        // 2-line 16px title + 13px metadata line, vertically centered.
        let title_str = if item.title.is_empty() {
            item.video_id.as_str()
        } else {
            item.title.as_str()
        };
        let mut title_job = egui::text::LayoutJob::single_section(
            title_str.to_owned(),
            egui::TextFormat {
                font_id: FontId::proportional(design::PLAYLIST_DETAIL_ROW_TITLE_SIZE),
                color: pal.text,
                line_height: Some(21.0),
                ..Default::default()
            },
        );
        title_job.wrap = egui::text::TextWrapping {
            max_width: text_rect.width().max(40.0),
            max_rows: 2,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        let title_g = ui.painter().layout_job(title_job);
        let meta_str = match (
            item.channel_name.trim().is_empty(),
            item.duration.trim().is_empty(),
        ) {
            (false, false) => format!("{} · {}", item.channel_name, item.duration),
            (false, true) => item.channel_name.clone(),
            (true, false) => item.duration.clone(),
            (true, true) => String::new(),
        };
        let meta_g = (!meta_str.is_empty()).then(|| {
            let mut meta_job = egui::text::LayoutJob::single_section(
                meta_str,
                egui::TextFormat {
                    font_id: FontId::proportional(design::PLAYLIST_DETAIL_ROW_META_SIZE),
                    color: pal.muted,
                    ..Default::default()
                },
            );
            meta_job.wrap = egui::text::TextWrapping {
                max_width: text_rect.width().max(40.0),
                max_rows: 1,
                break_anywhere: false,
                overflow_character: Some('…'),
            };
            ui.painter().layout_job(meta_job)
        });
        let title_h = title_g.size().y;
        let meta_block_h = meta_g.as_ref().map_or(0.0, |g| 4.0 + g.size().y);
        let block_h = title_h + meta_block_h;
        let top_y = (row_rect.center().y - block_h * 0.5).max(row_rect.top() + 2.0);
        ui.painter()
            .galley(egui::pos2(text_rect.left(), top_y), title_g, pal.text);
        if let Some(meta_g) = meta_g {
            ui.painter().galley(
                egui::pos2(text_rect.left(), top_y + title_h + 4.0),
                meta_g,
                pal.muted,
            );
        }
    }

    if drag_resp.drag_started() {
        drag_resp.dnd_set_drag_payload(CollectionDrag {
            collection_id: summary.id,
            video_id: item.video_id.clone(),
        });
    }
    drag_resp
        .on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text("Drag to reorder");

    if let Some(src) = row_resp.dnd_release_payload::<CollectionDrag>()
        && src.collection_id == summary.id
        && src.video_id != item.video_id
    {
        acts.push(UiAction::MoveCollectionItem {
            collection_id: summary.id,
            video_id: src.video_id.clone(),
            destination: CollectionMove::Onto(item.video_id.clone()),
        });
    }

    if thumb_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        || text_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{}\n{}  {}",
                item.title, item.channel_name, item.duration
            ))
            .clicked()
    {
        state.open_menu = None;
        acts.push(UiAction::PlayCollection {
            collection_id: summary.id,
            start_video_id: Some(item.video_id.clone()),
        });
    }

    // Action tools aligned right (move up, move down, ...).
    let tools_rect = Rect::from_min_size(
        egui::pos2(tools_left, row_rect.center().y - icon_sz * 0.5),
        vec2(tools_w, icon_sz),
    );
    // Use new_child so the centered 32px tools bar doesn't rewind the parent cursor above row_rect.bottom().
    let mut tools_ui = ui.new_child(egui::UiBuilder::new().max_rect(tools_rect));
    tools_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if !narrow {
            if draw_playlist_icon_btn(
                ui,
                ("pl-row-up", summary.id, &item.video_id),
                PlGlyph::Up,
                "Move up",
                icon_sz,
                item.position > 0,
                false,
                pal,
            )
            .clicked()
            {
                acts.push(UiAction::MoveCollectionItem {
                    collection_id: summary.id,
                    video_id: item.video_id.clone(),
                    destination: CollectionMove::Up,
                });
            }
            if draw_playlist_icon_btn(
                ui,
                ("pl-row-down", summary.id, &item.video_id),
                PlGlyph::Down,
                "Move down",
                icon_sz,
                item.position + 1 < summary.item_count as i64,
                false,
                pal,
            )
            .clicked()
            {
                acts.push(UiAction::MoveCollectionItem {
                    collection_id: summary.id,
                    video_id: item.video_id.clone(),
                    destination: CollectionMove::Down,
                });
            }
        }
        let more_r = draw_playlist_icon_btn(
            ui,
            ("pl-row-menu", summary.id, &item.video_id),
            PlGlyph::Dots,
            "More actions",
            icon_sz,
            true,
            menu_open,
            pal,
        );
        if more_r.clicked() {
            if menu_open {
                state.open_menu = None;
            } else {
                state.open_menu = Some(PlaylistMenuState {
                    anchor: more_r.rect,
                    opened_at: now,
                    kind: PlaylistMenuKind::Row {
                        collection_id: summary.id,
                        video_id: item.video_id.clone(),
                        title: if item.title.is_empty() {
                            item.video_id.clone()
                        } else {
                            item.title.clone()
                        },
                        position: item.position,
                        item_count: summary.item_count,
                    },
                });
            }
        }
    });
}

fn popup_enter_progress(ctx: &egui::Context, opened_at: f64, now: f64) -> f32 {
    if ctx.global_style().animation_time == 0.0 {
        return 1.0;
    }
    let dur = design::SHELL_POPUP_ANIM_SECS;
    let elapsed = (now - opened_at).max(0.0) as f32;
    if elapsed < dur {
        let remaining = (dur - elapsed).max(0.001);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
        design::ease_out_cubic(elapsed / dur)
    } else {
        1.0
    }
}

fn draw_popup_menu_item(
    ui: &mut Ui,
    width: f32,
    glyph: PlGlyph,
    label: &str,
    enabled: bool,
    danger: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, 34.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if enabled && (resp.hovered() || resp.has_focus()) {
            p.rect_filled(rect, CornerRadius::same(6), Color32::from_white_alpha(21));
        }
        let alpha = if enabled { 1.0 } else { 0.38 };
        let fg = if danger {
            Color32::from_rgb(0xFF, 0xA4, 0xB8)
        } else {
            Color32::from_rgb(0xEC, 0xF0, 0xF4)
        }
        .gamma_multiply(alpha);
        let ic_col = if danger {
            Color32::from_rgb(0xFF, 0xA4, 0xB8)
        } else {
            Color32::from_rgb(0xAA, 0xB9, 0xC8)
        }
        .gamma_multiply(alpha);
        paint_pl_glyph(
            p,
            glyph,
            egui::pos2(rect.left() + 18.0, rect.center().y),
            16.0,
            ic_col,
        );
        p.text(
            egui::pos2(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.5),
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

fn draw_popup_divider(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + 3.0, rect.center().y),
            egui::pos2(rect.right() - 3.0, rect.center().y),
        ],
        Stroke::new(1.0, Color32::from_rgb(0x35, 0x3B, 0x43)),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_playlist_menu(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    playlists: &[&CollectionSummary],
    menu: &PlaylistMenuState,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.open_menu = None;
        return;
    }
    let enter_t = popup_enter_progress(&ctx, menu.opened_at, now);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let pop_w = design::PLAYLIST_MENU_W.min((screen.width() - 16.0).max(160.0));
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - pop_w - 8.0).max(min_x);
    let pos_x = (menu.anchor.right() - pop_w).clamp(min_x, max_x);
    let est_h = match menu.kind {
        PlaylistMenuKind::Collection(_) => 210.0,
        PlaylistMenuKind::Row { .. } => 245.0,
    };
    let base_y = if menu.anchor.bottom() + 5.0 + est_h > screen.bottom() - 8.0 {
        (menu.anchor.top() - est_h - 5.0).max(screen.top() + 8.0)
    } else {
        (menu.anchor.bottom() + 5.0).max(screen.top() + 8.0)
    };
    let pos_y = base_y - (1.0 - enter_t) * 5.0;

    let mut close_now = false;
    let mut popup_rect = Rect::NOTHING;
    let area_resp = egui::Area::new(egui::Id::unique("fp45d6-playlist-menu-area"))
        .order(egui::Order::Tooltip)
        .fixed_pos(egui::pos2(pos_x, pos_y))
        .show(&ctx, |ui| {
            ui.set_width(pop_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(fade(design::shell_popup_bg()))
                .stroke(Stroke::new(1.0, fade(design::MENU_BORDER)))
                .corner_radius(CornerRadius::same(design::PLAYLIST_MENU_RADIUS as u8))
                .shadow(Shadow {
                    offset: [0, 12],
                    blur: 35,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(153)),
                })
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    let iw = pop_w - 10.0;
                    ui.set_width(iw);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    match &menu.kind {
                        PlaylistMenuKind::Collection(cid) => {
                            let Some(pl) = playlists.iter().copied().find(|c| c.id == *cid) else {
                                close_now = true;
                                return;
                            };
                            let has_items = pl.item_count > 0;
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Play,
                                "Play all",
                                has_items,
                                false,
                            ) {
                                acts.push(UiAction::PlayCollection {
                                    collection_id: pl.id,
                                    start_video_id: None,
                                });
                                close_now = true;
                            }
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Queue,
                                "Add to queue",
                                has_items,
                                false,
                            ) {
                                acts.push(UiAction::QueueCollection(pl.id));
                                close_now = true;
                            }
                            draw_popup_divider(ui, iw);
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Edit,
                                "Rename playlist",
                                true,
                                false,
                            ) {
                                state.dialog = Some(PlaylistDialogState {
                                    opened_at: now,
                                    focus_requested: false,
                                    input: pl.name.clone(),
                                    error: None,
                                    kind: PlaylistDialogKind::Rename { id: pl.id },
                                });
                                close_now = true;
                            }
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Download,
                                "Export CSV",
                                true,
                                false,
                            ) {
                                acts.push(UiAction::ExportPlaylistCsv(pl.id));
                                close_now = true;
                            }
                            draw_popup_divider(ui, iw);
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Trash,
                                "Delete playlist",
                                true,
                                true,
                            ) {
                                state.dialog = Some(PlaylistDialogState {
                                    opened_at: now,
                                    focus_requested: false,
                                    input: String::new(),
                                    error: None,
                                    kind: PlaylistDialogKind::Delete {
                                        id: pl.id,
                                        name: pl.name.clone(),
                                    },
                                });
                                close_now = true;
                            }
                        }
                        PlaylistMenuKind::Row {
                            collection_id,
                            video_id,
                            title,
                            position,
                            item_count,
                        } => {
                            let targets: Vec<&CollectionSummary> = props
                                .collections
                                .iter()
                                .filter(|c| c.id != *collection_id)
                                .collect();
                            let has_targets = !targets.is_empty();
                            if draw_popup_menu_item(ui, iw, PlGlyph::Play, "Play now", true, false)
                            {
                                acts.push(UiAction::PlayCollection {
                                    collection_id: *collection_id,
                                    start_video_id: Some(video_id.clone()),
                                });
                                close_now = true;
                            }
                            draw_popup_divider(ui, iw);
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Up,
                                "Move up",
                                *position > 0,
                                false,
                            ) {
                                acts.push(UiAction::MoveCollectionItem {
                                    collection_id: *collection_id,
                                    video_id: video_id.clone(),
                                    destination: CollectionMove::Up,
                                });
                                close_now = true;
                            }
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Down,
                                "Move down",
                                *position + 1 < *item_count as i64,
                                false,
                            ) {
                                acts.push(UiAction::MoveCollectionItem {
                                    collection_id: *collection_id,
                                    video_id: video_id.clone(),
                                    destination: CollectionMove::Down,
                                });
                                close_now = true;
                            }
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Copy,
                                "Copy to…",
                                has_targets,
                                false,
                            ) {
                                state.dialog = Some(PlaylistDialogState {
                                    opened_at: now,
                                    focus_requested: false,
                                    input: String::new(),
                                    error: None,
                                    kind: PlaylistDialogKind::Transfer {
                                        from_id: *collection_id,
                                        video_id: video_id.clone(),
                                        title: title.clone(),
                                        move_item: false,
                                        target_id: targets[0].id,
                                    },
                                });
                                close_now = true;
                            }
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Move,
                                "Move to…",
                                has_targets,
                                false,
                            ) {
                                state.dialog = Some(PlaylistDialogState {
                                    opened_at: now,
                                    focus_requested: false,
                                    input: String::new(),
                                    error: None,
                                    kind: PlaylistDialogKind::Transfer {
                                        from_id: *collection_id,
                                        video_id: video_id.clone(),
                                        title: title.clone(),
                                        move_item: true,
                                        target_id: targets[0].id,
                                    },
                                });
                                close_now = true;
                            }
                            draw_popup_divider(ui, iw);
                            if draw_popup_menu_item(
                                ui,
                                iw,
                                PlGlyph::Trash,
                                "Remove from playlist",
                                true,
                                true,
                            ) {
                                acts.push(UiAction::RemoveCollectionItem {
                                    collection_id: *collection_id,
                                    video_id: video_id.clone(),
                                });
                                close_now = true;
                            }
                        }
                    }
                });
            popup_rect = frame.response.rect;
        });
    let _ = area_resp;
    let outside = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .press_origin()
                .is_some_and(|p| !popup_rect.contains(p) && !menu.anchor.contains(p))
    });
    if close_now || outside {
        state.open_menu = None;
    }
}

fn draw_playlist_dialog(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    state: &mut PlaylistViewState,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.dialog = None;
        return;
    }
    let Some(mut dlg) = state.dialog.take() else {
        return;
    };
    let enter_t = popup_enter_progress(&ctx, dlg.opened_at, now);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let dlg_w = design::PLAYLIST_DIALOG_W.min((screen.width() - 28.0).max(260.0));

    let dark_pal = PlaylistPalette {
        text: Color32::from_rgb(0xF0, 0xF3, 0xF6),
        muted: Color32::from_rgb(0xB7, 0xC2, 0xCC),
        surface: Color32::from_rgb(0x20, 0x26, 0x2D),
        surface_stroke: Color32::from_rgb(0x41, 0x4D, 0x5A),
        summary_bg: Color32::from_rgb(0x20, 0x26, 0x2D),
        summary_stroke: Color32::from_rgb(0x41, 0x4D, 0x5A),
        stack_bg: Color32::from_rgb(0x41, 0x4B, 0x56),
        stack_stroke: Color32::from_rgb(0x53, 0x5E, 0x6A),
        cover_empty_bg: Color32::from_rgb(0x23, 0x2A, 0x32),
        cover_empty_stroke: Color32::from_rgb(0x3A, 0x44, 0x4D),
        cover_empty_icon: Color32::from_rgb(0x72, 0x7F, 0x8B),
        btn_bg: Color32::from_rgb(0x25, 0x2C, 0x34),
        btn_hover: Color32::from_rgb(0x34, 0x3E, 0x49),
        btn_stroke: Color32::from_rgb(0x3A, 0x44, 0x4F),
        btn_hover_stroke: Color32::from_rgb(0x58, 0x64, 0x73),
        primary_bg: Color32::from_rgb(0xE8, 0xED, 0xF1),
        primary_hover: Color32::WHITE,
        primary_fg: Color32::from_rgb(0x1C, 0x22, 0x29),
        danger_bg: Color32::from_rgb(0x86, 0x27, 0x3F),
        danger_hover: Color32::from_rgb(0xA2, 0x33, 0x4F),
        danger_stroke: Color32::from_rgb(0xA4, 0x3C, 0x53),
        icon_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC),
        icon_hover_bg: Color32::from_white_alpha(24),
        input_bg: Color32::from_rgb(0x20, 0x26, 0x2D),
        input_stroke: Color32::from_rgb(0x41, 0x4D, 0x5A),
        dashed_stroke: Color32::from_rgb(0x39, 0x46, 0x53),
        drop_accent: Color32::from_rgb(0xA6, 0xC2, 0xE0),
    };

    let mut close_dialog = false;
    let mut dialog_rect = Rect::NOTHING;

    // Modal backdrop.
    egui::Area::new(egui::Id::unique("fp45d6-playlist-dialog-backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(&ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, fade(Color32::from_black_alpha(136)));
            if resp.clicked() {
                close_dialog = true;
            }
        });

    let center_y = screen.center().y - (1.0 - enter_t) * 5.0;
    egui::Area::new(egui::Id::unique("fp45d6-playlist-dialog-card"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, center_y - screen.center().y))
        .show(&ctx, |ui| {
            ui.set_width(dlg_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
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
                    let title = match &dlg.kind {
                        PlaylistDialogKind::Create => "Create playlist",
                        PlaylistDialogKind::Rename { .. } => "Rename playlist",
                        PlaylistDialogKind::Delete { .. } => "Delete playlist?",
                        PlaylistDialogKind::Transfer { move_item, .. } => {
                            if *move_item {
                                "Move video"
                            } else {
                                "Copy video"
                            }
                        }
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).size(18.0).strong().color(dark_pal.text));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_playlist_icon_btn(
                                ui,
                                "pl-dialog-close",
                                PlGlyph::Close,
                                "Close",
                                design::PLAYLIST_ICON_BTN,
                                true,
                                false,
                                &dark_pal,
                            )
                            .clicked()
                            {
                                close_dialog = true;
                            }
                        });
                    });
                    ui.add_space(10.0);

                    let mut submitted = false;
                    let submit_label;
                    let mut submit_danger = false;

                    match &mut dlg.kind {
                        PlaylistDialogKind::Create | PlaylistDialogKind::Rename { .. } => {
                            let is_create = matches!(dlg.kind, PlaylistDialogKind::Create);
                            submit_label = if is_create { "Create" } else { "Save" };
                            ui.label(RichText::new("Name").size(12.5).color(dark_pal.muted));
                            ui.add_space(6.0);
                            let input_id = egui::Id::unique("fp45d6-playlist-name-input");
                            let (in_rect, _) =
                                ui.allocate_exact_size(vec2(iw, 38.0), Sense::hover());
                            ui.painter().rect_filled(
                                in_rect,
                                CornerRadius::same(8),
                                dark_pal.input_bg,
                            );
                            ui.painter().rect_stroke(
                                in_rect,
                                CornerRadius::same(8),
                                Stroke::new(1.0, dark_pal.input_stroke),
                                egui::StrokeKind::Inside,
                            );
                            let inner_r = in_rect.shrink2(vec2(10.0, 6.0));
                            let edit = ui
                                .scope_builder(egui::UiBuilder::new().max_rect(inner_r), |ui| {
                                    let r = ui.add_sized(
                                        inner_r.size(),
                                        egui::TextEdit::singleline(&mut dlg.input)
                                            .id(input_id)
                                            .char_limit(100)
                                            .frame(egui::Frame::NONE)
                                            .text_color(dark_pal.text)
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
                            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                                submitted = true;
                            }
                            if let Some(err) = &dlg.error {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(err)
                                        .size(12.0)
                                        .color(Color32::from_rgb(0xFF, 0xA4, 0xB8)),
                                );
                            }
                        }
                        PlaylistDialogKind::Delete { name, .. } => {
                            submit_label = "Delete";
                            submit_danger = true;
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "“{name}” and its playlist entries will be removed from the local library."
                                    ))
                                    .size(13.0)
                                    .color(dark_pal.muted),
                                )
                                .wrap()
                                .selectable(false),
                            );
                        }
                        PlaylistDialogKind::Transfer {
                            from_id,
                            title: vid_title,
                            move_item,
                            target_id,
                            ..
                        } => {
                            submit_label = if *move_item { "Move" } else { "Copy" };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(vid_title.as_str())
                                        .size(13.0)
                                        .color(dark_pal.muted),
                                )
                                .wrap()
                                .selectable(false),
                            );
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Destination collection")
                                    .size(12.0)
                                    .color(dark_pal.muted),
                            );
                            ui.add_space(6.0);
                            let targets: Vec<&CollectionSummary> = props
                                .collections
                                .iter()
                                .filter(|c| c.id != *from_id)
                                .collect();
                            let selected_name = targets
                                .iter()
                                .find(|c| c.id == *target_id)
                                .map_or("Select destination", |c| c.name.as_str());
                            let dark_style = ctx.style_of(egui::Theme::Dark);
                            ui.scope(|ui| {
                                ui.set_style(dark_style);
                                egui::ComboBox::from_id_salt("fp45d6-transfer-target")
                                    .width(iw)
                                    .selected_text(selected_name)
                                    .show_ui(ui, |ui| {
                                        for t in &targets {
                                            ui.selectable_value(target_id, t.id, &t.name);
                                        }
                                    });
                            });
                        }
                    }

                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            if draw_playlist_btn(
                                ui,
                                submit_label,
                                PlGlyph::None,
                                !submit_danger,
                                submit_danger,
                                true,
                                None,
                                &dark_pal,
                            )
                            .clicked()
                            {
                                submitted = true;
                            }
                            if draw_playlist_btn(
                                ui,
                                "Cancel",
                                PlGlyph::None,
                                false,
                                false,
                                true,
                                None,
                                &dark_pal,
                            )
                            .clicked()
                            {
                                close_dialog = true;
                            }
                        });
                    });

                    if submitted {
                        match &dlg.kind {
                            PlaylistDialogKind::Create => {
                                let trimmed = dlg.input.trim();
                                if trimmed.is_empty() {
                                    dlg.error = Some("Enter a playlist name.".to_owned());
                                } else {
                                    state.pending_create_ids = Some(
                                        props
                                            .collections
                                            .iter()
                                            .filter(|c| c.kind == CollectionKind::Playlist)
                                            .map(|c| c.id)
                                            .collect(),
                                    );
                                    acts.push(UiAction::CreatePlaylist(trimmed.to_owned()));
                                    close_dialog = true;
                                }
                            }
                            PlaylistDialogKind::Rename { id } => {
                                let trimmed = dlg.input.trim();
                                if trimmed.is_empty() {
                                    dlg.error = Some("Enter a playlist name.".to_owned());
                                } else {
                                    acts.push(UiAction::RenamePlaylist {
                                        id: *id,
                                        name: trimmed.to_owned(),
                                    });
                                    close_dialog = true;
                                }
                            }
                            PlaylistDialogKind::Delete { id, .. } => {
                                acts.push(UiAction::DeletePlaylist(*id));
                                if state.detail_id == Some(*id) {
                                    state.detail_id = None;
                                }
                                close_dialog = true;
                            }
                            PlaylistDialogKind::Transfer {
                                from_id,
                                video_id,
                                move_item,
                                target_id,
                                ..
                            } => {
                                acts.push(UiAction::TransferCollectionItem {
                                    from_collection_id: *from_id,
                                    to_collection_id: *target_id,
                                    video_id: video_id.clone(),
                                    move_item: *move_item,
                                });
                                close_dialog = true;
                            }
                        }
                    }
                });
            dialog_rect = frame.response.rect;
        });

    let _ = dialog_rect;
    if !close_dialog {
        state.dialog = Some(dlg);
    }
}

fn draw_storage_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    form: &mut LibraryFormState,
    acts: &mut Vec<UiAction>,
) {
    ScrollArea::vertical()
        .id_salt("lib-storage-scroll")
        .show(ui, |ui| {
            ui.heading(tr!(library_local_profiles));
            ui.horizontal_wrapped(|ui| {
                for p in props.profiles {
                    let is_active = p.id == props.active_profile_id;
                    if ui.selectable_label(is_active, &p.name).clicked() && !is_active {
                        acts.push(UiAction::SwitchProfile(p.id));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut form.new_profile_name)
                        .desired_width(150.0)
                        .hint_text(tr!(library_new_profile_name)),
                );
                if ui.button(tr!(library_create_profile)).clicked()
                    && !form.new_profile_name.trim().is_empty()
                {
                    acts.push(UiAction::CreateProfile(
                        form.new_profile_name.trim().to_owned(),
                    ));
                    form.new_profile_name.clear();
                }
                ui.add(
                    egui::TextEdit::singleline(&mut form.rename_profile_name)
                        .desired_width(150.0)
                        .hint_text(tr!(library_rename_active_profile)),
                );
                if ui.button(tr!(library_rename)).clicked()
                    && !form.rename_profile_name.trim().is_empty()
                {
                    acts.push(UiAction::RenameProfile {
                        id: props.active_profile_id,
                        name: form.rename_profile_name.trim().to_owned(),
                    });
                    form.rename_profile_name.clear();
                }
                if props.active_profile_id != 1 {
                    if form.confirm_delete_profile == Some(props.active_profile_id) {
                        if ui
                            .button(
                                RichText::new(tr!(library_confirm_delete_profile))
                                    .color(ui.visuals().error_fg_color),
                            )
                            .clicked()
                        {
                            acts.push(UiAction::DeleteProfile(props.active_profile_id));
                            form.confirm_delete_profile = None;
                        }
                        if ui.button(tr!(library_cancel)).clicked() {
                            form.confirm_delete_profile = None;
                        }
                    } else if ui.button(tr!(library_delete_active_profile)).clicked() {
                        form.confirm_delete_profile = Some(props.active_profile_id);
                    }
                }
            });

            ui.separator();
            ui.heading(tr!(library_privacy_playback_preferences));
            let mut priv_mode = props.private_mode;
            if ui
                .checkbox(
                    &mut priv_mode,
                    tr!(library_private_session_disable_watch_history_search_history_res),
                )
                .changed()
            {
                acts.push(UiAction::TogglePrivateSession);
            }
            let mut rec_watch = props.record_watch_history;
            if ui
                .checkbox(&mut rec_watch, tr!(library_record_local_watch_history))
                .changed()
            {
                acts.push(UiAction::SetRecordWatchHistory(rec_watch));
            }
            let mut rec_search = props.record_search_history;
            if ui
                .checkbox(&mut rec_search, tr!(library_record_local_search_history))
                .changed()
            {
                acts.push(UiAction::SetRecordSearchHistory(rec_search));
            }
            let mut resume_on = props.auto_resume;
            if ui
                .checkbox(
                    &mut resume_on,
                    tr!(library_auto_resume_playback_position_5s),
                )
                .changed()
            {
                acts.push(UiAction::SetAutoResume(resume_on));
            }
            let mut bg_play = props.background_playback;
            if ui
                .checkbox(
                    &mut bg_play,
                    tr!(library_continue_audio_playback_when_minimized),
                )
                .changed()
            {
                acts.push(UiAction::SetBackgroundPlayback(bg_play));
            }
            ui.horizontal(|ui| {
                ui.label(tr!(library_watch_history_retention));
                for (lbl, days) in [
                    (tr!(library_unlimited), None),
                    (tr!(library_7d), Some(7)),
                    (tr!(library_30d), Some(30)),
                    (tr!(library_90d), Some(90)),
                    (tr!(library_365d), Some(365)),
                ] {
                    if ui
                        .selectable_label(props.history_retention_days == days, lbl)
                        .clicked()
                    {
                        acts.push(UiAction::SetHistoryRetention(days));
                    }
                }
                ui.separator();
                ui.label(tr!(library_search_limit));
                for lim in [25usize, 50, 100, 500] {
                    if ui
                        .selectable_label(props.search_history_limit == lim, format!("{lim}"))
                        .clicked()
                    {
                        acts.push(UiAction::SetSearchHistoryLimit(lim));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                let mut persist = props.persist_queue;
                if ui
                    .checkbox(&mut persist, "Persist playback queue")
                    .changed()
                {
                    acts.push(UiAction::SetPersistQueue(persist));
                }
                egui::ComboBox::from_id_salt("lib-autoplay-policy")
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
                let mut ryd = props.ryd_enabled;
                if ui
                    .checkbox(&mut ryd, "Return YouTube Dislike (opt-in external API)")
                    .changed()
                {
                    acts.push(UiAction::SetRydEnabled(ryd));
                }
                let mut da = props.dearrow_enabled;
                if ui
                    .checkbox(&mut da, "DeArrow clean titles (opt-in external API)")
                    .changed()
                {
                    acts.push(UiAction::SetDeArrowEnabled(da));
                }
            });

            ui.separator();
            ui.heading("Local Content Filters");
            ui.horizontal_wrapped(|ui| {
                let mut hs = props.hide_shorts;
                if ui.checkbox(&mut hs, "Hide Shorts").changed() {
                    acts.push(UiAction::SetHideShorts(hs));
                }
                let mut hw = props.hide_watched;
                if ui.checkbox(&mut hw, "Hide Watched Videos").changed() {
                    acts.push(UiAction::SetHideWatched(hw));
                }
                let mut hu = props.hide_upcoming;
                if ui.checkbox(&mut hu, "Hide Upcoming / Premieres").changed() {
                    acts.push(UiAction::SetHideUpcoming(hu));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut form.blocked_kw_input)
                        .desired_width(170.0)
                        .hint_text("Block keyword in titles..."),
                );
                if ui.button("Add Keyword").clicked() && !form.blocked_kw_input.trim().is_empty() {
                    acts.push(UiAction::AddBlockedKeyword(
                        form.blocked_kw_input.trim().to_owned(),
                    ));
                    form.blocked_kw_input.clear();
                }
                ui.add(
                    egui::TextEdit::singleline(&mut form.blocked_ch_input)
                        .desired_width(170.0)
                        .hint_text("Block channel name or ID..."),
                );
                if ui.button("Block Channel").clicked() && !form.blocked_ch_input.trim().is_empty()
                {
                    acts.push(UiAction::BlockChannel(
                        form.blocked_ch_input.trim().to_owned(),
                    ));
                    form.blocked_ch_input.clear();
                }
            });
            if !props.blocked_keywords.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Blocked keywords:");
                    for kw in props.blocked_keywords {
                        if ui.small_button(format!("{kw} x")).clicked() {
                            acts.push(UiAction::RemoveBlockedKeyword(kw.clone()));
                        }
                    }
                });
            }
            if !props.blocked_channels.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Blocked channels:");
                    for ch in props.blocked_channels {
                        if ui.small_button(format!("{ch} x")).clicked() {
                            acts.push(UiAction::UnblockChannel(ch.clone()));
                        }
                    }
                });
            }

            ui.separator();
            ui.heading(tr!(library_storage_disposable_caches));
            let st = props.stats;
            let mib = 1024.0 * 1024.0;
            let (mh, mm, dh, dm) = props.thumb_hit_stats;
            ui.label(format!(
                tr!(library_library_db_2_mib_history_subs_playlists_cache_db_2_mib_v),
                st.library_db_bytes as f64 / mib,
                st.history_count,
                st.subscription_count,
                st.playlist_count,
                st.cache_db_bytes as f64 / mib,
                st.meta_entry_count,
                st.thumb_disk_bytes as f64 / mib,
                st.thumb_disk_count,
                mh,
                mm,
                dh,
                dm,
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!(library_thumb_disk_budget));
                for mb in [8u64, 32, 64, 128, 256, 512] {
                    if ui
                        .selectable_label(
                            props.global_cfg.disk_thumb_budget_mb == mb,
                            format!("{mb} MiB"),
                        )
                        .clicked()
                    {
                        acts.push(UiAction::SetDiskThumbBudgetMb(mb));
                    }
                }
                let mut meta_on = props.global_cfg.meta_cache_enabled;
                if ui
                    .checkbox(&mut meta_on, tr!(library_metadata_cache))
                    .changed()
                {
                    acts.push(UiAction::SetMetaCacheEnabled(meta_on));
                }
                let mut offline_on = props.global_cfg.auto_offline_fallback;
                if ui
                    .checkbox(&mut offline_on, tr!(library_offline_cache_fallback))
                    .changed()
                {
                    acts.push(UiAction::SetAutoOfflineFallback(offline_on));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr!(library_refresh_stats)).clicked() {
                    acts.push(UiAction::RefreshStorageStats);
                }
                if ui.button(tr!(library_clear_disposable_caches)).clicked() {
                    acts.push(UiAction::ClearCachesOnly);
                }
                if form.confirm_clear_activity {
                    if ui
                        .button(
                            RichText::new(tr!(library_confirm_clear_profile_activity))
                                .color(ui.visuals().error_fg_color),
                        )
                        .clicked()
                    {
                        acts.push(UiAction::ClearProfileActivityData);
                        form.confirm_clear_activity = false;
                    }
                    if ui.button(tr!(library_cancel)).clicked() {
                        form.confirm_clear_activity = false;
                    }
                } else if ui
                    .button(tr!(library_clear_profile_history_resume_searches))
                    .clicked()
                {
                    form.confirm_clear_activity = true;
                }
            });

            ui.separator();
            ui.heading(tr!(library_import_export));
            if let Some(dir) = props.exports_dir {
                ui.label(
                    RichText::new(format!(tr!(library_exports_directory), dir.display()))
                        .size(11.5)
                        .color(ui.visuals().weak_text_color()),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr!(library_export_library_json)).clicked() {
                    acts.push(UiAction::ExportLibraryJson);
                }
                if ui.button(tr!(library_export_subscriptions_csv)).clicked() {
                    acts.push(UiAction::ExportSubscriptionsCsv);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut form.import_path_input)
                        .desired_width(280.0)
                        .hint_text(tr!(library_path_to_json_csv_yt_rs_ytm_rs_freetube_takeout)),
                );
                if ui.button(tr!(library_import_file)).clicked()
                    && !form.import_path_input.trim().is_empty()
                {
                    acts.push(UiAction::ImportLibraryFile(
                        form.import_path_input.trim().to_owned(),
                    ));
                }
            });

            ui.separator();
            ui.heading(tr!(library_sqlite_backups_recovery));
            ui.label(
                RichText::new(tr!(
                    library_warning_backup_files_ytdb_contain_your_private_watch_and
                ))
                .size(11.5)
                .color(ui.visuals().warn_fg_color),
            );
            ui.horizontal(|ui| {
                if ui.button(tr!(library_create_backup_now)).clicked() {
                    acts.push(UiAction::CreateBackupNow);
                }
                ui.label(format!(
                    tr!(library_retention_backups),
                    props.global_cfg.backup_retention
                ));
                for r in [5usize, 10, 20] {
                    if ui
                        .selectable_label(props.global_cfg.backup_retention == r, format!("{r}"))
                        .clicked()
                    {
                        acts.push(UiAction::SetBackupRetention(r));
                    }
                }
            });
            for b in props.backups {
                ui.horizontal(|ui| {
                    let kind = if b.auto_created {
                        tr!(library_auto)
                    } else {
                        tr!(library_manual)
                    };
                    ui.label(format!(
                        "{}  |  {:.1} KiB  |  schema v{}  |  [{kind}]",
                        b.file_name,
                        b.bytes as f64 / 1024.0,
                        b.schema_version
                    ));
                    if form.confirm_restore_backup.as_ref() == Some(&b.path) {
                        if ui
                            .button(tr!(library_replace_all_profiles_from_backup))
                            .clicked()
                        {
                            acts.push(UiAction::RestoreBackupFile(b.path.clone()));
                            form.confirm_restore_backup = None;
                        }
                        if ui.button(tr!(library_cancel)).clicked() {
                            form.confirm_restore_backup = None;
                        }
                    } else if ui.small_button(tr!(library_restore)).clicked() {
                        form.confirm_restore_backup = Some(b.path.clone());
                    }
                    if ui.small_button(tr!(library_delete)).clicked() {
                        acts.push(UiAction::DeleteBackupFile(b.file_name.clone()));
                    }
                });
            }
        });
}

fn appearance(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    use crate::storage::global::Scheme;
    let mut prefs = props.global_cfg.appearance;
    ui.heading("Theme");
    ui.horizontal_wrapped(|ui| {
        for (value, label) in [
            (Scheme::System, "Follow system"),
            (Scheme::Light, "Light"),
            (Scheme::Dark, "Dark"),
            (Scheme::Black, "Black"),
        ] {
            ui.selectable_value(&mut prefs, value, label);
        }
    });
    let mut reduced = props.global_cfg.desktop.reduced_motion;
    if ui.checkbox(&mut reduced, "Reduce motion").changed() {
        acts.push(UiAction::SetReducedMotion(reduced));
    }
    if ui.button("Reset appearance").clicked() {
        if reduced {
            acts.push(UiAction::SetReducedMotion(false));
        }
        prefs = Default::default();
    }
    if prefs != props.global_cfg.appearance {
        acts.push(UiAction::Appearance(prefs));
    }
}

const SETTINGS: [(&str, &str); 7] = [
    (
        "Appearance",
        "theme dark light black system reduce motion animations reset",
    ),
    (
        "Window",
        "media controls smtc taskbar tray icon close behavior always on top pip picture wheel volume",
    ),
    (
        "Audio and power",
        "device output background minimize hidden lock display awake",
    ),
    (
        "Notifications",
        "subscription uploads live premieres errors",
    ),
    (
        "Integrations",
        "single instance startup login launch tray discord protocol links",
    ),
    ("Shortcuts", "keyboard keys global hotkeys rebind reset"),
    (
        "About and updates",
        "version diagnostics export logs safe mode channel release",
    ),
];

fn settings_match(index: usize, query: &str) -> bool {
    let (label, keywords) = SETTINGS[index];
    let label = label.to_ascii_lowercase();
    query
        .split_whitespace()
        .all(|term| label.contains(term) || keywords.contains(term))
}

fn draw_desktop_section(
    ui: &mut Ui,
    props: &LibraryPageProps<'_>,
    search: &mut String,
    acts: &mut Vec<UiAction>,
) {
    let id = ui.scope_id().with("settings-section");
    let mut section = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(search)
                .hint_text("Find a settings category")
                .desired_width(245.0),
        );
        if !search.is_empty() && ui.button("Clear").clicked() {
            search.clear();
        }
    });
    let query = search.trim().to_ascii_lowercase();
    if !settings_match(section, &query) {
        let Some(first) = (0..SETTINGS.len()).find(|&i| settings_match(i, &query)) else {
            ui.weak("No matching category. Try another word or clear the search.");
            return;
        };
        section = first;
    }
    ui.horizontal_wrapped(|ui| {
        for (i, (label, _)) in SETTINGS.iter().enumerate() {
            if query.is_empty() || settings_match(i, &query) {
                ui.selectable_value(&mut section, i, *label);
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, section));
    ui.add_space(8.0);
    ScrollArea::vertical()
        .id_salt(("lib-desktop-scroll", section))
        .show(ui, |ui| match section {
            0 => appearance(ui, props, acts),
            1 => window_options(ui, props, acts),
            2 => power_options(ui, props, acts),
            3 => notifications(ui, props, acts),
            4 => integrations(ui, props, acts),
            5 => shortcuts(ui, props, acts),
            _ => about(ui, props, acts),
        });
}

fn window_options(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let d = &props.global_cfg.desktop;
    let caps = props.desktop_caps;
    ui.heading("Desktop integrations");
    if !caps.windows_shell {
        ui.weak("Some desktop integrations require Windows.");
    }
    ui.horizontal_wrapped(|ui| {
                let mut smtc = d.smtc_enabled;
                if ui
                    .add_enabled(
                        caps.smtc,
                        egui::Checkbox::new(&mut smtc, "OS Media Controls (Windows SMTC)"),
                    )
                    .on_hover_text(
                        "Expose title/channel/play-pause/next/prev to Windows media flyout & headset keys; suppressed in Private Session",
                    )
                    .changed()
                {
                    acts.push(UiAction::SetSmtcEnabled(smtc));
                }

                let mut tb = d.taskbar_progress;
                if ui
                    .add_enabled(
                        caps.taskbar,
                        egui::Checkbox::new(&mut tb, "Taskbar Playback Progress"),
                    )
                    .changed()
                {
                    acts.push(UiAction::SetTaskbarProgress(tb));
                }

                let mut tray = d.tray_enabled;
                if ui
                    .add_enabled(
                        caps.tray,
                        egui::Checkbox::new(&mut tray, "System Tray Icon"),
                    )
                    .changed()
                {
                    acts.push(UiAction::SetTrayEnabled(tray));
                }
            });

    egui::ComboBox::from_label("When closing the window")
        .selected_text(d.close_behavior.label())
        .show_ui(ui, |ui| {
            for behavior in CloseBehavior::ALL {
                let enabled =
                    behavior != CloseBehavior::MinimizeToTray || (d.tray_enabled && caps.tray);
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::selectable(d.close_behavior == behavior, behavior.label()),
                    )
                    .clicked()
                {
                    acts.push(UiAction::SetCloseBehavior(behavior));
                }
            }
        });

    ui.horizontal_wrapped(|ui| {
        let mut on_top = props.always_on_top;
        if ui
            .checkbox(&mut on_top, "Main Window Always on Top")
            .changed()
        {
            acts.push(UiAction::ToggleAlwaysOnTop);
        }
        let mut pip_top = d.pip_always_on_top;
        if ui
            .checkbox(&mut pip_top, "Picture-in-Picture Always on Top")
            .changed()
        {
            acts.push(UiAction::SetPipAlwaysOnTop(pip_top));
        }
        let mut wheel = d.scroll_wheel_volume;
        if ui
            .checkbox(&mut wheel, "Mouse Wheel Adjusts Volume Over Video")
            .changed()
        {
            acts.push(UiAction::SetScrollWheelVolume(wheel));
        }
    });
}

fn power_options(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let d = &props.global_cfg.desktop;
    let caps = props.desktop_caps;
    ui.heading("Audio and power");
    ui.horizontal_wrapped(|ui| {
        let mut audio_only = props.audio_only;
        if ui
            .checkbox(
                &mut audio_only,
                "Audio-Only Mode (downloads audio stream only; vid=no)",
            )
            .changed()
        {
            acts.push(UiAction::ToggleAudioOnly);
        }
        let mut bg = props.background_playback;
        if ui
            .checkbox(&mut bg, "Continue Audio When Minimized / Hidden")
            .changed()
        {
            acts.push(UiAction::SetBackgroundPlayback(bg));
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.label("Preferred Audio Output Device:");
        ui.menu_button(
            props
                .audio_devices
                .iter()
                .find(|dev| dev.name == props.selected_audio_device)
                .map_or(props.selected_audio_device, |dev| dev.description.as_str()),
            |ui| {
                if ui
                    .selectable_label(
                        props.selected_audio_device == "auto",
                        "Autoselect (OS Default)",
                    )
                    .clicked()
                {
                    acts.push(UiAction::SelectAudioDevice("auto".into()));
                    ui.close();
                }
                for dev in props.audio_devices {
                    if ui
                        .selectable_label(props.selected_audio_device == dev.name, &dev.description)
                        .clicked()
                    {
                        acts.push(UiAction::SelectAudioDevice(dev.name.clone()));
                        ui.close();
                    }
                }
            },
        );
        if ui.button("Refresh Audio Devices").clicked() {
            acts.push(UiAction::RefreshAudioDevices);
        }
    });

    ui.horizontal_wrapped(|ui| {
        let mut awake = d.keep_display_awake;
        if ui
            .add_enabled(
                caps.keep_awake,
                egui::Checkbox::new(&mut awake, "Keep Display Awake During Video Playback"),
            )
            .on_hover_text("Automatically released when paused, stopped, or in audio-only mode")
            .changed()
        {
            acts.push(UiAction::SetKeepDisplayAwake(awake));
        }
        let mut lock_pause = d.pause_on_screen_lock;
        if ui
            .add_enabled(
                caps.windows_shell,
                egui::Checkbox::new(&mut lock_pause, "Pause Video on Screen Lock"),
            )
            .changed()
        {
            acts.push(UiAction::SetPauseOnScreenLock(lock_pause));
        }
    });
}

fn notifications(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let d = &props.global_cfg.desktop;
    let caps = props.desktop_caps;
    ui.heading("Notifications");
    ui.label(
        RichText::new("All notifications are suppressed automatically during Private Session.")
            .size(11.5)
            .color(ui.visuals().weak_text_color()),
    );
    ui.horizontal_wrapped(|ui| {
        let mut notif = d.notifications_enabled;
        if ui
            .add_enabled(
                caps.notifications,
                egui::Checkbox::new(&mut notif, "Enable Desktop Notifications"),
            )
            .changed()
        {
            acts.push(UiAction::SetNotificationsEnabled(notif));
        }
        let mut up = d.notify_new_uploads;
        if ui
            .add_enabled(
                caps.notifications && d.notifications_enabled,
                egui::Checkbox::new(&mut up, "New Subscription Uploads"),
            )
            .changed()
        {
            acts.push(UiAction::SetNotifyNewUploads(up));
        }
        let mut live = d.notify_live_premieres;
        if ui
            .add_enabled(
                caps.notifications && d.notifications_enabled,
                egui::Checkbox::new(&mut live, "Live / Premieres"),
            )
            .changed()
        {
            acts.push(UiAction::SetNotifyLivePremieres(live));
        }
        let mut err = d.notify_background_errors;
        if ui
            .add_enabled(
                caps.notifications && d.notifications_enabled,
                egui::Checkbox::new(&mut err, "Background Playback Errors"),
            )
            .changed()
        {
            acts.push(UiAction::SetNotifyBackgroundErrors(err));
        }
    });
}

fn integrations(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let d = &props.global_cfg.desktop;
    let caps = props.desktop_caps;
    ui.heading("Optional integrations");
    ui.horizontal_wrapped(|ui| {
        let mut single = d.single_instance;
        if ui
            .checkbox(
                &mut single,
                "Single-Instance Mode (forward CLI/links to running window)",
            )
            .changed()
        {
            acts.push(UiAction::SetSingleInstance(single));
        }
    });
    ui.horizontal_wrapped(|ui| {
        let mut startup = props.startup_os_enabled;
        if ui
            .add_enabled(
                caps.startup,
                egui::Checkbox::new(&mut startup, "Launch yt-rs at User Login (HKCU Run)"),
            )
            .changed()
        {
            acts.push(UiAction::SetLaunchAtStartup(startup));
        }
        let mut start_min = d.start_minimized;
        if ui
            .add_enabled(
                caps.startup && props.startup_os_enabled,
                egui::Checkbox::new(&mut start_min, "Start Minimized / Tray on Auto-Start"),
            )
            .changed()
        {
            acts.push(UiAction::SetStartMinimized(start_min));
        }
    });
    ui.horizontal_wrapped(|ui| {
                let mut proto = props.protocol_os_registered;
                if ui
                    .add_enabled(
                        caps.protocol,
                        egui::Checkbox::new(&mut proto, "Register yt-rs:// Custom Protocol (HKCU)"),
                    )
                    .on_hover_text(
                        "Registers only yt-rs:// for the current user; never modifies https:// or browser defaults",
                    )
                    .changed()
                {
                    acts.push(UiAction::SetProtocolRegistered(proto));
                }
                let mut rpc = d.discord_rpc_enabled;
                if ui
                    .add_enabled(
                        caps.discord_ipc,
                        egui::Checkbox::new(
                            &mut rpc,
                            "Discord Rich Presence (Local IPC, Off Default)",
                        ),
                    )
                    .on_hover_text(
                        "Disabled by default; automatically cleared during Private Session",
                    )
                    .changed()
                {
                    acts.push(UiAction::SetDiscordRpcEnabled(rpc));
                }
            });
}

fn shortcuts(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    let d = &props.global_cfg.desktop;
    let caps = props.desktop_caps;
    ui.heading("Keyboard Shortcuts");
    ui.horizontal_wrapped(|ui| {
                let mut global_hk = d.global_hotkeys_enabled;
                if ui
                    .add_enabled(
                        caps.global_hotkeys,
                        egui::Checkbox::new(
                            &mut global_hk,
                            "Enable Optional OS Global Hotkeys (Ctrl+Alt+K/N/P, Ctrl+Shift+P/A/T)",
                        ),
                    )
                    .on_hover_text(
                        "Uses Win32 RegisterHotKey (never installs keyboard hooks); media keys work via SMTC without this",
                    )
                    .changed()
                {
                    acts.push(UiAction::SetGlobalHotkeysEnabled(global_hk));
                }
                if ui.button("Reset Shortcuts to Defaults").clicked() {
                    acts.push(UiAction::ResetShortcuts);
                }
            });
    if !props.shortcut_conflicts.is_empty() {
        for (a, b, combo) in props.shortcut_conflicts {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("Shortcut conflict on [{combo}]: {a} and {b}"),
            );
        }
    }
    if let Some(reb) = props.rebinding_action_id {
        ui.colored_label(
            ui.visuals().hyperlink_color,
            format!("Listening for new key combination for '{reb}'... (Press Esc to cancel)"),
        );
    }
    egui::Grid::new("shortcuts-grid")
        .striped(true)
        .num_columns(3)
        .spacing([14.0, 4.0])
        .show(ui, |ui| {
            ui.strong("Action");
            ui.strong("Shortcut");
            ui.strong("");
            ui.end_row();
            for (id, label, combo) in props.shortcuts {
                ui.label(label);
                ui.monospace(combo);
                let is_rebinding = props.rebinding_action_id == Some(id.as_str());
                if ui
                    .small_button(if is_rebinding {
                        "Press key..."
                    } else {
                        "Rebind"
                    })
                    .clicked()
                {
                    acts.push(UiAction::BeginShortcutRebind(id.clone()));
                }
                ui.end_row();
            }
        });
}

fn about(ui: &mut Ui, props: &LibraryPageProps<'_>, acts: &mut Vec<UiAction>) {
    ui.heading("About, Diagnostics & Updates");
    ui.label(crate::platform::version::BuildInfo::current().about_summary());
    ui.label(format!("Storage mode: {}", props.portable_status.label()));
    if let crate::platform::PortableStatus::ReadOnlyFallback { attempted } = props.portable_status {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "Portable path '{}' was read-only; fell back to standard per-user storage.",
                attempted.display()
            ),
        );
    }
    if props.safe_mode {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Safe Mode is active for this session (saved preferences remain untouched).",
        );
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button("Export Sanitized Diagnostics").clicked() {
            acts.push(UiAction::ExportDiagnostics);
        }
        let check_label = if props.checking_updates {
            "Checking Updates..."
        } else {
            "Check for Updates"
        };
        if ui
            .add_enabled(!props.checking_updates, egui::Button::new(check_label))
            .clicked()
        {
            acts.push(UiAction::CheckForUpdates);
        }
        egui::ComboBox::from_id_salt("update-channel-combo")
            .selected_text(format!(
                "Channel: {}",
                props.global_cfg.updates.channel.label()
            ))
            .show_ui(ui, |ui| {
                for ch in crate::platform::updater::UpdateChannel::ALL {
                    if ui
                        .selectable_label(props.global_cfg.updates.channel == ch, ch.label())
                        .clicked()
                    {
                        acts.push(UiAction::SetUpdateChannel(ch));
                    }
                }
            });
        let mut auto_chk = props.global_cfg.updates.auto_check;
        if ui
            .checkbox(&mut auto_chk, "Auto-check signed updates on launch")
            .changed()
        {
            acts.push(UiAction::SetUpdateAutoCheck(auto_chk));
        }
    });
    if let Some(status) = props.update_status {
        ui.label(
            RichText::new(status)
                .size(11.5)
                .color(ui.visuals().weak_text_color()),
        );
    } else if !props.global_cfg.updates.is_configured() {
        ui.label(
                    RichText::new(
                        "Updates: manual/unconfigured (no signed release endpoint configured for this build).",
                    )
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
                );
    }
}

#[test]
fn settings_search_matches_category_and_option_together() {
    assert!(settings_match(0, "appearance motion"));
    assert!(settings_match(4, "discord"));
    assert!(!settings_match(2, "audio discord"));
    assert!((0..SETTINGS.len()).all(|i| settings_match(i, "")));
}

#[cfg(test)]
mod playlist_tests {
    use super::*;
    use crate::platform::PortableStatus;

    fn shape_has_fill(shape: &egui::Shape, fill: Color32) -> bool {
        match shape {
            egui::Shape::Rect(r) => r.fill == fill,
            egui::Shape::Vec(v) => v.iter().any(|s| shape_has_fill(s, fill)),
            _ => false,
        }
    }

    fn base_props<'a>(
        collections: &'a [CollectionSummary],
        items: &'a [CollectionItem],
        watched_ids: &'a HashSet<String>,
        global_cfg: &'a GlobalConfig,
        stats: &'a StorageStats,
        portable: &'a PortableStatus,
    ) -> LibraryPageProps<'a> {
        LibraryPageProps {
            section: LibrarySection::Playlists,
            active_profile_id: 1,
            profiles: &[],
            private_mode: false,
            record_watch_history: true,
            record_search_history: true,
            auto_resume: true,
            ready: true,
            storage_failed: false,
            history_retention_days: None,
            search_history_limit: 50,
            background_playback: true,
            ryd_enabled: false,
            dearrow_enabled: false,
            persist_queue: true,
            autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
            hide_shorts: false,
            hide_watched: false,
            hide_upcoming: false,
            blocked_channels: &[],
            blocked_keywords: &[],
            watched_ids,
            global_cfg,
            history_items: &[],
            history_has_next: false,
            search_history: &[],
            subscriptions: &[],
            sub_feed: &[],
            sub_refreshing: false,
            collections,
            active_collection_id: collections.first().map(|c| c.id),
            collection_items: items,
            collection_has_next: false,
            stats,
            thumb_hit_stats: (0, 0, 0, 0),
            backups: &[],
            exports_dir: None,
            storage_notice: None,
            desktop_caps: PlatformCapabilities::detect(),
            shortcuts: &[],
            shortcut_conflicts: &[],
            rebinding_action_id: None,
            audio_devices: &[],
            selected_audio_device: "",
            always_on_top: false,
            audio_only: false,
            startup_os_enabled: false,
            protocol_os_registered: false,
            safe_mode: false,
            portable_status: portable,
            update_status: None,
            checking_updates: false,
        }
    }

    #[test]
    fn playlist_layout_tokens_and_responsive_helpers_match_spec() {
        assert_eq!(design::PLAYLIST_CARD_RADIUS, 12.0);
        assert_eq!(design::PLAYLIST_ROW_THUMB_W, 112.0);
        assert_eq!(design::PLAYLIST_ROW_THUMB_H, 63.0);
        assert_eq!(design::PLAYLIST_ROW_MIN_H, 80.0);
        assert_eq!(design::PLAYLIST_BUTTON_H, 36.0);
        assert_eq!(design::PLAYLIST_TITLE_SIZE, 14.0);
        assert_eq!(design::SHELL_POPUP_ANIM_SECS, 0.15);
        assert_eq!(
            design::shell_popup_bg(),
            Color32::from_rgba_unmultiplied(8, 8, 8, 240)
        );
        assert_eq!(playlist_summary_width(1280.0), 300.0);
        assert!((playlist_summary_width(920.0) - 248.4).abs() < 0.01);
        assert_eq!(playlist_summary_width(600.0), 238.0);
        let (cols_wide, _) = playlist_grid_columns(1200.0);
        assert!(cols_wide >= 4);
        let (cols_narrow, cw) = playlist_grid_columns(180.0);
        assert_eq!(cols_narrow, 1);
        assert!(cw >= 120.0);
        assert_eq!(design::PLAYLIST_DETAIL_ROW_TITLE_SIZE, 16.0);
        assert_eq!(design::PLAYLIST_DETAIL_ROW_META_SIZE, 13.0);
        assert_eq!(design::PLAYLIST_DETAIL_ROW_TEXT_GAP, 16.0);
        assert_eq!(
            design::playlist_detail_row_metrics(900.0),
            (124.0, 192.0, 108.0)
        );
        assert_eq!(
            design::playlist_detail_row_metrics(600.0),
            (106.0, 160.0, 90.0)
        );
        assert_eq!(
            design::playlist_detail_row_metrics(599.0),
            (80.0, 112.0, 63.0)
        );
    }

    #[test]
    fn playlist_grid_renders_menu_with_rgba_8_8_8_240_and_gates_delete_behind_confirm() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let collections = vec![CollectionSummary {
            id: 42,
            kind: CollectionKind::Playlist,
            name: "Scenic trips".to_owned(),
            item_count: 3,
            updated_at: 0,
            cover_thumb_url: String::new(),
        }];
        let items = vec![];
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let props = base_props(&collections, &items, &watched, &cfg, &stats, &portable);
        let mut form = LibraryFormState::default();
        let ctx = egui::Context::default();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let card_ctx = CardViewCtx {
            playlists: &collections,
            watched_ids: &watched,
            signed_in: false,
            remote_playlist_id: None,
        };

        // Pre-open the playlist context menu to verify RGBA(8,8,8,240) rendering.
        ctx.data_mut(|d| {
            d.insert_temp(
                playlist_state_id(),
                PlaylistViewState {
                    detail_id: None,
                    open_menu: Some(PlaylistMenuState {
                        anchor: Rect::from_min_size(egui::pos2(300.0, 200.0), vec2(32.0, 32.0)),
                        opened_at: 0.0,
                        kind: PlaylistMenuKind::Collection(42),
                    }),
                    dialog: None,
                    pending_create_ids: None,
                },
            );
        });
        let mut acts = Vec::new();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        // egui::Area runs a hidden sizing pass on the first frame an area appears.
        let mut sizing = ctx.run_ui(raw.clone(), |ui| {
            library_page(ui, &props, &mut form, &card_ctx, &mut thumbs, &mut acts);
        });
        sizing.textures_delta.clear();
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            library_page(ui, &props, &mut form, &card_ctx, &mut thumbs, &mut acts);
        });
        out.textures_delta.clear();
        assert!(
            out.shapes
                .iter()
                .any(|s| shape_has_fill(&s.shape, design::shell_popup_bg())),
            "expected near-black RGBA(8,8,8,240) playlist menu"
        );
        assert!(
            !acts
                .iter()
                .any(|a| matches!(a, UiAction::DeletePlaylist(_))),
            "delete must not fire without confirmation"
        );

        // Pre-open the Delete confirmation dialog and verify RGBA(8,8,8,240) modal & no auto-delete.
        ctx.data_mut(|d| {
            d.insert_temp(
                playlist_state_id(),
                PlaylistViewState {
                    detail_id: None,
                    open_menu: None,
                    dialog: Some(PlaylistDialogState {
                        opened_at: 0.0,
                        focus_requested: true,
                        input: String::new(),
                        error: None,
                        kind: PlaylistDialogKind::Delete {
                            id: 42,
                            name: "Scenic trips".to_owned(),
                        },
                    }),
                    pending_create_ids: None,
                },
            );
        });
        acts.clear();
        let mut sizing2 = ctx.run_ui(raw.clone(), |ui| {
            library_page(ui, &props, &mut form, &card_ctx, &mut thumbs, &mut acts);
        });
        sizing2.textures_delta.clear();
        let mut out2 = ctx.run_ui(raw, |ui| {
            library_page(ui, &props, &mut form, &card_ctx, &mut thumbs, &mut acts);
        });
        out2.textures_delta.clear();
        assert!(
            out2.shapes
                .iter()
                .any(|s| shape_has_fill(&s.shape, design::shell_popup_bg())),
            "expected near-black RGBA(8,8,8,240) delete confirmation modal"
        );
        assert!(
            !acts
                .iter()
                .any(|a| matches!(a, UiAction::DeletePlaylist(_))),
            "delete must wait for explicit confirm click"
        );
    }

    #[test]
    fn playlist_detail_renders_summary_rows_and_preserves_pagination() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let collections = vec![CollectionSummary {
            id: 7,
            kind: CollectionKind::Playlist,
            name: "Rust & programming".to_owned(),
            item_count: 250,
            updated_at: 0,
            cover_thumb_url: String::new(),
        }];
        let items = vec![
            CollectionItem {
                id: 1,
                collection_id: 7,
                video_id: "vid12345678".to_owned(),
                position: 0,
                title: "Build a better developer workspace".to_owned(),
                channel_name: "Studio Byte".to_owned(),
                duration: "15:46".to_owned(),
                thumb_url: String::new(),
                added_at: 0,
            },
            CollectionItem {
                id: 2,
                collection_id: 7,
                video_id: "vid87654321".to_owned(),
                position: 1,
                title: "Designing fast desktop layouts".to_owned(),
                channel_name: "Studio Byte".to_owned(),
                duration: "12:10".to_owned(),
                thumb_url: String::new(),
                added_at: 0,
            },
        ];
        let cfg = GlobalConfig::default();
        let stats = StorageStats::default();
        let portable = PortableStatus::Standard;
        let watched = HashSet::new();
        let mut props = base_props(&collections, &items, &watched, &cfg, &stats, &portable);
        props.collection_has_next = true;
        let mut form = LibraryFormState::default();
        let ctx = egui::Context::default();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let card_ctx = CardViewCtx {
            playlists: &collections,
            watched_ids: &watched,
            signed_in: false,
            remote_playlist_id: None,
        };
        ctx.data_mut(|d| {
            d.insert_temp(
                playlist_state_id(),
                PlaylistViewState {
                    detail_id: Some(7),
                    open_menu: None,
                    dialog: None,
                    pending_create_ids: None,
                },
            );
        });
        let mut acts = Vec::new();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            library_page(ui, &props, &mut form, &card_ctx, &mut thumbs, &mut acts);
        });
        assert!(!out.shapes.is_empty());
        let mut thumb_ys: Vec<f32> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if (r.rect.width() - 192.0).abs() < 0.5
                        && (r.rect.height() - 108.0).abs() < 0.5 =>
                {
                    Some(r.rect.top())
                }
                _ => None,
            })
            .collect();
        thumb_ys.sort_by(f32::total_cmp);
        thumb_ys.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        assert_eq!(
            thumb_ys.len(),
            2,
            "expected two 192x108 thumbnail rects in playlist detail rows at 1280px viewport"
        );
        assert!(
            (thumb_ys[1] - thumb_ys[0] - 127.0).abs() < 0.5,
            "expected 124px row height + 3px gap (127px stride), got {}",
            thumb_ys[1] - thumb_ys[0]
        );
        out.textures_delta.clear();
    }
}
