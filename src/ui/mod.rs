mod components;
mod design;
mod icons;
mod shell;
mod timeline;
pub use design::{MORPH_SECS, appear_on_change, ease_out_cubic, install as install_design, motion};
pub use shell::{NavBarProps, nav_bar};
mod controls;
mod discovery;
mod helpers;
mod library_views;
mod pages;

pub use components::CardViewCtx;
pub use controls::RepliesView;
pub use discovery::{QueuePageProps, browse_controls, queue_page, remote_page, search_filter};
pub use helpers::{LibraryFormState, LibrarySection, UiAction, fit_aspect, fmt_time};
pub use library_views::{LibraryPageProps, library_page};
pub use pages::{
    SearchPageProps, ViewportFx, WatchPageProps, feed_page, fullscreen_watch_page, mini_player_bar,
    mini_player_window, search_page, watch_page,
};
// FP4.4.1: re-exported for the regression tests only (the display gate itself is
// exercised through `paint_telemetry_line`; the bin target never imports it directly).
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
                "Test title",
                "Test channel",
                None,
                1.0,
                video_size,
                &status,
                false,
                acts,
            )
        };
        // A new egui window is laid out in an invisible sizing pass on its
        // first frame; the controls are exposed from the second frame on.
        let mut warmup = ctx.run_ui(raw.clone(), |ui| draw(ui, &mut acts, &mut video_size));
        warmup.textures_delta.clear();
        let mut out = ctx.run_ui(raw, |ui| draw(ui, &mut acts, &mut video_size));
        out.textures_delta.clear();
        let close_center =
            center_for_label(&out, "Close mini player").expect("mini-player close button missing");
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
                "Test title",
                "Test channel",
                None,
                1.0,
                &mut video_size,
                &status,
                false,
                &mut acts,
            )
        };
        // A new egui window is laid out in an invisible sizing pass on its
        // first frame; the controls are exposed from the second frame on.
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
            quality: QualityMode::Auto,
            variants: &[(2160, vec![60, 30]), (1080, vec![30])],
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
        let sb_pos = center_for_label(&out, "SB").expect("SB button missing");
        click_pos(&ctx, full_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
            chapters_bar(ui, &chapters, 10.0, &mut acts);
        });
        click_pos(&ctx, chap_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
            chapters_bar(ui, &chapters, 10.0, &mut acts);
        });
        click_pos(&ctx, sb_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
            chapters_bar(ui, &chapters, 10.0, &mut acts);
        });
        assert!(acts.contains(&UiAction::ToggleFullscreen));
        assert!(acts.contains(&UiAction::Seek(65.0)));
        assert!(acts.contains(&UiAction::ToggleSponsorBlock));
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
            quality: QualityMode::Auto,
            variants: &[(2160, vec![60, 30]), (1080, vec![30])],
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

        let playback_pos = center_for_label(&out, "Playback").expect("Playback menu missing");
        let labels = click_pos_map(&ctx, playback_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        assert!(
            egui::Popup::is_any_open(&ctx),
            "Playback menu did not stay open"
        );
        let quality_pos = *labels.get("Quality: Auto").unwrap_or_else(|| {
            panic!(
                "Quality submenu missing; labels={:?}",
                labels.keys().collect::<Vec<_>>()
            )
        });
        let audio_pos = *labels.get("Audio: Auto").expect("Audio submenu missing");
        let cc_pos = *labels.get("CC: en").expect("CC submenu missing");

        // Clicking each submenu opens its options inside Playback without dismissing Playback.
        let labels = click_pos_map(&ctx, audio_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        assert!(
            egui::Popup::is_any_open(&ctx),
            "Audio submenu closed Playback"
        );
        assert!(labels.contains_key("Japanese"));

        let labels = click_pos_map(&ctx, cc_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        assert!(egui::Popup::is_any_open(&ctx), "CC submenu closed Playback");
        assert!(labels.contains_key("English"));

        let labels = click_pos_map(&ctx, quality_pos, |ui| {
            watch_controls(ui, &ctrl, &mut acts);
        });
        assert!(
            egui::Popup::is_any_open(&ctx),
            "Quality submenu closed Playback"
        );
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
}
