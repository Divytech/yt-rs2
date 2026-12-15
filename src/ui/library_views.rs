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

    match props.section {
        LibrarySection::History => draw_history_section(ui, props, form, thumbs, acts),
        LibrarySection::Subscriptions => {
            draw_subscriptions_section(ui, props, form, card_ctx, thumbs, acts)
        }
        LibrarySection::Playlists | LibrarySection::WatchLater | LibrarySection::Favorites => {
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
