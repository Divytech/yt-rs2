mod components;
mod design;
mod icons;
pub(crate) mod motion;
mod shell;
mod sidebar;
mod timeline;
pub use design::{
    ACCOUNT_AVATAR_SIZE, MORPH_BACK_CARD_SECS, MORPH_SECS, MORPH_THUMB_XFADE_SECS,
    appear_on_change, install as install_design, morph_controls_alpha, morph_progress,
};
pub use shell::{NavBarProps, last_header_chrome_map_id, nav_bar};
mod collections;
// Google account library (Playlists & Liked videos): dedicated account pages.
mod account_library;
mod controls;
mod discovery;
mod downloads;
mod guest_welcome;
mod helpers;
mod history;
mod home;
mod library_views;
mod offline;
mod pages;
mod pip;
mod region_settings;
mod shorts;
mod storage;
mod subscriptions;

pub use account_library::{
    AccountLikedPageProps, AccountPlaylistCandidate, AccountPlaylistMenuCtx,
    AccountPlaylistsPageProps, account_liked_page, account_playlists_page,
    clear_account_playlist_dialogs,
};
pub use components::CardViewCtx;
pub use controls::RepliesView;
pub use discovery::{QueuePageProps, browse_controls, queue_page, remote_page, search_filter};
pub use downloads::{
    DownloadsPageProps, clear_download_dialogs, draw_download_dialog, draw_download_notice_toast,
};
pub use helpers::{LibraryFormState, LibrarySection, UiAction, fmt_time};
pub use home::{
    HomeFeedProps, draw_category_feed_page as category_feed_page,
    draw_home_feed_page as home_feed_page,
};
pub use library_views::{LibraryPageProps, library_page};
pub use offline::{
    OFFLINE_RETRY_SECS, OfflineAction, OfflineUiState, draw_offline_view,
    format_checked_label as format_offline_checked_label,
};
pub(crate) use pages::watch_comments_collapsed_id;
pub use pages::{
    SearchPageProps, ViewportFx, WatchPageProps, account_history_page, account_subscriptions_page,
    account_watch_later_page, audio_mini_card_rect, audio_mini_player_window, feed_page,
    fullscreen_watch_page, mini_player_bar, mini_player_window, search_page, video_mini_card_rect,
    watch_page,
};
pub use pip::{
    PIP_MIN_WIDTH, PipRenderProps, PipUiState, apply_native_rounded_corners, draw_pip_ui,
    enforce_pip_aspect, pip_aspect_ratio, sync_pip_aspect_lock,
};
pub(crate) use shorts::cover_uv;
pub use shorts::{
    ShortsFeedStatus, ShortsPageProps, ShortsSession, ShortsSnapshot, close_shorts_popup,
    shorts_any_popup_open, shorts_feed_state_view, shorts_page,
};
// FP4.4.1: re-exported for the regression tests only (the display gate itself is
// exercised through `paint_telemetry_line`; the bin target never imports it directly).
#[cfg(test)]
pub use design::motion;
#[cfg(test)]
pub use pages::audio_loss_indicated;

#[cfg(test)]
mod tests {
    use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    use super::UiAction;
    use super::audio_loss_indicated;
    use super::components::{chapters_bar, paint_caption_overlay, video_grid};
    use super::controls::watch_controls;
    use super::helpers::{WatchControls, fit_aspect, fmt_time};
    use crate::api::{CaptionTrack, Chapter, VideoCard};
    use crate::mpv::{PlaybackStatus, ToneMapping};
    use crate::streams::net::{BufferProfile, PowerMode};
    use crate::streams::quality::QualityMode;

    fn center_for_label(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
        out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes.iter().find_map(|(_, n)| {
                (n.label() == Some(label)).then_some(n.bounds()?).map(|b| {
                    pos2(
                        (b.x0 as f32 + b.x1 as f32) * 0.5,
                        (b.y0 as f32 + b.y1 as f32) * 0.5,
                    )
                })
            })
        })
    }

    fn collect_labels(out: &egui::FullOutput, map: &mut std::collections::HashMap<String, Pos2>) {
        if let Some(u) = &out.platform_output.accesskit_update {
            for (_, n) in &u.nodes {
                if let (Some(label), Some(b)) = (n.label(), n.bounds()) {
                    map.insert(
                        label.to_owned(),
                        pos2(
                            (b.x0 as f32 + b.x1 as f32) * 0.5,
                            (b.y0 as f32 + b.y1 as f32) * 0.5,
                        ),
                    );
                }
            }
        }
    }

    fn click_pos_map(
        ctx: &egui::Context,
        pos: Pos2,
        mut draw: impl FnMut(&mut egui::Ui),
    ) -> std::collections::HashMap<String, Pos2> {
        let mut labels = std::collections::HashMap::new();
        for events in [
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            vec![Event::PointerMoved(pos)],
        ] {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, &mut draw);
            out.textures_delta.clear();
            collect_labels(&out, &mut labels);
        }
        labels
    }

    fn click_pos(ctx: &egui::Context, pos: Pos2, draw: impl FnMut(&mut egui::Ui)) {
        let _ = click_pos_map(ctx, pos, draw);
    }

    #[test]
    fn formats_timestamps_and_aspect_fits_letterboxed() {
        assert_eq!(fmt_time(0.0), "00:00");
        assert_eq!(fmt_time(149.4), "02:29");
        assert_eq!(fmt_time(3665.0), "1:01:05");
        assert_eq!(
            fit_aspect(vec2(1000.0, 1000.0), 1920, 1080),
            vec2(1000.0, 562.5)
        );
        assert_eq!(
            fit_aspect(vec2(1920.0, 540.0), 1920, 1080),
            vec2(960.0, 540.0)
        );
    }

    #[test]
    fn card_click_with_cached_thumbnail_emits_shared_element_morph() {
        let ctx = egui::Context::default();
        let cards = vec![VideoCard {
            id: "5C_HPTJg5ek".into(),
            title: "Rust in 100 Seconds".into(),
            channel: "Fireship".into(),
            meta: "2.7M views".into(),
            duration: "02:29".into(),
            thumbnail_url: "https://i.ytimg.com/vi/5C_HPTJg5ek/mqdefault.jpg".into(),
            ..Default::default()
        }];
        let mut acts = Vec::new();
        // Establish the layout first: egui hit-tests pointer events against
        // the previous frame's widget rects.
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| video_grid(ui, &cards, None, &mut acts));
        out.textures_delta.clear();
        click_pos(&ctx, pos2(120.0, 80.0), |ui| {
            video_grid(ui, &cards, None, &mut acts)
        });
        match acts.as_slice() {
            [
                UiAction::OpenWatchMorph {
                    id,
                    thumb_url,
                    from,
                },
            ] => {
                assert_eq!(id, "5C_HPTJg5ek");
                assert_eq!(
                    thumb_url,
                    "https://i.ytimg.com/vi/5C_HPTJg5ek/mqdefault.jpg"
                );
                // Morph source rect is the clicked card's thumbnail near the
                // grid origin, not the full-card or viewport rect.
                assert!(
                    from.width() > 100.0 && from.height() > 50.0,
                    "from={from:?}"
                );
                assert!(from.min.x >= 0.0 && from.min.y >= 0.0, "from={from:?}");
            }
            other => panic!("expected OpenWatchMorph, got {other:?}"),
        }
    }

    #[test]
    fn mini_player_window_click_and_controls_emit_actions() {
        use super::mini_player_window;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let status = PlaybackStatus {
            duration: 150.0,
            time_pos: 30.0,
            seekable: true,
            ..Default::default()
        };
        let mut acts = Vec::new();
        let mut video_size = [0i32; 2];
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
            ..Default::default()
        };
        let draw = |ui: &mut egui::Ui, acts: &mut Vec<UiAction>, video_size: &mut [i32; 2]| {
            mini_player_window(
                ui.ctx(),
                Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0)),
                "Test title",
                "Test channel",
                None,
                1.0,
                video_size,
                &status,
                false,
                false,
                acts,
            )
        };
        let mut ak_bounds = std::collections::HashMap::new();
        let mut capture_ak = |out: &egui::FullOutput| {
            if let Some(u) = &out.platform_output.accesskit_update {
                for (_, n) in &u.nodes {
                    if let (Some(label), Some(b)) = (n.label(), n.bounds()) {
                        ak_bounds.insert(label.to_owned(), b);
                    }
                }
            }
        };
        let mut warmup = ctx.run_ui(raw.clone(), |ui| draw(ui, &mut acts, &mut video_size));
        capture_ak(&warmup);
        warmup.textures_delta.clear();
        let mut out = ctx.run_ui(raw, |ui| draw(ui, &mut acts, &mut video_size));
        capture_ak(&out);
        out.textures_delta.clear();
        let close_bounds = *ak_bounds
            .get("Close mini player")
            .expect("mini-player close bounds missing");
        let mute_bounds = *ak_bounds
            .get("Mute")
            .expect("mini-player mute bounds missing");
        assert!(
            mute_bounds.x1 <= close_bounds.x0,
            "mute ({mute_bounds:?}) must not overlap close ({close_bounds:?})"
        );
        // Title and channel must actually render completely inside the viewport bounds.
        let find_text_bottom = |needle: &str| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == needle => {
                    Some((t.pos.y, t.pos.y + t.galley.size().y))
                }
                _ => None,
            })
        };
        let (title_y0, title_y1) =
            find_text_bottom("Test title").expect("mini-player title not rendered");
        let (chan_y0, chan_y1) =
            find_text_bottom("Test channel").expect("mini-player channel not rendered");
        assert!(
            title_y0 >= 0.0 && title_y1 <= 700.0 && chan_y0 >= title_y1 && chan_y1 <= 700.0,
            "metadata clipped or overlapping: title=({title_y0},{title_y1}) chan=({chan_y0},{chan_y1})"
        );
        let close_center = pos2(
            (close_bounds.x0 as f32 + close_bounds.x1 as f32) * 0.5,
            (close_bounds.y0 as f32 + close_bounds.y1 as f32) * 0.5,
        );
        // The video surface (stage, away from the overlay buttons) toggles pause.
        let stage_point = pos2(close_center.x - 200.0, close_center.y + 30.0);
        click_pos(&ctx, stage_point, |ui| draw(ui, &mut acts, &mut video_size));
        assert!(
            acts.contains(&UiAction::TogglePause),
            "stage click must toggle pause: {acts:?}"
        );
        // The mini-player renders at live-video aspect: the render target is
        // derived from the 340x191 stage, not zero.
        assert!(video_size[0] > 0 && video_size[1] > 0, "{video_size:?}");
        acts.clear();
        // The center play/pause pill toggles pause.
        let play_center = center_for_label(&out, "Pause").expect("pause pill missing");
        click_pos(&ctx, play_center, |ui| draw(ui, &mut acts, &mut video_size));
        assert!(
            acts.contains(&UiAction::TogglePause),
            "pause pill must toggle pause: {acts:?}"
        );
        acts.clear();
        // Close stops playback.
        click_pos(&ctx, close_center, |ui| {
            draw(ui, &mut acts, &mut video_size)
        });
        assert!(acts.contains(&UiAction::CloseMini), "{acts:?}");
    }

    #[test]
    fn mini_player_window_expand_emits_return_morph_from_stage() {
        use super::mini_player_window;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let status = PlaybackStatus::default();
        let mut acts = Vec::new();
        let mut video_size = [0i32; 2];
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
            ..Default::default()
        };
        let mut draw = |ui: &mut egui::Ui| {
            mini_player_window(
                ui.ctx(),
                Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0)),
                "Test title",
                "Test channel",
                None,
                1.0,
                &mut video_size,
                &status,
                false,
                false,
                &mut acts,
            )
        };
        let mut warmup = ctx.run_ui(raw.clone(), |ui| draw(ui));
        warmup.textures_delta.clear();
        let mut out = ctx.run_ui(raw, |ui| draw(ui));
        out.textures_delta.clear();
        let expand_center =
            center_for_label(&out, "Expand").expect("mini-player expand button missing");
        click_pos(&ctx, expand_center, |ui| draw(ui));
        match acts.as_slice() {
            [UiAction::ReturnToWatchMorph { from }] => {
                // Source rect is the mini-player video stage in the
                // bottom-right corner (HTML reference geometry).
                assert!(from.right() > 500.0, "from={from:?}");
                assert!(from.bottom() > 400.0, "from={from:?}");
                assert!(
                    from.width() > 200.0 && from.height() > 100.0,
                    "from={from:?}"
                );
            }
            other => panic!("expected ReturnToWatchMorph, got {other:?}"),
        }
    }

    #[test]
    fn mini_player_snaps_to_all_four_corners_and_resizes_locked_aspect() {
        use super::mini_player_window;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let bounds = Rect::from_min_size(pos2(200.0, 60.0), vec2(1000.0, 660.0));
        let status = PlaybackStatus {
            width: 1920,
            height: 1080,
            duration: 120.0,
            time_pos: 20.0,
            seekable: true,
            ..Default::default()
        };
        let mut video_size = [0i32; 2];
        let mut acts = Vec::new();
        let run_step = |events: Vec<Event>, video_size: &mut [i32; 2], acts: &mut Vec<UiAction>| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 720.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                mini_player_window(
                    ui.ctx(),
                    bounds,
                    "Sample",
                    "Channel",
                    None,
                    1.0,
                    video_size,
                    &status,
                    false,
                    false,
                    acts,
                );
            });
            out.textures_delta.clear();
            out
        };
        let _ = run_step(vec![], &mut video_size, &mut acts);
        let init_out = run_step(vec![], &mut video_size, &mut acts);
        let init_expand = center_for_label(&init_out, "Expand").unwrap();

        // Drag from stage area to top-left corner and release -> snaps to TopLeft.
        let drag_from = pos2(init_expand.x + 80.0, init_expand.y + 80.0);
        let drag_to = pos2(bounds.left() + 80.0, bounds.top() + 80.0);
        let _ = run_step(
            vec![
                Event::PointerMoved(drag_from),
                Event::PointerButton {
                    pos: drag_from,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut video_size,
            &mut acts,
        );
        let _ = run_step(
            vec![Event::PointerMoved(drag_to)],
            &mut video_size,
            &mut acts,
        );
        let _ = run_step(
            vec![Event::PointerButton {
                pos: drag_to,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            &mut video_size,
            &mut acts,
        );
        let tl_out = run_step(vec![], &mut video_size, &mut acts);
        let tl_expand = center_for_label(&tl_out, "Expand").unwrap();
        assert!(
            tl_expand.x < bounds.center().x && tl_expand.y < bounds.center().y,
            "expected TopLeft snap, got expand={tl_expand:?}"
        );
        assert!(tl_expand.x >= bounds.left() && tl_expand.y >= bounds.top());

        // Resize from the inner bottom-right grip (when docked TopLeft) and verify 16:9 lock.
        let before_w = video_size[0];
        let grip = pos2(
            bounds.left() + 16.0 + 340.0 - 8.0,
            bounds.top() + 16.0 + 191.0 + 48.0 - 8.0,
        );
        let wider = pos2(grip.x + 140.0, grip.y + 20.0);
        let _ = run_step(
            vec![
                Event::PointerMoved(grip),
                Event::PointerButton {
                    pos: grip,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut video_size,
            &mut acts,
        );
        let _ = run_step(vec![Event::PointerMoved(wider)], &mut video_size, &mut acts);
        let _ = run_step(
            vec![Event::PointerButton {
                pos: wider,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            &mut video_size,
            &mut acts,
        );
        let _ = run_step(vec![], &mut video_size, &mut acts);
        assert!(
            video_size[0] > before_w + 100,
            "expected resize wider, before={before_w} after={}",
            video_size[0]
        );
        let ratio = video_size[0] as f32 / video_size[1] as f32;
        assert!(
            (ratio - 16.0 / 9.0).abs() < 0.05,
            "expected locked 16:9 aspect, got {ratio} ({video_size:?})"
        );
        assert!(
            acts.is_empty(),
            "drag/resize must not emit click actions: {acts:?}"
        );
    }

    #[test]
    fn mini_player_overlay_icons_show_on_hover_and_hide_after_one_second() {
        use super::mini_player_window;
        let ctx = egui::Context::default();
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let status = PlaybackStatus {
            width: 1920,
            height: 1080,
            duration: 120.0,
            time_pos: 20.0,
            seekable: true,
            ..Default::default()
        };
        let mut video_size = [0i32; 2];
        let mut acts = Vec::new();
        let run_at =
            |time: f64, events: Vec<Event>, video_size: &mut [i32; 2], acts: &mut Vec<UiAction>| {
                let raw = RawInput {
                    screen_rect: Some(bounds),
                    time: Some(time),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    mini_player_window(
                        ui.ctx(),
                        bounds,
                        "Sample",
                        "Channel",
                        None,
                        1.0,
                        video_size,
                        &status,
                        false,
                        false,
                        acts,
                    );
                });
                out.textures_delta.clear();
                out.shapes
                    .into_iter()
                    .filter_map(|s| match s.shape {
                        egui::Shape::Circle(c)
                            if c.fill.a() > 0
                                && ((c.radius - 14.0).abs() < 0.1
                                    || (c.radius - 22.0).abs() < 0.1) =>
                        {
                            Some((c.radius, c.fill))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };

        // Hidden before hovering.
        let _ = run_at(0.0, vec![], &mut video_size, &mut acts);
        let before = run_at(0.05, vec![], &mut video_size, &mut acts);
        assert!(
            before.is_empty(),
            "icons must be hidden before hover: {before:?}"
        );

        // Visible with slightly translucent dark backgrounds while hovering.
        let inside = pos2(720.0, 540.0);
        let hovered = run_at(
            0.10,
            vec![Event::PointerMoved(inside)],
            &mut video_size,
            &mut acts,
        );
        assert_eq!(
            hovered.len(),
            5,
            "expected 5 overlay icon circles (Expand, Audio-Only, Mute, Close, Pause): {hovered:?}"
        );
        for (r, fill) in &hovered {
            assert!(
                fill.a() > 0 && fill.a() < 160,
                "icon r={r} bg should remain present and translucent, got {fill:?}"
            );
        }

        // Move cursor away: stays visible before 1 s elapses.
        let away = pos2(20.0, 20.0);
        let lingering = run_at(
            0.60,
            vec![Event::PointerMoved(away)],
            &mut video_size,
            &mut acts,
        );
        assert_eq!(
            lingering.len(),
            5,
            "icons must linger for 1 s after cursor leaves: {lingering:?}"
        );

        // Gone after 1 s has elapsed.
        let hidden = run_at(1.15, vec![], &mut video_size, &mut acts);
        assert!(
            hidden.is_empty(),
            "icons must disappear 1 s after cursor leaves: {hidden:?}"
        );
    }

    #[test]
    fn seekbar_color_is_ff0033() {
        assert_eq!(
            super::design::SEEKBAR_COLOR,
            egui::Color32::from_rgb(0xFF, 0x00, 0x33)
        );
    }

    #[test]
    fn video_mini_player_audio_only_button_sits_beside_mute_without_overlap() {
        use super::mini_player_window;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let status = PlaybackStatus {
            duration: 150.0,
            time_pos: 30.0,
            seekable: true,
            ..Default::default()
        };
        let mut acts = Vec::new();
        let mut video_size = [0i32; 2];
        let raw = RawInput {
            screen_rect: Some(bounds),
            ..Default::default()
        };
        let mut ak_bounds = std::collections::HashMap::new();
        let mut capture_ak = |out: &egui::FullOutput| {
            if let Some(u) = &out.platform_output.accesskit_update {
                for (_, n) in &u.nodes {
                    if let (Some(label), Some(b)) = (n.label(), n.bounds()) {
                        ak_bounds.insert(label.to_owned(), b);
                    }
                }
            }
        };
        let mut w = ctx.run_ui(raw.clone(), |ui| {
            mini_player_window(
                ui.ctx(),
                bounds,
                "Test title",
                "Test channel",
                None,
                1.0,
                &mut video_size,
                &status,
                false,
                false,
                &mut acts,
            );
        });
        capture_ak(&w);
        w.textures_delta.clear();
        let mut out = ctx.run_ui(raw, |ui| {
            mini_player_window(
                ui.ctx(),
                bounds,
                "Test title",
                "Test channel",
                None,
                1.0,
                &mut video_size,
                &status,
                false,
                false,
                &mut acts,
            );
        });
        capture_ak(&out);
        out.textures_delta.clear();
        let audio_b = *ak_bounds
            .get("Audio-Only")
            .expect("Audio-Only button bounds missing");
        let mute_b = *ak_bounds.get("Mute").expect("Mute button bounds missing");
        assert!(
            audio_b.x1 <= mute_b.x0,
            "Audio-Only ({audio_b:?}) must sit left of Mute ({mute_b:?}) without overlapping"
        );
        let center = pos2(
            (audio_b.x0 as f32 + audio_b.x1 as f32) * 0.5,
            (audio_b.y0 as f32 + audio_b.y1 as f32) * 0.5,
        );
        click_pos(&ctx, center, |ui| {
            mini_player_window(
                ui.ctx(),
                bounds,
                "Test title",
                "Test channel",
                None,
                1.0,
                &mut video_size,
                &status,
                false,
                false,
                &mut acts,
            );
        });
        assert!(
            acts.contains(&UiAction::ToggleAudioOnly),
            "expected ToggleAudioOnly, got {acts:?}"
        );
    }

    #[test]
    fn audio_mini_player_wall_flip_hover_popover_and_video_toggle() {
        use super::audio_mini_player_window;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs =
            crate::thumbs::ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let status = PlaybackStatus {
            duration: 180.0,
            time_pos: 45.0,
            seekable: true,
            phase: crate::mpv::state::PlaybackPhase::Playing,
            ..Default::default()
        };
        let mut acts = Vec::new();
        let mut ak_bounds = std::collections::HashMap::new();
        let run_at =
            |time: f64,
             events: Vec<Event>,
             thumbs: &mut crate::thumbs::ThumbCache,
             acts: &mut Vec<UiAction>,
             ak_bounds: &mut std::collections::HashMap<String, egui::accesskit::Rect>| {
                ak_bounds.clear();
                let raw = RawInput {
                    screen_rect: Some(bounds),
                    time: Some(time),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    audio_mini_player_window(
                        ui.ctx(),
                        bounds,
                        "aqz-KE-bpKQ",
                        "Big Buck Bunny",
                        "Blender",
                        thumbs,
                        1.0,
                        &status,
                        false,
                        false,
                        acts,
                    );
                });
                out.textures_delta.clear();
                if let Some(u) = &out.platform_output.accesskit_update {
                    for (_, n) in &u.nodes {
                        if let (Some(label), Some(b)) = (n.label(), n.bounds()) {
                            ak_bounds.insert(label.to_owned(), b);
                        }
                    }
                }
                out
            };

        // Warm-up on default Right wall: [CD][metadata] flush to right wall.
        let _ = run_at(0.0, vec![], &mut thumbs, &mut acts, &mut ak_bounds);
        let right_out = run_at(0.05, vec![], &mut thumbs, &mut acts, &mut ak_bounds);
        let title_x_right = right_out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == "Big Buck Bunny" => Some(t.pos.x),
                _ => None,
            })
            .expect("audio mini title missing on right wall");
        let cd_right = *ak_bounds.get("Pause").expect("CD pause control missing");
        assert!(
            (cd_right.x0 as f32) < title_x_right,
            "on Right wall CD ({cd_right:?}) must sit left of title ({title_x_right})"
        );
        // Popover hidden before hover.
        assert!(!ak_bounds.contains_key("Switch to Video mode"));

        // Hover over card -> fluid popover appears with Expand, Video, Mute, Close.
        let card_pt = pos2(850.0, 640.0);
        let _ = run_at(
            0.10,
            vec![Event::PointerMoved(card_pt)],
            &mut thumbs,
            &mut acts,
            &mut ak_bounds,
        );
        let _ = run_at(0.40, vec![], &mut thumbs, &mut acts, &mut ak_bounds);
        let vid_b = *ak_bounds
            .get("Switch to Video mode")
            .expect("popover Video button missing on hover");
        assert!(ak_bounds.contains_key("Expand"));
        assert!(ak_bounds.contains_key("Mute"));
        assert!(ak_bounds.contains_key("Close mini player"));
        let vid_center = pos2(
            (vid_b.x0 as f32 + vid_b.x1 as f32) * 0.5,
            (vid_b.y0 as f32 + vid_b.y1 as f32) * 0.5,
        );
        let _ = run_at(
            0.42,
            vec![
                Event::PointerMoved(vid_center),
                Event::PointerButton {
                    pos: vid_center,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut thumbs,
            &mut acts,
            &mut ak_bounds,
        );
        let _ = run_at(
            0.44,
            vec![Event::PointerButton {
                pos: vid_center,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            &mut thumbs,
            &mut acts,
            &mut ak_bounds,
        );
        assert!(
            acts.contains(&UiAction::ToggleAudioOnly),
            "Video popover icon must emit ToggleAudioOnly: {acts:?}"
        );
        acts.clear();

        // Drag across midpoint to Left wall -> flips to [metadata][CD].
        let drag_from = pos2(860.0, 640.0);
        let drag_to = pos2(120.0, 320.0);
        let _ = run_at(
            0.50,
            vec![
                Event::PointerMoved(drag_from),
                Event::PointerButton {
                    pos: drag_from,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut thumbs,
            &mut acts,
            &mut ak_bounds,
        );
        let _ = run_at(
            0.55,
            vec![Event::PointerMoved(drag_to)],
            &mut thumbs,
            &mut acts,
            &mut ak_bounds,
        );
        let _ = run_at(
            0.60,
            vec![Event::PointerButton {
                pos: drag_to,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            &mut thumbs,
            &mut acts,
            &mut ak_bounds,
        );
        // Settle snap animation and let hover linger expire.
        let mut left_out = run_at(1.80, vec![], &mut thumbs, &mut acts, &mut ak_bounds);
        for step in 1..10 {
            left_out = run_at(
                1.80 + step as f64 * 0.05,
                vec![],
                &mut thumbs,
                &mut acts,
                &mut ak_bounds,
            );
        }
        let title_x_left = left_out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == "Big Buck Bunny" => Some(t.pos.x),
                _ => None,
            })
            .expect("audio mini title missing on left wall");
        let cd_left = *ak_bounds
            .get("Pause")
            .expect("CD pause missing on left wall");
        assert!(
            (cd_left.x0 as f32) > title_x_left,
            "on Left wall CD ({cd_left:?}) must sit right of title ({title_x_left})"
        );
        // Move away and confirm popover hides after 1 s.
        let _ = run_at(
            2.40,
            vec![Event::PointerMoved(pos2(900.0, 100.0))],
            &mut thumbs,
            &mut acts,
            &mut ak_bounds,
        );
        let _ = run_at(3.60, vec![], &mut thumbs, &mut acts, &mut ak_bounds);
        assert!(
            !ak_bounds.contains_key("Switch to Video mode"),
            "popover must hide after 1 s unhovered"
        );
    }

    #[test]
    fn load_more_comments_scrolls_into_view_when_focused() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs =
            crate::thumbs::ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let comments: Vec<crate::api::Comment> = (0..40)
            .map(|i| crate::api::Comment {
                id: format!("c{i}"),
                author: format!("Author {i}"),
                text: format!("Comment number {i}"),
                ..Default::default()
            })
            .collect();
        let expanded = std::collections::HashSet::new();
        let mut heights = Vec::new();
        let mut acts = Vec::new();
        let mut last_offset = 0.0f32;
        let t0 = 100.0f64;
        for frame in 0..10u32 {
            let events = if frame == 2 {
                vec![Event::Key {
                    key: egui::Key::Tab,
                    physical_key: Some(egui::Key::Tab),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]
            } else {
                vec![]
            };
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 300.0))),
                time: Some(t0 + f64::from(frame) * 0.05),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                let scroll = egui::ScrollArea::vertical()
                    .id_salt("comments-scroll")
                    .max_height(220.0)
                    .show(ui, |ui| {
                        super::controls::comments_section(
                            ui,
                            &comments,
                            &[],
                            &expanded,
                            false,
                            true,
                            &mut heights,
                            None,
                            &mut thumbs,
                            &mut acts,
                        );
                    });
                last_offset = scroll.state.clamped_offset().y;
            });
            out.textures_delta.clear();
        }
        assert!(
            last_offset > 0.0,
            "focusing Load more comments must scroll it into view, offset={last_offset}"
        );
        assert!(acts.is_empty(), "focus-only run must not click: {acts:?}");
    }

    #[test]
    fn video_grid_renders_cards_and_emits_watch_action() {
        let ctx = egui::Context::default();
        let cards = vec![VideoCard {
            id: "5C_HPTJg5ek".into(),
            title: "Rust in 100 Seconds".into(),
            channel: "Fireship".into(),
            meta: "2.7M views".into(),
            duration: "02:29".into(),
            thumbnail_url: String::new(),
            ..Default::default()
        }];
        let mut acts = Vec::new();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| video_grid(ui, &cards, None, &mut acts));
        out.textures_delta.clear();
        assert!(acts.is_empty());
        click_pos(&ctx, pos2(120.0, 80.0), |ui| {
            video_grid(ui, &cards, None, &mut acts)
        });
        assert_eq!(acts, vec![UiAction::OpenWatch("5C_HPTJg5ek".into())]);
    }

    #[test]
    fn watch_controls_and_chapter_emit_seek_and_fullscreen() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let status = PlaybackStatus {
            duration: 150.0,
            time_pos: 10.0,
            ..Default::default()
        };
        let chapters = vec![
            Chapter {
                label: "0:00".into(),
                title: "Intro".into(),
                secs: 0.0,
            },
            Chapter {
                label: "1:05".into(),
                title: "Borrow Checker".into(),
                secs: 65.0,
            },
        ];
        let caps = vec![CaptionTrack {
            lang: "en".into(),
            label: "English".into(),
            base_url: "https://ex/c".into(),
            is_auto: false,
        }];
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
            ..Default::default()
        };
        let mut acts = Vec::new();
        let ctrl = WatchControls {
            status: &status,
            is_live: false,
            dvr_enabled: false,
            quality: QualityMode::Auto,
            variants: &[(2160, vec![60, 30]), (1080, vec![30])],
            playing_tier: 0,
            has_hls: true,
            audio_tracks: &[],
            selected_audio_lang: None,
            captions: &caps,
            translation_languages: &[],
            selected_caption: Some(0),
            selected_tlang: None,
            sub_font_scale: 1.0,
            sub_bottom_margin: 20.0,
            sub_bg_alpha: 205,
            chapters: &chapters,
            sponsor_segments: &[],
            sponsor_skip: true,
            sb_categories: "sponsor",
            sb_channel_excluded: false,
            ryd_enabled: false,
            dearrow_enabled: false,
            repeat_mode: crate::storage::RepeatMode::Off,
            autoplay_policy: crate::storage::AutoplayPolicy::QueueOrPlaylist,
            fullscreen: false,
            volume: 100.0,
            speed: 1.0,
            loudnorm: false,
            tone_mapping: ToneMapping::Hable,
            safe_mode: false,
            interpolation: false,
            audio_devices: &[],
            selected_audio_device: "auto",
            show_stats: false,
            buffer_profile: BufferProfile::Balanced,
            power_mode: PowerMode::Balanced,
            pip_open: false,
            audio_only: false,
        };
        let mut out = ctx.run_ui(raw, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
            chapters_bar(ui, &chapters, 10.0, &mut acts);
            paint_caption_overlay(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(800.0, 450.0)),
                "Rust memory safety",
            );
        });
        out.textures_delta.clear();

        let full_pos = center_for_label(&out, "Fullscreen").expect("Fullscreen button missing");
        let chap_pos =
            center_for_label(&out, "1:05 Borrow Checker").expect("Chapter button missing");
        let ch_btn_pos =
            center_for_label(&out, "Show chapters").expect("Show chapters trigger missing");
        click_pos(&ctx, full_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
            chapters_bar(ui, &chapters, 10.0, &mut acts);
        });
        click_pos(&ctx, chap_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
            chapters_bar(ui, &chapters, 10.0, &mut acts);
        });
        let ch_labels = click_pos_map(&ctx, ch_btn_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
            chapters_bar(ui, &chapters, 10.0, &mut acts);
        });
        assert!(
            ch_labels.contains_key("1:05 Borrow Checker"),
            "Chapter popup missing item: {ch_labels:?}"
        );
        // Removed direct Stop / Previous / Next / Miniplayer buttons from Watch controls only.
        assert!(!ch_labels.contains_key("Stop"));
        assert!(!ch_labels.contains_key("Previous"));
        assert!(!ch_labels.contains_key("Next"));
        assert!(!ch_labels.contains_key("Miniplayer"));
        assert!(acts.contains(&UiAction::ToggleFullscreen));
        assert!(acts.contains(&UiAction::Seek(65.0)));
    }

    #[test]
    fn fp45d2_quality_badge_top_right_and_settings_popup_compact_near_black() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let stage = Rect::from_min_size(Pos2::ZERO, vec2(960.0, 540.0));
        let status = PlaybackStatus {
            height: 2160,
            fps: 60.0,
            duration: 120.0,
            time_pos: 10.0,
            ..Default::default()
        };
        // Correction B: near-black RGBA(8, 8, 8, 212).
        assert_eq!(
            super::controls::menu_bg_color(),
            egui::Color32::from_rgba_unmultiplied(8, 8, 8, 212)
        );
        // Correction A: quality badge painted right-aligned near stage.right() - 18, stage.top() + 16.
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(stage),
                ..Default::default()
            },
            |ui| {
                super::controls::paint_quality_badge(ui.painter(), stage, &status, false, 0, 1.0);
            },
        );
        out.textures_delta.clear();
        let badge_shape = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == "2160p60" => Some(t),
                _ => None,
            })
            .next_back()
            .expect("2160p60 badge shape missing");
        let badge_right = badge_shape.pos.x + badge_shape.galley.size().x;
        assert!(
            (badge_right - (stage.right() - 18.0)).abs() < 1.5,
            "badge right edge {badge_right} should sit at {}",
            stage.right() - 18.0
        );
        assert!(
            (badge_shape.pos.y - (stage.top() + 16.0)).abs() < 1.5,
            "badge top edge {} should sit at {}",
            badge_shape.pos.y,
            stage.top() + 16.0
        );

        // Correction B: normal Watch settings popup width ~260 px vs fullscreen ~324 px.
        let variants = vec![(2160, vec![60])];
        let make_ctrl = |fullscreen| WatchControls {
            status: &status,
            is_live: false,
            dvr_enabled: false,
            quality: QualityMode::Auto,
            variants: &variants,
            playing_tier: 0,
            has_hls: false,
            audio_tracks: &[],
            selected_audio_lang: None,
            captions: &[],
            translation_languages: &[],
            selected_caption: None,
            selected_tlang: None,
            sub_font_scale: 1.0,
            sub_bottom_margin: 20.0,
            sub_bg_alpha: 205,
            chapters: &[],
            sponsor_segments: &[],
            sponsor_skip: true,
            sb_categories: "sponsor",
            sb_channel_excluded: false,
            ryd_enabled: false,
            dearrow_enabled: false,
            repeat_mode: crate::storage::RepeatMode::Off,
            autoplay_policy: crate::storage::AutoplayPolicy::Off,
            fullscreen,
            volume: 100.0,
            speed: 1.0,
            loudnorm: false,
            tone_mapping: ToneMapping::Hable,
            safe_mode: false,
            interpolation: false,
            audio_devices: &[],
            selected_audio_device: "auto",
            show_stats: false,
            buffer_profile: BufferProfile::Balanced,
            power_mode: PowerMode::Balanced,
            pip_open: false,
            audio_only: false,
        };
        let popup_width_for = |fullscreen: bool| {
            let pctx = egui::Context::default();
            pctx.enable_accesskit();
            let ctrl = make_ctrl(fullscreen);
            let mut acts = Vec::new();
            let mut init = pctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                    ..Default::default()
                },
                |ui| watch_controls(ui, &ctrl, &mut acts),
            );
            init.textures_delta.clear();
            let gear = center_for_label(&init, "Playback settings").expect("gear missing");
            let _ = click_pos_map(&pctx, gear, |ui| watch_controls(ui, &ctrl, &mut acts));
            let mut o = pctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                    time: Some(1.0),
                    ..Default::default()
                },
                |ui| watch_controls(ui, &ctrl, &mut acts),
            );
            o.textures_delta.clear();
            assert!(
                super::controls::any_watch_popup_open(&pctx),
                "settings popup failed to stay open (fullscreen={fullscreen})"
            );
            let expected_bg = super::controls::menu_bg_color();
            fn find_bg_rect(
                shapes: &[egui::epaint::ClippedShape],
                bg: egui::Color32,
            ) -> Option<f32> {
                fn visit(shape: &egui::Shape, bg: egui::Color32) -> Option<f32> {
                    match shape {
                        egui::Shape::Rect(r) if r.fill == bg => Some(r.rect.width()),
                        egui::Shape::Vec(vs) => vs.iter().find_map(|s| visit(s, bg)),
                        _ => None,
                    }
                }
                shapes.iter().find_map(|cs| visit(&cs.shape, bg))
            }
            find_bg_rect(&o.shapes, expected_bg).unwrap_or_else(|| {
                let rects: Vec<_> = o
                    .shapes
                    .iter()
                    .filter_map(|cs| match &cs.shape {
                        egui::Shape::Rect(r) => Some((r.rect.width(), r.fill, r.corner_radius)),
                        _ => None,
                    })
                    .collect();
                panic!("near-black settings popup rect missing (expected={expected_bg:?}); rects={rects:?}")
            })
        };
        let normal_w = popup_width_for(false);
        let full_w = popup_width_for(true);
        assert!(
            (normal_w - 260.0).abs() <= 2.0,
            "expected normal settings popup width ~260 px, got {normal_w}"
        );
        assert!(
            (full_w - 324.0).abs() <= 2.0,
            "expected fullscreen settings popup width ~324 px, got {full_w}"
        );
    }

    #[test]
    fn playback_quality_audio_and_caption_submenus_stay_open() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let status = PlaybackStatus {
            duration: 150.0,
            time_pos: 10.0,
            ..Default::default()
        };
        let audio_tracks = vec![
            crate::streams::quality::AudioTrackChoice {
                lang: "en".into(),
                label: "English".into(),
                is_default: true,
            },
            crate::streams::quality::AudioTrackChoice {
                lang: "ja".into(),
                label: "Japanese".into(),
                is_default: false,
            },
        ];
        let caps = vec![CaptionTrack {
            lang: "en".into(),
            label: "English".into(),
            base_url: "https://ex/c".into(),
            is_auto: false,
        }];
        let mut acts = Vec::new();
        let ctrl = WatchControls {
            status: &status,
            is_live: false,
            dvr_enabled: false,
            quality: QualityMode::Auto,
            variants: &[(2160, vec![60, 30]), (1080, vec![30])],
            playing_tier: 0,
            has_hls: true,
            audio_tracks: &audio_tracks,
            selected_audio_lang: None,
            captions: &caps,
            translation_languages: &[],
            selected_caption: Some(0),
            selected_tlang: None,
            sub_font_scale: 1.0,
            sub_bottom_margin: 20.0,
            sub_bg_alpha: 205,
            chapters: &[],
            sponsor_segments: &[],
            sponsor_skip: false,
            sb_categories: "sponsor",
            sb_channel_excluded: false,
            ryd_enabled: false,
            dearrow_enabled: false,
            repeat_mode: crate::storage::RepeatMode::Off,
            autoplay_policy: crate::storage::AutoplayPolicy::Off,
            fullscreen: false,
            volume: 100.0,
            speed: 1.0,
            loudnorm: false,
            tone_mapping: ToneMapping::Hable,
            safe_mode: false,
            interpolation: false,
            audio_devices: &[],
            selected_audio_device: "auto",
            show_stats: false,
            buffer_profile: BufferProfile::Balanced,
            power_mode: PowerMode::Balanced,
            pip_open: false,
            audio_only: false,
        };

        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| watch_controls(ui, &ctrl, &mut acts));
        out.textures_delta.clear();

        let gear_pos =
            center_for_label(&out, "Playback settings").expect("Playback settings gear missing");
        let labels = click_pos_map(&ctx, gear_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        assert!(
            super::controls::any_watch_popup_open(&ctx),
            "Settings popup did not stay open"
        );
        let stats_pos = *labels
            .get("Stats for Nerds")
            .expect("Stats for Nerds toggle missing in gear menu");
        let sb_pos = *labels
            .get("SponsorBlock")
            .expect("SponsorBlock submenu missing in gear menu");

        // Clicking Stats toggles it cleanly.
        click_pos(&ctx, stats_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        assert!(acts.contains(&UiAction::ToggleStats));

        // Navigating into SponsorBlock submenu reveals dedicated controls.
        let labels = click_pos_map(&ctx, sb_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        assert!(labels.contains_key("Enable SponsorBlock"));
        assert!(labels.contains_key("Don't skip on this channel"));
        let back_pos = *labels.get("Back").expect("Back button missing");
        let main_labels = click_pos_map(&ctx, back_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });

        // Verify Audio, Captions, and Quality submenus work and keep popup open.
        let audio_pos = *main_labels
            .get("Audio track")
            .expect("Audio submenu missing");
        let labels = click_pos_map(&ctx, audio_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        assert!(labels.contains_key("Japanese"));
        let back_pos = *labels.get("Back").expect("Back button missing");
        // Pick the "Captions" row inside the Settings popup (the control bar CC button shares the label).
        let mut popup_labels = std::collections::HashMap::new();
        for events in [
            vec![
                Event::PointerMoved(back_pos),
                Event::PointerButton {
                    pos: back_pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![Event::PointerButton {
                pos: back_pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        ] {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                events,
                ..Default::default()
            };
            let mut o = ctx.run_ui(raw, |ui| watch_controls(ui, &ctrl, &mut acts));
            o.textures_delta.clear();
            if let Some(u) = &o.platform_output.accesskit_update {
                for (_, n) in &u.nodes {
                    if let (Some(label), Some(b)) = (n.label(), n.bounds())
                        && b.y0 > 80.0
                    {
                        popup_labels.insert(
                            label.to_owned(),
                            pos2(
                                (b.x0 as f32 + b.x1 as f32) * 0.5,
                                (b.y0 as f32 + b.y1 as f32) * 0.5,
                            ),
                        );
                    }
                }
            }
        }
        let cc_pos = *popup_labels
            .get("Captions")
            .expect("Captions submenu row missing in popup");
        let labels = click_pos_map(&ctx, cc_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        assert!(
            labels.contains_key("English"),
            "English caption missing; labels={:?}",
            labels.keys().collect::<Vec<_>>()
        );
        let back_pos = *labels.get("Back").expect("Back button missing");
        let main_labels = click_pos_map(&ctx, back_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });

        let quality_pos = *main_labels.get("Quality").expect("Quality submenu missing");
        let labels = click_pos_map(&ctx, quality_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        let p2160_pos = *labels.get("2160p60").unwrap_or_else(|| {
            panic!(
                "2160p60 option missing; labels={:?}",
                labels.keys().collect::<Vec<_>>()
            )
        });

        click_pos(&ctx, p2160_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        assert!(acts.contains(&UiAction::SelectQuality(QualityMode::Manual {
            height: 2160,
            fps: Some(60),
        })));
        // Badge reports actual decoded resolution + fps only (never requested quality).
        let mut decoded = PlaybackStatus {
            height: 1080,
            fps: 59.94,
            ..Default::default()
        };
        assert_eq!(
            super::controls::decoded_quality_badge(&decoded, false, 0).as_deref(),
            Some("1080p60")
        );
        // FP4.7: a known playing tier labels the advertised tier (a 2:1 1080p
        // stream decodes at 1920x960 but is advertised 1080p), with decoded fps.
        decoded.height = 960;
        assert_eq!(
            super::controls::decoded_quality_badge(&decoded, false, 1080).as_deref(),
            Some("1080p60")
        );
        decoded.height = 0;
        assert_eq!(
            super::controls::decoded_quality_badge(&decoded, false, 0),
            None
        );
        // Unknown tier (live HLS) keeps the decoded dimensions label.
        decoded.height = 1080;
        assert_eq!(
            super::controls::decoded_quality_badge(&decoded, false, 0).as_deref(),
            Some("1080p60")
        );
        assert_eq!(
            super::controls::decoded_quality_badge(&decoded, true, 1080).as_deref(),
            Some("Audio")
        );
    }

    #[test]
    fn audio_loss_indication_is_suppressed_during_reload_windows() {
        use crate::mpv::state::PlaybackPhase;

        // FP4.4.1: a same-video quality switch (or recovery reload) retains the observed
        // timeline while `aid` is 0 until the replacement stream initializes its audio
        // track. The red "NO AUDIO" indication must stay off through that window, or a
        // slow-connection downgrade reports a false missing-audio state for as long as
        // the reload takes (the reported Stats for Nerds symptom).
        let reloading = |phase| PlaybackStatus {
            duration: 634.57,
            time_pos: 35.0,
            aid: 0,
            phase,
            ..Default::default()
        };
        assert!(!audio_loss_indicated(&reloading(
            PlaybackPhase::SwitchingQuality
        )));
        assert!(!audio_loss_indicated(&reloading(PlaybackPhase::Recovering)));
        assert!(!audio_loss_indicated(&reloading(PlaybackPhase::Loading)));

        // Once the replacement lands, the track selection is settled: playing with an
        // audio track selected shows nothing, and a genuinely silent stream (a video
        // with no audio formats, aid stays 0) still reports the audio loss.
        let mut settled = reloading(PlaybackPhase::Playing);
        settled.aid = 1;
        assert!(!audio_loss_indicated(&settled));
        assert!(audio_loss_indicated(&reloading(PlaybackPhase::Playing)));
        assert!(audio_loss_indicated(&reloading(PlaybackPhase::Buffering)));

        // A fresh load (timeline reset to 0, no track yet) never reports a loss.
        let fresh = PlaybackStatus {
            phase: PlaybackPhase::Loading,
            ..Default::default()
        };
        assert!(!audio_loss_indicated(&fresh));
    }

    #[test]
    fn video_viewport_uses_neutral_loading_when_suppress_thumb_is_set() {
        use crate::mpv::state::PlaybackPhase;

        let ctx = egui::Context::default();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let http = crate::api::build_http_client();
        let mut thumbs = crate::thumbs::ThumbCache::new(rt.handle().clone(), http);
        let mut video_size_px = [0, 0];
        let mut acts = Vec::new();
        let fx = super::ViewportFx {
            placeholder_url: Some("https://i.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg"),
            morph_from: Some(Rect::from_min_size(pos2(10.0, 10.0), vec2(120.0, 68.0))),
            morph_t: 0.4,
            morph_start_radius: 8.0,
            morph_top_corners_only: false,
            morph_square_crop: false,
            hide_media: false,
            controls_alpha: 1.0,
            thumb_xfade_t: 1.0,
            suppress_thumb: true,
            retained_size: None,
        };
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            super::pages::video_viewport(
                ui,
                None,
                vec2(640.0, 360.0),
                0,
                0,
                &[],
                45.0,
                1.0,
                20.0,
                160,
                &mut video_size_px,
                100.0,
                false,
                false,
                false,
                false,
                false,
                false,
                PlaybackPhase::SwitchingQuality,
                Some("aqz-KE-bpKQ"),
                Some(&fx),
                Some(&mut thumbs),
                &mut acts,
            );
        });
        out.textures_delta.clear();
        // Zero thumbnail lookups/requests when suppress_thumb is active.
        let (mem_hits, mem_misses, _, _) = thumbs.cache_hit_stats();
        assert_eq!((mem_hits, mem_misses), (0, 0));
        let has_loading = out.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.job.text.contains("Loading..."),
            _ => false,
        });
        assert!(has_loading, "expected neutral Loading... overlay");

        // Normal initial load (suppress_thumb = false) still uses the thumbnail placeholder.
        let fx_normal = super::ViewportFx {
            placeholder_url: Some("https://i.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg"),
            morph_from: None,
            morph_t: 1.0,
            morph_start_radius: 0.0,
            morph_top_corners_only: false,
            morph_square_crop: false,
            hide_media: false,
            controls_alpha: 1.0,
            thumb_xfade_t: 1.0,
            suppress_thumb: false,
            retained_size: None,
        };
        let mut out2 = ctx.run_ui(RawInput::default(), |ui| {
            super::pages::video_viewport(
                ui,
                None,
                vec2(640.0, 360.0),
                0,
                0,
                &[],
                0.0,
                1.0,
                20.0,
                160,
                &mut video_size_px,
                100.0,
                false,
                false,
                false,
                false,
                false,
                false,
                PlaybackPhase::Loading,
                Some("aqz-KE-bpKQ"),
                Some(&fx_normal),
                Some(&mut thumbs),
                &mut acts,
            );
        });
        out2.textures_delta.clear();
        let (_mem_hits, mem_misses, _, _) = thumbs.cache_hit_stats();
        assert!(mem_misses >= 1);
    }

    #[test]
    fn watch_stage_height_locks_aspect_without_letterboxing() {
        use super::pages::watch_stage_height;

        let cases = [
            (811.0_f32, 520.0_f32, 1920_i64, 1080_i64),
            (320.0, 320.0, 1920, 1080),
            (1000.0, 700.0, 1920, 1080),
            (811.0, 520.0, 2560, 1080),
            (1540.0, 760.0, 1920, 1080),
            (320.0, 600.0, 1080, 1920),
            (811.0, 520.0, 1080, 1920),
            (800.0, 520.0, 0, 0),
        ];
        for (avail_w, max_h, vw, vh) in cases {
            let stage_h = watch_stage_height(avail_w, max_h, vw, vh);
            assert!(stage_h >= 1.0 && stage_h <= max_h);
            let draw = fit_aspect(vec2(avail_w, stage_h), vw, vh);
            let expected_ratio = if vw > 0 && vh > 0 {
                vw as f32 / vh as f32
            } else {
                16.0 / 9.0
            };
            assert!(
                (draw.y - stage_h).abs() < 0.01,
                "top/bottom bar for {vw}x{vh} in ({avail_w}, {max_h}): {draw:?} vs {stage_h}"
            );
            assert!(
                ((draw.x / draw.y) - expected_ratio).abs() < 0.01,
                "aspect drift for {vw}x{vh}: {draw:?} vs {expected_ratio}"
            );
        }
        assert!((watch_stage_height(320.0, 320.0, 1920, 1080) - 180.0).abs() < 0.01);
        assert!((watch_stage_height(1000.0, 700.0, 1920, 1080) - 562.5).abs() < 0.01);
        assert!((watch_stage_height(811.0, 520.0, 2560, 1080) - 342.14).abs() < 0.01);
    }

    #[test]
    fn watch_overlay_alpha_and_scrim_do_not_oscillate_on_hover() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let http = reqwest::Client::new();
        let mut thumbs = crate::thumbs::ThumbCache::new(rt.handle().clone(), http);
        let card_ctx = super::CardViewCtx {
            playlists: &[],
            watched_ids: &std::collections::HashSet::new(),
            signed_in: false,
            remote_playlist_id: None,
            account_playlists: None,
            download_private: false,
            download_authorized: None,
            downloads_external_dir: "",
        };

        for (fullscreen, paused) in [(false, true), (false, false), (true, true), (true, false)] {
            let ctx = egui::Context::default();
            super::install_design(&ctx, crate::storage::global::Scheme::Dark, false);
            let status = PlaybackStatus {
                width: 1920,
                height: 1080,
                fps: 60.0,
                duration: 180.0,
                time_pos: 30.0,
                paused,
                seekable: true,
                phase: if paused {
                    crate::mpv::state::PlaybackPhase::Paused
                } else {
                    crate::mpv::state::PlaybackPhase::Playing
                },
                ..Default::default()
            };
            let mut video_size_px = [0, 0];
            let mut comment_heights = Vec::new();
            let mut show_full_desc = false;
            let mut acts = Vec::new();
            let props = super::WatchPageProps {
                tex_id: Some(egui::TextureId::User(1)),
                fx: None,
                active_video_id: Some("aqz-KE-bpKQ"),
                watch: None,
                loading_watch: false,
                loading_related: false,
                can_undo_sponsor: false,
                library_flags: crate::storage::VideoLibraryFlags::default(),
                playlists: &[],
                watched_ids: &std::collections::HashSet::new(),
                signed_in: false,
                account_liked: None,
                account_subscribed: None,
                account_playlists: None,
                download_private: false,
                download_authorized: None,
                downloads_external_dir: String::new(),
                offline_notice: None,
                queue_pos: None,
                queue_len: 0,
                comments: &[],
                expanded_comments: &std::collections::HashSet::new(),
                replies: None,
                loading_comments: false,
                has_more_comments: false,
                comments_token: None,
                caption_cues: &[],
                caption_track: None,
                caption_tlang: None,
                sub_font_scale: 1.0,
                sub_bottom_margin: 20.0,
                sub_bg_alpha: 205,
                sponsor_skip: false,
                sponsor_segments: &[],
                sb_categories: "",
                sb_channel_excluded: false,
                sponsor_note: None,
                ryd_enabled: false,
                ryd_votes: None,
                dearrow_enabled: false,
                dearrow_info: None,
                dearrow_show_original: false,
                live_chat_open: false,
                live_chat_messages: &[],
                has_live_chat: false,
                quality: QualityMode::Auto,
                audio_lang: None,
                status: &status,
                render_fps: 0.0,
                ui_fps: 60.0,
                cpu_gl_ms: 0.0,
                gpu_gl_ms: None,
                stream_summary: "",
                video_bitrate: 0,
                audio_bitrate: 0,
                dynamic_range: crate::api::DynamicRange::Sdr,
                bit_depth: 8,
                volume: 100.0,
                speed: 1.0,
                loudnorm: false,
                autoplay_policy: crate::storage::AutoplayPolicy::QueueOrPlaylist,
                repeat_mode: crate::storage::RepeatMode::Off,
                tone_mapping: ToneMapping::Hable,
                safe_mode: false,
                interpolation: false,
                audio_devices: &[],
                selected_audio_device: "auto",
                show_stats: false,
                buffer_profile: BufferProfile::Balanced,
                power_mode: PowerMode::Balanced,
                video_variants: &[],
                playing_tier: 0,
                audio_tracks: &[],
                net: &crate::streams::net::NetTelemetry::default(),
                abr_note: None,
                recovery_attempts: 0,
                status_note: None,
                pip_open: false,
                audio_only: false,
                always_on_top: false,
                scroll_wheel_volume: true,
            };

            let mut expected_scrim = None;
            for frame in 0..16 {
                let p = if frame < 3 {
                    pos2(300.0, 220.0)
                } else {
                    pos2(300.0 + (frame as f32) * 5.0, 220.0)
                };
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))),
                    time: Some(frame as f64 * (1.0 / 60.0)),
                    predicted_dt: 1.0 / 60.0,
                    events: vec![Event::PointerMoved(p)],
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    if fullscreen {
                        super::fullscreen_watch_page(
                            ui,
                            &props,
                            &mut video_size_px,
                            &mut thumbs,
                            &mut acts,
                        );
                    } else {
                        egui::CentralPanel::default().show(ui, |ui| {
                            super::watch_page(
                                ui,
                                &props,
                                &[],
                                &card_ctx,
                                &mut show_full_desc,
                                &mut comment_heights,
                                &mut video_size_px,
                                &mut thumbs,
                                &mut acts,
                            );
                        });
                    }
                });
                let alpha = ctx
                    .data(|d| d.get_temp::<f32>(egui::Id::unique("watch-overlay-alpha")))
                    .unwrap_or(-1.0);
                assert_eq!(
                    alpha, 1.0,
                    "overlay alpha flickered on fullscreen={fullscreen} paused={paused} frame={frame}"
                );
                let scrim_colors: Vec<_> = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Mesh(m) if m.vertices.len() == 6 => {
                            Some(m.vertices.iter().map(|v| v.color).collect::<Vec<_>>())
                        }
                        _ => None,
                    })
                    .expect("bottom scrim mesh must be present");
                if let Some(prev) = &expected_scrim {
                    assert_eq!(
                        &scrim_colors, prev,
                        "scrim colors changed on fullscreen={fullscreen} paused={paused} frame={frame}"
                    );
                } else {
                    expected_scrim = Some(scrim_colors);
                }
                out.textures_delta.clear();
            }

            // Verify idle fade-out still works while playing (and does not oscillate at 0.0).
            if !paused {
                let mut last_alpha = 1.0;
                for frame in 16..45 {
                    let t = 2.5 + (frame - 16) as f64 * 0.025;
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))),
                        time: Some(t),
                        predicted_dt: 0.025,
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(raw, |ui| {
                        if fullscreen {
                            super::fullscreen_watch_page(
                                ui,
                                &props,
                                &mut video_size_px,
                                &mut thumbs,
                                &mut acts,
                            );
                        } else {
                            egui::CentralPanel::default().show(ui, |ui| {
                                super::watch_page(
                                    ui,
                                    &props,
                                    &[],
                                    &card_ctx,
                                    &mut show_full_desc,
                                    &mut comment_heights,
                                    &mut video_size_px,
                                    &mut thumbs,
                                    &mut acts,
                                );
                            });
                        }
                    });
                    let alpha = ctx
                        .data(|d| d.get_temp::<f32>(egui::Id::unique("watch-overlay-alpha")))
                        .unwrap_or(-1.0);
                    assert!(
                        alpha <= last_alpha + f32::EPSILON,
                        "idle fade bounced upward on fullscreen={fullscreen} frame={frame}: {last_alpha} -> {alpha}"
                    );
                    last_alpha = alpha;
                    out.textures_delta.clear();
                }
                assert_eq!(last_alpha, 0.0, "expected idle overlay fade to reach 0.0");
            }
        }
    }

    #[test]
    fn volume_slider_expand_does_not_oscillate_at_full_width() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        super::install_design(&ctx, crate::storage::global::Scheme::Dark, false);
        let status = PlaybackStatus {
            duration: 180.0,
            time_pos: 10.0,
            paused: true,
            ..Default::default()
        };
        let ctrl = WatchControls {
            status: &status,
            is_live: false,
            dvr_enabled: false,
            quality: QualityMode::Auto,
            variants: &[],
            playing_tier: 0,
            has_hls: false,
            audio_tracks: &[],
            selected_audio_lang: None,
            captions: &[],
            translation_languages: &[],
            selected_caption: None,
            selected_tlang: None,
            sub_font_scale: 1.0,
            sub_bottom_margin: 20.0,
            sub_bg_alpha: 205,
            chapters: &[],
            sponsor_segments: &[],
            sponsor_skip: false,
            sb_categories: "",
            sb_channel_excluded: false,
            ryd_enabled: false,
            dearrow_enabled: false,
            repeat_mode: crate::storage::RepeatMode::Off,
            autoplay_policy: crate::storage::AutoplayPolicy::QueueOrPlaylist,
            fullscreen: false,
            volume: 100.0,
            speed: 1.0,
            loudnorm: false,
            tone_mapping: ToneMapping::Hable,
            safe_mode: false,
            interpolation: false,
            audio_devices: &[],
            selected_audio_device: "auto",
            show_stats: false,
            buffer_profile: BufferProfile::Balanced,
            power_mode: PowerMode::Balanced,
            pip_open: false,
            audio_only: false,
        };
        let mut acts = Vec::new();
        let stage = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 560.0));
        let mut mute_pos = None;
        let mut sent_move = false;
        let mut collapsed_rects = 0usize;
        let mut expected_shapes = None;
        for frame in 0..30 {
            let mut events = Vec::new();
            if let Some(p) = mute_pos
                && !sent_move
            {
                events.push(Event::PointerMoved(p));
                sent_move = true;
            }
            let raw = RawInput {
                screen_rect: Some(stage),
                time: Some(frame as f64 * (1.0 / 60.0)),
                predicted_dt: 1.0 / 60.0,
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                super::controls::watch_overlay_controls(ui, stage, &ctrl, 1.0, &mut acts);
            });
            if mute_pos.is_none() {
                mute_pos = center_for_label(&out, "Mute");
                assert!(mute_pos.is_some(), "expected Mute button bounds");
                collapsed_rects = out
                    .shapes
                    .iter()
                    .filter(|s| matches!(s.shape, egui::Shape::Rect(_)))
                    .count();
            }
            if frame >= 20 {
                // Confirm settled expanded volume slider emits identical shapes (no width/alpha bounce).
                let shape_count = out.shapes.len();
                let rect_fills: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Rect(r) => Some((r.rect, r.fill)),
                        _ => None,
                    })
                    .collect();
                if let Some((exp_n, exp_rects)) = &expected_shapes {
                    assert_eq!(shape_count, *exp_n, "shape count changed on frame={frame}");
                    assert_eq!(
                        &rect_fills, exp_rects,
                        "slider rects/alpha changed on frame={frame}"
                    );
                } else {
                    expected_shapes = Some((shape_count, rect_fills));
                }
            }
            out.textures_delta.clear();
        }
        let (_, settled_rects) = expected_shapes.expect("settled frames");
        assert!(
            settled_rects.len() > collapsed_rects,
            "volume slider did not stay expanded: collapsed={collapsed_rects}, settled={}",
            settled_rects.len()
        );
    }
}
