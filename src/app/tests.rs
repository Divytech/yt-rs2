use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

use crate::api::{
    CaptionCue, CaptionTrack, Chapter, DynamicRange, FeedEntry, MediaFormat, PlayerStreams,
    SkipSegment, VISIONOS_UA, VideoCard, WatchDetails, WatchLoad,
};
use crate::auth::Session;
use crate::backend::{BgMessage, BrowseTab};
use crate::error::AppError;
use crate::mpv::state::{EndReason, PlaybackPhase};
use crate::mpv::{MpvSignal, PendingRestore, ToneMapping};
use crate::streams::net::{BufferProfile, PowerMode};
use crate::streams::quality::QualityMode;
use crate::ui::UiAction;

use super::actions::parse_initial_route;
use super::state::{Route, YtApp};

fn center_for_label(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
    out.platform_output.accesskit_update.as_ref().and_then(|u| {
        u.nodes.iter().find_map(|(_, n)| {
            (n.label() == Some(label) || n.value() == Some(label))
                .then_some(n.bounds()?)
                .map(|b| {
                    pos2(
                        (b.x0 as f32 + b.x1 as f32) * 0.5,
                        (b.y0 as f32 + b.y1 as f32) * 0.5,
                    )
                })
        })
    })
}

fn click_pos(ctx: &egui::Context, pos: Pos2, mut draw: impl FnMut(&mut egui::Ui)) {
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
    ] {
        let raw = RawInput {
            // The click uses coordinates measured in the preceding viewport.
            screen_rect: Some(ctx.content_rect()),
            events,
            ..Default::default()
        };
        ctx.run_ui(raw, &mut draw).textures_delta.clear();
    }
}

#[test]
fn parses_initial_routes_from_args() {
    assert_eq!(parse_initial_route(&[]), Route::Feed(BrowseTab::Home));
    assert_eq!(
        parse_initial_route(&["5C_HPTJg5ek".into()]),
        Route::Watch("5C_HPTJg5ek".into())
    );
    assert_eq!(
        parse_initial_route(&["rust".into(), "lang".into()]),
        Route::Search("rust lang".into())
    );
}

#[test]
fn e2e_navigation_history_miniplayer_fullscreen_and_sponsorblock_state() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = YtApp::new_headless();

    fn run_app(ctx: &egui::Context, raw: RawInput, app: &mut YtApp) -> egui::FullOutput {
        let mut out = ctx.run_ui(raw, |ui| app.draw_app(ui, None));
        out.textures_delta.clear();
        out
    }

    // 1. Signed-out Home empty stays on Home (Signed-out Home Feed Part A:
    //    the old Music Discover redirect is removed; the explicit empty guest
    //    Home state is exposed for the future welcome screen).
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage::default()),
    });
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 1200.0))),
        ..Default::default()
    };
    let _ = run_app(&ctx, raw.clone(), &mut app);
    assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
    assert!(app.feed_note.is_none());
    assert!(app.feed_cards.is_empty());
    assert!(app.discovery.loaded);

    // 2. Inject cards, open Watch, inject WatchLoad + SponsorBlock + Captions.
    let sample_card = VideoCard {
        id: "5C_HPTJg5ek".into(),
        title: "Rust in 100 Seconds".into(),
        channel: "Fireship".into(),
        meta: "2.7M views".into(),
        duration: "02:29".into(),
        thumbnail_url: String::new(),
        ..Default::default()
    };
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage {
            videos: vec![sample_card.clone()],
            ..Default::default()
        }),
    });
    let _ = run_app(&ctx, raw.clone(), &mut app);
    assert_eq!(app.feed_cards.len(), 1);

    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    let load = WatchLoad {
        streams: PlayerStreams {
            video_id: "5C_HPTJg5ek".into(),
            title: "Rust in 100 Seconds".into(),
            author: "Fireship".into(),
            is_live: false,
            is_active_live: false,
            is_upcoming: false,
            is_live_dvr_enabled: false,
            videos: vec![MediaFormat {
                itag: 401,
                is_video: true,
                codec: "av01".into(),
                width: 3840,
                height: 2160,
                quality_tier: 2160,
                fps: 30,
                bitrate: 10_000_000,
                content_length: Some(50_000_000),
                dynamic_range: DynamicRange::Sdr,
                bit_depth: 8,
                audio_lang: None,
                audio_label: None,
                is_default_audio: false,
                url: "https://example.invalid/v".into(),
            }],
            audios: vec![MediaFormat {
                itag: 251,
                is_video: false,
                codec: "opus".into(),
                width: 0,
                height: 0,
                quality_tier: 0,
                fps: 0,
                bitrate: 160_000,
                content_length: Some(2_000_000),
                dynamic_range: DynamicRange::Sdr,
                bit_depth: 0,
                audio_lang: Some("en".into()),
                audio_label: Some("English".into()),
                is_default_audio: true,
                url: "https://example.invalid/a".into(),
            }],
            hls_manifest_url: Some("https://example.invalid/m.m3u8".into()),
            captions: vec![CaptionTrack {
                lang: "en".into(),
                label: "English".into(),
                base_url: "https://example.invalid/c".into(),
                is_auto: false,
            }],
            translation_languages: Vec::new(),
            playback_ua: VISIONOS_UA.to_owned(),
        },
        details: WatchDetails {
            title: "Rust in 100 Seconds".into(),
            channel: "Fireship".into(),
            channel_id: "UCsBjURrPoezykLs9EqgamOA".into(),
            channel_avatar: String::new(),
            subscribers: "4M subscribers".into(),
            views: "2.7M views".into(),
            published: "Oct 12, 2021".into(),
            description: "0:00 Intro\n1:00 Borrow Checker".into(),
            chapters: vec![Chapter {
                label: "0:00".into(),
                title: "Intro".into(),
                secs: 0.0,
            }],
            related: vec![sample_card],
            related_token: None,
            comments_token: None,
            ..Default::default()
        },
    };
    app.backend.send_test(BgMessage::SponsorSegments {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        segs: vec![SkipSegment {
            category: "outro".into(),
            start: 144.0,
            end: 148.0,
        }],
    });
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(load)),
    });
    let out = run_app(&ctx, raw.clone(), &mut app);
    assert!(app.watch.is_some());
    assert_eq!(app.sponsor_segments.len(), 1);

    // 3. Toggle Fullscreen -> Exit Fullscreen -> Back -> FP4.5A mini-player round-trip.
    let fs_pos = center_for_label(&out, "Fullscreen").expect("Fullscreen button missing");
    click_pos(&ctx, fs_pos, |ui| app.draw_app(ui, None));
    assert!(app.fullscreen);
    let exit_out = run_app(&ctx, raw.clone(), &mut app);
    let exit_pos =
        center_for_label(&exit_out, "Exit fullscreen").expect("Exit fullscreen button missing");
    click_pos(&ctx, exit_pos, |ui| app.draw_app(ui, None));
    assert!(!app.fullscreen);

    // The floating mini-player returns to the browsing page (Home — the old
    // signed-out empty-Home redirect to Music is gone).
    app.go_back(&ctx);
    // The floating mini-player window's first frame is egui's invisible
    // sizing pass; run a warm-up frame before reading its controls.
    let _ = run_app(&ctx, raw.clone(), &mut app);
    let back_out = run_app(&ctx, raw.clone(), &mut app);
    assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
    // FP4.5A: browsing with a loaded watch presents the floating mini-player's
    // live video unconditionally (the old `mini_video` opt-in is superseded).
    assert!(app.presentation_mode(false).shows_main_video());
    assert!(!app.presentation_mode(true).renders_video());
    app.desktop.pip_open = true;
    assert!(!app.presentation_mode(false).shows_main_video());
    assert!(app.presentation_mode(false).shows_pip_video());
    app.desktop.pip_open = false;
    // The floating mini-player exposes the HTML-reference control set.
    for label in ["Expand", "Close mini player", "Pause", "Mute"] {
        assert!(
            center_for_label(&back_out, label).is_some(),
            "mini-player control {label:?} missing"
        );
    }
    // The Watch-page mini-player button returns to the browsing page.
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    assert_eq!(*app.current_route(), Route::Watch("5C_HPTJg5ek".into()));
    // Pressing I again restores the previous browsing page while playback continues.
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
    // Expanding the floating mini-player restores Watch without a reload.
    let back_out = run_app(&ctx, raw.clone(), &mut app);
    let expand_pos = center_for_label(&back_out, "Expand").expect("mini-player expand missing");
    click_pos(&ctx, expand_pos, |ui| app.draw_app(ui, None));
    assert_eq!(*app.current_route(), Route::Watch("5C_HPTJg5ek".into()));

    // 4. Signed-out Subscriptions shows Google login button cleanly.
    app.navigate(Route::Feed(BrowseTab::Subscriptions), &ctx);
    let sub_out = run_app(&ctx, raw, &mut app);
    assert!(center_for_label(&sub_out, "Sign in with Google").is_some());
}

#[test]
fn miniplayer_toggle_round_trip_preserves_playback_and_browse_state() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    // Search page with a chosen filter, scroll position and loaded results.
    app.navigate(Route::Search("rust".into()), &ctx);
    app.discovery.filter = crate::api::SearchFilter::Videos;
    app.discovery.scroll_y = 120.0;
    app.backend.send_test(BgMessage::Search {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        query: "rust".into(),
        cards: Ok(crate::api::BrowsePage {
            entries: vec![crate::api::FeedEntry::from_card(VideoCard {
                id: "5C_HPTJg5ek".into(),
                title: "Rust in 100 Seconds".into(),
                channel: "Fireship".into(),
                meta: "2.7M views".into(),
                duration: "02:29".into(),
                thumbnail_url: String::new(),
                ..Default::default()
            })],
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.search_cards.len(), 1);

    // Open the video and let it load.
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Mini Watch"))),
    });
    app.drain_messages(&ctx);
    assert!(app.watch.is_some());
    let watch_gen = app.watch_gen;
    let phase = app.playback.phase;

    // I from Watch -> mini-player: the previous browsing page is restored with
    // its search results, filter and scroll position, playback untouched.
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    assert_eq!(*app.current_route(), Route::Search("rust".into()));
    assert_eq!(app.discovery.filter, crate::api::SearchFilter::Videos);
    assert!((app.discovery.scroll_y - 120.0).abs() < f32::EPSILON);
    assert_eq!(app.search_cards.len(), 1);
    assert!(
        app.watch.is_some(),
        "playback must continue in the mini-player"
    );
    assert_eq!(app.watch_gen, watch_gen, "no reload may occur");
    assert!(app.presentation_mode(false).shows_main_video());

    // I again -> Watch: same video, no reload, no playback reset.
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    assert_eq!(*app.current_route(), Route::Watch("5C_HPTJg5ek".into()));
    assert_eq!(app.watch_gen, watch_gen);
    assert_eq!(app.playback.phase, phase);
    assert!(app.watch.is_some());
}

#[test]
fn miniplayer_enter_skips_intermediate_watch_entries() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    // Feed -> Watch A -> Watch B: entering the mini-player from B must restore
    // the browse page, not Watch A.
    app.navigate(Route::Watch("AAAAAAAAAAA".into()), &ctx);
    app.navigate(Route::Watch("BBBBBBBBBBB".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "BBBBBBBBBBB".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("BBBBBBBBBBB", "Video B"))),
    });
    app.drain_messages(&ctx);
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    assert_eq!(
        *app.current_route(),
        Route::Feed(BrowseTab::Home),
        "must return to the browse page, not the previous Watch entry"
    );
    assert!(app.watch.is_some());
    // The skipped Watch entry remains reachable through the forward stack.
    assert!(app.hist_idx + 1 < app.history.len());
}

#[test]
fn miniplayer_enter_without_browse_history_falls_back_to_home() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    // Simulate a deep-link launch straight into a video: [Watch] only.
    app.history = vec![Route::Watch("5C_HPTJg5ek".into())];
    app.hist_idx = 0;
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Deep Link"))),
    });
    app.drain_messages(&ctx);
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
    assert!(app.watch.is_some());
}

#[test]
fn miniplayer_toggle_from_fullscreen_exits_fullscreen_and_browses() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Fullscreen Mini"))),
    });
    app.drain_messages(&ctx);
    app.fullscreen = true;
    let seq = app.fullscreen_seq;
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    assert!(!app.fullscreen, "I during fullscreen must exit fullscreen");
    assert_eq!(app.fullscreen_seq, seq.wrapping_add(1));
    assert!(app.current_route().watch_id().is_none());
    assert!(app.watch.is_some());
}

#[test]
fn miniplayer_toggle_without_playback_is_a_noop() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let before = app.current_route().clone();
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    assert_eq!(*app.current_route(), before);
}

#[test]
fn miniplayer_shortcut_ignores_typing_focus_and_close_stops_playback() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = YtApp::new_headless();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 900.0))),
        ..Default::default()
    };
    let run = |app: &mut YtApp, raw: RawInput| {
        let mut out = ctx.run_ui(raw, |ui| app.draw_app(ui, None));
        out.textures_delta.clear();
        out
    };
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Typing Guard"))),
    });
    let _ = run(&mut app, raw.clone());
    app.drain_messages(&ctx);
    assert!(app.watch.is_some());

    let i_press = |events: Vec<Event>| RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 900.0))),
        events,
        ..Default::default()
    };
    let i_key = || {
        vec![Event::Key {
            key: egui::Key::I,
            physical_key: Some(egui::Key::I),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    };

    // While a text field is focused (typing), the I shortcut is ignored.
    app.desktop.focus_search_requested = true;
    let _ = run(&mut app, raw.clone());
    assert!(
        ctx.egui_wants_keyboard_input(),
        "search field must hold keyboard focus"
    );
    let _ = run(&mut app, i_press(i_key()));
    assert!(
        app.current_route().watch_id().is_some(),
        "I must be ignored while typing in the search field"
    );
    // Release the key so the next press is a fresh (non-repeat) press.
    let i_release = || {
        vec![Event::Key {
            key: egui::Key::I,
            physical_key: Some(egui::Key::I),
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    };
    let _ = run(&mut app, i_press(i_release()));

    // Without text focus the same key toggles the mini-player.
    if let Some(focused) = ctx.memory(|m| m.focused()) {
        ctx.memory_mut(|m| m.surrender_focus(focused));
    }
    let _ = run(&mut app, i_press(i_key()));
    assert!(app.current_route().watch_id().is_none());

    // Closing the mini-player stops playback and dismisses it.
    app.apply_actions(vec![UiAction::CloseMini], &ctx);
    assert!(app.watch.is_none());
    assert_eq!(app.playback.phase, PlaybackPhase::Idle);
}

fn mock_watch(video_id: &str, title: &str) -> WatchLoad {
    WatchLoad {
        streams: PlayerStreams {
            video_id: video_id.to_owned(),
            title: title.to_owned(),
            author: "Channel".into(),
            is_live: false,
            is_active_live: false,
            is_upcoming: false,
            is_live_dvr_enabled: false,
            videos: Vec::new(),
            audios: Vec::new(),
            hls_manifest_url: None,
            captions: vec![
                CaptionTrack {
                    lang: "en".into(),
                    label: "English".into(),
                    base_url: "https://www.youtube.com/api/timedtext?v=a".into(),
                    is_auto: false,
                },
                CaptionTrack {
                    lang: "es".into(),
                    label: "Spanish".into(),
                    base_url: "https://www.youtube.com/api/timedtext?v=b".into(),
                    is_auto: false,
                },
            ],
            translation_languages: Vec::new(),
            playback_ua: VISIONOS_UA.to_owned(),
        },
        details: WatchDetails {
            title: title.to_owned(),
            channel: "Channel".into(),
            channel_id: "UCmockchannel".into(),
            channel_avatar: String::new(),
            subscribers: String::new(),
            views: String::new(),
            published: String::new(),
            description: String::new(),
            chapters: Vec::new(),
            related: Vec::new(),
            related_token: None,
            comments_token: None,
            ..Default::default()
        },
    }
}

#[test]
fn stale_async_generations_a_b_a_and_signout_epoch_are_dropped() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    // Rapid Watch(A) -> Watch(B) -> Watch(A): stale response for first A must be ignored.
    app.navigate(Route::Watch("AAAAAAAAAAA".into()), &ctx);
    let first_a_gen = app.watch_gen;
    app.navigate(Route::Watch("BBBBBBBBBBB".into()), &ctx);
    let _b_gen = app.watch_gen;
    app.navigate(Route::Watch("AAAAAAAAAAA".into()), &ctx);
    let third_a_gen = app.watch_gen;
    assert!(third_a_gen > first_a_gen);

    // Late error & payload from first_a_gen must NOT overwrite current watch or clear loading_watch.
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: first_a_gen,
        video_id: "AAAAAAAAAAA".into(),
        sub_seq: 0,
        res: Err(AppError::Network(
            "stale failure for url (https://example.invalid/?sig=SECRET_LEAK)".into(),
        )),
    });
    app.drain_messages(&ctx);
    assert!(app.loading_watch);
    assert!(app.error.is_none());

    // Current gen loads cleanly.
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: third_a_gen,
        video_id: "AAAAAAAAAAA".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("AAAAAAAAAAA", "Fresh A"))),
    });
    app.drain_messages(&ctx);
    assert!(!app.loading_watch);
    assert_eq!(app.watch.as_ref().unwrap().details.title, "Fresh A");

    // Rapid caption toggle 0 -> 1 -> Off drops late track 0 cues.
    app.select_caption(Some(0), &ctx);
    let stale_cap_gen = app.captions_gen;
    app.select_caption(None, &ctx);
    app.backend.send_test(BgMessage::Captions {
        epoch: app.account_epoch,
        gen_id: stale_cap_gen,
        video_id: "AAAAAAAAAAA".into(),
        idx: 0,
        res: Ok(vec![CaptionCue {
            start_ms: 0,
            end_ms: 1000,
            text: "stale cue".into(),
        }]),
    });
    app.drain_messages(&ctx);
    assert!(app.caption_cues.is_empty());

    // Cancellation errors never flash a UI error banner.
    app.backend.send_test(BgMessage::Error(AppError::Cancelled));
    app.drain_messages(&ctx);
    assert!(app.error.is_none());

    // Sign-out bumps account_epoch and drops pre-signout Feed / AccountName responses.
    app.navigate(Route::Feed(BrowseTab::Home), &ctx);
    let pre_signout_epoch = app.account_epoch;
    let pre_list_gen = app.list_gen;
    app.backend.api.set_account(Some(Session::new(
        "SAPISID=abc".into(),
        Some("@alice".into()),
    )));
    app.apply_actions(vec![UiAction::SignOut], &ctx);
    assert!(app.account_epoch > pre_signout_epoch);
    assert!(app.account_name.is_none());
    assert!(app.backend.api.account().is_none());

    app.backend.send_test(BgMessage::AccountMetadata {
        epoch: pre_signout_epoch,
        login_id: 1,
        name: Some("@stale_alice".into()),
        avatar: None,
    });
    app.backend.send_test(BgMessage::Feed {
        epoch: pre_signout_epoch,
        gen_id: pre_list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage {
            videos: vec![VideoCard {
                id: "AAAAAAAAAAA".into(),
                title: "Stale Feed".into(),
                channel: "Ch".into(),
                meta: String::new(),
                duration: String::new(),
                thumbnail_url: String::new(),
                ..Default::default()
            }],
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert!(app.account_name.is_none());
    assert!(app.feed_cards.is_empty());

    // Stale RecoveredStreams for an old watch_gen never replaces the active video streams.
    app.navigate(Route::Watch("AAAAAAAAAAA".into()), &ctx);
    let old_gen = app.watch_gen;
    app.navigate(Route::Watch("BBBBBBBBBBB".into()), &ctx);
    let b_gen = app.watch_gen;
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: b_gen,
        video_id: "BBBBBBBBBBB".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("BBBBBBBBBBB", "Video B"))),
    });
    app.drain_messages(&ctx);
    app.backend.send_test(BgMessage::RecoveredStreams {
        epoch: app.account_epoch,
        gen_id: old_gen,
        video_id: "AAAAAAAAAAA".into(),
        res: Ok(Box::new(
            mock_watch("AAAAAAAAAAA", "Stale Recovery").streams,
        )),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.watch.as_ref().unwrap().streams.video_id, "BBBBBBBBBBB");

    // Selected audio language resets cleanly when navigating to a new video.
    app.apply_actions(vec![UiAction::SelectAudioLang(Some("es".into()))], &ctx);
    assert_eq!(app.audio_lang.as_deref(), Some("es"));
    app.navigate(Route::Watch("CCCCCCCCCCC".into()), &ctx);
    assert_eq!(app.audio_lang, None);
}

#[test]
fn playback_controls_stats_audio_hdr_and_autoplay_advance() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = YtApp::new_headless();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 1200.0))),
        ..Default::default()
    };

    app.navigate(Route::Watch("AAAAAAAAAAA".into()), &ctx);
    let mut load = mock_watch("AAAAAAAAAAA", "Current Video");
    load.details.related.push(VideoCard {
        id: "NEXTVIDEO01".into(),
        title: "Next Up".into(),
        channel: "Channel".into(),
        meta: String::new(),
        duration: String::new(),
        thumbnail_url: String::new(),
        ..Default::default()
    });
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "AAAAAAAAAAA".into(),
        sub_seq: 0,
        res: Ok(Box::new(load)),
    });
    ctx.run_ui(raw.clone(), |ui| app.draw_app(ui, None))
        .textures_delta
        .clear();

    // Audio, speed, HDR tone mapping, interpolation, and audio device state clamping & updates.
    app.apply_actions(
        vec![
            UiAction::SetVolume(150.0),
            UiAction::SetSpeed(3.5),
            UiAction::ToggleLoudnorm,
            UiAction::SelectToneMapping(ToneMapping::Bt2390),
            UiAction::ToggleInterpolation,
            UiAction::SelectAudioDevice("wasapi/headset".into()),
        ],
        &ctx,
    );
    assert_eq!(app.volume, 100.0);
    assert_eq!(app.speed, 2.0);
    assert!(app.loudnorm);
    assert_eq!(app.tone_mapping, ToneMapping::Bt2390);
    assert!(app.interpolation);
    assert_eq!(app.selected_audio_device, "wasapi/headset");

    app.apply_actions(
        vec![UiAction::SetVolume(-10.0), UiAction::SetSpeed(0.1)],
        &ctx,
    );
    assert_eq!(app.volume, 0.0);
    assert_eq!(app.speed, 0.25);

    // ToggleStats renders the Stats for Nerds drawer in UI; button lives in Playback settings gear menu.
    app.apply_actions(vec![UiAction::ToggleStats], &ctx);
    assert!(app.show_stats);
    let mut out = ctx.run_ui(raw.clone(), |ui| app.draw_app(ui, None));
    out.textures_delta.clear();
    assert!(center_for_label(&out, "Playback settings").is_some());
    assert!(center_for_label(&out, "Stats for Nerds").is_some());

    // Frame step pauses user intent; Stop clears back to Idle.
    app.apply_actions(vec![UiAction::FrameStep(true)], &ctx);
    assert!(app.playback.user_paused);
    app.apply_actions(vec![UiAction::Stop], &ctx);
    assert_eq!(app.playback.phase, PlaybackPhase::Idle);
    assert_eq!(app.status.phase, PlaybackPhase::Idle);

    // Re-enabling HW decode after fallback clears fallback counter.
    app.hwdec_on = false;
    app.playback.hwdec_fallbacks = 1;
    app.apply_actions(vec![UiAction::ToggleHwdec], &ctx);
    assert!(app.hwdec_on);
    assert_eq!(app.playback.hwdec_fallbacks, 0);

    // Loop suppresses autoplay; disabling loop allows clean EOF to navigate to related[0].
    app.playback.begin_load(
        "mem://a".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.handle_mpv_signals(&[MpvSignal::StartFile {
        playlist_entry_id: 1,
        path: "mem://a".into(),
    }]);
    app.playback.phase = PlaybackPhase::Playing;
    app.apply_actions(vec![UiAction::ToggleLoop, UiAction::ToggleAutoplay], &ctx);
    assert!(app.loop_enabled && app.autoplay_next);
    app.handle_mpv_signals(&[MpvSignal::EndFile {
        playlist_entry_id: 1,
        reason: EndReason::Eof,
        error_code: 0,
        error_text: String::new(),
    }]);
    assert_eq!(app.pending_autoplay, None);

    app.playback.begin_load(
        "mem://a".into(),
        2,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.handle_mpv_signals(&[MpvSignal::StartFile {
        playlist_entry_id: 2,
        path: "mem://a".into(),
    }]);
    app.playback.phase = PlaybackPhase::Playing;
    app.apply_actions(vec![UiAction::ToggleLoop], &ctx);
    app.handle_mpv_signals(&[MpvSignal::EndFile {
        playlist_entry_id: 2,
        reason: EndReason::Eof,
        error_code: 0,
        error_text: String::new(),
    }]);
    assert_eq!(app.pending_autoplay.as_deref(), Some("NEXTVIDEO01"));
    app.search_input = "draft during autoplay".into();
    let mut next_out = ctx.run_ui(raw, |ui| app.draw_app(ui, None));
    next_out.textures_delta.clear();
    assert_eq!(*app.current_route(), Route::Watch("NEXTVIDEO01".into()));
    assert_eq!(app.search_input, "draft during autoplay");
}

#[test]
fn buffer_profile_abr_downgrade_manual_lock_and_stats_render_cleanly() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = YtApp::new_headless();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 1200.0))),
        ..Default::default()
    };

    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    let mut load = mock_watch("5C_HPTJg5ek", "ABR Test Video");
    load.streams.videos = vec![
        MediaFormat {
            itag: 401,
            is_video: true,
            codec: "av01".into(),
            width: 3840,
            height: 2160,
            quality_tier: 2160,
            fps: 60,
            bitrate: 18_000_000,
            content_length: Some(50_000_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
            url: "https://rr1.googlevideo.com/videoplayback?sig=SECRET_SIG".into(),
        },
        MediaFormat {
            itag: 399,
            is_video: true,
            codec: "av01".into(),
            width: 1920,
            height: 1080,
            quality_tier: 1080,
            fps: 60,
            bitrate: 4_500_000,
            content_length: Some(15_000_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
            url: "https://rr1.googlevideo.com/videoplayback?sig=SECRET_SIG_1080".into(),
        },
    ];
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(load)),
    });
    app.drain_messages(&ctx);

    // 1. Buffer profile selection updates telemetry budget & profile.
    app.apply_actions(
        vec![UiAction::SelectBufferProfile(BufferProfile::LowLatency)],
        &ctx,
    );
    assert_eq!(app.buffer_profile, BufferProfile::LowLatency);
    assert_eq!(app.net_telemetry.profile, BufferProfile::LowLatency);
    assert_eq!(
        app.net_telemetry.http_budget_bytes,
        BufferProfile::LowLatency.budgets().total_http_bytes
    );

    // 2. Playing -> Buffering -> Playing records mid-playback rebuffer count and duration.
    app.playback.begin_load(
        "mem://a".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "mem://a".into(),
        },
        MpvSignal::FileLoaded {
            path: "mem://a".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    app.status.buffering = true;
    app.handle_mpv_signals(&[]);
    assert_eq!(app.rebuffer_count, 1);
    std::thread::sleep(std::time::Duration::from_millis(10));
    app.status.buffering = false;
    app.handle_mpv_signals(&[]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert!(app.rebuffer_ms >= 5);

    // Sustained low throughput must NOT trigger ABR during Seeking phase, only during Playing.
    app.current_quality_tier = 2160;
    app.video_bitrate = 18_000_000;
    app.audio_bitrate = 128_000;
    app.status.cache_secs = 2.0;
    app.status.paused = false;
    app.playback.user_paused = false;
    app.net_telemetry.est_bps = 7_000_000.0;
    app.net_telemetry.downloaded_bytes = 2_000_000;
    let t0 = std::time::Instant::now();
    app.playback.phase = PlaybackPhase::Seeking;
    app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
    app.evaluate_abr(t0);
    app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
    app.evaluate_abr(t0 + std::time::Duration::from_secs(3));
    assert_eq!(app.abr_max_height, None);

    app.playback.phase = PlaybackPhase::Playing;
    app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
    app.evaluate_abr(t0);
    app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
    app.evaluate_abr(t0 + std::time::Duration::from_secs(3));
    assert_eq!(app.abr_max_height, Some(1080));
    assert!(
        app.abr_note
            .as_deref()
            .is_some_and(|n| n.contains("2160p -> 1080p"))
    );

    // 4. Manual quality overrides ABR and prevents auto downgrades.
    app.apply_actions(
        vec![UiAction::SelectQuality(QualityMode::Manual {
            height: 2160,
            fps: Some(60),
        })],
        &ctx,
    );
    assert_eq!(app.abr_max_height, None);
    assert_eq!(app.abr_note, None);
    app.current_quality_tier = 2160;
    app.last_abr_eval = t0;
    app.evaluate_abr(t0 + std::time::Duration::from_secs(30));
    assert_eq!(app.abr_max_height, None);

    // 5. Stats for Nerds displays network metrics with zero URL/credential leakage.
    app.apply_actions(vec![UiAction::ToggleStats], &ctx);
    ctx.run_ui(raw.clone(), |ui| app.draw_app(ui, None))
        .textures_delta
        .clear();
    let mut out = ctx.run_ui(raw, |ui| app.draw_app(ui, None));
    out.textures_delta.clear();
    let labels: Vec<String> = out
        .platform_output
        .accesskit_update
        .as_ref()
        .map(|u| {
            u.nodes
                .iter()
                .flat_map(|(_, n)| [n.label(), n.value()])
                .flatten()
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    assert!(
        labels.iter().any(|l| l.contains("Stats for Nerds")),
        "missing Stats header in {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l.contains("Net Est:")),
        "missing Net Est in {labels:?}"
    );
    assert!(labels.iter().any(|l| l.contains("Buffers:")));
    assert!(labels.iter().any(|l| l.contains("Cache Hit/Miss:")));
    for l in &labels {
        assert!(!l.contains("https://"), "unexpected URL leak in {l:?}");
        assert!(!l.contains("SECRET_SIG"));
        assert!(!l.contains("SAPISID"));
        assert!(!l.contains("Cookie"));
    }
}

#[test]
fn failed_read_tail_jump_cannot_complete_or_retarget_recovery() {
    for failure in [
        MpvSignal::EofReached(true),
        MpvSignal::EndFile {
            playlist_entry_id: 1,
            reason: EndReason::Error,
            error_code: -1,
            error_text: "HTTP 403".into(),
        },
    ] {
        let mut app = YtApp::new_headless();
        app.watch = Some(mock_watch("5C_HPTJg5ek", "Interrupted"));
        app.playback.begin_load(
            "ytchunk://1".into(),
            1,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        app.status.duration = 1344.0;
        app.status.time_pos = 120.47;
        app.handle_mpv_signals(&[
            MpvSignal::StartFile {
                playlist_entry_id: 1,
                path: "ytchunk://1".into(),
            },
            MpvSignal::FileLoaded {
                path: "ytchunk://1".into(),
            },
            MpvSignal::PlaybackRestart,
        ]);
        // The bad property can arrive one drain before the error.
        app.status.time_pos = 1343.6;
        app.handle_mpv_signals(&[]);
        assert_eq!(app.status.time_pos, 120.47);
        app.status.time_pos = 1344.0;
        app.status.eof_reached = true;
        app.handle_mpv_signals(&[failure]);
        app.status.eof_reached = false;
        app.handle_mpv_signals(&[MpvSignal::PlaybackRestart, MpvSignal::EofReached(true)]);
        assert_eq!(app.playback.phase, PlaybackPhase::Recovering);
        assert_eq!(app.playback.recovery_pos, Some(120.47));
        assert_eq!(app.playback.recovery_attempts, 1);
        assert_ne!(app.last_ended_stream_epoch, 1);
        assert!(app.pending_autoplay.is_none());
    }
}

#[test]
fn stops_quick_recovery_loop_after_brief_restarts() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Recovery Cap Test"))),
    });
    app.drain_messages(&ctx);

    for attempt in 1..=3 {
        app.playback.begin_load(
            format!("ytchunk://{attempt}"),
            attempt as u64,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            attempt > 1,
        );
        app.handle_mpv_signals(&[
            MpvSignal::StartFile {
                playlist_entry_id: attempt as i64,
                path: format!("ytchunk://{attempt}"),
            },
            MpvSignal::FileLoaded {
                path: format!("ytchunk://{attempt}"),
            },
            MpvSignal::PlaybackRestart,
        ]);
        app.handle_mpv_signals(&[MpvSignal::EndFile {
            playlist_entry_id: attempt as i64,
            reason: EndReason::Error,
            error_code: -1,
            error_text: "403 mid-stream".into(),
        }]);
        assert_eq!(app.playback.phase, PlaybackPhase::Recovering);
        assert!(app.error.is_none());
    }

    // 4th quick failure after a brief restart breaks out of recovery loop into Error.
    app.playback.begin_load(
        "ytchunk://4".into(),
        4,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        true,
    );
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 4,
            path: "ytchunk://4".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://4".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    app.handle_mpv_signals(&[MpvSignal::EndFile {
        playlist_entry_id: 4,
        reason: EndReason::Error,
        error_code: -1,
        error_text: "403 mid-stream".into(),
    }]);
    assert_eq!(app.playback.phase, PlaybackPhase::Error);
    assert!(app.error.is_some());
}

#[test]
fn expiring_stream_url_triggers_immediate_recovery_instead_of_stale_load() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);

    let now = crate::streams::resolver::now_unix_secs().unwrap();
    let mut load = mock_watch("5C_HPTJg5ek", "Expiry Check");
    load.streams.videos = vec![MediaFormat {
        itag: 399,
        is_video: true,
        codec: "av01".into(),
        width: 1920,
        height: 1080,
        quality_tier: 1080,
        fps: 60,
        bitrate: 2_000_000,
        content_length: Some(1_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 8,
        audio_lang: None,
        audio_label: None,
        is_default_audio: false,
        url: format!(
            "https://rr1---sn.googlevideo.com/videoplayback?expire={}",
            now + 3600
        ),
    }];
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(load)),
    });
    app.drain_messages(&ctx);
    assert!(app.streams_clock_sane);
    assert_ne!(app.playback.phase, PlaybackPhase::Recovering);

    // Simulate an expired cached video URL before a quality switch.
    app.watch.as_mut().unwrap().streams.videos[0].url = format!(
        "https://rr1---sn.googlevideo.com/videoplayback?expire={}",
        now + 10
    );
    app.status.time_pos = 18.0;
    app.load_stream_quality(QualityMode::BestAvailable, None, true, false);
    assert_eq!(app.playback.phase, PlaybackPhase::Recovering);
    assert!(app.playback.recovery_due.is_some());
    assert_eq!(app.playback.recovery_pos, Some(18.0));
}

#[test]
fn sign_out_and_login_reset_watch_playback_and_reject_stale_account_watch() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    // 1. SignOut while on Watch clears active watch/streams/likes and re-resolves under new epoch.
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    let old_epoch = app.account_epoch;
    let old_gen = app.watch_gen;
    app.backend.send_test(BgMessage::Watch {
        epoch: old_epoch,
        gen_id: old_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Signed-in Watch"))),
    });
    app.drain_messages(&ctx);
    assert!(app.watch.is_some());
    app.account_rating
        .confirm_for("5C_HPTJg5ek", crate::api::AccountRating::Liked);
    app.playback.phase = PlaybackPhase::Playing;

    app.apply_actions(vec![UiAction::SignOut], &ctx);
    assert!(app.account_epoch > old_epoch);
    assert_eq!(app.account_name, None);
    assert!(app.watch.is_none());
    assert_eq!(app.account_rating.liked_flag(), None);
    assert_eq!(app.playback.phase, PlaybackPhase::Resolving);

    // Late completion from the pre-sign-out epoch must be ignored.
    app.backend.send_test(BgMessage::Watch {
        epoch: old_epoch,
        gen_id: old_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Stale Watch"))),
    });
    app.drain_messages(&ctx);
    assert!(app.watch.is_none());

    // 2. SignOut on Home while a Mini-player Watch is loaded stops playback and clears watch.
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Mini Watch"))),
    });
    app.drain_messages(&ctx);
    assert!(app.watch.is_some());
    app.playback.phase = PlaybackPhase::Playing;
    app.navigate(Route::Feed(BrowseTab::Home), &ctx);
    app.apply_actions(vec![UiAction::SignOut], &ctx);
    assert!(app.watch.is_none());
    assert_eq!(app.playback.phase, PlaybackPhase::Idle);

    // 3. LoginResult with stale vault epoch 0 clears prior watch state cleanly and bumps epoch.
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    let ep_before_login = app.account_epoch;
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Anon Watch"))),
    });
    app.drain_messages(&ctx);
    assert!(app.watch.is_some());
    let _ = Session::bump_epoch();
    app.backend
        .send_test(BgMessage::LoginResult(Ok(Session::new(
            "SAPISID=tok".into(),
            Some("@alice".into()),
        ))));
    // Force stale vault epoch so LoginResult test does not write host credential store.
    let _ = Session::bump_epoch();
    app.drain_messages(&ctx);
    assert!(app.account_epoch > ep_before_login);
    assert_eq!(app.account_name.as_deref(), Some("@alice"));
    assert!(app.watch.is_none());
    assert_eq!(app.playback.phase, PlaybackPhase::Resolving);
    // Clean up test account from backend so drop does not affect anything.
    let _ = app.backend.api.set_account_with_vault_epoch(None, 0);
}

#[test]
fn power_mode_switches_budgets_and_respects_pinned_quality() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.apply_actions(
        vec![UiAction::SelectPowerMode(PowerMode::BatterySaver)],
        &ctx,
    );
    assert_eq!(app.power_mode, PowerMode::BatterySaver);
    assert_eq!(app.buffer_profile, BufferProfile::MemorySaver);
    assert_eq!(app.quality, QualityMode::BatterySaver);

    // Explicit user quality selection must not be overridden by subsequent PowerMode changes.
    app.apply_actions(
        vec![UiAction::SelectQuality(QualityMode::Manual {
            height: 1080,
            fps: Some(60),
        })],
        &ctx,
    );
    app.apply_actions(
        vec![UiAction::SelectPowerMode(PowerMode::MaxPerformance)],
        &ctx,
    );
    assert_eq!(app.power_mode, PowerMode::MaxPerformance);
    assert_eq!(app.buffer_profile, BufferProfile::Unstable);
    assert_eq!(
        app.quality,
        QualityMode::Manual {
            height: 1080,
            fps: Some(60)
        }
    );
}

#[test]
fn virtualized_large_feed_and_comments_cull_offscreen_items() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.feed_cards = (0..250)
        .map(|i| VideoCard {
            id: format!("VID{:08}", i),
            title: format!("Video Item #{i}"),
            channel: "PerfChannel".into(),
            meta: "100K views".into(),
            duration: "10:00".into(),
            thumbnail_url: String::new(),
            ..Default::default()
        })
        .collect();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 650.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw.clone(), |ui| app.draw_app(ui, None));
    out.textures_delta.clear();

    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Large Comments"))),
    });
    app.drain_messages(&ctx);
    app.comments = (0..120)
        .map(|i| crate::api::Comment {
            author: format!("User{i}"),
            published: "1 day ago".into(),
            text: format!("Comment line {i} testing offscreen culling height cache"),
            likes: "5".into(),
            ..Default::default()
        })
        .collect();
    let mut c1 = ctx.run_ui(raw.clone(), |ui| app.draw_app(ui, None));
    c1.textures_delta.clear();
    assert_eq!(app.comment_heights.len(), 120);
    assert!(app.comment_heights.iter().all(|&(_, h)| h > 0.0));
    let mut c2 = ctx.run_ui(raw, |ui| app.draw_app(ui, None));
    c2.textures_delta.clear();
}

struct TestStorageDir(std::path::PathBuf);
impl TestStorageDir {
    fn new(tag: &str) -> Self {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("yt_rs_app_st_{tag}_{}_{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TestStorageDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wait_snapshot_ready(app: &mut YtApp) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        app.drain_storage_for_test();
        if app.lib.snapshot_ready {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("storage snapshot did not arrive (err={:?})", app.error);
}

#[test]
fn persists_settings_history_and_resume_across_headless_restart() {
    let dir = TestStorageDir::new("restart");
    {
        let mut app = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app);

        let ctx = egui::Context::default();
        app.apply_actions(
            vec![
                UiAction::SetVolume(65.0),
                UiAction::SetSpeed(1.5),
                UiAction::ToggleSponsorBlock,
            ],
            &ctx,
        );
        app.flush_dirty_settings(true);

        app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: "5C_HPTJg5ek".into(),
            sub_seq: 0,
            res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Persistent Video"))),
        });
        app.drain_messages(&ctx);
        app.playback.phase = crate::mpv::state::PlaybackPhase::Playing;
        app.status.duration = 200.0;
        app.status.seekable = true;
        app.status.time_pos = 45.0;
        app.flush_playback_progress(true);
        app.flush_and_shutdown_storage();
    }

    let mut app2 = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app2);
    assert!((app2.volume - 65.0).abs() < 0.01);
    assert!((app2.speed - 1.5).abs() < 0.01);
    assert!(!app2.sponsor_skip);
    assert!(
        app2.lib
            .history_items
            .iter()
            .any(|h| h.video_id == "5C_HPTJg5ek" && (h.position_secs - 45.0).abs() < 0.1)
    );

    let ctx = egui::Context::default();
    app2.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        app2.drain_storage_for_test();
        if app2.lib.pending_resume_seek.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        app2.lib
            .pending_resume_seek
            .as_ref()
            .is_some_and(|(id, pos, _)| id == "5C_HPTJg5ek" && (*pos - 45.0).abs() < 0.1)
    );
    app2.flush_and_shutdown_storage();
}

/// WIN-FP4.5D6-001 regression: the `UiAction::AddCardToPlaylist` emitted by the video
/// three-dot menu must add the exact video to the selected local playlist, reconcile the
/// updated collection summary, follow existing duplicate rules, and persist across restart.
#[test]
fn fp45d6_add_card_to_playlist_persists_reconciles_and_dedups() {
    use crate::storage::{StoragePaths, repo_library, schema};

    let dir = TestStorageDir::new("fp45d6-add-playlist");
    let card = VideoCard {
        id: "5C_HPTJg5ek".into(),
        title: "Rust in 100 Seconds".into(),
        channel: "Fireship".into(),
        meta: "2.7M views".into(),
        duration: "02:29".into(),
        thumbnail_url: String::new(),
        ..Default::default()
    };
    let cid;
    {
        let mut app = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app);
        let ctx = egui::Context::default();

        app.apply_actions(vec![UiAction::CreatePlaylist("Focus Mix".into())], &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            app.drain_storage_for_test();
            if app.lib.collections.iter().any(|c| {
                c.name == "Focus Mix" && c.kind == crate::storage::CollectionKind::Playlist
            }) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        cid = app
            .lib
            .collections
            .iter()
            .find(|c| c.name == "Focus Mix")
            .map(|c| c.id)
            .expect("Focus Mix playlist missing");

        app.apply_actions(
            vec![UiAction::AddCardToPlaylist {
                collection_id: cid,
                card: card.clone(),
            }],
            &ctx,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            app.drain_storage_for_test();
            if app
                .lib
                .collections
                .iter()
                .any(|c| c.id == cid && c.item_count == 1)
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            app.lib
                .collections
                .iter()
                .any(|c| c.id == cid && c.item_count == 1),
            "CollectionsChanged must reconcile the updated playlist count: {:?}",
            app.lib.collections
        );

        // Existing duplicate rule: re-adding the same video is ignored (INSERT OR IGNORE).
        app.apply_actions(
            vec![UiAction::AddCardToPlaylist {
                collection_id: cid,
                card: card.clone(),
            }],
            &ctx,
        );
        // Invalid video ids are ignored honestly instead of creating a junk row.
        app.apply_actions(
            vec![UiAction::AddCardToPlaylist {
                collection_id: cid,
                card: VideoCard {
                    id: "short".into(),
                    ..card.clone()
                },
            }],
            &ctx,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            app.drain_storage_for_test();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            app.lib
                .collections
                .iter()
                .any(|c| c.id == cid && c.item_count == 1),
            "duplicate/invalid adds must not change the count: {:?}",
            app.lib.collections
        );
        app.flush_and_shutdown_storage();
    }

    // The addition persists after application restart.
    let paths = StoragePaths::for_root(&dir.0);
    let mut app2 = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app2);
    assert!(
        app2.lib
            .collections
            .iter()
            .any(|c| c.id == cid && c.item_count == 1),
        "playlist item must survive restart: {:?}",
        app2.lib.collections
    );
    app2.flush_and_shutdown_storage();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    let items = repo_library::query_collection_items(&db, cid, "", 10, 0).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].video_id, "5C_HPTJg5ek");
    assert_eq!(items[0].title, "Rust in 100 Seconds");
}

#[test]
fn isolates_profiles_and_private_session_writes_nothing() {
    let dir = TestStorageDir::new("privacy");
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);
    let ctx = egui::Context::default();

    app.record_search_term("public rust query");
    app.navigate(Route::Watch("AAAAAAAAAAA".into()), &ctx);
    app.watch = Some(mock_watch("AAAAAAAAAAA", "Public Video"));
    app.playback.phase = crate::mpv::state::PlaybackPhase::Playing;
    app.status.duration = 120.0;
    app.status.seekable = true;
    app.status.time_pos = 30.0;
    app.flush_playback_progress(true);

    app.storage
        .as_ref()
        .unwrap()
        .send(crate::storage::StorageCmd::CreateProfile {
            name: "Private Guest".into(),
        });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        app.drain_storage_for_test();
        if app.lib.profiles.len() >= 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let p2_id = app
        .lib
        .profiles
        .iter()
        .find(|p| p.name == "Private Guest")
        .unwrap()
        .id;
    app.switch_profile(p2_id);
    wait_snapshot_ready(&mut app);

    assert!(app.lib.history_items.is_empty());
    assert!(app.lib.search_history.is_empty());

    app.lib.private_mode = true;
    app.sync_privacy_and_global();
    app.record_search_term("secret private search");
    app.navigate(Route::Watch("BBBBBBBBBBB".into()), &ctx);
    app.watch = Some(mock_watch("BBBBBBBBBBB", "Secret Video"));
    app.playback.phase = crate::mpv::state::PlaybackPhase::Playing;
    app.status.duration = 120.0;
    app.status.seekable = true;
    app.status.time_pos = 50.0;
    app.flush_playback_progress(true);
    app.flush_dirty_settings(true);
    app.flush_and_shutdown_storage();

    let mut app2 = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app2);
    assert_eq!(app2.lib.active_profile_id, p2_id);
    assert!(app2.lib.history_items.is_empty());
    assert!(app2.lib.search_history.is_empty());
    app2.flush_and_shutdown_storage();
}

#[test]
fn retry_failed_watch_keeps_route_and_rejects_stale_completion() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = YtApp::new_headless();
    let id = "VID00000001";
    app.navigate(Route::Watch(id.into()), &ctx);
    let generation = app.watch_gen;
    let history = app.history.clone();
    let unavailable =
        AppError::Unavailable("playabilityStatus ERROR: This video is unavailable".into());
    assert_eq!(unavailable.user_message(), "This video is unavailable");
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: generation,
        video_id: id.into(),
        sub_seq: 0,
        res: Err(unavailable),
    });
    let mut out = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 840.0))),
            ..Default::default()
        },
        |ui| app.draw_app(ui, None),
    );
    out.textures_delta.clear();
    assert_eq!(app.status.phase, PlaybackPhase::Error);
    let retry = center_for_label(&out, "Retry playback").expect("retry button");
    click_pos(&ctx, retry, |ui| app.draw_app(ui, None));
    assert_eq!(app.history, history);
    assert_eq!(app.watch_gen, generation + 1);
    assert!(app.error.is_none() && app.loading_watch);
    assert_eq!(app.status.phase, PlaybackPhase::Resolving);
    app.apply_actions(vec![UiAction::RetryWatch], &ctx);
    assert_eq!(app.watch_gen, generation + 1);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: generation,
        video_id: id.into(),
        sub_seq: 0,
        res: Err(AppError::Network("old request".into())),
    });
    app.drain_messages(&ctx);
    assert!(app.error.is_none() && app.loading_watch);
}

#[test]
fn playlist_queue_advances_and_offline_watch_uses_cached_meta() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.lib.active_collection_id = Some(99);
    app.lib.collection_items = vec![
        crate::storage::CollectionItem {
            id: 1,
            collection_id: 99,
            video_id: "VID00000001".into(),
            position: 0,
            title: "Track One".into(),
            channel_name: "Ch".into(),
            duration: "2:00".into(),
            thumb_url: String::new(),
            added_at: 1,
        },
        crate::storage::CollectionItem {
            id: 2,
            collection_id: 99,
            video_id: "VID00000002".into(),
            position: 1,
            title: "Track Two".into(),
            channel_name: "Ch".into(),
            duration: "3:00".into(),
            thumb_url: String::new(),
            added_at: 2,
        },
    ];
    let ids = app
        .lib
        .collection_items
        .iter()
        .map(|item| crate::storage::QueueEntry {
            video_id: item.video_id.clone(),
            title: item.title.clone(),
            channel_name: item.channel_name.clone(),
            duration: item.duration.clone(),
            thumb_url: item.thumb_url.clone(),
            manual: false,
            unavailable: false,
        })
        .collect();
    app.start_collection_queue(ids, &ctx);
    assert_eq!(*app.current_route(), Route::Watch("VID00000001".into()));

    app.backend.send_test(BgMessage::WatchCachedMeta {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "VID00000001".into(),
        details: Box::new(mock_watch("VID00000001", "Offline Cached Title").details),
        reason: "network offline".into(),
    });
    app.drain_messages(&ctx);
    assert_eq!(
        app.watch.as_ref().unwrap().details.title,
        "Offline Cached Title"
    );
    assert!(app.lib.offline_notice.as_deref().is_some_and(
        |s| s.contains("Offline") && s.contains("does not make video playback available")
    ));

    let previous_gen = app.watch_gen;
    app.apply_actions(vec![UiAction::RetryWatch], &ctx);
    assert!(app.loading_watch && app.watch.is_none());
    assert_eq!(app.watch_gen, previous_gen + 1);
    assert_eq!(app.next_queue_video().as_deref(), Some("VID00000002"));
    assert_eq!(app.next_queue_video(), None);
}

#[test]
fn fp45d6b1_search_mixed_entries_accumulate_and_continuations_append_without_duplicates() {
    use crate::api::{BrowsePage, DiscoveryLink, RemoteTarget};
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let make = |id: &str| VideoCard {
        id: id.into(),
        title: id.into(),
        channel: String::new(),
        meta: String::new(),
        duration: String::new(),
        thumbnail_url: String::new(),
        ..Default::default()
    };
    let playlist = FeedEntry::Playlist(DiscoveryLink {
        title: "Playlist B".into(),
        target: RemoteTarget::Playlist("PLbbbbbbbb1".into()),
        owner: "Owner B".into(),
        video_count: "12 videos".into(),
        thumb_url: "https://i.ytimg.com/vi/a/hqdefault.jpg".into(),
    });
    let channel = FeedEntry::Channel(DiscoveryLink {
        title: "Channel D".into(),
        target: RemoteTarget::Channel("UC0123456789012345678901".into()),
        owner: String::new(),
        video_count: String::new(),
        thumb_url: String::new(),
    });

    // First page: Video A -> Playlist B -> Video C -> Channel D in exact upstream order.
    app.navigate(Route::Search("mixed query".into()), &ctx);
    app.backend.send_test(BgMessage::Search {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        query: "mixed query".into(),
        cards: Ok(BrowsePage {
            entries: vec![
                FeedEntry::from_card(make("aaaaaaaaaaa")),
                playlist,
                FeedEntry::from_card(make("ccccccccccc")),
                channel,
            ],
            continuation: Some("p2".into()),
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    let kind = |entry: &FeedEntry| match entry {
        FeedEntry::Video(_) => "video",
        FeedEntry::Live(_) => "live",
        FeedEntry::Short(_) => "short",
        FeedEntry::ShortsShelf(_) => "shorts-shelf",
        FeedEntry::Shelf(_) => "shelf",
        FeedEntry::Playlist(_) => "playlist",
        FeedEntry::Mix(_) => "mix",
        FeedEntry::Channel(_) => "channel",
    };
    assert_eq!(
        app.discovery
            .page
            .entries
            .iter()
            .map(kind)
            .collect::<Vec<_>>(),
        ["video", "playlist", "video", "channel"]
    );
    // The unchanged Search UI keeps consuming the order-preserving projections.
    assert_eq!(
        app.search_cards
            .iter()
            .map(|card| card.id.as_str())
            .collect::<Vec<_>>(),
        ["aaaaaaaaaaa", "ccccccccccc"]
    );
    assert_eq!(app.discovery.page.links.len(), 2);
    assert_eq!(app.discovery.page.links[0].title, "Playlist B");
    assert_eq!(app.discovery.page.links[1].title, "Channel D");
    assert!(app.discovery.page.continuation.is_some());

    // Continuation fragment: a duplicate of Video C, a new live stream and a new video,
    // appended in fragment order with the duplicate dropped (no re-ordering, no dupes).
    app.load_next_browse_page(&ctx);
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: true,
        sub_seq: 0,
        result: Ok(BrowsePage {
            entries: vec![
                FeedEntry::from_card(make("ccccccccccc")),
                FeedEntry::from_card(VideoCard {
                    id: "ddddddddddd".into(),
                    title: "Live D".into(),
                    is_live: true,
                    ..Default::default()
                }),
                FeedEntry::from_card(make("eeeeeeeeeee")),
            ],
            continuation: None,
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(
        app.discovery
            .page
            .entries
            .iter()
            .map(|entry| entry.dedup_key())
            .collect::<Vec<_>>(),
        [
            "v:aaaaaaaaaaa",
            "p:PLbbbbbbbb1",
            "v:ccccccccccc",
            "c:UC0123456789012345678901",
            "v:ddddddddddd",
            "v:eeeeeeeeeee"
        ]
    );
    assert_eq!(app.search_cards.len(), 4);
    assert!(matches!(
        &app.discovery.page.entries[4],
        FeedEntry::Live(c) if c.id == "ddddddddddd"
    ));
    assert!(app.discovery.page.continuation.is_none());

    // Filter changes reset the ordered accumulation (no stale entries leak into the new page).
    app.apply_actions(
        vec![UiAction::FilterSearch(crate::api::SearchFilter::Videos)],
        &ctx,
    );
    assert!(app.discovery.page.entries.is_empty());
    assert!(app.search_cards.is_empty());
}

#[test]
fn fp45d6b2_search_continuation_guards_in_flight_failure_and_filter_reset() {
    use crate::api::{BrowsePage, DiscoveryLink, RemoteTarget};
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Search("guard query".into()), &ctx);
    app.backend.send_test(BgMessage::Search {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        query: "guard query".into(),
        cards: Ok(BrowsePage {
            entries: vec![FeedEntry::Playlist(DiscoveryLink {
                title: "PL One".into(),
                target: RemoteTarget::Playlist("PL00001".into()),
                owner: "Owner".into(),
                video_count: "3 videos".into(),
                thumb_url: String::new(),
            })],
            continuation: Some("tok_fail".into()),
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.discovery.page.entries.len(), 1);
    assert!(!app.loading_list);

    // First load starts in-flight request; second call while in-flight is ignored.
    app.load_next_browse_page(&ctx);
    assert!(app.loading_list);
    assert_eq!(app.discovery.in_flight.as_deref(), Some("tok_fail"));
    app.load_next_browse_page(&ctx);
    assert_eq!(app.discovery.in_flight.as_deref(), Some("tok_fail"));

    // Failed append latches failed_continuation so automatic retries stop.
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: true,
        sub_seq: 0,
        result: Err(AppError::Network("timeout".into())),
    });
    app.drain_messages(&ctx);
    assert!(!app.loading_list);
    assert!(app.discovery.in_flight.is_none());
    assert_eq!(
        app.discovery.failed_continuation.as_deref(),
        Some("tok_fail")
    );
    app.load_next_browse_page(&ctx);
    assert!(!app.loading_list);
    assert!(app.discovery.in_flight.is_none());

    // Changing filter clears failed_continuation and entries.
    app.apply_actions(
        vec![UiAction::FilterSearch(crate::api::SearchFilter::Playlists)],
        &ctx,
    );
    assert!(app.discovery.failed_continuation.is_none());
    assert!(app.discovery.page.entries.is_empty());
}

#[test]
fn discovery_preserves_order_on_append_and_rejects_stale_pages() {
    use crate::api::BrowsePage;
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let make = |id: &str| VideoCard {
        id: id.into(),
        title: id.into(),
        channel: String::new(),
        meta: String::new(),
        duration: String::new(),
        thumbnail_url: String::new(),
        ..Default::default()
    };
    app.navigate(Route::Search("test results".into()), &ctx);
    app.backend.send_test(BgMessage::Search {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        query: "test results".into(),
        cards: Ok(BrowsePage {
            entries: vec![FeedEntry::from_card(make("aaaaaaaaaaa"))],
            continuation: Some("more".into()),
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    app.load_next_browse_page(&ctx);
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: true,
        sub_seq: 0,
        result: Ok(BrowsePage {
            entries: vec![
                FeedEntry::from_card(make("aaaaaaaaaaa")),
                FeedEntry::from_card(make("bbbbbbbbbbb")),
            ],
            continuation: Some("more".into()),
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(
        app.search_cards
            .iter()
            .map(|card| card.id.as_str())
            .collect::<Vec<_>>(),
        ["aaaaaaaaaaa", "bbbbbbbbbbb"]
    );
    assert!(app.discovery.page.continuation.is_none());
    let old_generation = app.list_gen;
    app.navigate(Route::Watch("aaaaaaaaaaa".into()), &ctx);
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: old_generation,
        append: true,
        sub_seq: 0,
        result: Ok(BrowsePage {
            videos: vec![make("ccccccccccc")],
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    app.go_back(&ctx);
    assert_eq!(app.search_cards.len(), 2);
    assert!(!app.loading_list);
}

#[test]
fn queue_edits_preserve_the_current_slot_and_repeat() {
    use crate::storage::{QueueEntry, RepeatMode};
    let q = |id: &str| QueueEntry {
        video_id: id.into(),
        ..Default::default()
    };
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.start_collection_queue(vec![q("aaaaaaaaaaa"), q("bbbbbbbbbbb")], &ctx);
    app.enqueue("ccccccccccc".into(), true);
    let ids: Vec<&str> = app.lib.queue.iter().map(|e| e.video_id.as_str()).collect();
    assert_eq!(ids, ["aaaaaaaaaaa", "ccccccccccc", "bbbbbbbbbbb"]);
    app.move_queued(0, false);
    assert_eq!(app.lib.queue_idx, Some(1));
    assert_eq!(app.current_route().watch_id(), Some("aaaaaaaaaaa"));
    app.remove_queued(0);
    assert_eq!(app.lib.queue_idx, Some(0));
    assert_eq!(app.next_queue_video().as_deref(), Some("bbbbbbbbbbb"));
    app.lib.repeat_mode = RepeatMode::All;
    assert_eq!(app.next_queue_video().as_deref(), Some("aaaaaaaaaaa"));
}

#[test]
fn remote_playlist_import_preserves_first_occurrence_order_and_profile() {
    use crate::storage::{StoragePaths, portability, repo_library, schema};
    let dir = TestStorageDir::new("phase6-playlist-import");
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let mut db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    let second_profile = repo_library::create_profile(&mut db, "Second").unwrap();
    let videos = ["bbbbbbbbbbb", "aaaaaaaaaaa", "bbbbbbbbbbb"]
        .into_iter()
        .map(|id| VideoCard {
            id: id.into(),
            title: id.into(),
            channel: "Channel".into(),
            meta: String::new(),
            duration: "1:00".into(),
            thumbnail_url: String::new(),
            ..Default::default()
        })
        .collect();
    portability::import_remote_playlist(&mut db, 1, "Remote selection", videos).unwrap();
    let collections = repo_library::list_collections(&db, 1).unwrap();
    let collection = collections
        .iter()
        .find(|collection| collection.name == "Remote selection")
        .unwrap();
    let items = repo_library::query_collection_items(&db, collection.id, "", 10, 0).unwrap();
    assert_eq!(
        items
            .iter()
            .map(|item| item.video_id.as_str())
            .collect::<Vec<_>>(),
        ["bbbbbbbbbbb", "aaaaaaaaaaa"]
    );
    assert!(
        !repo_library::list_collections(&db, second_profile.id)
            .unwrap()
            .iter()
            .any(|collection| collection.name == "Remote selection")
    );
}

#[test]
fn large_local_library_pages_and_survives_cache_clear_and_restart() {
    use crate::storage::{COLLECTION_PAGE_SIZE, StoragePaths, repo_library, schema};
    use crate::ui::{LibrarySection, UiAction};

    fn measure(label: &str, mut query: impl FnMut()) {
        let mut samples: Vec<_> = (0..31)
            .map(|_| {
                let start = std::time::Instant::now();
                query();
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        samples.sort_unstable_by(f64::total_cmp);
        println!(
            "{label} p50={:.3} ms p95={:.3} ms",
            samples[15], samples[29]
        );
    }

    let dir = TestStorageDir::new("large-library");
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let mut db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    let playlist = repo_library::create_playlist(&db, 1, "Large local playlist").unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch(
        "CREATE TEMP TABLE fixture(n INTEGER PRIMARY KEY);
         INSERT INTO fixture WITH RECURSIVE seq(n) AS (
             VALUES(1) UNION ALL SELECT n + 1 FROM seq WHERE n < 12000
         ) SELECT n FROM seq;
         INSERT INTO watch_history(profile_id, video_id, title, last_watched_at)
             SELECT 1, printf('vid%08d', n), printf('Fixture video %d', n), n FROM fixture;
         INSERT INTO subscriptions(profile_id, channel_id, channel_name, subscribed_at)
             SELECT 1, printf('UC%022d', n), printf('Fixture channel %d', n), n
             FROM fixture WHERE n <= 3000;",
    )
    .unwrap();
    tx.execute(
        "INSERT INTO collection_items(collection_id, video_id, position, title, added_at)
         SELECT ?1, printf('vid%08d', n), n-1, printf('Fixture video %d', n), n FROM fixture",
        [playlist],
    )
    .unwrap();
    tx.commit().unwrap();

    measure("History 50", || {
        assert_eq!(
            repo_library::query_history(&db, 1, "", 50, 0)
                .unwrap()
                .len(),
            50
        );
    });
    measure("Playlist page at offset 11000", || {
        assert_eq!(
            repo_library::query_collection_items(&db, playlist, "", COLLECTION_PAGE_SIZE, 11000)
                .unwrap()
                .len(),
            COLLECTION_PAGE_SIZE
        );
    });
    measure("Playlist queue", || {
        assert_eq!(
            repo_library::collection_queue(&db, playlist, None)
                .unwrap()
                .len(),
            12000
        );
    });
    measure("Subscriptions 3000", || {
        assert_eq!(
            repo_library::list_subscriptions(&db, 1, "", crate::storage::SubscriptionSort::Name)
                .unwrap()
                .len(),
            3000
        );
    });
    let export = crate::storage::portability::build_portable_export(&db, 1).unwrap();
    assert_eq!(export.history.len(), 12000);
    assert_eq!(export.playlists[0].items.len(), 12000);
    drop(db);
    println!(
        "Library database bytes: {}",
        std::fs::metadata(paths.library_db_path()).unwrap().len()
    );

    let cache = schema::open_cache_db(&paths.cache_db_path()).unwrap();
    crate::storage::disk_cache::store_video_meta(
        &cache,
        "vid00000001",
        &mock_watch("vid00000001", "Cached title").details,
        schema::now_unix(),
    )
    .unwrap();
    drop(cache);

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);
    assert_eq!(app.lib.stats.meta_entry_count, 1);
    app.apply_actions(vec![UiAction::OpenLibrary(LibrarySection::Playlists)], &ctx);
    app.apply_actions(
        vec![UiAction::QueryCollectionItems {
            collection_id: playlist,
            query: String::new(),
            offset: 11000,
        }],
        &ctx,
    );

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while app.lib.collection_items.is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "playlist page never arrived"
        );
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.lib.collection_items.len(), COLLECTION_PAGE_SIZE);
    assert_eq!(app.lib.collection_items[0].position, 11000);
    assert!(app.lib.collection_has_next);
    let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| app.draw_app(ui, None));
    assert!(!frame.shapes.is_empty());
    frame.textures_delta.clear();

    app.apply_actions(vec![UiAction::ClearCachesOnly], &ctx);
    app.flush_and_shutdown_storage();
    let mut reopened = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut reopened);
    assert_eq!(reopened.lib.stats.meta_entry_count, 0);
    assert_eq!(reopened.lib.stats.history_count, 12000);
    assert_eq!(reopened.lib.stats.subscription_count, 3000);
    assert_eq!(
        reopened
            .lib
            .collections
            .iter()
            .find(|c| c.id == playlist)
            .unwrap()
            .item_count,
        12000
    );
    reopened.flush_and_shutdown_storage();
}

#[test]
fn queue_persistence_restore_repeat_modes_and_unavailable_skip_loop_guard() {
    use crate::mpv::state::{EndReason, MpvSignal, PendingRestore};
    use crate::storage::{AutoplayPolicy, QueueEntry, RepeatMode};
    let dir = TestStorageDir::new("phase6-queue-persist");
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);

    let q = |id: &str| QueueEntry {
        video_id: id.into(),
        title: format!("Title {id}"),
        channel_name: "Channel".into(),
        duration: "2:00".into(),
        thumb_url: String::new(),
        manual: true,
        unavailable: false,
    };
    app.apply_actions(
        vec![
            UiAction::SetPersistQueue(true),
            UiAction::SetAutoplayPolicy(AutoplayPolicy::QueueThenRelated),
        ],
        &ctx,
    );
    app.start_collection_queue(
        vec![q("aaaaaaaaaaa"), q("bbbbbbbbbbb"), q("ccccccccccc")],
        &ctx,
    );
    app.apply_actions(vec![UiAction::CycleRepeatMode], &ctx);
    assert_eq!(app.lib.repeat_mode, RepeatMode::All);
    app.apply_actions(vec![UiAction::CycleRepeatMode], &ctx);
    assert_eq!(app.lib.repeat_mode, RepeatMode::One);
    app.apply_actions(vec![UiAction::CycleRepeatMode], &ctx);
    assert_eq!(app.lib.repeat_mode, RepeatMode::Off);
    app.apply_actions(vec![UiAction::CycleRepeatMode], &ctx);
    assert_eq!(app.lib.repeat_mode, RepeatMode::All);
    app.flush_and_shutdown_storage();

    // Restart restores saved_queue when persist_queue is enabled.
    let mut reopened = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut reopened);
    assert!(reopened.lib.persist_queue);
    assert_eq!(reopened.lib.repeat_mode, RepeatMode::All);
    assert_eq!(reopened.lib.saved_queue.len(), 3);
    reopened.apply_actions(vec![UiAction::OpenQueue], &ctx);
    assert_eq!(*reopened.current_route(), Route::Queue);

    // Restoring saved queue into active playback and testing single-EOF guard + skip guard.
    reopened.start_collection_queue(
        vec![
            QueueEntry {
                video_id: "aaaaaaaaaaa".into(),
                ..Default::default()
            },
            QueueEntry {
                video_id: "bbbbbbbbbbb".into(),
                unavailable: true,
                ..Default::default()
            },
            QueueEntry {
                video_id: "ccccccccccc".into(),
                ..Default::default()
            },
        ],
        &ctx,
    );
    reopened.playback.begin_load(
        "mem://a".into(),
        10,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    reopened.handle_mpv_signals(&[MpvSignal::StartFile {
        playlist_entry_id: 10,
        path: "mem://a".into(),
    }]);
    reopened.playback.phase = PlaybackPhase::Playing;
    // Duplicate EOF signals on the same stream epoch must only advance once.
    reopened.handle_mpv_signals(&[
        MpvSignal::EndFile {
            playlist_entry_id: 10,
            reason: EndReason::Eof,
            error_code: 0,
            error_text: String::new(),
        },
        MpvSignal::EndFile {
            playlist_entry_id: 10,
            reason: EndReason::Eof,
            error_code: 0,
            error_text: String::new(),
        },
    ]);
    assert_eq!(reopened.pending_autoplay.as_deref(), Some("ccccccccccc"));

    // User Stop / Error / Redirect must never trigger autoplay.
    reopened.pending_autoplay = None;
    reopened.playback.begin_load(
        "mem://c".into(),
        11,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    reopened.handle_mpv_signals(&[MpvSignal::StartFile {
        playlist_entry_id: 11,
        path: "mem://c".into(),
    }]);
    reopened.playback.phase = PlaybackPhase::Playing;
    reopened.handle_mpv_signals(&[MpvSignal::EndFile {
        playlist_entry_id: 11,
        reason: EndReason::Stop,
        error_code: 0,
        error_text: String::new(),
    }]);
    assert_eq!(reopened.pending_autoplay, None);

    // If remaining items are unavailable, handle_unavailable_video stops cleanly without looping.
    reopened.lib.queue_idx = Some(0);
    reopened.handle_unavailable_video("aaaaaaaaaaa");
    assert_eq!(reopened.pending_autoplay.as_deref(), Some("ccccccccccc"));
    reopened.pending_autoplay = None;
    reopened.handle_unavailable_video("ccccccccccc");
    assert_eq!(reopened.pending_autoplay, None);
    reopened.flush_and_shutdown_storage();
}

#[test]
fn discovery_snapshot_scroll_refresh_error_and_offline_search_fallback() {
    use crate::api::{BrowsePage, SearchFilter};
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let make = |id: &str| VideoCard {
        id: id.into(),
        title: format!("Card {id}"),
        ..Default::default()
    };
    app.navigate(Route::Search("rustlang".into()), &ctx);
    app.backend.send_test(BgMessage::Search {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        query: "rustlang".into(),
        cards: Ok(BrowsePage {
            entries: vec![FeedEntry::from_card(make("aaaaaaaaaaa"))],
            continuation: Some("p2".into()),
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    app.discovery.filter = SearchFilter::Videos;
    app.discovery.scroll_y = 412.5;

    // Refresh error preserves existing cards instead of blanking the screen.
    app.apply_actions(vec![UiAction::RefreshBrowse], &ctx);
    app.backend.send_test(BgMessage::Search {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        query: "rustlang".into(),
        cards: Err(crate::error::AppError::Network("timeout".into())),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.search_cards.len(), 1);
    assert!(app.error.is_some());

    // Navigating to another discovery route swaps out search_cards; Back restores cards, filter, and scroll.
    app.navigate(Route::Feed(crate::backend::BrowseTab::Home), &ctx);
    assert!(app.search_cards.is_empty());
    app.go_back(&ctx);
    assert_eq!(app.search_cards.len(), 1);
    assert_eq!(app.discovery.filter, SearchFilter::Videos);
    assert_eq!(app.discovery.pending_scroll_y, Some(412.5));

    // Offline public search fallback displays cached hits with explicit offline banner.
    app.navigate(Route::Search("cached query".into()), &ctx);
    app.backend.send_test(BgMessage::SearchCached {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        query: "cached query".into(),
        entries: vec![crate::api::FeedEntry::from_card(make("bbbbbbbbbbb"))],
        is_stale: true,
    });
    app.drain_messages(&ctx);
    assert_eq!(app.search_cards[0].id, "bbbbbbbbbbb");
    assert!(
        app.lib
            .offline_notice
            .as_deref()
            .is_some_and(|s| s.contains("Offline"))
    );
}

#[test]
fn private_session_account_actions_content_filters_and_remote_playlist_play() {
    use crate::api::{AccountActionKind, BrowsePage, RemoteTarget};
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    // Confirmed account action updates Watch engagement; failed backend action does not.
    app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
    app.backend.send_test(BgMessage::AccountActionDone {
        epoch: app.account_epoch,
        video_id: Some("aqz-KE-bpKQ".into()),
        action: AccountActionKind::Like,
        res: Err(crate::error::AppError::Auth("rejected".into())),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.account_rating.liked_flag(), None);
    app.backend.send_test(BgMessage::AccountActionDone {
        epoch: app.account_epoch,
        video_id: Some("aqz-KE-bpKQ".into()),
        action: AccountActionKind::Like,
        res: Ok(crate::api::AccountMutationOutcome::Applied),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.account_rating.liked_flag(), Some(true));

    // Stale external enrichment for previous video or during PrivateSession is ignored.
    app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
    app.backend.send_test(BgMessage::RydVotes {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "aqz-KE-bpKQ".into(),
        votes: Some(crate::api::RydVotes {
            likes: 10,
            dislikes: 2,
            rating: 4.2,
        }),
    });
    app.drain_messages(&ctx);
    assert!(app.ryd_votes.is_none());

    // Local content filters + UndoHideFilter + watched badges + sub feed filters.
    app.apply_actions(
        vec![
            UiAction::SetHideShorts(true),
            UiAction::SetHideWatched(true),
            UiAction::BlockChannel("BadChan".into()),
            UiAction::AddBlockedKeyword("clickbait".into()),
            UiAction::HideVideoLocally("vidhide0001".into()),
        ],
        &ctx,
    );
    app.lib.watched_ids.insert("vidwatched1".into());
    let short = VideoCard {
        id: "vidshort001".into(),
        is_short: true,
        ..Default::default()
    };
    let watched = VideoCard {
        id: "vidwatched1".into(),
        ..Default::default()
    };
    let blocked_kw = VideoCard {
        id: "vidkw000001".into(),
        title: "SHOCKING ClickBait".into(),
        ..Default::default()
    };
    let hidden = VideoCard {
        id: "vidhide0001".into(),
        ..Default::default()
    };
    assert!(!app.lib.card_visible(&short));
    assert!(!app.lib.card_visible(&watched));
    assert!(!app.lib.card_visible(&blocked_kw));
    assert!(!app.lib.card_visible(&hidden));
    app.apply_actions(vec![UiAction::UndoHideFilter], &ctx);
    assert!(app.lib.card_visible(&hidden));

    app.apply_actions(
        vec![
            UiAction::FilterSubChannel(Some("UC123".into())),
            UiAction::ToggleSubUnwatchedOnly,
            UiAction::ToggleSubHideShorts,
        ],
        &ctx,
    );
    assert_eq!(app.lib.form.sub_channel_filter.as_deref(), Some("UC123"));
    assert!(app.lib.form.sub_unwatched_only);
    assert!(app.lib.form.sub_hide_shorts);

    // PlayRemotePlaylistFrom starts on the chosen playable video and skips unavailable entries.
    app.navigate(
        Route::Remote(RemoteTarget::Playlist("PL123".into()), None),
        &ctx,
    );
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: false,
        sub_seq: 0,
        result: Ok(BrowsePage {
            videos: vec![
                VideoCard {
                    id: "bad00000000".into(),
                    title: "[Deleted video]".into(),
                    unavailable: true,
                    ..Default::default()
                },
                VideoCard {
                    id: "aaaaaaaaaaa".into(),
                    title: "First".into(),
                    ..Default::default()
                },
                VideoCard {
                    id: "bbbbbbbbbbb".into(),
                    title: "Second".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    app.apply_actions(
        vec![UiAction::PlayRemotePlaylistFrom {
            playlist_id: "PL123".into(),
            start_video_id: "bbbbbbbbbbb".into(),
        }],
        &ctx,
    );
    assert_eq!(*app.current_route(), Route::Watch("bbbbbbbbbbb".into()));
    assert_eq!(app.lib.queue.len(), 2);
    assert_eq!(app.lib.queue_idx, Some(1));
}

#[test]
fn phase7_desktop_actions_deeplinks_audio_only_shortcuts_and_privacy() {
    use crate::app::shortcuts::{KeyCombo, ShortcutAction};
    use crate::storage::CloseBehavior;

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    // Deep-link parsing via parse_initial_route and open_target_string.
    assert_eq!(
        parse_initial_route(&["yt-rs://watch/5C_HPTJg5ek?t=45".to_owned()]),
        Route::WatchLink(crate::api::VideoLink {
            id: "5C_HPTJg5ek".to_owned(),
            start: Some(45),
            playlist: None,
            is_short: false,
        })
    );
    assert_eq!(
        parse_initial_route(&["yt-rs://enqueue/5C_HPTJg5ek".to_owned()]),
        Route::Queue
    );

    // Desktop settings actions update GlobalConfig.desktop safely.
    app.apply_actions(
        vec![
            UiAction::SetSmtcEnabled(false),
            UiAction::SetTaskbarProgress(false),
            UiAction::SetCloseBehavior(CloseBehavior::MinimizeToTray),
            UiAction::SetTrayEnabled(false),
            UiAction::SetKeepDisplayAwake(false),
            UiAction::SetPauseOnScreenLock(false),
            UiAction::SetScrollWheelVolume(false),
            UiAction::SetSingleInstance(false),
            UiAction::SetNotificationsEnabled(true),
            UiAction::SetNotifyNewUploads(true),
            UiAction::SetNotifyLivePremieres(true),
            UiAction::SetNotifyBackgroundErrors(true),
            UiAction::SetDiscordRpcEnabled(true),
            UiAction::SetReducedMotion(true),
            UiAction::ToggleAlwaysOnTop,
            UiAction::SetPipAlwaysOnTop(false),
        ],
        &ctx,
    );
    assert!(!app.global_cfg.desktop.smtc_enabled);
    assert!(!app.global_cfg.desktop.taskbar_progress);
    // Disabling tray automatically resets MinimizeToTray -> Exit so app cannot become unreachable.
    assert_eq!(app.global_cfg.desktop.close_behavior, CloseBehavior::Exit);
    assert!(!app.global_cfg.desktop.keep_display_awake);
    assert!(!app.global_cfg.desktop.pause_on_screen_lock);
    assert!(!app.global_cfg.desktop.scroll_wheel_volume);
    assert!(!app.global_cfg.desktop.single_instance);
    assert!(app.global_cfg.desktop.notifications_enabled);
    assert!(app.global_cfg.desktop.discord_rpc_enabled);
    assert!(app.global_cfg.desktop.reduced_motion);
    assert!(app.desktop.always_on_top);
    assert!(!app.global_cfg.desktop.pip_always_on_top);

    // Audio-only mode and PiP mutual exclusion (single presentation surface).
    app.apply_actions(vec![UiAction::ToggleAudioOnly], &ctx);
    assert!(app.desktop.audio_only);
    assert!(!app.desktop.pip_open);
    assert_eq!(
        app.presentation_mode(false),
        crate::app::desktop::PresentationMode::BackgroundAudio
    );

    // PiP without active watch stays closed with user-facing notice.
    app.apply_actions(vec![UiAction::TogglePip], &ctx);
    assert!(!app.desktop.pip_open);

    // Open target via yt-rs://enqueue adds video to queue.
    app.open_target_string("yt-rs://enqueue/aqz-KE-bpKQ", None, false, &ctx);
    assert!(app.lib.queue.iter().any(|q| q.video_id == "aqz-KE-bpKQ"));

    // Shortcut customization, conflict detection, and reset.
    let space = KeyCombo {
        key: egui::Key::Space,
        ctrl: false,
        alt: false,
        shift: false,
    };
    app.desktop.shortcuts.set(ShortcutAction::ToggleMute, space);
    assert!(!app.desktop.shortcuts.conflicts().is_empty());
    app.apply_actions(vec![UiAction::ResetShortcuts], &ctx);
    assert!(app.desktop.shortcuts.conflicts().is_empty());

    // Private Session suppresses notifications and window title video leaks.
    app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(app.desktop.last_window_title, "yt-rs (Private Session)");
}

#[test]
fn phase8_safe_mode_preserves_saved_preferences_and_updater_is_honest() {
    use crate::platform::updater::UpdateChannel;
    use crate::storage::{GlobalConfig, StoragePaths};

    let ctx = egui::Context::default();
    let mut cfg = GlobalConfig::default();
    cfg.desktop.smtc_enabled = true;
    cfg.desktop.tray_enabled = true;
    cfg.desktop.always_on_top = true;
    cfg.desktop.discord_rpc_enabled = true;
    cfg.desktop.global_hotkeys_enabled = true;
    cfg.desktop
        .custom_shortcuts
        .insert("toggle_mute".into(), "Ctrl+M".into());

    let mut app = YtApp::new_headless_safe_mode(cfg.clone());
    assert!(app.safe_mode);
    assert!(!app.hwdec_on);
    assert!(!app.interpolation);
    assert!(!app.desktop.always_on_top);
    // Saved GlobalConfig must remain completely untouched in safe mode.
    assert!(app.global_cfg.desktop.smtc_enabled);
    assert!(app.global_cfg.desktop.tray_enabled);
    assert!(app.global_cfg.desktop.always_on_top);
    assert!(app.global_cfg.desktop.discord_rpc_enabled);
    assert!(app.global_cfg.desktop.global_hotkeys_enabled);
    assert!(
        app.global_cfg
            .desktop
            .custom_shortcuts
            .contains_key("toggle_mute")
    );

    // Unconfigured updater must never claim "Up to date" or enter checking state.
    app.apply_actions(vec![UiAction::CheckForUpdates], &ctx);
    assert!(!app.checking_updates);
    let status = app.update_status.as_deref().unwrap_or("");
    assert!(status.contains("not configured"));
    assert!(!status.to_ascii_lowercase().contains("up to date"));

    // Update preferences toggle cleanly.
    app.apply_actions(
        vec![
            UiAction::SetUpdateChannel(UpdateChannel::Prerelease),
            UiAction::SetUpdateAutoCheck(true),
        ],
        &ctx,
    );
    assert_eq!(app.global_cfg.updates.channel, UpdateChannel::Prerelease);
    assert!(app.global_cfg.updates.auto_check);

    // Diagnostic export via UI action writes a sanitized report into exports_dir.
    let tmp = std::env::temp_dir().join(format!("yt-rs-phase8-diag-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let paths = StoragePaths::for_root(&tmp);
    paths.ensure_dirs().unwrap();
    app.attach_storage(paths.clone(), None);
    app.apply_actions(vec![UiAction::ExportDiagnostics], &ctx);
    let notice = app.lib.storage_notice.as_deref().unwrap_or("");
    assert!(notice.contains("Exported sanitized diagnostics"));
    let exported_count = std::fs::read_dir(&paths.exports_dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("yt-rs-diagnostics-")
        })
        .count();
    assert_eq!(exported_count, 1);
    drop(app);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn drag_reorders_queue_once_and_preserves_current_duplicate() {
    use crate::storage::QueueEntry;
    let mut app = YtApp::new_headless();
    app.lib.queue = ["a", "b", "a", "d"]
        .map(|id| QueueEntry {
            video_id: id.into(),
            ..Default::default()
        })
        .to_vec();
    app.lib.queue_idx = Some(2);
    app.reorder_queue(0, 3);
    assert_eq!(app.lib.queue_idx, Some(1));
    assert_eq!(
        app.lib
            .queue
            .iter()
            .map(|q| q.video_id.as_str())
            .collect::<Vec<_>>(),
        ["b", "a", "d", "a"]
    );
    app.reorder_queue(3, 0);
    assert_eq!(app.lib.queue_idx, Some(2));
    app.reorder_queue(2, 0);
    app.reorder_queue(0, 99);
    assert_eq!(app.lib.queue_idx, Some(0));
}

#[test]
fn appearance_round_trips_and_reduced_motion_has_no_intermediate_frames() {
    use crate::storage::{GlobalConfig, global::Scheme};
    let old: GlobalConfig = serde_json::from_str(r#"{"sidebar_visible":false}"#).unwrap();
    assert_eq!(old.appearance, Scheme::System);
    let mut app = YtApp::new_headless_with_cfg(old);
    let ctx = egui::Context::default();
    app.apply_actions(
        vec![
            UiAction::ToggleSidebar,
            UiAction::Appearance(Scheme::Black),
            UiAction::SetReducedMotion(true),
        ],
        &ctx,
    );
    let saved: GlobalConfig =
        serde_json::from_slice(&serde_json::to_vec(&app.global_cfg).unwrap()).unwrap();
    assert!(saved.sidebar_visible);
    assert_eq!(saved.appearance, Scheme::Black);
    assert!(saved.desktop.reduced_motion);
    assert_eq!(
        ctx.style_of(egui::Theme::Dark).visuals.panel_fill,
        egui::Color32::BLACK
    );
    ctx.run_ui(RawInput::default(), |ui| {
        for active in [true, false, true] {
            assert_eq!(
                crate::ui::motion(ui, ui.scope_id(), active),
                f32::from(active)
            );
        }
    })
    .textures_delta
    .clear();
}

#[test]
fn sidebar_keeps_named_destinations_available_at_small_and_large_sizes() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = YtApp::new_headless();
    for (w, h) in [(480.0, 360.0), (1240.0, 800.0), (1920.0, 1080.0)] {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.draw_app(ui, None));
        out.textures_delta.clear();
        let mut labels = vec![
            "Home",
            "Shorts",
            "On this device",
            "Explore",
            "Storage & privacy",
            "Settings",
            "Back",
            "Search",
            "Paste and open link",
        ];
        if w > 850.0 {
            labels.extend([
                "Local History · On this device",
                "Local Subscriptions · On this device",
                "Local Playlists · On this device",
                "Local Watch Later · On this device",
                "Local Favorites · On this device",
                "Queue · On this device",
            ]);
        }
        for label in labels {
            let center =
                center_for_label(&out, label).unwrap_or_else(|| panic!("missing {label} at {w}"));
            assert!(center.x < w && center.y < h, "{label} outside {w} x {h}");
        }
    }
}

#[test]
fn search_keyboard_selects_suggestion_and_cancels_stale_results() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.search_input = "rust".into();
    app.suggestions = vec!["rust compiler".into(), "rust book".into()];
    app.desktop.focus_search_requested = true;
    let start = app.suggestion_request;
    for key in [None, Some(egui::Key::ArrowDown), Some(egui::Key::Enter)] {
        let events = key
            .into_iter()
            .map(|key| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .collect();
        let input = RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(880.0, 600.0))),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.draw_app(ui, None))
            .textures_delta
            .clear();
    }
    assert_eq!(app.current_route(), &Route::Search("rust compiler".into()));
    assert!(app.suggestions.is_empty());
    assert!(app.suggestion_request > start);
}

#[test]
fn safe_private_session_survives_profile_load_and_does_not_persist_overrides() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless_safe_mode(Default::default());
    app.apply_cli_launch(
        crate::platform::cli::CliLaunch {
            private: true,
            ..Default::default()
        },
        &ctx,
    );
    let profile = crate::storage::models::ProfileSettings {
        hwdec_enabled: true,
        interpolation: true,
        private_mode: false,
        ..Default::default()
    };
    app.apply_loaded_profile_settings(&profile);
    assert!(app.lib.private_mode && app.lib.private_route && app.lib.discard_watch_progress);
    app.apply_actions(
        vec![
            UiAction::ToggleHwdec,
            UiAction::ToggleInterpolation,
            UiAction::SetVolume(55.0),
        ],
        &ctx,
    );
    assert!(!app.hwdec_on && !app.interpolation);
    let saved = app.current_profile_settings();
    assert!(saved.hwdec_enabled && saved.interpolation);
    assert!(!saved.private_mode);
    assert_eq!(saved.volume, 55.0);
    app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
    assert!(!app.lib.private_mode);
}

#[test]
fn discovery_load_more_error_preserves_cards_and_allows_retry_until_empty() {
    use crate::api::{BrowsePage, RemoteTarget};
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let make = |id: &str| VideoCard {
        id: id.into(),
        title: format!("Video {id}"),
        ..Default::default()
    };
    app.navigate(
        Route::Remote(
            RemoteTarget::Playlist("PLZHQObOWTQDPD3MizzM2xVFitgF8hE_ab".into()),
            None,
        ),
        &ctx,
    );
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: false,
        sub_seq: 0,
        result: Ok(BrowsePage {
            title: "Essence".into(),
            videos: vec![make("aaaaaaaaaaa"), make("bbbbbbbbbbb")],
            continuation: Some("tok-2".into()),
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.discovery.page.videos.len(), 2);
    assert_eq!(app.discovery.page.continuation.as_deref(), Some("tok-2"));

    // Failed Load More preserves existing cards and keeps continuation retryable.
    app.load_next_browse_page(&ctx);
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: true,
        sub_seq: 0,
        result: Err(crate::error::AppError::Network("timeout".into())),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.discovery.page.videos.len(), 2);
    assert_eq!(app.discovery.page.continuation.as_deref(), Some("tok-2"));
    assert!(app.error.is_some());

    // Retrying succeeds and clears continuation when a trailing empty page arrives.
    app.load_next_browse_page(&ctx);
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: true,
        sub_seq: 0,
        result: Ok(BrowsePage {
            videos: vec![make("ccccccccccc")],
            continuation: Some("tok-trailing".into()),
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.discovery.page.videos.len(), 3);
    assert_eq!(
        app.discovery.page.continuation.as_deref(),
        Some("tok-trailing")
    );

    app.load_next_browse_page(&ctx);
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: true,
        sub_seq: 0,
        result: Ok(BrowsePage {
            videos: Vec::new(),
            continuation: Some("tok-bogus-loop".into()),
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.discovery.page.videos.len(), 3);
    assert_eq!(app.discovery.page.continuation, None);
}

#[test]
fn queue_navigation_skips_unavailable_and_syncs_loop_and_dirty_flag() {
    use crate::storage::{QueueEntry, RepeatMode, models::ProfileSettings};
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    let q = |id: &str, unavailable: bool| QueueEntry {
        video_id: id.into(),
        title: id.into(),
        unavailable,
        ..Default::default()
    };

    // start_collection_queue skips unavailable item at index 0.
    app.start_collection_queue(
        vec![
            q("bad00000001", true),
            q("aaaaaaaaaaa", false),
            q("bad00000002", true),
            q("bbbbbbbbbbb", false),
        ],
        &ctx,
    );
    assert_eq!(app.lib.queue_idx, Some(1));
    assert_eq!(app.current_route().watch_id(), Some("aaaaaaaaaaa"));
    assert!(!app.can_go_prev_video());
    assert!(app.can_go_next_video());

    // Moving forward and then backward skips unavailable middle entry instead of getting stuck.
    app.play_next_video(&ctx);
    assert_eq!(app.lib.queue_idx, Some(3));
    assert_eq!(app.current_route().watch_id(), Some("bbbbbbbbbbb"));
    assert!(!app.can_go_next_video());
    assert!(app.can_go_prev_video());
    app.prev_queue_video(&ctx);
    assert_eq!(app.lib.queue_idx, Some(1));
    assert_eq!(app.current_route().watch_id(), Some("aaaaaaaaaaa"));

    // RepeatMode::All wraps prev/next cleanly, and ToggleLoop/ProfileSettings stay reconciled.
    app.apply_actions(vec![UiAction::CycleRepeatMode], &ctx);
    assert_eq!(app.lib.repeat_mode, RepeatMode::All);
    assert!(app.can_go_prev_video());
    app.prev_queue_video(&ctx);
    assert_eq!(app.lib.queue_idx, Some(3));

    app.lib.queue_dirty = false;
    app.apply_actions(vec![UiAction::OpenWatch("aaaaaaaaaaa".into())], &ctx);
    assert_eq!(app.lib.queue_idx, Some(1));
    assert!(app.lib.queue_dirty);

    let loop_profile = ProfileSettings {
        loop_enabled: true,
        ..Default::default()
    };
    app.lib.repeat_mode = RepeatMode::Off;
    app.apply_loaded_profile_settings(&loop_profile);
    assert!(app.loop_enabled);
    assert_eq!(app.lib.repeat_mode, RepeatMode::One);
}

#[test]
fn sub_refresh_marks_failed_channels_and_rotates_past_50_with_request_guards() {
    use crate::storage::{StoragePaths, repo_library, schema};
    use crate::ui::UiAction;

    let dir = TestStorageDir::new("sub-rotate-req-guard");
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    {
        let tx = db.unchecked_transaction().unwrap();
        for i in 0..60 {
            tx.execute(
                "INSERT INTO subscriptions (profile_id, channel_id, channel_name, subscribed_at, last_checked_at)
                 VALUES (1, ?1, ?2, ?3, 0)",
                rusqlite::params![format!("UC{:022}", i), format!("Channel {i:02}"), i as i64],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    drop(db);

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);
    assert_eq!(app.lib.subscriptions.len(), 60);

    // Rapidly issue two history queries -> only latest request updates history_request.
    app.apply_actions(
        vec![
            UiAction::QueryHistory {
                query: "old".into(),
                offset: 0,
            },
            UiAction::QueryHistory {
                query: "new".into(),
                offset: 0,
            },
        ],
        &ctx,
    );
    let latest_hist_req = app.lib.history_request;
    assert!(latest_hist_req >= 2);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while app.lib.form.history_query != "new" && std::time::Instant::now() < deadline {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    // Batch refresh first 50 channels, where all 50 fail network fetch.
    let ep = app.lib.profile_epoch;
    let acct_ep = app.account_epoch;
    app.lib.sub_refreshing = true;
    for i in 0..50 {
        app.backend.send_test(BgMessage::SubChannelRefreshed {
            epoch: acct_ep,
            profile_epoch: ep,
            channel_id: format!("UC{:022}", i),
            avatar_url: None,
            items: Err(crate::error::AppError::Network("404 channel".into())),
        });
    }
    app.backend
        .send_test(BgMessage::SubscriptionRefreshFinished(ep));
    app.drain_messages(&ctx);
    assert!(!app.lib.sub_refreshing);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    loop {
        app.drain_storage_for_test();
        let checked_count = app
            .lib
            .subscriptions
            .iter()
            .filter(|s| s.last_checked_at > 0)
            .count();
        if checked_count == 50 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "expected 50 checked subscriptions persisted, got {checked_count}"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    // Next batch selection naturally puts the remaining 10 unchecked (last_checked_at == 0) first.
    let mut next_batch: Vec<_> = app.lib.subscriptions.iter().collect();
    next_batch.sort_unstable_by_key(|s| (s.last_checked_at, &s.channel_id));
    for sub in &next_batch[..10] {
        assert_eq!(sub.last_checked_at, 0);
    }

    app.flush_and_shutdown_storage();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    let persisted =
        repo_library::list_subscriptions(&db, 1, "", crate::storage::SubscriptionSort::Recent)
            .unwrap();
    assert_eq!(
        persisted.iter().filter(|s| s.last_checked_at > 0).count(),
        50
    );
}

#[test]
fn profile_isolation_delete_and_private_session_unlatch() {
    use crate::api::{BrowsePage, RydVotes};
    use crate::storage::{StoragePaths, repo_library, schema};

    let dir = TestStorageDir::new("profile-e-isolation");
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);
    let p1_id = app.lib.active_profile_id;

    // Create Work (p2) and Temp (p3) profiles.
    for name in ["Work", "Temp"] {
        app.apply_actions(vec![UiAction::CreateProfile(name.into())], &ctx);
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.lib.profiles.len() < 3 && std::time::Instant::now() < deadline {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let p2_id = app
        .lib
        .profiles
        .iter()
        .find(|p| p.name == "Work")
        .unwrap()
        .id;
    let p3_id = app
        .lib
        .profiles
        .iter()
        .find(|p| p.name == "Temp")
        .unwrap()
        .id;

    // Populate UI state on P1: feed cards, seen sub videos, and watch enrichments.
    app.apply_discovery_page(
        BrowsePage {
            videos: vec![VideoCard {
                id: "p1feed00001".into(),
                title: "P1 Feed".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
        false,
        0,
    );
    app.desktop.seen_sub_videos.insert("sub_seen_p1".into());
    app.ryd_votes = Some(RydVotes {
        likes: 10,
        dislikes: 1,
        rating: 4.5,
    });
    assert_eq!(app.feed_cards.len(), 1);

    // Switch to P2 -> clears seen_sub_videos, feed_cards, enrichments, and bumps profile_epoch.
    let stale_ep = app.lib.profile_epoch;
    app.apply_actions(vec![UiAction::SwitchProfile(p2_id)], &ctx);
    assert!(app.feed_cards.is_empty());
    assert!(app.desktop.seen_sub_videos.is_empty());
    assert!(app.ryd_votes.is_none());
    wait_snapshot_ready(&mut app);
    assert_eq!(app.lib.active_profile_id, p2_id);
    assert!(app.lib.profile_epoch > stale_ep);

    // Mark a pending history/setting state on P2, then delete INACTIVE P3 -> must NOT switch away from P2!
    app.apply_actions(vec![UiAction::SetVolume(42.0)], &ctx);
    assert!(app.lib.settings_dirty);
    app.apply_actions(vec![UiAction::DeleteProfile(p3_id)], &ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.lib.profiles.len() != 2 && std::time::Instant::now() < deadline {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.lib.profiles.len(), 2);
    assert_eq!(app.lib.active_profile_id, p2_id);
    assert!((app.volume - 42.0).abs() < 0.01);
    assert!(app.lib.settings_dirty);

    // Private session ON -> private search & cached fallback suppression -> Private session OFF unlatches!
    app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
    assert!(app.lib.private_mode && app.lib.private_route);
    app.apply_actions(
        vec![UiAction::SubmitSearch("secret private query".into())],
        &ctx,
    );
    assert_eq!(
        app.current_route(),
        &Route::Search("secret private query".into())
    );
    app.backend.send_test(BgMessage::SearchCached {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        query: "secret private query".into(),
        entries: vec![crate::api::FeedEntry::from_card(VideoCard {
            id: "cached00001".into(),
            title: "Should Be Ignored".into(),
            ..Default::default()
        })],
        is_stale: false,
    });
    app.drain_messages(&ctx);
    assert!(app.search_cards.is_empty());

    // Exiting Private Session scrubs private Search route & unlatches private_route cleanly.
    app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
    assert!(!app.lib.private_mode);
    assert!(!app.lib.private_route);
    assert!(app.search_input.is_empty());
    assert!(!matches!(app.current_route(), Route::Search(_)));
    assert!(
        !app.history
            .iter()
            .any(|r| matches!(r, Route::Search(q) if q == "secret private query"))
    );

    // Opening a watch in private mode keeps discard_watch_progress latched if toggled off mid-video.
    app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
    app.navigate(Route::Watch("privwatch01".into()), &ctx);
    app.watch = Some(mock_watch("privwatch01", "Private Watch"));
    app.playback.phase = crate::mpv::state::PlaybackPhase::Playing;
    app.status.duration = 120.0;
    app.status.seekable = true;
    app.status.time_pos = 40.0;
    app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
    assert!(!app.lib.private_mode);
    assert!(app.lib.discard_watch_progress);
    assert!(app.lib.private_route);
    app.flush_playback_progress(true);

    // Deleting ACTIVE P2 resets UI & dirty state and switches cleanly back to P1.
    app.apply_actions(vec![UiAction::DeleteProfile(p2_id)], &ctx);
    assert!(!app.lib.settings_dirty);
    assert!(!app.lib.snapshot_ready);
    wait_snapshot_ready(&mut app);
    assert_eq!(app.lib.active_profile_id, p1_id);
    assert_eq!(app.lib.profiles.len(), 1);

    app.flush_and_shutdown_storage();
    let paths = StoragePaths::for_root(&dir.0);
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    let p1_hist = repo_library::query_history(&db, p1_id, "", 50, 0).unwrap();
    assert!(!p1_hist.iter().any(|h| h.video_id == "privwatch01"));
    let p1_search = repo_library::list_search_history(&db, p1_id, "", 50).unwrap();
    assert!(!p1_search.iter().any(|s| s.query == "secret private query"));
}

#[test]
fn auto_select_caption_respects_saved_language_without_clobbering() {
    use crate::api::CaptionTrack;

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.lib.captions_enabled_pref = true;
    app.lib.caption_lang_pref = Some("es".into());

    let mut load = mock_watch("capvid00001", "Captions Test");
    load.streams.captions = vec![
        CaptionTrack {
            lang: "af".into(),
            label: "Afrikaans".into(),
            base_url: "https://www.youtube.com/api/timedtext?v=1&lang=af".into(),
            is_auto: false,
        },
        CaptionTrack {
            lang: "en-US".into(),
            label: "English (US)".into(),
            base_url: "https://www.youtube.com/api/timedtext?v=1&lang=en-US".into(),
            is_auto: false,
        },
        CaptionTrack {
            lang: "es-419".into(),
            label: "Spanish".into(),
            base_url: "https://www.youtube.com/api/timedtext?v=1&lang=es-419".into(),
            is_auto: false,
        },
    ];
    app.watch = Some(load);
    app.auto_select_caption(&ctx);
    assert_eq!(app.caption_track, Some(2));
    assert_eq!(app.lib.caption_lang_pref.as_deref(), Some("es"));

    // Falling back to track 0 when saved language is absent must not clobber caption_lang_pref.
    let mut fallback_load = mock_watch("capvid00002", "Fallback Captions");
    fallback_load.streams.captions = vec![CaptionTrack {
        lang: "fr".into(),
        label: "French".into(),
        base_url: "https://www.youtube.com/api/timedtext?v=2&lang=fr".into(),
        is_auto: false,
    }];
    app.watch = Some(fallback_load);
    app.auto_select_caption(&ctx);
    assert_eq!(app.caption_track, Some(0));
    assert_eq!(app.lib.caption_lang_pref.as_deref(), Some("es"));
}

#[test]
fn eof_seek_interruption_triggers_recovery_preserving_target_and_pause() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Seek Recovery Test"))),
    });
    app.drain_messages(&ctx);

    // Part A (WIN-FP1-001): paused 440s seek interrupted at 48.05s / EOF must preserve 440s & Paused.
    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 596.0;
    app.status.seekable = true;
    app.status.time_pos = 48.05;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);

    app.playback.user_paused = true;
    app.status.paused = true;
    app.playback.sync_from_mpv(&app.status);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);

    app.issue_seek_absolute(440.0);
    assert!(app.playback.has_unsettled_seek());
    assert_eq!(app.playback.phase, PlaybackPhase::Seeking);

    // Premature restart at origin must NOT settle the 440s seek.
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart]);
    assert!(app.playback.has_unsettled_seek());
    assert_eq!(app.playback.phase, PlaybackPhase::Seeking);
    let eff = app.playback.effective_recovery_pos(app.status.time_pos);
    assert_eq!(eff, 440.0);

    // Read failure causing keep-open=yes EOF overshoot triggers recovery (never Ended).
    app.status.eof_reached = true;
    app.status.time_pos = 596.0;
    app.handle_mpv_signals(&[MpvSignal::EofReached(true)]);
    assert_eq!(app.playback.phase, PlaybackPhase::Recovering);
    assert_eq!(app.playback.recovery_pos, Some(440.0));
    assert!(app.playback.user_paused);

    // Second recovery attempt reload preserves 440s and paused intent until target actually settles.
    let restore_pos = app.playback.recovery_pos.take();
    app.playback.begin_load(
        "ytchunk://2".into(),
        2,
        PendingRestore {
            seek_pos: restore_pos,
            paused: app.playback.user_paused,
        },
        false,
        true,
    );
    app.status.eof_reached = false;
    app.status.time_pos = 0.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 2,
            path: "ytchunk://2".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://2".into(),
        },
    ]);
    assert!(app.playback.has_unsettled_seek());
    let eff = app.playback.effective_recovery_pos(app.status.time_pos);
    assert_eq!(eff, 440.0);

    app.status.time_pos = 440.2;
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart]);
    assert!(!app.playback.has_unsettled_seek());
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
    assert_eq!(app.playback.recovery_attempts, 0);

    // Part B (WIN-FP1-005): 75s seek hitting video duration (634.57s) on read failure triggers recovery, not Ended.
    app.playback.user_paused = false;
    app.status.paused = false;
    app.playback.begin_load(
        "ytchunk://3".into(),
        3,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 634.57;
    app.status.time_pos = 10.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 3,
            path: "ytchunk://3".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://3".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    app.issue_seek_absolute(75.0);
    app.status.eof_reached = true;
    app.status.time_pos = 634.57;
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart, MpvSignal::EofReached(true)]);
    assert_eq!(app.playback.phase, PlaybackPhase::Recovering);
    assert_eq!(app.playback.recovery_pos, Some(75.0));
}

#[test]
fn rapid_consecutive_seeks_track_latest_target_and_ignore_stale_completion() {
    // FP4.3 repro: a seek to 320 s followed ~0.4 s later by a seek to 200 s. The app-level
    // tracker must hold the latest (200 s) target, a stale PLAYBACK_RESTART landing at the
    // superseded 320 s position must not settle it, and only a restart at the actual target
    // clears the tracker and returns the phase to Playing.
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "aqz-KE-bpKQ".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("aqz-KE-bpKQ", "Rapid Seek Test"))),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 596.0;
    app.status.seekable = true;
    app.status.time_pos = 59.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);

    // Rapid pair: 320 s first, then 200 s ~0.4 s later.
    app.issue_seek_mode(320.0, true);
    app.status.time_pos = 320.0;
    app.issue_seek_mode(200.0, true);
    assert_eq!(
        app.playback.pending_seek.map(|p| p.target),
        Some(200.0),
        "the latest seek target must win"
    );
    assert_eq!(app.playback.phase, PlaybackPhase::Seeking);

    // Stale completion for the superseded 320 s seek: still not settled.
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart]);
    assert_eq!(app.playback.pending_seek.map(|p| p.target), Some(200.0));
    assert_eq!(app.playback.phase, PlaybackPhase::Seeking);

    // The seek to the latest target settles: tracker clears, phase resumes.
    app.status.time_pos = 200.2;
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart]);
    assert!(!app.playback.has_unsettled_seek());
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
}

#[test]
fn paused_rapid_seek_keeps_pause_intent_while_latest_target_settles() {
    // FP4.3 paused seeking: a rapid seek issued while paused must keep the pause intent
    // through the seek window; when the latest target lands the phase returns to Paused,
    // not Playing.
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "aqz-KE-bpKQ".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("aqz-KE-bpKQ", "Paused Seek Test"))),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 596.0;
    app.status.seekable = true;
    app.status.time_pos = 18.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    app.playback.user_paused = true;
    app.status.paused = true;
    app.playback.sync_from_mpv(&app.status);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);

    // Rapid pair while paused: 440 s then 200 s.
    app.issue_seek_mode(440.0, true);
    app.status.time_pos = 440.0;
    app.issue_seek_mode(200.0, true);
    assert_eq!(app.playback.pending_seek.map(|p| p.target), Some(200.0));
    assert!(app.playback.user_paused);

    // Stale completion at the superseded 440 s position must not settle the 200 s target.
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart]);
    assert!(app.playback.has_unsettled_seek());
    assert!(app.playback.user_paused);

    // Latest target lands while still paused: settle and return to Paused.
    app.status.time_pos = 200.3;
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart]);
    assert!(!app.playback.has_unsettled_seek());
    assert!(app.playback.user_paused);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
}

#[test]
fn startup_search_waits_for_snapshot_to_enable_offline_cache_unless_private() {
    use std::sync::atomic::Ordering;

    let ctx = egui::Context::default();

    // Case 1: Normal public profile defers startup search until Snapshot clears boot privacy latch.
    let dir_pub = TestStorageDir::new("startup_search_pub");
    {
        let mut app = YtApp::new_headless_with_storage(&dir_pub.0);
        app.history[0] = Route::Search("offline rust".into());
        app.hist_idx = 0;
        app.activate_route(Route::Search("offline rust".into()), &ctx);

        assert!(app.discovery.deferred_until_snapshot);
        assert!(app.loading_list);
        assert!(app.private_mode_flag.load(Ordering::Relaxed));
        let pre_snap_gen = app.list_gen;

        wait_snapshot_ready(&mut app);

        assert!(!app.discovery.deferred_until_snapshot);
        assert!(!app.private_mode_flag.load(Ordering::Relaxed));
        assert!(app.list_gen > pre_snap_gen);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            app.drain_storage_for_test();
            if app
                .lib
                .search_history
                .iter()
                .any(|s| s.query == "offline rust")
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let has_hist = app
            .lib
            .search_history
            .iter()
            .any(|s| s.query == "offline rust");
        assert!(has_hist);

        app.backend.send_test(BgMessage::SearchCached {
            epoch: app.account_epoch,
            gen_id: app.list_gen,
            query: "offline rust".into(),
            entries: vec![crate::api::FeedEntry::from_card(VideoCard {
                id: "offlinesrch".into(),
                title: "Cached Offline Result".into(),
                ..Default::default()
            })],
            is_stale: false,
        });
        app.drain_messages(&ctx);
        assert!(!app.loading_list);
        assert_eq!(app.search_cards.len(), 1);
        assert_eq!(app.search_cards[0].id, "offlinesrch");
        assert!(app.lib.offline_notice.is_some());
        app.flush_and_shutdown_storage();
    }

    // Case 2: Profile with persisted private_mode=true keeps cache/history disabled on startup search.
    let dir_priv = TestStorageDir::new("startup_search_priv");
    {
        let mut app = YtApp::new_headless_with_storage(&dir_priv.0);
        wait_snapshot_ready(&mut app);
        app.lib.private_mode = true;
        app.lib.settings_dirty = true;
        app.flush_dirty_settings(true);
        app.flush_and_shutdown_storage();
    }
    {
        let mut app2 = YtApp::new_headless_with_storage(&dir_priv.0);
        app2.history[0] = Route::Search("private startup".into());
        app2.hist_idx = 0;
        app2.activate_route(Route::Search("private startup".into()), &ctx);
        assert!(app2.discovery.deferred_until_snapshot);

        wait_snapshot_ready(&mut app2);

        assert!(!app2.discovery.deferred_until_snapshot);
        assert!(app2.lib.private_mode);
        assert!(app2.private_mode_flag.load(Ordering::Relaxed));
        let has_hist = app2
            .lib
            .search_history
            .iter()
            .any(|s| s.query == "private startup");
        assert!(!has_hist);

        app2.backend.send_test(BgMessage::SearchCached {
            epoch: app2.account_epoch,
            gen_id: app2.list_gen,
            query: "private startup".into(),
            entries: vec![crate::api::FeedEntry::from_card(VideoCard {
                id: "privcached1".into(),
                title: "Should Stay Blocked".into(),
                ..Default::default()
            })],
            is_stale: false,
        });
        app2.drain_messages(&ctx);
        assert!(app2.search_cards.is_empty());
        app2.flush_and_shutdown_storage();
    }
}

#[test]
fn quality_switch_failure_preserves_active_playback_and_previous_quality() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);

    let mut load = mock_watch("5C_HPTJg5ek", "Quality Fallback Video");
    load.streams.videos.push(MediaFormat {
        itag: 299,
        is_video: true,
        codec: "avc1".into(),
        width: 1920,
        height: 1080,
        quality_tier: 1080,
        fps: 60,
        bitrate: 4_000_000,
        content_length: Some(20_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 8,
        audio_lang: None,
        audio_label: None,
        is_default_audio: false,
        url: "https://example.invalid/1080p60".into(),
    });
    load.streams.audios.push(MediaFormat {
        itag: 251,
        is_video: false,
        codec: "opus".into(),
        width: 0,
        height: 0,
        quality_tier: 0,
        fps: 0,
        bitrate: 160_000,
        content_length: Some(2_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 0,
        audio_lang: Some("en".into()),
        audio_label: Some("English".into()),
        is_default_audio: true,
        url: "https://example.invalid/audio".into(),
    });

    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(load)),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 200.0;
    app.status.time_pos = 35.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert_eq!(app.quality, QualityMode::Auto);

    app.apply_actions(
        vec![UiAction::SelectQuality(QualityMode::Manual {
            height: 2160,
            fps: Some(60),
        })],
        &ctx,
    );
    assert_eq!(app.quality, QualityMode::Auto);
    assert_eq!(app.effective_quality, QualityMode::Auto);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert!(app.error.is_none());
    assert!(app.status_note.is_some());
}

#[test]
fn stale_4k_preference_falls_back_on_lower_max_video_and_restores_on_4k_video() {
    // FP4.2 regression: a previously selected 2160p60 quality must not block
    // another video whose maximum resolution is 1080p (or 2160p30 only);
    // the stored preference must apply again once a 4K-capable video opens.
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    let vfmt = |itag: u64, codec: &str, h: u64, fps: u64| MediaFormat {
        itag,
        is_video: true,
        codec: codec.into(),
        width: h * 16 / 9,
        height: h,
        quality_tier: h,
        fps,
        bitrate: 4_000_000,
        content_length: Some(20_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 8,
        audio_lang: None,
        audio_label: None,
        is_default_audio: false,
        url: format!("https://example.invalid/{itag}"),
    };
    let load_with = |id: &str, title: &str, videos: Vec<MediaFormat>| {
        let mut load = mock_watch(id, title);
        load.streams.videos = videos;
        load.streams.audios.push(MediaFormat {
            itag: 251,
            is_video: false,
            codec: "opus".into(),
            width: 0,
            height: 0,
            quality_tier: 0,
            fps: 0,
            bitrate: 160_000,
            content_length: Some(2_000_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 0,
            audio_lang: Some("en".into()),
            audio_label: Some("English".into()),
            is_default_audio: true,
            url: "https://example.invalid/audio".into(),
        });
        load
    };
    let open = |app: &mut YtApp, ctx: &egui::Context, id: &str, videos: Vec<MediaFormat>| {
        app.navigate(Route::Watch(id.into()), ctx);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: id.into(),
            sub_seq: 0,
            res: Ok(Box::new(load_with(id, id, videos))),
        });
        app.drain_messages(ctx);
    };

    // Video A supports 2160p60: the saved 4K default applies exactly.
    app.apply_actions(
        vec![UiAction::SetDefaultVideoQuality(QualityMode::Manual {
            height: 2160,
            fps: Some(60),
        })],
        &ctx,
    );
    open(
        &mut app,
        &ctx,
        "AAAAAAAAAAA",
        vec![vfmt(701, "av01", 2160, 60), vfmt(299, "avc1", 1080, 60)],
    );
    assert_eq!(
        app.quality,
        QualityMode::Manual {
            height: 2160,
            fps: Some(60)
        }
    );
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 2160,
            fps: Some(60)
        }
    );

    // Video B maxes out at 1080p: the new-video path must fall back to 1080p
    // and keep playing instead of erroring, with the preference preserved.
    open(
        &mut app,
        &ctx,
        "BBBBBBBBBBB",
        vec![vfmt(299, "avc1", 1080, 60), vfmt(135, "avc1", 480, 30)],
    );
    assert_eq!(
        app.quality,
        QualityMode::Manual {
            height: 2160,
            fps: Some(60)
        }
    );
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 1080,
            fps: None
        }
    );
    assert!(app.error.is_none());
    assert!(
        app.status_note
            .as_deref()
            .is_some_and(|note| note.contains("2160p60") && note.contains("1080p"))
    );

    // Video D offers 2160p at 30fps only: the fps pin falls back, height stays.
    open(
        &mut app,
        &ctx,
        "DDDDDDDDDDD",
        vec![vfmt(313, "vp9", 2160, 30), vfmt(137, "avc1", 1080, 30)],
    );
    assert_eq!(
        app.quality,
        QualityMode::Manual {
            height: 2160,
            fps: Some(60)
        }
    );
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 2160,
            fps: None
        }
    );

    // Video C supports 2160p60 again: the original preference applies exactly.
    open(
        &mut app,
        &ctx,
        "CCCCCCCCCCC",
        vec![vfmt(701, "av01", 2160, 60), vfmt(299, "avc1", 1080, 60)],
    );
    assert_eq!(
        app.quality,
        QualityMode::Manual {
            height: 2160,
            fps: Some(60)
        }
    );
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 2160,
            fps: Some(60)
        }
    );
    assert!(app.status_note.is_none());
    assert!(app.error.is_none());
}

#[test]
fn shorts_vertical_quality_fallback_survives_transitions_and_recovery() {
    use crate::api::advertised_quality_tier;

    // Vertical Shorts aspect-ratio-independent tier classification (with and without label).
    assert_eq!(advertised_quality_tier(Some("2160p60"), 2160, 3840), 2160);
    assert_eq!(advertised_quality_tier(None, 2160, 3840), 2160);
    assert_eq!(advertised_quality_tier(None, 1440, 2560), 1440);
    assert_eq!(advertised_quality_tier(Some("1080p"), 1080, 1920), 1080);
    assert_eq!(advertised_quality_tier(None, 1080, 1920), 1080);
    assert_eq!(advertised_quality_tier(Some("720p"), 720, 1280), 720);
    assert_eq!(advertised_quality_tier(None, 720, 1280), 720);
    // Out-of-band corrupt label falls back to physical vertical tier instead of guessing 2160p.
    assert_eq!(advertised_quality_tier(Some("2160p"), 1080, 1920), 1080);

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    let svfmt =
        |itag: u64, codec: &str, w: u64, h: u64, label: Option<&str>, fps: u64| MediaFormat {
            itag,
            is_video: true,
            codec: codec.into(),
            width: w,
            height: h,
            quality_tier: advertised_quality_tier(label, w, h),
            fps,
            bitrate: 4_000_000,
            content_length: Some(10_000_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
            url: format!("https://example.invalid/{itag}"),
        };
    let make_short = |id: &str, videos: Vec<MediaFormat>| {
        let mut load = mock_watch(id, id);
        load.streams.videos = videos;
        load.streams.audios.push(MediaFormat {
            itag: 251,
            is_video: false,
            codec: "opus".into(),
            width: 0,
            height: 0,
            quality_tier: 0,
            fps: 0,
            bitrate: 160_000,
            content_length: Some(1_000_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 0,
            audio_lang: Some("en".into()),
            audio_label: Some("English".into()),
            is_default_audio: true,
            url: "https://example.invalid/audio".into(),
        });
        load
    };
    let open_short = |app: &mut YtApp, ctx: &egui::Context, id: &str, videos: Vec<MediaFormat>| {
        app.navigate(Route::Shorts(id.into()), ctx);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: id.into(),
            sub_seq: 0,
            res: Ok(Box::new(make_short(id, videos))),
        });
        app.drain_messages(ctx);
    };

    let pref = QualityMode::Manual {
        height: 2160,
        fps: None,
    };
    app.lib.shorts_quality_pref = pref.into();
    app.quality = pref;
    app.effective_quality = pref;

    // 1) 1080p-max vertical Short falls back cleanly to 1080p.
    let v1080 = vec![
        svfmt(399, "av01", 1080, 1920, Some("1080p"), 30),
        svfmt(398, "av01", 720, 1280, Some("720p"), 30),
    ];
    open_short(&mut app, &ctx, "IRwgcgRb4AU", v1080.clone());
    assert_eq!(app.quality, pref);
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 1080,
            fps: None
        }
    );
    assert_eq!(app.current_quality_tier, 1080);
    assert!(app.stream_summary.contains("1080p"));
    assert!(app.error.is_none());

    // 2) Recovery reload (`BgMessage::RecoveredStreams` -> `is_recovery = true`) on that
    //    1080p-max Short must NOT fail with "requested 2160p is unavailable for this video".
    app.playback.recovery_in_flight = true;
    app.playback.recovery_pos = Some(6.0);
    app.backend.send_test(BgMessage::RecoveredStreams {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "IRwgcgRb4AU".into(),
        res: Ok(Box::new(make_short("IRwgcgRb4AU", v1080).streams)),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.quality, pref);
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 1080,
            fps: None
        }
    );
    assert_eq!(app.current_quality_tier, 1080);
    assert!(app.error.is_none());
    assert!(
        app.status_note
            .as_deref()
            .is_some_and(|n| n.contains("2160p") && n.contains("1080p"))
    );

    // 3) Explicit manual quality switch while playing still enforces strict WIN-FP1-006.
    app.playback.phase = PlaybackPhase::Playing;
    app.apply_actions(
        vec![UiAction::SelectQuality(QualityMode::Manual {
            height: 4320,
            fps: None,
        })],
        &ctx,
    );
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert!(
        app.status_note
            .as_deref()
            .is_some_and(|n| n.contains("4320p") && n.contains("unavailable"))
    );

    // 4) 720p-max vertical Short falls back cleanly to 720p on load and recovery.
    let v720 = vec![
        svfmt(398, "av01", 720, 1280, Some("720p"), 30),
        svfmt(788, "av01", 608, 1080, None, 30),
    ];
    open_short(&mut app, &ctx, "clffde_hkDk", v720.clone());
    assert_eq!(app.quality, pref);
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 720,
            fps: None
        }
    );
    assert_eq!(app.current_quality_tier, 720);
    assert!(app.load_stream_quality(app.quality, Some(3.0), false, true));
    assert_eq!(app.current_quality_tier, 720);
    assert!(app.error.is_none());

    // 5) Subsequent 2160p vertical Short uses saved 2160p preference; if recovery failover
    //    only returns 1080p streams, recovery falls back cleanly to 1080p.
    open_short(
        &mut app,
        &ctx,
        "k8K1jLzRAu0",
        vec![
            svfmt(401, "av01", 2160, 3840, Some("2160p60"), 60),
            svfmt(399, "av01", 1080, 1920, Some("1080p60"), 60),
        ],
    );
    assert_eq!(app.quality, pref);
    assert_eq!(app.effective_quality, pref);
    assert_eq!(app.current_quality_tier, 2160);
    assert!(app.status_note.is_none());

    app.playback.recovery_in_flight = true;
    app.backend.send_test(BgMessage::RecoveredStreams {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "k8K1jLzRAu0".into(),
        res: Ok(Box::new(
            make_short(
                "k8K1jLzRAu0",
                vec![svfmt(399, "av01", 1080, 1920, Some("1080p60"), 60)],
            )
            .streams,
        )),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.quality, pref);
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 1080,
            fps: None
        }
    );
    assert_eq!(app.current_quality_tier, 1080);
    assert!(app.error.is_none());

    // 6) Genuine empty stream set on recovery still fails honestly (never fabricates a tier).
    if let Some(w) = &mut app.watch {
        w.streams.videos.clear();
        w.streams.hls_manifest_url = None;
    }
    assert!(!app.load_stream_quality(app.quality, Some(1.0), false, true));
}

#[test]
fn fp47_two_to_one_video_advertises_and_selects_tier_ladder_end_to_end() {
    // FP4.7 regression (user-reported: GjrDpMnb-x4, 2:1). Physical heights
    // 960/1920 must classify as the advertised 1080p/2160p tiers end to end:
    // menu variants, manual selection, carried-over preference (no false
    // "1080p unavailable" fallback), the recorded playing tier, and the
    // stream summary label. Physical decode stays 1920x960 (Stats for Nerds
    // keeps actual dimensions).
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    // 2:1 ladder exactly as the InnerTube parser produces it (qualityLabel
    // tiers; physical dimensions untouched): 2160p = 3840x1920,
    // 1080p = 1920x960, 480p = 854x480.
    let wide = |itag: u64, codec: &str, w: u64, h: u64, tier: u64, fps: u64, br: u64| MediaFormat {
        itag,
        is_video: true,
        codec: codec.into(),
        width: w,
        height: h,
        quality_tier: tier,
        fps,
        bitrate: br,
        content_length: Some(20_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 8,
        audio_lang: None,
        audio_label: None,
        is_default_audio: false,
        url: format!("https://example.invalid/{itag}"),
    };
    let mut load = mock_watch("GjrDpMnb-x4", "2:1 Aspect Test");
    load.streams.videos = vec![
        wide(701, "av01", 3840, 1920, 2160, 60, 18_000_000),
        wide(299, "avc1", 1920, 960, 1080, 60, 4_500_000),
        wide(137, "avc1", 1920, 960, 1080, 30, 2_800_000),
        wide(135, "avc1", 854, 480, 480, 30, 900_000),
    ];
    load.streams.audios.push(MediaFormat {
        itag: 251,
        is_video: false,
        codec: "opus".into(),
        width: 0,
        height: 0,
        quality_tier: 0,
        fps: 0,
        bitrate: 160_000,
        content_length: Some(2_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 0,
        audio_lang: Some("en".into()),
        audio_label: Some("English".into()),
        is_default_audio: true,
        url: "https://example.invalid/audio".into(),
    });

    app.navigate(Route::Watch("GjrDpMnb-x4".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "GjrDpMnb-x4".into(),
        sub_seq: 0,
        res: Ok(Box::new(load)),
    });
    app.drain_messages(&ctx);

    // The quality menu advertises tiers, never 1920p/960p.
    assert_eq!(
        app.cached_variants,
        vec![(2160, vec![60]), (1080, vec![60, 30]), (480, vec![30])]
    );

    // A carried-over manual 1080p preference applies exactly on this 2:1
    // video — no "1080p unavailable" fallback note, playing tier 1080.
    app.quality = QualityMode::Manual {
        height: 1080,
        fps: None,
    };
    let loaded = app.load_stream_quality(app.quality, None, false, false);
    assert!(loaded);
    assert!(app.error.is_none());
    assert!(
        app.status_note.is_none(),
        "no fallback expected: {:?}",
        app.status_note
    );
    assert_eq!(app.current_quality_tier, 1080);
    assert!(app.stream_summary.contains("1080p"));
    assert!(!app.stream_summary.contains("1920p"));

    // Manual 2160p60 selects the physical 3840x1920 stream and records tier 2160.
    app.apply_actions(
        vec![UiAction::SelectQuality(QualityMode::Manual {
            height: 2160,
            fps: Some(60),
        })],
        &ctx,
    );
    assert_eq!(app.current_quality_tier, 2160);
    assert!(app.stream_summary.contains("2160p"));
    assert!(!app.stream_summary.contains("1920p"));
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 2160,
            fps: Some(60)
        }
    );
}

#[test]
fn queue_transition_applies_quality_fallback_for_next_video() {
    // FP4.2 regression: the same fallback must apply when the queue advances
    // to a successor whose maximum resolution is below the preferred quality.
    use crate::storage::QueueEntry;
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    let vfmt = |itag: u64, h: u64, fps: u64| MediaFormat {
        itag,
        is_video: true,
        codec: "avc1".into(),
        width: h * 16 / 9,
        height: h,
        quality_tier: h,
        fps,
        bitrate: 4_000_000,
        content_length: Some(20_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 8,
        audio_lang: None,
        audio_label: None,
        is_default_audio: false,
        url: format!("https://example.invalid/{itag}"),
    };
    let entry = |id: &str| QueueEntry {
        video_id: id.into(),
        title: id.into(),
        ..Default::default()
    };

    // Queue: a 4K-capable current video followed by a 1080p-max successor.
    app.apply_actions(
        vec![UiAction::SetDefaultVideoQuality(QualityMode::Manual {
            height: 2160,
            fps: Some(60),
        })],
        &ctx,
    );
    app.start_collection_queue(vec![entry("AAAAAAAAAAA"), entry("BBBBBBBBBBB")], &ctx);
    assert_eq!(app.current_route().watch_id(), Some("AAAAAAAAAAA"));
    let mut load_a = mock_watch("AAAAAAAAAAA", "4K Source");
    load_a.streams.videos = vec![vfmt(701, 2160, 60), vfmt(299, 1080, 60)];
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "AAAAAAAAAAA".into(),
        sub_seq: 0,
        res: Ok(Box::new(load_a)),
    });
    app.drain_messages(&ctx);
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 2160,
            fps: Some(60)
        }
    );

    // Advance the queue and deliver the successor's watch payload.
    app.play_next_video(&ctx);
    assert_eq!(app.lib.queue_idx, Some(1));
    assert_eq!(app.current_route().watch_id(), Some("BBBBBBBBBBB"));
    let mut load_b = mock_watch("BBBBBBBBBBB", "1080p Max");
    load_b.streams.videos = vec![vfmt(299, 1080, 60), vfmt(135, 480, 30)];
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "BBBBBBBBBBB".into(),
        sub_seq: 0,
        res: Ok(Box::new(load_b)),
    });
    app.drain_messages(&ctx);

    // The successor plays at the fallback quality while the preference stays 4K.
    assert_eq!(
        app.quality,
        QualityMode::Manual {
            height: 2160,
            fps: Some(60)
        }
    );
    assert_eq!(
        app.effective_quality,
        QualityMode::Manual {
            height: 1080,
            fps: None
        }
    );
    assert!(app.error.is_none());
    assert!(app.status_note.is_some());
}

#[test]
fn independent_playback_quality_defaults_overrides_and_profile_isolation() {
    let ctx = egui::Context::default();
    let dir = TestStorageDir::new("independent_quality_defaults");
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);

    let vfmt = |itag: u64, w: u64, h: u64, tier: u64| MediaFormat {
        itag,
        is_video: true,
        codec: "avc1".into(),
        width: w,
        height: h,
        quality_tier: tier,
        fps: 30,
        bitrate: 3_000_000,
        content_length: Some(10_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 8,
        audio_lang: None,
        audio_label: None,
        is_default_audio: false,
        url: format!("https://example.invalid/{itag}"),
    };
    let deliver_watch =
        |app: &mut YtApp, ctx: &egui::Context, route: Route, id: &str, v: Vec<_>| {
            app.navigate(route, ctx);
            let mut load = mock_watch(id, id);
            load.streams.videos = v;
            app.backend.send_test(BgMessage::Watch {
                epoch: app.account_epoch,
                gen_id: app.watch_gen,
                video_id: id.into(),
                sub_seq: 0,
                res: Ok(Box::new(load)),
            });
            app.drain_messages(ctx);
        };

    // Set independent defaults: 2160p for normal videos, 720p for Shorts.
    let q2160 = QualityMode::Manual {
        height: 2160,
        fps: None,
    };
    let q1080 = QualityMode::Manual {
        height: 1080,
        fps: None,
    };
    let q720 = QualityMode::Manual {
        height: 720,
        fps: None,
    };
    let q480 = QualityMode::Manual {
        height: 480,
        fps: None,
    };
    assert!(UiAction::SetDefaultVideoQuality(q2160).changes_persisted_setting());
    assert!(UiAction::SetDefaultShortsQuality(q720).changes_persisted_setting());
    assert!(!UiAction::SelectQuality(q480).changes_persisted_setting());

    app.apply_actions(
        vec![
            UiAction::SetDefaultVideoQuality(q2160),
            UiAction::SetDefaultShortsQuality(q720),
        ],
        &ctx,
    );
    assert_eq!(app.lib.normal_quality_pref, q2160.into());
    assert_eq!(app.lib.shorts_quality_pref, q720.into());

    let normal_ladder = vec![
        vfmt(313, 3840, 2160, 2160),
        vfmt(137, 1920, 1080, 1080),
        vfmt(136, 1280, 720, 720),
        vfmt(135, 854, 480, 480),
    ];
    let shorts_ladder = vec![
        vfmt(399, 1080, 1920, 1080),
        vfmt(398, 720, 1280, 720),
        vfmt(397, 480, 854, 480),
    ];

    // Normal video loads at 2160p; changing defaults in Settings does not restart it.
    deliver_watch(
        &mut app,
        &ctx,
        Route::Watch("AAAAAAAAAAA".into()),
        "AAAAAAAAAAA",
        normal_ladder.clone(),
    );
    assert_eq!(app.quality, q2160);
    assert_eq!(app.effective_quality, q2160);
    app.playback.phase = PlaybackPhase::Playing;
    app.apply_actions(vec![UiAction::SetDefaultVideoQuality(q1080)], &ctx);
    assert_eq!(app.quality, q2160);
    assert_eq!(app.effective_quality, q2160);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert_eq!(app.lib.shorts_quality_pref, q720.into());

    // Manual override applies to the current video only (and survives same-video recovery).
    app.apply_actions(vec![UiAction::SelectQuality(q480)], &ctx);
    assert_eq!(app.quality, q480);
    assert_eq!(app.effective_quality, q480);
    assert_eq!(app.lib.normal_quality_pref, q1080.into());
    app.playback.recovery_in_flight = true;
    let mut rec = mock_watch("AAAAAAAAAAA", "AAAAAAAAAAA").streams;
    rec.videos = normal_ladder.clone();
    app.backend.send_test(BgMessage::RecoveredStreams {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "AAAAAAAAAAA".into(),
        res: Ok(Box::new(rec)),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.quality, q480);
    assert_eq!(app.effective_quality, q480);

    // Next normal video reverts to the saved normal default (1080p).
    deliver_watch(
        &mut app,
        &ctx,
        Route::Watch("BBBBBBBBBBB".into()),
        "BBBBBBBBBBB",
        normal_ladder.clone(),
    );
    assert_eq!(app.quality, q1080);
    assert_eq!(app.effective_quality, q1080);

    // Short uses the independent Shorts default (720p).
    deliver_watch(
        &mut app,
        &ctx,
        Route::Shorts("CCCCCCCCCCC".into()),
        "CCCCCCCCCCC",
        shorts_ladder.clone(),
    );
    assert_eq!(app.quality, q720);
    assert_eq!(app.effective_quality, q720);

    // Manual override on a Short applies only to that Short; next Short uses 720p again.
    app.apply_actions(vec![UiAction::SelectQuality(q1080)], &ctx);
    assert_eq!(app.effective_quality, q1080);
    assert_eq!(app.lib.shorts_quality_pref, q720.into());
    deliver_watch(
        &mut app,
        &ctx,
        Route::Shorts("DDDDDDDDDDD".into()),
        "DDDDDDDDDDD",
        shorts_ladder.clone(),
    );
    assert_eq!(app.quality, q720);
    assert_eq!(app.effective_quality, q720);

    // Unavailable Short preference falls back cleanly without overwriting saved pref.
    app.apply_actions(vec![UiAction::SetDefaultShortsQuality(q2160)], &ctx);
    deliver_watch(
        &mut app,
        &ctx,
        Route::Shorts("EEEEEEEEEEE".into()),
        "EEEEEEEEEEE",
        shorts_ladder,
    );
    assert_eq!(app.lib.shorts_quality_pref, q2160.into());
    assert_eq!(app.quality, q2160);
    assert_eq!(app.effective_quality, q1080);
    assert!(app.status_note.is_some());

    // Direct /shorts/ WatchLink also picks the Shorts default.
    app.apply_actions(
        vec![
            UiAction::SetDefaultVideoQuality(q1080),
            UiAction::SetDefaultShortsQuality(q720),
        ],
        &ctx,
    );
    app.navigate(
        Route::WatchLink(crate::api::VideoLink {
            id: "FFFFFFFFFFF".into(),
            start: None,
            playlist: None,
            is_short: true,
        }),
        &ctx,
    );
    assert!(app.is_current_route_short());
    assert_eq!(app.default_quality_for_current_route(), q720);

    // Persist profile 1, create profile 2 with different defaults, verify isolation on reload.
    app.flush_and_shutdown_storage();

    let mut app2 = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app2);
    assert_eq!(app2.lib.normal_quality_pref, q1080.into());
    assert_eq!(app2.lib.shorts_quality_pref, q720.into());

    app2.apply_actions(vec![UiAction::CreateProfile("Work".into())], &ctx);
    let mut work_id = None;
    for _ in 0..80 {
        app2.drain_storage_for_test();
        if let Some(p) = app2.lib.profiles.iter().find(|p| p.name == "Work") {
            work_id = Some(p.id);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let work_id = work_id.expect("Work profile created");
    app2.apply_actions(vec![UiAction::SwitchProfile(work_id)], &ctx);
    wait_snapshot_ready(&mut app2);
    assert_eq!(app2.lib.active_profile_id, work_id);
    app2.apply_actions(
        vec![
            UiAction::SetDefaultVideoQuality(QualityMode::DataSaver),
            UiAction::SetDefaultShortsQuality(QualityMode::BatterySaver),
        ],
        &ctx,
    );
    app2.flush_and_shutdown_storage();

    let mut app3 = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app3);
    assert_eq!(app3.lib.active_profile_id, work_id);
    assert_eq!(app3.lib.normal_quality_pref, QualityMode::DataSaver.into());
    assert_eq!(
        app3.lib.shorts_quality_pref,
        QualityMode::BatterySaver.into()
    );
    app3.apply_actions(vec![UiAction::SwitchProfile(1)], &ctx);
    wait_snapshot_ready(&mut app3);
    assert_eq!(app3.lib.active_profile_id, 1);
    assert_eq!(app3.lib.normal_quality_pref, q1080.into());
    assert_eq!(app3.lib.shorts_quality_pref, q720.into());
    app3.flush_and_shutdown_storage();
}

#[test]
fn snapshot_error_unblocks_deferred_startup_search_without_hanging() {
    use std::sync::atomic::Ordering;

    let ctx = egui::Context::default();
    let dir = TestStorageDir::new("snapshot_err");
    std::fs::write(dir.0.join("data"), b"blocker").unwrap();

    let mut app = YtApp::new_headless_with_storage(&dir.0);
    app.history[0] = Route::Search("blocked snapshot".into());
    app.hist_idx = 0;
    app.activate_route(Route::Search("blocked snapshot".into()), &ctx);
    assert!(app.discovery.deferred_until_snapshot);
    assert!(app.loading_list);

    wait_snapshot_ready(&mut app);

    assert!(!app.discovery.deferred_until_snapshot);
    assert!(app.lib.snapshot_ready);
    assert!(app.lib.discard_watch_progress);
    assert!(app.private_mode_flag.load(Ordering::Relaxed));
    assert!(app.lib.storage_notice.is_some());
    assert!(app.error.is_none());
}

#[test]
fn recovery_backoff_spaces_transient_io_outages_and_stops_at_max_recoveries() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Recovery Backoff"))),
    });
    app.drain_messages(&ctx);
    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);

    app.issue_seek_absolute(440.0);
    app.try_schedule_recovery("stream connection interrupted".into());
    let d1 = app.playback.recovery_due.expect("attempt 1 due");
    let rem1 = d1.saturating_duration_since(std::time::Instant::now());
    assert!(rem1 <= std::time::Duration::from_millis(600));
    assert_eq!(app.playback.recovery_pos, Some(440.0));
    app.playback.recovering = false;

    app.try_schedule_recovery("stream connection interrupted".into());
    let d2 = app.playback.recovery_due.expect("attempt 2 due");
    let rem2 = d2.saturating_duration_since(std::time::Instant::now());
    assert!(rem2 >= std::time::Duration::from_millis(3000));
    app.playback.recovering = false;

    app.try_schedule_recovery("stream connection interrupted".into());
    let d3 = app.playback.recovery_due.expect("attempt 3 due");
    let rem3 = d3.saturating_duration_since(std::time::Instant::now());
    assert!(rem3 >= std::time::Duration::from_millis(6500));
    app.playback.recovering = false;

    // 4th attempt exceeds MAX_RECOVERIES (3) and transitions cleanly to Error.
    app.try_schedule_recovery("stream connection interrupted".into());
    assert_eq!(app.playback.phase, PlaybackPhase::Error);
    assert!(app.error.is_some());
}

#[test]
fn near_end_seek_at_genuine_eof_completes_without_recovery() {
    // WIN-FP1-005 repro: a seek targeting the file's final moments (near-end launch
    // link, skip or drag landing inside the last second) cannot pass the 600ms settle
    // hold before `eof-reached` latches, so it stays "unsettled"; genuine completion
    // was then misclassified as "stream interrupted before reaching target" and
    // recovery was scheduled. Windows evidence: 5C_HPTJg5ek from the 141s mark
    // reported that interruption at ~148.60s on a 148.58s video and retried through
    // attempt 3 even though the video had genuinely completed.
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Near End Completion"))),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 148.58;
    app.status.seekable = true;
    app.status.time_pos = 148.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);

    // Near-end seek lands 0.38s before the end; EOF latches inside the settle hold.
    app.issue_seek_absolute(148.2);
    app.status.time_pos = 148.2;
    app.status.eof_reached = true;
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart, MpvSignal::EofReached(true)]);

    // Genuine completion: Ended, no recovery scheduled, bounded budget untouched.
    assert_eq!(app.playback.phase, PlaybackPhase::Ended);
    assert!(app.playback.recovery_due.is_none());
    assert_eq!(app.playback.recovery_attempts, 0);
    assert!(!app.playback.has_unsettled_seek());
}

#[test]
fn near_end_recovery_reload_terminates_at_ended_not_recovery_loop() {
    // WIN-FP1-005 loop guard: once recovery was scheduled with a near-end target, the
    // reload's restore seek re-arms a tail target that immediately hits EOF again;
    // that completion must settle as Ended instead of scheduling a further recovery
    // attempt (the pre-fix run looped attempt 1 -> 2 -> 3 -> Error).
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Near End Reload"))),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 148.58;
    app.status.seekable = true;
    app.status.time_pos = 148.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);

    // Near-end target pending when the stream is interrupted: attempt 1 scheduled.
    app.issue_seek_absolute(148.2);
    app.try_schedule_recovery("stream connection interrupted".into());
    assert_eq!(app.playback.recovery_attempts, 1);
    app.playback.recovery_due = None;

    // Recovery reload restores the preserved near-end target.
    let restore_pos = app.playback.recovery_pos.take();
    app.playback.begin_load(
        "ytchunk://2".into(),
        2,
        PendingRestore {
            seek_pos: restore_pos,
            paused: false,
        },
        false,
        true,
    );
    app.status.eof_reached = false;
    app.status.time_pos = 0.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 2,
            path: "ytchunk://2".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://2".into(),
        },
    ]);
    assert!(app.playback.has_unsettled_seek());

    // Restored tail seek lands; EOF latches within the settle hold.
    app.status.time_pos = 148.5;
    app.status.eof_reached = true;
    app.handle_mpv_signals(&[MpvSignal::EofReached(true)]);

    // The reload completed the video: Ended, no second recovery attempt scheduled.
    assert_eq!(app.playback.phase, PlaybackPhase::Ended);
    assert_eq!(app.playback.recovery_attempts, 1);
    assert!(app.playback.recovery_due.is_none());
}

#[test]
fn cdn_probe_transport_refusal_keeps_outage_retry_spacing() {
    // WIN-FP1-001 repro (playing fast-refusal variant): during a ~13s CDN blackout
    // the recovery refresh's reachability probe fails at the transport layer. That
    // reason must not carry the "403" marker (genuine HTTP rejections own it), so the
    // bounded non-403 outage spacing applies and the 3-attempt budget spans the
    // blackout instead of collapsing onto the fast expired-URL cadence (~4.6s) and
    // erroring at the stale failure position mid-outage.
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "aqz-KE-bpKQ".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("aqz-KE-bpKQ", "Fast Refusal Outage"))),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 596.0;
    app.status.seekable = true;
    app.status.time_pos = 59.08;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    app.issue_seek_absolute(440.0);

    // Initial demuxer failure (attempt 1, fast probe as always).
    let transport = "resolved stream URL unreachable on CDN probe (connection failed)".to_owned();
    app.try_schedule_recovery(transport.clone());
    assert_eq!(app.playback.recovery_pos, Some(440.0));
    let d1 = app.playback.recovery_due.expect("attempt 1 due");
    let rem1 = d1.saturating_duration_since(std::time::Instant::now());
    assert!(rem1 <= std::time::Duration::from_millis(600));
    app.playback.recovering = false;

    // Refresh 1 refused at the transport layer: attempt 2 keeps outage spacing.
    app.try_schedule_recovery(transport.clone());
    let d2 = app.playback.recovery_due.expect("attempt 2 due");
    let rem2 = d2.saturating_duration_since(std::time::Instant::now());
    assert!(rem2 >= std::time::Duration::from_millis(3000));
    app.playback.recovering = false;

    // Refresh 2 refused: attempt 3 spacing covers the remainder of the 13s blackout.
    app.try_schedule_recovery(transport.clone());
    let d3 = app.playback.recovery_due.expect("attempt 3 due");
    let rem3 = d3.saturating_duration_since(std::time::Instant::now());
    assert!(rem3 >= std::time::Duration::from_millis(8000));
    app.playback.recovering = false;

    // A 4th transport failure still ends in bounded Error: retry limits unchanged.
    app.try_schedule_recovery(transport);
    assert_eq!(app.playback.phase, PlaybackPhase::Error);
    assert!(app.error.is_some());
}

#[test]
fn expired_url_403_recovery_keeps_fast_refresh_cadence() {
    // Contrast guard for WIN-FP1-001: a genuine HTTP 403 from the CDN means the URL
    // is expired and a fresh URL can succeed immediately, so those reasons keep the
    // fast retry cadence (400ms/1200ms/3000ms) rather than outage spacing.
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "aqz-KE-bpKQ".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("aqz-KE-bpKQ", "Expired URL"))),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 596.0;
    app.status.time_pos = 59.08;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);

    let expired = "stream URL expired (HTTP 403)".to_owned();
    app.try_schedule_recovery(expired.clone());
    let d1 = app.playback.recovery_due.expect("attempt 1 due");
    let rem1 = d1.saturating_duration_since(std::time::Instant::now());
    assert!(rem1 <= std::time::Duration::from_millis(600));
    app.playback.recovering = false;

    app.try_schedule_recovery(expired);
    let d2 = app.playback.recovery_due.expect("attempt 2 due");
    let rem2 = d2.saturating_duration_since(std::time::Instant::now());
    assert!(rem2 <= std::time::Duration::from_millis(1300));
}

#[test]
fn taskbar_shows_indeterminate_while_buffering_and_restores_progress_on_resume() {
    // WIN-FP3.1-001 regression: a mid-playback buffer underrun must surface as
    // TBPF_INDETERMINATE (activity without a progress proportion) instead of freezing
    // the last determinate fill, and normal determinate progress must return at the
    // actual position once playback resumes.
    use crate::platform::win_shell::{
        TASKBAR_INDETERMINATE, TASKBAR_NORMAL, compute_taskbar_state,
    };

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "aqz-KE-bpKQ".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch(
            "aqz-KE-bpKQ",
            "Taskbar Buffering Test",
        ))),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 634.57;
    app.status.seekable = true;
    app.status.time_pos = 80.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);

    let applied = |app: &YtApp| {
        app.desktop
            .bridge
            .taskbar_last_media()
            .map(|s| {
                let t = compute_taskbar_state(true, s);
                (t.state, t.permille)
            })
            .expect("taskbar snapshot delivered")
    };

    // Baseline: normal determinate progress while playing.
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(applied(&app), (TASKBAR_NORMAL, 126)); // 80.0 / 634.57s

    // Mid-playback buffer underrun (no user pause) must show the indeterminate stripe.
    app.status.buffering = true;
    app.handle_mpv_signals(&[]);
    assert_eq!(app.playback.phase, PlaybackPhase::Buffering);
    app.sync_desktop_outputs(&ctx, false);
    // Before the fix this stayed TASKBAR_NORMAL with the frozen 126 permille fill.
    assert_eq!(applied(&app), (TASKBAR_INDETERMINATE, 0));

    // Playback resumes at the actual position: determinate progress returns.
    app.status.buffering = false;
    app.status.time_pos = 122.2;
    app.handle_mpv_signals(&[]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(applied(&app), (TASKBAR_NORMAL, 193)); // 122.2 / 634.57s
}

#[test]
fn taskbar_clears_indicator_at_genuine_ended_eof() {
    // WIN-FP3.1-002 regression: reaching genuine EOF with the watch window still open
    // must clear the indicator with TBPF_NOPROGRESS even though mpv's keep-open mode
    // leaves the core paused at the last frame. The ordinary paused mapping must not
    // hold a full yellow determinate bar at 1000 permille until shutdown.
    use crate::platform::win_shell::{TASKBAR_NO_PROGRESS, TASKBAR_NORMAL, compute_taskbar_state};

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("jNQXAC9IVRw".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "jNQXAC9IVRw".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("jNQXAC9IVRw", "Taskbar Ended Test"))),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 18.94;
    app.status.seekable = true;
    app.status.time_pos = 18.4;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);

    let applied = |app: &YtApp| {
        app.desktop
            .bridge
            .taskbar_last_media()
            .map(|s| {
                let t = compute_taskbar_state(true, s);
                (s.paused, t.state, t.permille)
            })
            .expect("taskbar snapshot delivered")
    };

    // Baseline: normal determinate progress near the end of the short clip.
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(applied(&app), (false, TASKBAR_NORMAL, 971)); // 18.4 / 18.94s

    // Genuine EOF: keep-open pauses the core at the last frame; phase becomes Ended.
    app.status.eof_reached = true;
    app.status.paused = true;
    app.status.time_pos = 18.94;
    app.handle_mpv_signals(&[MpvSignal::EofReached(true)]);
    assert_eq!(app.playback.phase, PlaybackPhase::Ended);

    app.sync_desktop_outputs(&ctx, false);
    // The snapshot still reports the keep-open paused flag, proving genuine completion
    // is no longer overridden by the ordinary paused state (was PAUSED @ 1000 permille).
    assert_eq!(applied(&app), (true, TASKBAR_NO_PROGRESS, 0));
}

#[test]
fn lock_unlock_cycles_keep_phase_smtc_and_pause_intent_in_sync() {
    // WIN-DESKTOP-001 regression (DESK-W08): with "Pause Video on Screen Lock" on and
    // background playback off, every lock must pause actual decoding and report Paused,
    // and every unlock must resume decoding AND re-enter `Playing` so Windows media
    // reports Playing (not "Stopped") and a following lock can pause again. Before the
    // fix the unlock only unpaused the mpv core while the phase machine stayed Paused
    // (the per-frame resync skips non-active phases), so SMTC computed
    // playing=false/paused=false ("Stopped") and the second lock's Playing guard
    // never fired: playback ran ~11s behind the lock screen.
    use crate::platform::events::PlatformEvent;

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "aqz-KE-bpKQ".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("aqz-KE-bpKQ", "Lock Unlock Sync Test"))),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 634.57;
    app.status.seekable = true;
    app.status.time_pos = 376.85;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);

    // DESK-W08 configuration: lock pause on, background playback off.
    app.global_cfg.desktop.pause_on_screen_lock = true;
    app.lib.background_playback = false;

    // Windows media (SMTC) playback status derived from the synced snapshot:
    // 3 = Playing, 4 = Paused, 2 = Stopped (same mapping as win_shell).
    let smtc_status = |app: &YtApp| {
        let s = app
            .desktop
            .bridge
            .taskbar_last_media()
            .expect("snapshot delivered");
        if s.playing && !s.paused {
            3
        } else if s.paused {
            4
        } else {
            2
        }
    };
    let lock = |app: &mut YtApp, ctx: &egui::Context| {
        app.desktop
            .bridge
            .inject_event(PlatformEvent::SessionLocked);
        app.drain_platform_events(ctx);
    };
    let unlock = |app: &mut YtApp, ctx: &egui::Context| {
        app.desktop
            .bridge
            .inject_event(PlatformEvent::SessionUnlocked);
        app.drain_platform_events(ctx);
    };

    // Cycle 1: lock pauses; unlock restores a consistent Playing state.
    lock(&mut app, &ctx);
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
    assert!(app.desktop.paused_by_lock);
    assert!(app.status.paused);
    assert_eq!(smtc_status(&app), 4); // Paused

    unlock(&mut app, &ctx);
    app.sync_desktop_outputs(&ctx, false);
    // Before the fix: phase stayed Paused while decoding resumed and SMTC reported 2.
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert!(!app.desktop.paused_by_lock);
    assert!(!app.status.paused);
    assert_eq!(smtc_status(&app), 3); // Playing

    // Cycle 2: the second lock must pause again (previously it did nothing).
    app.status.time_pos = 383.0;
    lock(&mut app, &ctx);
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
    assert!(app.desktop.paused_by_lock); // Previously stayed false: no pause issued.
    assert!(app.status.paused);
    assert_eq!(smtc_status(&app), 4);
    unlock(&mut app, &ctx);
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert!(!app.desktop.paused_by_lock);
    assert_eq!(smtc_status(&app), 3);

    // Manually paused media must not be resumed by unlock.
    app.playback.user_paused = true;
    app.status.paused = true;
    app.playback.sync_from_mpv(&app.status);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
    lock(&mut app, &ctx);
    assert!(!app.desktop.paused_by_lock); // Lock must not adopt a user pause.
    unlock(&mut app, &ctx);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
    assert!(app.playback.user_paused);

    // Background playback preference: with it enabled, a lock must not pause.
    app.playback.user_paused = false;
    app.status.paused = false;
    app.playback.sync_from_mpv(&app.status);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    app.lib.background_playback = true;
    lock(&mut app, &ctx);
    assert!(!app.desktop.paused_by_lock);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing); // Kept playing.
    app.lib.background_playback = false;
}

#[test]
fn modern_standby_suspend_pauses_with_user_intent_and_wake_stays_paused_until_play() {
    // WIN-DESKTOP-002 regression (DESK-W09): on Modern Standby hosts the legacy
    // WM_POWERBROADCAST never reached the shell window, so suspend/resume never
    // paused anything and playback resumed decoding immediately after wake. With
    // the PowerRegisterSuspendResumeNotification events wired into the same
    // SystemSuspend/SystemResume handlers, suspend must pause with user intent
    // (so an explicit Play can actually resume), wake must keep playback paused
    // until that Play, and a manually paused player must be left untouched.
    use crate::platform::events::PlatformEvent;

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "aqz-KE-bpKQ".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch(
            "aqz-KE-bpKQ",
            "Modern Standby Pause Test",
        ))),
    });
    app.drain_messages(&ctx);

    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 634.57;
    app.status.seekable = true;
    app.status.time_pos = 120.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);

    let suspend = |app: &mut YtApp, ctx: &egui::Context| {
        app.desktop
            .bridge
            .inject_event(PlatformEvent::SystemSuspend);
        app.drain_platform_events(ctx);
    };
    let resume = |app: &mut YtApp, ctx: &egui::Context| {
        app.desktop.bridge.inject_event(PlatformEvent::SystemResume);
        app.drain_platform_events(ctx);
    };

    // Modern Standby entry: pause adopts user intent so explicit Play works after wake.
    app.playback.restore = Some(PendingRestore {
        seek_pos: Some(10.0),
        paused: false,
    });
    suspend(&mut app, &ctx);
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
    assert!(app.status.paused);
    assert!(app.playback.user_paused);
    assert!(app.desktop.paused_by_suspend);
    // A recovery reload after wake must restore the suspended pause, not auto-play.
    assert!(app.playback.restore.as_ref().is_some_and(|r| r.paused));

    // Wake: playback stays paused (no auto-resume) until an explicit Play.
    resume(&mut app, &ctx);
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
    assert!(app.status.paused);
    assert!(app.playback.user_paused);
    assert!(!app.desktop.paused_by_suspend);

    // The explicit Play (Windows media controls / app button) now resumes.
    app.desktop.bridge.inject_event(PlatformEvent::MediaPlay);
    app.drain_platform_events(&ctx);
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert!(!app.status.paused);
    assert!(!app.playback.user_paused);

    // A player the user paused manually before sleep stays paused and is not
    // touched by the suspend/resume pair.
    app.playback.user_paused = true;
    app.status.paused = true;
    app.playback.sync_from_mpv(&app.status);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
    suspend(&mut app, &ctx);
    assert!(!app.desktop.paused_by_suspend); // Suspend must not adopt a user pause.
    resume(&mut app, &ctx);
    app.sync_desktop_outputs(&ctx, false);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
    assert!(app.playback.user_paused);
}

#[test]
fn video_texture_presentation_gates_premature_frames() {
    use super::state::video_texture_visible as vis;

    // FP4.1 video switch: the loading presentation covers the viewport until the new
    // file is loaded AND a valid frame at the intended start position exists — no
    // first-frame flash behind the loading indicator and no stale frame from the
    // previous video.
    assert!(!vis(false, true, false, false, false, false));
    assert!(!vis(false, true, true, false, false, false));
    assert!(!vis(false, true, false, false, false, true));
    assert!(vis(false, true, true, false, false, true));

    // Watch details still resolving: never present a video texture.
    assert!(!vis(true, true, true, false, false, true));
    assert!(!vis(true, true, true, true, true, true));

    // FP4.1 recovery reload of the same video: the player retained the last valid
    // frame, so the frozen frame stays presented (no thumbnail/first-frame flash)
    // while the replacement file is still loading.
    assert!(vis(false, true, false, true, false, true));

    // FP4.4 same-video quality switch: the player also retains the last valid frame
    // across the reload, so the frozen old-quality frame stays presented instead of
    // tearing down to the loading thumbnail for the whole switch.
    assert!(vis(false, true, false, false, true, true));
    // Without a retained frame (e.g. audio-only transition) the loading presentation
    // stays in force even mid-switch.
    assert!(!vis(false, true, false, false, true, false));
    // A quality switch while the watch details are still resolving never presents.
    assert!(!vis(true, true, false, false, true, true));

    // No watch target at all: never present.
    assert!(!vis(false, false, true, false, false, true));
}

#[test]
fn recovery_reload_preserves_presentation_gate_and_intent_until_target_lands() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Frame Hold Test"))),
    });
    app.drain_messages(&ctx);
    app.loading_watch = false;

    // Playing at 440s (last valid frame presented).
    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 634.57;
    app.status.seekable = true;
    app.status.time_pos = 440.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    // Frame gate open: file loaded with a valid frame (player-side has_video_frame).
    assert!(super::state::video_texture_visible(
        false,
        true,
        app.playback.file_loaded,
        app.playback.recovering,
        app.playback.switching_quality,
        true
    ));

    // Stream failure during a 440s seek -> recovery scheduled with the pending target.
    app.issue_seek_absolute(440.0);
    app.status.eof_reached = true;
    app.status.time_pos = 48.05;
    app.handle_mpv_signals(&[MpvSignal::EofReached(true)]);
    app.status.eof_reached = false;
    assert_eq!(app.playback.phase, PlaybackPhase::Recovering);
    assert!(app.playback.recovering);
    // During the outage the last valid frame stays retained (the player keeps
    // has_video_frame across the reload; the render hold keeps it in the FBO).
    assert!(super::state::video_texture_visible(
        false,
        true,
        app.playback.file_loaded,
        app.playback.recovering,
        app.playback.switching_quality,
        true
    ));

    // Recovery reload begins: begin_load clears file_loaded for the replacement file
    // while `recovering` keeps the retained frame presented.
    app.playback.begin_load(
        "ytchunk://2".into(),
        2,
        PendingRestore {
            seek_pos: Some(440.0),
            paused: false,
        },
        false,
        true,
    );
    assert_eq!(app.playback.phase, PlaybackPhase::Recovering);
    assert!(!app.playback.file_loaded);
    assert!(super::state::video_texture_visible(
        false,
        true,
        app.playback.file_loaded,
        app.playback.recovering,
        app.playback.switching_quality,
        true
    ));

    // FileLoaded arms the restore seek (ApplyRestore); the premature start frame is
    // still held back by the player's presentation hold, so the retained frame gate
    // stays the same presentation.
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 2,
            path: "ytchunk://2".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://2".into(),
        },
    ]);
    assert!(app.playback.file_loaded);
    assert!(app.playback.restore.is_none());
    assert!(app.playback.pending_seek.is_some());
    assert_eq!(app.playback.pending_seek.map(|p| p.target), Some(440.0));

    // Restart at the file start (position 0) must NOT settle the pending target and
    // the presentation gate must not flip on a premature restart (player hold stays
    // armed: position 0.0 is not the 440s target). The phase stays Recovering (the
    // reload is still converging on the pending target).
    app.status.time_pos = 0.0;
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart]);
    assert!(app.playback.pending_seek.is_some_and(|p| p.target == 440.0));
    assert_eq!(app.playback.phase, PlaybackPhase::Recovering);

    // Restart at the restore target: the hold releases, the correct frame presents,
    // recovery clears and playback continues from the target position.
    app.status.time_pos = 440.25;
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart]);
    assert!(app.playback.pending_seek.is_none());
    assert!(!app.playback.recovering);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert!(super::state::video_texture_visible(
        false,
        true,
        app.playback.file_loaded,
        app.playback.recovering,
        app.playback.switching_quality,
        true
    ));
}

#[test]
fn quality_switch_restore_skips_redundant_confirm_seek_and_keeps_recovery_target() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    let now = crate::streams::resolver::now_unix_secs().unwrap();
    let mut load = mock_watch("5C_HPTJg5ek", "Switch Latency Test");
    load.streams.videos = vec![MediaFormat {
        itag: 399,
        is_video: true,
        codec: "av01".into(),
        width: 1920,
        height: 1080,
        quality_tier: 1080,
        fps: 60,
        bitrate: 4_500_000,
        content_length: Some(15_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 8,
        audio_lang: None,
        audio_label: None,
        is_default_audio: false,
        url: format!(
            "https://rr1.googlevideo.com/videoplayback?expire={}",
            now + 3600
        ),
    }];
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(load)),
    });
    app.drain_messages(&ctx);
    app.loading_watch = false;

    // Manual quality switch at the current position: the replacement stream is asked to
    // open at that position (`loadfile <uri> replace -1 start=35.000`), which
    // `stream_loaded_at` records for the post-load restore logic.
    app.status.time_pos = 35.0;
    app.status.duration = 634.57;
    app.load_stream_quality(
        QualityMode::Manual {
            height: 1080,
            fps: Some(60),
        },
        Some(35.0),
        true,
        false,
    );
    assert_eq!(
        app.quality,
        QualityMode::Manual {
            height: 1080,
            fps: Some(60)
        }
    );
    assert_eq!(app.stream_loaded_at, Some(35.0));

    // Player-side load completed: `begin_load` + StartFile + FileLoaded arm the restore.
    // Because the stream was opened exactly at the restore target, ApplyRestore skips the
    // redundant confirm seek (a demuxer flush + keyframe/exact seek + second
    // PLAYBACK_RESTART cycle) and arms only the WIN-FP1-001 pending target.
    app.playback.begin_load(
        "ytchunk://2".into(),
        2,
        PendingRestore {
            seek_pos: Some(35.0),
            paused: false,
        },
        true,
        false,
    );
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 2,
            path: "ytchunk://2".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://2".into(),
        },
    ]);
    assert!(app.playback.restore.is_none());
    let pending = app
        .playback
        .pending_seek
        .expect("pending target armed without a confirm seek command");
    assert_eq!(pending.target, 35.0);
    assert!(pending.exact);

    // A failure mid-switch still recovers to the recorded target (WIN-FP1-001 policy:
    // pending target wins over recovery position and stale time_pos).
    let resume = crate::mpv::state::recovery_restore_position(
        app.playback.pending_seek.map(|p| p.target),
        app.playback.recovery_pos,
        app.status.time_pos,
    );
    assert_eq!(resume, Some(35.0));

    // The first PLAYBACK_RESTART at the open position completes the switch without a
    // second seek cycle: the pending target is satisfied and playback continues.
    app.status.time_pos = 35.1;
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart]);
    assert!(app.playback.pending_seek.is_none());
    assert!(!app.playback.switching_quality);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);

    // Contrast: a restore whose target differs from where the stream opened (a resume
    // applied to a fresh load from 0, or an audio-only reload without `start=`) still
    // issues the real restore seek through the exact tracker.
    app.playback.begin_load(
        "ytchunk://3".into(),
        3,
        PendingRestore {
            seek_pos: Some(96.0),
            paused: false,
        },
        false,
        false,
    );
    app.stream_loaded_at = None;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 3,
            path: "ytchunk://3".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://3".into(),
        },
    ]);
    assert_eq!(app.playback.pending_seek.map(|p| p.target), Some(96.0));
}

#[test]
fn quality_switch_retains_presentation_until_the_new_quality_lands() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Switch Hold Test"))),
    });
    app.drain_messages(&ctx);
    app.loading_watch = false;

    // Playing (frame presented, phase Playing).
    app.playback.begin_load(
        "ytchunk://1".into(),
        1,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.duration = 634.57;
    app.status.time_pos = 35.0;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 1,
            path: "ytchunk://1".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://1".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);

    // Same-video quality switch begins: `file_loaded` is cleared for the replacement
    // while `switching_quality` keeps the retained last frame presented (the player kept
    // `has_video_frame` across this reload) instead of the loading thumbnail.
    app.playback.begin_load(
        "ytchunk://2".into(),
        2,
        PendingRestore {
            seek_pos: Some(35.0),
            paused: false,
        },
        true,
        false,
    );
    assert_eq!(app.playback.phase, PlaybackPhase::SwitchingQuality);
    assert!(!app.playback.file_loaded);
    assert!(super::state::video_texture_visible(
        false,
        true,
        app.playback.file_loaded,
        app.playback.recovering,
        app.playback.switching_quality,
        true
    ));
    // Timeline presentation is preserved across the switch: the seek bar keeps showing
    // the current position/duration of the same video instead of flashing to 0:00.
    assert_eq!(app.status.time_pos, 35.0);
    assert_eq!(app.status.duration, 634.57);

    // The replacement lands at the same position: the switch completes and normal
    // presentation gating resumes.
    app.stream_loaded_at = Some(35.0);
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 2,
            path: "ytchunk://2".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://2".into(),
        },
    ]);
    app.handle_mpv_signals(&[MpvSignal::PlaybackRestart]);
    assert!(!app.playback.switching_quality);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
}

#[test]
fn abr_starvation_window_survives_recovery_and_downgrades_after_reload_completes() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    let mut load = mock_watch("5C_HPTJg5ek", "Recovery ABR Test");
    load.streams.videos = vec![
        MediaFormat {
            itag: 401,
            is_video: true,
            codec: "av01".into(),
            width: 3840,
            height: 2160,
            quality_tier: 2160,
            fps: 60,
            bitrate: 18_000_000,
            content_length: Some(50_000_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
            url: "https://rr1.googlevideo.com/videoplayback?sig=SECRET_4K".into(),
        },
        MediaFormat {
            itag: 399,
            is_video: true,
            codec: "av01".into(),
            width: 1920,
            height: 1080,
            quality_tier: 1080,
            fps: 60,
            bitrate: 4_500_000,
            content_length: Some(15_000_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
            url: "https://rr1.googlevideo.com/videoplayback?sig=SECRET_1080".into(),
        },
    ];
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(load)),
    });
    app.drain_messages(&ctx);

    // Auto mode, 4K playing, starved (7 Mbps estimate against an 18 Mbps stream).
    app.current_quality_tier = 2160;
    app.video_bitrate = 18_000_000;
    app.audio_bitrate = 128_000;
    app.status.cache_secs = 2.0;
    app.status.paused = false;
    app.playback.user_paused = false;
    app.net_telemetry.est_bps = 7_000_000.0;
    app.net_telemetry.downloaded_bytes = 2_000_000;
    let t0 = std::time::Instant::now();

    // Starved while playing: the 2s window arms but nothing fires yet.
    app.playback.phase = PlaybackPhase::Playing;
    app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
    app.evaluate_abr(t0);
    assert_eq!(app.abr_max_height, None);

    // Sustained poor connectivity fails the reads and playback enters recovery reloads.
    // Evaluations during Recovering hold decisions (no switch mid-reload)...
    app.playback.phase = PlaybackPhase::Recovering;
    app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
    app.evaluate_abr(t0 + std::time::Duration::from_secs(2));
    app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
    app.evaluate_abr(t0 + std::time::Duration::from_secs(3));
    assert_eq!(app.abr_max_height, None);

    // ...but the starvation window is retained across the reload, so the first
    // evaluation after it completes (Buffering on the replacement stream) downgrades
    // immediately instead of restarting the 2s clock and looping recoveries at 4K.
    app.playback.phase = PlaybackPhase::Buffering;
    app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
    app.evaluate_abr(t0 + std::time::Duration::from_secs(4));
    assert_eq!(app.abr_max_height, Some(1080));
    assert!(
        app.abr_note
            .as_deref()
            .is_some_and(|n| n.contains("2160p -> 1080p"))
    );
}

#[test]
fn auto_downgrade_reload_window_reports_no_false_audio_loss() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    let now = crate::streams::resolver::now_unix_secs().unwrap();
    let mut load = mock_watch("5C_HPTJg5ek", "FP4.4.1 Audio Loss Test");
    load.streams.videos = vec![
        MediaFormat {
            itag: 701,
            is_video: true,
            codec: "av01".into(),
            width: 3840,
            height: 2160,
            quality_tier: 2160,
            fps: 60,
            bitrate: 18_000_000,
            content_length: Some(50_000_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
            url: format!(
                "https://rr1.googlevideo.com/videoplayback?expire={}",
                now + 3600
            ),
        },
        MediaFormat {
            itag: 399,
            is_video: true,
            codec: "av01".into(),
            width: 1920,
            height: 1080,
            quality_tier: 1080,
            fps: 60,
            bitrate: 4_500_000,
            content_length: Some(15_000_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
            url: format!(
                "https://rr2.googlevideo.com/videoplayback?expire={}",
                now + 3600
            ),
        },
    ];
    load.streams.audios = vec![MediaFormat {
        itag: 251,
        is_video: false,
        codec: "opus".into(),
        width: 0,
        height: 0,
        quality_tier: 0,
        fps: 0,
        bitrate: 160_000,
        content_length: Some(12_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 0,
        audio_lang: Some("en".into()),
        audio_label: Some("English".into()),
        is_default_audio: true,
        url: format!(
            "https://rr3.googlevideo.com/videoplayback?expire={}",
            now + 3600
        ),
    }];
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(load)),
    });
    app.drain_messages(&ctx);
    app.loading_watch = false;

    // Pairing verification: the ABR-capped Auto reload uses the same audio pick as the
    // original load (`load_stream_quality` resolves `pick_audio_for_policy` from the
    // stream list; the quality cap only filters `videos`), so a normal adaptive
    // video-only stream is always paired with the separate audio stream.
    let streams = &app.watch.as_ref().expect("watch loaded").streams;
    assert_eq!(
        crate::streams::quality::pick_audio_for_policy(streams, QualityMode::Auto, None)
            .map(|a| a.itag),
        Some(251)
    );

    // Auto mode playing 4K with audio selected, starved link -> ABR downgrade fires.
    app.quality = QualityMode::Auto;
    app.current_quality_tier = 2160;
    app.video_bitrate = 18_000_000;
    app.audio_bitrate = 160_000;
    app.status.duration = 634.57;
    app.status.time_pos = 35.0;
    app.status.aid = 1;
    app.status.cache_secs = 2.0;
    app.status.paused = false;
    app.playback.user_paused = false;
    app.playback.phase = PlaybackPhase::Playing;
    app.net_telemetry.est_bps = 7_000_000.0;
    app.net_telemetry.downloaded_bytes = 2_000_000;
    let t0 = std::time::Instant::now();
    app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
    app.evaluate_abr(t0 + std::time::Duration::from_secs(3));
    app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
    app.evaluate_abr(t0 + std::time::Duration::from_secs(5));
    assert_eq!(app.abr_max_height, Some(1080));

    // The downgrade issues a same-video quality-switch reload. Through the reload
    // window the FSM holds `SwitchingQuality`, the FP4.3/FP4.4 timeline retention
    // keeps `duration`/`time_pos` at the pre-switch values, and the observed `aid`
    // is 0 until the replacement stream initializes its audio track — exactly the
    // state Stats for Nerds displays on a slow connection (the reported defect).
    app.load_stream_quality(app.quality, Some(35.0), true, false);
    app.playback.begin_load(
        "ytchunk://2".into(),
        2,
        PendingRestore {
            seek_pos: Some(35.0),
            paused: false,
        },
        true,
        false,
    );
    app.status.phase = app.playback.phase;
    app.status.aid = 0;
    assert_eq!(app.playback.phase, PlaybackPhase::SwitchingQuality);
    assert_eq!(app.status.time_pos, 35.0);
    assert_eq!(app.status.duration, 634.57);
    assert!(!crate::ui::audio_loss_indicated(&app.status));

    // The replacement lands at the same position with its audio track selected:
    // playback continues and no audio loss is indicated.
    app.stream_loaded_at = Some(35.0);
    app.status.time_pos = 35.1;
    app.status.aid = 1;
    app.handle_mpv_signals(&[
        MpvSignal::StartFile {
            playlist_entry_id: 2,
            path: "ytchunk://2".into(),
        },
        MpvSignal::FileLoaded {
            path: "ytchunk://2".into(),
        },
        MpvSignal::PlaybackRestart,
    ]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert!(!crate::ui::audio_loss_indicated(&app.status));

    // A genuinely audio-less settled stream (a legitimately silent video) still
    // reports the audio loss once playback is actually running.
    app.status.aid = 0;
    assert!(crate::ui::audio_loss_indicated(&app.status));
}

fn mock_av_watch(video_id: &str, title: &str) -> WatchLoad {
    let mut load = mock_watch(video_id, title);
    load.streams.videos.push(MediaFormat {
        itag: 299,
        is_video: true,
        codec: "avc1".into(),
        width: 1920,
        height: 1080,
        quality_tier: 1080,
        fps: 60,
        bitrate: 4_000_000,
        content_length: Some(20_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 8,
        audio_lang: None,
        audio_label: None,
        is_default_audio: false,
        url: "https://example.invalid/1080p60".into(),
    });
    load.streams.audios.push(MediaFormat {
        itag: 251,
        is_video: false,
        codec: "opus".into(),
        width: 0,
        height: 0,
        quality_tier: 0,
        fps: 0,
        bitrate: 160_000,
        content_length: Some(2_000_000),
        dynamic_range: DynamicRange::Sdr,
        bit_depth: 0,
        audio_lang: Some("en".into()),
        audio_label: Some("English".into()),
        is_default_audio: true,
        url: "https://example.invalid/audio".into(),
    });
    load
}

#[test]
fn audio_only_toggle_preserves_timeline_position_and_records_load_start() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_av_watch("5C_HPTJg5ek", "Audio Toggle Test"))),
    });
    app.drain_messages(&ctx);
    app.loading_watch = false;
    app.status.time_pos = 45.5;
    app.status.duration = 634.57;

    // Video -> Audio-Only keeps the timeline and records the opening position.
    app.apply_actions(vec![UiAction::ToggleAudioOnly], &ctx);
    assert!(app.desktop.audio_only);
    assert!(!app.neutral_video_load);
    assert_eq!(app.status.time_pos, 45.5);
    assert_eq!(app.status.duration, 634.57);
    assert_eq!(app.stream_loaded_at, Some(45.5));
    assert_eq!(
        crate::mpv::state::reload_timeline(Some(45.5), true, 45.5, 634.57),
        (45.5, 634.57)
    );

    // Audio-Only -> Video arms neutral loading (suppressing any thumbnail flash
    // if no retained frame exists) while preserving timeline and open position.
    app.apply_actions(vec![UiAction::ToggleAudioOnly], &ctx);
    assert!(!app.desktop.audio_only);
    assert!(app.neutral_video_load);
    assert_eq!(app.status.time_pos, 45.5);
    assert_eq!(app.status.duration, 634.57);
    assert_eq!(app.stream_loaded_at, Some(45.5));

    // Stop clears neutral_video_load; opening a fresh video also clears it.
    app.apply_actions(vec![UiAction::Stop], &ctx);
    assert!(!app.neutral_video_load);

    // A genuinely fresh audio-only load still resets the timeline.
    assert_eq!(
        crate::mpv::state::reload_timeline(None, false, 45.5, 634.57),
        (0.0, 0.0)
    );
}

#[test]
fn recovered_streams_apply_while_browsing_and_audio_only_toggle_reverts_on_failure() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_av_watch("5C_HPTJg5ek", "Mini Audio Test"))),
    });
    app.drain_messages(&ctx);
    app.loading_watch = false;
    app.status.time_pos = 42.0;
    app.status.duration = 634.57;
    app.playback.phase = PlaybackPhase::Playing;
    app.playback.file_loaded = true;
    app.playback.active_entry_id = Some(1);

    // Enable Audio-Only and browse to Home (compact bar, no watch route).
    app.apply_actions(vec![UiAction::ToggleAudioOnly], &ctx);
    assert!(app.desktop.audio_only);
    app.navigate(Route::Feed(BrowseTab::Home), &ctx);
    assert!(app.current_route().watch_id().is_none());

    // WIN-FP4.5A-006: recovery responses for the active mini-player video must
    // not be dropped when the user is browsing Home.
    assert!(app.playback.begin_recovery(42.0).is_some());
    app.playback.recovery_in_flight = true;
    app.backend.send_test(BgMessage::RecoveredStreams {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        res: Ok(Box::new(
            mock_av_watch("5C_HPTJg5ek", "Recovered While Browsing").streams,
        )),
    });
    app.drain_messages(&ctx);
    assert!(!app.playback.recovery_in_flight);
    assert_eq!(app.stream_loaded_at, Some(42.0));

    // Restoring Video from the browsing bar selects MiniVideo presentation mode.
    app.apply_actions(vec![UiAction::ToggleAudioOnly], &ctx);
    assert!(!app.desktop.audio_only);
    assert_eq!(
        app.presentation_mode(false),
        crate::app::desktop::PresentationMode::MiniVideo
    );

    // If restoring Video fails (no playable stream for the requested mode),
    // revert audio_only and keep the failure message instead of claiming success.
    app.desktop.audio_only = true;
    app.quality = QualityMode::Hls;
    app.playback.phase = PlaybackPhase::Playing;
    app.apply_actions(vec![UiAction::ToggleAudioOnly], &ctx);
    assert!(app.desktop.audio_only);
    assert!(
        app.status_note
            .as_deref()
            .is_some_and(|n| n.contains("no HLS manifest"))
    );
}

#[test]
fn stats_phase_reconciles_from_paused_when_mpv_reports_unpaused_without_signals() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "5C_HPTJg5ek".into(),
        sub_seq: 0,
        res: Ok(Box::new(mock_watch("5C_HPTJg5ek", "Paused Resume Race"))),
    });
    app.drain_messages(&ctx);
    app.loading_watch = false;

    app.playback.active_entry_id = Some(1);
    app.playback.file_loaded = true;
    app.playback.user_paused = true;
    app.playback.phase = PlaybackPhase::Paused;
    app.status.paused = true;
    app.status.phase = PlaybackPhase::Paused;
    app.status.time_pos = 56.47;

    // User clicks Resume after a paused manual quality switch.
    app.apply_actions(vec![UiAction::TogglePause], &ctx);
    assert!(!app.playback.user_paused);
    assert!(!app.status.paused);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);

    // Stale async OBS_PAUSE=true arrives before OBS_PAUSE=false and drops phase to Paused.
    app.status.paused = true;
    app.handle_mpv_signals(&[]);
    assert_eq!(app.playback.phase, PlaybackPhase::Paused);
    assert_eq!(app.status.phase, PlaybackPhase::Paused);

    // OBS_PAUSE=false arrives with no discrete MpvSignal.
    app.status.paused = false;
    assert!(!super::state::should_sync_playback(
        false,
        PlaybackPhase::Paused,
        false,
        true,
    ));
    assert!(super::state::should_sync_playback(
        false,
        app.playback.phase,
        app.status.paused,
        app.playback.user_paused,
    ));
    app.handle_mpv_signals(&[]);
    assert_eq!(app.playback.phase, PlaybackPhase::Playing);
    assert_eq!(app.status.phase, PlaybackPhase::Playing);
}

fn wait_history_idle(app: &mut YtApp) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app.lib.history_loading && std::time::Instant::now() < deadline {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        !app.lib.history_loading,
        "timed out waiting for history query to finish"
    );
}

#[test]
fn fp45d7a_local_history_infinite_scroll_appends_dedups_terminates_and_reconciles() {
    use crate::storage::{StoragePaths, schema};

    let dir = TestStorageDir::new("fp45d7a-history-scroll");
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    let base_ts = 1_766_577_600_i64; // 2025-12-24 12:00:00 UTC
    let tx = db.unchecked_transaction().unwrap();
    for i in 0..120_i64 {
        tx.execute(
            "INSERT INTO watch_history(profile_id, video_id, title, channel_name, duration_secs, position_secs, last_watched_at)
             VALUES (1, ?1, ?2, ?3, 120.0, 30.0, ?4)",
            rusqlite::params![
                format!("vid{i:08}"),
                if i % 2 == 0 {
                    format!("Rust Video {i}")
                } else {
                    format!("Music Video {i}")
                },
                "Channel A",
                base_ts - i * 60,
            ],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    drop(db);

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);

    // Fresh batch 1: 50 rows, has_next = true, next_offset = 50.
    app.apply_actions(
        vec![UiAction::QueryHistory {
            query: String::new(),
            offset: 0,
        }],
        &ctx,
    );
    wait_history_idle(&mut app);
    assert_eq!(app.lib.history_items.len(), 50);
    assert!(app.lib.history_has_next);
    assert_eq!(app.lib.history_next_offset, 50);

    // Batch 2 appends instead of replacing (50 -> 100).
    app.apply_actions(
        vec![UiAction::QueryHistory {
            query: String::new(),
            offset: 50,
        }],
        &ctx,
    );
    let req2 = app.lib.history_request;
    // Duplicate in-flight append must be ignored.
    app.apply_actions(
        vec![UiAction::QueryHistory {
            query: String::new(),
            offset: 50,
        }],
        &ctx,
    );
    assert_eq!(app.lib.history_request, req2);
    wait_history_idle(&mut app);
    assert_eq!(app.lib.history_items.len(), 100);
    assert!(app.lib.history_has_next);
    assert_eq!(app.lib.history_next_offset, 100);
    let uniq: std::collections::HashSet<&str> = app
        .lib
        .history_items
        .iter()
        .map(|e| e.video_id.as_str())
        .collect();
    assert_eq!(uniq.len(), 100);

    // Delete one row inside the loaded prefix -> HistoryChanged reconciles prefix (100 -> 100 with next=true, 19 remaining).
    let deleted_id = app.lib.history_items[10].video_id.clone();
    app.apply_actions(vec![UiAction::DeleteHistoryEntry(deleted_id.clone())], &ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app
        .lib
        .history_items
        .iter()
        .any(|e| e.video_id == deleted_id)
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    wait_history_idle(&mut app);
    assert!(
        app.lib
            .history_items
            .iter()
            .all(|e| e.video_id != deleted_id)
    );
    assert_eq!(app.lib.history_items.len(), 100);
    assert!(app.lib.history_has_next);
    assert_eq!(app.lib.history_next_offset, 100);

    // Final batch appends remaining 19 rows and terminates cleanly.
    app.apply_actions(
        vec![UiAction::QueryHistory {
            query: String::new(),
            offset: 100,
        }],
        &ctx,
    );
    wait_history_idle(&mut app);
    assert_eq!(app.lib.history_items.len(), 119);
    assert!(!app.lib.history_has_next);
    assert_eq!(app.lib.history_next_offset, 119);

    // Further append after exhaustion is a no-op.
    let exhausted_req = app.lib.history_request;
    app.apply_actions(
        vec![UiAction::QueryHistory {
            query: String::new(),
            offset: 119,
        }],
        &ctx,
    );
    assert_eq!(app.lib.history_request, exhausted_req);

    // Changing query while a previous request is pending drops stale results.
    app.apply_actions(
        vec![
            UiAction::QueryHistory {
                query: "Music".into(),
                offset: 0,
            },
            UiAction::QueryHistory {
                query: "Rust".into(),
                offset: 0,
            },
        ],
        &ctx,
    );
    wait_history_idle(&mut app);
    assert_eq!(app.lib.form.history_query, "Rust");
    assert!(
        !app.lib.history_items.is_empty()
            && app
                .lib
                .history_items
                .iter()
                .all(|e| e.title.contains("Rust")),
        "stale query results must not overwrite active search"
    );

    // ClearAllHistory clears local state immediately and persists empty DB.
    app.apply_actions(vec![UiAction::ClearAllHistory], &ctx);
    assert!(app.lib.history_items.is_empty());
    assert!(!app.lib.history_has_next);
    assert_eq!(app.lib.history_next_offset, 0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app.lib.history_loading && std::time::Instant::now() < deadline {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.flush_and_shutdown_storage();
}

#[test]
fn fp45d7a_history_error_stops_retry_and_account_local_stay_isolated() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.lib.form.history_query = String::new();
    app.lib.history_items = vec![crate::storage::HistoryEntry {
        video_id: "local000001".into(),
        channel_id: String::new(),
        title: "Local Watch".into(),
        channel_name: "Local Ch".into(),
        thumb_url: String::new(),
        duration_secs: 60.0,
        position_secs: 15.0,
        progress: 0.25,
        completed: false,
        last_watched_at: 1_766_577_600,
        watch_count: 1,
    }];
    app.lib.history_has_next = true;
    app.lib.history_next_offset = 1;
    app.lib.history_loading = false;
    app.lib.history_load_failed = true;

    // Failed state blocks auto-append retry at offset > 0.
    let before_req = app.lib.history_request;
    app.apply_actions(
        vec![UiAction::QueryHistory {
            query: String::new(),
            offset: 1,
        }],
        &ctx,
    );
    assert_eq!(app.lib.history_request, before_req);

    // Account history feed cards stay completely separate from local history rows.
    app.feed_cards = vec![VideoCard {
        id: "acct0000001".into(),
        title: "Account Watch".into(),
        channel: "Account Ch".into(),
        meta: "10K views".into(),
        duration: "04:00".into(),
        ..Default::default()
    }];
    app.apply_actions(vec![UiAction::ClearAllHistory], &ctx);
    assert!(app.lib.history_items.is_empty());
    assert_eq!(app.feed_cards.len(), 1);
    assert_eq!(app.feed_cards[0].id, "acct0000001");
}

#[test]
fn fp45d7a_account_history_route_guards_single_in_flight_and_failed_token() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let route = Route::Feed(crate::backend::BrowseTab::History);
    app.navigate(route, &ctx);
    app.discovery.page.continuation = Some("tok-hist-1".into());
    app.discovery.failed_continuation = Some("tok-hist-1".into());
    app.loading_list = false;

    // Failed token must not loop on auto-pagination.
    app.load_next_browse_page(&ctx);
    assert!(app.discovery.in_flight.is_none());
    assert!(!app.loading_list);

    // Already-in-flight request blocks a second concurrent continuation.
    app.discovery.failed_continuation = None;
    app.discovery.in_flight = Some("tok-hist-1".into());
    app.load_next_browse_page(&ctx);
    assert!(!app.loading_list);
}

#[test]
fn fp45d7b_account_and_local_subscriptions_stay_isolated() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let route = Route::Feed(crate::backend::BrowseTab::Subscriptions);
    app.navigate(route, &ctx);
    app.feed_cards = vec![VideoCard {
        id: "acctsub0001".into(),
        title: "Account Sub Video".into(),
        channel: "Account Creator".into(),
        ..Default::default()
    }];
    app.lib.subscriptions = vec![crate::storage::LocalSubscription {
        channel_id: "UC0123456789012345678901".into(),
        channel_name: "Local Creator".into(),
        avatar_url: String::new(),
        handle: "@local".into(),
        group_name: "Tech".into(),
        subscribed_at: 1_766_577_600,
        last_checked_at: 0,
        latest_video_id: None,
        latest_title: None,
    }];
    app.lib.sub_feed = vec![crate::storage::SubFeedItem {
        channel_id: "UC0123456789012345678901".into(),
        channel_name: "Local Creator".into(),
        video_id: "locsub00001".into(),
        title: "Local Upload".into(),
        meta: "10K views".into(),
        duration: "08:00".into(),
        thumb_url: String::new(),
        discovered_at: 1_766_577_600,
    }];

    app.apply_actions(
        vec![
            UiAction::QuerySubscriptions {
                query: "Local".into(),
                sort: crate::storage::SubscriptionSort::Name,
            },
            UiAction::UnsubscribeChannel("UC0123456789012345678901".into()),
        ],
        &ctx,
    );
    assert_eq!(app.feed_cards.len(), 1);
    assert_eq!(app.feed_cards[0].id, "acctsub0001");
    assert_eq!(app.lib.sub_feed.len(), 1);
    assert_eq!(app.lib.sub_feed[0].video_id, "locsub00001");
}

#[test]
fn fp45d7b_account_subs_continuation_guards_in_flight_dedups_and_stops_on_error() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let route = Route::Feed(crate::backend::BrowseTab::Subscriptions);
    app.navigate(route, &ctx);

    let initial = crate::api::BrowsePage {
        videos: vec![
            VideoCard {
                id: "subvid00001".into(),
                title: "First".into(),
                channel: "Creator A".into(),
                ..Default::default()
            },
            VideoCard {
                id: "subvid00002".into(),
                title: "Second".into(),
                channel: "Creator B".into(),
                ..Default::default()
            },
        ],
        continuation: Some("tok-subs-1".into()),
        ..Default::default()
    };
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: false,
        sub_seq: 0,
        result: Ok(initial),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.feed_cards.len(), 2);
    assert!(!app.loading_list);

    // First auto-page starts in-flight; duplicate call while in-flight is ignored.
    app.load_next_browse_page(&ctx);
    assert!(app.loading_list);
    assert_eq!(app.discovery.in_flight.as_deref(), Some("tok-subs-1"));
    app.load_next_browse_page(&ctx);
    assert_eq!(app.discovery.in_flight.as_deref(), Some("tok-subs-1"));

    // Append deduplicates existing video IDs, preserves upstream order, and records consumed token.
    let next_page = crate::api::BrowsePage {
        videos: vec![
            VideoCard {
                id: "subvid00001".into(),
                title: "Duplicate First".into(),
                channel: "Creator A".into(),
                ..Default::default()
            },
            VideoCard {
                id: "subvid00003".into(),
                title: "Third".into(),
                channel: "Creator C".into(),
                ..Default::default()
            },
        ],
        continuation: Some("tok-subs-2".into()),
        ..Default::default()
    };
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: true,
        sub_seq: 0,
        result: Ok(next_page),
    });
    app.drain_messages(&ctx);
    let ids: Vec<&str> = app.feed_cards.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["subvid00001", "subvid00002", "subvid00003"]);
    assert!(!app.loading_list);
    assert!(app.discovery.in_flight.is_none());

    // Re-offering an already-consumed token must not re-fetch.
    let saved_tok = app.discovery.page.continuation.clone();
    app.discovery.page.continuation = Some("tok-subs-1".into());
    app.load_next_browse_page(&ctx);
    assert!(!app.loading_list);
    assert!(app.discovery.in_flight.is_none());
    app.discovery.page.continuation = saved_tok;

    // Failed append latches failed_continuation so automatic retries stop.
    app.load_next_browse_page(&ctx);
    assert!(app.loading_list);
    assert_eq!(app.discovery.in_flight.as_deref(), Some("tok-subs-2"));
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: true,
        sub_seq: 0,
        result: Err(AppError::Network("timeout".into())),
    });
    app.drain_messages(&ctx);
    assert!(!app.loading_list);
    assert!(app.discovery.in_flight.is_none());
    assert_eq!(
        app.discovery.failed_continuation.as_deref(),
        Some("tok-subs-2")
    );
    app.load_next_browse_page(&ctx);
    assert!(!app.loading_list);
    assert!(app.discovery.in_flight.is_none());
}

#[test]
fn fp45d7b_local_subs_add_query_and_unsubscribe_clears_selected_filter() {
    let dir = TestStorageDir::new("fp45d7b-local-subs");
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);

    let ch_alpha = "UCaaaaaaaaaaaaaaaaaaaaaa".to_string();
    let ch_beta = "UCbbbbbbbbbbbbbbbbbbbbbb".to_string();
    app.apply_actions(
        vec![
            UiAction::AddManualSubscription {
                channel_id: ch_alpha.clone(),
                channel_name: "Alpha Channel".into(),
                group_name: "Tech".into(),
            },
            UiAction::AddManualSubscription {
                channel_id: ch_beta.clone(),
                channel_name: "Beta Channel".into(),
                group_name: "Music".into(),
            },
        ],
        &ctx,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app.lib.subscriptions.len() < 2 && std::time::Instant::now() < deadline {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.lib.subscriptions.len(), 2);

    // QuerySubscriptions updates filter text and sort order.
    app.apply_actions(
        vec![UiAction::QuerySubscriptions {
            query: "Beta".into(),
            sort: crate::storage::SubscriptionSort::Name,
        }],
        &ctx,
    );
    assert_eq!(app.lib.form.sub_filter, "Beta");
    assert_eq!(
        app.lib.form.sub_sort,
        crate::storage::SubscriptionSort::Name
    );
    app.apply_actions(
        vec![UiAction::QuerySubscriptions {
            query: String::new(),
            sort: crate::storage::SubscriptionSort::Recent,
        }],
        &ctx,
    );

    // Unsubscribing the currently selected channel clears sub_channel_filter and removes it from storage.
    app.lib.form.sub_channel_filter = Some(ch_alpha.clone());
    app.apply_actions(vec![UiAction::UnsubscribeChannel(ch_alpha.clone())], &ctx);
    assert!(app.lib.form.sub_channel_filter.is_none());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app
        .lib
        .subscriptions
        .iter()
        .any(|s| s.channel_id == ch_alpha)
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        app.lib
            .subscriptions
            .iter()
            .all(|s| s.channel_id != ch_alpha)
    );
    assert!(
        app.lib
            .subscriptions
            .iter()
            .any(|s| s.channel_id == ch_beta)
    );
    app.flush_and_shutdown_storage();
}

#[test]
fn fp45d7b_refresh_subscriptions_respects_private_empty_and_in_flight_gates() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();

    // Empty subscription list blocks refresh.
    app.lib.private_mode = false;
    app.lib.sub_refreshing = false;
    app.lib.subscriptions.clear();
    app.apply_actions(vec![UiAction::RefreshSubscriptions], &ctx);
    assert!(!app.lib.sub_refreshing);

    // Private mode blocks refresh even with subscriptions present.
    app.lib
        .subscriptions
        .push(crate::storage::LocalSubscription {
            channel_id: "UC0123456789012345678901".into(),
            channel_name: "Test Channel".into(),
            avatar_url: String::new(),
            handle: String::new(),
            group_name: String::new(),
            subscribed_at: 1_766_577_600,
            last_checked_at: 0,
            latest_video_id: None,
            latest_title: None,
        });
    app.lib.private_mode = true;
    app.apply_actions(vec![UiAction::RefreshSubscriptions], &ctx);
    assert!(!app.lib.sub_refreshing);

    // Already refreshing stays in single in-flight state.
    app.lib.private_mode = false;
    app.lib.sub_refreshing = true;
    app.apply_actions(vec![UiAction::RefreshSubscriptions], &ctx);
    assert!(app.lib.sub_refreshing);
}

#[test]
fn local_subs_save_feed_persists_avatar_and_repairs_channel_name() {
    let dir = TestStorageDir::new("local-subs-avatar-repair");
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);

    let cid = "UCcccccccccccccccccccccc".to_string();
    let sub = crate::storage::LocalSubscription {
        channel_id: cid.clone(),
        channel_name: "Test Channel".into(),
        avatar_url: String::new(),
        handle: String::new(),
        group_name: String::new(),
        subscribed_at: 1_766_577_600,
        last_checked_at: 0,
        latest_video_id: None,
        latest_title: None,
    };
    app.storage
        .as_ref()
        .expect("storage")
        .send(crate::storage::StorageCmd::Subscribe {
            epoch: app.lib.profile_epoch,
            profile_id: app.lib.active_profile_id,
            sub,
        });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app.lib.subscriptions.iter().all(|s| s.channel_id != cid)
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.lib.subscriptions.iter().any(|s| s.channel_id == cid));

    // When not batch-refreshing, saving a single channel's feed must persist avatar_url,
    // repair missing ownerText into (channel_name, meta), and refresh sub_feed immediately.
    let avatar = "https://yt3.googleusercontent.com/ch.jpg";
    let card = VideoCard {
        id: "vid00000001".into(),
        title: "Ep 1".into(),
        channel: "10K views · 59 minutes ago".into(),
        meta: String::new(),
        duration: "38:29".into(),
        ..Default::default()
    };
    app.lib.sub_refreshing = false;
    app.save_sub_channel_feed(&cid, Some(avatar), &[card]);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app.lib.sub_feed.iter().all(|i| i.video_id != "vid00000001")
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    let stored_sub = app
        .lib
        .subscriptions
        .iter()
        .find(|s| s.channel_id == cid)
        .expect("stored sub");
    assert_eq!(stored_sub.avatar_url, avatar);

    let stored_item = app
        .lib
        .sub_feed
        .iter()
        .find(|i| i.video_id == "vid00000001")
        .expect("stored feed item");
    assert_eq!(stored_item.channel_name, "Test Channel");
    assert_eq!(stored_item.meta, "10K views · 59 minutes ago");

    // A follow-up feed save with no avatar URL must preserve the stored avatar in SQLite.
    let card2 = VideoCard {
        id: "vid00000002".into(),
        title: "Ep 2".into(),
        channel: "Test Channel".into(),
        meta: "5K views · 1 hour ago".into(),
        duration: "12:34".into(),
        ..Default::default()
    };
    app.save_sub_channel_feed(&cid, None, &[card2]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app.lib.sub_feed.iter().all(|i| i.video_id != "vid00000002")
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let sub_after = app
        .lib
        .subscriptions
        .iter()
        .find(|s| s.channel_id == cid)
        .expect("sub after empty avatar update");
    assert_eq!(sub_after.avatar_url, avatar);

    // Auto-refresh respects private mode and snapshot-ready guards.
    app.lib.sub_refreshing = false;
    app.lib.private_mode = true;
    app.trigger_local_subs_auto_refresh(&ctx);
    assert!(!app.lib.sub_refreshing);

    app.lib.private_mode = false;
    app.lib.snapshot_ready = false;
    app.trigger_local_subs_auto_refresh(&ctx);
    assert!(!app.lib.sub_refreshing);

    app.flush_and_shutdown_storage();
}

fn wait_collection_idle(app: &mut YtApp) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while (app.lib.collection_loading || app.lib.collection_reconciling)
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        !app.lib.collection_loading && !app.lib.collection_reconciling,
        "collection query stayed in flight"
    );
}

#[test]
fn fp45d7c_local_collection_infinite_scroll_reconciles_reorders_and_transfers() {
    use crate::storage::models::CollectionMove;
    use crate::storage::{COLLECTION_PAGE_SIZE, CollectionKind, StoragePaths, schema};
    use crate::ui::LibrarySection;

    let dir = TestStorageDir::new("fp45d7c-collections");
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let mut db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    let fav_id: i64 = db
        .query_row(
            "SELECT id FROM collections WHERE profile_id = 1 AND kind = 'favorites' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let wl_id: i64 = db
        .query_row(
            "SELECT id FROM collections WHERE profile_id = 1 AND kind = 'watch_later' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let total = COLLECTION_PAGE_SIZE + 35;
    let tx = db.transaction().unwrap();
    for i in 0..total {
        tx.execute(
            "INSERT INTO collection_items(collection_id, video_id, position, title, channel_name, duration, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, '05:00', ?6)",
            rusqlite::params![
                fav_id,
                format!("fav{i:08}"),
                i as i64,
                format!("Favorite video {i}"),
                format!("Channel {}", i % 5),
                1_766_577_600 + i as i64,
            ],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    drop(db);

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);
    assert!(
        app.lib
            .collections
            .iter()
            .any(|c| c.id == fav_id && c.kind == CollectionKind::Favorites)
    );

    // Open Favorites -> loads first page (100 rows) with has_next = true.
    app.apply_actions(vec![UiAction::OpenLibrary(LibrarySection::Favorites)], &ctx);
    wait_collection_idle(&mut app);
    assert_eq!(app.lib.active_collection_id, Some(fav_id));
    assert_eq!(app.lib.collection_items.len(), COLLECTION_PAGE_SIZE);
    assert!(app.lib.collection_has_next);
    assert_eq!(app.lib.collection_next_offset, COLLECTION_PAGE_SIZE);

    // Second batch appends instead of replacing; duplicate in-flight append is ignored.
    app.apply_actions(
        vec![UiAction::QueryCollectionItems {
            collection_id: fav_id,
            query: String::new(),
            offset: COLLECTION_PAGE_SIZE,
        }],
        &ctx,
    );
    let req2 = app.lib.collection_request;
    app.apply_actions(
        vec![UiAction::QueryCollectionItems {
            collection_id: fav_id,
            query: String::new(),
            offset: COLLECTION_PAGE_SIZE,
        }],
        &ctx,
    );
    assert_eq!(app.lib.collection_request, req2);
    wait_collection_idle(&mut app);
    assert_eq!(app.lib.collection_items.len(), total);
    assert!(!app.lib.collection_has_next);
    assert_eq!(app.lib.collection_next_offset, total);

    // Exhausted collection ignores further append requests.
    let exhausted_req = app.lib.collection_request;
    app.apply_actions(
        vec![UiAction::QueryCollectionItems {
            collection_id: fav_id,
            query: String::new(),
            offset: total,
        }],
        &ctx,
    );
    assert_eq!(app.lib.collection_request, exhausted_req);

    // Remove item reconciles loaded rows in place without losing the tail page.
    let removed_id = app.lib.collection_items[10].video_id.clone();
    app.apply_actions(
        vec![UiAction::RemoveCollectionItem {
            collection_id: fav_id,
            video_id: removed_id.clone(),
        }],
        &ctx,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app
        .lib
        .collection_items
        .iter()
        .any(|i| i.video_id == removed_id)
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    wait_collection_idle(&mut app);
    assert_eq!(app.lib.collection_items.len(), total - 1);
    assert!(
        app.lib
            .collection_items
            .iter()
            .all(|i| i.video_id != removed_id)
    );

    // Drag-and-drop reorder via CollectionMove::Onto persists and reconciles.
    let first_id = app.lib.collection_items[0].video_id.clone();
    let third_id = app.lib.collection_items[2].video_id.clone();
    app.apply_actions(
        vec![UiAction::MoveCollectionItem {
            collection_id: fav_id,
            video_id: first_id.clone(),
            destination: CollectionMove::Onto(third_id),
        }],
        &ctx,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app
        .lib
        .collection_items
        .first()
        .map(|i| i.video_id.as_str())
        == Some(first_id.as_str())
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    wait_collection_idle(&mut app);
    assert_eq!(app.lib.collection_items[2].video_id, first_id);

    // Copy then move transfer to Local Watch Later updates both collections cleanly.
    let copy_id = app.lib.collection_items[0].video_id.clone();
    let move_id = app.lib.collection_items[1].video_id.clone();
    app.apply_actions(
        vec![
            UiAction::TransferCollectionItem {
                from_collection_id: fav_id,
                to_collection_id: wl_id,
                video_id: copy_id.clone(),
                move_item: false,
            },
            UiAction::TransferCollectionItem {
                from_collection_id: fav_id,
                to_collection_id: wl_id,
                video_id: move_id.clone(),
                move_item: true,
            },
        ],
        &ctx,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app
        .lib
        .collection_items
        .iter()
        .any(|i| i.video_id == move_id)
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    wait_collection_idle(&mut app);
    assert!(
        app.lib
            .collection_items
            .iter()
            .any(|i| i.video_id == copy_id)
    );
    assert!(
        app.lib
            .collection_items
            .iter()
            .all(|i| i.video_id != move_id)
    );

    // Local Watch Later shows both transferred items separately.
    app.apply_actions(
        vec![UiAction::OpenLibrary(LibrarySection::WatchLater)],
        &ctx,
    );
    wait_collection_idle(&mut app);
    assert_eq!(app.lib.active_collection_id, Some(wl_id));
    assert!(
        app.lib
            .collection_items
            .iter()
            .any(|i| i.video_id == copy_id)
    );
    assert!(
        app.lib
            .collection_items
            .iter()
            .any(|i| i.video_id == move_id)
    );

    // Search resets to offset 0 and filters rows accurately.
    app.apply_actions(vec![UiAction::OpenLibrary(LibrarySection::Favorites)], &ctx);
    wait_collection_idle(&mut app);
    app.apply_actions(
        vec![UiAction::QueryCollectionItems {
            collection_id: fav_id,
            query: "Favorite video 120".into(),
            offset: 0,
        }],
        &ctx,
    );
    wait_collection_idle(&mut app);
    assert_eq!(app.lib.collection_items.len(), 1);
    assert_eq!(app.lib.collection_items[0].video_id, "fav00000120");

    app.flush_and_shutdown_storage();
}

#[test]
fn fp45d7c_play_and_queue_collection_use_complete_collection_when_filtered() {
    use crate::storage::{StoragePaths, schema};
    use crate::ui::LibrarySection;

    let dir = TestStorageDir::new("fp45d7c-play-queue");
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    let fav_id: i64 = db
        .query_row(
            "SELECT id FROM collections WHERE profile_id = 1 AND kind = 'favorites' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    for (idx, (id, title)) in [
        ("favvid00001", "Alpha"),
        ("favvid00002", "Beta"),
        ("favvid00003", "Gamma"),
    ]
    .iter()
    .enumerate()
    {
        db.execute(
            "INSERT INTO collection_items(collection_id, video_id, position, title, channel_name, duration, added_at)
             VALUES (?1, ?2, ?3, ?4, 'Chan', '03:00', ?5)",
            rusqlite::params![fav_id, id, idx as i64, title, 1_766_577_600 + idx as i64],
        )
        .unwrap();
    }
    drop(db);

    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);
    app.apply_actions(vec![UiAction::OpenLibrary(LibrarySection::Favorites)], &ctx);
    wait_collection_idle(&mut app);

    // Filter down to a single visible row.
    app.apply_actions(
        vec![UiAction::QueryCollectionItems {
            collection_id: fav_id,
            query: "Gamma".into(),
            offset: 0,
        }],
        &ctx,
    );
    wait_collection_idle(&mut app);
    assert_eq!(app.lib.collection_items.len(), 1);

    // QueueCollection still queues all 3 items.
    app.apply_actions(vec![UiAction::QueueCollection(fav_id)], &ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app.lib.queue.len() < 3 && std::time::Instant::now() < deadline {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.lib.queue.len(), 3);

    // PlayCollection with start_video_id preserves existing semantics: queues from clicked video onward.
    app.apply_actions(
        vec![UiAction::PlayCollection {
            collection_id: fav_id,
            start_video_id: Some("favvid00002".into()),
        }],
        &ctx,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while *app.current_route() != Route::Watch("favvid00002".into())
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.lib.queue.len(), 2);
    assert_eq!(app.lib.queue[0].video_id, "favvid00002");
    assert_eq!(app.lib.queue[1].video_id, "favvid00003");
    assert_eq!(app.lib.queue_idx, Some(0));
    assert_eq!(*app.current_route(), Route::Watch("favvid00002".into()));

    // PlayCollection with None starts at index 0.
    app.apply_actions(
        vec![UiAction::PlayCollection {
            collection_id: fav_id,
            start_video_id: None,
        }],
        &ctx,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while *app.current_route() != Route::Watch("favvid00001".into())
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.lib.queue.len(), 3);
    assert_eq!(app.lib.queue_idx, Some(0));
    assert_eq!(*app.current_route(), Route::Watch("favvid00001".into()));

    app.flush_and_shutdown_storage();
}

#[test]
fn fp45d7c_collection_error_stops_retry_and_account_wl_stays_isolated() {
    use crate::ui::LibrarySection;
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Library(LibrarySection::WatchLater), &ctx);
    app.lib.active_collection_id = Some(42);
    app.lib.collection_items = vec![crate::storage::CollectionItem {
        id: 1,
        collection_id: 42,
        video_id: "localwl0001".into(),
        position: 0,
        title: "Local WL Video".into(),
        channel_name: "Local Ch".into(),
        duration: "04:00".into(),
        thumb_url: String::new(),
        added_at: 1_766_577_600,
    }];
    app.lib.collection_has_next = true;
    app.lib.collection_next_offset = 1;
    app.lib.collection_loading = false;
    app.lib.collection_load_failed = true;

    // Failed state blocks automatic append retries at offset > 0.
    let before_req = app.lib.collection_request;
    app.apply_actions(
        vec![UiAction::QueryCollectionItems {
            collection_id: 42,
            query: String::new(),
            offset: 1,
        }],
        &ctx,
    );
    assert_eq!(app.lib.collection_request, before_req);

    // Account Watch Later guards single in-flight, dedup, consumed tokens, and failed latch.
    app.navigate(Route::Feed(crate::backend::BrowseTab::WatchLater), &ctx);
    let initial = crate::api::BrowsePage {
        videos: vec![VideoCard {
            id: "acctwl00001".into(),
            title: "Account WL Video".into(),
            channel: "Account Ch".into(),
            ..Default::default()
        }],
        continuation: Some("tok-wl-1".into()),
        ..Default::default()
    };
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: false,
        sub_seq: 0,
        result: Ok(initial),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.feed_cards.len(), 1);
    assert_eq!(app.lib.collection_items.len(), 1);
    assert_eq!(app.lib.collection_items[0].video_id, "localwl0001");

    app.load_next_browse_page(&ctx);
    assert!(app.loading_list);
    assert_eq!(app.discovery.in_flight.as_deref(), Some("tok-wl-1"));
    app.load_next_browse_page(&ctx);
    assert_eq!(app.discovery.in_flight.as_deref(), Some("tok-wl-1"));

    let next_page = crate::api::BrowsePage {
        videos: vec![
            VideoCard {
                id: "acctwl00001".into(),
                title: "Duplicate".into(),
                channel: "Account Ch".into(),
                ..Default::default()
            },
            VideoCard {
                id: "acctwl00002".into(),
                title: "Second".into(),
                channel: "Account Ch".into(),
                ..Default::default()
            },
        ],
        continuation: Some("tok-wl-2".into()),
        ..Default::default()
    };
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: true,
        sub_seq: 0,
        result: Ok(next_page),
    });
    app.drain_messages(&ctx);
    let ids: Vec<&str> = app.feed_cards.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["acctwl00001", "acctwl00002"]);

    // Failure on continuation latches failed_continuation and halts auto retry.
    app.load_next_browse_page(&ctx);
    assert!(app.loading_list);
    app.backend.send_test(BgMessage::Discovery {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        append: true,
        sub_seq: 0,
        result: Err(AppError::Network("timeout".into())),
    });
    app.drain_messages(&ctx);
    assert!(!app.loading_list);
    assert_eq!(
        app.discovery.failed_continuation.as_deref(),
        Some("tok-wl-2")
    );
    app.load_next_browse_page(&ctx);
    assert!(!app.loading_list);
    assert!(app.discovery.in_flight.is_none());
}

#[cfg(test)]
mod win_fp4_live_tests {
    use eframe::egui::{self, Pos2, RawInput, Rect, Vec2};

    use crate::api::{DynamicRange, MediaFormat, PlayerStreams, VISIONOS_UA, VideoCard, WatchLoad};
    use crate::backend::BgMessage;
    use crate::mpv::state::{BufferedRange, PlaybackPhase};
    use crate::mpv::{MpvSignal, PendingRestore};
    use crate::ui::UiAction;

    use super::super::state::{
        Route, YtApp, chunk_bypassed, live_window_seek, seek_kind_allowed, seek_target_allowed,
    };
    use super::mock_watch;

    const VID: &str = "LIVE00000001";
    const HLS: &str = "https://example.invalid/live/master.m3u8";

    fn mock_live_streams(video_id: &str, is_active_live: bool) -> PlayerStreams {
        PlayerStreams {
            video_id: video_id.to_owned(),
            title: "Live Broadcast".into(),
            author: "Channel".into(),
            is_live: true,
            is_active_live,
            is_upcoming: false,
            is_live_dvr_enabled: false,
            videos: vec![MediaFormat {
                itag: 299,
                is_video: true,
                codec: "avc1".into(),
                width: 1920,
                height: 1080,
                quality_tier: 1080,
                fps: 60,
                bitrate: 4_500_000,
                content_length: Some(30_000_000),
                dynamic_range: DynamicRange::Sdr,
                bit_depth: 8,
                audio_lang: None,
                audio_label: None,
                is_default_audio: false,
                url: "https://example.invalid/299".into(),
            }],
            audios: Vec::new(),
            hls_manifest_url: Some(HLS.into()),
            captions: Vec::new(),
            translation_languages: Vec::new(),
            playback_ua: VISIONOS_UA.to_owned(),
        }
    }

    /// Headless live-broadcast playback: watch loaded (active live with an HLS manifest and
    /// a decoy progressive snapshot), live classification recorded through the real
    /// `load_stream_quality` path, stream loaded, phase Playing.
    fn live_app_playing(related: bool) -> (YtApp, egui::Context, RawInput) {
        let ctx = egui::Context::default();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1240.0, 1200.0))),
            ..Default::default()
        };
        let mut app = YtApp::new_headless();
        app.navigate(Route::Watch(VID.into()), &ctx);
        let mut load = WatchLoad {
            streams: mock_live_streams(VID, true),
            details: mock_watch(VID, "Live Broadcast").details,
        };
        if related {
            load.details.related.push(VideoCard {
                id: "NEXTVIDEO01".into(),
                title: "Next Up".into(),
                channel: "Channel".into(),
                ..Default::default()
            });
            app.apply_actions(vec![UiAction::ToggleAutoplay], &ctx);
        }
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: VID.into(),
            sub_seq: 0,
            res: Ok(Box::new(load)),
        });
        app.drain_messages(&ctx);
        assert!(
            app.playback.live_stream,
            "load classified the stream as active live"
        );

        app.playback.begin_load(
            HLS.into(),
            3,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        app.handle_mpv_signals(&[
            MpvSignal::StartFile {
                playlist_entry_id: 3,
                path: HLS.into(),
            },
            MpvSignal::FileLoaded { path: HLS.into() },
            MpvSignal::PlaybackRestart,
        ]);
        assert_eq!(app.playback.phase, PlaybackPhase::Playing);
        (app, ctx, raw)
    }

    fn fire_live_eof(app: &mut YtApp) {
        app.status.eof_reached = true;
        app.handle_mpv_signals(&[MpvSignal::EofReached(true)]);
        app.status.eof_reached = false;
    }

    fn recover_with(app: &mut YtApp, ctx: &egui::Context, streams: PlayerStreams) {
        // Mimic the runner consuming the due recovery and dispatching the fresh resolve.
        app.playback.recovery_due = None;
        app.playback.recovery_in_flight = true;
        app.backend.send_test(BgMessage::RecoveredStreams {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: VID.into(),
            res: Ok(Box::new(streams)),
        });
        app.drain_messages(ctx);
    }

    #[test]
    fn live_eof_schedules_recovery_not_autoplay_or_ended() {
        // WIN-FP4-LIVE-001 Windows symptom (autoplay on): EOF at the live edge of an
        // active broadcast was classified as EndedEof, so autoplay advanced to the next
        // video and kept switching. The same stream must be recovered instead.
        let (mut app, _ctx, _raw) = live_app_playing(true);
        fire_live_eof(&mut app);

        assert_eq!(app.playback.phase, PlaybackPhase::Recovering);
        assert!(
            app.playback.recovery_due.is_some(),
            "bounded live recovery scheduled"
        );
        assert!(
            app.playback.recovery_pos.is_none(),
            "no stale position is recorded for a live recovery"
        );
        assert_eq!(
            app.pending_autoplay, None,
            "temporary live EOF never autoplays"
        );
        assert!(app.error.is_none());
        assert_ne!(app.playback.phase, PlaybackPhase::Ended);

        // A duplicate EOF signal for the same interruption (EndFile after EofReached for
        // one latch) must not burn a second recovery attempt.
        let attempts = app.playback.recovery_attempts;
        app.status.eof_reached = true;
        app.handle_mpv_signals(&[MpvSignal::EofReached(true)]);
        app.status.eof_reached = false;
        assert_eq!(app.playback.recovery_attempts, attempts);
        assert_eq!(app.playback.phase, PlaybackPhase::Recovering);
    }

    #[test]
    fn live_recovery_resolves_fresh_streams_and_stays_live() {
        // WIN-FP4-LIVE-001 Windows symptom (autoplay off): EOF latched Ended and Play
        // could not resume. The recovery resolves fresh stream information and reloads the
        // same broadcast (still active) instead of ending.
        let (mut app, ctx, _raw) = live_app_playing(false);
        fire_live_eof(&mut app);

        let mut fresh = mock_live_streams(VID, true);
        fresh.hls_manifest_url = Some("https://example.invalid/live/fresh.m3u8".into());
        recover_with(&mut app, &ctx, fresh);

        assert_eq!(app.playback.phase, PlaybackPhase::Recovering);
        assert!(
            app.watch
                .as_ref()
                .and_then(|w| w.streams.hls_manifest_url.as_deref())
                == Some("https://example.invalid/live/fresh.m3u8"),
            "fresh live stream information replaced the expired resolve"
        );
        assert!(app.playback.live_stream);
        assert!(app.error.is_none());
        assert_eq!(app.pending_autoplay, None);
    }

    #[test]
    fn live_broadcast_ended_confirms_completion_and_autoplays() {
        // WIN-FP4-LIVE-001: distinguishing confirmed completion from temporary EOF — when
        // the fresh resolution reports the broadcast has ended, the earlier EOF is a
        // confirmed completion and the normal VOD completion flow (autoplay included) runs.
        let (mut app, ctx, _raw) = live_app_playing(true);
        fire_live_eof(&mut app);
        assert_eq!(
            app.pending_autoplay, None,
            "not before the fresh resolve says so"
        );

        // Archive resolve: isLiveContent fallback keeps is_live, but the broadcast is over.
        recover_with(&mut app, &ctx, mock_live_streams(VID, false));

        assert_eq!(app.playback.phase, PlaybackPhase::Ended);
        assert_eq!(
            app.pending_autoplay.as_deref(),
            Some("NEXTVIDEO01"),
            "confirmed completion runs the normal autoplay flow"
        );
    }

    #[test]
    fn d4b1_archived_live_vod_eof_completes_and_autoplays_like_finite_media() {
        // D4B.1 (A8): the archive VOD of a finished broadcast (is_live stays true
        // through the isLiveContent fallback, is_active_live false) is finite
        // media — EOF at the true end of the object is a normal completion with the
        // ordinary autoplay flow, never a live interruption/recovery.
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Watch(VID.into()), &ctx);
        let mut load = WatchLoad {
            streams: mock_live_streams(VID, false),
            details: mock_watch(VID, "Was Live").details,
        };
        load.details.related.push(VideoCard {
            id: "NEXTVIDEO01".into(),
            title: "Next Up".into(),
            channel: "Channel".into(),
            ..Default::default()
        });
        app.apply_actions(vec![UiAction::ToggleAutoplay], &ctx);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: VID.into(),
            sub_seq: 0,
            res: Ok(Box::new(load)),
        });
        app.drain_messages(&ctx);
        assert!(
            !app.playback.live_stream,
            "an archived broadcast is classified as finite media"
        );

        // The archived VOD plays its finite progressive format.
        app.playback.begin_load(
            "https://example.invalid/299".into(),
            3,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        app.handle_mpv_signals(&[
            MpvSignal::StartFile {
                playlist_entry_id: 3,
                path: "https://example.invalid/299".into(),
            },
            MpvSignal::FileLoaded {
                path: "https://example.invalid/299".into(),
            },
            MpvSignal::PlaybackRestart,
        ]);
        assert_eq!(app.playback.phase, PlaybackPhase::Playing);

        // EOF at the true end of the finite object: normal completion + autoplay.
        app.status.duration = 300.0;
        app.status.time_pos = 299.0;
        app.status.eof_reached = true;
        app.handle_mpv_signals(&[MpvSignal::EofReached(true)]);
        app.status.eof_reached = false;

        assert_eq!(app.playback.phase, PlaybackPhase::Ended);
        assert_eq!(
            app.pending_autoplay.as_deref(),
            Some("NEXTVIDEO01"),
            "archived broadcast completion runs the normal autoplay flow"
        );
        assert!(
            app.playback.recovery_due.is_none(),
            "no live recovery is scheduled for finite media"
        );
        assert!(app.error.is_none());
    }

    #[test]
    fn live_recovery_exhaustion_shows_honest_error_and_allows_retry_route() {
        // WIN-FP4-LIVE-001: bounded retries. A broadcast that keeps hitting EOF without
        // recovering exhausts the quick-retry budget and surfaces an honest error (with
        // the watch-page Retry action available) instead of silently switching videos.
        let (mut app, ctx, _raw) = live_app_playing(false);
        for _ in 0..3 {
            fire_live_eof(&mut app);
            assert_ne!(app.playback.phase, PlaybackPhase::Error);
            recover_with(&mut app, &ctx, mock_live_streams(VID, true));
        }
        // 4th interruption inside the quick window exceeds MAX_RECOVERIES (3).
        fire_live_eof(&mut app);
        assert_eq!(app.playback.phase, PlaybackPhase::Error);
        let msg = app
            .error
            .as_ref()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(
            msg.contains("live stream recovery exhausted"),
            "honest exhaustion error, got: {msg}"
        );
        assert_eq!(app.pending_autoplay, None);
        // The retry path remains available for the errored route.
        assert!(app.current_route().watch_id().is_some());
    }

    #[test]
    fn live_window_seek_policy_keeps_only_in_window_positions() {
        // WIN-FP4-LIVE-001: a live reload must never restore a stale position outside the
        // available live window.
        let ranges = [BufferedRange {
            start: 120.0,
            end: 180.0,
        }];
        assert_eq!(
            live_window_seek(Some(150.0), &ranges, true),
            None,
            "recovery always reopens at the live edge"
        );
        assert_eq!(
            live_window_seek(Some(150.0), &ranges, false),
            Some(150.0),
            "a quality switch keeps a position inside the buffered window"
        );
        assert_eq!(
            live_window_seek(Some(90.0), &ranges, false),
            None,
            "a stale position behind the window is dropped"
        );
        assert_eq!(
            live_window_seek(Some(200.0), &ranges, false),
            None,
            "a position beyond the live edge is dropped"
        );
        assert_eq!(
            live_window_seek(Some(90.0), &[], false),
            None,
            "no known window -> live edge"
        );
        assert_eq!(live_window_seek(None, &ranges, false), None);
    }

    #[test]
    fn d4b1_seek_and_transport_gates_follow_broadcast_kind() {
        // D4B.1 failure paths: archived broadcasts (legacy `is_live` true via
        // the isLiveContent fallback, `is_active_live` false) must take the
        // finite transport and seek paths; only active/upcoming bypass chunking.
        let finite = {
            let mut s = mock_live_streams(VID, false);
            s.is_live = false;
            s
        };
        let archived = mock_live_streams(VID, false);
        let active_dvr = {
            let mut s = mock_live_streams(VID, true);
            s.is_live_dvr_enabled = true;
            s
        };
        let active_plain = mock_live_streams(VID, true);
        let upcoming = {
            let mut s = mock_live_streams(VID, false);
            s.is_upcoming = true;
            s
        };
        let ambiguous = {
            let mut s = mock_live_streams(VID, false);
            s.videos.clear();
            s.audios.clear();
            s
        };

        assert!(!chunk_bypassed(&finite));
        assert!(!chunk_bypassed(&archived), "archived uses ytchunk://");
        assert!(chunk_bypassed(&active_dvr));
        assert!(chunk_bypassed(&active_plain));
        assert!(chunk_bypassed(&upcoming));

        let ranges = [BufferedRange {
            start: 3000.0,
            end: 3600.0,
        }];
        // Finite/archived: any non-negative target while mpv seekable.
        for s in [&finite, &archived] {
            assert!(seek_kind_allowed(s));
            assert!(seek_target_allowed(s, true, &ranges, 400.0));
            assert!(seek_target_allowed(s, true, &[], 1336.0));
            assert!(!seek_target_allowed(s, false, &ranges, 400.0));
            assert!(!seek_target_allowed(s, true, &ranges, -1.0));
        }
        // Active DVR: only targets inside mpv's reported seekable ranges.
        assert!(seek_kind_allowed(&active_dvr));
        assert!(seek_target_allowed(&active_dvr, true, &ranges, 3000.0));
        assert!(seek_target_allowed(&active_dvr, true, &ranges, 3300.0));
        assert!(!seek_target_allowed(&active_dvr, true, &ranges, 100.0));
        assert!(!seek_target_allowed(&active_dvr, true, &ranges, 3617.5));
        assert!(!seek_target_allowed(&active_dvr, true, &[], 3300.0));
        assert!(!seek_target_allowed(&active_dvr, false, &ranges, 3300.0));
        // Active without DVR, upcoming, ambiguous: never seek.
        for s in [&active_plain, &upcoming, &ambiguous] {
            assert!(!seek_kind_allowed(s));
            assert!(!seek_target_allowed(s, true, &ranges, 3300.0));
            assert!(!seek_target_allowed(s, true, &ranges, 400.0));
        }
    }

    fn seek_test_app(streams: PlayerStreams) -> (YtApp, egui::Context) {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Watch(VID.into()), &ctx);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: VID.into(),
            sub_seq: 0,
            res: Ok(Box::new(WatchLoad {
                streams,
                details: mock_watch(VID, "Seek Test").details,
            })),
        });
        app.drain_messages(&ctx);
        (app, ctx)
    }

    #[test]
    fn d4b1_archived_broadcast_seek_actions_reach_the_player() {
        // Reported Windows failure: seeks on the archived broadcast were
        // silently ignored (position stuck at 24.90s/34.90s/44.93s).
        let (mut app, ctx) = seek_test_app(mock_live_streams(VID, false));
        assert!(
            app.watch
                .as_ref()
                .is_some_and(|w| w.streams.is_live && !w.streams.is_active_live),
            "archived shape: legacy is_live true, active false"
        );
        app.status.seekable = true;
        app.status.duration = 1344.0;
        app.status.time_pos = 24.9;
        app.status.buffered_ranges = vec![BufferedRange {
            start: 0.0,
            end: 1344.0,
        }];

        app.apply_actions(vec![UiAction::Seek(400.0)], &ctx);
        assert_eq!(
            app.playback.pending_seek.map(|p| p.target),
            Some(400.0),
            "forward seek on an archived broadcast must be issued"
        );

        app.status.time_pos = 400.0;
        app.apply_actions(vec![UiAction::SeekRelative(-10.0)], &ctx);
        assert_eq!(
            app.playback.pending_seek.map(|p| p.target),
            Some(390.0),
            "backward relative seek on an archived broadcast must be issued"
        );
    }

    #[test]
    fn d4b1_dvr_seek_actions_are_range_gated_and_non_dvr_stays_blocked() {
        // Reported Windows failure: DVR backward seek 3617.50s -> 3000s was
        // ignored because every live seek was blocked. With DVR confirmed and
        // the target inside mpv's seekable ranges the seek is issued; outside
        // the ranges (or without DVR) it stays blocked.
        let mut dvr_streams = mock_live_streams(VID, true);
        dvr_streams.is_live_dvr_enabled = true;
        let (mut app, ctx) = seek_test_app(dvr_streams);
        app.status.seekable = true;
        app.status.duration = 3617.5;
        app.status.time_pos = 3500.0;
        app.status.buffered_ranges = vec![BufferedRange {
            start: 3000.0,
            end: 3600.0,
        }];

        app.apply_actions(vec![UiAction::Seek(3000.0)], &ctx);
        assert_eq!(
            app.playback.pending_seek.map(|p| p.target),
            Some(3000.0),
            "in-range DVR backward seek must be issued"
        );

        app.playback.pending_seek = None;
        app.apply_actions(vec![UiAction::Seek(100.0)], &ctx);
        assert_eq!(
            app.playback.pending_seek.map(|p| p.target),
            None,
            "a DVR target outside the reported seekable ranges stays blocked"
        );

        app.apply_actions(vec![UiAction::SeekRelative(-10.0)], &ctx);
        assert_eq!(
            app.playback.pending_seek.map(|p| p.target),
            Some(3490.0),
            "in-range DVR relative seek must be issued"
        );

        // Same ranges, no DVR flag: seeking remains blocked entirely.
        let (mut app, ctx) = seek_test_app(mock_live_streams(VID, true));
        app.status.seekable = true;
        app.status.duration = 3617.5;
        app.status.time_pos = 3500.0;
        app.status.buffered_ranges = vec![BufferedRange {
            start: 3000.0,
            end: 3600.0,
        }];
        app.apply_actions(vec![UiAction::Seek(3300.0)], &ctx);
        assert_eq!(
            app.playback.pending_seek.map(|p| p.target),
            None,
            "non-DVR active live seeking stays blocked"
        );
    }
}

/// D4B.3: the five deferred backend consumers of legacy livestream
/// metadata — SponsorBlock eligibility, ABR participation, the SMTC/taskbar
/// media-control snapshot, resume-position persistence and `?t=` timestamp
/// links — must treat a confirmed archived broadcast exactly like an
/// ordinary finite video, while active, upcoming and ambiguous broadcasts
/// keep their restricted behavior.
#[cfg(test)]
mod d4b3_archived_consumers_tests {
    use eframe::egui;

    use crate::api::{DynamicRange, MediaFormat, WatchLoad};
    use crate::backend::BgMessage;
    use crate::mpv::state::{BufferedRange, PlaybackPhase};
    use crate::mpv::{MpvSignal, PendingRestore};
    use crate::streams::quality::QualityMode;

    use super::super::state::{Route, YtApp, is_finite_media, sponsor_block_fetch_eligible};
    use super::{TestStorageDir, mock_watch, wait_snapshot_ready};

    const VID: &str = "5C_HPTJg5ek";

    fn media_format(itag: u64, tier: u64, bitrate: u64) -> MediaFormat {
        let (w, h) = match tier {
            2160 => (3840, 2160),
            1080 => (1920, 1080),
            _ => (1280, 720),
        };
        MediaFormat {
            itag,
            is_video: true,
            codec: "av01".into(),
            width: w,
            height: h,
            quality_tier: tier,
            fps: 60,
            bitrate,
            content_length: Some(50_000_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
            url: "https://example.invalid/v".into(),
        }
    }

    /// The reported `M7lc1UVf-VE` archived shape: historical `isLiveContent`
    /// keeps the legacy `is_live` `true` forever, `is_active_live` false,
    /// `is_upcoming` false, finite adaptive formats present.
    fn archived_load() -> WatchLoad {
        let mut load = mock_watch(VID, "Archived Broadcast");
        load.streams.is_live = true;
        load.streams.videos = vec![
            media_format(401, 2160, 18_000_000),
            media_format(399, 1080, 4_500_000),
        ];
        load
    }

    /// An ordinary finite video with the same format ladder (equivalence
    /// control for the archived assertions).
    fn finite_load() -> WatchLoad {
        let mut load = mock_watch(VID, "Finite Video");
        load.streams.videos = vec![
            media_format(401, 2160, 18_000_000),
            media_format(399, 1080, 4_500_000),
        ];
        load
    }

    fn active_live_load() -> WatchLoad {
        let mut load = mock_watch(VID, "Active Broadcast");
        load.streams.is_live = true;
        load.streams.is_active_live = true;
        load.streams.hls_manifest_url = Some("https://example.invalid/live/master.m3u8".into());
        load.streams.videos = vec![
            media_format(401, 2160, 18_000_000),
            media_format(399, 1080, 4_500_000),
        ];
        // A live-now watch page agrees with the active broadcast.
        load.details.is_live = true;
        load
    }

    fn upcoming_load() -> WatchLoad {
        let mut load = mock_watch(VID, "Scheduled Broadcast");
        load.streams.is_live = true;
        load.streams.is_upcoming = true;
        load.details.is_upcoming = true;
        load
    }

    fn ambiguous_load() -> WatchLoad {
        let mut load = mock_watch(VID, "Ambiguous Broadcast");
        load.streams.is_live = true;
        load
    }

    fn watch_app(load: WatchLoad) -> (YtApp, egui::Context) {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Watch(VID.into()), &ctx);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: VID.into(),
            sub_seq: 0,
            res: Ok(Box::new(load)),
        });
        app.drain_messages(&ctx);
        (app, ctx)
    }

    #[test]
    fn replacement_opens_at_latest_seek_even_in_same_frame() {
        use crate::ui::UiAction;
        for load in [finite_load(), archived_load()] {
            let (mut app, ctx) = watch_app(load);
            app.status.time_pos = 10.43;
            app.status.duration = 634.57;
            let quality = QualityMode::Manual {
                height: 1080,
                fps: Some(60),
            };
            app.apply_actions(
                vec![
                    UiAction::Seek(120.0),
                    UiAction::Seek(180.0),
                    UiAction::SelectQuality(quality),
                ],
                &ctx,
            );
            assert_eq!(app.stream_loaded_at, Some(180.0));
            app.load_stream_quality(quality, Some(10.43), false, true);
            assert_eq!(app.stream_loaded_at, Some(180.0));
            app.load_stream_quality(quality, Some(55.0), false, false);
            assert_eq!(app.stream_loaded_at, Some(55.0));
        }
    }

    #[test]
    fn d4b3_finite_media_predicate_covers_all_five_broadcast_kinds() {
        // T11 (core): only confirmed finite media passes the new predicate.
        let finite = mock_watch(VID, "Finite").streams;
        let archived = archived_load().streams;
        let active = active_live_load().streams;
        let upcoming = upcoming_load().streams;
        let ambiguous = ambiguous_load().streams;

        assert!(is_finite_media(&finite));
        assert!(
            is_finite_media(&archived),
            "archived broadcasts (legacy is_live true, active false, formats present) are finite media"
        );
        assert!(!is_finite_media(&active));
        assert!(!is_finite_media(&upcoming));
        assert!(!is_finite_media(&ambiguous));
    }

    #[test]
    fn d4b3_sponsorblock_eligibility_admits_archived_and_keeps_live_restricted() {
        // T1: archived is admitted exactly like an ordinary finite video.
        for streams in [archived_load().streams, finite_load().streams] {
            assert!(sponsor_block_fetch_eligible(
                true, true, false, false, &streams
            ));
        }
        // The other historical gates are unchanged.
        assert!(!sponsor_block_fetch_eligible(
            false,
            true,
            false,
            false,
            &archived_load().streams
        ));
        assert!(!sponsor_block_fetch_eligible(
            true,
            false,
            false,
            false,
            &archived_load().streams
        ));
        assert!(!sponsor_block_fetch_eligible(
            true,
            true,
            true,
            false,
            &archived_load().streams
        ));
        assert!(!sponsor_block_fetch_eligible(
            true,
            true,
            false,
            true,
            &archived_load().streams
        ));
        // T2/T11: active, upcoming and ambiguous broadcasts stay restricted.
        for streams in [
            active_live_load().streams,
            upcoming_load().streams,
            ambiguous_load().streams,
        ] {
            assert!(
                !sponsor_block_fetch_eligible(true, true, false, false, &streams),
                "non-finite broadcasts must not trigger SponsorBlock retrieval"
            );
        }
    }

    #[test]
    fn d4b3_abr_participates_for_archived_and_stays_off_for_live_and_manual() {
        // T3: sustained starvation downgrades an archived broadcast exactly
        // like the equivalent ordinary finite video (the legacy `is_live`
        // used to suppress adaptation for the whole finite lifetime of the
        // archived VOD).
        let t0 = std::time::Instant::now();
        for build_load in [archived_load, finite_load] {
            let (mut app, _ctx) = watch_app(build_load());
            app.current_quality_tier = 2160;
            app.video_bitrate = 18_000_000;
            app.audio_bitrate = 128_000;
            app.status.cache_secs = 2.0;
            app.status.paused = false;
            app.playback.user_paused = false;
            app.playback.phase = PlaybackPhase::Playing;
            app.net_telemetry.est_bps = 7_000_000.0;
            app.net_telemetry.downloaded_bytes = 2_000_000;
            app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
            app.evaluate_abr(t0);
            assert_eq!(app.abr_max_height, None, "starvation window arms first");
            app.last_abr_eval = t0 - std::time::Duration::from_secs(2);
            app.evaluate_abr(t0 + std::time::Duration::from_millis(2100));
            assert_eq!(
                app.abr_max_height,
                Some(1080),
                "archived broadcasts participate in automatic quality adaptation"
            );
            assert!(app.abr_note.as_deref().is_some_and(|n| n.contains("2160p")));
        }

        // T4: manual quality selection stays a hard lock (no auto switch).
        let (mut app, _ctx) = watch_app(archived_load());
        app.quality = QualityMode::Manual {
            height: 2160,
            fps: None,
        };
        app.current_quality_tier = 2160;
        app.video_bitrate = 18_000_000;
        app.audio_bitrate = 128_000;
        app.status.cache_secs = 2.0;
        app.status.paused = false;
        app.playback.user_paused = false;
        app.playback.phase = PlaybackPhase::Playing;
        app.net_telemetry.est_bps = 1_000_000.0;
        app.net_telemetry.downloaded_bytes = 300_000;
        app.last_abr_eval = t0 - std::time::Duration::from_secs(10);
        app.evaluate_abr(t0);
        app.last_abr_eval = t0 - std::time::Duration::from_secs(10);
        app.evaluate_abr(t0 + std::time::Duration::from_millis(2100));
        assert_eq!(
            app.abr_max_height, None,
            "manual quality selection is never overridden by ABR"
        );

        // T4/T11: active live stays ineligible even under sustained starvation.
        let (mut app, _ctx) = watch_app(active_live_load());
        app.current_quality_tier = 2160;
        app.video_bitrate = 18_000_000;
        app.audio_bitrate = 128_000;
        app.status.cache_secs = 2.0;
        app.status.paused = false;
        app.playback.user_paused = false;
        app.playback.phase = PlaybackPhase::Playing;
        app.net_telemetry.est_bps = 1_000_000.0;
        app.net_telemetry.downloaded_bytes = 300_000;
        app.last_abr_eval = t0 - std::time::Duration::from_secs(10);
        app.evaluate_abr(t0);
        app.last_abr_eval = t0 - std::time::Duration::from_secs(10);
        app.evaluate_abr(t0 + std::time::Duration::from_millis(2100));
        assert_eq!(
            app.abr_max_height, None,
            "active livestreams never adapt quality automatically"
        );
    }

    #[test]
    fn d4b3_smtc_snapshot_presents_archived_as_finite_and_live_stays_live() {
        use crate::platform::win_shell::{
            TASKBAR_NO_PROGRESS, TASKBAR_NORMAL, compute_taskbar_state,
        };

        let applied = |app: &YtApp| {
            app.desktop
                .bridge
                .taskbar_last_media()
                .map(|s| {
                    let t = compute_taskbar_state(true, s);
                    (s.is_live, t.state, t.permille)
                })
                .expect("taskbar snapshot delivered")
        };

        // T5: archived broadcast -> finite SMTC timeline: the existing
        // duration/position feed a determinate taskbar progress bar (the
        // legacy `is_live` used to pin it to the live presentation for the
        // whole finite lifetime of the VOD).
        let (mut app, ctx) = watch_app(archived_load());
        app.playback.phase = PlaybackPhase::Playing;
        app.status.duration = 634.57;
        app.status.time_pos = 80.0;
        app.sync_desktop_outputs(&ctx, false);
        assert_eq!(applied(&app), (false, TASKBAR_NORMAL, 126)); // 80.0 / 634.57s

        // Equivalence control: the ordinary finite video renders identically.
        let (mut app, ctx) = watch_app(finite_load());
        app.playback.phase = PlaybackPhase::Playing;
        app.status.duration = 634.57;
        app.status.time_pos = 80.0;
        app.sync_desktop_outputs(&ctx, false);
        assert_eq!(applied(&app), (false, TASKBAR_NORMAL, 126));

        // T6: an active livestream (watch page agrees it is live now) keeps
        // the live presentation — no finite timeline.
        let (mut app, ctx) = watch_app(active_live_load());
        app.playback.phase = PlaybackPhase::Playing;
        app.status.duration = 0.0;
        app.status.time_pos = 3617.5;
        app.sync_desktop_outputs(&ctx, false);
        assert_eq!(applied(&app), (true, TASKBAR_NO_PROGRESS, 0));

        // T11: upcoming and ambiguous broadcasts keep the live (restricted)
        // presentation too.
        for load in [upcoming_load(), ambiguous_load()] {
            let (mut app, ctx) = watch_app(load);
            app.playback.phase = PlaybackPhase::Playing;
            app.sync_desktop_outputs(&ctx, false);
            let (is_live, state, _) = applied(&app);
            assert!(is_live, "non-finite broadcasts present as live");
            assert_eq!(state, TASKBAR_NO_PROGRESS);
        }

        // Conservative detail fallback preserved: a watch page that claims
        // live-now over finite streams still presents as live (historical
        // `details.is_live` OR semantics).
        let (mut app, ctx) = watch_app(finite_load());
        if let Some(w) = app.watch.as_mut() {
            w.details.is_live = true;
        }
        app.playback.phase = PlaybackPhase::Playing;
        app.sync_desktop_outputs(&ctx, false);
        let (is_live, _, _) = applied(&app);
        assert!(
            is_live,
            "contradicting watch-page live-now stays conservative"
        );
    }

    #[test]
    fn d4b3_archived_resume_position_round_trips_through_storage() {
        // T7: an archived broadcast saves and restores its resume position
        // exactly like an ordinary finite video (the legacy `is_live` used
        // to exclude archived broadcasts from both operations).
        let dir = TestStorageDir::new("d4b3-resume");
        {
            let mut app = YtApp::new_headless_with_storage(&dir.0);
            wait_snapshot_ready(&mut app);
            let ctx = egui::Context::default();
            app.navigate(Route::Watch(VID.into()), &ctx);
            app.backend.send_test(BgMessage::Watch {
                epoch: app.account_epoch,
                gen_id: app.watch_gen,
                video_id: VID.into(),
                sub_seq: 0,
                res: Ok(Box::new(archived_load())),
            });
            app.drain_messages(&ctx);
            app.playback.phase = PlaybackPhase::Playing;
            app.status.duration = 200.0;
            app.status.seekable = true;
            app.status.time_pos = 45.0;
            app.flush_playback_progress(true);
            app.flush_and_shutdown_storage();
        }

        let mut app2 = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app2);
        let ctx = egui::Context::default();
        app2.navigate(Route::Watch(VID.into()), &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            app2.drain_storage_for_test();
            if app2.lib.pending_resume_seek.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            app2.lib
                .pending_resume_seek
                .as_ref()
                .is_some_and(|(id, pos, done)| id == VID && (*pos - 45.0).abs() < 0.1 && !*done),
            "archived resume position must be restored after restart"
        );

        // The restored position is actually applied to the player.
        app2.backend.send_test(BgMessage::Watch {
            epoch: app2.account_epoch,
            gen_id: app2.watch_gen,
            video_id: VID.into(),
            sub_seq: 0,
            res: Ok(Box::new(archived_load())),
        });
        app2.drain_messages(&ctx);
        app2.status.duration = 200.0;
        app2.status.time_pos = 0.0;
        app2.maybe_apply_pending_resume();
        assert_eq!(
            app2.playback.pending_seek.map(|p| p.target),
            Some(45.0),
            "the restored archived position is issued as the opening seek"
        );
        assert!(app2.lib.pending_resume_seek.is_none());
        app2.flush_and_shutdown_storage();
    }

    #[test]
    fn d4b3_resume_gates_keep_private_sessions_and_nonfinite_broadcasts_restricted() {
        // T8: private sessions persist nothing for archived broadcasts.
        let dir = TestStorageDir::new("d4b3-resume-private");
        {
            let mut app = YtApp::new_headless_with_storage(&dir.0);
            wait_snapshot_ready(&mut app);
            let ctx = egui::Context::default();
            app.navigate(Route::Watch(VID.into()), &ctx);
            app.backend.send_test(BgMessage::Watch {
                epoch: app.account_epoch,
                gen_id: app.watch_gen,
                video_id: VID.into(),
                sub_seq: 0,
                res: Ok(Box::new(archived_load())),
            });
            app.drain_messages(&ctx);
            app.lib.private_mode = true;
            app.playback.phase = PlaybackPhase::Playing;
            app.status.duration = 200.0;
            app.status.seekable = true;
            app.status.time_pos = 45.0;
            app.flush_playback_progress(true);
            app.flush_and_shutdown_storage();
        }
        let mut app2 = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app2);
        let ctx = egui::Context::default();
        app2.navigate(Route::Watch(VID.into()), &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            app2.drain_storage_for_test();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            app2.lib.pending_resume_seek.is_none(),
            "private sessions persist no resume position"
        );
        assert!(
            app2.lib.history_items.iter().all(|h| h.video_id != VID),
            "private sessions persist no watch history"
        );
        app2.flush_and_shutdown_storage();

        // T11: active, upcoming and ambiguous broadcasts discard a pending
        // resume seek instead of applying it.
        for load in [active_live_load(), upcoming_load(), ambiguous_load()] {
            let (mut app, _ctx) = watch_app(load);
            app.status.duration = 200.0;
            app.status.time_pos = 0.0;
            app.lib.pending_resume_seek = Some((VID.to_owned(), 45.0, false));
            app.maybe_apply_pending_resume();
            assert!(
                app.lib.pending_resume_seek.is_none(),
                "non-finite broadcasts discard the pending resume seek"
            );
            assert_eq!(
                app.playback.pending_seek.map(|p| p.target),
                None,
                "no resume seek is issued for non-finite broadcasts"
            );
        }

        // Completed videos still never resume (unchanged completed rule).
        let (mut app, _ctx) = watch_app(archived_load());
        app.status.duration = 200.0;
        app.status.time_pos = 0.0;
        app.lib.pending_resume_seek = Some((VID.to_owned(), 45.0, true));
        app.maybe_apply_pending_resume();
        assert!(app.lib.pending_resume_seek.is_none());
        assert_eq!(app.playback.pending_seek.map(|p| p.target), None);
    }

    #[test]
    fn d4b3_timestamp_link_starts_archived_watch_at_the_position() {
        // T9: `?t=120` opens a confirmed archived broadcast at 120 s (the
        // legacy `is_live` used to drop the parameter for archived VODs).
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(
            Route::WatchLink(crate::api::VideoLink {
                id: VID.into(),
                start: Some(120),
                playlist: None,
                is_short: false,
            }),
            &ctx,
        );
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: VID.into(),
            sub_seq: 0,
            res: Ok(Box::new(archived_load())),
        });
        app.drain_messages(&ctx);
        // Headless (no player): the load records the `loadfile start=`
        // position it was asked to open at (`stream_loaded_at`).
        assert_eq!(
            app.stream_loaded_at,
            Some(120.0),
            "the timestamp must be passed to the opening load of an archived broadcast"
        );
    }

    #[test]
    fn d4b3_timestamp_boundaries_live_and_invalid_handling_unchanged() {
        let ctx = egui::Context::default();
        let open_with_start = |load: WatchLoad, start: Option<u64>| {
            let mut app = YtApp::new_headless();
            app.navigate(
                Route::WatchLink(crate::api::VideoLink {
                    id: VID.into(),
                    start,
                    playlist: None,
                    is_short: false,
                }),
                &ctx,
            );
            app.backend.send_test(BgMessage::Watch {
                epoch: app.account_epoch,
                gen_id: app.watch_gen,
                video_id: VID.into(),
                sub_seq: 0,
                res: Ok(Box::new(load)),
            });
            app.drain_messages(&ctx);
            app
        };

        // Ordinary finite videos keep using the timestamp.
        let app = open_with_start(finite_load(), Some(120));
        assert_eq!(app.stream_loaded_at, Some(120.0));

        // Active livestreams keep dropping it — even when a DVR window
        // covers the target (the eligibility filter fires before the
        // live-window clamp, so the timestamp can never start a live seek).
        let mut app = YtApp::new_headless();
        app.navigate(
            Route::WatchLink(crate::api::VideoLink {
                id: VID.into(),
                start: Some(120),
                playlist: None,
                is_short: false,
            }),
            &ctx,
        );
        app.status.buffered_ranges = vec![BufferedRange {
            start: 0.0,
            end: 600.0,
        }];
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: VID.into(),
            sub_seq: 0,
            res: Ok(Box::new(active_live_load())),
        });
        app.drain_messages(&ctx);
        assert_eq!(
            app.stream_loaded_at, None,
            "active livestreams never open at a timestamp"
        );

        // An invalid/absent timestamp never starts anywhere special
        // (parsing of `t=` values is covered by the links tests).
        let app = open_with_start(archived_load(), None);
        assert_eq!(app.stream_loaded_at, None);

        // T10: an out-of-range timestamp reaches the load unclamped and is
        // then clamped to the actual duration when the restore is applied
        // (the ordinary finite-video semantics, now shared by archived).
        let mut app = open_with_start(archived_load(), Some(999_999));
        assert_eq!(
            app.stream_loaded_at,
            Some(999_999.0),
            "the raw timestamp is passed to the load"
        );
        // Simulate the player load the real (non-headless) path performs:
        // the restore target the load opened at, then the restart signals.
        app.status.duration = 600.0;
        app.status.time_pos = 0.0;
        app.playback.begin_load(
            "ytchunk://d4b3-clamp".into(),
            1,
            PendingRestore {
                seek_pos: Some(999_999.0),
                paused: false,
            },
            false,
            false,
        );
        app.handle_mpv_signals(&[
            MpvSignal::StartFile {
                playlist_entry_id: 1,
                path: "ytchunk://d4b3-clamp".into(),
            },
            MpvSignal::FileLoaded {
                path: "ytchunk://d4b3-clamp".into(),
            },
            MpvSignal::PlaybackRestart,
        ]);
        assert_eq!(
            app.playback.pending_seek.map(|p| p.target),
            Some(600.0),
            "out-of-range timestamps clamp to the real duration"
        );
    }
}

#[cfg(test)]
mod fp45d9_shorts_tests {
    use super::*;

    fn short_card(id: &str, title: &str) -> crate::api::VideoCard {
        crate::api::VideoCard {
            id: id.into(),
            title: title.into(),
            channel: "Field Notes".into(),
            is_short: true,
            ..Default::default()
        }
    }

    fn normal_card(id: &str, title: &str) -> crate::api::VideoCard {
        crate::api::VideoCard {
            id: id.into(),
            title: title.into(),
            channel: "Field Notes".into(),
            is_short: false,
            ..Default::default()
        }
    }

    #[test]
    fn shorts_urls_and_cards_route_to_shorts_while_normal_videos_keep_watch() {
        assert_eq!(
            parse_initial_route(&["https://www.youtube.com/shorts/aqz-KE-bpKQ".into()]),
            Route::Shorts("aqz-KE-bpKQ".into())
        );

        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.feed_cards = vec![
            short_card("vidSHORT001", "Short 1"),
            normal_card("vidNORM0001", "Normal 1"),
            short_card("vidSHORT002", "Short 2"),
            short_card("vidSHORT001", "Short 1 dup"),
        ];

        app.apply_actions(vec![UiAction::OpenWatch("vidSHORT001".into())], &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("vidSHORT001".into()));
        assert_eq!(app.shorts.context.len(), 2);
        assert_eq!(app.shorts.context[0].id, "vidSHORT001");
        assert_eq!(app.shorts.context[1].id, "vidSHORT002");

        // Normal video click keeps Route::Watch.
        app.go_back(&ctx);
        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
        app.apply_actions(vec![UiAction::OpenWatch("vidNORM0001".into())], &ctx);
        assert_eq!(*app.current_route(), Route::Watch("vidNORM0001".into()));
    }

    #[test]
    fn shorts_prev_next_replaces_history_guards_rapid_steps_and_isolates_stale_watch() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.feed_cards = vec![
            short_card("vidSHORT001", "Short 1"),
            short_card("vidSHORT002", "Short 2"),
            short_card("vidSHORT003", "Short 3"),
        ];
        app.apply_actions(vec![UiAction::OpenWatch("vidSHORT001".into())], &ctx);
        let gen1 = app.watch_gen;

        app.apply_actions(vec![UiAction::ShortsNext], &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("vidSHORT002".into()));
        assert!(app.shorts.slide.is_some());
        assert_ne!(app.watch_gen, gen1);

        // Stale response for Short 1 must be ignored after stepping to Short 2.
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: gen1,
            video_id: "vidSHORT001".into(),
            sub_seq: 0,
            res: Ok(Box::new(mock_watch("vidSHORT001", "Stale Short 1"))),
        });
        app.drain_messages(&ctx);
        assert!(app.watch.is_none());

        // Rapid second next within 420 ms guard is blocked.
        app.apply_actions(vec![UiAction::ShortsNext], &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("vidSHORT002".into()));

        // Back returns straight to originating feed (no history stack bloat).
        app.go_back(&ctx);
        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
    }

    #[test]
    fn shorts_arrows_and_escape_are_scoped_without_affecting_watch_shortcuts() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.feed_cards = vec![
            short_card("vidSHORT001", "Short 1"),
            short_card("vidSHORT002", "Short 2"),
        ];
        app.apply_actions(vec![UiAction::OpenWatch("vidSHORT001".into())], &ctx);

        let key_raw = |key: egui::Key| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))),
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };

        let mut acts = Vec::new();
        ctx.run_ui(key_raw(egui::Key::ArrowDown), |ui| {
            app.handle_shortcuts(ui.ctx(), &mut acts);
        })
        .textures_delta
        .clear();
        assert!(acts.contains(&UiAction::ShortsNext));
        assert!(!acts.iter().any(|a| matches!(a, UiAction::SetVolume(_))));

        // Escape closes Shorts comments drawer first.
        app.shorts.comments_open = true;
        acts.clear();
        ctx.run_ui(key_raw(egui::Key::Escape), |ui| {
            app.handle_shortcuts(ui.ctx(), &mut acts);
        })
        .textures_delta
        .clear();
        assert!(!app.shorts.comments_open);

        // Normal Watch keeps ArrowDown -> volume down.
        app.apply_actions(vec![UiAction::OpenWatch("vidNORM0001".into())], &ctx);
        app.watch = Some(mock_watch("vidNORM0001", "Normal Watch"));
        acts.clear();
        let vol_before = app.volume;
        ctx.run_ui(key_raw(egui::Key::ArrowDown), |ui| {
            app.handle_shortcuts(ui.ctx(), &mut acts);
        })
        .textures_delta
        .clear();
        assert!(!acts.contains(&UiAction::ShortsNext));
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetVolume(v) if *v < vol_before))
        );
    }

    #[test]
    fn shorts_eof_loops_independently_of_global_autoplay_and_repeat() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.loop_enabled = false;
        app.lib.repeat_mode = crate::storage::RepeatMode::Off;
        app.autoplay_next = true;
        app.lib.autoplay_policy = crate::storage::AutoplayPolicy::Related;

        app.navigate(Route::Shorts("vidSHORT001".into()), &ctx);
        let mut load = mock_watch("vidSHORT001", "Looping Short");
        load.details
            .related
            .push(normal_card("vidNEXT0001", "Next"));
        app.watch = Some(load);
        app.playback.stream_epoch = 7;
        app.last_ended_stream_epoch = 0;

        app.complete_playback_eof();
        assert_eq!(app.pending_autoplay, None);
        assert!(!app.loop_enabled);
        assert_eq!(app.lib.repeat_mode, crate::storage::RepeatMode::Off);
        assert!(app.shorts.local_loop);

        // Toggling Shorts loop never touches global loop or repeat mode.
        app.apply_actions(vec![UiAction::ShortsToggleLoop], &ctx);
        assert!(!app.shorts.local_loop);
        assert!(!app.loop_enabled);
        assert_eq!(app.lib.repeat_mode, crate::storage::RepeatMode::Off);

        // Normal Watch still obeys global autoplay policy.
        app.navigate(Route::Watch("vidNORM0001".into()), &ctx);
        let mut wload = mock_watch("vidNORM0001", "Normal Watch");
        wload
            .details
            .related
            .push(normal_card("vidNEXT0001", "Next"));
        app.watch = Some(wload);
        app.playback.stream_epoch = 8;
        app.complete_playback_eof();
        assert_eq!(app.pending_autoplay.as_deref(), Some("vidNEXT0001"));
    }

    fn open_playing_short(app: &mut YtApp, ctx: &egui::Context, id: &str) {
        app.apply_actions(vec![UiAction::OpenWatch(id.into())], ctx);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: id.into(),
            sub_seq: 0,
            res: Ok(Box::new(mock_watch(id, "Playing Short"))),
        });
        app.drain_messages(ctx);
        assert_eq!(
            app.watch.as_ref().map(|w| w.streams.video_id.as_str()),
            Some(id)
        );
        app.playback.phase = PlaybackPhase::Playing;
        app.status.phase = PlaybackPhase::Playing;
        app.status.time_pos = 5.0;
        app.status.duration = 30.0;
        app.status.seekable = true;
    }

    fn assert_shorts_playback_stopped(app: &YtApp) {
        assert!(app.watch.is_none(), "the Short must not stay docked");
        assert_eq!(app.playback.phase, PlaybackPhase::Idle);
        assert_eq!(app.status.phase, PlaybackPhase::Idle);
        assert_eq!(app.status.time_pos, 0.0);
        assert_eq!(app.status.duration, 0.0);
        assert!(!app.loading_watch);
        assert!(!app.shorts.feed_sourced);
        assert_ne!(
            app.presentation_mode(false),
            crate::app::desktop::PresentationMode::MiniVideo
        );
        assert!(!app.presentation_mode(false).shows_main_video());
    }

    #[test]
    fn shorts_i_shortcut_does_not_enter_miniplayer() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.feed_cards = vec![short_card("vidSHORT001", "Short 1")];
        open_playing_short(&mut app, &ctx, "vidSHORT001");
        let watch_gen = app.watch_gen;

        // The real I key goes through the shared shortcut dispatcher.
        let mut acts = Vec::new();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))),
            events: vec![Event::Key {
                key: egui::Key::I,
                physical_key: Some(egui::Key::I),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(raw, |ui| app.handle_shortcuts(ui.ctx(), &mut acts))
            .textures_delta
            .clear();
        assert!(acts.contains(&UiAction::ToggleMiniPlayer));
        app.apply_actions(acts, &ctx);

        assert_eq!(*app.current_route(), Route::Shorts("vidSHORT001".into()));
        assert_eq!(
            app.presentation_mode(false),
            crate::app::desktop::PresentationMode::Main
        );
        assert_eq!(
            app.watch.as_ref().map(|w| w.streams.video_id.as_str()),
            Some("vidSHORT001")
        );
        assert_eq!(app.playback.phase, PlaybackPhase::Playing);
        assert_eq!(app.watch_gen, watch_gen);
    }

    #[test]
    fn shorts_back_navigation_stops_playback_instead_of_docking_miniplayer() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.feed_cards = vec![short_card("vidSHORT001", "Short 1")];
        open_playing_short(&mut app, &ctx, "vidSHORT001");
        let stale_gen = app.watch_gen;

        app.apply_actions(vec![UiAction::Back], &ctx);

        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
        assert_shorts_playback_stopped(&app);

        // A late answer for the abandoned Short cannot resurrect it.
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: stale_gen,
            video_id: "vidSHORT001".into(),
            sub_seq: 0,
            res: Ok(Box::new(mock_watch("vidSHORT001", "Stale Short"))),
        });
        app.drain_messages(&ctx);
        assert!(app.watch.is_none());
    }

    #[test]
    fn shorts_sidebar_navigation_stops_playback_instead_of_docking_miniplayer() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.feed_cards = vec![short_card("vidSHORT001", "Short 1")];
        open_playing_short(&mut app, &ctx, "vidSHORT001");
        app.shorts.feed_sourced = true;

        app.apply_actions(
            vec![UiAction::SelectTab(crate::backend::BrowseTab::Music)],
            &ctx,
        );

        assert_eq!(
            *app.current_route(),
            Route::Feed(crate::backend::BrowseTab::Music)
        );
        assert_shorts_playback_stopped(&app);
    }

    #[test]
    fn shorts_next_stays_in_immersive_player_and_plays_the_next_short() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.feed_cards = vec![
            short_card("vidSHORT001", "Short 1"),
            short_card("vidSHORT002", "Short 2"),
        ];
        open_playing_short(&mut app, &ctx, "vidSHORT001");

        app.apply_actions(vec![UiAction::ShortsNext], &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("vidSHORT002".into()));
        assert_eq!(
            app.presentation_mode(false),
            crate::app::desktop::PresentationMode::Main
        );

        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: "vidSHORT002".into(),
            sub_seq: 0,
            res: Ok(Box::new(mock_watch("vidSHORT002", "Next Short"))),
        });
        app.drain_messages(&ctx);
        assert_eq!(
            app.watch.as_ref().map(|w| w.streams.video_id.as_str()),
            Some("vidSHORT002")
        );
        assert_eq!(app.current_route().watch_id(), Some("vidSHORT002"));
    }

    #[test]
    fn normal_watch_miniplayer_round_trip_is_unchanged_by_shorts_guard() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Watch("vidNORM0001".into()), &ctx);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: "vidNORM0001".into(),
            sub_seq: 0,
            res: Ok(Box::new(mock_watch("vidNORM0001", "Normal Watch"))),
        });
        app.drain_messages(&ctx);
        assert!(app.watch.is_some());
        let watch_gen = app.watch_gen;

        app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
        assert_eq!(
            app.presentation_mode(false),
            crate::app::desktop::PresentationMode::MiniVideo
        );
        assert!(app.watch.is_some());
        assert_eq!(app.watch_gen, watch_gen);

        app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
        assert_eq!(*app.current_route(), Route::Watch("vidNORM0001".into()));
        assert_eq!(app.watch_gen, watch_gen);
        assert!(app.watch.is_some());
    }

    #[test]
    fn fp45d10_pip_transitions_preserve_playback_continuity_and_single_surface() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Watch("vidPIP00001".into()), &ctx);
        app.watch = Some(mock_watch("vidPIP00001", "PiP Continuity Test"));
        app.playback.phase = crate::mpv::state::PlaybackPhase::Playing;
        app.playback.stream_epoch = 42;
        app.status.duration = 240.0;
        app.status.time_pos = 73.5;
        app.status.seekable = true;
        let gen_before = app.watch_gen;

        // Open PiP: switches to PictureInPicture without touching watch/epoch/position.
        app.apply_actions(vec![UiAction::TogglePip], &ctx);
        assert!(app.desktop.pip_open);
        let mode_pip = app.presentation_mode(false);
        assert_eq!(
            mode_pip,
            crate::app::desktop::PresentationMode::PictureInPicture
        );
        assert!(mode_pip.shows_pip_video() && !mode_pip.shows_main_video());
        assert_eq!(app.watch_gen, gen_before);
        assert_eq!(app.playback.stream_epoch, 42);
        assert_eq!(app.status.time_pos, 73.5);
        assert_eq!(
            app.watch.as_ref().map(|w| w.streams.video_id.as_str()),
            Some("vidPIP00001")
        );

        // Return to main player: restores Main surface without restarting playback.
        app.apply_actions(vec![UiAction::ReturnToWatch], &ctx);
        assert!(!app.desktop.pip_open);
        let mode_main = app.presentation_mode(false);
        assert_eq!(mode_main, crate::app::desktop::PresentationMode::Main);
        assert!(mode_main.shows_main_video() && !mode_main.shows_pip_video());
        assert_eq!(app.watch_gen, gen_before);
        assert_eq!(app.playback.stream_epoch, 42);
        assert_eq!(app.status.time_pos, 73.5);

        // Re-open PiP from a browse route and return: still zero reload.
        app.apply_actions(vec![UiAction::TogglePip], &ctx);
        app.navigate(Route::Feed(BrowseTab::Home), &ctx);
        assert!(app.desktop.pip_open);
        app.apply_actions(vec![UiAction::ReturnToWatch], &ctx);
        assert!(!app.desktop.pip_open);
        assert_eq!(app.current_route().watch_id(), Some("vidPIP00001"));
        assert_eq!(app.watch_gen, gen_before);
        assert_eq!(app.playback.stream_epoch, 42);
        assert_eq!(app.status.time_pos, 73.5);

        // Close PiP via TogglePip keeps the watch session active cleanly.
        app.apply_actions(vec![UiAction::TogglePip], &ctx);
        assert!(app.desktop.pip_open);
        app.apply_actions(vec![UiAction::TogglePip], &ctx);
        assert!(!app.desktop.pip_open);
        assert_eq!(app.watch_gen, gen_before);
        assert_eq!(app.playback.stream_epoch, 42);
    }

    // ---- FP4.6B: Google account watch-history sync decision regressions ----

    fn signed_in_headless_app() -> YtApp {
        let mut app = YtApp::new_headless();
        let epoch = app
            .backend
            .api
            .set_account(Some(Session::new("SAPISID=s1; SIDCC=orig".into(), None)));
        app.account_epoch = epoch;
        // Browsing identities: these regressions exercise the signed-in
        // (account-identity) report path — select the account browsing
        // identity the way a real sign-in does. The default InnerTube scope
        // is already Account, so this stays epoch-stable.
        app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
        app
    }

    fn arm_upstream_latch(app: &mut YtApp, video_id: &str) {
        // A fresh (non-recovery, non-quality-switch) load re-arms the latch the same
        // way the production BgMessage::Watch path does.
        app.watch = Some(mock_watch(video_id, "FP4.6B Watch"));
        app.load_stream_quality(QualityMode::Auto, None, false, false);
        assert!(
            !app.upstream_watch_reported,
            "fresh load must arm the upstream latch"
        );
    }

    #[test]
    fn fp46b_upstream_watch_report_eligibility_gates() {
        let ctx = egui::Context::default();
        let id = "aqz-KE-bpKQ";

        // Signed out: decided once, never reported.
        let mut app = YtApp::new_headless();
        arm_upstream_latch(&mut app, id);
        assert_eq!(app.upstream_watch_report_due(), None);
        assert!(app.upstream_watch_reported);

        // Signed in, not private, recording enabled: reported exactly once.
        let mut app = signed_in_headless_app();
        arm_upstream_latch(&mut app, id);
        assert_eq!(app.upstream_watch_report_due(), Some(id.to_owned()));
        assert_eq!(app.upstream_watch_report_due(), None, "one-shot latch");

        // Private session: never reported.
        let mut app = signed_in_headless_app();
        app.lib.private_mode = true;
        app.sync_privacy_and_global();
        arm_upstream_latch(&mut app, id);
        assert_eq!(app.upstream_watch_report_due(), None);

        // Route opened while private (latched private route): never reported even
        // after the session toggle itself is switched off.
        let mut app = signed_in_headless_app();
        app.lib.private_mode = true;
        app.sync_privacy_and_global();
        arm_upstream_latch(&mut app, id);
        app.lib.private_mode = false;
        app.sync_privacy_and_global();
        app.lib.private_route = true;
        assert_eq!(app.upstream_watch_report_due(), None);

        // Watch-history recording disabled: never reported.
        let mut app = signed_in_headless_app();
        arm_upstream_latch(&mut app, id);
        app.lib.record_watch_history = false;
        assert_eq!(app.upstream_watch_report_due(), None);

        // A non-YouTube id (local file playback) is never reported.
        let mut app = signed_in_headless_app();
        arm_upstream_latch(&mut app, "short");
        assert_eq!(app.upstream_watch_report_due(), None);
        let _ = ctx;
    }

    #[test]
    fn fp46b_upstream_latch_resets_only_on_genuinely_fresh_loads() {
        let id = "aqz-KE-bpKQ";
        let mut app = signed_in_headless_app();
        app.watch = Some(mock_watch(id, "FP4.6B Watch"));

        // A recovery reload of the same video keeps the consumed latch.
        app.load_stream_quality(QualityMode::Auto, None, false, true);
        assert!(app.upstream_watch_reported, "recovery must not re-arm");
        // A quality switch keeps the consumed latch.
        app.load_stream_quality(QualityMode::BestAvailable, None, true, false);
        assert!(
            app.upstream_watch_reported,
            "quality switch must not re-arm"
        );

        // A fresh replay re-arms and reports again.
        app.load_stream_quality(QualityMode::Auto, None, false, false);
        assert!(!app.upstream_watch_reported, "replay must re-arm");
        assert_eq!(app.upstream_watch_report_due(), Some(id.to_owned()));
    }

    #[test]
    fn fp46b_first_playing_phase_consumes_latch_without_backend_pings_signed_out() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
        arm_upstream_latch(&mut app, "aqz-KE-bpKQ");

        // Playback genuinely starts: the hook consumes the latch once. Signed out,
        // so `upstream_watch_report_due` returns None and no backend task spawns.
        app.playback.begin_load(
            "mem://a".into(),
            1,
            PendingRestore {
                seek_pos: None,
                paused: false,
            },
            false,
            false,
        );
        app.handle_mpv_signals(&[
            MpvSignal::StartFile {
                playlist_entry_id: 1,
                path: "mem://a".into(),
            },
            MpvSignal::FileLoaded {
                path: "mem://a".into(),
            },
            MpvSignal::PlaybackRestart,
        ]);
        assert_eq!(app.playback.phase, PlaybackPhase::Playing);
        assert!(
            app.upstream_watch_reported,
            "first Playing must consume the latch"
        );

        // Buffering and back to Playing never re-report.
        app.status.buffering = true;
        app.handle_mpv_signals(&[]);
        app.status.buffering = false;
        app.handle_mpv_signals(&[]);
        assert_eq!(app.playback.phase, PlaybackPhase::Playing);
        assert!(app.upstream_watch_reported);
    }

    #[test]
    fn fp46b_account_watch_does_not_leak_into_local_history_while_local_persists() {
        let dir = TestStorageDir::new("fp46b_history");
        let mut app = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app);

        // Browsing as the connected Google account: upstream reporting is
        // eligible, and T9 requires local profile history stay untouched.
        let epoch = app
            .backend
            .api
            .set_account(Some(Session::new("SAPISID=s1; SIDCC=orig".into(), None)));
        app.account_epoch = epoch;
        app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
        app.watch = Some(mock_watch("aqz-KE-bpKQ", "FP4.6B Watch"));
        app.load_stream_quality(QualityMode::Auto, None, false, false);
        assert_eq!(
            app.upstream_watch_report_due(),
            Some("aqz-KE-bpKQ".to_owned())
        );

        app.playback.phase = crate::mpv::state::PlaybackPhase::Playing;
        app.status.duration = 120.0;
        app.status.seekable = true;
        app.status.time_pos = 30.0;
        app.flush_playback_progress(true);
        app.flush_and_shutdown_storage();

        let mut app2 = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app2);
        assert!(
            !app2
                .lib
                .history_items
                .iter()
                .any(|entry| entry.video_id == "aqz-KE-bpKQ"),
            "Google account watch must not leak into local profile history (T9)"
        );

        // Switching to the local profile (account still connected) disables
        // upstream reporting and persists into local profile history normally.
        let epoch2 = app2
            .backend
            .api
            .set_account(Some(Session::new("SAPISID=s1; SIDCC=orig".into(), None)));
        app2.account_epoch = epoch2;
        app2.browsing_identity = crate::app::identity::BrowsingIdentity::Local(1);
        app2.watch = Some(mock_watch("aqz-KE-bpKQ", "FP4.6B Local Watch"));
        app2.load_stream_quality(QualityMode::Auto, None, false, false);
        assert_eq!(app2.upstream_watch_report_due(), None);
        app2.playback.phase = crate::mpv::state::PlaybackPhase::Playing;
        app2.status.duration = 120.0;
        app2.status.seekable = true;
        app2.status.time_pos = 30.0;
        app2.flush_playback_progress(true);
        app2.flush_and_shutdown_storage();

        let mut app3 = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app3);
        assert!(
            app3.lib
                .history_items
                .iter()
                .any(|entry| entry.video_id == "aqz-KE-bpKQ"),
            "local watch history must survive restart while browsing locally"
        );
        app3.flush_and_shutdown_storage();
    }
}

/// ---- FP4.6C: Google account subscription-status synchronization regressions ----
/// All states below are driven by deterministic fixtures and mocked loopback origins;
/// no test claims live Google account synchronization (that needs the Windows manual
/// checklist in HANDOFF.md).
mod fp46c_subscription_status_tests {
    use super::*;
    use crate::api::{RemoteTarget, is_channel_id};

    const CID: &str = "UCSMOQeBJ2RAnuFungnQOxLg";
    const OTHER_CID: &str = "UCXuqSBlHAE6Xw-yeJA0Tunw";

    fn signed_in_headless() -> YtApp {
        let mut app = YtApp::new_headless();
        let epoch = app
            .backend
            .api
            .set_account(Some(Session::new("SAPISID=s1; SIDCC=orig".into(), None)));
        app.account_epoch = epoch;
        // Browsing identities: the dedicated credentialed refresh is an
        // account-identity action.
        app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
        app
    }

    /// One egui frame so queued `BgMessage`s are applied the same way the live
    /// runner applies them.
    fn tick(app: &mut YtApp) {
        let ctx = egui::Context::default();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 1200.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| app.draw_app(ui, None));
        out.textures_delta.clear();
    }

    fn wait_until(mut check: impl FnMut() -> bool) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if check() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        check()
    }

    /// Loopback YouTube origin whose `/youtubei/v1/subscription/*` answers decide the
    /// mutation outcome, so the full `UiAction -> backend -> BgMessage` path runs
    /// deterministically without real network traffic.
    struct MockSubActionOrigin {
        addr: std::net::SocketAddr,
    }

    impl MockSubActionOrigin {
        fn spawn(success: bool) -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { break };
                    let body = if success {
                        "{}".to_owned()
                    } else {
                        r#"{"error":{"message":"rejected"}}"#.to_owned()
                    };
                    std::thread::spawn(move || {
                        use std::io::{Read, Write};
                        loop {
                            let mut buf = [0u8; 16384];
                            let Ok(n) = stream.read(&mut buf) else { return };
                            if n == 0 {
                                return;
                            }
                            let _ = write!(
                                stream,
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{}",
                                body.len(),
                                body
                            );
                        }
                    });
                }
            });
            Self { addr }
        }

        fn app_with_signed_in_session(success: bool) -> YtApp {
            let mock = Self::spawn(success);
            let api = std::sync::Arc::new(crate::api::InnerTubeSession::with_base_url(
                format!("http://{}", mock.addr),
                Some(Session::new("SAPISID=s1; SIDCC=orig".into(), None)),
            ));
            let mut app = YtApp::new_headless();
            app.backend = crate::backend::Backend::with_api(std::sync::Arc::clone(&api));
            app.account_epoch = app.backend.api.epoch();
            // Browsing identities: signed-in regressions browse as the
            // account (the mock origin answers credentialed requests).
            app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
            app
        }
    }

    fn channel_page(cid: &str, subscribed: Option<bool>) -> crate::api::BrowsePage {
        crate::api::BrowsePage {
            title: "Blender".into(),
            channel_id: Some(cid.to_owned()),
            account_subscribed: subscribed,
            ..Default::default()
        }
    }

    fn watch_load(cid: &str, subscribed: Option<bool>) -> WatchLoad {
        let mut load = mock_watch("aqz-KE-bpKQ", "FP4.6C Watch");
        load.details.channel_id = cid.to_owned();
        load.details.account_subscribed = subscribed;
        load
    }

    /// Channel-page parse path: the verified page state lands in the shared map and
    /// the local library subscriptions stay untouched (Subscribed + Unsubscribed +
    /// Missing metadata + isolation, FP4.6C categories 1/2/3/10).
    #[test]
    fn fp46c_channel_page_confirms_verified_state_without_touching_local_subs() {
        let ctx = egui::Context::default();
        let mut app = signed_in_headless();
        app.navigate(
            Route::Remote(RemoteTarget::Channel(CID.to_owned()), None),
            &ctx,
        );

        app.apply_discovery_page(channel_page(CID, Some(true)), false, 0);
        assert_eq!(app.account_subs.shown(CID), Some(true));

        app.apply_discovery_page(channel_page(CID, Some(false)), false, 0);
        assert_eq!(app.account_subs.shown(CID), Some(false));

        // Missing/unavailable metadata (None) never fabricates a state.
        app.apply_discovery_page(channel_page(OTHER_CID, None), false, 0);
        assert_eq!(app.account_subs.shown(OTHER_CID), None);

        // Local library subscriptions stay completely independent.
        assert!(app.lib.subscriptions.is_empty());
    }

    /// Watch-path confirm: the watch (`next`) response state lands in the same shared
    /// map the Channel view reads (shared state, FP4.6C category 11) and invalid
    /// channel metadata is ignored (category 3).
    #[test]
    fn fp46c_watch_response_feeds_the_same_shared_state() {
        let ctx = egui::Context::default();
        let mut app = signed_in_headless();
        app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);

        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: "aqz-KE-bpKQ".into(),
            sub_seq: 0,
            res: Ok(Box::new(watch_load(CID, Some(true)))),
        });
        tick(&mut app);
        assert_eq!(app.account_subs.shown(CID), Some(true));

        // An invalid channel id in the watch metadata is ignored entirely.
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: "aqz-KE-bpKQ".into(),
            sub_seq: 0,
            res: Ok(Box::new(watch_load("UCshort", Some(true)))),
        });
        tick(&mut app);
        assert_eq!(app.account_subs.shown("UCshort"), None);
    }

    /// Successful subscribe/unsubscribe through the real action path: the optimistic
    /// in-flight state shows the target right away, and the confirmed result settles
    /// it (FP4.6C categories 4/5).
    #[test]
    fn fp46c_successful_mutations_confirm_immediately() {
        let ctx = egui::Context::default();
        let mut app = MockSubActionOrigin::app_with_signed_in_session(true);

        app.apply_actions(
            vec![UiAction::AccountPerform(
                crate::api::AccountActionKind::SubscribeChannel(CID.to_owned()),
            )],
            &ctx,
        );
        assert_eq!(
            app.account_subs.shown(CID),
            Some(true),
            "optimistic in-flight"
        );
        assert!(
            wait_until(|| {
                tick(&mut app);
                app.account_subs.shown(CID) == Some(true) && !app.account_subs.has_pending(CID)
            }),
            "confirmed subscribe must settle the in-flight state"
        );

        app.apply_actions(
            vec![UiAction::AccountPerform(
                crate::api::AccountActionKind::UnsubscribeChannel(CID.to_owned()),
            )],
            &ctx,
        );
        assert_eq!(
            app.account_subs.shown(CID),
            Some(false),
            "optimistic unsubscribe"
        );
        assert!(
            wait_until(|| {
                tick(&mut app);
                app.account_subs.shown(CID) == Some(false) && !app.account_subs.has_pending(CID)
            }),
            "confirmed unsubscribe must settle the in-flight state"
        );
    }

    /// A failed mutation preserves the previously confirmed state (FP4.6C category 6).
    #[test]
    fn fp46c_failed_mutation_preserves_previous_confirmed_state() {
        let ctx = egui::Context::default();
        let mut app = MockSubActionOrigin::app_with_signed_in_session(false);
        app.account_subs.confirm(CID, true);

        app.apply_actions(
            vec![UiAction::AccountPerform(
                crate::api::AccountActionKind::UnsubscribeChannel(CID.to_owned()),
            )],
            &ctx,
        );
        assert_eq!(
            app.account_subs.shown(CID),
            Some(false),
            "optimistic in-flight"
        );

        assert!(
            wait_until(|| {
                tick(&mut app);
                app.account_subs.shown(CID) == Some(true) && !app.account_subs.has_pending(CID)
            }),
            "a refused unsubscribe must fall back to the previous confirmed state"
        );
    }

    /// Stale-epoch answers are rejected: subscription states never leak across an
    /// account switch or logout (FP4.6C categories 7/8/9).
    #[test]
    fn fp46c_stale_epoch_and_logout_clear_or_reject_states() {
        let ctx = egui::Context::default();
        let mut app = signed_in_headless();
        app.account_subs.confirm(CID, true);

        // A refresh answer from a different (stale) account epoch is dropped.
        app.backend.send_test(BgMessage::AccountSub {
            epoch: app.account_epoch + 1,
            channel_id: CID.to_owned(),
            subscribed: false,
            sub_seq: 0,
        });
        tick(&mut app);
        assert_eq!(app.account_subs.shown(CID), Some(true));

        // Sign out clears everything (the UI then shows Unknown everywhere).
        app.apply_actions(vec![UiAction::SignOut], &ctx);
        assert_eq!(app.account_subs.shown(CID), None);

        // A late message from the old session must not resurrect a state.
        app.backend.send_test(BgMessage::AccountSub {
            epoch: 0,
            channel_id: CID.to_owned(),
            subscribed: true,
            sub_seq: 0,
        });
        tick(&mut app);
        assert_eq!(app.account_subs.shown(CID), None);
    }

    /// Local and Google account subscriptions stay isolated in both directions: the
    /// account state never writes the local subscription list (FP4.6C category 10).
    #[test]
    fn fp46c_local_subscriptions_stay_independent_of_account_state() {
        let ctx = egui::Context::default();
        let mut app = signed_in_headless();

        // Local subscription for the same channel, added through the local action.
        app.apply_actions(
            vec![UiAction::AddManualSubscription {
                channel_id: CID.to_owned(),
                channel_name: "Blender".into(),
                group_name: String::new(),
            }],
            &ctx,
        );
        let local_before = app.lib.subscriptions.clone();

        // Account states change; the local list must not.
        app.account_subs.confirm(CID, true);
        app.account_subs.confirm(CID, false);
        assert_eq!(app.lib.subscriptions, local_before);
        assert!(is_channel_id(CID));
    }

    /// The three views (Channel page, Watch page, Shorts player) all read the exact
    /// same `account_subs` entry — confirmed once, visible everywhere (FP4.6C
    /// category 11).
    #[test]
    fn fp46c_shared_state_is_read_identically_by_all_views() {
        let ctx = egui::Context::default();
        let mut app = signed_in_headless();
        app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);

        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: "aqz-KE-bpKQ".into(),
            sub_seq: 0,
            res: Ok(Box::new(watch_load(CID, Some(false)))),
        });
        tick(&mut app);

        // Watch view reads it.
        assert_eq!(app.account_subs.shown(CID), Some(false));
        // Channel view reads the same value via the same shared map.
        let channel_view = app.account_subs.shown(CID);
        // Shorts view reads it too (same shared state, current short's channel).
        let shorts_view = app
            .watch
            .as_ref()
            .map(|w| w.details.channel_id.as_str())
            .and_then(|cid| app.account_subs.shown(cid));
        assert_eq!(channel_view, shorts_view);
        assert_eq!(channel_view, Some(false));
    }

    /// Signed-out apps never carry account states (FP4.6C category 7).
    #[test]
    fn fp46c_signed_out_apps_show_unknown_states() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(
            Route::Remote(RemoteTarget::Channel(CID.to_owned()), None),
            &ctx,
        );

        // A channel page answered signed-out (None) never creates an entry.
        app.apply_discovery_page(channel_page(CID, None), false, 0);
        assert_eq!(app.account_subs.shown(CID), None);
    }

    /// FP4.6C fix: navigating between videos (Watch/Shorts) must NOT wipe the
    /// shared account-subscription map — the state is account-scoped and survives
    /// until logout / account switch (regression for the per-navigation clear).
    #[test]
    fn fp46c_video_navigation_keeps_confirmed_states() {
        let ctx = egui::Context::default();
        let mut app = signed_in_headless();
        app.account_subs.confirm(CID, true);
        app.account_subs.confirm(OTHER_CID, false);

        // Navigate to a watch page and then to another video.
        app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
        app.navigate(Route::Watch("dQw4w9WgXcQ".into()), &ctx);
        // A shorts route must not wipe it either.
        app.navigate(Route::Shorts("dQw4w9WgXcQ".into()), &ctx);

        assert_eq!(
            app.account_subs.shown(CID),
            Some(true),
            "video navigation must keep the verified account state"
        );
        assert_eq!(app.account_subs.shown(OTHER_CID), Some(false));
    }

    /// FP4.6C fix: opening an already subscribed channel shows Subscribed without
    /// any mutation — the initial passive browse answer confirms the state, and the
    /// unknown-status watch fallback never fires when the watch answer already
    /// carried it.
    #[test]
    fn fp46c_initial_channel_page_answer_confirmed_without_mutation() {
        let ctx = egui::Context::default();
        let mut app = signed_in_headless();
        app.navigate(
            Route::Remote(RemoteTarget::Channel(CID.to_owned()), None),
            &ctx,
        );
        app.apply_discovery_page(channel_page(CID, Some(true)), false, 0);
        assert_eq!(app.account_subs.shown(CID), Some(true));
    }

    /// FP4.6C fix: an older initial fetch must not overwrite a newer confirmed
    /// subscription mutation — the backend's confirmed-mutation counter is bumped
    /// by the real mutation path, and late answers carrying the pre-mutation
    /// snapshot are dropped.
    #[test]
    fn fp46c_older_fetch_never_overwrites_newer_confirmed_mutation() {
        let ctx = egui::Context::default();
        let mut app = MockSubActionOrigin::app_with_signed_in_session(true);
        let seq_before = app.backend.account_sub_seq();

        // A status fetch that started before the mutation (snapshot = seq_before).
        // The user then subscribes through the real action path, which succeeds.
        app.apply_actions(
            vec![UiAction::AccountPerform(
                crate::api::AccountActionKind::SubscribeChannel(CID.to_owned()),
            )],
            &ctx,
        );
        assert!(
            wait_until(|| {
                tick(&mut app);
                app.account_subs.shown(CID) == Some(true) && !app.account_subs.has_pending(CID)
            }),
            "confirmed subscribe must settle"
        );
        let seq_after = app.backend.account_sub_seq();
        assert!(
            seq_after > seq_before,
            "a confirmed mutation bumps the counter"
        );

        // A late AccountSub answer carrying the pre-mutation snapshot describes
        // the upstream state BEFORE the mutation and must be dropped.
        app.backend.send_test(BgMessage::AccountSub {
            epoch: app.account_epoch,
            channel_id: CID.to_owned(),
            subscribed: false,
            sub_seq: seq_before,
        });
        tick(&mut app);
        assert_eq!(
            app.account_subs.shown(CID),
            Some(true),
            "an older initial fetch must not overwrite the newer confirmed mutation"
        );

        // A late watch answer with the same stale snapshot is dropped as well.
        app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: "aqz-KE-bpKQ".into(),
            sub_seq: seq_before,
            res: Ok(Box::new(watch_load(CID, Some(false)))),
        });
        tick(&mut app);
        assert_eq!(app.account_subs.shown(CID), Some(true));

        // A fresh answer (post-mutation snapshot) reconciles normally.
        app.backend.send_test(BgMessage::AccountSub {
            epoch: app.account_epoch,
            channel_id: CID.to_owned(),
            subscribed: false,
            sub_seq: app.backend.account_sub_seq(),
        });
        tick(&mut app);
        assert_eq!(
            app.account_subs.shown(CID),
            Some(false),
            "a fresh verified answer reconciles external changes"
        );
    }

    /// FP4.6C fix: when a watch response carries no verifiable state (Unknown),
    /// the watch handler asks once through the dedicated credentialed channel
    /// browse — a loopback origin serving the verified subscribed header must
    /// settle the state without any mutation.
    #[test]
    fn fp46c_watch_without_state_asks_dedicated_refresh() {
        struct MockChannelOrigin;
        impl MockChannelOrigin {
            fn spawn() -> std::net::SocketAddr {
                // Live-verified modern channel header shape: `actions` is a single
                // object carrying the signed-in subscribeButtonViewModel.
                let body = serde_json::json!({
                    "responseContext": {"serviceTrackingParams": [
                        {"params": [{"key": "logged_in", "value": "1"}]}
                    ]},
                    "header": {"pageHeaderRenderer": {"content": {"pageHeaderViewModel": {
                        "actions": {"flexibleActionsViewModel": {"actionsRows": [
                            {"actions": [{"subscribeButtonViewModel": {
                                "channelId": "UCSMOQeBJ2RAnuFungnQOxLg",
                                "subscribeButtonContent": {
                                    "subscribeState": {"subscribed": true}
                                }
                            }}]}
                        ]}}
                    }}}}
                })
                .to_string();
                let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
                let addr = listener.local_addr().unwrap();
                std::thread::spawn(move || {
                    for stream in listener.incoming() {
                        let Ok(mut stream) = stream else { break };
                        let body = body.clone();
                        std::thread::spawn(move || {
                            use std::io::{Read, Write};
                            loop {
                                let mut buf = [0u8; 16384];
                                let Ok(n) = stream.read(&mut buf) else { return };
                                if n == 0 {
                                    return;
                                }
                                let _ = write!(
                                    stream,
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{}",
                                    body.len(),
                                    body
                                );
                            }
                        });
                    }
                });
                addr
            }

            fn app() -> YtApp {
                let addr = Self::spawn();
                let api = std::sync::Arc::new(crate::api::InnerTubeSession::with_base_url(
                    format!("http://{addr}"),
                    Some(Session::new("SAPISID=s1; SIDCC=orig".into(), None)),
                ));
                let mut app = YtApp::new_headless();
                app.backend = crate::backend::Backend::with_api(std::sync::Arc::clone(&api));
                app.account_epoch = app.backend.api.epoch();
                // Browsing identities: the dedicated credentialed refresh
                // is an account-identity action.
                app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
                app
            }
        }

        let ctx = egui::Context::default();
        let mut app = MockChannelOrigin::app();
        app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);

        // The watch response itself carries no verifiable account state.
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: "aqz-KE-bpKQ".into(),
            sub_seq: app.backend.account_sub_seq(),
            res: Ok(Box::new(watch_load(CID, None))),
        });

        // The dedicated credentialed channel browse settles the verified state.
        assert!(
            wait_until(|| {
                tick(&mut app);
                app.account_subs.shown(CID) == Some(true)
            }),
            "the watch fallback must establish the verified state without a mutation"
        );
    }
}

/// ---- FP4.6D: Google-account rating state synchronization app-layer regressions ----
/// Deterministic fixtures only; no test claims live Windows verification.
mod fp46d_rating_sync_tests {
    use super::*;
    use crate::api::{AccountActionKind, AccountRating};

    const VID: &str = "aqz-KE-bpKQ";
    const OTHER_VID: &str = "dQw4w9WgXcQ";

    fn signed_in_headless() -> YtApp {
        let mut app = YtApp::new_headless();
        let epoch = app
            .backend
            .api
            .set_account(Some(Session::new("SAPISID=s1; SIDCC=orig".into(), None)));
        app.account_epoch = epoch;
        // Browsing identities: rating initialization is an account-identity
        // concern (anonymous answers never carry a usable rating).
        app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
        app
    }

    /// One egui frame so queued `BgMessage`s are applied the same way the live
    /// runner applies them.
    fn tick(app: &mut YtApp) {
        let ctx = egui::Context::default();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 1200.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| app.draw_app(ui, None));
        out.textures_delta.clear();
    }

    fn wait_until(mut check: impl FnMut() -> bool) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if check() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        check()
    }

    /// Loopback YouTube origin: the genuine like mutation endpoints
    /// (`like/like`, `like/dislike`, `like/removelike`) answer `{}` (success) or
    /// a rejection body per configuration, and every other endpoint — including
    /// the watch `next` triggered by navigation — answers unusable JSON so the
    /// watch fetch settles as a fast, harmless `Err` that never replaces the
    /// test's own watch fixture. The full `UiAction -> backend -> BgMessage`
    /// path runs deterministically without real network traffic.
    /// (modeled on the FP4.6C `MockSubActionOrigin`).
    struct RatingMutationMock {
        addr: std::net::SocketAddr,
        requests: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl RatingMutationMock {
        fn spawn(like_succeeds: bool) -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let requests: std::sync::Arc<std::sync::Mutex<Vec<String>>> =
                std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let rec = std::sync::Arc::clone(&requests);
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { break };
                    let rec = std::sync::Arc::clone(&rec);
                    std::thread::spawn(move || {
                        use std::io::{Read, Write};
                        let mut buf = vec![0u8; 65536];
                        let mut had = 0usize;
                        loop {
                            let Ok(n) = stream.read(&mut buf[had..]) else {
                                return;
                            };
                            if n == 0 {
                                return;
                            }
                            had += n;
                            let text = String::from_utf8_lossy(&buf[..had]).to_string();
                            if let Some(pos) = text.find("\r\n\r\n") {
                                let len = text
                                    .lines()
                                    .find(|l| l.to_ascii_lowercase().starts_with("content-length:"))
                                    .and_then(|l| l.split(':').nth(1))
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                                    .unwrap_or(0);
                                if had - pos - 4 >= len {
                                    break;
                                }
                            }
                        }
                        let text = String::from_utf8_lossy(&buf[..had]).to_string();
                        let is_like_mutation = ["like/like", "like/dislike", "like/removelike"]
                            .iter()
                            .any(|ep| text.contains(ep));
                        let body = if is_like_mutation && like_succeeds {
                            "{}".to_owned()
                        } else if is_like_mutation {
                            r#"{"error":{"message":"rejected"}}"#.to_owned()
                        } else {
                            // The watch `next` (and anything else) never parses
                            // into a usable watch load (no visitorData).
                            r#"{"unrelated":true}"#.to_owned()
                        };
                        if let Ok(mut log) = rec.lock() {
                            log.push(text);
                        }
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                    });
                }
            });
            Self { addr, requests }
        }

        fn app(&self) -> YtApp {
            let api = std::sync::Arc::new(crate::api::InnerTubeSession::with_base_url(
                format!("http://{}", self.addr),
                Some(Session::new("SAPISID=s1; SIDCC=c1".into(), None)),
            ));
            let mut app = YtApp::new_headless();
            app.backend = crate::backend::Backend::with_api(std::sync::Arc::clone(&api));
            app.account_epoch = app.backend.api.epoch();
            app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
            app
        }

        /// The like-mutation requests the mock received.
        fn like_requests(&self) -> Vec<String> {
            self.requests
                .lock()
                .map(|log| {
                    log.iter()
                        .filter(|req| {
                            ["like/like", "like/dislike", "like/removelike"]
                                .iter()
                                .any(|ep| req.contains(ep))
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        }
    }

    /// A settled watch page: the given upstream account rating and like-count
    /// text, delivered through the real `BgMessage::Watch` handler.
    fn open_watch_with(
        app: &mut YtApp,
        ctx: &egui::Context,
        video: &str,
        rating: Option<AccountRating>,
        likes: &str,
    ) {
        app.navigate(Route::Watch(video.to_owned()), ctx);
        let mut load = mock_watch(video, "FP4.6D Watch");
        load.details.account_rating = rating;
        load.details.likes = likes.to_owned();
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: video.to_owned(),
            sub_seq: app.backend.account_sub_seq(),
            res: Ok(Box::new(load)),
        });
        app.drain_messages(ctx);
    }

    fn settle_note(app: &mut YtApp, note: &str) {
        assert!(
            wait_until(|| {
                tick(app);
                app.status_note.as_deref() == Some(note)
            }),
            "mutation must settle ({note}); last note: {:?}",
            app.status_note
        );
    }

    /// Verification area 1 — a previously liked video opens with Like already
    /// selected (the verified upstream rating initializes the shared state; the
    /// existing selected-state binding receives `Some(true)`).
    #[test]
    fn fp46d_liked_video_initializes_selected_state() {
        let ctx = egui::Context::default();
        let mut app = signed_in_headless();
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Liked), "1,234");
        assert_eq!(app.account_rating.liked_flag(), Some(true));
        assert_eq!(app.account_rating.shown(), Some(AccountRating::Liked));
        // Reopening (a fresh navigation + answer) restores the upstream state.
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Unrated), "1,234");
        assert_eq!(app.account_rating.liked_flag(), None);
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Liked), "1,234");
        assert_eq!(app.account_rating.liked_flag(), Some(true));
    }

    /// FP4.6D follow-up (initial like-count off-by-one): a previously liked
    /// video opens with the selected counter's public count (what the fixed
    /// `parse_watch` now reads — the count including the account's own like,
    /// never the unselected counter one less), and that corrected base composes
    /// with the working mutation deltas: removing the confirmed rating
    /// decrements the displayed count by exactly one (never a double
    /// decrement from an off-by-one base), re-liking restores it, reopening
    /// restores the upstream count verbatim, and a guest (anonymous) answer
    /// keeps its count text unchanged.
    #[test]
    fn fp46d_liked_initial_count_composes_with_mutation_deltas() {
        let ctx = egui::Context::default();
        let mock = RatingMutationMock::spawn(true);
        let mut app = mock.app();

        // The previously liked video opens on the selected counter's public
        // count (847 — including the account's own like; the unselected
        // counter would say 846).
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Liked), "847");
        assert_eq!(app.account_rating.liked_flag(), Some(true));
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("847")
        );

        // Unlike (Liked -> Unrated): the count loses the account's own like —
        // exactly one from the corrected base.
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::RemoveLike)],
            &ctx,
        );
        settle_note(&mut app, "Removed rating on your YouTube account.");
        assert_eq!(app.account_rating.liked_flag(), None);
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("846")
        );

        // Re-like (Unrated -> Liked): back to the public count.
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Like)],
            &ctx,
        );
        settle_note(&mut app, "Liked on your YouTube account.");
        assert_eq!(app.account_rating.liked_flag(), Some(true));
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("847")
        );
        assert_eq!(mock.like_requests().len(), 2);

        // Reopening restores the upstream count verbatim — no residual delta
        // is stacked on the corrected base.
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Liked), "847");
        assert_eq!(app.account_rating.liked_flag(), Some(true));
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("847")
        );

        // Guest (anonymous) browsing keeps its count verbatim — a fresh
        // guest session never carries an account rating, and the counter fix
        // never touches guests (an anonymous answer never initializes one).
        let mut guest_app = YtApp::new_headless();
        open_watch_with(&mut guest_app, &ctx, VID, None, "111K");
        assert_eq!(guest_app.account_rating.shown(), None);
        assert_eq!(
            guest_app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("111K")
        );
    }

    /// Verification area 2 — a previously disliked video opens with Dislike
    /// already selected.
    #[test]
    fn fp46d_disliked_video_initializes_selected_state() {
        let ctx = egui::Context::default();
        let mut app = signed_in_headless();
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Disliked), "999");
        assert_eq!(app.account_rating.liked_flag(), Some(false));
        assert_eq!(app.account_rating.shown(), Some(AccountRating::Disliked));
    }

    /// Verification area 3 — an explicitly unrated answer is a *known* unrated
    /// state (the count may transition from it), while a missing/unverified
    /// answer stays Unknown (never fabricated into either direction).
    #[test]
    fn fp46d_explicit_unrated_and_unknown_answers_stay_honest() {
        let ctx = egui::Context::default();
        let mut app = signed_in_headless();
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Unrated), "10");
        assert_eq!(app.account_rating.shown(), Some(AccountRating::Unrated));
        assert_eq!(app.account_rating.liked_flag(), None);
        // Unknown: no verified answer arrived (anonymous/unavailable) — a
        // fresh navigation starts from Unknown and stays there.
        open_watch_with(&mut app, &ctx, OTHER_VID, None, "10");
        assert_eq!(app.account_rating.shown(), None);
        assert_eq!(app.account_rating.liked_flag(), None);
    }

    /// Verification area 4 — like / unlike / dislike transitions through the real
    /// action path: the state settles to the mutation target and the displayed
    /// like-count text carries the honest delta (never fabricated from
    /// abbreviations).
    #[test]
    fn fp46d_rating_transitions_and_count_deltas() {
        let ctx = egui::Context::default();
        let mock = RatingMutationMock::spawn(true);
        let mut app = mock.app();

        // Unrated -> Liked: the count gains the account's own like.
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Unrated), "1,234");
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Like)],
            &ctx,
        );
        assert_eq!(
            app.account_rating.liked_flag(),
            Some(true),
            "optimistic target"
        );
        settle_note(&mut app, "Liked on your YouTube account.");
        assert_eq!(app.account_rating.liked_flag(), Some(true));
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("1,235")
        );

        // Liked -> Unrated (unlike): the count loses it again.
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::RemoveLike)],
            &ctx,
        );
        settle_note(&mut app, "Removed rating on your YouTube account.");
        assert_eq!(app.account_rating.liked_flag(), None);
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("1,234")
        );

        // Unrated -> Disliked: the like count is untouched.
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Dislike)],
            &ctx,
        );
        settle_note(&mut app, "Disliked on your YouTube account.");
        assert_eq!(app.account_rating.liked_flag(), Some(false));
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("1,234")
        );

        // Disliked -> Unrated (remove rating): the like count is untouched.
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::RemoveLike)],
            &ctx,
        );
        settle_note(&mut app, "Removed rating on your YouTube account.");
        assert_eq!(app.account_rating.liked_flag(), None);
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("1,234")
        );

        // Unrated -> Liked -> Disliked (a like replaced by a dislike): the
        // replaced like decrements the count.
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Like)],
            &ctx,
        );
        settle_note(&mut app, "Liked on your YouTube account.");
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Dislike)],
            &ctx,
        );
        settle_note(&mut app, "Disliked on your YouTube account.");
        assert_eq!(app.account_rating.liked_flag(), Some(false));
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("1,234")
        );

        // Exactly one request per transition.
        assert_eq!(mock.like_requests().len(), 6);

        // Abbreviated count texts are never fabricated into exact numbers.
        open_watch_with(
            &mut app,
            &ctx,
            OTHER_VID,
            Some(AccountRating::Unrated),
            "1.2M",
        );
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Like)],
            &ctx,
        );
        settle_note(&mut app, "Liked on your YouTube account.");
        assert_eq!(app.account_rating.liked_flag(), Some(true));
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("1.2M"),
            "an abbreviated count stays unchanged"
        );
        assert_eq!(mock.like_requests().len(), 7);
    }

    /// Verification area 5 — duplicate mutations and redundant targets are
    /// dropped locally: no double-increment of an already-liked video, no
    /// double-decrement of an unrated one, one request per settled user intent.
    #[test]
    fn fp46d_duplicate_and_redundant_mutations_are_dropped() {
        let ctx = egui::Context::default();
        let mock = RatingMutationMock::spawn(true);
        let mut app = mock.app();

        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Unrated), "500");

        // Rapid double click: the second Like is dropped while the first is
        // in flight (the settled result re-arms the control).
        app.apply_actions(
            vec![
                UiAction::AccountPerform(AccountActionKind::Like),
                UiAction::AccountPerform(AccountActionKind::Like),
            ],
            &ctx,
        );
        settle_note(&mut app, "Liked on your YouTube account.");
        assert_eq!(mock.like_requests().len(), 1);
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("501")
        );

        // A stray duplicate Like while the account already holds the liked
        // rating is dropped locally — no second request, no double increment.
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Like)],
            &ctx,
        );
        assert_eq!(
            app.account_rating.liked_flag(),
            Some(true),
            "the already-held rating stays"
        );
        assert!(!app.account_rating.has_pending());
        assert_eq!(mock.like_requests().len(), 1);
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("501")
        );

        // The selected Like button removes the rating (the UI sends
        // RemoveLike when the button is selected) — never a second Like.
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::RemoveLike)],
            &ctx,
        );
        assert_eq!(
            app.account_rating.liked_flag(),
            None,
            "selected state toggled off"
        );
        settle_note(&mut app, "Removed rating on your YouTube account.");
        assert_eq!(mock.like_requests().len(), 2);
        let requests = mock.like_requests().join("");
        assert!(requests.contains("like/removelike"), "{requests}");
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("500")
        );

        // An explicitly unrated video never issues a RemoveLike from the
        // rating controls (nothing to remove — no double-decrement).
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Unrated), "500");
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::RemoveLike)],
            &ctx,
        );
        assert!(!app.account_rating.has_pending(), "dropped with no request");
        assert_eq!(mock.like_requests().len(), 2);
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("500")
        );
    }

    /// Verification area 6 — a failed mutation reverts to the previously
    /// confirmed rating and never touches the displayed count.
    #[test]
    fn fp46d_failed_mutation_reverts_state_and_count() {
        let ctx = egui::Context::default();
        let mock = RatingMutationMock::spawn(false);
        let mut app = mock.app();

        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Unrated), "777");
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Like)],
            &ctx,
        );
        // Optimistic target while in flight, then the honest revert.
        assert_eq!(app.account_rating.liked_flag(), Some(true));
        assert!(
            wait_until(|| {
                tick(&mut app);
                !app.account_rating.has_pending()
            }),
            "the failed mutation must settle"
        );
        assert_eq!(
            app.account_rating.liked_flag(),
            None,
            "reverted to confirmed"
        );
        assert_eq!(app.account_rating.shown(), Some(AccountRating::Unrated));
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("777"),
            "the count never moves on failure"
        );
        assert_eq!(mock.like_requests().len(), 1);
        // The control is re-armed after the failure (a fresh action sends).
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Like)],
            &ctx,
        );
        assert!(app.account_rating.has_pending());
        assert_eq!(
            mock.like_requests().len(),
            1,
            "still one request until settle"
        );
    }

    /// Verification area 7 — navigation generations, account epochs and
    /// confirmed-mutation ordering guards: stale answers never overwrite fresher
    /// state.
    #[test]
    fn fp46d_stale_answers_never_overwrite_fresher_state() {
        let ctx = egui::Context::default();
        let mock = RatingMutationMock::spawn(true);
        let mut app = mock.app();

        // (a) A watch answer for a stale navigation generation is dropped.
        app.navigate(Route::Watch(VID.to_owned()), &ctx);
        let mut load = mock_watch(VID, "Stale gen");
        load.details.account_rating = Some(AccountRating::Liked);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen.wrapping_sub(1),
            video_id: VID.to_owned(),
            sub_seq: app.backend.account_sub_seq(),
            res: Ok(Box::new(load)),
        });
        app.drain_messages(&ctx);
        assert_eq!(app.account_rating.shown(), None, "stale generation dropped");

        // (b) A confirmed rating mutation outranks a watch answer fetched
        // before it (the per-video supersession guard).
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Unrated), "42");
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Like)],
            &ctx,
        );
        settle_note(&mut app, "Liked on your YouTube account.");
        // The late pre-mutation watch answer (same generation) must not
        // overwrite the confirmed Liked state.
        let mut stale_load = mock_watch(VID, "Late answer");
        stale_load.details.account_rating = Some(AccountRating::Unrated);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: VID.to_owned(),
            sub_seq: app.backend.account_sub_seq(),
            res: Ok(Box::new(stale_load)),
        });
        app.drain_messages(&ctx);
        assert_eq!(
            app.account_rating.liked_flag(),
            Some(true),
            "a pre-mutation answer never overwrites a confirmed mutation"
        );

        // (c) Navigating away resets the state; a late settled mutation for
        // the previous video never leaks onto the new one.
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Dislike)],
            &ctx,
        );
        assert!(app.account_rating.has_pending());
        app.navigate(Route::Watch(OTHER_VID.to_owned()), &ctx);
        assert_eq!(
            app.account_rating.shown(),
            None,
            "navigation resets the state"
        );
        assert!(!app.account_rating.has_pending());
        settle_note(&mut app, "Disliked on your YouTube account.");
        assert_eq!(
            app.account_rating.shown(),
            None,
            "the previous video's settled mutation never leaks onto the new one"
        );
        // The other video's watch answer applies cleanly again.
        let mut load = mock_watch(OTHER_VID, "Other watch");
        load.details.account_rating = Some(AccountRating::Liked);
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: OTHER_VID.to_owned(),
            sub_seq: app.backend.account_sub_seq(),
            res: Ok(Box::new(load)),
        });
        app.drain_messages(&ctx);
        assert_eq!(app.account_rating.liked_flag(), Some(true));

        // (d) Sign-out clears everything and a stale-epoch mutation result is
        // rejected outright.
        app.apply_actions(vec![UiAction::SignOut], &ctx);
        assert_eq!(app.account_rating.liked_flag(), None);
        app.backend.send_test(BgMessage::AccountActionDone {
            epoch: app.account_epoch.wrapping_sub(1),
            video_id: Some(OTHER_VID.to_owned()),
            action: AccountActionKind::Like,
            res: Ok(crate::api::AccountMutationOutcome::Applied),
        });
        app.drain_messages(&ctx);
        assert_eq!(app.account_rating.liked_flag(), None);
    }

    /// Verification area 8 — Shorts rating synchronization: a Short's watch
    /// response initializes the same shared state the Shorts player binds, and
    /// its transitions behave exactly like the Watch page's (the count the
    /// Shorts dock shows is the same `watch.details.likes` string).
    #[test]
    fn fp46d_shorts_rating_synchronization() {
        let ctx = egui::Context::default();
        let mock = RatingMutationMock::spawn(true);
        let mut app = mock.app();

        app.navigate(Route::Shorts(VID.to_owned()), &ctx);
        let mut load = mock_watch(VID, "FP4.6D Short");
        load.details.account_rating = Some(AccountRating::Liked);
        load.details.likes = "3,456".to_owned();
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: VID.to_owned(),
            sub_seq: app.backend.account_sub_seq(),
            res: Ok(Box::new(load)),
        });
        app.drain_messages(&ctx);
        assert_eq!(app.account_rating.liked_flag(), Some(true));
        assert_eq!(app.account_rating.shown(), Some(AccountRating::Liked));

        // Stepping to the next Short resets the shared rating state.
        app.navigate(Route::Shorts(OTHER_VID.to_owned()), &ctx);
        assert_eq!(app.account_rating.shown(), None);

        // A dislike on the Short replaces the previous rating and settles
        // through the same action path.
        let mut load = mock_watch(OTHER_VID, "Second Short");
        load.details.account_rating = Some(AccountRating::Liked);
        load.details.likes = "100".to_owned();
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: OTHER_VID.to_owned(),
            sub_seq: app.backend.account_sub_seq(),
            res: Ok(Box::new(load)),
        });
        app.drain_messages(&ctx);
        assert_eq!(app.account_rating.liked_flag(), Some(true));
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Dislike)],
            &ctx,
        );
        settle_note(&mut app, "Disliked on your YouTube account.");
        assert_eq!(app.account_rating.liked_flag(), Some(false));
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("99"),
            "the Shorts dock count carries the same honest delta"
        );
    }

    /// Verification area 9 — guest / private / local-profile isolation: no
    /// account means no verified rating (the buttons stay unselected and a
    /// stray action only reaches the honest Auth error); the anonymous
    /// video-meta cache never carries an authenticated rating (legacy rows
    /// deserialize `None`).
    #[test]
    fn fp46d_guest_private_and_cache_isolation() {
        let ctx = egui::Context::default();

        // Guest app: no account, no verified rating. A stray action only
        // reaches the honest Auth rejection — never visible rating state, and
        // no request leaves to the network.
        let mut app = YtApp::new_headless();
        assert!(!app.browsing_as_account());
        app.watch = Some(mock_watch(VID, "Guest watch"));
        app.apply_actions(
            vec![UiAction::AccountPerform(AccountActionKind::Like)],
            &ctx,
        );
        assert!(
            wait_until(|| {
                tick(&mut app);
                !app.account_rating.has_pending()
            }),
            "the guest action must settle with the honest Auth error"
        );
        assert_eq!(app.account_rating.liked_flag(), None);
        assert_eq!(app.account_rating.shown(), None);

        // Private sessions share the same anonymous contract: the parse
        // layer's `logged_in` gate (covered by the api regressions) is what
        // keeps anonymous answers out; a sign-out mid-video clears everything.
        let mut app = signed_in_headless();
        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Liked), "10");
        app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
        assert_eq!(
            app.account_rating.liked_flag(),
            None,
            "the account rating leaves with the account session"
        );

        // Local-profile browsing with the account connected stays anonymous
        // for ratings (an anonymous answer never initializes a rating).
        let mut app = signed_in_headless();
        app.browsing_identity = crate::app::identity::BrowsingIdentity::Local(1);
        open_watch_with(&mut app, &ctx, VID, None, "10");
        assert_eq!(app.account_rating.shown(), None);

        // The anonymous video-meta cache never carries a rating: a legacy
        // row (serialized before this field) deserializes as Unknown.
        let legacy = serde_json::json!({"title": "Cached", "channel_id": "UCmockchannel"});
        let details: crate::api::WatchDetails = serde_json::from_value(legacy).unwrap();
        assert_eq!(details.account_rating, None);
        let round = serde_json::to_string(&details).unwrap();
        let details: crate::api::WatchDetails = serde_json::from_str(&round).unwrap();
        assert_eq!(details.account_rating, None);
    }

    /// The Liked-videos removal flow (watch menu / list) drives the same
    /// state machine: the open video's rating settles and its count carries
    /// the honest delta.
    #[test]
    fn fp46d_liked_list_removal_settles_the_watch_state() {
        let ctx = egui::Context::default();
        let mock = RatingMutationMock::spawn(true);
        let mut app = mock.app();

        open_watch_with(&mut app, &ctx, VID, Some(AccountRating::Liked), "2,000");
        app.apply_actions(
            vec![UiAction::AccountRemoveFromLikedVideos {
                video_id: VID.to_owned(),
            }],
            &ctx,
        );
        assert!(app.account_rating.has_pending(), "optimistic removal");
        settle_note(&mut app, "Removed rating on your YouTube account.");
        assert_eq!(app.account_rating.liked_flag(), None);
        assert_eq!(app.account_rating.shown(), Some(AccountRating::Unrated));
        assert_eq!(
            app.watch.as_ref().map(|w| w.details.likes.as_str()),
            Some("1,999")
        );
        let requests = mock.like_requests().join("");
        assert!(requests.contains("like/removelike"), "{requests}");
    }
}

/// ---- FP4.5D.11A.1: mixed-content feed app-layer regressions ----
/// Deterministic fixtures only; no test claims live Windows verification.
mod fp45d11a1_mixed_feed_tests {
    use super::*;
    use crate::api::{BrowsePage, FeedEntry, FeedShelf, RemoteTarget, ShortsShelf};

    fn video_entry(id: &str) -> FeedEntry {
        FeedEntry::Video(crate::api::VideoCard {
            id: id.to_owned(),
            title: format!("Video {id}"),
            ..Default::default()
        })
    }

    fn shorts_shelf_entry(title: &str, ids: &[&str]) -> FeedEntry {
        FeedEntry::ShortsShelf(ShortsShelf {
            title: title.to_owned(),
            videos: ids
                .iter()
                .map(|id| crate::api::VideoCard {
                    id: (*id).to_owned(),
                    title: format!("Short {id}"),
                    is_short: true,
                    ..Default::default()
                })
                .collect(),
        })
    }

    /// One egui frame so queued `BgMessage`s are applied the same way the live
    /// runner applies them (same shape as the FP4.6C module's helper).
    fn tick(app: &mut YtApp) {
        let ctx = egui::Context::default();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 1200.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| app.draw_app(ui, None));
        out.textures_delta.clear();
    }

    /// Channel-route pages accumulate their typed ordered entries with the same
    /// dedup + bounds the Search route has used since FP4.5D.6B.1, and the legacy
    /// video projection keeps feeding the unchanged UI.
    #[test]
    fn channel_pages_accumulate_ordered_entries_with_dedup() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(
            Route::Remote(
                RemoteTarget::Channel("UC0123456789012345678901".into()),
                None,
            ),
            &ctx,
        );

        let mut first = BrowsePage {
            channel_id: Some("UC0123456789012345678901".into()),
            ..Default::default()
        };
        first.entries = vec![
            video_entry("aaaaaaaaaaa"),
            shorts_shelf_entry("Shorts", &["bbbbbbbbbb1", "bbbbbbbbbb2"]),
        ];
        first.videos = first
            .entries
            .iter()
            .filter_map(FeedEntry::video_card)
            .cloned()
            .collect();
        app.apply_discovery_page(first, false, 0);
        assert_eq!(app.discovery.page.entries.len(), 2);
        assert!(matches!(
            &app.discovery.page.entries[1],
            FeedEntry::ShortsShelf(s) if s.videos.len() == 2
        ));

        // Continuation: a duplicate of the shelf anchor plus one new video.
        let mut next = BrowsePage::default();
        next.entries = vec![
            shorts_shelf_entry("Shorts", &["bbbbbbbbbb1", "bbbbbbbbbb3"]),
            video_entry("ccccccccccc"),
        ];
        next.videos = next
            .entries
            .iter()
            .filter_map(FeedEntry::video_card)
            .cloned()
            .collect();
        app.apply_discovery_page(next, true, 0);
        let ids: Vec<String> = app
            .discovery
            .page
            .entries
            .iter()
            .map(FeedEntry::dedup_key)
            .collect();
        assert_eq!(ids.len(), 3, "stable identities dedup across pages");
        assert_eq!(ids[0], "v:aaaaaaaaaaa");
        assert!(ids[1].starts_with("s:"));
        assert_eq!(ids[2], "v:ccccccccccc");
        // The unchanged Channel UI keeps reading the legacy video list.
        assert!(!app.discovery.page.videos.is_empty());
    }

    /// The Search route keeps a flat row projection for the unchanged Search UI
    /// (shelves expanded to their leaves in order); `page.entries` stays typed.
    #[test]
    fn search_route_keeps_flat_projection_for_unchanged_ui() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Search("mixed".into()), &ctx);

        let page = BrowsePage {
            entries: vec![
                video_entry("aaaaaaaaaaa"),
                shorts_shelf_entry("Shorts", &["bbbbbbbbbb1", "bbbbbbbbbb2"]),
                video_entry("ccccccccccc"),
            ],
            ..BrowsePage::default()
        };
        app.apply_search_page(page, false);
        assert_eq!(app.discovery.page.entries.len(), 3);
        assert_eq!(
            app.discovery.search_flat.len(),
            4,
            "the shelf expands to its two leaf rows"
        );
        assert!(matches!(
            &app.discovery.search_flat[1],
            FeedEntry::Short(c) if c.id == "bbbbbbbbbb1"
        ));
        assert!(matches!(
            &app.discovery.search_flat[2],
            FeedEntry::Short(c) if c.id == "bbbbbbbbbb2"
        ));
        // The video-card projection includes individual shorts, as before.
        assert_eq!(
            app.search_cards
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["aaaaaaaaaaa", "bbbbbbbbbb1", "bbbbbbbbbb2", "ccccccccccc"]
        );
    }

    /// Watch related continuations append typed ordered entries (shelves included)
    /// alongside the legacy related list, de-duplicated by stable identity and
    /// never enqueuing the playing video.
    #[test]
    fn related_continuation_appends_ordered_entries() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
        let mut load = mock_watch("aqz-KE-bpKQ", "Initial");
        load.details.related_entries = vec![video_entry("aaaaaaaaaaa")];
        load.details.related = load
            .details
            .related_entries
            .iter()
            .filter_map(FeedEntry::video_card)
            .cloned()
            .collect();
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: "aqz-KE-bpKQ".into(),
            sub_seq: 0,
            res: Ok(Box::new(load)),
        });
        tick(&mut app);

        let related_page_entries = vec![
            video_entry("aaaaaaaaaaa"), // duplicate -> dropped
            shorts_shelf_entry("Shorts", &["bbbbbbbbbb1"]),
            video_entry("aqz-KE-bpKQ"), // the playing video -> dropped
            video_entry("ccccccccccc"),
        ];
        let related_page = BrowsePage {
            entries: related_page_entries,
            ..BrowsePage::default()
        };
        app.backend.send_test(BgMessage::Related {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            token: "related-tok".into(),
            result: Ok(related_page),
        });
        tick(&mut app);

        let watch = app.watch.as_ref().expect("watch loaded");
        assert_eq!(watch.details.related_entries.len(), 3);
        assert!(
            matches!(&watch.details.related_entries[0], FeedEntry::Video(c) if c.id == "aaaaaaaaaaa")
        );
        assert!(
            matches!(&watch.details.related_entries[1], FeedEntry::ShortsShelf(s) if s.videos.len() == 1)
        );
        assert!(
            matches!(&watch.details.related_entries[2], FeedEntry::Video(c) if c.id == "ccccccccccc")
        );
    }

    /// A generic shelf keeps its title and leaf order for the frontend handoff.
    #[test]
    fn generic_shelves_carry_titles_and_leaf_order() {
        let page = BrowsePage {
            entries: vec![FeedEntry::Shelf(FeedShelf {
                title: "Holiday shelf".into(),
                entries: vec![video_entry("aaaaaaaaaaa"), video_entry("bbbbbbbbbbb")],
            })],
            ..BrowsePage::default()
        };
        assert_eq!(page.entries.len(), 1);
        let FeedEntry::Shelf(shelf) = &page.entries[0] else {
            panic!("shelf entry");
        };
        assert_eq!(shelf.title, "Holiday shelf");
        assert_eq!(shelf.entries.len(), 2);
    }

    #[test]
    fn failed_account_sub_mutation_opens_channel_in_browser() {
        let mut app = YtApp::new_headless();
        let ctx = egui::Context::default();
        let cid = "UC1234567890123456789012";
        app.account_subs.confirm(cid, false);
        app.account_subs.mark_pending(cid, true);
        app.backend.send_test(BgMessage::AccountActionDone {
            epoch: app.account_epoch,
            video_id: None,
            action: crate::api::AccountActionKind::SubscribeChannel(cid.to_owned()),
            res: Err(crate::error::AppError::Network("failed".into())),
        });
        let mut out = ctx.run_ui(egui::RawInput::default(), |_ui| {
            app.drain_messages(&ctx);
        });
        out.textures_delta.clear();
        assert_eq!(app.account_subs.shown(cid), Some(false));
        assert!(
            app.status_note
                .as_deref()
                .is_some_and(|n| n.contains("opened channel in browser")),
            "expected browser fallback note, got {:?}",
            app.status_note
        );
        let expected_url = format!("https://www.youtube.com/channel/{cid}");
        assert!(
            out.platform_output.commands.iter().any(|cmd| matches!(
                cmd,
                egui::OutputCommand::OpenUrl(open) if open.url == expected_url
            )),
            "expected OpenUrl({expected_url}), got {:?}",
            out.platform_output.commands
        );
    }

    #[test]
    fn deferred_channel_about_updates_matching_channel_only() {
        let mut app = YtApp::new_headless();
        let ctx = egui::Context::default();
        let cid = "UC1234567890123456789012";
        app.discovery.page.channel_id = Some(cid.to_owned());
        app.discovery.page.about = None;

        // Mismatched channel id is ignored.
        app.backend.send_test(BgMessage::ChannelAbout {
            epoch: app.account_epoch,
            channel_id: "UC9999999999999999999999".to_owned(),
            about: crate::api::ChannelAbout {
                video_count: "1 video".to_owned(),
                ..Default::default()
            },
        });
        app.drain_messages(&ctx);
        assert!(app.discovery.page.about.is_none());

        // Matching channel id & epoch populates About.
        app.backend.send_test(BgMessage::ChannelAbout {
            epoch: app.account_epoch,
            channel_id: cid.to_owned(),
            about: crate::api::ChannelAbout {
                video_count: "42 videos".to_owned(),
                ..Default::default()
            },
        });
        app.drain_messages(&ctx);
        assert_eq!(
            app.discovery
                .page
                .about
                .as_ref()
                .map(|a| a.video_count.as_str()),
            Some("42 videos")
        );
    }

    #[test]
    fn fp45d11a2a_home_infinite_scroll_dedups_tokens_and_pauses_on_failure() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.open_discovery(Route::Feed(BrowseTab::Home), &ctx);
        app.loading_list = false;

        let first = BrowsePage {
            entries: vec![video_entry("aaaaaaaaaaa")],
            videos: vec![VideoCard {
                id: "aaaaaaaaaaa".into(),
                title: "First".into(),
                ..Default::default()
            }],
            continuation: Some("home-tok-1".into()),
            ..BrowsePage::default()
        };
        app.apply_discovery_page(first, false, 0);

        // Trigger auto-pagination once: marks token in-flight and prevents duplicate calls.
        app.load_next_browse_page(&ctx);
        assert!(app.loading_list);
        assert_eq!(app.discovery.in_flight.as_deref(), Some("home-tok-1"));
        app.load_next_browse_page(&ctx);
        assert_eq!(app.discovery.in_flight.as_deref(), Some("home-tok-1"));

        // Failed append records failed_continuation and preserves existing items.
        app.backend.send_test(BgMessage::Discovery {
            epoch: app.account_epoch,
            gen_id: app.list_gen,
            append: true,
            sub_seq: 0,
            result: Err(crate::error::AppError::Network("timeout".into())),
        });
        app.drain_messages(&ctx);
        assert_eq!(
            app.discovery.failed_continuation.as_deref(),
            Some("home-tok-1")
        );
        assert_eq!(app.discovery.page.entries.len(), 1);
        assert!(!app.loading_list);

        // Subsequent automatic call with same failed token is blocked.
        app.load_next_browse_page(&ctx);
        assert!(!app.loading_list);
        assert!(app.discovery.in_flight.is_none());

        // Fresh token succeeds and marks previous consumed token deduplicated.
        app.discovery.failed_continuation = None;
        app.load_next_browse_page(&ctx);
        assert_eq!(app.discovery.in_flight.as_deref(), Some("home-tok-1"));
        let next = BrowsePage {
            entries: vec![
                video_entry("aaaaaaaaaaa"),
                shorts_shelf_entry("Shorts", &["bbbbbbbbbb1", "bbbbbbbbbb2"]),
            ],
            continuation: Some("home-tok-1".into()), // loops back -> cleared!
            ..BrowsePage::default()
        };
        app.apply_discovery_page(next, true, 0);
        assert_eq!(app.discovery.page.entries.len(), 2);
        assert!(
            app.discovery.page.continuation.is_none(),
            "already-consumed continuation token must stop pagination"
        );
    }

    #[test]
    fn fp45d11a2a_home_chip_selection_preserves_chips_and_refreshes_entries() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Feed(BrowseTab::Home), &ctx);
        let initial = BrowsePage {
            entries: vec![video_entry("aaaaaaaaaaa")],
            topic_chips: vec![
                crate::api::ChipOption {
                    title: "All".into(),
                    selected: true,
                    continuation: Some("chip-all".into()),
                    browse_params: None,
                    search_params: None,
                },
                crate::api::ChipOption {
                    title: "Music".into(),
                    selected: false,
                    continuation: Some("chip-music".into()),
                    browse_params: None,
                    search_params: None,
                },
            ],
            ..BrowsePage::default()
        };
        app.apply_discovery_page(initial, false, 0);

        let music_chip = app.discovery.page.topic_chips[1].clone();
        app.apply_discovery_chip(music_chip, &ctx);
        assert!(app.loading_list);
        assert!(app.discovery.page.topic_chips[1].selected);
        assert!(!app.discovery.page.topic_chips[0].selected);

        // Fragment reload without topic_chips must preserve existing chip bar & selection.
        let fragment = BrowsePage {
            entries: vec![video_entry("ccccccccccc")],
            ..BrowsePage::default()
        };
        app.apply_discovery_page(fragment, false, 0);
        assert_eq!(app.discovery.page.topic_chips.len(), 2);
        assert!(app.discovery.page.topic_chips[1].selected);
        assert!(matches!(
            &app.discovery.page.entries[0],
            FeedEntry::Video(c) if c.id == "ccccccccccc"
        ));
    }

    #[test]
    fn fp45d11a2a_home_shorts_click_collects_ordered_shelf_context() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Feed(BrowseTab::Home), &ctx);
        let page = BrowsePage {
            entries: vec![
                video_entry("aaaaaaaaaaa"),
                shorts_shelf_entry("Shorts", &["bbbbbbbbbb1", "bbbbbbbbbb2"]),
                FeedEntry::Short(VideoCard {
                    id: "bbbbbbbbbb3".into(),
                    title: "Loose Short".into(),
                    is_short: true,
                    ..Default::default()
                }),
            ],
            ..BrowsePage::default()
        };
        app.apply_discovery_page(page, false, 0);
        app.apply_actions(vec![UiAction::OpenWatch("bbbbbbbbbb2".into())], &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("bbbbbbbbbb2".into()));
        let ids: Vec<&str> = app.shorts.context.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["bbbbbbbbbb1", "bbbbbbbbbb2", "bbbbbbbbbb3"]);
    }

    #[test]
    fn fp45d11a2a_home_draw_omits_legacy_clutter_even_with_history_and_local_subs() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Feed(BrowseTab::Home), &ctx);
        app.loading_list = false;
        app.lib.auto_resume = true;
        app.lib.history_items.push(crate::storage::HistoryEntry {
            video_id: "hist0000001".into(),
            channel_id: String::new(),
            title: "Resume Me".into(),
            channel_name: String::new(),
            thumb_url: String::new(),
            duration_secs: 120.0,
            position_secs: 45.0,
            progress: 0.375,
            completed: false,
            last_watched_at: 1,
            watch_count: 1,
        });
        app.lib.sub_feed.push(crate::storage::SubFeedItem {
            video_id: "sub00000001".into(),
            channel_id: "UC0123456789012345678901".into(),
            title: "Local Upload".into(),
            channel_name: "Local Chan".into(),
            meta: String::new(),
            duration: String::new(),
            thumb_url: String::new(),
            discovered_at: 1,
        });
        let page = BrowsePage {
            entries: vec![video_entry("home0000001")],
            links: vec![crate::api::DiscoveryLink {
                title: "Legacy Link".into(),
                target: RemoteTarget::Playlist("PL_LEGACY".into()),
                owner: String::new(),
                video_count: String::new(),
                thumb_url: String::new(),
            }],
            continuation: Some("more-tok".into()),
            ..BrowsePage::default()
        };
        app.apply_discovery_page(page, false, 0);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                ..Default::default()
            },
            |ui| app.draw_app(ui, None),
        );
        out.textures_delta.clear();
        let labels: Vec<String> = out
            .platform_output
            .accesskit_update
            .as_ref()
            .map(|u| {
                u.nodes
                    .iter()
                    .filter_map(|(_, n)| n.label().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        assert!(!labels.iter().any(|l| l.contains("Continue Watching")));
        // Ignore the renamed sidebar item ("Local Subscriptions · On this device");
        // assert no Home-feed clutter shelf or heading emits "Local Subscriptions".
        assert!(!labels.iter().any(|l| {
            l.contains("Local Subscriptions") && l != "Local Subscriptions · On this device"
        }));
        assert!(!labels.iter().any(|l| l.contains("Channels and playlists")));
        assert!(!labels.iter().any(|l| l == "Load more"));
        assert!(!labels.iter().any(|l| l == "Legacy Link"));
    }

    #[test]
    fn fp45d11a2b_search_shorts_click_collects_ordered_shelf_context() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        let route = Route::Search("shorts test".into());
        app.history = vec![route.clone()];
        app.hist_idx = 0;
        app.open_discovery(route, &ctx);
        let page = BrowsePage {
            entries: vec![
                video_entry("normal00001"),
                shorts_shelf_entry("Shorts", &["short_a0001", "short_a0002"]),
                FeedEntry::Short(VideoCard {
                    id: "short_b0003".into(),
                    title: "Loose Short".into(),
                    is_short: true,
                    ..Default::default()
                }),
            ],
            ..BrowsePage::default()
        };
        app.apply_search_page(page, false);
        app.apply_actions(vec![UiAction::OpenWatch("short_a0002".into())], &ctx);
        assert!(matches!(app.current_route(), Route::Shorts(id) if id == "short_a0002"));
        assert_eq!(
            app.shorts
                .context
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["short_a0001", "short_a0002", "short_b0003"]
        );
    }

    #[test]
    fn fp45d11a2b_search_continuation_appends_dedups_and_omits_collapsed_links() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        let route = Route::Search("rust".into());
        app.history = vec![route.clone()];
        app.hist_idx = 0;
        app.open_discovery(route, &ctx);
        let page1 = BrowsePage {
            entries: vec![
                video_entry("search_v001"),
                shorts_shelf_entry("Shorts", &["search_s001", "search_s002"]),
            ],
            continuation: Some("tok_page2".into()),
            ..BrowsePage::default()
        };
        app.apply_search_page(page1, false);
        app.discovery.in_flight = Some("tok_page2".into());
        let page2 = BrowsePage {
            entries: vec![
                // Duplicate video and duplicate shelf must be skipped.
                video_entry("search_v001"),
                shorts_shelf_entry("Shorts", &["search_s001", "search_s002"]),
                video_entry("search_v002"),
            ],
            continuation: None,
            ..BrowsePage::default()
        };
        app.apply_search_page(page2, true);
        app.loading_list = false;
        assert_eq!(app.discovery.page.entries.len(), 3);
        assert!(matches!(
            &app.discovery.page.entries[0],
            FeedEntry::Video(c) if c.id == "search_v001"
        ));
        assert!(matches!(
            &app.discovery.page.entries[1],
            FeedEntry::ShortsShelf(_)
        ));
        assert!(matches!(
            &app.discovery.page.entries[2],
            FeedEntry::Video(c) if c.id == "search_v002"
        ));

        fn run_settled_frame(ctx: &egui::Context, app: &mut YtApp) -> egui::FullOutput {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
            let mut o0 = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(0.0),
                    ..Default::default()
                },
                |ui| app.draw_app(ui, None),
            );
            o0.textures_delta.clear();
            let mut o1 = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(1.0),
                    ..Default::default()
                },
                |ui| app.draw_app(ui, None),
            );
            o1.textures_delta.clear();
            o1
        }
        fn has_text(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
            fn visit(shape: &egui::Shape, needle: &str) -> bool {
                match shape {
                    egui::Shape::Text(t) => t.galley.job.text.contains(needle),
                    egui::Shape::Vec(vs) => vs.iter().any(|s| visit(s, needle)),
                    _ => false,
                }
            }
            shapes.iter().any(|cs| visit(&cs.shape, needle))
        }

        let out = run_settled_frame(&ctx, &mut app);
        let labels: Vec<String> = out
            .platform_output
            .accesskit_update
            .as_ref()
            .map(|u| {
                u.nodes
                    .iter()
                    .filter_map(|(_, n)| n.label().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        assert!(has_text(&out.shapes, "Search: rust"));
        assert!(!labels.iter().any(|l| l.contains("Channels and playlists")));
    }

    #[test]
    fn fp45d11a2b_search_legacy_card_fallback_renders_when_entries_empty() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        let route = Route::Search("offline".into());
        app.history = vec![route.clone()];
        app.hist_idx = 0;
        app.open_discovery(route, &ctx);
        app.loading_list = false;
        app.discovery.page.entries.clear();
        app.search_cards = vec![VideoCard {
            id: "legacy_0001".into(),
            title: "Legacy Cached Result".into(),
            channel: "Archive".into(),
            meta: "10K views".into(),
            duration: "4:00".into(),
            ..Default::default()
        }];
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut o0 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.0),
                ..Default::default()
            },
            |ui| app.draw_app(ui, None),
        );
        o0.textures_delta.clear();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| app.draw_app(ui, None),
        );
        out.textures_delta.clear();
        fn visit(shape: &egui::Shape, needle: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.job.text.contains(needle),
                egui::Shape::Vec(vs) => vs.iter().any(|s| visit(s, needle)),
                _ => false,
            }
        }
        let found = out
            .shapes
            .iter()
            .any(|cs| visit(&cs.shape, "Legacy Cached Result"));
        assert!(found);
    }

    #[test]
    fn fp45d11a2c_channel_shorts_context_collects_from_entries() {
        let mut app = YtApp::new_headless();
        let route = Route::Remote(crate::api::RemoteTarget::Channel("UC_CH_CTX".into()), None);
        app.history = vec![route.clone()];
        app.hist_idx = 0;
        let short = |id: &str| VideoCard {
            id: id.into(),
            title: format!("Short {id}"),
            is_short: true,
            ..Default::default()
        };
        app.discovery.page.entries = vec![
            FeedEntry::Video(VideoCard {
                id: "normal_v".into(),
                ..Default::default()
            }),
            FeedEntry::ShortsShelf(crate::api::ShortsShelf {
                title: "Shorts".into(),
                videos: vec![short("s1"), short("s2")],
            }),
            FeedEntry::Shelf(crate::api::FeedShelf {
                title: "More".into(),
                entries: vec![FeedEntry::Short(short("s3"))],
            }),
        ];
        let ctx_list = app
            .collect_shorts_context("s2")
            .expect("expected channel shorts context");
        let ids: Vec<&str> = ctx_list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["s1", "s2", "s3"]);
        assert!(app.collect_shorts_context("normal_v").is_none());
    }

    #[test]
    fn fp45d11a2c_channel_sort_chip_clears_entries() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        let route = Route::Remote(crate::api::RemoteTarget::Channel("UC_CH_SORT".into()), None);
        app.history = vec![route.clone()];
        app.hist_idx = 0;
        app.discovery.page.entries = vec![FeedEntry::Video(VideoCard {
            id: "old_vid".into(),
            ..Default::default()
        })];
        app.discovery.page.topic_chips = vec![
            crate::api::ChipOption {
                title: "Latest".into(),
                selected: true,
                continuation: Some("tok-latest".into()),
                browse_params: None,
                search_params: None,
            },
            crate::api::ChipOption {
                title: "Popular".into(),
                selected: false,
                continuation: Some("tok-popular".into()),
                browse_params: None,
                search_params: None,
            },
        ];
        let popular = app.discovery.page.topic_chips[1].clone();
        app.apply_discovery_chip(popular, &ctx);
        assert!(app.discovery.page.entries.is_empty());
        assert!(app.discovery.page.topic_chips[1].selected);
        assert!(app.loading_list);
    }

    #[test]
    fn fp45d11a2d_watch_collect_shorts_context_uses_related_entries() {
        let mut app = YtApp::new_headless();
        let route = Route::Watch("main_vid".into());
        app.history = vec![route];
        app.hist_idx = 0;
        let mut load = mock_watch("main_vid", "Main");
        load.details.related_entries = vec![
            FeedEntry::Video(VideoCard {
                id: "rel_v1".into(),
                ..Default::default()
            }),
            FeedEntry::ShortsShelf(crate::api::ShortsShelf {
                title: "Shorts".into(),
                videos: vec![
                    VideoCard {
                        id: "w_sh1".into(),
                        is_short: true,
                        ..Default::default()
                    },
                    VideoCard {
                        id: "w_sh2".into(),
                        is_short: true,
                        ..Default::default()
                    },
                ],
            }),
            FeedEntry::Short(VideoCard {
                id: "w_sh3".into(),
                is_short: true,
                ..Default::default()
            }),
        ];
        app.watch = Some(load);
        let ctx_list = app
            .collect_shorts_context("w_sh2")
            .expect("expected watch shorts context");
        let ids: Vec<&str> = ctx_list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["w_sh1", "w_sh2", "w_sh3"]);
        assert!(app.collect_shorts_context("rel_v1").is_none());
    }

    #[test]
    fn fp45d11a2d_watch_skips_initial_comments_fetch_when_collapsed() {
        let ctx = egui::Context::default();
        ctx.data_mut(|d| d.insert_temp(crate::ui::watch_comments_collapsed_id(), true));
        let mut app = YtApp::new_headless();
        app.navigate(Route::Watch("collapsed_vid".into()), &ctx);
        let mut load = mock_watch("collapsed_vid", "Collapsed");
        load.details.comments_token = Some("cmt-tok-1".into());
        app.backend.send_test(BgMessage::Watch {
            epoch: app.account_epoch,
            gen_id: app.watch_gen,
            video_id: "collapsed_vid".into(),
            sub_seq: 0,
            res: Ok(Box::new(load)),
        });
        app.drain_messages(&ctx);
        assert!(
            !app.loading_comments,
            "initial comments fetch must not start while collapsed"
        );
        assert_eq!(app.comments_token.as_deref(), Some("cmt-tok-1"));
    }

    // ---- FP4.7-TaskB: sidebar discovery category mixed-feed backend verification ----
    //
    // Music, Gaming, Live, Podcasts and Subscriptions browse through the same
    // `discover_feed` parse as Home/Channel (FP4.5D.11A.1); these tests verify
    // the backend keeps typed ordered entries for every category route: live
    // loads, continuation appends (dedup + order), route-snapshot restore, and
    // the documented offline card-only cache fallback.

    fn mixed_category_page() -> BrowsePage {
        let entries = vec![
            video_entry("aaaaaaaaaaa"),
            shorts_shelf_entry("Shorts", &["bbbbbbbbbb1", "bbbbbbbbbb2"]),
            FeedEntry::Playlist(crate::api::DiscoveryLink {
                title: "Playlist C".into(),
                target: RemoteTarget::Playlist("PLcccccccc1".into()),
                owner: "Owner".into(),
                video_count: "12 videos".into(),
                thumb_url: String::new(),
            }),
            FeedEntry::Mix(crate::api::DiscoveryLink {
                title: "Mix D".into(),
                target: RemoteTarget::Playlist("RDdddddddd1".into()),
                owner: "Owner".into(),
                video_count: "50 videos".into(),
                thumb_url: String::new(),
            }),
            FeedEntry::Shelf(FeedShelf {
                title: "Featured channels".into(),
                entries: vec![FeedEntry::Channel(crate::api::DiscoveryLink {
                    title: "Channel E".into(),
                    target: RemoteTarget::Channel("UC0123456789012345678901".into()),
                    owner: "Owner".into(),
                    video_count: String::new(),
                    thumb_url: String::new(),
                })],
            }),
        ];
        // Mirror the real API projection: the legacy card list includes the
        // shelf leaves (individual shorts) in document order.
        let videos = vec![
            crate::api::VideoCard {
                id: "aaaaaaaaaaa".into(),
                title: "Video aaaaaaaaaaa".into(),
                ..Default::default()
            },
            crate::api::VideoCard {
                id: "bbbbbbbbbb1".into(),
                title: "Short bbbbbbbbbb1".into(),
                is_short: true,
                ..Default::default()
            },
            crate::api::VideoCard {
                id: "bbbbbbbbbb2".into(),
                title: "Short bbbbbbbbbb2".into(),
                is_short: true,
                ..Default::default()
            },
        ];
        BrowsePage {
            entries,
            videos,
            ..BrowsePage::default()
        }
    }

    /// Every sidebar category route keeps the typed ordered mixed entries the
    /// upstream response produced — nothing is discarded for being requested by
    /// a category feed — and the legacy card projection keeps feeding the
    /// unchanged UI.
    #[test]
    fn category_feed_tabs_preserve_mixed_entries_and_order() {
        let ctx = egui::Context::default();
        let tabs = [
            crate::backend::BrowseTab::Music,
            crate::backend::BrowseTab::Gaming,
            crate::backend::BrowseTab::Live,
            crate::backend::BrowseTab::Podcasts,
            crate::backend::BrowseTab::Subscriptions,
        ];
        for tab in tabs {
            let mut app = YtApp::new_headless();
            app.navigate(Route::Feed(tab), &ctx);
            app.apply_discovery_page(mixed_category_page(), false, 0);
            let entries = &app.discovery.page.entries;
            assert_eq!(entries.len(), 5, "{tab:?}: nothing dropped");
            assert!(
                matches!(&entries[0], FeedEntry::Video(c) if c.id == "aaaaaaaaaaa"),
                "{tab:?}: first entry stays the video"
            );
            assert!(
                matches!(&entries[1], FeedEntry::ShortsShelf(s)
                    if s.title == "Shorts" && s.videos.len() == 2),
                "{tab:?}: shorts shelf boundary preserved"
            );
            assert!(
                matches!(&entries[2], FeedEntry::Playlist(l)
                    if l.title == "Playlist C"),
                "{tab:?}: playlist preserved"
            );
            assert!(
                matches!(&entries[3], FeedEntry::Mix(l) if l.title == "Mix D"),
                "{tab:?}: mix preserved"
            );
            assert!(
                matches!(&entries[4], FeedEntry::Shelf(s)
                    if s.title == "Featured channels"
                        && matches!(&s.entries[0], FeedEntry::Channel(_))),
                "{tab:?}: generic shelf with channel leaf preserved"
            );
            // The legacy card projection still feeds the unchanged category UI.
            assert_eq!(app.feed_cards.len(), 3, "{tab:?}: video cards projected");
            assert!(app.discovery.loaded);
        }
    }

    /// Category-feed continuations accumulate in upstream order with stable
    /// identity dedup — the same guarantees Home/Search/Channel already have.
    #[test]
    fn category_feed_continuations_accumulate_dedup_in_order() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Feed(crate::backend::BrowseTab::Gaming), &ctx);
        app.apply_discovery_page(mixed_category_page(), false, 0);

        // Page 2 repeats the shelf anchor (dedup) and adds a new video + a
        // second, separate shorts shelf.
        let mut next = BrowsePage::default();
        next.entries = vec![
            shorts_shelf_entry("Shorts", &["bbbbbbbbbb1", "bbbbbbbbbb3"]),
            video_entry("eeeeeeeeeee"),
        ];
        next.videos = next
            .entries
            .iter()
            .filter_map(FeedEntry::video_card)
            .cloned()
            .collect();
        app.apply_discovery_page(next, true, 0);

        let keys: Vec<String> = app
            .discovery
            .page
            .entries
            .iter()
            .map(FeedEntry::dedup_key)
            .collect();
        assert_eq!(
            keys.len(),
            6,
            "dedup by stable identity, bounded order kept"
        );
        assert_eq!(keys[0], "v:aaaaaaaaaaa");
        assert!(keys[1].starts_with("s:bbbbbbbbbb1"));
        assert_eq!(keys[5], "v:eeeeeeeeeee");
    }

    /// Navigating away and back (route snapshot) restores the category's typed
    /// entries exactly, so the mixed renderer gets the same data on Back.
    #[test]
    fn category_feed_snapshot_restores_mixed_entries() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Feed(crate::backend::BrowseTab::Music), &ctx);
        app.apply_discovery_page(mixed_category_page(), false, 0);
        assert_eq!(app.discovery.page.entries.len(), 5);

        app.navigate(Route::Feed(crate::backend::BrowseTab::Home), &ctx);
        assert!(
            app.discovery.page.entries.is_empty(),
            "switching tabs resets the previous category's entries"
        );
        app.navigate(Route::Feed(crate::backend::BrowseTab::Music), &ctx);
        let restored = &app.discovery.page.entries;
        assert_eq!(restored.len(), 5, "snapshot replay restores typed entries");
        assert!(matches!(&restored[1], FeedEntry::ShortsShelf(s) if s.videos.len() == 2));
        assert!(matches!(&restored[4], FeedEntry::Shelf(s) if s.title == "Featured channels"));
        assert!(
            app.discovery.loaded,
            "restored route is marked loaded (no refetch)"
        );
    }

    /// Offline feed cache rows are card-only by design: `FeedCached` populates
    /// the legacy card list while the typed entries stay empty, exactly the
    /// shape the Home mixed renderer already falls back from (legacy grid).
    #[test]
    fn category_feed_cached_cards_do_not_contaminate_entries() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Feed(crate::backend::BrowseTab::Music), &ctx);

        let cached_cards = vec![crate::api::VideoCard {
            id: "aaaaaaaaaaa".into(),
            title: "Cached video".into(),
            ..Default::default()
        }];
        app.backend.send_test(BgMessage::FeedCached {
            epoch: app.account_epoch,
            gen_id: app.list_gen,
            tab: crate::backend::BrowseTab::Music,
            cards: cached_cards,
            is_stale: true,
        });
        app.drain_messages(&ctx);

        assert_eq!(app.feed_cards.len(), 1);
        assert_eq!(app.feed_cards[0].id, "aaaaaaaaaaa");
        assert!(
            app.discovery.page.entries.is_empty(),
            "cache rows are card-only; the mixed renderer falls back to legacy cards"
        );
        assert!(
            app.lib.offline_notice.is_some(),
            "stale cache load shows the offline notice"
        );
    }

    // ---- FP4.5D.11A.2E: sidebar categories consume the Home mixed renderer ----

    /// Music/Gaming/Live/Podcasts share the automatic pagination guards: a bottom
    /// proximity `LoadMoreBrowse` arms one in-flight request, a failed append latches
    /// `failed_continuation` and blocks automatic retries, and only the explicit
    /// `RetryBrowse` action clears the latch and re-arms the token once.
    #[test]
    fn category_feed_auto_pagination_guards_and_explicit_retry() {
        let ctx = egui::Context::default();
        for tab in [
            BrowseTab::Music,
            BrowseTab::Gaming,
            BrowseTab::Live,
            BrowseTab::Podcasts,
        ] {
            let mut app = YtApp::new_headless();
            app.navigate(Route::Feed(tab), &ctx);
            app.loading_list = false;
            app.apply_discovery_page(
                BrowsePage {
                    continuation: Some("cat-tok-1".into()),
                    ..mixed_category_page()
                },
                false,
                0,
            );

            // Auto-proximity action arms the request; duplicates are ignored in flight.
            app.apply_actions(vec![UiAction::LoadMoreBrowse], &ctx);
            assert!(app.loading_list, "{tab:?}");
            assert_eq!(
                app.discovery.in_flight.as_deref(),
                Some("cat-tok-1"),
                "{tab:?}"
            );
            app.apply_actions(vec![UiAction::LoadMoreBrowse], &ctx);
            assert_eq!(
                app.discovery.in_flight.as_deref(),
                Some("cat-tok-1"),
                "{tab:?}"
            );

            // Failed append records the latch, keeps items, and blocks automatic retries.
            app.backend.send_test(BgMessage::Discovery {
                epoch: app.account_epoch,
                gen_id: app.list_gen,
                append: true,
                sub_seq: 0,
                result: Err(AppError::Network("timeout".into())),
            });
            app.drain_messages(&ctx);
            assert_eq!(
                app.discovery.failed_continuation.as_deref(),
                Some("cat-tok-1"),
                "{tab:?}: failed token latched"
            );
            assert_eq!(
                app.discovery.page.entries.len(),
                5,
                "{tab:?}: existing items preserved"
            );
            assert!(!app.loading_list, "{tab:?}");
            app.apply_actions(vec![UiAction::LoadMoreBrowse], &ctx);
            assert!(!app.loading_list, "{tab:?}: automatic retry blocked");
            assert!(app.discovery.in_flight.is_none(), "{tab:?}");

            // Explicit Retry clears the latch and re-arms the same token once.
            app.apply_actions(vec![UiAction::RetryBrowse], &ctx);
            assert!(app.discovery.failed_continuation.is_none(), "{tab:?}");
            assert!(app.loading_list, "{tab:?}");
            assert_eq!(
                app.discovery.in_flight.as_deref(),
                Some("cat-tok-1"),
                "{tab:?}"
            );
            app.apply_actions(vec![UiAction::LoadMoreBrowse], &ctx);
            assert_eq!(
                app.discovery.in_flight.as_deref(),
                Some("cat-tok-1"),
                "{tab:?}: duplicate while retrying ignored"
            );

            // Successful append dedups + consumes the token; a looped token is cleared.
            let next = BrowsePage {
                entries: vec![
                    video_entry("aaaaaaaaaaa"),
                    shorts_shelf_entry("Shorts", &["bbbbbbbbbb1"]),
                    video_entry("eeeeeeeeeee"),
                ],
                continuation: Some("cat-tok-1".into()),
                ..BrowsePage::default()
            };
            app.backend.send_test(BgMessage::Discovery {
                epoch: app.account_epoch,
                gen_id: app.list_gen,
                append: true,
                sub_seq: 0,
                result: Ok(next),
            });
            app.drain_messages(&ctx);
            let keys: Vec<String> = app
                .discovery
                .page
                .entries
                .iter()
                .map(FeedEntry::dedup_key)
                .collect();
            assert_eq!(keys.len(), 6, "{tab:?}: dedup + append in order");
            assert_eq!(keys[0], "v:aaaaaaaaaaa");
            assert!(keys[1].starts_with("s:bbbbbbbbbb1"));
            assert_eq!(keys[5], "v:eeeeeeeeeee");
            assert!(
                app.discovery.page.continuation.is_none(),
                "{tab:?}: consumed/repeated token stops pagination"
            );
            app.apply_actions(vec![UiAction::LoadMoreBrowse], &ctx);
            assert!(!app.loading_list, "{tab:?}");
        }
    }

    /// Category chip selection updates the bar and surviving fragment responses keep
    /// the existing chips (and selected state) while replacing entries freshly.
    #[test]
    fn category_feed_chip_selection_and_fragment_preserve_chips() {
        let ctx = egui::Context::default();
        for tab in [
            BrowseTab::Music,
            BrowseTab::Gaming,
            BrowseTab::Live,
            BrowseTab::Podcasts,
        ] {
            let mut app = YtApp::new_headless();
            app.navigate(Route::Feed(tab), &ctx);
            let initial = BrowsePage {
                entries: vec![video_entry("aaaaaaaaaaa")],
                topic_chips: vec![
                    crate::api::ChipOption {
                        title: "All".into(),
                        selected: true,
                        continuation: Some("chip-all".into()),
                        browse_params: None,
                        search_params: None,
                    },
                    crate::api::ChipOption {
                        title: "Trending".into(),
                        selected: false,
                        continuation: Some("chip-trending".into()),
                        browse_params: None,
                        search_params: None,
                    },
                ],
                ..BrowsePage::default()
            };
            app.apply_discovery_page(initial, false, 0);

            let chip = app.discovery.page.topic_chips[1].clone();
            app.apply_discovery_chip(chip, &ctx);
            assert!(app.loading_list, "{tab:?}");
            assert!(app.discovery.page.topic_chips[1].selected, "{tab:?}");
            assert!(!app.discovery.page.topic_chips[0].selected, "{tab:?}");

            // Chip continuation fragment without chips/title keeps bar + selection.
            app.loading_list = false;
            let fragment = BrowsePage {
                entries: vec![video_entry("ccccccccccc")],
                ..BrowsePage::default()
            };
            app.apply_discovery_page(fragment, false, 0);
            assert_eq!(app.discovery.page.topic_chips.len(), 2, "{tab:?}");
            assert!(app.discovery.page.topic_chips[1].selected, "{tab:?}");
            assert_eq!(app.discovery.page.entries.len(), 1, "{tab:?}");
            assert!(matches!(
                &app.discovery.page.entries[0],
                FeedEntry::Video(c) if c.id == "ccccccccccc"
            ));
        }
    }

    /// Runner dispatch: the four category routes draw the Home mixed renderer
    /// (chips, video, Shorts shelf, Playlist/Mix, Channel, titled shelf) without
    /// the legacy `browse_controls` Load More / collapsible links; when typed
    /// entries are absent (offline card-only cache) the legacy card grid renders.
    #[test]
    fn category_feed_runner_draws_mixed_entries_and_cached_card_fallback() {
        fn labels(out: &egui::FullOutput) -> Vec<String> {
            out.platform_output
                .accesskit_update
                .as_ref()
                .map(|u| {
                    u.nodes
                        .iter()
                        .filter_map(|(_, n)| n.label().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        }
        fn has_text(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
            fn visit(shape: &egui::Shape, needle: &str) -> bool {
                match shape {
                    egui::Shape::Text(t) => t.galley.job.text.contains(needle),
                    egui::Shape::Vec(vs) => vs.iter().any(|s| visit(s, needle)),
                    _ => false,
                }
            }
            shapes.iter().any(|cs| visit(&cs.shape, needle))
        }
        fn draw_settled(
            ctx: &egui::Context,
            app: &mut YtApp,
            t0: f64,
            t1: f64,
        ) -> egui::FullOutput {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 1800.0));
            let mut o0 = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(t0),
                    ..Default::default()
                },
                |ui| app.draw_app(ui, None),
            );
            o0.textures_delta.clear();
            let mut o1 = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(t1),
                    ..Default::default()
                },
                |ui| app.draw_app(ui, None),
            );
            o1.textures_delta.clear();
            o1
        }

        for tab in [
            BrowseTab::Music,
            BrowseTab::Gaming,
            BrowseTab::Live,
            BrowseTab::Podcasts,
        ] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut app = YtApp::new_headless();
            app.navigate(Route::Feed(tab), &ctx);
            app.loading_list = false;
            let mut page = mixed_category_page();
            page.topic_chips = vec![
                crate::api::ChipOption {
                    title: "All".into(),
                    selected: true,
                    continuation: Some("chip-all".into()),
                    browse_params: None,
                    search_params: None,
                },
                crate::api::ChipOption {
                    title: "Live now".into(),
                    selected: false,
                    continuation: Some("chip-live".into()),
                    browse_params: None,
                    search_params: None,
                },
            ];
            page.links = vec![crate::api::DiscoveryLink {
                title: "Legacy Link Should Not Appear".into(),
                target: RemoteTarget::Playlist("PL_LEGACY".into()),
                owner: String::new(),
                video_count: String::new(),
                thumb_url: String::new(),
            }];
            app.apply_discovery_page(page, false, 0);

            let out = draw_settled(&ctx, &mut app, 1.0, 2.0);
            let feed_labels = labels(&out);
            for expected in [
                "All",
                "Live now",
                "Video aaaaaaaaaaa",
                "Short bbbbbbbbbb1",
                "Playlist C",
                "Mix D",
                "Channel E",
            ] {
                assert!(
                    feed_labels.iter().any(|l| l == expected),
                    "{tab:?}: missing {expected:?}; labels={feed_labels:?}"
                );
            }
            for heading in ["Shorts", "Featured channels"] {
                assert!(
                    has_text(&out.shapes, heading),
                    "{tab:?}: missing rendered heading {heading:?}"
                );
            }
            assert!(
                !feed_labels
                    .iter()
                    .any(|l| l == "Load More" || l == "Load more"),
                "{tab:?}: manual Load More must be gone; labels={feed_labels:?}"
            );
            assert!(
                !feed_labels.iter().any(|l| l == "Channels and Playlists"),
                "{tab:?}: legacy collapsible links must be gone"
            );
            assert!(
                !feed_labels
                    .iter()
                    .any(|l| l == "Legacy Link Should Not Appear"),
                "{tab:?}"
            );

            // Offline cache shape: card-only feed_cards with empty typed entries.
            app.discovery.page.entries.clear();
            app.discovery.page.topic_chips.clear();
            app.discovery.page.continuation = None;
            app.discovery.page.links.clear();
            app.feed_cards = vec![VideoCard {
                id: "cached00001".into(),
                title: "Cached category video".into(),
                ..Default::default()
            }];
            app.lib.offline_notice = Some("Showing cached feed while checking for updates.".into());
            let out = draw_settled(&ctx, &mut app, 3.0, 4.0);
            let fallback_labels = labels(&out);
            assert!(
                fallback_labels.iter().any(|l| l == "Cached category video"),
                "{tab:?}: cached card fallback missing; labels={fallback_labels:?}"
            );
            assert!(
                has_text(
                    &out.shapes,
                    "Showing cached feed while checking for updates."
                ),
                "{tab:?}: offline note missing"
            );
            assert!(
                !fallback_labels
                    .iter()
                    .any(|l| l == "Load More" || l == "Load more"),
                "{tab:?}: legacy fallback keeps automatic pagination footer only"
            );
        }
    }

    /// Category scroll restoration rides the route snapshot (Back/Forward) and the
    /// per-category salted renderer id, keeping each category's offset separate.
    #[test]
    fn category_feed_snapshot_restores_scroll_and_entries_on_back_forward() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.navigate(Route::Feed(BrowseTab::Music), &ctx);
        app.loading_list = false;
        let tall_music = BrowsePage {
            entries: (0..40)
                .map(|i| video_entry(&format!("music{i:05}")))
                .collect(),
            ..BrowsePage::default()
        };
        app.apply_discovery_page(tall_music, false, 0);
        app.discovery.scroll_y = 250.0;

        app.navigate(Route::Feed(BrowseTab::Gaming), &ctx);
        assert!(
            app.discovery.page.entries.is_empty(),
            "switching categories resets to the new route's page"
        );
        app.loading_list = false;
        let tall_gaming = BrowsePage {
            entries: (0..40)
                .map(|i| video_entry(&format!("gamin{i:05}")))
                .collect(),
            ..BrowsePage::default()
        };
        app.apply_discovery_page(tall_gaming, false, 0);
        app.discovery.scroll_y = 80.0;

        // Back to Music: typed entries and its scroll offset replay.
        app.go_back(&ctx);
        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Music));
        assert_eq!(app.discovery.page.entries.len(), 40);
        assert!(matches!(
            &app.discovery.page.entries[0],
            FeedEntry::Video(c) if c.id == "music00000"
        ));
        assert_eq!(app.discovery.pending_scroll_y, Some(250.0));
        tick(&mut app);
        assert!(
            (app.discovery.scroll_y - 250.0).abs() < 1.0,
            "Music scroll offset restored through the mixed renderer, got {}",
            app.discovery.scroll_y
        );

        // Forward to Gaming: its own entries and scroll offset replay too.
        app.go_forward(&ctx);
        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Gaming));
        assert_eq!(app.discovery.page.entries.len(), 40);
        assert!(matches!(
            &app.discovery.page.entries[0],
            FeedEntry::Video(c) if c.id == "gamin00000"
        ));
        assert_eq!(app.discovery.pending_scroll_y, Some(80.0));
        tick(&mut app);
        assert!(
            (app.discovery.scroll_y - 80.0).abs() < 1.0,
            "Gaming scroll offset restored through the mixed renderer, got {}",
            app.discovery.scroll_y
        );
    }
}

// ---------------------------------------------------------------------------
// Signed-out Home Feed — Part A: guest Home foundation + content region
// ---------------------------------------------------------------------------

use super::guest_home::{GuestHomeState, GuestSignal};

/// Seeds a fresh profile-1 library DB with `history_rows` watch-history rows
/// and `subs` local subscriptions (all under profile 1, unless `profile_id`
/// overrides), then boots a headless app with real storage on it.
fn guest_app_with_seeds(tag: &str, history_rows: usize, subs: usize, profile_id: i64) -> YtApp {
    use crate::storage::{StoragePaths, schema};

    let dir = TestStorageDir::new(tag);
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    {
        let tx = db.unchecked_transaction().unwrap();
        for i in 0..history_rows {
            tx.execute(
                "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    profile_id,
                    format!("vidhist{i:06}"),
                    format!("Video {i}"),
                    i as i64
                ],
            )
            .unwrap();
        }
        for i in 0..subs {
            tx.execute(
                "INSERT INTO subscriptions (profile_id, channel_id, channel_name, subscribed_at, last_checked_at)
                 VALUES (?1, ?2, ?3, ?4, 0)",
                rusqlite::params![profile_id, format!("UC{:022}", i), format!("Channel {i:02}"), i as i64],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    drop(db);

    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);
    // Fire the production probe path (open_discovery would on route activation)
    // and pump the reply so the guest signals are known.
    probe_guest_signals(&mut app);
    app
}

/// Drives the production `probe_guest_home_signals` path and pumps the
/// storage reply until the live answers arrive (bounded wait).
fn probe_guest_signals(app: &mut YtApp) {
    app.probe_guest_home_signals();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while (app.lib.guest_history_empty.is_none() || app.lib.guest_subs_empty.is_none())
        && std::time::Instant::now() < deadline
    {
        app.drain_storage_for_test();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        app.lib.guest_history_empty.is_some() && app.lib.guest_subs_empty.is_some(),
        "guest probe answers did not arrive (err={:?})",
        app.error
    );
}

#[test]
fn guest_home_states_cover_all_four_local_signal_combinations() {
    // No local history and no local subscriptions.
    let app = guest_app_with_seeds("guest-none", 0, 0, 1);
    assert_eq!(
        app.guest_home_signals(),
        super::guest_home::GuestHomeSignals {
            history: GuestSignal::Empty,
            subscriptions: GuestSignal::Empty,
        }
    );
    assert_eq!(app.guest_home_state(), GuestHomeState::NoLocalSignals);

    // Local history only.
    let app = guest_app_with_seeds("guest-hist", 3, 0, 1);
    assert_eq!(app.guest_home_state(), GuestHomeState::HistoryOnly);

    // Local subscriptions only.
    let app = guest_app_with_seeds("guest-subs", 0, 2, 1);
    assert_eq!(app.guest_home_state(), GuestHomeState::SubscriptionsOnly);

    // Both available.
    let app = guest_app_with_seeds("guest-both", 3, 2, 1);
    assert_eq!(
        app.guest_home_state(),
        GuestHomeState::HistoryAndSubscriptions
    );
}

#[test]
fn guest_home_signals_are_profile_scoped() {
    // Another profile's history must never leak into the active profile's
    // guest state: profile 2 is fully populated while active profile 1 stays
    // genuinely empty.
    let app = guest_app_with_seeds("guest-isolated", 0, 0, 2);
    assert_eq!(app.guest_home_state(), GuestHomeState::NoLocalSignals);
    assert_eq!(app.lib.active_profile_id, 1, "profile 1 stays active");
}

#[test]
fn guest_home_signals_stay_unavailable_while_loading_or_without_storage_or_private() {
    // No storage worker at all: never an empty signal.
    let app = YtApp::new_headless();
    assert_eq!(app.guest_home_state(), GuestHomeState::NeedsSignals);

    // Storage attached but the snapshot has not been consumed yet: still
    // NeedsSignals (loading is not emptiness).
    let dir = TestStorageDir::new("guest-loading");
    let app = YtApp::new_headless_with_storage(&dir.0);
    assert_eq!(app.guest_home_state(), GuestHomeState::NeedsSignals);

    // Private sessions never claim profile data as guest signals.
    let mut app = guest_app_with_seeds("guest-private", 3, 2, 1);
    assert_eq!(
        app.guest_home_state(),
        GuestHomeState::HistoryAndSubscriptions
    );
    app.lib.private_mode = true;
    assert_eq!(app.guest_home_state(), GuestHomeState::NeedsSignals);
    // A route opened while private behaves the same.
    app.lib.private_mode = false;
    app.lib.private_route = true;
    assert_eq!(app.guest_home_state(), GuestHomeState::NeedsSignals);
}

#[test]
fn guest_home_disabled_history_is_not_a_genuinely_empty_history() {
    // Rows exist, but the user disabled history recording: the signal must be
    // Unavailable, never Empty — and with subscriptions present the state
    // degrades to NeedsSignals rather than SubscriptionsOnly.
    let mut app = guest_app_with_seeds("guest-disabled-hist", 4, 2, 1);
    app.lib.record_watch_history = false;
    assert_eq!(app.guest_home_signals().history, GuestSignal::Unavailable);
    assert_eq!(app.guest_home_state(), GuestHomeState::NeedsSignals);
}

#[test]
fn guest_home_empty_requires_a_settled_empty_public_home_and_no_local_signals() {
    let ctx = egui::Context::default();

    // Brand-new profile: both local sources genuinely empty.
    let mut app = guest_app_with_seeds("guest-welcome", 0, 0, 1);
    assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
    // Before the public response settles, the welcome state must not show.
    assert!(!app.discovery.loaded);
    assert!(!app.guest_home_empty());

    // A failed public Home fetch is a network error, not an empty Home.
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Err(AppError::Network("home unreachable".into())),
    });
    app.drain_messages(&ctx);
    assert!(app.error.is_some());
    assert!(!app.guest_home_empty());

    // A settled, successful, empty public response on a signal-less profile
    // is the explicit empty Home state for the future welcome screen.
    app.error = None;
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage::default()),
    });
    app.drain_messages(&ctx);
    assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
    assert!(app.discovery.loaded);
    assert!(!app.loading_list);
    assert!(app.guest_home_empty());

    // While a reload is in flight the welcome state must not flash.
    app.loading_list = true;
    assert!(!app.guest_home_empty());
    app.loading_list = false;

    // Signed-out Home Feed Part B1: with no local signals, a public response
    // with cards is NOT applied — no unrelated generic recommendations are
    // populated for the signal-less guest; the explicit empty Home state owns
    // the content region (the future welcome screen).
    let card = VideoCard {
        id: "5C_HPTJg5ek".into(),
        title: "Rust in 100 Seconds".into(),
        ..Default::default()
    };
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage {
            videos: vec![card],
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.feed_cards.len(), 0, "generic public cards stay out");
    assert!(app.discovery.loaded, "the public response still settles");
    assert!(!app.loading_list);
    assert!(app.guest_home_empty(), "the empty Home state is exposed");

    // Local signals present: the personalized guest feed owns the Home
    // content — the public cards are discarded while the guest build is in
    // flight, and the welcome state never shows for it.
    let mut app = guest_app_with_seeds("guest-hist-welcome", 2, 0, 1);
    assert_eq!(app.guest_home_state(), GuestHomeState::HistoryOnly);
    // The probe answer already started a guest build with the (stubbed)
    // related source pending.
    assert!(app.guest_feed.fetch.is_some());
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage::default()),
    });
    app.drain_messages(&ctx);
    assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
    assert!(app.feed_cards.is_empty());
    assert!(!app.guest_home_empty());
}

#[test]
fn signed_in_home_stays_on_home_without_the_guest_empty_state() {
    let ctx = egui::Context::default();
    // A signed-in session with an empty public Home response: signed-in Home
    // behaviour is unchanged (stays on Home, no guest states apply).
    let mut app = guest_app_with_seeds("signed-in-home", 0, 0, 1);
    let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@alice".into()));
    app.account_epoch = app.backend.api.set_account(Some(sess));
    // Browsing identities: signed-in library/mutation regressions browse
    // as the account (the loopback mock answers the credentialed paths).
    app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
    // Browsing identities: the signed-in Home browses as the account — the
    // identity a real sign-in selects.
    app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
    assert!(app.backend.api.account().is_some());

    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage::default()),
    });
    app.drain_messages(&ctx);
    assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));
    assert!(app.feed_cards.is_empty());
    assert!(!app.guest_home_empty());
}

#[test]
fn headless_backend_content_region_defaults_to_safe_fallback() {
    // The headless constructors intentionally leave the InnerTube client on
    // the safe US fallback so tests stay deterministic regardless of the
    // sandbox locale; YtApp::new applies the resolved region at startup.
    let app = YtApp::new_headless();
    assert_eq!(app.backend.api.content_region(), "US");
    assert_eq!(
        crate::api::resolve_region(None, None),
        crate::api::FALLBACK_REGION
    );
    assert_eq!(
        crate::api::resolve_region(Some("IN"), Some("DE")),
        "IN",
        "validated manual override wins over the detected system country"
    );
    assert_eq!(
        crate::api::resolve_region(Some("XX"), Some("DE")),
        "DE",
        "an invalid override falls back to the detected region"
    );
}

// ---------------------------------------------------------------------------
// Signed-out Home Feed — Part B1: the personalized guest Home feed
// ---------------------------------------------------------------------------

use super::guest_feed::GuestSubsPhase;

/// Pumps the guest flow's storage answers and backend messages for a bounded
/// time (the in-process storage worker answers within microseconds; the bound
/// only protects against a stuck worker).
fn pump_guest(app: &mut YtApp, msecs: u64) {
    let ctx = egui::Context::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(msecs);
    while std::time::Instant::now() < deadline {
        app.drain_storage_for_test();
        app.drain_messages(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The applied guest feed's video-like ids, top-level, in render order.
fn guest_feed_entry_ids(app: &YtApp) -> Vec<String> {
    app.feed_cards.iter().map(|c| c.id.clone()).collect()
}

/// A plain video FeedEntry with an 11-char id and the given channel.
fn gvid(id: &str, channel: &str) -> FeedEntry {
    FeedEntry::Video(VideoCard {
        id: id.into(),
        title: format!("Video {id}"),
        channel: channel.into(),
        channel_id: format!("UC{channel}"),
        ..Default::default()
    })
}

/// Seeds `history` watch-history rows (and `subs` subscriptions) for the given
/// profile, creating the profile row if needed, then boots a headless app and
/// drives the production probe path until the guest signals are known.
fn guest_b1_app(tag: &str, history: usize, subs: usize, profile_id: i64) -> YtApp {
    use crate::storage::{StoragePaths, schema};

    let dir = TestStorageDir::new(tag);
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    {
        let tx = db.unchecked_transaction().unwrap();
        tx.execute(
            "INSERT OR IGNORE INTO profiles (name, created_at, updated_at) VALUES (?1, ?2, ?3)",
            rusqlite::params!["Extra", 1700000000_i64, 1700000000_i64],
        )
        .unwrap();
        for i in 0..history {
            tx.execute(
                "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    profile_id,
                    format!("seedhist{i:06}"),
                    format!("Watched {i}"),
                    1000 + i as i64
                ],
            )
            .unwrap();
        }
        for i in 0..subs {
            tx.execute(
                "INSERT INTO subscriptions (profile_id, channel_id, channel_name, subscribed_at, last_checked_at)
                 VALUES (?1, ?2, ?3, ?4, 0)",
                rusqlite::params![profile_id, format!("UC{:022}", i), format!("Sub {i:02}"), i as i64],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    drop(db);

    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);
    probe_guest_signals(&mut app);
    // Consume the guest-feed storage answers triggered by the probe (the
    // transports are stubbed, so the build then waits on injected messages).
    pump_guest(&mut app, 250);
    app
}

/// Sends a related-source answer through the real guarded message path. The
/// per-seed entry lists are wrapped into genuine-page answers with no
/// continuation (pagination tests inject continuations separately).
fn send_guest_related(app: &YtApp, result: Result<Vec<Vec<FeedEntry>>, AppError>) {
    let result = result.map(|pages| {
        pages
            .into_iter()
            .map(|entries| crate::api::GuestRelatedPage {
                entries,
                continuation: None,
            })
            .collect()
    });
    app.backend.send_test(BgMessage::GuestRelated {
        epoch: app.account_epoch,
        guest_gen: app.guest_feed.request_gen,
        profile_epoch: app.lib.profile_epoch,
        result,
    });
}

/// B2: sends a related-continuation answer through the real guarded message
/// path (the genuine upstream token the next page would carry).
fn send_guest_related_continuation(
    app: &YtApp,
    entries: Vec<FeedEntry>,
    continuation: Option<&str>,
) {
    app.backend.send_test(BgMessage::GuestRelatedContinuation {
        epoch: app.account_epoch,
        guest_gen: app.guest_feed.request_gen,
        profile_epoch: app.lib.profile_epoch,
        result: Ok(crate::api::GuestRelatedPage {
            entries,
            continuation: continuation.map(str::to_owned),
        }),
    });
}

/// Activates the Home discovery owner the way the production route boot
/// does (the headless constructor skips `activate_route`), so the Home
/// pagination entry (`load_next_browse_page`) accepts the route.
fn open_home_for_pagination(app: &mut YtApp) {
    app.discovery.owner = Some(Route::Feed(BrowseTab::Home));
}

/// The seeded guest subscription channel id for index `i` (24-char UC id).
fn guest_sub_channel(i: usize) -> String {
    format!("UC{:022}", i)
}

/// Drives the (stubbed) guest channel refresh to completion with the given
/// per-channel outcomes, then finishes it like the backend would. Each entry
/// is `(channel, Ok(upload video id))` or `(channel, Err(()))`.
fn finish_guest_sub_refresh(app: &mut YtApp, channel_results: &[(&str, Result<&str, ()>)]) {
    let epoch = app.account_epoch;
    let profile_epoch = app.lib.profile_epoch;
    for (channel_id, outcome) in channel_results {
        let items = match outcome {
            Ok(upload_id) => Ok(vec![VideoCard {
                id: (*upload_id).into(),
                title: format!("Upload from {channel_id}"),
                channel: "Sub".into(),
                channel_id: (*channel_id).into(),
                ..Default::default()
            }]),
            Err(()) => Err(AppError::Network("channel unreachable".into())),
        };
        app.backend.send_test(BgMessage::SubChannelRefreshed {
            epoch,
            profile_epoch,
            channel_id: (*channel_id).into(),
            avatar_url: None,
            items,
        });
    }
    app.backend
        .send_test(BgMessage::SubscriptionRefreshFinished(profile_epoch));
}

#[test]
fn guest_feed_source_selection_covers_all_four_combinations() {
    // (1) No local history or subscriptions: nothing is fetched and no generic
    // recommendations are populated — the explicit empty Home state owns the
    // content region.
    let app = guest_b1_app("b1-none", 0, 0, 1);
    assert_eq!(app.guest_home_state(), GuestHomeState::NoLocalSignals);
    assert!(app.guest_feed.fetch.is_none());
    assert!(app.guest_feed.applied_state.is_none());

    // (2) Local history only: the related source is selected (bounded recent
    // seeds pending on the stubbed transport), no subscription source.
    let app = guest_b1_app("b1-hist", 10, 0, 1);
    assert_eq!(app.guest_home_state(), GuestHomeState::HistoryOnly);
    let fetch = app
        .guest_feed
        .fetch
        .as_ref()
        .expect("history starts a build");
    let related = fetch.related.as_ref().expect("related source selected");
    assert!(
        related
            .pending_seeds
            .as_ref()
            .is_some_and(|s| !s.is_empty()),
        "seeds are pending the (stubbed) related transport"
    );
    assert!(
        fetch.subs.is_none(),
        "no subscription source without subscriptions"
    );
    // The seed budget is bounded to the four most recent watched videos
    // (most recently watched first; B2 raises the initial batch to four —
    // one watch-page metadata request per seed, still one batch).
    let seeds = related.pending_seeds.as_ref().unwrap().clone();
    assert_eq!(seeds.len(), 4, "the initial seed set is bounded");
    assert_eq!(
        seeds,
        vec![
            "seedhist000009".to_owned(),
            "seedhist000008".to_owned(),
            "seedhist000007".to_owned(),
            "seedhist000006".to_owned(),
        ],
        "recency is the seed ordering"
    );
    assert!(!app.lib.sub_refreshing, "no channel refresh fires");

    // (3) Local subscriptions only: the subscription source is selected and
    // the bounded channel refresh is triggered through the existing
    // subscription-feed functionality; no related source.
    let app = guest_b1_app("b1-subs", 0, 2, 1);
    assert_eq!(app.guest_home_state(), GuestHomeState::SubscriptionsOnly);
    let fetch = app.guest_feed.fetch.as_ref().expect("subs start a build");
    assert!(fetch.related.is_none(), "no related source without history");
    let subs = fetch.subs.as_ref().expect("subs source selected");
    assert_eq!(subs.phase, GuestSubsPhase::Refreshing);
    assert_eq!(
        subs.refresh_channels.len(),
        2,
        "the bounded refresh covers the subs"
    );
    assert!(
        app.lib.sub_refreshing,
        "the existing refresh path was triggered"
    );

    // (4) Both available: both sources are selected in one build.
    let app = guest_b1_app("b1-both", 3, 2, 1);
    assert_eq!(
        app.guest_home_state(),
        GuestHomeState::HistoryAndSubscriptions
    );
    let fetch = app.guest_feed.fetch.as_ref().expect("both start a build");
    assert!(fetch.related.is_some());
    assert!(fetch.subs.is_some());
}

#[test]
fn guest_feed_history_only_applies_related_recommendations() {
    let ctx = egui::Context::default();
    let mut app = guest_b1_app("b1-hist-apply", 3, 0, 1);

    // The public Home response is discarded while the guest build is in flight.
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage {
            videos: vec![VideoCard {
                id: "generic00001".into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert!(
        app.feed_cards.iter().all(|c| c.id != "generic00001"),
        "unrelated generic recommendations are not populated"
    );
    assert!(app.loading_list, "the loading surface stays while building");

    // The genuine related answer (per seed, upstream order) settles the feed:
    // watched videos are filtered, shelves keep their boundaries, the mixed
    // entries land on the Home surfaces, and no continuation is carried.
    send_guest_related(
        &app,
        Ok(vec![
            vec![
                gvid("rel00000001", "chan1"),
                gvid("seedhist000002", "chan1"), // already watched -> filtered
                FeedEntry::ShortsShelf(crate::api::ShortsShelf {
                    title: "Shorts".into(),
                    videos: vec![VideoCard {
                        id: "short0000001".into(),
                        is_short: true,
                        ..Default::default()
                    }],
                }),
            ],
            vec![gvid("rel00000001", "chan1")], // duplicate -> deduped
            vec![gvid("rel00000002", "chan2")],
        ]),
    );
    app.drain_messages(&ctx);

    assert!(app.guest_feed.fetch.is_none(), "the build settled");
    assert_eq!(
        app.guest_feed.applied_state,
        Some(GuestHomeState::HistoryOnly)
    );
    assert!(app.discovery.loaded);
    assert!(!app.loading_list);
    assert!(app.error.is_none());
    assert!(
        app.discovery.page.continuation.is_none(),
        "no guest pagination"
    );
    // Entries: video, shorts shelf, video (watched + duplicate removed).
    let entries = &app.discovery.page.entries;
    assert_eq!(
        entries.len(),
        3,
        "watched and duplicate entries are removed"
    );
    assert!(matches!(&entries[0], FeedEntry::Video(c) if c.id == "rel00000001"));
    assert!(matches!(entries[1], FeedEntry::ShortsShelf(_)));
    assert!(matches!(&entries[2], FeedEntry::Video(c) if c.id == "rel00000002"));
    // The legacy card projection carries the top-level video-like entries.
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001", "rel00000002"]);
    // The welcome state never shows while local signals exist.
    assert!(!app.guest_home_empty());

    // A late public response cannot overwrite the applied guest feed.
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage {
            videos: vec![VideoCard {
                id: "generic00002".into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert!(app.feed_cards.iter().all(|c| c.id != "generic00002"));
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001", "rel00000002"]);
}

#[test]
fn guest_feed_subscriptions_only_uses_cached_rows_and_refresh() {
    let mut app = guest_b1_app("b1-subs-apply", 0, 2, 1);
    let ch0 = guest_sub_channel(0);
    let ch1 = guest_sub_channel(1);

    // No cached rows yet: the build waits for the (stubbed) refresh. The
    // initial rows read answered with the two cached channels to re-check.
    {
        let fetch = app.guest_feed.fetch.as_ref().expect("subs build active");
        let subs = fetch.subs.as_ref().unwrap();
        assert_eq!(subs.phase, GuestSubsPhase::Refreshing);
        assert!(subs.rows.is_empty());
    }

    // Drive the existing refresh flow: one channel answers with a fresh
    // upload, the other fails; the refresh finishes and the build re-reads
    // the rows the successful channel stored.
    finish_guest_sub_refresh(
        &mut app,
        &[(ch0.as_str(), Ok("subupload0001")), (ch1.as_str(), Err(()))],
    );
    pump_guest(&mut app, 400);

    assert!(app.guest_feed.fetch.is_none(), "the build settled");
    assert_eq!(
        app.guest_feed.applied_state,
        Some(GuestHomeState::SubscriptionsOnly)
    );
    // The successful channel's upload is the feed; the failed channel
    // contributed nothing but did not empty the profile (one channel ok).
    let ids = guest_feed_entry_ids(&app);
    assert_eq!(
        ids,
        ["subupload0001"],
        "fresh uploads from the refreshed channel"
    );
    assert!(
        app.error.is_none(),
        "partial refresh failure is not an error when content exists"
    );
    assert!(!app.guest_home_empty());
}

#[test]
fn guest_feed_combines_related_and_subs_balanced() {
    let mut app = guest_b1_app("b1-both-apply", 3, 2, 1);

    // Related source: two entries from distinct channels (seed 1), one entry
    // (seed 2).
    send_guest_related(
        &app,
        Ok(vec![
            vec![gvid("rel00000001", "chana"), gvid("rel00000002", "chanb")],
            vec![gvid("rel00000003", "chanc")],
        ]),
    );
    // Subs source: one fresh upload from a fourth channel.
    finish_guest_sub_refresh(
        &mut app,
        &[(guest_sub_channel(0).as_str(), Ok("subupload0002"))],
    );
    pump_guest(&mut app, 400);

    assert!(app.guest_feed.fetch.is_none(), "the combined build settled");
    assert_eq!(
        app.guest_feed.applied_state,
        Some(GuestHomeState::HistoryAndSubscriptions)
    );
    // Balanced interleave: related, upload, related, related.
    assert_eq!(
        guest_feed_entry_ids(&app),
        ["rel00000001", "subupload0002", "rel00000002", "rel00000003"]
    );
    // The mixed frontend surfaces both carry the combined feed.
    assert_eq!(app.discovery.page.entries.len(), 4);
    assert_eq!(app.feed_cards.len(), 4);
}

#[test]
fn guest_feed_rejects_stale_answers_after_account_profile_or_route_changes() {
    let ctx = egui::Context::default();

    // A stale guest generation (abandoned build) is rejected.
    let mut app = guest_b1_app("b1-stale-gen", 3, 0, 1);
    let stale_gen = app.guest_feed.request_gen;
    app.cancel_guest_feed_fetch(); // route re-activation semantics
    let new_gen = app.guest_feed.request_gen;
    assert_ne!(stale_gen, new_gen);
    app.backend.send_test(BgMessage::GuestRelated {
        epoch: app.account_epoch,
        guest_gen: stale_gen,
        profile_epoch: app.lib.profile_epoch,
        result: Ok(vec![crate::api::GuestRelatedPage {
            entries: vec![gvid("rel00000001", "chan1")],
            continuation: None,
        }]),
    });
    app.drain_messages(&ctx);
    assert!(
        app.feed_cards.is_empty(),
        "the abandoned generation's answer is dropped"
    );
    assert!(app.guest_feed.fetch.is_none());

    // A profile switch rejects the old profile's answers (epoch + reset).
    let mut app = guest_b1_app("b1-stale-profile", 3, 0, 1);
    let old_gen = app.guest_feed.request_gen;
    let old_profile_epoch = app.lib.profile_epoch;
    app.switch_profile(2);
    app.drain_messages(&ctx);
    assert!(
        app.guest_feed.fetch.is_none(),
        "the profile switch reset the build"
    );
    assert!(app.guest_feed.applied_state.is_none());
    app.backend.send_test(BgMessage::GuestRelated {
        epoch: app.account_epoch,
        guest_gen: old_gen,
        profile_epoch: old_profile_epoch,
        result: Ok(vec![crate::api::GuestRelatedPage {
            entries: vec![gvid("rel00000001", "chan1")],
            continuation: None,
        }]),
    });
    app.drain_messages(&ctx);
    assert!(
        app.feed_cards.is_empty(),
        "the old profile's answer is rejected"
    );

    // A sign-in rejects the signed-out guest answers (account epoch bump).
    let mut app = guest_b1_app("b1-stale-account", 3, 0, 1);
    let old_epoch = app.account_epoch;
    let old_gen = app.guest_feed.request_gen;
    let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@alice".into()));
    app.account_epoch = app.backend.api.set_account(Some(sess));
    // Browsing identities: signed-in library/mutation regressions browse
    // as the account (the loopback mock answers the credentialed paths).
    app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
    app.backend.send_test(BgMessage::GuestRelated {
        epoch: old_epoch,
        guest_gen: old_gen,
        profile_epoch: app.lib.profile_epoch,
        result: Ok(vec![crate::api::GuestRelatedPage {
            entries: vec![gvid("rel00000001", "chan1")],
            continuation: None,
        }]),
    });
    app.drain_messages(&ctx);
    assert!(
        app.feed_cards.is_empty(),
        "the pre-sign-in answer is rejected"
    );

    // Leaving Home rejects answers that arrive for another route.
    let mut app = guest_b1_app("b1-stale-route", 3, 0, 1);
    let current_gen = app.guest_feed.request_gen;
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::GuestRelated {
        epoch: app.account_epoch,
        guest_gen: current_gen,
        profile_epoch: app.lib.profile_epoch,
        result: Ok(vec![crate::api::GuestRelatedPage {
            entries: vec![gvid("rel00000001", "chan1")],
            continuation: None,
        }]),
    });
    app.drain_messages(&ctx);
    assert!(app.feed_cards.is_empty(), "the off-Home answer is rejected");
}

#[test]
fn guest_feed_private_mode_never_fetches_or_applies_local_data() {
    let ctx = egui::Context::default();

    // A private session never starts a build (signals stay unavailable).
    let mut app = guest_b1_app("b1-private-idle", 3, 2, 1);
    app.lib.private_mode = true;
    app.maybe_start_guest_feed(&ctx);
    // The build that started before the toggle is canceled by hand here only
    // because the test toggles private mid-session; production always starts
    // from a clean route activation.
    app.cancel_guest_feed_fetch();
    app.lib.guest_history_empty = None;
    app.lib.guest_subs_empty = None;
    app.maybe_start_guest_feed(&ctx);
    assert!(app.guest_feed.fetch.is_none());
    assert_eq!(app.guest_home_state(), GuestHomeState::NeedsSignals);

    // A build in flight when the session turns private is never applied.
    let mut app = guest_b1_app("b1-private-mid", 3, 0, 1);
    assert!(app.guest_feed.fetch.is_some());
    app.lib.private_mode = true;
    send_guest_related(&app, Ok(vec![vec![gvid("rel00000001", "chan1")]]));
    app.drain_messages(&ctx);
    assert!(
        app.feed_cards.is_empty(),
        "private sessions never apply local data"
    );
}

#[test]
fn guest_feed_disabled_history_keeps_the_public_feed_unchanged() {
    let ctx = egui::Context::default();
    // Disabled history recording makes the history signal Unavailable — the
    // state degrades to NeedsSignals (Part A contract) and the public Home
    // keeps rendering exactly as before; no personalization runs.
    let mut app = guest_b1_app("b1-disabled-hist", 3, 2, 1);
    app.lib.record_watch_history = false;
    // Drop the build that started while history was still enabled, forget the
    // probe answers, and re-evaluate exactly as the next Home activation
    // would (production reaches this state before any build ever starts).
    app.cancel_guest_feed_fetch();
    app.lib.guest_history_empty = None;
    app.lib.guest_subs_empty = None;
    assert_eq!(app.guest_home_state(), GuestHomeState::NeedsSignals);
    app.maybe_start_guest_feed(&ctx);
    assert!(app.guest_feed.fetch.is_none());

    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage {
            videos: vec![VideoCard {
                id: "public000001".into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.feed_cards.len(), 1, "the public feed renders unchanged");
    assert!(!app.guest_home_empty());
}

#[test]
fn guest_feed_failures_surface_errors_never_the_empty_state() {
    let ctx = egui::Context::default();

    // History-only: the related batch fails — an error surfaces, the feed is
    // not the welcome state (signals exist), and it is not treated as empty.
    let mut app = guest_b1_app("b1-fail-related", 3, 0, 1);
    send_guest_related(&app, Err(AppError::Network("related unreachable".into())));
    app.drain_messages(&ctx);
    assert!(app.error.is_some(), "the failure surfaces honestly");
    assert!(!app.loading_list);
    assert!(app.feed_cards.is_empty());
    assert!(
        !app.guest_home_empty(),
        "a failure is never the empty state"
    );

    // A storage failure answering the seeds read also fails the source
    // instead of reading as an empty profile.
    let mut app = guest_b1_app("b1-fail-seeds", 3, 0, 1);
    // Arm a fresh related source awaiting its seeds answer (the normal build
    // already consumed one).
    if let Some(related) = app
        .guest_feed
        .fetch
        .as_mut()
        .and_then(|f| f.related.as_mut())
    {
        related.phase = super::guest_feed::GuestRelatedPhase::ReadingSeeds;
        related.pending_seeds = None;
        related.result = None;
    }
    app.on_guest_history_seeds(Err(AppError::Storage("db gone".into())), &ctx);
    app.settle_guest_feed_if_ready();
    assert!(app.error.is_some(), "the storage failure surfaces");
    assert!(app.feed_cards.is_empty());
    assert!(!app.guest_home_empty());

    // Subs-only with every channel refresh failing and nothing cached: a
    // network failure, not an empty feed.
    let mut app = guest_b1_app("b1-fail-subs", 0, 2, 1);
    finish_guest_sub_refresh(
        &mut app,
        &[
            (guest_sub_channel(0).as_str(), Err(())),
            (guest_sub_channel(1).as_str(), Err(())),
        ],
    );
    pump_guest(&mut app, 400);
    assert!(app.error.is_some(), "the all-channels failure surfaces");
    assert!(app.feed_cards.is_empty());
    assert!(!app.guest_home_empty());

    // A storage failure answering the sub-feed read fails the source too.
    let mut app = guest_b1_app("b1-fail-subread", 0, 2, 1);
    // Arm a fresh subs source awaiting its initial cached read.
    if let Some(subs) = app.guest_feed.fetch.as_mut().and_then(|f| f.subs.as_mut()) {
        subs.phase = super::guest_feed::GuestSubsPhase::ReadingCached;
        subs.failed = false;
    }
    app.on_guest_sub_feed_failed();
    app.settle_guest_feed_if_ready();
    assert!(app.error.is_some());
    assert!(!app.guest_home_empty());
}

#[test]
fn guest_feed_signed_in_home_applies_public_feed_despite_local_signals() {
    let ctx = egui::Context::default();
    // Signed-in Home behaviour is preserved completely: with local history
    // and subscriptions present, signing in keeps the public Home semantics.
    let mut app = guest_b1_app("b1-signed-in", 3, 2, 1);
    assert!(
        app.guest_feed.fetch.is_some(),
        "guest build was active while signed out"
    );
    let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@alice".into()));
    app.account_epoch = app.backend.api.set_account(Some(sess));
    // Browsing identities: signed-in library/mutation regressions browse
    // as the account (the loopback mock answers the credentialed paths).
    app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;

    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage {
            videos: vec![VideoCard {
                id: "public000002".into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.feed_cards.len(), 1, "the signed-in public feed applies");
    assert!(!app.guest_home_empty());
}

#[test]
fn guest_feed_public_error_surfaces_only_when_guest_does_not_own_content() {
    let ctx = egui::Context::default();
    // NoLocalSignals: a public fetch failure is a network error, not an empty
    // Home (Part A invariant, kept).
    let mut app = guest_b1_app("b1-public-err-none", 0, 0, 1);
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Err(AppError::Network("home unreachable".into())),
    });
    app.drain_messages(&ctx);
    assert!(app.error.is_some());
    assert!(!app.guest_home_empty());

    // Local signals present: the public fetch error is swallowed (the guest
    // sources surface their own honest failures).
    let mut app = guest_b1_app("b1-public-err-hist", 3, 0, 1);
    app.error = None;
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Err(AppError::Network("home unreachable".into())),
    });
    app.drain_messages(&ctx);
    assert!(app.error.is_none(), "the guest flow owns its own failures");
    assert!(
        app.guest_feed.fetch.is_some(),
        "the guest build stays in flight"
    );
}

#[test]
fn guest_feed_refresh_restarts_the_build_from_known_signals() {
    let ctx = egui::Context::default();
    let mut app = guest_b1_app("b1-refresh", 3, 0, 1);
    // The first build settled with related content.
    send_guest_related(&app, Ok(vec![vec![gvid("rel00000001", "chan1")]]));
    app.drain_messages(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001"]);
    assert!(app.guest_feed.fetch.is_none());

    // B2: a fresh Home open without a route snapshot (reset + evaluate) now
    // serves the lightweight recommendation cache instantly — the same
    // entries apply with no network and the pagination session is restored.
    app.reset_guest_feed();
    app.maybe_start_guest_feed(&ctx);
    app.drain_messages(&ctx);
    assert!(
        app.guest_feed.fetch.is_none(),
        "the cached feed applied without a rebuild"
    );
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001"]);
    assert!(
        app.guest_feed.page.is_some(),
        "the pagination session was restored from the cache"
    );
    assert_eq!(
        app.guest_feed.applied_state,
        Some(GuestHomeState::HistoryOnly)
    );

    // An explicit refresh bypasses the cache and rebuilds from fresh
    // signals (what `UiAction::RefreshBrowse` drives: invalidate + reset +
    // evaluate).
    app.invalidate_guest_feed_cache();
    app.reset_guest_feed();
    app.maybe_start_guest_feed(&ctx);
    pump_guest(&mut app, 150);
    assert!(
        app.guest_feed.fetch.is_some(),
        "the reset restarted the guest build"
    );
    assert!(app.guest_feed.applied_state.is_none());
    // The rebuilt feed replaces the stale applied content once it settles.
    send_guest_related(&app, Ok(vec![vec![gvid("rel00000009", "chan2")]]));
    app.drain_messages(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000009"]);
}

// ---------------------------------------------------------------------------
// Signed-out Home Feed — Part B2: private-mode correction, recommendation
// pagination, caching, channel avatars
// ---------------------------------------------------------------------------

use super::guest_feed::{GUEST_INITIAL_SEEDS, GuestPaging};

/// Sends a related-source answer carrying genuine per-seed continuation
/// tokens (the initial batch's pages).
fn send_guest_related_pages(app: &YtApp, pages: Vec<(Vec<FeedEntry>, Option<&str>)>) {
    let result: Result<Vec<crate::api::GuestRelatedPage>, AppError> = Ok(pages
        .into_iter()
        .map(|(entries, continuation)| crate::api::GuestRelatedPage {
            entries,
            continuation: continuation.map(str::to_owned),
        })
        .collect());
    app.backend.send_test(BgMessage::GuestRelated {
        epoch: app.account_epoch,
        guest_gen: app.guest_feed.request_gen,
        profile_epoch: app.lib.profile_epoch,
        result,
    });
}

/// Seeds `history` watch rows, `subs` subscribed channels AND cached
/// subscription-feed rows (spread across the channels) directly in the
/// profile DB, then boots a headless app and drives the probe path.
fn guest_b2_app_with_sub_rows(
    tag: &str,
    history: usize,
    subs: usize,
    sub_rows_per_channel: usize,
    with_avatars: bool,
    profile_id: i64,
) -> YtApp {
    use crate::storage::{StoragePaths, schema};

    let dir = TestStorageDir::new(tag);
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    {
        let tx = db.unchecked_transaction().unwrap();
        tx.execute(
            "INSERT OR IGNORE INTO profiles (name, created_at, updated_at) VALUES (?1, ?2, ?3)",
            rusqlite::params!["Extra", 1700000000_i64, 1700000000_i64],
        )
        .unwrap();
        for i in 0..history {
            tx.execute(
                "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    profile_id,
                    format!("seedhist{i:06}"),
                    format!("Watched {i}"),
                    1000 + i as i64
                ],
            )
            .unwrap();
        }
        for i in 0..subs {
            let avatar = if with_avatars {
                format!("https://yt3.ggpht.com/avatar{i}.jpg")
            } else {
                String::new()
            };
            tx.execute(
                "INSERT INTO subscriptions (profile_id, channel_id, channel_name, avatar_url, subscribed_at, last_checked_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0)",
                rusqlite::params![
                    profile_id,
                    format!("UC{:022}", i),
                    format!("Sub {i:02}"),
                    avatar,
                    i as i64
                ],
            )
            .unwrap();
            for j in 0..sub_rows_per_channel {
                tx.execute(
                    "INSERT INTO subscription_feed
                        (profile_id, video_id, channel_id, title, channel_name, meta, duration, thumb_url, discovered_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    rusqlite::params![
                        profile_id,
                        format!("feed{i:02}row{j:04}"),
                        format!("UC{:022}", i),
                        format!("Upload {i}-{j}"),
                        format!("Sub {i:02}"),
                        "10 views",
                        "5:00",
                        "https://i.ytimg.com/vi/x/hq.jpg",
                        5000 + j as i64 - i as i64, // latest-first interleaving across channels
                    ],
                )
                .unwrap();
            }
        }
        tx.commit().unwrap();
    }
    drop(db);

    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);
    probe_guest_signals(&mut app);
    pump_guest(&mut app, 250);
    app
}

#[test]
fn guest_private_mode_removes_recommendations_immediately_and_reevaluates_on_exit() {
    let ctx = egui::Context::default();
    let mut app = guest_b1_app("b2-private-remove", 3, 0, 1);

    // The personalized feed settled and is rendered.
    send_guest_related(&app, Ok(vec![vec![gvid("rel00000001", "chan1")]]));
    app.drain_messages(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001"]);
    assert!(app.guest_feed.applied_state.is_some());
    assert!(app.guest_feed.page.is_some());
    assert!(app.guest_feed.cache.is_some());

    // The production toggle path removes it immediately.
    app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
    app.drain_messages(&ctx);
    assert!(app.guest_feed.applied_state.is_none(), "applied state gone");
    assert!(app.guest_feed.page.is_none(), "pagination session gone");
    assert!(app.guest_feed.cache.is_none(), "recommendation cache gone");
    assert!(
        app.discovery.page.entries.is_empty() && app.feed_cards.is_empty(),
        "the rendered personalized content is cleared"
    );
    assert!(!app.discovery.loaded, "a fresh public Home is loading");
    // Home snapshots carrying guest-built content are dropped.
    assert!(
        !app.discovery
            .snapshots
            .iter()
            .any(|s| matches!(s.route, Route::Feed(BrowseTab::Home))),
        "no Home snapshot can restore the private user's recommendations"
    );

    // The anonymous public Home renders (the NeedsSignals semantics for a
    // private session — a public response applies as before).
    app.backend.send_test(BgMessage::Feed {
        epoch: app.account_epoch,
        gen_id: app.list_gen,
        tab: BrowseTab::Home,
        cards: Ok(crate::api::BrowsePage {
            videos: vec![VideoCard {
                id: "public000001".into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
    });
    app.drain_messages(&ctx);
    assert_eq!(
        guest_feed_entry_ids(&app),
        ["public000001"],
        "the anonymous public Home renders"
    );

    // Late answers from the previous privacy context are rejected — an
    // abandoned generation, and even the *current* generation while private.
    let stale_gen = app.guest_feed.request_gen.wrapping_sub(1);
    app.backend.send_test(BgMessage::GuestRelated {
        epoch: app.account_epoch,
        guest_gen: stale_gen,
        profile_epoch: app.lib.profile_epoch,
        result: Ok(vec![crate::api::GuestRelatedPage {
            entries: vec![gvid("rel00000002", "chan1")],
            continuation: None,
        }]),
    });
    app.backend.send_test(BgMessage::GuestRelated {
        epoch: app.account_epoch,
        guest_gen: app.guest_feed.request_gen,
        profile_epoch: app.lib.profile_epoch,
        result: Ok(vec![crate::api::GuestRelatedPage {
            entries: vec![gvid("rel00000003", "chan1")],
            continuation: None,
        }]),
    });
    app.drain_messages(&ctx);
    assert!(
        app.feed_cards
            .iter()
            .all(|c| c.id != "rel00000002" && c.id != "rel00000003"),
        "no late personalized answer applies in private mode"
    );
    assert_eq!(guest_feed_entry_ids(&app), ["public000001"]);

    // Leaving private mode reevaluates the guest recommendations without a
    // manual refresh: the probe re-fires, the build restarts, and the fresh
    // related answer reapplies.
    app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
    pump_guest(&mut app, 400);
    assert!(
        app.guest_feed.fetch.is_some(),
        "leaving private mode restarted the personalized build"
    );
    send_guest_related(&app, Ok(vec![vec![gvid("rel00000004", "chan2")]]));
    app.drain_messages(&ctx);
    assert_eq!(
        guest_feed_entry_ids(&app),
        ["rel00000004"],
        "the personalized feed rebuilt without a manual refresh"
    );
    assert!(!app.guest_home_empty());
}

#[test]
fn guest_private_mode_from_another_route_drops_home_snapshots_and_session() {
    let ctx = egui::Context::default();
    let mut app = guest_b1_app("b2-private-off-route", 3, 0, 1);
    send_guest_related(&app, Ok(vec![vec![gvid("rel00000001", "chan1")]]));
    app.drain_messages(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001"]);

    // Navigate away (the Home snapshot carries the guest-built content), go
    // private while off-Home, then come back: the personalized content must
    // not reappear.
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.drain_messages(&ctx);
    app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
    app.drain_messages(&ctx);
    assert!(app.guest_feed.cache.is_none(), "the cache dropped");
    assert!(app.guest_feed.page.is_none(), "the session dropped");
    assert!(
        !app.discovery
            .snapshots
            .iter()
            .any(|s| matches!(s.route, Route::Feed(BrowseTab::Home))),
        "the guest-built Home snapshot was dropped while off-Home"
    );
    app.navigate(Route::Feed(BrowseTab::Home), &ctx);
    app.drain_messages(&ctx);
    assert!(
        app.feed_cards.iter().all(|c| c.id != "rel00000001"),
        "returning to Home in private mode shows no personalized content"
    );
    assert!(app.guest_feed.fetch.is_none(), "no guest build in private");
}

#[test]
fn guest_pagination_related_continuations_append_dedup_and_advance_seeds() {
    let ctx = egui::Context::default();
    // Five watched videos: the initial batch consumes the four most recent
    // seeds; the fifth stays eligible for pagination advancement.
    let mut app = guest_b1_app("b2-page-related", 5, 0, 1);
    open_home_for_pagination(&mut app);
    send_guest_related_pages(
        &app,
        vec![
            // Seed 1 (most recent): two entries + a genuine continuation.
            (
                vec![gvid("rel00000001", "chana"), gvid("rel00000002", "chanb")],
                Some("cont-seed-one-a"),
            ),
            // Seed 2: one entry, no continuation.
            (vec![gvid("rel00000003", "chanc")], None),
            // Seeds 3 + 4: no entries (empty pages).
            (vec![], None),
            (vec![], None),
        ],
    );
    app.drain_messages(&ctx);
    assert_eq!(
        guest_feed_entry_ids(&app),
        ["rel00000001", "rel00000002", "rel00000003"]
    );
    assert!(app.guest_feed_more_available(), "more content is available");

    // The first Load-more fires the genuine continuation of the most
    // recent seed (upstream tokens only — no fabricated ones).
    app.load_next_browse_page(&ctx);
    assert_eq!(
        app.guest_feed.page.as_ref().and_then(|s| s.paging.clone()),
        Some(GuestPaging::RelatedContinuation {
            seed: "seedhist000004".into()
        }),
        "the seed's genuine continuation is requested first"
    );
    // A duplicate Load-more while the step is in flight is a no-op.
    app.load_next_browse_page(&ctx);
    assert!(app.loading_list, "the step is in flight");

    // The continuation answer appends new entries and preserves existing
    // ones (order and content).
    send_guest_related_continuation(
        &app,
        vec![
            gvid("rel00000004", "chanb"), // same channel as an applied entry
            gvid("rel00000005", "chand"),
            gvid("rel00000001", "chana"), // duplicate identity -> dropped
        ],
        Some("cont-seed-one-b"),
    );
    app.drain_messages(&ctx);
    assert_eq!(
        guest_feed_entry_ids(&app),
        [
            "rel00000001",
            "rel00000002",
            "rel00000003",
            "rel00000004",
            "rel00000005"
        ],
        "existing entries are preserved and new ones appended in order"
    );
    assert!(!app.loading_list);

    // The next Load-more continues the same seed through its fresh genuine
    // token; answering with the SAME token again (an upstream loop) ends the
    // seed honestly — and the next step advances to the next eligible
    // history seed (the oldest watched one was never fetched).
    app.load_next_browse_page(&ctx);
    assert_eq!(
        app.guest_feed.page.as_ref().and_then(|s| s.paging.clone()),
        Some(GuestPaging::RelatedContinuation {
            seed: "seedhist000004".into()
        }),
        "the seed's fresh genuine continuation is requested next"
    );
    send_guest_related_continuation(&app, vec![], Some("cont-seed-one-b"));
    app.drain_messages(&ctx);
    assert_eq!(
        app.guest_feed.page.as_ref().and_then(|s| s.paging.clone()),
        None,
        "the repeated token ended the step"
    );
    app.load_next_browse_page(&ctx);
    // Seed 1 is exhausted (token loop); seed 2 has no token; seeds 3/4
    // returned nothing; seed 5 (seedhist000000) was never fetched -> a
    // first-page step.
    assert_eq!(
        app.guest_feed.page.as_ref().and_then(|s| s.paging.clone()),
        Some(GuestPaging::RelatedSeed {
            seed: "seedhist000000".into()
        }),
        "exhausted seeds advance to the next eligible history seed"
    );
    send_guest_related(&app, Ok(vec![vec![gvid("rel00000006", "chane")]]));
    app.drain_messages(&ctx);
    assert!(guest_feed_entry_ids(&app).contains(&"rel00000006".to_owned()));

    // Exhaustion is honest: the next attempt finds every seed exhausted,
    // reports no more content and Load-more no-ops.
    app.load_next_browse_page(&ctx);
    assert!(
        !app.guest_feed_more_available(),
        "the history-only session exhausted its seeds"
    );
    let before = guest_feed_entry_ids(&app);
    app.load_next_browse_page(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), before, "nothing more happens");
    assert!(
        app.discovery.page.continuation.is_none(),
        "no guest token ever leaks into the public continuation slot"
    );
}

#[test]
fn guest_pagination_rejects_stale_continuation_answers() {
    let ctx = egui::Context::default();
    let mut app = guest_b1_app("b2-page-stale", 2, 0, 1);
    send_guest_related_pages(
        &app,
        vec![(vec![gvid("rel00000001", "chana")], Some("cont-seed-a"))],
    );
    app.drain_messages(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001"]);
    app.load_next_browse_page(&ctx);

    // A stale generation's answer is dropped outright.
    let old_gen = app.guest_feed.request_gen.wrapping_sub(1);
    app.backend.send_test(BgMessage::GuestRelatedContinuation {
        epoch: app.account_epoch,
        guest_gen: old_gen,
        profile_epoch: app.lib.profile_epoch,
        result: Ok(crate::api::GuestRelatedPage {
            entries: vec![gvid("stale0000001", "chana")],
            continuation: None,
        }),
    });
    app.drain_messages(&ctx);
    assert!(
        !guest_feed_entry_ids(&app).contains(&"stale0000001".to_owned()),
        "the stale-generation answer is rejected"
    );

    // A wrong profile epoch is dropped.
    app.backend.send_test(BgMessage::GuestRelatedContinuation {
        epoch: app.account_epoch,
        guest_gen: app.guest_feed.request_gen,
        profile_epoch: app.lib.profile_epoch.wrapping_add(1),
        result: Ok(crate::api::GuestRelatedPage {
            entries: vec![gvid("stale0000002", "chana")],
            continuation: None,
        }),
    });
    app.drain_messages(&ctx);
    assert!(
        !guest_feed_entry_ids(&app).contains(&"stale0000002".to_owned()),
        "the wrong-profile answer is rejected"
    );

    // Leaving Home rejects the in-flight step's answer.
    let current_gen = app.guest_feed.request_gen;
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.backend.send_test(BgMessage::GuestRelatedContinuation {
        epoch: app.account_epoch,
        guest_gen: current_gen,
        profile_epoch: app.lib.profile_epoch,
        result: Ok(crate::api::GuestRelatedPage {
            entries: vec![gvid("stale0000003", "chana")],
            continuation: None,
        }),
    });
    app.drain_messages(&ctx);
    assert!(
        !guest_feed_entry_ids(&app).contains(&"stale0000003".to_owned()),
        "the off-Home answer is rejected"
    );
}

#[test]
fn guest_pagination_failure_surfaces_retry_and_recovers() {
    let ctx = egui::Context::default();
    let mut app = guest_b1_app("b2-page-fail", 2, 0, 1);
    open_home_for_pagination(&mut app);
    send_guest_related_pages(
        &app,
        vec![(vec![gvid("rel00000001", "chana")], Some("cont-seed-a"))],
    );
    app.drain_messages(&ctx);
    app.load_next_browse_page(&ctx);

    // The continuation request fails: a Retry surfaces (the failed flag),
    // further auto-load is suppressed, and the session stays intact.
    app.backend.send_test(BgMessage::GuestRelatedContinuation {
        epoch: app.account_epoch,
        guest_gen: app.guest_feed.request_gen,
        profile_epoch: app.lib.profile_epoch,
        result: Err(AppError::Network("continuation unreachable".into())),
    });
    app.drain_messages(&ctx);
    assert!(app.guest_feed_pagination_failed(), "the failure surfaces");
    assert!(!app.loading_list);
    let before = guest_feed_entry_ids(&app);
    app.load_next_browse_page(&ctx);
    assert_eq!(
        guest_feed_entry_ids(&app),
        before,
        "a failed step does not auto-retry"
    );

    // Retry clears the failure and re-fires the same step (the failed
    // token was never consumed, so the same genuine token is requested).
    app.guest_feed_retry_clear();
    assert!(!app.guest_feed_pagination_failed());
    app.load_next_browse_page(&ctx);
    assert_eq!(
        app.guest_feed.page.as_ref().and_then(|s| s.paging.clone()),
        Some(GuestPaging::RelatedContinuation {
            seed: "seedhist000001".into()
        }),
        "the retry re-requested the same step"
    );
    send_guest_related_continuation(&app, vec![gvid("rel00000002", "chanb")], None);
    app.drain_messages(&ctx);
    assert!(
        guest_feed_entry_ids(&app).contains(&"rel00000002".to_owned()),
        "the retried step appended its content"
    );
    let final_ids = guest_feed_entry_ids(&app);
    assert_eq!(
        final_ids.first().map(String::as_str),
        Some("rel00000001"),
        "the earlier content is preserved"
    );
}

#[test]
fn guest_pagination_subs_cached_rows_then_channel_advance() {
    let ctx = egui::Context::default();
    // Three subscribed channels with cached rows; the refresh path is driven
    // through the existing stub seam.
    let mut app = guest_b2_app_with_sub_rows("b2-page-subs", 0, 3, 8, false, 1);
    open_home_for_pagination(&mut app);
    assert_eq!(app.guest_home_state(), GuestHomeState::SubscriptionsOnly);

    // Finish the initial channel refresh (the three seeded channels, each
    // answering with one fresh upload).
    let channels: Vec<String> = (0..3).map(guest_sub_channel).collect();
    let chan_results: Vec<(&str, Result<&str, ()>)> = channels
        .iter()
        .map(|c| (c.as_str(), Ok("freshupload01")))
        .collect();
    finish_guest_sub_refresh(&mut app, &chan_results);
    pump_guest(&mut app, 400);
    assert!(app.guest_feed.fetch.is_none(), "the initial build settled");

    // Initial page: rows from three channels, per-channel diversity applies.
    let initial = guest_feed_entry_ids(&app);
    assert!(!initial.is_empty(), "the initial uploads rendered");

    // Load-more: the next cached-row window appends instantly (on-device,
    // no network, existing entries preserved).
    let before = initial.len();
    app.load_next_browse_page(&ctx);
    let after = guest_feed_entry_ids(&app);
    assert!(
        after.len() > before,
        "the cached-row window appended more uploads ({before} -> {})",
        after.len()
    );
    assert_eq!(
        &after[..before],
        &initial[..],
        "existing entries are preserved at the front"
    );

    // Row exhaustion advances to other subscribed channels; with every
    // channel checked and no new rows, the session stops honestly.
    let mut exhausted = false;
    for _ in 0..40 {
        if !app.guest_feed_more_available() {
            exhausted = true;
            break;
        }
        app.load_next_browse_page(&ctx);
        // Answer any storage reads / refreshes the step triggered.
        pump_guest(&mut app, 60);
    }
    assert!(exhausted, "the subs-only session exhausted honestly");
    let final_ids = guest_feed_entry_ids(&app);
    let unique: std::collections::HashSet<&String> = final_ids.iter().collect();
    assert_eq!(
        unique.len(),
        final_ids.len(),
        "no duplicates across pagination windows"
    );
    assert!(
        app.discovery.page.continuation.is_none(),
        "no fabricated public continuation token"
    );
}

#[test]
fn guest_recommendation_cache_isolated_and_invalidated_correctly() {
    let ctx = egui::Context::default();
    let mut app = guest_b1_app("b2-cache", 3, 0, 1);
    send_guest_related(&app, Ok(vec![vec![gvid("rel00000001", "chan1")]]));
    app.drain_messages(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001"]);
    assert!(app.guest_feed.cache.is_some(), "the settle wrote the cache");

    // A region change invalidates by key: the cache never serves for another
    // region (a fresh build starts instead).
    app.backend.api.set_content_region("IN");
    app.reset_guest_feed();
    app.maybe_start_guest_feed(&ctx);
    app.drain_messages(&ctx);
    assert!(
        app.guest_feed.fetch.is_some(),
        "a region mismatch never serves the cache"
    );

    // Back on the original region, the (unconsumed) cache still applies —
    // and refreshes the on-device watched set without network.
    app.backend.api.set_content_region("US");
    app.cancel_guest_feed_fetch();
    app.reset_guest_feed();
    app.maybe_start_guest_feed(&ctx);
    app.drain_messages(&ctx);
    assert!(app.guest_feed.fetch.is_none(), "the cached feed applied");
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001"]);

    // A profile switch drops the cached recommendations outright (profile
    // isolation — they belong to the previous profile).
    app.switch_profile(2);
    app.drain_messages(&ctx);
    assert!(
        app.guest_feed.cache.is_none(),
        "the profile switch dropped it"
    );

    // Back on profile 1: no cache survives — a fresh build must run.
    let mut app = guest_b1_app("b2-cache-profile", 3, 0, 1);
    send_guest_related(&app, Ok(vec![vec![gvid("rel00000002", "chan1")]]));
    app.drain_messages(&ctx);
    assert!(app.guest_feed.cache.is_some());

    // Clearing the watch history invalidates the cache (its seeds are gone).
    app.handle_library_action(UiAction::ClearAllHistory, &ctx);
    app.drain_messages(&ctx);
    assert!(
        app.guest_feed.cache.is_none(),
        "clearing history invalidated the cache"
    );

    // A real subscription change invalidates it too.
    let mut app = guest_b1_app("b2-cache-subs", 0, 2, 1);
    finish_guest_sub_refresh(
        &mut app,
        &[(guest_sub_channel(0).as_str(), Ok("subupload0001"))],
    );
    pump_guest(&mut app, 400);
    assert!(app.guest_feed.fetch.is_none());
    assert!(
        app.guest_feed.cache.is_some(),
        "the subs settle wrote the cache"
    );
    if let Some(st) = &app.storage {
        st.send(crate::storage::StorageCmd::Subscribe {
            epoch: app.lib.profile_epoch,
            profile_id: app.lib.active_profile_id,
            sub: crate::storage::LocalSubscription {
                channel_id: "UCnewchannel000000000000".into(),
                channel_name: "New".into(),
                avatar_url: String::new(),
                handle: String::new(),
                group_name: String::new(),
                subscribed_at: 1,
                last_checked_at: 1,
                latest_video_id: None,
                latest_title: None,
            },
        });
    }
    pump_guest(&mut app, 400);
    assert!(
        app.guest_feed.cache.is_none(),
        "a subscription change invalidated the cache"
    );
}

#[test]
fn guest_cache_restores_pagination_progress() {
    let ctx = egui::Context::default();
    let mut app = guest_b1_app("b2-cache-page", 3, 0, 1);
    open_home_for_pagination(&mut app);
    send_guest_related_pages(
        &app,
        vec![(vec![gvid("rel00000001", "chana")], Some("cont-seed-a"))],
    );
    app.drain_messages(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001"]);

    // One pagination window lands; the cache mirrors it.
    app.load_next_browse_page(&ctx);
    send_guest_related_continuation(
        &app,
        vec![gvid("rel00000002", "chanb"), gvid("rel00000003", "chanc")],
        None,
    );
    app.drain_messages(&ctx);
    let with_page = guest_feed_entry_ids(&app);
    assert_eq!(with_page.len(), 3);

    // A fresh Home open (no snapshot) serves the cache WITH the paginated
    // entries and the session's dedup state (no duplicates can reappear).
    app.reset_guest_feed();
    app.maybe_start_guest_feed(&ctx);
    app.drain_messages(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), with_page);
    assert!(app.guest_feed.page.is_some());
    assert_eq!(
        app.guest_feed.page.as_ref().unwrap().seen.len(),
        3,
        "the dedup state was restored"
    );
}

#[test]
fn guest_sub_feed_cards_carry_cached_channel_avatars() {
    // Subscriptions with cached avatar artwork (from the existing
    // channel-refresh path) + cached sub-feed rows.
    let mut app = guest_b2_app_with_sub_rows("b2-avatars", 0, 2, 3, true, 1);
    assert_eq!(app.guest_home_state(), GuestHomeState::SubscriptionsOnly);
    // Finish the initial refresh with a failing channel and an answering
    // one; the cached rows still carry the avatars.
    finish_guest_sub_refresh(
        &mut app,
        &[
            (guest_sub_channel(0).as_str(), Ok("subupload0001")),
            (guest_sub_channel(1).as_str(), Err(())),
        ],
    );
    pump_guest(&mut app, 400);
    assert!(app.guest_feed.fetch.is_none(), "the build settled");

    // Every rendered card from the subscribed channels carries that
    // channel's genuine cached artwork — none falls back to a letter.
    let cards = app.feed_cards.clone();
    assert!(!cards.is_empty());
    for card in &cards {
        if card.channel_id == guest_sub_channel(0) {
            assert_eq!(
                card.channel_avatar, "https://yt3.ggpht.com/avatar0.jpg",
                "the row carries its channel's cached avatar"
            );
        }
    }
    assert!(
        cards.iter().any(|c| !c.channel_avatar.is_empty()),
        "genuine artwork reached the guest cards"
    );
}

#[test]
fn guest_related_entries_backfill_avatars_from_subscription_store() {
    // Both sources live: related entries from a subscribed channel lack
    // upstream artwork; the subscription store backfills it at settle.
    let mut app = guest_b2_app_with_sub_rows("b2-avatar-fill", 3, 2, 2, true, 1);
    send_guest_related_pages(
        &app,
        vec![(
            vec![
                gvid("rel00000001", "chana"), // not subscribed: stays as-is
                {
                    let mut e = gvid("rel00000002", "x");
                    if let FeedEntry::Video(ref mut c) = e {
                        c.channel_id = guest_sub_channel(1);
                    }
                    e
                },
            ],
            None,
        )],
    );
    finish_guest_sub_refresh(
        &mut app,
        &[(guest_sub_channel(0).as_str(), Ok("subupload0002"))],
    );
    pump_guest(&mut app, 400);

    assert!(app.guest_feed.fetch.is_none(), "the combined build settled");
    let backfilled = app
        .feed_cards
        .iter()
        .find(|c| c.id == "rel00000002")
        .expect("the related entry rendered");
    assert_eq!(
        backfilled.channel_avatar, "https://yt3.ggpht.com/avatar1.jpg",
        "the related entry was backfilled from the subscription store"
    );
    let unbackfilled = app
        .feed_cards
        .iter()
        .find(|c| c.id == "rel00000001")
        .expect("the unrelated entry rendered");
    assert!(
        unbackfilled.channel_avatar.is_empty(),
        "a channel without cached artwork keeps the honest initial fallback"
    );
}

#[test]
fn guest_initial_seed_budget_is_bounded_and_ordered() {
    // B2: the initial batch requests the four most recent seeds (one
    // metadata request each); the pool keeps further eligible seeds for
    // pagination advancement.
    let app = guest_b1_app("b2-seeds", 10, 0, 1);
    let fetch = app
        .guest_feed
        .fetch
        .as_ref()
        .expect("history starts a build");
    let related = fetch.related.as_ref().expect("related source selected");
    let seeds = related.pending_seeds.as_ref().expect("seeds pending");
    assert_eq!(seeds.len(), GUEST_INITIAL_SEEDS);
    assert_eq!(
        seeds,
        &[
            "seedhist000009".to_owned(),
            "seedhist000008".to_owned(),
            "seedhist000007".to_owned(),
            "seedhist000006".to_owned(),
        ],
        "the four most recent watched videos seed the initial batch"
    );
    assert_eq!(
        related.pool.len(),
        10,
        "the full bounded pool stays eligible for pagination"
    );
}

#[test]
fn part_c_set_content_region_persists_without_live_switch() {
    let mut app = guest_b1_app("part-c-region", 0, 0, 1);
    let initial_live = app.backend.api.content_region();
    let ctx = egui::Context::default();

    app.handle_library_action(UiAction::SetContentRegion(Some("in".to_owned())), &ctx);
    assert_eq!(app.global_cfg.content_region.as_deref(), Some("IN"));
    assert_eq!(
        app.backend.api.content_region(),
        initial_live,
        "live session region must stay unchanged until restart"
    );
    assert!(
        app.lib
            .storage_notice
            .as_deref()
            .is_some_and(|n| n.contains("Restart")),
        "expected restart-required notice"
    );

    // Invalid override normalizes to None (Automatic).
    app.handle_library_action(UiAction::SetContentRegion(Some("ZZ".to_owned())), &ctx);
    assert_eq!(app.global_cfg.content_region, None);

    // Manual override followed by Automatic clears it cleanly.
    app.handle_library_action(UiAction::SetContentRegion(Some("gb".to_owned())), &ctx);
    assert_eq!(app.global_cfg.content_region.as_deref(), Some("GB"));
    app.handle_library_action(UiAction::SetContentRegion(None), &ctx);
    assert_eq!(app.global_cfg.content_region, None);
    assert_eq!(app.backend.api.content_region(), initial_live);
}

// ---------------------------------------------------------------------------
// Signed-out Home Feed — Part B2 corrective fixes (T1/T2/T3/T7 regression
// tests for the Windows manual-verification findings).
// ---------------------------------------------------------------------------

/// T3: a profile switch wiped the route content together with the discovery
/// owner, leaving every Load-more blocked until a manual tab switch re-armed
/// `open_discovery`. The snapshot-driven rebuild now re-arms the owner, so
/// the rebuilt guest feed paginates again right after the switch.
#[test]
fn guest_profile_switch_restores_home_pagination() {
    let ctx = egui::Context::default();
    use crate::storage::{StoragePaths, schema};

    let dir = TestStorageDir::new("b2-fix-t3-owner");
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    {
        let tx = db.unchecked_transaction().unwrap();
        tx.execute(
            "INSERT OR IGNORE INTO profiles (name, created_at, updated_at) VALUES (?1, ?2, ?3)",
            rusqlite::params!["Extra", 1700000000_i64, 1700000000_i64],
        )
        .unwrap();
        for i in 0..3 {
            tx.execute(
                "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    1,
                    format!("seedhist{i:06}"),
                    format!("Watched {i}"),
                    1000 + i as i64
                ],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    2,
                    format!("otherseed{i:06}"),
                    format!("Other {i}"),
                    2000 + i as i64
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    drop(db);

    let mut app = YtApp::new_headless_with_storage(&dir.0);
    wait_snapshot_ready(&mut app);
    probe_guest_signals(&mut app);
    pump_guest(&mut app, 250);
    open_home_for_pagination(&mut app);
    send_guest_related_pages(
        &app,
        vec![(vec![gvid("rel00000001", "chana")], Some("cont-profile-a"))],
    );
    app.drain_messages(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), ["rel00000001"]);

    // The switch wipes the route content but keeps the discovery owner for
    // the current route — the rebuilt page keeps answering Load-more (the
    // corrective fix; losing the owner here dead-ended every pagination
    // until a manual tab switch).
    app.switch_profile(2);
    assert_eq!(
        app.discovery.owner,
        Some(Route::Feed(BrowseTab::Home)),
        "the switch kept the discovery owner armed for the current route"
    );

    // The snapshot lands and the rebuild runs — no tab switch needed.
    pump_guest(&mut app, 400);
    assert_eq!(
        app.discovery.owner,
        Some(Route::Feed(BrowseTab::Home)),
        "the snapshot-driven rebuild kept the discovery owner"
    );

    // The new profile's guest build runs and its pagination works.
    send_guest_related_pages(
        &app,
        vec![(vec![gvid("relnewprof01", "chanc")], Some("cont-profile-b"))],
    );
    app.drain_messages(&ctx);
    assert_eq!(guest_feed_entry_ids(&app), ["relnewprof01"]);
    app.load_next_browse_page(&ctx);
    assert_eq!(
        app.guest_feed.page.as_ref().and_then(|s| s.paging.clone()),
        Some(GuestPaging::RelatedContinuation {
            seed: "otherseed000002".into()
        }),
        "Load-more paginates the new profile's feed right after the switch"
    );
    send_guest_related_continuation(&app, vec![gvid("relnewprof02", "chand")], None);
    app.drain_messages(&ctx);
    let ids = guest_feed_entry_ids(&app);
    assert!(
        ids.contains(&"relnewprof02".to_owned()),
        "the page appended"
    );
    assert_eq!(ids.first().map(String::as_str), Some("relnewprof01"));
}

/// T1/T2: a failed pagination step wedged the whole session — one source's
/// network failure blocked the other, healthy source and Retry could not
/// re-arm it. The failure is now isolated to its source: the Retry footer
/// still surfaces, and Retry (or any Load-more) serves the healthy source
/// first, keeping the feed alive.
#[test]
fn guest_pagination_failure_lets_the_healthy_source_continue() {
    let ctx = egui::Context::default();
    // Both sources: related (with a genuine continuation) and subscriptions
    // with cached rows; the initial channel refresh already succeeded.
    let mut app = guest_b2_app_with_sub_rows("b2-fix-fail-isolation", 2, 3, 8, false, 1);
    open_home_for_pagination(&mut app);
    send_guest_related_pages(
        &app,
        vec![
            (vec![gvid("rel00000001", "chana")], Some("cont-seed-a")),
            (vec![gvid("rel00000002", "chanb")], None),
        ],
    );
    let channels: Vec<String> = (0..3).map(guest_sub_channel).collect();
    let chan_results: Vec<(&str, Result<&str, ()>)> = channels
        .iter()
        .map(|c| (c.as_str(), Ok("freshupload01")))
        .collect();
    finish_guest_sub_refresh(&mut app, &chan_results);
    pump_guest(&mut app, 400);
    assert!(app.guest_feed.fetch.is_none(), "the initial build settled");
    let initial = guest_feed_entry_ids(&app);
    assert!(initial.iter().any(|id| id == "rel00000001"));
    assert!(initial.iter().any(|id| id == "freshupload01"));

    // First Load-more draws the related continuation (the round-robin
    // prefers related after the settle); the request fails.
    app.load_next_browse_page(&ctx);
    assert!(
        matches!(
            app.guest_feed.page.as_ref().and_then(|s| s.paging.clone()),
            Some(GuestPaging::RelatedContinuation { .. })
        ),
        "the related continuation fired first"
    );
    app.backend.send_test(BgMessage::GuestRelatedContinuation {
        epoch: app.account_epoch,
        guest_gen: app.guest_feed.request_gen,
        profile_epoch: app.lib.profile_epoch,
        result: Err(AppError::Network("continuation unreachable".into())),
    });
    app.drain_messages(&ctx);
    assert!(
        app.guest_feed_pagination_failed(),
        "the related failure surfaces the Retry footer"
    );
    assert!(
        app.guest_feed_more_available(),
        "a failed step is not exhaustion — the session can still produce more"
    );
    let before = guest_feed_entry_ids(&app);

    // Retry: the healthy subscription source serves first (failure
    // isolation) instead of wedging the whole session behind the failed
    // related request.
    app.guest_feed_retry_clear();
    app.load_next_browse_page(&ctx);
    let after = guest_feed_entry_ids(&app);
    assert!(
        after.len() > before.len(),
        "the healthy subs window appended ({} -> {})",
        before.len(),
        after.len()
    );
    assert_eq!(&after[..before.len()], &before[..], "entries preserved");
    assert!(
        !app.guest_feed_pagination_failed(),
        "the successful append cleared the failure latch"
    );
}

/// T7: the guest recommendations were cached in memory only — after loading
/// online, an offline restart left the Home empty. The settled
/// recommendations now persist through the existing feed-cache storage
/// (profile- and region-scoped) and restore the Home when every fresh
/// source fails with no content. No pagination session is fabricated for
/// the restored entries.
#[test]
fn guest_offline_disk_cache_restores_home_recommendations() {
    let ctx = egui::Context::default();
    use crate::storage::{StoragePaths, schema};

    let dir = TestStorageDir::new("b2-fix-offline-restore");
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    {
        let tx = db.unchecked_transaction().unwrap();
        tx.execute(
            "INSERT OR IGNORE INTO profiles (name, created_at, updated_at) VALUES (?1, ?2, ?3)",
            rusqlite::params!["Extra", 1700000000_i64, 1700000000_i64],
        )
        .unwrap();
        for i in 0..3 {
            tx.execute(
                "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    1,
                    format!("seedhist{i:06}"),
                    format!("W {i}"),
                    1000 + i as i64
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    drop(db);

    // Online: the guest feed builds, paginates once and settles — the
    // recommendations persist through the storage worker.
    let persisted;
    {
        let mut app = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app);
        probe_guest_signals(&mut app);
        pump_guest(&mut app, 250);
        open_home_for_pagination(&mut app);
        send_guest_related_pages(
            &app,
            vec![(
                vec![gvid("rel00000001", "chana"), gvid("rel00000002", "chanb")],
                Some("cont-offline-a"),
            )],
        );
        app.drain_messages(&ctx);
        let after_settle = guest_feed_entry_ids(&app);
        assert_eq!(after_settle.len(), 2);
        app.load_next_browse_page(&ctx);
        send_guest_related_continuation(
            &app,
            vec![gvid("rel00000003", "chanc"), gvid("rel00000004", "chand")],
            None,
        );
        app.drain_messages(&ctx);
        persisted = guest_feed_entry_ids(&app);
        assert_eq!(persisted.len(), 4, "the paginated feed settled");
        // Let the quiet disk-cache store flush.
        pump_guest(&mut app, 300);
        drop(app);
    }

    // Offline restart: every fresh source fails — the persisted
    // recommendations restore the Home instead of an empty error surface.
    {
        let mut app = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app);
        probe_guest_signals(&mut app);
        pump_guest(&mut app, 250);
        // The related transport fails (offline).
        send_guest_related(
            &app,
            Err(AppError::Network("guest related unreachable".into())),
        );
        app.drain_messages(&ctx);
        assert_eq!(
            guest_feed_entry_ids(&app),
            persisted,
            "the offline build restored the persisted recommendations"
        );
        assert_eq!(
            app.lib.offline_notice.as_deref(),
            Some("Offline — showing your cached recommendations.")
        );
        assert!(
            app.guest_feed.page.is_none(),
            "no pagination session is fabricated for offline entries"
        );
        assert!(
            !app.guest_feed_more_available(),
            "offline restored entries honestly do not advertise more pages"
        );
    }
}

/// T7 invalidation: clearing the watch history drops the persisted guest
/// recommendations with it (they were seeded from the cleared history) — an
/// offline restart then shows no cached content, and a different content
/// region never serves another region's cache.
#[test]
fn guest_disk_cache_invalidated_by_history_clear_and_region() {
    let ctx = egui::Context::default();
    use crate::storage::{StoragePaths, schema};

    let dir = TestStorageDir::new("b2-fix-offline-invalidate");
    let paths = StoragePaths::for_root(&dir.0);
    paths.ensure_dirs().unwrap();
    let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
    {
        let tx = db.unchecked_transaction().unwrap();
        tx.execute(
            "INSERT OR IGNORE INTO profiles (name, created_at, updated_at) VALUES (?1, ?2, ?3)",
            rusqlite::params!["Extra", 1700000000_i64, 1700000000_i64],
        )
        .unwrap();
        for i in 0..3 {
            tx.execute(
                "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    1,
                    format!("seedhist{i:06}"),
                    format!("W {i}"),
                    1000 + i as i64
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    drop(db);

    // Online: settle + persist.
    {
        let mut app = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app);
        probe_guest_signals(&mut app);
        pump_guest(&mut app, 250);
        send_guest_related_pages(&app, vec![(vec![gvid("rel00000001", "chana")], None)]);
        app.drain_messages(&ctx);
        assert_eq!(guest_feed_entry_ids(&app), ["rel00000001"]);
        pump_guest(&mut app, 300);
        // Clearing the watch history drops the persisted recommendations
        // (worker-side, with the in-memory invalidation).
        app.handle_library_action(UiAction::ClearAllHistory, &ctx);
        pump_guest(&mut app, 300);
    }

    // Offline restart: no history (cleared) means no guest build at all —
    // the explicit empty state owns the Home, not stale recommendations.
    {
        let mut app = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app);
        probe_guest_signals(&mut app);
        pump_guest(&mut app, 250);
        assert_eq!(
            app.guest_home_state(),
            GuestHomeState::NoLocalSignals,
            "the cleared history is honestly empty"
        );
        assert!(
            guest_feed_entry_ids(&app).is_empty(),
            "no persisted recommendations serve after the history clear"
        );
    }

    // Region isolation: a persisted cache for one region never serves
    // another region's lookup key.
    {
        let dir = TestStorageDir::new("b2-fix-offline-region");
        let paths = StoragePaths::for_root(&dir.0);
        paths.ensure_dirs().unwrap();
        let db = schema::open_library_db(&paths.library_db_path(), None).unwrap();
        {
            let tx = db.unchecked_transaction().unwrap();
            tx.execute(
                "INSERT OR IGNORE INTO profiles (name, created_at, updated_at) VALUES (?1, ?2, ?3)",
                rusqlite::params!["Extra", 1700000000_i64, 1700000000_i64],
            )
            .unwrap();
            for i in 0..3 {
                tx.execute(
                    "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![
                        1,
                        format!("seedhist{i:06}"),
                        format!("W {i}"),
                        1000 + i as i64
                    ],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        drop(db);
        let mut app = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app);
        app.backend.api.set_content_region("US");
        probe_guest_signals(&mut app);
        pump_guest(&mut app, 250);
        send_guest_related_pages(&app, vec![(vec![gvid("relregion0001", "chana")], None)]);
        app.drain_messages(&ctx);
        assert_eq!(guest_feed_entry_ids(&app), ["relregion0001"]);
        pump_guest(&mut app, 300);
        drop(app);

        let mut app = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut app);
        app.backend.api.set_content_region("IN");
        probe_guest_signals(&mut app);
        pump_guest(&mut app, 250);
        send_guest_related(
            &app,
            Err(AppError::Network("guest related unreachable".into())),
        );
        app.drain_messages(&ctx);
        assert!(
            guest_feed_entry_ids(&app).is_empty(),
            "a region-mismatched cache never serves"
        );
        assert!(
            app.lib.offline_notice.is_none(),
            "no offline restore notice for a mismatched key"
        );
    }
}

/// Part C (Google account profile picture): the account-metadata answer
/// updates the display name and the avatar, rejects stale epochs, and the
/// sign-out clears both (the local profile initials avatar returns).
#[test]
fn account_metadata_updates_name_and_avatar_with_stale_rejection() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let sess = Session::new("SAPISID=abc".into(), Some("@alice".into()));
    let epoch = app
        .backend
        .api
        .set_account_with_vault_epoch(Some(sess), Session::bump_epoch());
    app.account_epoch = epoch;
    app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;

    // The signed-in metadata answer applies the name and the genuine avatar.
    app.backend.send_test(BgMessage::AccountMetadata {
        epoch,
        login_id: app.backend.api.account().unwrap().login_id,
        name: Some("@alice".into()),
        avatar: Some("https://yt3.googleusercontent.com/alice=s176-c".into()),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.account_name.as_deref(), Some("@alice"));
    assert_eq!(
        app.account_avatar.as_deref(),
        Some("https://yt3.googleusercontent.com/alice=s176-c")
    );
    // The update persisted onto the API session (restart restore path).
    assert_eq!(
        app.backend
            .api
            .account()
            .and_then(|s| s.account_avatar.clone())
            .as_deref(),
        Some("https://yt3.googleusercontent.com/alice=s176-c")
    );

    // A stale-epoch answer never wins.
    app.backend.send_test(BgMessage::AccountMetadata {
        epoch: epoch.wrapping_add(1),
        login_id: app.backend.api.account().unwrap().login_id,
        name: Some("@stale".into()),
        avatar: Some("https://yt3.googleusercontent.com/stale=s176-c".into()),
    });
    app.drain_messages(&ctx);
    assert_eq!(app.account_name.as_deref(), Some("@alice"));

    // A response without artwork keeps the last known avatar.
    app.backend.send_test(BgMessage::AccountMetadata {
        epoch,
        login_id: app.backend.api.account().unwrap().login_id,
        name: Some("@alice".into()),
        avatar: None,
    });
    app.drain_messages(&ctx);
    assert_eq!(
        app.account_avatar.as_deref(),
        Some("https://yt3.googleusercontent.com/alice=s176-c")
    );

    // Sign-out drops the account avatar with the name (the local profile
    // initials avatar returns).
    app.apply_actions(vec![UiAction::SignOut], &ctx);
    assert!(app.account_name.is_none());
    assert!(app.account_avatar.is_none());
}

// ---------------------------------------------------------------------------
// Dedicated Shorts discovery feed (backend + application state)
// ---------------------------------------------------------------------------

mod shorts_feed_tests {
    use super::*;
    use crate::api::{ShortsFeedPage, ShortsFeedSeed, VideoCard};

    fn shorts_card(id: &str) -> VideoCard {
        VideoCard {
            id: id.into(),
            title: format!("Short {id}"),
            is_short: true,
            ..Default::default()
        }
    }

    /// Sends a seed answer through the real guarded message path.
    fn send_shorts_seed(app: &YtApp, result: Result<ShortsFeedSeed, AppError>) {
        app.backend.send_test(BgMessage::ShortsFeedSeed {
            epoch: app.account_epoch,
            gen_id: app.shorts_feed.gen_id,
            result,
        });
    }

    /// Sends a sequence-page answer through the real guarded message path.
    fn send_shorts_page(app: &YtApp, cards: Vec<VideoCard>, continuation: Option<&str>) {
        app.backend.send_test(BgMessage::ShortsFeedPage {
            epoch: app.account_epoch,
            gen_id: app.shorts_feed.gen_id,
            result: Ok(ShortsFeedPage {
                cards,
                continuation: continuation.map(str::to_owned),
            }),
        });
    }

    /// Opens the dedicated feed route the way the sidebar's action will
    /// (the headless constructor never activates routes itself).
    fn open_feed(app: &mut YtApp, ctx: &egui::Context) {
        app.apply_actions(vec![UiAction::OpenShortsFeed], ctx);
    }

    #[test]
    fn shorts_feed_initial_discovery_loads_seed_and_arms_pagination() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));

        open_feed(&mut app, &ctx);
        assert_eq!(*app.current_route(), Route::ShortsFeed);
        assert!(
            app.shorts_feed.in_flight && !app.shorts_feed.loaded,
            "the seedless discovery starts without a selected video"
        );
        assert!(app.shorts_feed_loading());
        assert!(app.route_is_empty(&Route::ShortsFeed));

        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("seq-token-1".into()),
            }),
        );
        app.drain_messages(&ctx);
        assert!(app.shorts_feed_has_content());
        assert!(!app.shorts_feed.failed);
        assert_eq!(app.shorts_feed.entries.len(), 1);
        assert_eq!(app.shorts_feed.entries[0].id, "aaaaaaaaaaa");
        assert_eq!(app.shorts_feed.continuation.as_deref(), Some("seq-token-1"));
        assert!(!app.shorts_feed.exhausted());
        assert!(!app.route_is_empty(&Route::ShortsFeed));
    }

    #[test]
    fn shorts_feed_initial_discovery_failure_is_retryable() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_feed(&mut app, &ctx);

        send_shorts_seed(&app, Err(AppError::Network("offline".into())));
        app.drain_messages(&ctx);
        assert!(
            app.shorts_feed.failed,
            "a failed seed latches the retry state"
        );
        assert!(!app.shorts_feed.loaded);
        assert!(
            app.error.is_some(),
            "the seed failure surfaces the global error surface"
        );

        // Retry restarts the build (a fresh generation).
        let dead_gen = app.shorts_feed.gen_id;
        app.apply_actions(vec![UiAction::RetryShortsFeed], &ctx);
        assert_eq!(app.shorts_feed.gen_id, dead_gen.wrapping_add(1));
        assert!(app.shorts_feed.in_flight && !app.shorts_feed.failed);

        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("bbbbbbbbbbb"),
                continuation: None,
            }),
        );
        app.drain_messages(&ctx);
        assert!(app.shorts_feed_has_content());
        assert!(
            app.shorts_feed.exhausted(),
            "a seed without a continuation is an honest single-item feed"
        );
    }

    #[test]
    fn shorts_feed_pagination_appends_in_order_and_dedups_across_pages() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_feed(&mut app, &ctx);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        );
        app.drain_messages(&ctx);

        // Page 1 (one duplicate of the seed's entry + two new ones).
        app.shorts_feed_load_more(&ctx);
        assert!(app.shorts_feed.in_flight, "one page at a time");
        app.shorts_feed_load_more(&ctx); // single-flight guard: still one.
        send_shorts_page(
            &app,
            vec![
                shorts_card("aaaaaaaaaaa"), // duplicate across pages
                shorts_card("ccccccccccc"),
                shorts_card("ddddddddddd"),
            ],
            Some("tok-2"),
        );
        app.drain_messages(&ctx);
        let ids: Vec<&str> = app
            .shorts_feed
            .entries
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(ids, ["aaaaaaaaaaa", "ccccccccccc", "ddddddddddd"]);
        assert_eq!(app.shorts_feed.continuation.as_deref(), Some("tok-2"));
        assert!(app.shorts_feed.consumed.contains("tok-1"));

        // Page 2 ends the feed with no continuation (exhausted).
        app.shorts_feed_load_more(&ctx);
        send_shorts_page(&app, vec![shorts_card("eeeeeeeeeee")], None);
        app.drain_messages(&ctx);
        assert!(app.shorts_feed.exhausted());
        app.shorts_feed_load_more(&ctx); // no-op on an exhausted feed
        assert!(!app.shorts_feed.in_flight);
        assert_eq!(app.shorts_feed.entries.len(), 4);
    }

    #[test]
    fn shorts_feed_network_failure_is_retryable_with_content_preserved() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_feed(&mut app, &ctx);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        );
        app.drain_messages(&ctx);

        app.shorts_feed_load_more(&ctx);
        app.backend.send_test(BgMessage::ShortsFeedPage {
            epoch: app.account_epoch,
            gen_id: app.shorts_feed.gen_id,
            result: Err(AppError::Network("connection reset".into())),
        });
        app.drain_messages(&ctx);
        assert!(app.shorts_feed.failed);
        assert_eq!(
            app.shorts_feed.entries.len(),
            1,
            "applied content is preserved"
        );
        // A failed page does not consume its token: Retry re-issues it.
        assert!(!app.shorts_feed.consumed.contains("tok-1"));
        app.shorts_feed_load_more(&ctx); // failed latch blocks auto-loading
        assert!(!app.shorts_feed.in_flight);

        app.apply_actions(vec![UiAction::RetryShortsFeed], &ctx);
        assert!(!app.shorts_feed.failed);
        assert!(app.shorts_feed.in_flight);
        assert!(app.shorts_feed.consumed.contains("tok-1"));
        send_shorts_page(&app, vec![shorts_card("fffffffffff")], Some("tok-2"));
        app.drain_messages(&ctx);
        assert!(!app.shorts_feed.failed);
        assert_eq!(app.shorts_feed.entries.len(), 2);
    }

    #[test]
    fn shorts_feed_repeated_continuation_token_is_an_honest_terminal_state() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_feed(&mut app, &ctx);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        );
        app.drain_messages(&ctx);
        app.shorts_feed_load_more(&ctx);
        send_shorts_page(&app, vec![shorts_card("bbbbbbbbbbb")], Some("tok-1"));
        app.drain_messages(&ctx);
        // The next page echoes the already-consumed token: loop prevention
        // ends the feed instead of fetching it again.
        app.shorts_feed_load_more(&ctx);
        assert!(
            app.shorts_feed.exhausted(),
            "a repeated upstream token ends pagination honestly"
        );
        assert!(!app.shorts_feed.in_flight);
    }

    #[test]
    fn shorts_feed_stale_answers_are_rejected_by_generation() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_feed(&mut app, &ctx);
        let stale_gen = app.shorts_feed.gen_id;

        // A rebuild (route refresh / dead-seed retry) bumps the generation:
        // the old seed's late answer must be dropped.
        app.start_shorts_feed(&ctx);
        app.backend.send_test(BgMessage::ShortsFeedSeed {
            epoch: app.account_epoch,
            gen_id: stale_gen,
            result: Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        });
        app.drain_messages(&ctx);
        assert!(
            app.shorts_feed.entries.is_empty(),
            "the abandoned generation's answer is dropped"
        );
        assert!(!app.shorts_feed.loaded);

        // The live generation still applies.
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("bbbbbbbbbbb"),
                continuation: None,
            }),
        );
        app.drain_messages(&ctx);
        assert!(app.shorts_feed_has_content());
    }

    #[test]
    fn shorts_feed_profile_switch_isolates_sessions_and_rejects_late_answers() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        let target_profile = app.lib.active_profile_id + 1;
        open_feed(&mut app, &ctx);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        );
        app.drain_messages(&ctx);
        assert!(app.shorts_feed_has_content());
        let old_gen = app.shorts_feed.gen_id;
        let old_epoch = app.account_epoch;

        app.switch_profile(target_profile);
        app.drain_messages(&ctx);
        assert!(
            app.shorts_feed.entries.is_empty(),
            "the previous profile's feed never survives a switch"
        );
        // The late page answer for the old session is rejected (generation).
        app.backend.send_test(BgMessage::ShortsFeedPage {
            epoch: old_epoch,
            gen_id: old_gen,
            result: Ok(ShortsFeedPage {
                cards: vec![shorts_card("bbbbbbbbbbb")],
                continuation: None,
            }),
        });
        app.drain_messages(&ctx);
        assert!(
            app.shorts_feed.entries.is_empty(),
            "another profile's personalized feed is never reused"
        );

        // The new profile builds its own feed.
        app.navigate(Route::ShortsFeed, &ctx);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("ccccccccccc"),
                continuation: None,
            }),
        );
        app.drain_messages(&ctx);
        assert_eq!(app.shorts_feed.entries.len(), 1);
        assert_eq!(app.shorts_feed.entries[0].id, "ccccccccccc");
    }

    #[test]
    fn shorts_feed_private_session_is_anonymous_and_isolated() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_feed(&mut app, &ctx);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        );
        app.drain_messages(&ctx);
        assert!(!app.shorts_feed.anonymous);

        // Entering a private session removes the feed immediately.
        app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
        assert!(
            app.shorts_feed.entries.is_empty() && !app.shorts_feed.loaded,
            "private sessions remove the feed immediately"
        );

        // A private re-entry builds over the anonymous request path.
        app.navigate(Route::ShortsFeed, &ctx);
        assert!(app.shorts_feed.anonymous);
        assert!(app.shorts_feed.in_flight);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("bbbbbbbbbbb"),
                continuation: None,
            }),
        );
        app.drain_messages(&ctx);
        assert!(app.shorts_feed_has_content());

        // Leaving private mode drops the anonymous feed too.
        app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
        assert!(app.shorts_feed.entries.is_empty());
    }

    #[test]
    fn shorts_feed_player_context_spans_the_feed_and_auto_extends_near_end() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_feed(&mut app, &ctx);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        );
        app.drain_messages(&ctx);
        app.shorts_feed_load_more(&ctx);
        send_shorts_page(
            &app,
            vec![
                shorts_card("bbbbbbbbbbb"),
                shorts_card("ccccccccccc"),
                shorts_card("ddddddddddd"),
            ],
            Some("tok-2"),
        );
        app.drain_messages(&ctx);
        app.shorts_feed_load_more(&ctx);
        send_shorts_page(
            &app,
            vec![
                shorts_card("eeeeeeeeeee"),
                shorts_card("ffffffffff1"),
                shorts_card("ggggggggg11"),
                shorts_card("hhhhhhhhhh1"),
            ],
            Some("tok-3"),
        );
        app.drain_messages(&ctx);
        assert_eq!(app.shorts_feed.entries.len(), 8);

        // Opening a Short from the feed makes the feed itself the player
        // context (the existing immersive player, unchanged contracts).
        app.apply_actions(vec![UiAction::OpenWatch("aaaaaaaaaaa".into())], &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("aaaaaaaaaaa".into()));
        assert_eq!(app.shorts.context.len(), 8);
        assert!(app.shorts.feed_sourced);

        // Stepping forward: far from the end, nothing is fetched.
        app.apply_actions(vec![UiAction::ShortsNext], &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("bbbbbbbbbbb".into()));
        assert!(
            !app.shorts_feed.in_flight,
            "mid-list steps do not fetch (remaining {})",
            app.shorts.remaining()
        );
        assert_eq!(app.shorts.remaining(), 6);

        // Near the end (remaining <= SHORTS_FEED_PREFETCH_AHEAD), the
        // automatic retrieval fires.
        while app.shorts.remaining() > 3 {
            app.apply_actions(vec![UiAction::ShortsNext], &ctx);
        }
        assert_eq!(app.shorts.remaining(), 3);
        assert!(
            app.shorts_feed.in_flight,
            "the near-end step armed the fetch"
        );
        send_shorts_page(
            &app,
            vec![
                shorts_card("iiiiiiiiii1"),
                shorts_card("jjjjjjjjjj1"),
                shorts_card("kkkkkkkkkk1"),
                shorts_card("llllllllll1"),
            ],
            Some("tok-4"),
        );
        app.drain_messages(&ctx);
        assert_eq!(
            app.shorts.context.len(),
            12,
            "the live player context grew with the feed"
        );
        assert_eq!(app.shorts.remaining(), 7);
        assert!(app.shorts.can_next(), "stepping continues seamlessly");
    }

    #[test]
    fn shorts_feed_page_contexts_keep_their_exact_finite_behavior() {
        // Existing Shorts opened through Home keep the exact finite page
        // context: no feed sourcing, no automatic extension.
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        app.feed_cards = vec![
            shorts_card("aaaaaaaaaaa"),
            crate::api::VideoCard {
                id: "vidNORM0001".into(),
                title: "Normal".into(),
                is_short: false,
                ..Default::default()
            },
            shorts_card("bbbbbbbbbbb"),
        ];
        app.discovery.owner = Some(Route::Feed(BrowseTab::Home));

        app.apply_actions(vec![UiAction::OpenWatch("aaaaaaaaaaa".into())], &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("aaaaaaaaaaa".into()));
        assert_eq!(app.shorts.context.len(), 2);
        assert!(
            !app.shorts.feed_sourced,
            "page contexts are never feed-sourced"
        );

        // Even at the last entry, no shorts-feed fetch is issued.
        app.apply_actions(vec![UiAction::ShortsNext], &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("bbbbbbbbbbb".into()));
        assert!(app.shorts.remaining() == 0);
        assert!(!app.shorts.can_next());
        assert!(
            !app.shorts_feed.in_flight,
            "the finite Home context never auto-extends"
        );
        assert!(app.shorts_feed.entries.is_empty());
    }

    #[test]
    fn shorts_feed_bounded_session_ends_honestly_at_the_cap() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_feed(&mut app, &ctx);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        );
        app.drain_messages(&ctx);

        let mut page_no = 0usize;
        while !app.shorts_feed.capped && page_no < 40 {
            app.shorts_feed_load_more(&ctx);
            if !app.shorts_feed.in_flight {
                break;
            }
            let cards: Vec<VideoCard> = (0..50)
                .map(|i| shorts_card(&format!("p{page_no:02}i{i:07}")))
                .collect();
            let next = format!("tok-{}", page_no + 2);
            send_shorts_page(&app, cards, Some(&next));
            app.drain_messages(&ctx);
            page_no += 1;
        }
        assert!(
            app.shorts_feed.capped,
            "the session reaches the honest bound"
        );
        assert!(app.shorts_feed.exhausted());
        assert!(app.shorts_feed.entries.len() <= super::super::shorts_feed::SHORTS_FEED_MAX_ITEMS);
        app.shorts_feed_load_more(&ctx);
        assert!(!app.shorts_feed.in_flight, "the cap stops pagination");
    }

    #[test]
    fn shorts_feed_route_replay_keeps_a_valid_session_without_refetch() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_feed(&mut app, &ctx);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: None,
            }),
        );
        app.drain_messages(&ctx);
        let settled_gen = app.shorts_feed.gen_id;

        // Navigate away and back: the settled session replays without a
        // refetch (Back/Forward semantics like the discovery snapshots).
        app.navigate(Route::Feed(BrowseTab::Home), &ctx);
        app.navigate(Route::ShortsFeed, &ctx);
        assert_eq!(app.shorts_feed.gen_id, settled_gen, "no rebuild happened");
        assert!(app.shorts_feed_has_content());
        assert_eq!(app.shorts_feed.entries.len(), 1);
    }

    #[test]
    fn shorts_feed_sidebar_opens_first_short_and_back_returns_to_origin() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));

        open_feed(&mut app, &ctx);
        assert_eq!(*app.current_route(), Route::ShortsFeed);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        );
        app.drain_messages(&ctx);

        assert_eq!(*app.current_route(), Route::Shorts("aaaaaaaaaaa".into()));
        assert!(app.shorts.feed_sourced);
        assert!(
            app.shorts_feed.in_flight,
            "first seed prefetches page 1 immediately when remaining <= threshold"
        );
        let settled_gen = app.shorts_feed.gen_id;

        // Back must return straight to Home with no transient ShortsFeed loop.
        app.apply_actions(vec![UiAction::Back], &ctx);
        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));

        // Warm replay re-opens the first Short directly without refetching.
        open_feed(&mut app, &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("aaaaaaaaaaa".into()));
        assert!(app.shorts.feed_sourced);
        assert_eq!(app.shorts_feed.gen_id, settled_gen);
    }

    #[test]
    fn shorts_feed_back_during_initial_load_does_not_hijack_route() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();

        open_feed(&mut app, &ctx);
        assert_eq!(*app.current_route(), Route::ShortsFeed);
        app.apply_actions(vec![UiAction::Back], &ctx);
        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));

        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        );
        app.drain_messages(&ctx);
        assert_eq!(
            *app.current_route(),
            Route::Feed(BrowseTab::Home),
            "late seed must not hijack the route after navigating back"
        );
        assert!(app.shorts_feed_has_content());
    }

    #[test]
    fn shorts_feed_open_while_already_playing_is_noop() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_feed(&mut app, &ctx);
        send_shorts_seed(
            &app,
            Ok(ShortsFeedSeed {
                first: shorts_card("aaaaaaaaaaa"),
                continuation: Some("tok-1".into()),
            }),
        );
        app.drain_messages(&ctx);
        send_shorts_page(&app, vec![shorts_card("bbbbbbbbbbb")], None);
        app.drain_messages(&ctx);

        app.apply_actions(vec![UiAction::ShortsNext], &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("bbbbbbbbbbb".into()));
        let gen_before = app.shorts_feed.gen_id;

        open_feed(&mut app, &ctx);
        assert_eq!(*app.current_route(), Route::Shorts("bbbbbbbbbbb".into()));
        assert_eq!(app.shorts_feed.gen_id, gen_before);
    }
}

// ---------------------------------------------------------------------------
// Google account library — Playlists & Liked videos (backend + app state)
// ---------------------------------------------------------------------------

mod account_library_tests {
    use super::*;
    use crate::api::{
        AccountLikedPage, AccountPlaylistsPage, BrowsePage, PlaylistEntry, RemoteTarget,
    };

    fn playlist_entry(id: &str, title: &str) -> PlaylistEntry {
        PlaylistEntry {
            link: crate::api::DiscoveryLink {
                title: title.to_owned(),
                target: RemoteTarget::Playlist(id.to_owned()),
                owner: "Alice".to_owned(),
                video_count: "10 videos".to_owned(),
                thumb_url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
            },
            is_mix: false,
        }
    }

    fn liked_card(id: &str, title: &str, is_short: bool) -> VideoCard {
        VideoCard {
            id: id.into(),
            title: title.into(),
            channel: "Channel".into(),
            is_short,
            ..Default::default()
        }
    }

    /// A headless app with a signed-in Google account (the routes never
    /// fetch without one).
    fn signed_in_app() -> (YtApp, u64) {
        let mut app = YtApp::new_headless();
        let sess = Session::new("SAPISID=abc".into(), Some("@alice".into()));
        let epoch = app
            .backend
            .api
            .set_account_with_vault_epoch(Some(sess), Session::bump_epoch());
        app.account_epoch = epoch;
        // Browsing identities: signed-in library regressions browse as the
        // account (the default InnerTube scope is already Account, so this
        // stays epoch-stable).
        app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
        (app, epoch)
    }

    fn open_playlists(app: &mut YtApp, ctx: &egui::Context) {
        app.apply_actions(vec![UiAction::OpenAccountPlaylists], ctx);
    }

    fn open_liked(app: &mut YtApp, ctx: &egui::Context) {
        app.apply_actions(vec![UiAction::OpenAccountLikedVideos], ctx);
    }

    fn send_playlists_page(app: &YtApp, playlists: Vec<PlaylistEntry>, continuation: Option<&str>) {
        app.backend.send_test(BgMessage::AccountPlaylistsPage {
            epoch: app.account_epoch,
            gen_id: app.account_playlists.gen_id,
            result: Ok(AccountPlaylistsPage {
                playlists,
                continuation: continuation.map(str::to_owned),
            }),
        });
    }

    fn send_playlists_more(app: &YtApp, playlists: Vec<PlaylistEntry>, continuation: Option<&str>) {
        app.backend.send_test(BgMessage::AccountPlaylistsMore {
            epoch: app.account_epoch,
            gen_id: app.account_playlists.gen_id,
            result: Ok(AccountPlaylistsPage {
                playlists,
                continuation: continuation.map(str::to_owned),
            }),
        });
    }

    fn send_liked_page(app: &YtApp, cards: Vec<VideoCard>, continuation: Option<&str>) {
        app.backend.send_test(BgMessage::AccountLikedPage {
            epoch: app.account_epoch,
            gen_id: app.account_liked.gen_id,
            result: Ok(AccountLikedPage {
                cards,
                continuation: continuation.map(str::to_owned),
            }),
        });
    }

    fn send_liked_more(app: &YtApp, cards: Vec<VideoCard>, continuation: Option<&str>) {
        app.backend.send_test(BgMessage::AccountLikedMore {
            epoch: app.account_epoch,
            gen_id: app.account_liked.gen_id,
            result: Ok(AccountLikedPage {
                cards,
                continuation: continuation.map(str::to_owned),
            }),
        });
    }

    #[test]
    fn account_playlists_initial_page_loads_and_arms_pagination() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        assert_eq!(*app.current_route(), Route::Feed(BrowseTab::Home));

        open_playlists(&mut app, &ctx);
        assert_eq!(*app.current_route(), Route::AccountPlaylists);
        assert!(
            app.account_playlists.in_flight && !app.account_playlists.loaded,
            "the account playlists page starts with the initial fetch"
        );
        assert!(app.account_playlists_loading());
        assert!(app.route_is_empty(&Route::AccountPlaylists));

        let mut mix = playlist_entry("RDbbbbbbbbbbbbbbbbbbbb", "A mix");
        mix.is_mix = true; // structural classification from the parsed page
        send_playlists_page(
            &app,
            vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "My playlist"), mix],
            Some("pl-tok-1"),
        );
        app.drain_messages(&ctx);
        assert!(app.account_playlists_has_content());
        assert!(!app.account_playlists.failed);
        assert_eq!(app.account_playlists.entries.len(), 2);
        assert_eq!(app.account_playlists.entries[0].link.title, "My playlist");
        assert!(!app.account_playlists.entries[0].is_mix);
        assert!(app.account_playlists.entries[1].is_mix);
        assert_eq!(
            app.account_playlists.continuation.as_deref(),
            Some("pl-tok-1")
        );
        assert!(!app.route_is_empty(&Route::AccountPlaylists));
    }

    #[test]
    fn account_playlists_route_replay_keeps_a_valid_session_without_refetch() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "P1")],
            None,
        );
        app.drain_messages(&ctx);
        let session_gen = app.account_playlists.gen_id;

        // Navigate away and back: the settled session replays warm.
        app.apply_actions(vec![UiAction::SelectTab(BrowseTab::Home)], &ctx);
        open_playlists(&mut app, &ctx);
        assert_eq!(app.account_playlists.gen_id, session_gen);
        assert!(!app.account_playlists.in_flight);
        assert_eq!(app.account_playlists.entries.len(), 1);
    }

    #[test]
    fn account_playlists_pagination_appends_in_order_and_dedups_by_target() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "First")],
            Some("pl-tok-1"),
        );
        app.drain_messages(&ctx);

        app.account_playlists_load_more(&ctx);
        assert!(app.account_playlists.in_flight, "one page at a time");
        app.account_playlists_load_more(&ctx); // single-flight guard: still one.
        send_playlists_more(
            &app,
            vec![
                // A duplicate target across pages never appends twice.
                playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "First"),
                playlist_entry("PLcccccccccccccccccccc", "Second"),
                playlist_entry("PLdddddddddddddddddddd", "Third"),
            ],
            Some("pl-tok-2"),
        );
        app.drain_messages(&ctx);
        let titles: Vec<&str> = app
            .account_playlists
            .entries
            .iter()
            .map(|p| p.link.title.as_str())
            .collect();
        assert_eq!(titles, ["First", "Second", "Third"]);
        assert!(app.account_playlists.consumed.contains("pl-tok-1"));
        assert_eq!(
            app.account_playlists.continuation.as_deref(),
            Some("pl-tok-2")
        );

        // A terminal page without a token ends pagination honestly.
        app.account_playlists_load_more(&ctx);
        send_playlists_more(
            &app,
            vec![playlist_entry("PLeeeeeeeeeeeeeeeeeeee", "Last")],
            None,
        );
        app.drain_messages(&ctx);
        assert!(app.account_playlists.continuation.is_none());
        app.account_playlists_load_more(&ctx); // no-op when exhausted
        assert!(!app.account_playlists.in_flight);
        assert_eq!(app.account_playlists.entries.len(), 4);
    }

    #[test]
    fn account_playlists_repeated_continuation_token_is_an_honest_terminal_state() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "Only")],
            Some("loop-token"),
        );
        app.drain_messages(&ctx);
        app.account_playlists_load_more(&ctx);
        assert!(app.account_playlists.consumed.contains("loop-token"));
        // The settled page keeps the same token upstream (a loop): the next
        // load-more must end the session instead of following it again.
        send_playlists_more(&app, vec![], Some("loop-token"));
        app.drain_messages(&ctx);
        app.account_playlists_load_more(&ctx);
        assert!(app.account_playlists.continuation.is_none());
    }

    #[test]
    fn account_playlists_duplicate_response_never_applies_twice() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "Only")],
            Some("pl-tok-1"),
        );
        app.drain_messages(&ctx);
        assert_eq!(app.account_playlists.entries.len(), 1);

        app.account_playlists_load_more(&ctx);
        send_playlists_more(
            &app,
            vec![playlist_entry("PLbbbbbbbbbbbbbbbbbbbb", "New")],
            Some("pl-tok-2"),
        );
        app.drain_messages(&ctx);
        assert_eq!(app.account_playlists.entries.len(), 2);

        // A late duplicate delivery of the same settled page (nothing in
        // flight) is dropped — duplicate responses never apply twice.
        send_playlists_more(
            &app,
            vec![playlist_entry("PLbbbbbbbbbbbbbbbbbbbb", "New")],
            Some("pl-tok-2"),
        );
        app.drain_messages(&ctx);
        assert_eq!(
            app.account_playlists.entries.len(),
            2,
            "the duplicate page response is rejected by the in-flight gate"
        );
    }

    #[test]
    fn account_playlists_network_failure_is_retryable_with_content_preserved() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);

        // The initial fetch fails: the failure latches and surfaces the
        // global error surface (offline recovery re-enters through
        // retry_current_route).
        app.backend.send_test(BgMessage::AccountPlaylistsPage {
            epoch: app.account_epoch,
            gen_id: app.account_playlists.gen_id,
            result: Err(AppError::Network("offline".into())),
        });
        app.drain_messages(&ctx);
        assert!(app.account_playlists.failed);
        assert!(!app.account_playlists.loaded);
        assert!(app.error.is_some());

        // Retry restarts the build (a fresh generation).
        let dead_gen = app.account_playlists.gen_id;
        app.apply_actions(vec![UiAction::RetryAccountPlaylists], &ctx);
        assert_eq!(app.account_playlists.gen_id, dead_gen.wrapping_add(1));
        assert!(app.account_playlists.in_flight && !app.account_playlists.failed);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "P1")],
            Some("t1"),
        );
        app.drain_messages(&ctx);
        assert!(app.account_playlists_has_content());

        // A failed pagination preserves content and keeps the token
        // re-issuable.
        app.account_playlists_load_more(&ctx);
        app.backend.send_test(BgMessage::AccountPlaylistsMore {
            epoch: app.account_epoch,
            gen_id: app.account_playlists.gen_id,
            result: Err(AppError::Network("offline".into())),
        });
        app.drain_messages(&ctx);
        assert!(app.account_playlists.failed);
        assert_eq!(app.account_playlists.entries.len(), 1);
        assert_eq!(app.account_playlists.continuation.as_deref(), Some("t1"));

        // Retry re-issues the same genuine token.
        app.apply_actions(vec![UiAction::RetryAccountPlaylists], &ctx);
        assert!(app.account_playlists.in_flight && !app.account_playlists.failed);
        assert_eq!(app.account_playlists.entries.len(), 1);
        send_playlists_more(
            &app,
            vec![playlist_entry("PLbbbbbbbbbbbbbbbbbbbb", "P2")],
            None,
        );
        app.drain_messages(&ctx);
        assert_eq!(app.account_playlists.entries.len(), 2);
        assert!(app.account_playlists.continuation.is_none());
    }

    #[test]
    fn account_liked_initial_page_loads_with_structural_shorts_flags() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_liked(&mut app, &ctx);
        assert_eq!(*app.current_route(), Route::AccountLikedVideos);
        assert!(app.account_liked.in_flight && !app.account_liked.loaded);

        send_liked_page(
            &app,
            vec![
                liked_card("aaaaaaaaaaa", "A normal video", false),
                liked_card("bbbbbbbbbbb", "A liked Short", true),
                liked_card("ccccccccccc", "Another video", false),
            ],
            Some("liked-tok-1"),
        );
        app.drain_messages(&ctx);
        assert!(app.account_liked_has_content());
        assert_eq!(app.account_liked.entries.len(), 3);
        assert!(app.account_liked.entries[1].is_short);

        // The liked shorts form the immersive player context in order —
        // opening a liked Short steps through the liked list (structural
        // upstream classification, never duration heuristics).
        let shorts_ctx = app.collect_shorts_context("bbbbbbbbbbb");
        assert_eq!(
            shorts_ctx.map(|c| c.iter().map(|v| v.id.clone()).collect::<Vec<_>>()),
            Some(vec!["bbbbbbbbbbb".to_owned()])
        );
        // A normal video has no shorts context on this route.
        assert!(app.collect_shorts_context("aaaaaaaaaaa").is_none());
    }

    #[test]
    fn account_liked_pagination_preserves_legitimate_repeated_entries() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_liked(&mut app, &ctx);
        send_liked_page(
            &app,
            vec![liked_card("aaaaaaaaaaa", "First like", false)],
            Some("liked-tok-1"),
        );
        app.drain_messages(&ctx);

        app.account_liked_load_more(&ctx);
        // The same video liked again after un-liking legitimately appears
        // twice in the account's list — upstream order preserved, never
        // de-duplicated by video id.
        send_liked_more(
            &app,
            vec![
                liked_card("aaaaaaaaaaa", "First like", false),
                liked_card("bbbbbbbbbbb", "Second like", false),
                liked_card("aaaaaaaaaaa", "First like", false),
            ],
            Some("liked-tok-2"),
        );
        app.drain_messages(&ctx);
        let ids: Vec<&str> = app
            .account_liked
            .entries
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["aaaaaaaaaaa", "aaaaaaaaaaa", "bbbbbbbbbbb", "aaaaaaaaaaa"]
        );
        assert_eq!(
            app.account_liked.continuation.as_deref(),
            Some("liked-tok-2")
        );
    }

    #[test]
    fn account_liked_duplicate_response_never_applies_twice() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_liked(&mut app, &ctx);
        send_liked_page(
            &app,
            vec![liked_card("aaaaaaaaaaa", "A", false)],
            Some("t1"),
        );
        app.drain_messages(&ctx);
        app.account_liked_load_more(&ctx);
        send_liked_more(&app, vec![liked_card("bbbbbbbbbbb", "B", false)], None);
        app.drain_messages(&ctx);
        assert_eq!(app.account_liked.entries.len(), 2);

        // A duplicate delivery of the settled page is dropped by the
        // in-flight gate (a repeated video id would otherwise be
        // indistinguishable from a legitimate repeat).
        send_liked_more(&app, vec![liked_card("bbbbbbbbbbb", "B", false)], None);
        app.drain_messages(&ctx);
        assert_eq!(
            app.account_liked.entries.len(),
            2,
            "the duplicate page response is rejected by the in-flight gate"
        );
    }

    #[test]
    fn account_liked_network_failure_is_retryable_with_content_preserved() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_liked(&mut app, &ctx);
        send_liked_page(
            &app,
            vec![liked_card("aaaaaaaaaaa", "A", false)],
            Some("t1"),
        );
        app.drain_messages(&ctx);

        app.account_liked_load_more(&ctx);
        app.backend.send_test(BgMessage::AccountLikedMore {
            epoch: app.account_epoch,
            gen_id: app.account_liked.gen_id,
            result: Err(AppError::Network("offline".into())),
        });
        app.drain_messages(&ctx);
        assert!(app.account_liked.failed);
        assert_eq!(app.account_liked.entries.len(), 1);
        assert_eq!(app.account_liked.continuation.as_deref(), Some("t1"));

        app.apply_actions(vec![UiAction::RetryAccountLikedVideos], &ctx);
        assert!(app.account_liked.in_flight && !app.account_liked.failed);
        send_liked_more(&app, vec![liked_card("bbbbbbbbbbb", "B", false)], None);
        app.drain_messages(&ctx);
        assert_eq!(app.account_liked.entries.len(), 2);
        assert!(app.account_liked.continuation.is_none());
    }

    #[test]
    fn account_library_stale_answers_are_rejected_by_epoch_and_generation() {
        let ctx = egui::Context::default();
        let (mut app, epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);
        let stale_gen = app.account_playlists.gen_id;

        // A rebuild bumps the generation: the old page's late answer drops.
        app.start_account_playlists(&ctx);
        app.backend.send_test(BgMessage::AccountPlaylistsPage {
            epoch,
            gen_id: stale_gen,
            result: Ok(AccountPlaylistsPage {
                playlists: vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "Stale")],
                continuation: None,
            }),
        });
        app.drain_messages(&ctx);
        assert!(
            app.account_playlists.entries.is_empty(),
            "the abandoned generation's answer is dropped"
        );

        // An answer from a stale account epoch is dropped too.
        open_liked(&mut app, &ctx);
        app.backend.send_test(BgMessage::AccountLikedPage {
            epoch: epoch.wrapping_add(1),
            gen_id: app.account_liked.gen_id,
            result: Ok(AccountLikedPage {
                cards: vec![liked_card("aaaaaaaaaaa", "Stale", false)],
                continuation: None,
            }),
        });
        app.drain_messages(&ctx);
        assert!(
            app.account_liked.entries.is_empty(),
            "a stale account epoch's answer is dropped"
        );

        // The live generation still applies.
        send_liked_page(&app, vec![liked_card("bbbbbbbbbbb", "Live", false)], None);
        app.drain_messages(&ctx);
        assert!(app.account_liked_has_content());
    }

    #[test]
    fn account_library_account_switch_isolates_sessions_and_rejects_late_answers() {
        let ctx = egui::Context::default();
        let (mut app, epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "Alice's playlist")],
            Some("t1"),
        );
        app.drain_messages(&ctx);
        let old_gen = app.account_playlists.gen_id;

        // Sign-out: the sessions go immediately (content, pagination,
        // in-flight fetch).
        app.apply_actions(vec![UiAction::SignOut], &ctx);
        app.drain_messages(&ctx);
        assert!(
            app.account_playlists.entries.is_empty(),
            "one account's playlists never survive sign-out"
        );
        assert!(app.account_liked.entries.is_empty());

        // A late answer for the old account is rejected (epoch + generation).
        app.backend.send_test(BgMessage::AccountPlaylistsPage {
            epoch,
            gen_id: old_gen,
            result: Ok(AccountPlaylistsPage {
                playlists: vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "Alice's playlist")],
                continuation: None,
            }),
        });
        app.drain_messages(&ctx);
        assert!(
            app.account_playlists.entries.is_empty(),
            "the signed-out account's late answer never returns"
        );
    }

    #[test]
    fn account_library_profile_switch_isolates_sessions_and_rejects_late_answers() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        let target_profile = app.lib.active_profile_id + 1;
        open_liked(&mut app, &ctx);
        send_liked_page(
            &app,
            vec![liked_card("aaaaaaaaaaa", "A liked video", false)],
            Some("t1"),
        );
        app.drain_messages(&ctx);
        let old_gen = app.account_liked.gen_id;
        let old_epoch = app.account_epoch;

        app.switch_profile(target_profile);
        app.drain_messages(&ctx);
        assert!(
            app.account_liked.entries.is_empty() && app.account_playlists.entries.is_empty(),
            "the previous profile's account library sessions never survive a switch"
        );

        // The late page answer for the old session is rejected (generation).
        app.backend.send_test(BgMessage::AccountLikedMore {
            epoch: old_epoch,
            gen_id: old_gen,
            result: Ok(AccountLikedPage {
                cards: vec![liked_card("bbbbbbbbbbb", "Late page", false)],
                continuation: None,
            }),
        });
        app.drain_messages(&ctx);
        assert!(
            app.account_liked.entries.is_empty(),
            "another profile's late answer is never applied"
        );

        // Browsing identities: after a profile switch the user browses
        // locally — the account library is inaccessible until the account
        // identity is selected again (no credentialed request fires while
        // local). Re-selecting it resumes the fresh-build coverage below.
        assert!(
            !app.browsing_as_account(),
            "the profile switch selects local browsing"
        );
        app.select_browsing_identity(crate::app::identity::BrowsingIdentity::Account, &ctx);
        app.apply_actions(vec![UiAction::SelectTab(BrowseTab::Home)], &ctx);
        app.navigate(Route::AccountLikedVideos, &ctx);
        assert!(
            app.account_liked.in_flight && !app.account_liked.loaded,
            "the fresh profile's activation starts a fresh build"
        );
        send_liked_page(&app, vec![liked_card("ccccccccccc", "Fresh", false)], None);
        app.drain_messages(&ctx);
        assert_eq!(app.account_liked.entries.len(), 1);
    }

    #[test]
    fn account_library_private_session_never_fetches_or_keeps_account_content() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "Private data")],
            None,
        );
        app.drain_messages(&ctx);
        open_liked(&mut app, &ctx);
        send_liked_page(&app, vec![liked_card("aaaaaaaaaaa", "Liked", false)], None);
        app.drain_messages(&ctx);
        assert!(app.account_playlists_has_content());
        assert!(app.account_liked_has_content());

        // Entering a private session removes the account content
        // immediately — no account data stays visible, and nothing is
        // fetched while private.
        app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
        app.drain_messages(&ctx);
        assert!(app.account_playlists.entries.is_empty());
        assert!(app.account_liked.entries.is_empty());

        // An account route activated while private settles its honest
        // unavailable state without any request.
        app.navigate(Route::AccountPlaylists, &ctx);
        assert!(
            app.account_playlists.failed
                && !app.account_playlists.loaded
                && !app.account_playlists.in_flight,
            "a private session never fetches account playlists"
        );
        app.navigate(Route::AccountLikedVideos, &ctx);
        assert!(
            app.account_liked.failed && !app.account_liked.loaded && !app.account_liked.in_flight,
            "a private session never fetches liked videos"
        );

        // Leaving private mode re-enables the signed-in build.
        app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
        app.drain_messages(&ctx);
        app.navigate(Route::AccountLikedVideos, &ctx);
        assert!(app.account_liked.in_flight && !app.account_liked.loaded);
    }

    #[test]
    fn account_library_signed_out_never_fetches() {
        let ctx = egui::Context::default();
        let mut app = YtApp::new_headless();
        open_playlists(&mut app, &ctx);
        assert!(
            app.account_playlists.failed
                && !app.account_playlists.in_flight
                && !app.account_playlists.loaded,
            "a signed-out session latches the honest unavailable state"
        );
        open_liked(&mut app, &ctx);
        assert!(app.account_liked.failed && !app.account_liked.in_flight);
    }

    #[test]
    fn account_library_empty_answers_settle_honestly() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(&app, vec![], None);
        app.drain_messages(&ctx);
        assert!(
            app.account_playlists.loaded && app.account_playlists.entries.is_empty(),
            "a genuinely empty account stays empty (no fabricated content)"
        );
        assert!(app.route_is_empty(&Route::AccountPlaylists));

        open_liked(&mut app, &ctx);
        send_liked_page(&app, vec![], None);
        app.drain_messages(&ctx);
        assert!(app.account_liked.loaded && app.account_liked.entries.is_empty());
    }

    #[test]
    fn account_playlists_open_through_the_existing_playlist_detail_route() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![
                playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "Public playlist"),
                playlist_entry("PLbbbbbbbbbbbbbbbbbbbb", "Private playlist"),
            ],
            None,
        );
        app.drain_messages(&ctx);

        // Opening any account playlist (public, unlisted or authorized
        // private) routes through the existing playlist-detail
        // functionality unchanged — the authorized private playlist
        // resolves with the same credentialed browse the page always uses.
        app.apply_actions(
            vec![UiAction::OpenRemote(RemoteTarget::Playlist(
                "PLbbbbbbbbbbbbbbbbbbbb".into(),
            ))],
            &ctx,
        );
        assert_eq!(
            *app.current_route(),
            Route::Remote(
                RemoteTarget::Playlist("PLbbbbbbbbbbbbbbbbbbbb".into()),
                None
            )
        );
        // The account session survives the route change by design.
        assert_eq!(app.account_playlists.entries.len(), 2);
    }

    #[test]
    fn account_library_never_touches_local_collections() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLaaaaaaaaaaaaaaaaaaaa", "Account playlist")],
            None,
        );
        app.drain_messages(&ctx);
        open_liked(&mut app, &ctx);
        send_liked_page(
            &app,
            vec![liked_card("aaaaaaaaaaa", "Account liked video", false)],
            None,
        );
        app.drain_messages(&ctx);

        // The local library's collections stay untouched: the account
        // playlists list is not a local Playlists entry and the liked list
        // is not the local Favorites/Watch Later.
        assert!(
            app.lib.collections.is_empty(),
            "local Playlists collections untouched by account playlists"
        );
    }

    #[test]
    fn account_library_bounded_sessions_end_honestly_at_the_cap() {
        let ctx = egui::Context::default();
        let (mut app, _epoch) = signed_in_app();
        open_liked(&mut app, &ctx);
        send_liked_page(
            &app,
            (0..super::account_library_tests_cap())
                .map(|i| liked_card(&format!("cap{:0>9}xxx", i), "c", false))
                .collect(),
            Some("cap-tok"),
        );
        app.drain_messages(&ctx);
        // The session sits exactly at the bound; the next page would exceed
        // it, so the continuation is dropped honestly (bounded memory —
        // never a silent overflow).
        assert!(
            app.account_liked.capped && app.account_liked.continuation.is_none(),
            "the bounded session ends pagination honestly"
        );
        app.account_liked_load_more(&ctx);
        assert!(!app.account_liked.in_flight);
    }

    // ------------------------------------------------------------------
    // Account playlist management (create / add / remove). Every mutation
    // runs against a loopback mock origin — a real user's playlists are
    // never modified by automated tests.
    // ------------------------------------------------------------------

    /// A loopback InnerTube origin that answers mutation requests with
    /// canned confirmations and playlist `browse` requests with a fixed
    /// editable playlist page (two occurrences of the same video plus one
    /// unrelated row). It records every request it receives.
    struct PlaylistMutationMock {
        addr: std::net::SocketAddr,
        requests: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    /// Extracts the `playlistId` of a `playlist/delete` request body (for the
    /// mock's confirming delete echo).
    fn deleted_playlist_id_of(req: &str) -> Option<String> {
        let rest = &req[req.find("playlist/delete")?..];
        const MARKER: &str = "\"playlistId\":\"";
        let start = rest.find(MARKER)? + MARKER.len();
        let end = start + rest[start..].find('"')?;
        Some(rest[start..end].to_owned())
    }

    /// The mock's playlist detail page: rows `OCC1`/`OCC2` are two genuine
    /// occurrences of the same video, each with its own `setVideoId`; the
    /// container states editability.
    const MOCK_PLAYLIST_PAGE: &str = r#"{"contents":{"twoColumnBrowseResultsRenderer":{"tabs":[{"tabRenderer":{"selected":true,"content":{"playlistVideoListRenderer":{"playlistId":"PLmock000000000000000","isEditable":true,"contents":[
        {"playlistVideoRenderer":{"videoId":"aqz-KE-bpKQ","setVideoId":"OCC1","title":{"simpleText":"First occurrence"},"isPlayable":true}},
        {"playlistVideoRenderer":{"videoId":"aqz-KE-bpKQ","setVideoId":"OCC2","title":{"simpleText":"Second occurrence"},"isPlayable":true}},
        {"playlistVideoRenderer":{"videoId":"5qap5aO4i9A","title":{"simpleText":"Unrelated"},"isPlayable":true}}
    ]}}}}]}}}"#;

    impl PlaylistMutationMock {
        /// Answers every playlist write with a confirmation.
        fn spawn() -> Self {
            Self::spawn_with_edit_response(r#"{"status":"STATUS_SUCCEEDED"}"#)
        }

        /// Answers every playlist write with `edit_response` (a rejection
        /// body for failure-path tests).
        fn spawn_with_edit_response(edit_response: &'static str) -> Self {
            Self::spawn_with(edit_response, Vec::new())
        }

        /// Answers `FEplaylist_aggregation` list reads with the given bodies
        /// in order (the last body repeats once the sequence is exhausted).
        fn spawn_with_playlist_pages(playlist_pages: Vec<String>) -> Self {
            Self::spawn_with(r#"{"status":"STATUS_SUCCEEDED"}"#, playlist_pages)
        }

        fn spawn_with(edit_response: &'static str, playlist_pages: Vec<String>) -> Self {
            Self::spawn_full(edit_response, playlist_pages, true, None)
        }

        /// Answers `playlist/delete` with the exact given body and
        /// `FEplaylist_aggregation` reads with the given page sequence.
        fn spawn_with_delete_body(delete_body: &'static str, playlist_pages: Vec<String>) -> Self {
            Self::spawn_full(
                r#"{"status":"STATUS_SUCCEEDED"}"#,
                playlist_pages,
                false,
                Some(delete_body),
            )
        }

        /// `delete_confirms`: `playlist/delete` answers echo the requested
        /// playlist ID (the verified confirmation shape) when true, and an
        /// unconfirming `STATUS_SUCCEEDED` body when false (unless an
        /// explicit `delete_body` overrides the answer).
        fn spawn_full(
            edit_response: &'static str,
            playlist_pages: Vec<String>,
            delete_confirms: bool,
            delete_body: Option<&'static str>,
        ) -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let requests: std::sync::Arc<std::sync::Mutex<Vec<String>>> =
                std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let rec = std::sync::Arc::clone(&requests);
            let pages = std::sync::Arc::new(playlist_pages);
            let page_idx = std::sync::Arc::new(std::sync::Mutex::new(0usize));
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { break };
                    let rec = std::sync::Arc::clone(&rec);
                    let pages = std::sync::Arc::clone(&pages);
                    let page_idx = std::sync::Arc::clone(&page_idx);
                    let delete_body = delete_body;
                    std::thread::spawn(move || {
                        use std::io::{Read, Write};
                        let mut buf = vec![0u8; 65536];
                        let mut had = 0usize;
                        loop {
                            let Ok(n) = stream.read(&mut buf[had..]) else {
                                return;
                            };
                            if n == 0 {
                                return;
                            }
                            had += n;
                            let text = String::from_utf8_lossy(&buf[..had]).to_string();
                            if let Some(pos) = text.find("\r\n\r\n") {
                                let len = text
                                    .lines()
                                    .find(|l| l.to_ascii_lowercase().starts_with("content-length:"))
                                    .and_then(|l| l.split(':').nth(1))
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                                    .unwrap_or(0);
                                if had - pos - 4 >= len {
                                    break;
                                }
                            }
                        }
                        let text = String::from_utf8_lossy(&buf[..had]).to_string();
                        let body: String = if text.contains("playlist/create") {
                            r#"{"playlistId":"PLnew0000000000000000"}"#.to_owned()
                        } else if text.contains("edit_playlist") {
                            edit_response.to_owned()
                        } else if text.contains("playlist/delete") {
                            if let Some(delete_body) = delete_body {
                                delete_body.to_owned()
                            } else if delete_confirms
                                && let Some(id) = deleted_playlist_id_of(&text)
                            {
                                // The verified confirmation shape: the
                                // response echoes the deleted playlist ID.
                                serde_json::json!({
                                    "command": {"commandExecutorCommand": {"commands": [
                                        {"handlePlaylistDeletionCommand": {"playlistId": id}}
                                    ]}}
                                })
                                .to_string()
                            } else {
                                r#"{"status":"STATUS_SUCCEEDED"}"#.to_owned()
                            }
                        } else if text.contains("removelike") {
                            r#"{}"#.to_owned()
                        } else if text.contains("FEplaylist_aggregation") {
                            let mut idx = page_idx.lock().unwrap_or_else(|e| e.into_inner());
                            if pages.is_empty() {
                                MOCK_PLAYLIST_PAGE.to_owned()
                            } else {
                                let pick = (*idx).min(pages.len() - 1);
                                *idx += 1;
                                pages[pick].clone()
                            }
                        } else {
                            MOCK_PLAYLIST_PAGE.to_owned()
                        };
                        if let Ok(mut log) = rec.lock() {
                            log.push(text);
                        }
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                    });
                }
            });
            Self { addr, requests }
        }

        /// A signed-in headless app whose backend talks to this mock origin.
        fn app(&self) -> YtApp {
            let api = std::sync::Arc::new(crate::api::InnerTubeSession::with_base_url(
                format!("http://{}", self.addr),
                Some(Session::new("SAPISID=s1; SIDCC=c1".into(), None)),
            ));
            let mut app = YtApp::new_headless();
            app.backend = crate::backend::Backend::with_api(std::sync::Arc::clone(&api));
            app.account_epoch = app.backend.api.epoch();
            // Browsing identities: mutation regressions browse as the
            // account (the loopback mock answers the credentialed paths).
            app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
            app
        }

        /// The mutation (write) requests the mock received — playlist
        /// detail browses do not count.
        fn mutation_requests(&self) -> Vec<String> {
            self.requests
                .lock()
                .map(|log| {
                    log.iter()
                        .filter(|req| {
                            req.contains("playlist/create")
                                || req.contains("edit_playlist")
                                || req.contains("playlist/delete")
                                || req.contains("like/removelike")
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        }

        /// Number of account playlists list (`FEplaylist_aggregation`) reads.
        fn playlist_list_requests(&self) -> usize {
            self.requests
                .lock()
                .map(|log| {
                    log.iter()
                        .filter(|req| req.contains("FEplaylist_aggregation"))
                        .count()
                })
                .unwrap_or(0)
        }
    }

    /// A signed-in account playlists page body with the given `(id, title)`
    /// entries in upstream order.
    fn account_playlists_body(entries: &[(&str, &str)]) -> String {
        account_playlists_body_with_counts(
            &entries
                .iter()
                .map(|(id, title)| (*id, *title, 1usize))
                .collect::<Vec<_>>(),
        )
    }

    /// A signed-in account playlists page body whose entries carry the given
    /// advertised item counts (the genuine `videoCountShortText` values the
    /// post-mutation count convergence waits for).
    fn account_playlists_body_with_counts(entries: &[(&str, &str, usize)]) -> String {
        let contents: Vec<serde_json::Value> = entries
            .iter()
            .map(|(id, title, count)| {
                let count_text = if *count == 1 {
                    "1 video".to_owned()
                } else {
                    format!("{count} videos")
                };
                serde_json::json!({
                    "richItemRenderer": {"content": {"playlistRenderer": {
                        "playlistId": id,
                        "title": {"simpleText": title},
                        "thumbnail": {"thumbnails": [
                            {"url": "https://i.ytimg.com/vi/aaaaaaaaaaa/hqdefault.jpg", "width": 360}
                        ]},
                        "videoCountShortText": {"simpleText": count_text},
                        "shortBylineText": {"runs": [{"text": "Alice"}]}
                    }}}
                })
            })
            .collect();
        serde_json::json!({
            "responseContext": {"serviceTrackingParams": [
                {"service": "CSI", "params": [{"key": "logged_in", "value": "1"}]}
            ]},
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [
                {"tabRenderer": {
                    "title": "Playlists",
                    "selected": true,
                    "content": {"richGridRenderer": {"contents": contents}}
                }}
            ]}}
        })
        .to_string()
    }

    fn account_playlist_ids(app: &YtApp) -> Vec<&str> {
        app.account_playlists
            .entries
            .iter()
            .filter_map(|entry| match &entry.link.target {
                RemoteTarget::Playlist(id) => Some(id.as_str()),
                _ => None,
            })
            .collect()
    }

    /// A signed-in headless app whose backend origin is an unreachable
    /// loopback port: route activations still start fetches (which fail
    /// immediately) and never overwrite injected `Discovery` pages.
    fn offline_signed_in_app() -> YtApp {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let api = std::sync::Arc::new(crate::api::InnerTubeSession::with_base_url(
            format!("http://{addr}"),
            Some(Session::new("SAPISID=offline".into(), None)),
        ));
        let mut app = YtApp::new_headless();
        app.backend = crate::backend::Backend::with_api(api);
        app.account_epoch = app.backend.api.epoch();
        app
    }

    const MUTABLE_PLAYLIST: &str = "PLmock000000000000000";
    const OTHER_PLAYLIST: &str = "PLother0000000000000";

    fn playlist_video(id: &str, is_short: bool) -> VideoCard {
        VideoCard {
            id: id.to_owned(),
            title: format!("Video {id}"),
            is_short,
            ..Default::default()
        }
    }

    fn settle_playlist_detail(app: &mut YtApp, ctx: &egui::Context, videos: Vec<VideoCard>) {
        app.backend.send_test(BgMessage::Discovery {
            epoch: app.account_epoch,
            gen_id: app.list_gen,
            append: false,
            sub_seq: 0,
            result: Ok(BrowsePage {
                editable: Some(true),
                videos,
                ..Default::default()
            }),
        });
        app.drain_messages(ctx);
    }

    /// Drains the app's backend messages until `check` passes (bounded wait).
    fn wait_mutation_settle(app: &mut YtApp, mut check: impl FnMut(&YtApp) -> bool) -> bool {
        let ctx = egui::Context::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            app.drain_messages(&ctx);
            if check(app) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.drain_messages(&ctx);
        check(app)
    }

    #[test]
    fn account_playlist_mutations_prevent_duplicate_in_flight_writes() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        let remove = UiAction::AccountRemovePlaylistItem {
            playlist_id: "PLmock000000000000000".into(),
            set_video_id: "OCC1".into(),
        };
        app.apply_actions(vec![remove.clone()], &ctx);
        assert!(
            app.account_playlist_mutation_in_flight.is_some(),
            "the write is gated as in flight"
        );
        // Duplicate emissions while the write is unsettled are dropped —
        // the same mutation is never re-issued in flight.
        app.apply_actions(vec![remove.clone()], &ctx);
        app.apply_actions(vec![remove.clone()], &ctx);
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
        }));
        assert_eq!(
            mock.mutation_requests().len(),
            1,
            "duplicate in-flight write never reaches upstream"
        );
        // Once settled, an explicit re-issue is allowed (an explicit user
        // retry, never an automatic one).
        app.apply_actions(vec![remove.clone()], &ctx);
        assert!(app.account_playlist_mutation_in_flight.is_some());
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
        }));
        assert_eq!(mock.mutation_requests().len(), 2);
    }

    #[test]
    fn account_playlist_create_confirmed_response_refreshes_the_list() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        // Settle an existing account playlists list first so the
        // post-confirmation refresh is observable.
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLold0000000000000000", "Old list")],
            None,
        );
        app.drain_messages(&ctx);
        let before_gen = app.account_playlists.gen_id;

        app.apply_actions(
            vec![UiAction::AccountCreatePlaylist {
                title: "  Rust gems  ".into(),
                privacy: crate::api::PlaylistPrivacy::Private,
            }],
            &ctx,
        );
        assert!(app.account_playlist_mutation_in_flight.is_some());
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != before_gen
        }));
        // The list refreshed: a fresh build is in flight and the stale
        // entries are gone (the new list comes from upstream).
        assert!(app.account_playlists.in_flight);
        assert!(!app.account_playlists.loaded);
        assert!(app.account_playlists.entries.is_empty());
        assert!(
            !app.account_playlists.dirty,
            "the fresh build clears staleness"
        );
        // The status note reports the genuine playlist ID from the
        // confirmed response — never a locally fabricated one.
        assert_eq!(
            app.status_note.as_deref(),
            Some("Created playlist PLnew0000000000000000 on your Google account.")
        );
        // The request carried the verified create body.
        let req = mock.mutation_requests().join("");
        assert!(req.contains("playlist/create"), "{req}");
        assert!(req.contains("\"title\":\"Rust gems\""), "{req}");
        assert!(req.contains("\"privacyStatus\":\"PRIVATE\""), "{req}");
    }

    #[test]
    fn account_playlist_create_refresh_converges_to_created_playlist() {
        let ctx = egui::Context::default();
        let stale = account_playlists_body(&[("PLold0000000000000000", "Old list")]);
        let fresh = account_playlists_body(&[
            ("PLold0000000000000000", "Old list"),
            ("PLnew0000000000000000", "Rust gems"),
            ("PLtail000000000000000", "Tail"),
        ]);
        let mock =
            PlaylistMutationMock::spawn_with_playlist_pages(vec![stale.clone(), stale, fresh]);
        let mut app = mock.app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLold0000000000000000", "Old list")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountCreatePlaylist {
                title: "Rust gems".into(),
                privacy: crate::api::PlaylistPrivacy::Private,
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
        }));
        assert_eq!(
            account_playlist_ids(&app),
            vec![
                "PLold0000000000000000",
                "PLnew0000000000000000",
                "PLtail000000000000000",
            ]
        );
        assert_eq!(
            mock.playlist_list_requests(),
            3,
            "the stale reads retry until the created playlist appears"
        );
        assert_eq!(mock.mutation_requests().len(), 1);
        assert!(!app.account_playlists.dirty);
        assert_eq!(
            app.status_note.as_deref(),
            Some("Created playlist PLnew0000000000000000 on your Google account.")
        );
        // Settled: no further polling.
        std::thread::sleep(std::time::Duration::from_millis(100));
        app.drain_messages(&ctx);
        assert_eq!(mock.playlist_list_requests(), 3);
    }

    #[test]
    fn account_playlist_create_refresh_stops_when_created_playlist_is_present() {
        let ctx = egui::Context::default();
        let fresh = account_playlists_body(&[("PLnew0000000000000000", "Rust gems")]);
        let mock = PlaylistMutationMock::spawn_with_playlist_pages(vec![fresh]);
        let mut app = mock.app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLold0000000000000000", "Old list")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountCreatePlaylist {
                title: "Rust gems".into(),
                privacy: crate::api::PlaylistPrivacy::Private,
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
        }));
        assert_eq!(
            mock.playlist_list_requests(),
            1,
            "an already-present playlist stops after the first read"
        );
        assert_eq!(account_playlist_ids(&app), vec!["PLnew0000000000000000"]);
    }

    #[test]
    fn account_playlist_create_refresh_stops_on_error() {
        let ctx = egui::Context::default();
        let stale = account_playlists_body(&[("PLold0000000000000000", "Old list")]);
        let fresh = account_playlists_body(&[("PLnew0000000000000000", "Rust gems")]);
        let mock = PlaylistMutationMock::spawn_with_playlist_pages(vec![
            stale,
            r#"{"error":{"message":"temporary failure"}}"#.to_owned(),
            fresh,
        ]);
        let mut app = mock.app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLold0000000000000000", "Old list")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountCreatePlaylist {
                title: "Rust gems".into(),
                privacy: crate::api::PlaylistPrivacy::Private,
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.failed
                && !app.account_playlists.in_flight
        }));
        assert_eq!(
            mock.playlist_list_requests(),
            2,
            "an upstream error stops retries immediately"
        );
        assert!(app.error.is_some());
        assert!(!app.account_playlists.loaded);
        assert!(account_playlist_ids(&app).is_empty());
    }

    #[test]
    fn account_playlist_create_refresh_is_bounded_without_fabricating_entries() {
        let ctx = egui::Context::default();
        let stale = account_playlists_body(&[("PLold0000000000000000", "Old list")]);
        let mock = PlaylistMutationMock::spawn_with_playlist_pages(vec![stale]);
        let mut app = mock.app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLold0000000000000000", "Old list")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountCreatePlaylist {
                title: "Rust gems".into(),
                privacy: crate::api::PlaylistPrivacy::Private,
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
        }));
        // Five bounded attempts; the stale upstream page stays authoritative
        // and the created playlist ID is never fabricated locally.
        assert_eq!(mock.playlist_list_requests(), 5);
        assert_eq!(account_playlist_ids(&app), vec!["PLold0000000000000000"]);
    }

    #[test]
    fn confirmed_item_mutations_refresh_affected_account_data() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        // Settle the account playlists list, then open the playlist detail
        // page of the playlist that will be mutated.
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Mutable")],
            None,
        );
        app.drain_messages(&ctx);
        app.navigate(
            Route::Remote(RemoteTarget::Playlist("PLmock000000000000000".into()), None),
            &ctx,
        );
        let before_gen = app.list_gen;
        app.backend.send_test(BgMessage::Discovery {
            epoch: app.account_epoch,
            gen_id: app.list_gen,
            append: false,
            sub_seq: 0,
            result: Ok(BrowsePage {
                editable: Some(true),
                videos: vec![
                    VideoCard {
                        id: "aqz-KE-bpKQ".into(),
                        set_video_id: Some("OCC1".into()),
                        ..Default::default()
                    },
                    VideoCard {
                        id: "aqz-KE-bpKQ".into(),
                        set_video_id: Some("OCC2".into()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
        });
        app.drain_messages(&ctx);
        assert_eq!(app.discovery.page.videos.len(), 2);

        // A confirmed removal of the specific entry OCC1…
        app.apply_actions(
            vec![UiAction::AccountRemovePlaylistItem {
                playlist_id: "PLmock000000000000000".into(),
                set_video_id: "OCC1".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
        }));
        // …refreshes the affected account data: the playlists list starts
        // its immediate post-mutation rebuild (the stale list is replaced by
        // the authoritative upstream page — the count convergence of the
        // playlist header count fix)…
        assert!(
            app.account_playlists.in_flight,
            "a confirmed mutation starts the immediate list refresh"
        );
        assert!(!app.account_playlists.loaded);
        assert!(app.account_playlists.entries.is_empty());
        assert!(
            !app.account_playlists.dirty,
            "the fresh build clears staleness"
        );
        // …and the currently-viewed detail page of that playlist rebuilds.
        assert!(
            app.list_gen > before_gen,
            "the viewed playlist page refreshes after the confirmed mutation"
        );
        // A different playlist's confirmation also refreshes the list but
        // does not refresh an unrelated detail page.
        let other_gen = app.list_gen;
        app.account_playlist_mutation_in_flight = None;
        app.backend.send_test(BgMessage::AccountActionDone {
            epoch: app.account_epoch,
            video_id: None,
            action: crate::api::AccountActionKind::RemoveFromAccountPlaylist {
                playlist_id: "PLother0000000000000".into(),
                set_video_id: "X".into(),
            },
            res: Ok(crate::api::AccountMutationOutcome::Applied),
        });
        app.drain_messages(&ctx);
        assert!(app.account_playlists.in_flight);
        assert_eq!(app.list_gen, other_gen, "unrelated pages are untouched");

        // The settled list rebuilds fresh on the next account playlists
        // activation when no build is in flight (here the stub seam keeps
        // the in-flight build pending, so the activation replays it).
        let list_gen_before = app.account_playlists.gen_id;
        open_playlists(&mut app, &ctx);
        assert_eq!(
            app.account_playlists.gen_id, list_gen_before,
            "an in-flight build is not double-started by the activation"
        );
    }

    #[test]
    fn confirmed_add_invalidates_saved_playlist_snapshot_so_short_appears_on_reopen() {
        let ctx = egui::Context::default();
        let mut app = offline_signed_in_app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![
                playlist_entry(MUTABLE_PLAYLIST, "Mutable"),
                playlist_entry(OTHER_PLAYLIST, "Other"),
            ],
            None,
        );
        app.drain_messages(&ctx);

        let mutable_route = Route::Remote(RemoteTarget::Playlist(MUTABLE_PLAYLIST.into()), None);
        let other_route = Route::Remote(RemoteTarget::Playlist(OTHER_PLAYLIST.into()), None);

        app.navigate(mutable_route.clone(), &ctx);
        settle_playlist_detail(&mut app, &ctx, vec![playlist_video("aqz-KE-bpKQ", false)]);
        app.navigate(other_route.clone(), &ctx);
        settle_playlist_detail(&mut app, &ctx, vec![playlist_video("5qap5aO4i9A", false)]);
        app.navigate(Route::Feed(BrowseTab::Home), &ctx);
        assert!(
            app.discovery
                .snapshots
                .iter()
                .any(|s| s.route == mutable_route)
        );
        assert!(
            app.discovery
                .snapshots
                .iter()
                .any(|s| s.route == other_route)
        );

        // A failed add must not invalidate cached playlist contents.
        app.backend.send_test(BgMessage::AccountActionDone {
            epoch: app.account_epoch,
            video_id: None,
            action: crate::api::AccountActionKind::AddToPlaylist {
                playlist_id: MUTABLE_PLAYLIST.into(),
                video_id: "short000001".into(),
            },
            res: Err(AppError::Network("offline".into())),
        });
        app.drain_messages(&ctx);
        assert!(!app.account_playlists.dirty);
        assert!(
            app.discovery
                .snapshots
                .iter()
                .any(|s| s.route == mutable_route)
        );

        // A confirmed Short add invalidates only the mutated playlist's cache.
        app.backend.send_test(BgMessage::AccountActionDone {
            epoch: app.account_epoch,
            video_id: None,
            action: crate::api::AccountActionKind::AddToPlaylist {
                playlist_id: MUTABLE_PLAYLIST.into(),
                video_id: "short000001".into(),
            },
            res: Ok(crate::api::AccountMutationOutcome::Applied),
        });
        app.drain_messages(&ctx);
        assert!(app.account_playlists.dirty);
        assert!(
            !app.discovery
                .snapshots
                .iter()
                .any(|s| s.route == mutable_route),
            "stale playlist detail snapshot must be dropped"
        );
        assert!(
            app.discovery
                .snapshots
                .iter()
                .any(|s| s.route == other_route),
            "unrelated playlist snapshot stays cached"
        );

        // Reopening the mutated playlist fetches fresh upstream contents
        // instead of restoring the stale snapshot.
        let gen_before = app.list_gen;
        app.navigate(mutable_route.clone(), &ctx);
        assert_ne!(app.list_gen, gen_before);
        assert!(!app.discovery.loaded);
        assert!(app.discovery.page.videos.is_empty());
        settle_playlist_detail(
            &mut app,
            &ctx,
            vec![
                playlist_video("aqz-KE-bpKQ", false),
                playlist_video("short000001", true),
            ],
        );
        let ids: Vec<&str> = app
            .discovery
            .page
            .videos
            .iter()
            .map(|video| video.id.as_str())
            .collect();
        assert_eq!(ids, ["aqz-KE-bpKQ", "short000001"]);
        assert!(
            app.discovery.page.videos[1].is_short,
            "the added Short appears from fresh upstream data"
        );
    }

    #[test]
    fn confirmed_add_invalidates_in_memory_playlist_page_after_non_discovery_route() {
        let ctx = egui::Context::default();
        let mut app = offline_signed_in_app();
        let mutable_route = Route::Remote(RemoteTarget::Playlist(MUTABLE_PLAYLIST.into()), None);

        app.navigate(mutable_route.clone(), &ctx);
        settle_playlist_detail(&mut app, &ctx, vec![playlist_video("aqz-KE-bpKQ", false)]);
        assert_eq!(app.discovery.owner.as_ref(), Some(&mutable_route));
        assert!(app.discovery.loaded);
        let old_gen = app.list_gen;

        // Leaving the playlist for a non-discovery route keeps its page in
        // memory owned by the playlist route (the Watch/Shorts add flow).
        open_playlists(&mut app, &ctx);
        assert_eq!(app.discovery.owner.as_ref(), Some(&mutable_route));

        app.backend.send_test(BgMessage::AccountActionDone {
            epoch: app.account_epoch,
            video_id: None,
            action: crate::api::AccountActionKind::AddToPlaylist {
                playlist_id: MUTABLE_PLAYLIST.into(),
                video_id: "short000001".into(),
            },
            res: Ok(crate::api::AccountMutationOutcome::Applied),
        });
        app.drain_messages(&ctx);
        assert!(
            !app.discovery.loaded,
            "stale in-memory playlist page must be invalidated"
        );

        let gen_before = app.list_gen;
        app.navigate(mutable_route.clone(), &ctx);
        assert_ne!(app.list_gen, gen_before);
        assert!(!app.discovery.loaded);
        assert!(app.discovery.page.videos.is_empty());
        assert!(
            !app.discovery
                .snapshots
                .iter()
                .any(|s| s.route == mutable_route),
            "the stale in-memory page was not saved as a snapshot"
        );
        // A late answer from the pre-mutation fetch cannot resurrect the
        // stale contents either.
        app.backend.send_test(BgMessage::Discovery {
            epoch: app.account_epoch,
            gen_id: old_gen,
            append: false,
            sub_seq: 0,
            result: Ok(BrowsePage {
                editable: Some(true),
                videos: vec![playlist_video("aqz-KE-bpKQ", false)],
                ..Default::default()
            }),
        });
        app.drain_messages(&ctx);
        assert!(
            app.discovery.page.videos.is_empty(),
            "a stale playlist response from an abandoned generation is dropped"
        );
        settle_playlist_detail(
            &mut app,
            &ctx,
            vec![
                playlist_video("aqz-KE-bpKQ", false),
                playlist_video("short000001", true),
            ],
        );
        let ids: Vec<&str> = app
            .discovery
            .page
            .videos
            .iter()
            .map(|video| video.id.as_str())
            .collect();
        assert_eq!(ids, ["aqz-KE-bpKQ", "short000001"]);
        assert!(app.discovery.page.videos[1].is_short);
    }

    #[test]
    fn failed_playlist_mutations_are_honest_and_never_blindly_retried() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn_with_edit_response(
            r#"{"error":{"message":"not editable"}}"#,
        );
        let mut app = mock.app();

        // Settle a list so a failure's effect on it is observable.
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLkeep000000000000000", "Kept")],
            None,
        );
        app.drain_messages(&ctx);

        // The write reaches the mock, which answers a rejection.
        app.apply_actions(
            vec![UiAction::AccountAddVideoToPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                video_id: "aqz-KE-bpKQ".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
        }));
        // The failure is recorded honestly…
        assert!(app.error.is_some());
        // …no success was reported for the affected data…
        assert!(app.status_note.is_none());
        // …the settled content is preserved and never marked stale…
        assert!(!app.account_playlists.dirty);
        assert_eq!(app.account_playlists.entries.len(), 1);
        // …and no automatic retry happens (the mock saw exactly one write).
        assert_eq!(mock.mutation_requests().len(), 1);
        let note_after_error = app.error.clone();
        std::thread::sleep(std::time::Duration::from_millis(50));
        app.drain_messages(&ctx);
        assert_eq!(mock.mutation_requests().len(), 1);
        assert_eq!(app.error, note_after_error);

        // A network-level failure (unreachable origin) surfaces the same
        // honest way: the gate settles, nothing auto-retries, and an explicit
        // re-issue is possible afterwards.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_addr = listener.local_addr().unwrap();
        drop(listener);
        let api = std::sync::Arc::new(crate::api::InnerTubeSession::with_base_url(
            format!("http://{dead_addr}"),
            Some(Session::new("SAPISID=s2".into(), None)),
        ));
        let mut dead_app = YtApp::new_headless();
        dead_app.backend = crate::backend::Backend::with_api(api);
        dead_app.account_epoch = dead_app.backend.api.epoch();
        // Browsing identities: the unreachable-origin mutation regression
        // browses as the account.
        dead_app.browsing_identity = crate::app::identity::BrowsingIdentity::Account;
        dead_app.apply_actions(
            vec![UiAction::AccountAddVideoToPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                video_id: "aqz-KE-bpKQ".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut dead_app, |app| {
            app.account_playlist_mutation_in_flight.is_none() && app.error.is_some()
        }));
        // The failed write is re-armable explicitly.
        dead_app.apply_actions(
            vec![UiAction::AccountAddVideoToPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                video_id: "aqz-KE-bpKQ".into(),
            }],
            &ctx,
        );
        assert!(dead_app.account_playlist_mutation_in_flight.is_some());
    }

    #[test]
    fn playlist_mutations_are_isolated_by_account_and_private_sessions() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        // Private sessions never issue account playlist writes.
        app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
        app.apply_actions(
            vec![UiAction::AccountCreatePlaylist {
                title: "Nope".into(),
                privacy: crate::api::PlaylistPrivacy::Private,
            }],
            &ctx,
        );
        app.apply_actions(
            vec![UiAction::AccountAddVideoToPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                video_id: "aqz-KE-bpKQ".into(),
            }],
            &ctx,
        );
        app.apply_actions(
            vec![UiAction::AccountRemovePlaylistItem {
                playlist_id: "PLmock000000000000000".into(),
                set_video_id: "OCC1".into(),
            }],
            &ctx,
        );
        assert!(app.account_playlist_mutation_in_flight.is_none());
        assert_eq!(mock.mutation_requests().len(), 0);
        app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);

        // A write in flight followed by an account switch: the gate settles
        // with the session and a stale answer from the old account is
        // rejected (it must not re-arm or mutate the new session's state).
        app.apply_actions(
            vec![UiAction::AccountRemovePlaylistItem {
                playlist_id: "PLmock000000000000000".into(),
                set_video_id: "OCC1".into(),
            }],
            &ctx,
        );
        assert!(app.account_playlist_mutation_in_flight.is_some());
        let old_epoch = app.account_epoch;
        // The real sign-out path: the backend clears the session (bumping
        // the epoch), aborts in-flight tasks and the app resets the
        // account-scoped UI.
        app.account_epoch = app.backend.sign_out();
        app.reset_account_session_ui();
        assert!(app.account_playlist_mutation_in_flight.is_none());
        assert_ne!(app.account_epoch, old_epoch);
        app.backend.send_test(BgMessage::AccountActionDone {
            epoch: old_epoch,
            video_id: None,
            action: crate::api::AccountActionKind::CreateAccountPlaylist {
                title: "Stale".into(),
                privacy: crate::api::PlaylistPrivacy::Private,
            },
            res: Ok(crate::api::AccountMutationOutcome::PlaylistCreated {
                playlist_id: "PLstale00000000000000".into(),
            }),
        });
        app.drain_messages(&ctx);
        assert!(
            app.status_note.is_none(),
            "a stale account's playlist answer never applies"
        );
        assert!(
            !app.account_playlists.in_flight,
            "a stale answer never refreshes the new session's list"
        );
    }

    #[test]
    fn eligible_account_playlists_exclude_mixes_and_special_families() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();
        open_playlists(&mut app, &ctx);
        let mix = PlaylistEntry {
            link: crate::api::DiscoveryLink {
                title: "Mix – Rust".into(),
                target: RemoteTarget::Playlist("RDaqz-KE-bpKQ".into()),
                owner: "YouTube".into(),
                video_count: "50 videos".into(),
                thumb_url: String::new(),
            },
            is_mix: true,
        };
        send_playlists_page(
            &app,
            vec![
                playlist_entry("PLmine000000000000001", "Mine first"),
                mix,
                playlist_entry("WL", "Watch Later"),
                playlist_entry("LL", "Liked videos"),
                playlist_entry("PLsaved0000000000000", "Saved from someone else"),
                playlist_entry("PLmine000000000000002", "Mine second"),
            ],
            None,
        );
        app.drain_messages(&ctx);
        let eligible = app.eligible_account_playlists();
        let ids: Vec<&str> = eligible.iter().map(|e| e.playlist_id.as_str()).collect();
        // Upstream order preserved; mixes and the system families excluded;
        // saved playlists stay candidates (upstream is the edit authority).
        assert_eq!(
            ids,
            vec![
                "PLmine000000000000001",
                "PLsaved0000000000000",
                "PLmine000000000000002",
            ]
        );
        assert_eq!(eligible[0].title, "Mine first");
    }

    #[test]
    fn non_editable_playlist_pages_refuse_removal_locally() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();
        // Open the playlist detail page of a non-editable playlist (the
        // page the mock serves states `isEditable` — override it here).
        app.navigate(
            Route::Remote(RemoteTarget::Playlist("PLother0000000000000".into()), None),
            &ctx,
        );
        app.backend.send_test(BgMessage::Discovery {
            epoch: app.account_epoch,
            gen_id: app.list_gen,
            append: false,
            sub_seq: 0,
            result: Ok(BrowsePage {
                editable: Some(false),
                videos: vec![VideoCard {
                    id: "aqz-KE-bpKQ".into(),
                    set_video_id: Some("OCC9".into()),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        });
        app.drain_messages(&ctx);
        // The removal of an entry of a page that states non-editability is
        // refused locally — no request is made.
        app.apply_actions(
            vec![UiAction::AccountRemovePlaylistItem {
                playlist_id: "PLother0000000000000".into(),
                set_video_id: "OCC9".into(),
            }],
            &ctx,
        );
        assert!(app.account_playlist_mutation_in_flight.is_none());
        assert_eq!(mock.mutation_requests().len(), 0);
    }

    #[test]
    fn account_playlist_mutations_leave_local_collections_untouched() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();
        // A settled account list plus a settled local-library footprint to
        // compare against (queue, favorites, history).
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Remote")],
            None,
        );
        app.drain_messages(&ctx);
        let queue_before = app.lib.queue.clone();
        let history_before = app.lib.history_items.len();
        let collections_before = app.lib.collections.clone();
        let watched_before = app.lib.watched_ids.clone();

        // The local `AddCurrentToPlaylist` action takes a local collection
        // id (i64) — the account flow's remote playlist id is a distinct
        // type that can never alias into local storage.
        app.apply_actions(
            vec![UiAction::AccountAddVideoToPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                video_id: "aqz-KE-bpKQ".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |_| true));
        app.apply_actions(
            vec![UiAction::AccountRemovePlaylistItem {
                playlist_id: "PLmock000000000000000".into(),
                set_video_id: "OCC1".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |_| true));
        app.apply_actions(
            vec![UiAction::AccountCreatePlaylist {
                title: "Remote only".into(),
                privacy: crate::api::PlaylistPrivacy::Unlisted,
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |_| true));

        // The local library state is exactly what it was.
        assert_eq!(app.lib.queue, queue_before);
        assert_eq!(app.lib.history_items.len(), history_before);
        assert_eq!(app.lib.collections, collections_before);
        assert_eq!(app.lib.watched_ids, watched_before);
    }

    #[test]
    fn refresh_account_playlists_action_rebuilds_the_session() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLkeep000000000000000", "First build")],
            None,
        );
        app.drain_messages(&ctx);
        assert!(app.account_playlists.loaded);
        let before = app.account_playlists.gen_id;
        app.apply_actions(vec![UiAction::RefreshAccountPlaylists], &ctx);
        assert!(app.account_playlists.gen_id != before);
        assert!(app.account_playlists.in_flight);
        assert!(!app.account_playlists.loaded);
        assert!(app.account_playlists.entries.is_empty());
    }
    // ------------------------------------------------------------------
    // Account playlist management Part 2 — rename / delete / Liked-videos
    // removal / playlist count synchronization. Every mutation runs against
    // the loopback mock origin with request capture; no real Google account
    // is ever touched by these tests.
    // ------------------------------------------------------------------

    #[test]
    fn account_playlist_rename_confirmed_response_refreshes_list_and_detail_state() {
        let ctx = egui::Context::default();
        let stale = account_playlists_body(&[("PLmock000000000000000", "Old name")]);
        let fresh = account_playlists_body(&[("PLmock000000000000000", "New name")]);
        let mock = PlaylistMutationMock::spawn_with_playlist_pages(vec![stale, fresh]);
        let mut app = mock.app();

        // Settle the list and cache the playlist's detail snapshot.
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Old name")],
            None,
        );
        app.drain_messages(&ctx);
        let route = Route::Remote(RemoteTarget::Playlist("PLmock000000000000000".into()), None);
        app.navigate(route.clone(), &ctx);
        settle_playlist_detail(&mut app, &ctx, vec![playlist_video("aqz-KE-bpKQ", false)]);
        app.navigate(Route::AccountPlaylists, &ctx);
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountRenamePlaylist {
                playlist_id: "PLmock000000000000000".into(),
                title: "  New name  ".into(),
            }],
            &ctx,
        );
        assert!(app.account_playlist_mutation_in_flight.is_some());
        // The rename request carries the verified ACTION_SET_PLAYLIST_NAME
        // body with the trimmed title.
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
        }));
        let req = mock.mutation_requests().join("");
        assert!(req.contains("edit_playlist"), "{req}");
        assert!(
            req.contains("\"action\":\"ACTION_SET_PLAYLIST_NAME\""),
            "{req}"
        );
        assert!(req.contains("\"playlistName\":\"New name\""), "{req}");
        // The list converged to the renamed title (the stale read retried).
        assert_eq!(
            app.account_playlists.entries[0].link.title, "New name",
            "the list refresh converges to the confirmed new title"
        );
        assert_eq!(mock.playlist_list_requests(), 2);
        assert!(!app.account_playlists.dirty);
        assert_eq!(
            app.status_note.as_deref(),
            Some("Renamed playlist to \"New name\" on your Google account.")
        );
        // The cached detail snapshot of the renamed playlist is dropped
        // (reopening fetches the fresh upstream page — new title).
        assert!(
            !app.discovery.snapshots.iter().any(|s| s.route == route),
            "the renamed playlist's cached detail snapshot is dropped"
        );
    }

    #[test]
    fn account_playlist_delete_confirmed_removes_playlist_from_views_only_after_success() {
        let ctx = egui::Context::default();
        let stale = account_playlists_body(&[("PLmock000000000000000", "Doomed")]);
        let fresh = account_playlists_body(&[("PLkept0000000000000000", "Kept")]);
        let mock = PlaylistMutationMock::spawn_with_playlist_pages(vec![stale, fresh]);
        let mut app = mock.app();

        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Doomed")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        // The playlist is still listed while the deletion is only in flight.
        app.apply_actions(
            vec![UiAction::AccountDeletePlaylist {
                playlist_id: "PLmock000000000000000".into(),
            }],
            &ctx,
        );
        assert!(app.account_playlist_mutation_in_flight.is_some());
        assert!(
            account_playlist_ids(&app).contains(&"PLmock000000000000000"),
            "the playlist leaves the views only after the confirmed success"
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
        }));
        // The verified delete body reached upstream…
        let req = mock.mutation_requests().join("");
        assert!(req.contains("playlist/delete"), "{req}");
        assert!(
            req.contains("\"playlistId\":\"PLmock000000000000000\""),
            "{req}"
        );
        // …and after the confirmed echo the list converged to the deletion
        // (the stale read retried until the playlist disappeared upstream).
        assert_eq!(account_playlist_ids(&app), vec!["PLkept0000000000000000"]);
        assert_eq!(mock.playlist_list_requests(), 2);
        assert_eq!(
            app.status_note.as_deref(),
            Some("Deleted playlist PLmock000000000000000 from your Google account.")
        );
        assert!(!app.account_playlists.dirty);
    }

    #[test]
    fn account_playlist_delete_navigates_open_detail_page_to_the_list() {
        let ctx = egui::Context::default();
        let fresh = account_playlists_body(&[("PLkept0000000000000000", "Kept")]);
        let mock = PlaylistMutationMock::spawn_with_playlist_pages(vec![fresh]);
        let mut app = mock.app();

        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Doomed")],
            None,
        );
        app.drain_messages(&ctx);
        // The user is viewing the doomed playlist's detail page when the
        // deletion confirms.
        app.navigate(
            Route::Remote(RemoteTarget::Playlist("PLmock000000000000000".into()), None),
            &ctx,
        );
        settle_playlist_detail(&mut app, &ctx, vec![playlist_video("aqz-KE-bpKQ", false)]);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountDeletePlaylist {
                playlist_id: "PLmock000000000000000".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
                && *app.current_route() == Route::AccountPlaylists
        }));
        // The dead playlist's page is never refreshed — the user lands on
        // the (converged) playlists list instead.
        assert_eq!(*app.current_route(), Route::AccountPlaylists);
        assert_eq!(account_playlist_ids(&app), vec!["PLkept0000000000000000"]);
    }

    #[test]
    fn account_playlist_delete_status_succeeded_answer_refreshes_and_removes_playlist() {
        let ctx = egui::Context::default();
        let absent = account_playlists_body(&[("PLkept0000000000000000", "Kept")]);
        let mock = PlaylistMutationMock::spawn_with_delete_body(
            r#"{"status":"STATUS_SUCCEEDED"}"#,
            vec![absent],
        );
        let mut app = mock.app();

        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Doomed")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountDeletePlaylist {
                playlist_id: "PLmock000000000000000".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
        }));
        // The explicit `STATUS_SUCCEEDED` confirmation (the live WEB
        // shape the echo-only parser misreported) settles as a deletion:
        // the list refreshes automatically and the playlist is gone, with
        // no incorrect error.
        assert_eq!(account_playlist_ids(&app), vec!["PLkept0000000000000000"]);
        assert_eq!(mock.mutation_requests().len(), 1);
        assert_eq!(mock.playlist_list_requests(), 1);
        assert!(app.error.is_none());
        assert_eq!(
            app.status_note.as_deref(),
            Some("Deleted playlist PLmock000000000000000 from your Google account.")
        );
    }

    #[test]
    fn account_playlist_delete_ambiguous_answer_confirmed_by_readback_refreshes_list() {
        let ctx = egui::Context::default();
        let absent = account_playlists_body(&[("PLkept0000000000000000", "Kept")]);
        let mock = PlaylistMutationMock::spawn_with_delete_body(r#"{}"#, vec![absent]);
        let mut app = mock.app();

        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Doomed")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountDeletePlaylist {
                playlist_id: "PLmock000000000000000".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
        }));
        // The bare answer was ambiguous, so the API layer verified by
        // read-back (one list read) and the handler refreshed again (one
        // more): the deleted playlist disappears automatically.
        assert_eq!(account_playlist_ids(&app), vec!["PLkept0000000000000000"]);
        assert_eq!(mock.mutation_requests().len(), 1);
        assert_eq!(mock.playlist_list_requests(), 2);
        assert!(app.error.is_none());
        assert_eq!(
            app.status_note.as_deref(),
            Some("Deleted playlist PLmock000000000000000 from your Google account.")
        );
    }

    #[test]
    fn account_playlist_delete_ambiguous_answer_reads_back_and_reports_unconfirmed() {
        let ctx = egui::Context::default();
        let present = account_playlists_body(&[("PLmock000000000000000", "Doomed")]);
        let mock = PlaylistMutationMock::spawn_with_delete_body(r#"{}"#, vec![present]);
        let mut app = mock.app();

        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Doomed")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        let delete = UiAction::AccountDeletePlaylist {
            playlist_id: "PLmock000000000000000".into(),
        };
        app.apply_actions(vec![delete.clone()], &ctx);
        // Duplicate prevention holds across the whole read-back too.
        app.apply_actions(vec![delete], &ctx);
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
                && app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
                && app.status_note.as_deref()
                    == Some(
                        "YouTube did not confirm deletion of playlist PLmock000000000000000; refreshed your playlists list.",
                    )
        }));
        // The read-back still listed the playlist on every bounded round,
        // so the outcome is honestly unconfirmed: the valid playlist stays
        // listed, the settled list was refreshed authoritatively, and the
        // destructive write was sent exactly once (never blindly retried).
        assert_eq!(account_playlist_ids(&app), vec!["PLmock000000000000000"]);
        assert_eq!(mock.mutation_requests().len(), 1);
        assert_eq!(mock.playlist_list_requests(), 6);
        assert!(app.error.is_none());
        std::thread::sleep(std::time::Duration::from_millis(50));
        app.drain_messages(&ctx);
        assert_eq!(mock.mutation_requests().len(), 1);
    }

    #[test]
    fn account_playlist_delete_genuine_failure_keeps_playlist_and_shows_error() {
        let ctx = egui::Context::default();
        let present = account_playlists_body(&[("PLmock000000000000000", "Doomed")]);
        let mock = PlaylistMutationMock::spawn_with_delete_body(
            r#"{"error":{"message":"You do not own this playlist"}}"#,
            vec![present],
        );
        let mut app = mock.app();

        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Doomed")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountDeletePlaylist {
                playlist_id: "PLmock000000000000000".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none() && app.error.is_some()
        }));
        // A genuine upstream rejection stays visible and the valid
        // playlist is never removed from the interface.
        assert!(app.error.is_some());
        assert!(app.status_note.is_none());
        assert_eq!(account_playlist_ids(&app), vec!["PLmock000000000000000"]);
        assert_eq!(app.account_playlists.gen_id, gen_before);
        assert_eq!(mock.mutation_requests().len(), 1);
        assert_eq!(mock.playlist_list_requests(), 0);
    }

    #[test]
    fn system_playlist_families_are_protected_from_rename_and_delete() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        // Watch Later (WL), Liked videos (LL) and every RD… mix are system
        // playlists with dedicated upstream flows — a rename or a deletion
        // of them is refused locally, request-free.
        for bad in ["WL", "LL", "RDaqz-KE-bpKQ", "VLWL", "RDabcdefghij"] {
            app.apply_actions(
                vec![UiAction::AccountRenamePlaylist {
                    playlist_id: bad.into(),
                    title: "Nope".into(),
                }],
                &ctx,
            );
            app.apply_actions(
                vec![UiAction::AccountDeletePlaylist {
                    playlist_id: bad.into(),
                }],
                &ctx,
            );
        }
        assert!(app.account_playlist_mutation_in_flight.is_none());
        assert_eq!(
            mock.mutation_requests().len(),
            0,
            "system playlists are never mutated"
        );

        // Invalid titles / ids are refused without a request as well.
        for bad_title in ["", "   ", "x".repeat(151).as_str()].map(str::to_owned) {
            app.apply_actions(
                vec![UiAction::AccountRenamePlaylist {
                    playlist_id: "PLmock000000000000000".into(),
                    title: bad_title.clone(),
                }],
                &ctx,
            );
        }
        assert!(app.account_playlist_mutation_in_flight.is_none());
        assert_eq!(mock.mutation_requests().len(), 0);
    }

    #[test]
    fn part2_mutations_prevent_duplicate_in_flight_writes() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        // The same rename is never re-issued while still in flight.
        let rename = UiAction::AccountRenamePlaylist {
            playlist_id: "PLmock000000000000000".into(),
            title: "Slow rename".into(),
        };
        app.apply_actions(vec![rename.clone()], &ctx);
        app.apply_actions(vec![rename.clone()], &ctx);
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
        }));
        assert_eq!(mock.mutation_requests().len(), 1);

        // The same delete is never re-issued while still in flight.
        let delete = UiAction::AccountDeletePlaylist {
            playlist_id: "PLmock000000000000000".into(),
        };
        app.apply_actions(vec![delete.clone()], &ctx);
        app.apply_actions(vec![delete.clone()], &ctx);
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
        }));
        assert_eq!(mock.mutation_requests().len(), 2);

        // The same Liked-videos removal is never re-issued while in flight
        // (a double-click stays one upstream write).
        let unlike = UiAction::AccountRemoveFromLikedVideos {
            video_id: "aqz-KE-bpKQ".into(),
        };
        app.apply_actions(vec![unlike.clone()], &ctx);
        app.apply_actions(vec![unlike.clone()], &ctx);
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
        }));
        assert_eq!(mock.mutation_requests().len(), 3);

        // After settling, an explicit re-issue is allowed (never automatic).
        app.apply_actions(vec![unlike.clone()], &ctx);
        assert!(app.account_playlist_mutation_in_flight.is_some());
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
        }));
        assert_eq!(mock.mutation_requests().len(), 4);
    }

    #[test]
    fn account_liked_removal_reuses_unlike_and_refreshes_the_list() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        // Settle the Liked-videos list with two entries.
        open_liked(&mut app, &ctx);
        send_liked_page(
            &app,
            vec![
                liked_card("aqz-KE-bpKQ", "Liked one", false),
                liked_card("5qap5aO4i9A", "Liked two", true),
            ],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_liked.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountRemoveFromLikedVideos {
                video_id: "aqz-KE-bpKQ".into(),
            }],
            &ctx,
        );
        // The removal reuses the existing verified unlike operation: the
        // request is exactly `like/removelike` with the video target.
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_liked.gen_id != gen_before
        }));
        let req = mock.mutation_requests().join("");
        assert!(req.contains("like/removelike"), "{req}");
        assert!(
            req.contains("\"target\":{\"videoId\":\"aqz-KE-bpKQ\"}"),
            "{req}"
        );
        // The Liked-videos list rebuilt fresh (the settled rebuild is in
        // flight / replaced by the fresh upstream page).
        assert!(app.account_liked.in_flight || app.account_liked.loaded);
        assert!(app.account_liked.entries.is_empty() || app.account_liked.gen_id != gen_before);
        assert_eq!(
            app.status_note.as_deref(),
            Some("Removed rating on your YouTube account.")
        );
    }

    #[test]
    fn account_liked_removal_from_watch_syncs_like_state_and_marks_list_stale() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        // The never-loaded Liked-videos list only turns stale (dirty) — the
        // next activation rebuilds it fresh. The user is watching the
        // video whose like is removed (the watch page reports the
        // account like state).
        app.navigate(Route::Watch("aqz-KE-bpKQ".into()), &ctx);
        assert!(!app.account_liked.loaded);
        app.account_rating
            .confirm_for("aqz-KE-bpKQ", crate::api::AccountRating::Liked);
        app.apply_actions(
            vec![UiAction::AccountRemoveFromLikedVideos {
                video_id: "aqz-KE-bpKQ".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
        }));
        assert_eq!(
            app.account_rating.liked_flag(),
            None,
            "the video's account like status synchronizes after the removal"
        );
        assert!(
            app.account_liked.dirty,
            "a never-loaded Liked list turns stale instead of fetching"
        );
        // The stale list rebuilds on the next activation.
        let gen_before = app.account_liked.gen_id;
        open_liked(&mut app, &ctx);
        assert!(app.account_liked.gen_id != gen_before);
        assert!(app.account_liked.in_flight);
    }

    #[test]
    fn account_liked_removal_preserves_local_favorites_and_is_identity_isolated() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        // A settled local-library footprint to compare against (queue,
        // favorites/collections, history, watched) — the account unlike
        // must never touch the local Favorites collection or any other
        // local library state (a separate local library).
        let queue_before = app.lib.queue.clone();
        let collections_before = app.lib.collections.clone();
        let history_before = app.lib.history_items.len();
        let watched_before = app.lib.watched_ids.clone();

        // Private sessions never issue the account unlike.
        app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);
        app.apply_actions(
            vec![UiAction::AccountRemoveFromLikedVideos {
                video_id: "aqz-KE-bpKQ".into(),
            }],
            &ctx,
        );
        assert!(app.account_playlist_mutation_in_flight.is_none());
        assert_eq!(mock.mutation_requests().len(), 0);
        app.apply_actions(vec![UiAction::TogglePrivateSession], &ctx);

        // Local-profile browsing with the account connected is refused too.
        let mut local = mock.app();
        local.browsing_identity = crate::app::identity::BrowsingIdentity::Local(1);
        local.apply_actions(
            vec![UiAction::AccountRemoveFromLikedVideos {
                video_id: "aqz-KE-bpKQ".into(),
            }],
            &ctx,
        );
        assert!(local.account_playlist_mutation_in_flight.is_none());

        // The account-identity removal goes through and the local library
        // (Favorites included) stays untouched.
        app.apply_actions(
            vec![UiAction::AccountRemoveFromLikedVideos {
                video_id: "aqz-KE-bpKQ".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlist_mutation_in_flight.is_none()
        }));
        assert_eq!(app.lib.queue, queue_before);
        assert_eq!(app.lib.collections, collections_before);
        assert_eq!(app.lib.history_items.len(), history_before);
        assert_eq!(app.lib.watched_ids, watched_before);
    }

    #[test]
    fn part2_mutations_reject_stale_epoch_answers() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        // A deletion in flight followed by an account switch: the stale
        // confirmed answer must never remove the playlist from the new
        // session's views or refresh its list.
        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Doomed")],
            None,
        );
        app.drain_messages(&ctx);
        app.apply_actions(
            vec![UiAction::AccountDeletePlaylist {
                playlist_id: "PLmock000000000000000".into(),
            }],
            &ctx,
        );
        assert!(app.account_playlist_mutation_in_flight.is_some());
        let old_epoch = app.account_epoch;
        // The real sign-out path: the backend clears the session (bumping
        // the epoch), aborts in-flight tasks and the app resets the
        // account-scoped UI.
        app.account_epoch = app.backend.sign_out();
        app.reset_account_session_ui();
        assert!(app.account_playlist_mutation_in_flight.is_none());
        let gen_after_reset = app.account_playlists.gen_id;
        app.backend.send_test(BgMessage::AccountActionDone {
            epoch: old_epoch,
            video_id: None,
            action: crate::api::AccountActionKind::DeleteAccountPlaylist {
                playlist_id: "PLmock000000000000000".into(),
            },
            res: Ok(crate::api::AccountMutationOutcome::PlaylistDeleted {
                playlist_id: "PLmock000000000000000".into(),
            }),
        });
        app.drain_messages(&ctx);
        assert!(
            app.status_note.is_none(),
            "a stale account's deletion answer never applies"
        );
        assert_eq!(
            app.account_playlists.gen_id, gen_after_reset,
            "a stale answer never refreshes the new session's list"
        );
        assert!(!app.account_playlists.in_flight);

        // The ambiguous-answer outcome is epoch-guarded the same way: a
        // stale unconfirmed answer never refreshes the new session either.
        app.backend.send_test(BgMessage::AccountActionDone {
            epoch: old_epoch,
            video_id: None,
            action: crate::api::AccountActionKind::DeleteAccountPlaylist {
                playlist_id: "PLmock000000000000000".into(),
            },
            res: Ok(
                crate::api::AccountMutationOutcome::PlaylistDeleteUnconfirmed {
                    playlist_id: "PLmock000000000000000".into(),
                },
            ),
        });
        app.drain_messages(&ctx);
        assert!(app.status_note.is_none());
        assert_eq!(app.account_playlists.gen_id, gen_after_reset);
        assert!(!app.account_playlists.in_flight);
    }

    #[test]
    fn confirmed_add_converges_the_list_count_to_the_advertised_post_mutation_total() {
        let ctx = egui::Context::default();
        // The list advertises "10 videos" for the mutated playlist; the
        // first read after the confirmed add still says 10 (read-after-write
        // lag), the second says 11 — the count converges to the genuine
        // upstream value, never a locally calculated total.
        let stale = account_playlists_body_with_counts(&[("PLmock000000000000000", "Mutable", 10)]);
        let fresh = account_playlists_body_with_counts(&[("PLmock000000000000000", "Mutable", 11)]);
        let mock = PlaylistMutationMock::spawn_with_playlist_pages(vec![stale, fresh]);
        let mut app = mock.app();

        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Mutable")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        // A confirmed Short add to the playlist…
        app.apply_actions(
            vec![UiAction::AccountAddVideoToPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                video_id: "short000001".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
        }));
        // …refreshes the list immediately and converges the playlist
        // header's advertised count to the post-add total.
        assert_eq!(
            app.account_playlists.entries[0].advertised_count(),
            Some(11),
            "the list count reflects the confirmed add (10 + 1)"
        );
        assert_eq!(
            app.account_playlists.entries[0].link.video_count,
            "11 videos"
        );
        assert_eq!(
            mock.playlist_list_requests(),
            2,
            "the stale count read retried once, then stopped"
        );
        assert_eq!(
            app.status_note.as_deref(),
            Some("Added to your Google account playlist.")
        );
        // Settled: no further polling.
        std::thread::sleep(std::time::Duration::from_millis(100));
        app.drain_messages(&ctx);
        assert_eq!(mock.playlist_list_requests(), 2);
    }

    #[test]
    fn confirmed_add_count_convergence_is_bounded_and_honest() {
        let ctx = egui::Context::default();
        // The aggregation never converges (it keeps advertising the stale
        // "10 videos"): the bounded refresh gives up after its attempt
        // budget and settles the latest authoritative upstream page.
        let stale = account_playlists_body_with_counts(&[("PLmock000000000000000", "Mutable", 10)]);
        let mock = PlaylistMutationMock::spawn_with_playlist_pages(vec![stale.clone(); 5]);
        let mut app = mock.app();

        open_playlists(&mut app, &ctx);
        send_playlists_page(
            &app,
            vec![playlist_entry("PLmock000000000000000", "Mutable")],
            None,
        );
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountAddVideoToPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                video_id: "short000001".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
        }));
        // The final upstream page is authoritative (honest give-up).
        assert_eq!(
            app.account_playlists.entries[0].advertised_count(),
            Some(10)
        );
        assert_eq!(mock.playlist_list_requests(), 5);
        std::thread::sleep(std::time::Duration::from_millis(100));
        app.drain_messages(&ctx);
        assert_eq!(mock.playlist_list_requests(), 5);
    }

    #[test]
    fn confirmed_add_with_unparseable_pre_count_falls_back_to_a_plain_refresh() {
        let ctx = egui::Context::default();
        let list = account_playlists_body_with_counts(&[("PLmock000000000000000", "Mutable", 10)]);
        let mut app = PlaylistMutationMock::spawn_with_playlist_pages(vec![list]).app();

        // A formatted pre-count ("1.2K videos") cannot verify convergence —
        // the plain single-read rebuild still replaces the list with the
        // authoritative upstream page.
        open_playlists(&mut app, &ctx);
        let mut entry = playlist_entry("PLmock000000000000000", "Mutable");
        entry.link.video_count = "1.2K videos".into();
        send_playlists_page(&app, vec![entry], None);
        app.drain_messages(&ctx);
        let gen_before = app.account_playlists.gen_id;
        app.guest_stub_transports = false;

        app.apply_actions(
            vec![UiAction::AccountAddVideoToPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                video_id: "short000001".into(),
            }],
            &ctx,
        );
        assert!(wait_mutation_settle(&mut app, |app| {
            app.account_playlists.gen_id != gen_before
                && app.account_playlists.loaded
                && !app.account_playlists.in_flight
        }));
        assert_eq!(
            app.account_playlists.entries[0].advertised_count(),
            Some(10),
            "the authoritative upstream page settled the session"
        );
    }

    #[test]
    fn never_loaded_list_stays_dirty_after_a_confirmed_item_mutation() {
        let ctx = egui::Context::default();
        let mock = PlaylistMutationMock::spawn();
        let mut app = mock.app();

        // The account playlists list was never loaded this session: the
        // confirmed add only marks it stale (no pointless fetch); the next
        // activation rebuilds it fresh.
        assert!(!app.account_playlists.loaded);
        app.backend.send_test(BgMessage::AccountActionDone {
            epoch: app.account_epoch,
            video_id: None,
            action: crate::api::AccountActionKind::AddToPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                video_id: "short000001".into(),
            },
            res: Ok(crate::api::AccountMutationOutcome::Applied),
        });
        app.drain_messages(&ctx);
        assert!(app.account_playlists.dirty);
        assert!(!app.account_playlists.in_flight);
        assert_eq!(mock.playlist_list_requests(), 0);
        let gen_before = app.account_playlists.gen_id;
        open_playlists(&mut app, &ctx);
        assert!(app.account_playlists.gen_id != gen_before);
        assert!(app.account_playlists.in_flight);
    }
}

/// The account library session bound (imported from the app module for the
/// cap test above).
fn account_library_tests_cap() -> usize {
    super::account_library::ACCOUNT_LIBRARY_MAX_ITEMS
}

// ---------------------------------------------------------------------------
// Browsing identities — independent identities & private-session isolation
// ---------------------------------------------------------------------------

mod browsing_identity_tests {
    use super::*;
    use crate::api::BrowsingScope;

    // Browsing identities: the app's identity module is two levels up from
    // this nested test module.
    use super::super::identity::BrowsingIdentity;

    /// A connected Google session on a headless app whose browsing identity
    /// is then selectable (the way a real sign-in selects the account).
    fn app_with_connected_account() -> YtApp {
        let mut app = YtApp::new_headless();
        let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@alice".into()));
        app.account_epoch = app.backend.api.set_account(Some(sess));
        // The headless identity stays the derived Local(1) until a test
        // selects the account through the production action path — the
        // "connected but browsing locally" example shape.
        app
    }

    /// Selects the account browsing identity through the production action
    /// path (the exact `UiAction` the frontend phase will emit), on a
    /// non-discovery route so no network fetch competes with the injected
    /// answers below.
    fn select_account_identity(app: &mut YtApp, ctx: &egui::Context) {
        app.navigate(Route::Queue, ctx);
        app.apply_actions(vec![UiAction::SelectAccountBrowsing], ctx);
    }

    /// Selects a local browsing identity through the production action path.
    fn select_local_identity(app: &mut YtApp, profile_id: i64, ctx: &egui::Context) {
        app.navigate(Route::Queue, ctx);
        app.apply_actions(vec![UiAction::SwitchProfile(profile_id)], ctx);
    }

    fn feed_msg(app: &YtApp, cards: Vec<VideoCard>) {
        feed_tab_msg(app, BrowseTab::Home, cards);
    }

    fn feed_tab_msg(app: &YtApp, tab: BrowseTab, cards: Vec<VideoCard>) {
        app.backend.send_test(BgMessage::Feed {
            epoch: app.account_epoch,
            gen_id: app.list_gen,
            tab,
            cards: Ok(crate::api::BrowsePage {
                videos: cards,
                ..Default::default()
            }),
        });
    }

    fn home_cards(n: usize, tag: &str) -> Vec<VideoCard> {
        (0..n)
            .map(|i| VideoCard {
                id: format!("{tag}{i:07}"),
                title: format!("{tag} {i}"),
                ..Default::default()
            })
            .collect()
    }

    fn on_home(app: &mut YtApp) {
        // Hand-set the current route to Feed(Home) without activating it
        // (tests inject their own Feed answers; the guards only check
        // epoch + generation + route).
        app.history.clear();
        app.history.push(Route::Feed(BrowseTab::Home));
        app.hist_idx = 0;
    }

    // 1. Google account browsing: authenticated scope, account routes and
    //    library actions available, feed applies directly (no guest gate).
    #[test]
    fn google_account_browsing_is_authenticated_and_unlocks_account_routes() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_account_identity(&mut app, &ctx);
        assert!(app.account_connected(), "account stays connected");
        assert!(app.browsing_as_account());
        assert!(app.authenticated_browsing());
        assert_eq!(app.backend.api.browsing_scope(), BrowsingScope::Account);
        // Account-only routes accessible for the account identity.
        assert!(app.route_accessible(&Route::AccountPlaylists));
        assert!(app.route_accessible(&Route::AccountLikedVideos));
        assert!(app.route_accessible(&Route::Feed(BrowseTab::History)));
        assert!(app.route_accessible(&Route::Feed(BrowseTab::Subscriptions)));
        assert!(app.route_accessible(&Route::Feed(BrowseTab::WatchLater)));
        // The account library is available (account identity, non-private).
        // `account_library_available` is private; the runner gate it drives
        // is asserted indirectly through the accessible routes above.
        // The cache scope: account browsing never persists feeds.
        assert_eq!(app.browsing_cache_profile(), None);
        assert!(!app.browsing_cache_meta());
        // The account Home applies its cards directly (no guest gate).
        on_home(&mut app);
        feed_msg(&app, home_cards(2, "acc"));
        app.drain_messages(&ctx);
        assert_eq!(app.feed_cards.len(), 2, "account feed cards apply");
    }

    // 2. Two independent local profiles while the Google account remains
    //    connected: anonymous scopes keyed per profile, guest gates apply.
    #[test]
    fn two_local_profiles_browse_anonymously_while_account_stays_connected() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_local_identity(&mut app, 1, &ctx);
        assert!(app.account_connected(), "the account stays connected");
        assert!(!app.browsing_as_account(), "browsing is anonymous");
        assert_eq!(
            app.backend.api.browsing_scope(),
            BrowsingScope::Local(1),
            "profile 1 browses through its own anonymous scope"
        );
        assert_eq!(app.lib.active_profile_id, 1);
        assert_eq!(app.browsing_cache_profile(), Some(1));
        assert!(
            app.browsing_cache_meta(),
            "anonymous browsing caches locally"
        );
        // Account-only destinations stay inaccessible while browsing locally.
        assert!(!app.route_accessible(&Route::AccountPlaylists));
        assert!(!app.route_accessible(&Route::Feed(BrowseTab::History)));
        assert!(!app.route_accessible(&Route::Feed(BrowseTab::Subscriptions)));
        assert!(!app.route_accessible(&Route::Feed(BrowseTab::WatchLater)));
        // Public destinations stay reachable.
        assert!(app.route_accessible(&Route::Feed(BrowseTab::Home)));
        assert!(app.route_accessible(&Route::Feed(BrowseTab::Music)));

        // Switching to the second local profile re-keys the scope.
        select_local_identity(&mut app, 2, &ctx);
        assert!(app.account_connected());
        assert_eq!(app.backend.api.browsing_scope(), BrowsingScope::Local(2));
        assert_eq!(app.lib.active_profile_id, 2);
        assert_eq!(app.browsing_cache_profile(), Some(2));
        assert!(!app.route_accessible(&Route::AccountPlaylists));
    }

    // 3. Google -> local -> Google switching: content resets each hop, the
    //    scope follows, and late answers from a previous identity are
    //    rejected by the epoch/generation guards.
    #[test]
    fn google_local_google_round_trip_switches_identity_scope_and_content() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_account_identity(&mut app, &ctx);
        on_home(&mut app);
        feed_msg(&app, home_cards(3, "acc"));
        app.drain_messages(&ctx);
        assert_eq!(app.feed_cards.len(), 3);

        // Google -> local: the account feed is removed immediately, the
        // scope switches, the epoch bumps.
        let account_epoch_before = app.account_epoch;
        select_local_identity(&mut app, 1, &ctx);
        assert_eq!(app.backend.api.browsing_scope(), BrowsingScope::Local(1));
        assert!(app.account_epoch > account_epoch_before, "epoch bumped");
        assert!(
            app.feed_cards.is_empty() && app.discovery.snapshots.is_empty(),
            "the previous identity's content and snapshots are gone"
        );
        // A late account-identity answer must never apply.
        app.backend.send_test(BgMessage::Feed {
            epoch: account_epoch_before,
            gen_id: app.list_gen,
            tab: BrowseTab::Home,
            cards: Ok(crate::api::BrowsePage {
                videos: home_cards(1, "stale"),
                ..Default::default()
            }),
        });
        app.drain_messages(&ctx);
        assert!(
            app.feed_cards.is_empty(),
            "a late answer from the previous identity is rejected"
        );

        // Local -> Google: back to the account identity and scope.
        select_account_identity(&mut app, &ctx);
        assert_eq!(app.backend.api.browsing_scope(), BrowsingScope::Account);
        assert!(app.browsing_as_account());
        assert!(app.route_accessible(&Route::AccountPlaylists));
        on_home(&mut app);
        feed_msg(&app, home_cards(2, "acc2"));
        app.drain_messages(&ctx);
        assert_eq!(app.feed_cards.len(), 2, "account feed applies again");
    }

    // 4. Local profile A -> B: content, snapshots and guest sessions reset,
    //    the storage profile follows, the account stays connected.
    #[test]
    fn local_profile_a_to_b_switch_resets_content_and_rekeys_scope() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_local_identity(&mut app, 1, &ctx);
        on_home(&mut app);
        feed_msg(&app, home_cards(2, "p1"));
        app.drain_messages(&ctx);
        assert_eq!(app.feed_cards.len(), 2);
        let guest_gen_before = app.guest_feed.request_gen;

        select_local_identity(&mut app, 2, &ctx);
        assert_eq!(app.lib.active_profile_id, 2);
        assert_eq!(app.backend.api.browsing_scope(), BrowsingScope::Local(2));
        assert!(
            app.feed_cards.is_empty(),
            "profile A's rendered feed is gone"
        );
        assert!(app.discovery.snapshots.is_empty(), "no shared snapshots");
        assert!(
            app.guest_feed.request_gen > guest_gen_before,
            "the guest build generation is rejected"
        );
        assert!(app.guest_feed.applied_state.is_none());
        assert!(app.account_connected(), "account stays connected");
    }

    // 5. Private-mode entry and exit with the account identity: the
    //    personalized account feed is removed immediately, the scope is
    //    fully isolated while private, and exiting restores the account
    //    identity (the previously reported bug).
    #[test]
    fn private_mode_entry_and_exit_with_account_identity_restores_correctly() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_account_identity(&mut app, &ctx);
        on_home(&mut app);
        feed_msg(&app, home_cards(4, "acc"));
        app.drain_messages(&ctx);
        assert_eq!(app.feed_cards.len(), 4);
        // Give the account Home a snapshot too (cross-identity snapshot
        // reuse must be prevented).
        app.navigate(Route::Feed(BrowseTab::Music), &ctx);
        feed_tab_msg(&app, BrowseTab::Music, home_cards(2, "m"));
        app.drain_messages(&ctx);
        assert_eq!(app.feed_cards.len(), 2);

        // Enter private mode: the account's personalized feed (rendered
        // content, route snapshots, continuation state) is removed and the
        // scope becomes fully isolated anonymous.
        app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
        app.drain_messages(&ctx);
        assert!(app.lib.private_mode);
        assert_eq!(app.backend.api.browsing_scope(), BrowsingScope::Private);
        assert!(
            app.feed_cards.is_empty() && app.discovery.page.videos.is_empty(),
            "the account's personalized content is cleared on entry"
        );
        assert!(
            app.discovery.snapshots.is_empty(),
            "no route snapshot can restore the account feed while private"
        );
        assert!(app.account_connected(), "the account stays connected");
        assert!(!app.browsing_as_account() || !app.authenticated_browsing());
        assert!(!app.authenticated_browsing(), "no credentialed browsing");
        // Account mutations and routes stay inaccessible while private.
        assert!(!app.route_accessible(&Route::AccountPlaylists));

        // Exit private mode: the selected (account) identity is restored —
        // the scope returns to Account, and the account routes re-open.
        app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
        app.drain_messages(&ctx);
        assert!(!app.lib.private_mode);
        assert_eq!(app.backend.api.browsing_scope(), BrowsingScope::Account);
        assert!(app.browsing_as_account());
        assert!(app.route_accessible(&Route::AccountPlaylists));
        assert_eq!(
            app.browsing_identity,
            BrowsingIdentity::Account,
            "exiting private mode restores the previous identity"
        );
    }

    // 5b. Private mode with a local identity: the same override contract.
    #[test]
    fn private_mode_with_local_identity_overrides_and_restores() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_local_identity(&mut app, 3, &ctx);
        assert_eq!(app.backend.api.browsing_scope(), BrowsingScope::Local(3));
        app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
        app.drain_messages(&ctx);
        assert_eq!(app.backend.api.browsing_scope(), BrowsingScope::Private);
        app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
        app.drain_messages(&ctx);
        assert_eq!(
            app.backend.api.browsing_scope(),
            BrowsingScope::Local(3),
            "exit restores the local identity"
        );
    }

    // 6. Anonymous requests never carry authenticated credentials: verified
    //    against a loopback mock origin at the API level
    //    (`api::innertube::tests::browsing_scope_local_requests_stay_anonymous_and_isolated`).
    //    Here: the watch-history upstream report (an account-identity
    //    action) never fires while browsing locally or privately, even with
    //    the account connected — history attribution follows the identity.
    #[test]
    fn upstream_watch_history_never_reports_for_local_or_private_browsing() {
        let ctx = egui::Context::default();
        let id = "aqz-KE-bpKQ";
        let mut app = app_with_connected_account();

        // Local browsing with a connected account: no upstream report.
        select_local_identity(&mut app, 1, &ctx);
        app.watch = Some(mock_watch(id, "Local Watch"));
        app.load_stream_quality(QualityMode::Auto, None, false, false);
        assert!(!app.upstream_watch_reported);
        assert_eq!(
            app.upstream_watch_report_due(),
            None,
            "a connected account while browsing locally never reports watches"
        );

        // Account browsing: reported exactly once (the existing gate). A
        // fresh load re-arms the one-shot latch the same way production
        // does across a video switch.
        select_account_identity(&mut app, &ctx);
        app.load_stream_quality(QualityMode::Auto, None, false, false);
        assert!(
            !app.upstream_watch_reported,
            "re-armed after the identity switch"
        );
        assert_eq!(app.upstream_watch_report_due(), Some(id.to_owned()));

        // Private session: never reported.
        let mut app = app_with_connected_account();
        select_account_identity(&mut app, &ctx);
        app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
        app.drain_messages(&ctx);
        app.watch = Some(mock_watch(id, "Private Watch"));
        app.load_stream_quality(QualityMode::Auto, None, false, false);
        assert_eq!(app.upstream_watch_report_due(), None);
    }

    // 7. Independent Home and Shorts sessions across identities: the Shorts
    //    feed rebuilds anonymously for local/private browsing and
    //    credentialed only for the account identity.
    #[test]
    fn shorts_feed_identity_key_follows_the_browsing_identity() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_account_identity(&mut app, &ctx);
        assert!(
            !app.shorts_feed.anonymous,
            "account Shorts are credentialed"
        );
        // Start the account-era session so its identity keys are recorded.
        app.start_shorts_feed(&ctx);
        let account_key_epoch = app.shorts_feed.account_epoch;

        // Local browsing: the account-era session is dropped (identity keys
        // mismatch) and the next build is anonymous.
        select_local_identity(&mut app, 2, &ctx);
        assert!(
            app.shorts_feed.entries.is_empty(),
            "the account-era Shorts session content is gone"
        );
        assert!(
            app.shorts_feed.account_epoch != account_key_epoch
                || app.shorts_feed.profile_epoch != app.lib.profile_epoch,
            "the account-era Shorts session is not reusable while local"
        );
        app.start_shorts_feed(&ctx);
        assert!(
            app.shorts_feed.anonymous,
            "local-profile Shorts build over the anonymous request path"
        );

        // Private browsing: anonymous too, and identities never share it.
        app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
        app.drain_messages(&ctx);
        app.start_shorts_feed(&ctx);
        assert!(app.shorts_feed.anonymous);
    }

    // 8. Cache and route snapshot isolation: local browsing caches under
    //    its profile-scoped keys only; snapshots never cross identities.
    #[test]
    fn cache_scope_and_snapshots_isolate_identities() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_local_identity(&mut app, 1, &ctx);
        assert_eq!(app.browsing_cache_profile(), Some(1));
        // Private latching (a watch route opened while private) keeps the
        // cache off entirely.
        app.lib.private_route = true;
        assert_eq!(app.browsing_cache_profile(), None);
        assert!(!app.browsing_cache_meta());
        app.lib.private_route = false;
        assert_eq!(app.browsing_cache_profile(), Some(1));
        // A snapshot saved under one identity never serves another.
        app.navigate(Route::Feed(BrowseTab::Music), &ctx);
        assert!(!app.discovery.snapshots.is_empty() || app.discovery.owner.is_some());
        select_account_identity(&mut app, &ctx);
        assert!(
            app.discovery.snapshots.is_empty(),
            "identity switches drop every route snapshot"
        );
        assert_eq!(app.browsing_cache_profile(), None);
    }

    // 9. Stale asynchronous response rejection after an identity switch:
    //    the epoch bump rejects the previous identity's late answers (the
    //    round-trip test covers the Feed answer; this covers the discovery
    //    generation path too).
    #[test]
    fn stale_responses_from_previous_identity_are_rejected() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_local_identity(&mut app, 1, &ctx);
        let stale_epoch = app.account_epoch;
        let stale_gen = app.list_gen;
        select_local_identity(&mut app, 2, &ctx);
        on_home(&mut app);
        // A late answer carrying the profile-1 epoch must be dropped.
        app.backend.send_test(BgMessage::Feed {
            epoch: stale_epoch,
            gen_id: stale_gen,
            tab: BrowseTab::Home,
            cards: Ok(crate::api::BrowsePage {
                videos: home_cards(1, "late"),
                ..Default::default()
            }),
        });
        app.drain_messages(&ctx);
        assert!(app.feed_cards.is_empty(), "stale identity answer rejected");
        // The current identity's answer applies.
        feed_msg(&app, home_cards(1, "fresh"));
        app.drain_messages(&ctx);
        assert_eq!(app.feed_cards.len(), 1);
    }

    // 10. Account mutation restrictions: with the account connected but
    //     browsing a local profile (or privately), account playlist
    //     mutations are refused locally, request-free.
    #[test]
    fn account_mutations_refused_while_browsing_locally_or_privately() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_local_identity(&mut app, 1, &ctx);
        app.create_account_playlist("Nope", crate::api::PlaylistPrivacy::Private, &ctx);
        app.add_video_to_account_playlist("PLabc123", "aqz-KE-bpKQ", &ctx);
        app.remove_account_playlist_item("PLabc123", "set123", &ctx);
        assert!(
            app.account_playlist_mutation_in_flight.is_none(),
            "no mutation starts while browsing locally"
        );
        // The account library sessions stay unloaded (no credentialed fetch).
        assert!(!app.account_playlists.loaded && !app.account_playlists.in_flight);
        assert!(!app.account_liked.loaded && !app.account_liked.in_flight);

        // Private session: same refusal with the account identity selected.
        let mut app = app_with_connected_account();
        select_account_identity(&mut app, &ctx);
        app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
        app.drain_messages(&ctx);
        app.create_account_playlist("Nope", crate::api::PlaylistPrivacy::Private, &ctx);
        app.add_video_to_account_playlist("PLabc123", "aqz-KE-bpKQ", &ctx);
        app.remove_account_playlist_item("PLabc123", "set123", &ctx);
        assert!(app.account_playlist_mutation_in_flight.is_none());
    }

    // 11. Configuration migration and restart persistence: the persisted
    //     preference selects the startup identity, and a never-touched
    //     legacy configuration keeps the derived behaviour. (The config-file
    //     round-trip itself is covered by the storage tests.)
    #[test]
    fn stored_identity_preference_selects_the_startup_identity() {
        let ctx = egui::Context::default();
        // Legacy (None) + connected session -> derived account behaviour.
        let cfg = crate::storage::GlobalConfig::default();
        assert_eq!(cfg.browsing_identity, None);
        let app = YtApp::new_headless_with_cfg(cfg);
        assert_eq!(
            app.browsing_identity,
            BrowsingIdentity::Local(1),
            "headless apps start local (no connected session at construction)"
        );

        // An explicit local selection survives even when a session is
        // installed afterwards and the sign-in lands: `account_signed_in`
        // keeps local browsing.
        let cfg = crate::storage::GlobalConfig {
            browsing_identity: Some(crate::storage::BrowsingIdentityPref::Local),
            ..Default::default()
        };
        let mut app = YtApp::new_headless_with_cfg(cfg);
        assert_eq!(app.browsing_identity, BrowsingIdentity::Local(1));
        let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@alice".into()));
        app.account_epoch = app.backend.api.set_account(Some(sess));
        app.browsing_identity = BrowsingIdentity::Local(1);
        // The production sign-in hook honours the explicit local selection.
        app.account_signed_in(&ctx);
        assert_eq!(
            app.browsing_identity,
            BrowsingIdentity::Local(1),
            "an explicit local selection survives a sign-in"
        );
        // Sign-out from the account identity falls back to the local profile.
        let mut app = app_with_connected_account();
        select_account_identity(&mut app, &ctx);
        app.account_signed_out(&ctx);
        assert_eq!(
            app.browsing_identity,
            BrowsingIdentity::Local(app.lib.active_profile_id)
        );
    }

    // 12. The frontend contract's action path: SwitchProfile selects the
    //     local identity even when the profile id equals the active one
    //     (returning from account browsing to the same profile).
    #[test]
    fn switch_profile_action_selects_local_identity_for_the_same_profile() {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        select_account_identity(&mut app, &ctx);
        assert!(app.browsing_as_account());
        app.apply_actions(vec![UiAction::SwitchProfile(1)], &ctx);
        assert!(!app.browsing_as_account());
        assert_eq!(app.backend.api.browsing_scope(), BrowsingScope::Local(1));
        assert!(app.account_connected());
        // Selecting the account without a connected session is a no-op.
        let mut guest = YtApp::new_headless();
        guest.apply_actions(vec![UiAction::SelectAccountBrowsing], &ctx);
        assert_eq!(
            guest.browsing_identity,
            BrowsingIdentity::Local(1),
            "no implicit sign-in is issued"
        );
    }

    // 13. T1b: legacy `None` preference defaults to the connected Google
    //     account on startup; explicit `Local` or disconnected sessions stay local.
    #[test]
    fn resolve_browsing_identity_defaults_to_connected_account_on_legacy_none() {
        use super::super::identity::resolve_browsing_identity;
        use crate::storage::BrowsingIdentityPref;
        assert_eq!(
            resolve_browsing_identity(None, true, 1),
            BrowsingIdentity::Account
        );
        assert_eq!(
            resolve_browsing_identity(None, false, 1),
            BrowsingIdentity::Local(1)
        );
        assert_eq!(
            resolve_browsing_identity(Some(BrowsingIdentityPref::Local), true, 2),
            BrowsingIdentity::Local(2)
        );
        assert_eq!(
            resolve_browsing_identity(Some(BrowsingIdentityPref::Account), true, 2),
            BrowsingIdentity::Account
        );
        assert_eq!(
            resolve_browsing_identity(Some(BrowsingIdentityPref::Account), false, 2),
            BrowsingIdentity::Local(2)
        );
    }

    // 14. T8: switching identities or toggling private mode stops and clears
    //     active or docked feed-sourced Shorts and rebuilds a fresh feed on
    //     the post-switch scope/epoch without touching normal Watch playback.
    #[test]
    fn switching_identity_or_private_mode_clears_active_and_docked_short_but_preserves_normal_watch()
     {
        let ctx = egui::Context::default();
        let mut app = app_with_connected_account();
        app.guest_stub_transports = true;

        let arm_short = |app: &mut YtApp, id: &str| {
            app.history.clear();
            app.history.push(Route::Shorts(id.into()));
            app.hist_idx = 0;
            app.shorts.feed_sourced = true;
            app.watch = Some(mock_watch(id, "Active Short"));
            app.loading_watch = true;
            app.desktop.pip_open = true;
        };

        // Account -> Local(1) while viewing a Short.
        select_account_identity(&mut app, &ctx);
        arm_short(&mut app, "oldShort001");
        app.apply_actions(vec![UiAction::SwitchProfile(1)], &ctx);
        assert!(app.watch.is_none());
        assert!(!app.loading_watch);
        assert!(!app.desktop.pip_open);
        assert!(!app.shorts.feed_sourced);
        assert_eq!(app.current_route(), &Route::ShortsFeed);
        assert!(app.shorts_feed.in_flight);
        assert!(app.shorts_feed.anonymous);
        assert_eq!(app.shorts_feed.account_epoch, app.account_epoch);

        // Local(1) -> Local(2) while viewing a Short.
        arm_short(&mut app, "locShort002");
        app.apply_actions(vec![UiAction::SwitchProfile(2)], &ctx);
        assert!(app.watch.is_none());
        assert!(!app.shorts.feed_sourced);
        assert_eq!(app.current_route(), &Route::ShortsFeed);
        assert!(app.shorts_feed.in_flight);
        assert!(app.shorts_feed.anonymous);
        assert_eq!(app.shorts_feed.account_epoch, app.account_epoch);

        // Toggle private mode while viewing a Short (must start on post-toggle epoch).
        arm_short(&mut app, "privShort03");
        app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
        assert!(app.lib.private_mode);
        assert!(app.watch.is_none());
        assert!(!app.shorts.feed_sourced);
        assert_eq!(app.current_route(), &Route::ShortsFeed);
        assert!(app.shorts_feed.in_flight);
        assert!(app.shorts_feed.anonymous);
        assert_eq!(app.shorts_feed.account_epoch, app.account_epoch);

        // Exit private mode, dock a feed-sourced Short on Home, then switch to Account.
        app.handle_library_action(UiAction::TogglePrivateSession, &ctx);
        on_home(&mut app);
        app.shorts.feed_sourced = true;
        app.watch = Some(mock_watch("dockShort04", "Docked Short"));
        app.apply_actions(vec![UiAction::SelectAccountBrowsing], &ctx);
        assert!(app.watch.is_none());
        assert!(!app.shorts.feed_sourced);
        assert_eq!(app.current_route(), &Route::Feed(BrowseTab::Home));

        // Normal Watch playback is unaffected by identity switching.
        app.shorts.feed_sourced = true;
        app.navigate(Route::Watch("normalVid01".into()), &ctx);
        assert!(!app.shorts.feed_sourced);
        app.watch = Some(mock_watch("normalVid01", "Normal Video"));
        app.apply_actions(vec![UiAction::SwitchProfile(1)], &ctx);
        assert!(
            app.watch
                .as_ref()
                .is_some_and(|w| w.streams.video_id == "normalVid01"),
            "unrelated normal Watch playback stays untouched"
        );
    }

    // 15. T9: browsing as the Google account never records into local profile
    //     watch history, even if `discard_watch_progress` is false.
    #[test]
    fn account_browsing_does_not_record_local_watch_history_while_local_does() {
        let dir = TestStorageDir::new("bi-t9-history");
        let ctx = egui::Context::default();
        {
            let mut app = YtApp::new_headless_with_storage(&dir.0);
            wait_snapshot_ready(&mut app);
            let sess = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@alice".into()));
            app.account_epoch = app.backend.api.set_account(Some(sess));
            select_account_identity(&mut app, &ctx);
            app.lib.discard_watch_progress = false;
            app.watch = Some(mock_watch("accVid00001", "Account Video"));
            app.playback.phase = crate::mpv::state::PlaybackPhase::Playing;
            app.status.duration = 200.0;
            app.status.seekable = true;
            app.status.time_pos = 45.0;
            app.flush_playback_progress(true);

            select_local_identity(&mut app, 1, &ctx);
            app.lib.discard_watch_progress = false;
            app.watch = Some(mock_watch("locVid00001", "Local Video"));
            app.playback.phase = crate::mpv::state::PlaybackPhase::Playing;
            app.status.duration = 200.0;
            app.status.seekable = true;
            app.status.time_pos = 45.0;
            app.flush_playback_progress(true);
            app.flush_and_shutdown_storage();
        }
        let mut reopened = YtApp::new_headless_with_storage(&dir.0);
        wait_snapshot_ready(&mut reopened);
        assert!(
            !reopened
                .lib
                .history_items
                .iter()
                .any(|h| h.video_id == "accVid00001"),
            "Google account watch must not leak into local profile history"
        );
        assert!(
            reopened
                .lib
                .history_items
                .iter()
                .any(|h| h.video_id == "locVid00001"),
            "local profile watch continues to record normally"
        );
    }
}

// ---------------------------------------------------------------------------
// D1: downloaded media offline playback lifecycle
// ---------------------------------------------------------------------------

/// Temporary directory guard for offline-playback fixtures (synthetic local
/// media files standing in for authorized downloads).
struct TempMediaDir(std::path::PathBuf);

impl TempMediaDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "yt-rs-d1-{tag}-{}-{}",
            std::process::id(),
            std::time::Instant::now().elapsed().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn track(&self, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
}

impl Drop for TempMediaDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A completed managed download record backed by real synthetic media files
/// (`<title>.<video-id>.video.webm` + `…audio.webm`, or a single
/// `…audio.opus` for audio-only requests).
fn completed_download_record(
    id: u64,
    video_id: &str,
    title: &str,
    media: &TempMediaDir,
    audio_only: bool,
) -> crate::storage::models::DownloadRecord {
    let paths: Vec<String> = if audio_only {
        vec![
            media
                .track(&format!("{title}.{video_id}.audio.opus"), &[0u8; 512])
                .to_string_lossy()
                .to_string(),
        ]
    } else {
        vec![
            media
                .track(&format!("{title}.{video_id}.video.webm"), &[0u8; 2048])
                .to_string_lossy()
                .to_string(),
            media
                .track(&format!("{title}.{video_id}.audio.webm"), &[0u8; 256])
                .to_string_lossy()
                .to_string(),
        ]
    };
    crate::storage::models::DownloadRecord {
        download_id: id,
        profile_id: 1,
        video_id: video_id.to_owned(),
        title: title.to_owned(),
        channel_name: "Fixture Channel".to_owned(),
        thumb_url: "https://example.invalid/thumb.jpg".to_owned(),
        kind: if audio_only { "audio" } else { "video" }.to_owned(),
        status: "completed".to_owned(),
        destination_kind: "managed".to_owned(),
        tier: if audio_only { 0 } else { 1080 },
        fps: None,
        audio_lang: None,
        quality_label: if audio_only { "Audio" } else { "1080p" }.to_owned(),
        video_itag: Some(247),
        audio_itag: Some(251),
        total_bytes: Some(2304),
        downloaded_bytes: 2304,
        external_dir: None,
        external_file_name: None,
        error_kind: None,
        error_detail: None,
        retryable: false,
        merge_note: None,
        local_paths_json: Some(serde_json::to_string(&paths).unwrap()),
        created_at: 1_700_000_000,
        updated_at: 1_700_000_000,
    }
}

/// Simulate the runner's deferred offline load (the headless app never
/// creates a player): present the watch state exactly as
/// `start_offline_playback` does when the player exists.
fn deferred_offline_load(app: &mut YtApp) {
    if let Some(plan) = app.downloads.pending_local_play.take() {
        app.start_offline_playback(plan);
    }
}

#[test]
fn download_play_routes_through_watch_page_without_online_resolution() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let media = TempMediaDir::new("watchroute");
    let record = completed_download_record(7, "d1Vid000001", "Offline Fixture", &media, false);
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(1, vec![record]);

    // DownloadPlay routes to the Watch page and parks the local plan; the
    // route activation must not trigger the online watch fetch (the plan is
    // consumed by the runner's deferred loader once the player exists).
    app.apply_actions(vec![UiAction::DownloadPlay(7)], &ctx);
    assert!(matches!(app.current_route(), Route::Watch(v) if v == "d1Vid000001"));
    assert!(
        app.loading_watch,
        "watch is loading until the local file loads"
    );
    assert!(app.watch.is_none(), "no online watch state may be built");
    assert!(
        app.downloads.pending_local_play.is_some(),
        "the local plan stays parked for the deferred load"
    );
    assert_eq!(
        app.playback.phase,
        PlaybackPhase::Resolving,
        "offline route keeps the resolving presentation until the load"
    );

    // The deferred load presents the offline watch state: title, channel,
    // caches, ownership and honest local-file summary — all through the
    // fields the existing Watch page / mini-player read.
    deferred_offline_load(&mut app);
    let w = app.watch.as_ref().expect("offline watch presented");
    assert_eq!(w.streams.video_id, "d1Vid000001");
    assert_eq!(w.details.title, "Offline Fixture");
    assert_eq!(w.details.channel, "Fixture Channel");
    assert!(w.streams.videos.is_empty() && w.streams.audios.is_empty());
    assert!(!app.loading_watch);
    assert!(app.cached_variants.is_empty() && app.cached_audio_tracks.is_empty());
    let owner = app
        .downloads
        .active_local_play
        .as_ref()
        .expect("playback ownership claimed");
    assert_eq!(owner.profile_id, 1);
    assert_eq!(owner.download_id, 7);
    assert!(owner.uri.contains(".video.webm"), "uri = {}", owner.uri);
    assert_eq!(app.stream_summary, "Downloaded (local)");
    assert!(!app.playback.live_stream);
}

#[test]
fn watch_navigation_preserves_pasted_timestamp_and_queue_search_text() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let pasted = "https://youtu.be/aqz-KE-bpKQ?t=120";
    app.search_input = pasted.into();
    app.apply_actions(vec![UiAction::SubmitSearch(pasted.into())], &ctx);
    assert_eq!(app.current_route().watch_id(), Some("aqz-KE-bpKQ"));
    assert_eq!(app.current_route().start_time(), Some(120));
    assert_eq!(app.search_input, pasted);
    app.search_input = "unfinished query".into();
    app.play_queue_video("NEXTVIDEO01".into(), &ctx);
    assert_eq!(app.current_route().watch_id(), Some("NEXTVIDEO01"));
    assert_eq!(app.search_input, "unfinished query");
}

#[test]
fn download_play_and_watch_history_preserve_search_without_online_fetch() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let media = TempMediaDir::new("addrbar");
    let record = completed_download_record(8, "d1Vid000001", "Offline Addr", &media, false);
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(1, vec![record]);

    app.apply_actions(vec![UiAction::OpenWatch("onlineVid01".into())], &ctx);
    assert!(app.search_input.is_empty());
    app.search_input = "keep this draft".into();
    app.apply_actions(vec![UiAction::DownloadPlay(8)], &ctx);
    assert_eq!(app.search_input, "keep this draft");
    assert!(app.watch.is_none(), "no online watch state built for B");
    assert!(app.downloads.pending_local_play.is_some());

    deferred_offline_load(&mut app);
    assert_eq!(app.search_input, "keep this draft");
    assert!(app.downloads.active_local_play.is_some());
    assert!(!app.loading_watch);

    app.apply_actions(vec![UiAction::OpenWatch("onlineVid01".into())], &ctx);
    assert_eq!(app.search_input, "keep this draft");

    app.apply_actions(vec![UiAction::Back], &ctx);
    assert!(matches!(app.current_route(), Route::Watch(v) if v == "d1Vid000001"));
    assert_eq!(app.search_input, "keep this draft");
    app.apply_actions(vec![UiAction::Forward], &ctx);
    assert_eq!(app.search_input, "keep this draft");
}

#[test]
fn download_play_supports_audio_only_and_separate_track_plans() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let media = TempMediaDir::new("audioonly");
    let record = completed_download_record(3, "d1Aud000001", "Audio Fixture", &media, true);
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(1, vec![record]);
    app.apply_actions(vec![UiAction::DownloadPlay(3)], &ctx);
    deferred_offline_load(&mut app);
    let w = app.watch.as_ref().expect("audio-only watch presented");
    assert_eq!(w.details.title, "Audio Fixture");
    assert_eq!(app.stream_summary, "Downloaded (audio only)");
    let owner = app.downloads.active_local_play.as_ref().unwrap();
    assert!(owner.uri.contains(".audio.opus"), "uri = {}", owner.uri);

    // Managed video plans keep the separate audio track next to the video
    // file (merged external exports have none).
    let media2 = TempMediaDir::new("merged");
    let record2 = completed_download_record(4, "d1Vid000002", "Merged Fixture", &media2, false);
    let mut paths_json: Vec<String> =
        serde_json::from_str(&record2.local_paths_json.clone().unwrap()).unwrap();
    // A merged export: one container with embedded audio.
    paths_json.truncate(1);
    let merged_record = crate::storage::models::DownloadRecord {
        local_paths_json: Some(serde_json::to_string(&paths_json).unwrap()),
        ..record2
    };
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(1, vec![merged_record]);
    let plan = app
        .downloads
        .manager
        .as_ref()
        .unwrap()
        .local_playback_plan(4)
        .expect("merged plan");
    assert!(!plan.audio_only);
    assert!(plan.video_path.is_some());
    assert!(plan.audio_path.is_none());
}

#[test]
fn delete_of_active_download_stops_playback_and_clears_state() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let media = TempMediaDir::new("delactive");
    let record = completed_download_record(9, "d1Del000001", "Delete Me", &media, false);
    let video_file = media.0.join("Delete Me.d1Del000001.video.webm");
    let audio_file = media.0.join("Delete Me.d1Del000001.audio.webm");
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(1, vec![record]);
    app.apply_actions(vec![UiAction::DownloadPlay(9)], &ctx);
    deferred_offline_load(&mut app);
    // Simulate the loaded player (exactly what `mpv.load` +
    // `begin_load` record for the local file).
    let owner_uri = app
        .downloads
        .active_local_play
        .as_ref()
        .unwrap()
        .uri
        .clone();
    app.playback.begin_load(
        owner_uri.clone(),
        5,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.phase = app.playback.phase;
    assert!(app.download_owns_active_playback(9));

    // Deleting the playing download stops playback, releases the watch
    // state it presented, and removes the record + files.
    app.apply_actions(
        vec![UiAction::DownloadDelete {
            download_id: 9,
            remove_files: true,
        }],
        &ctx,
    );
    assert!(!app.download_owns_active_playback(9));
    assert!(app.downloads.active_local_play.is_none());
    assert!(app.downloads.pending_local_play.is_none());
    assert!(app.watch.is_none(), "the stopped offline watch is gone");
    assert_eq!(app.playback.phase, PlaybackPhase::Idle);
    assert!(app.playback.expected_uri.is_none());
    assert!(!app.loading_watch);
    assert!(
        !video_file.exists() && !audio_file.exists(),
        "files must be deletable after the player released them"
    );
    assert!(
        app.downloads
            .manager
            .as_ref()
            .unwrap()
            .local_playback_plan(9)
            .is_none(),
        "the record is gone"
    );
    assert!(
        !matches!(app.current_route(), Route::Watch(_)),
        "the Watch page of the deleted download is left"
    );
}

#[test]
fn delete_of_unrelated_download_preserves_offline_playback() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let media = TempMediaDir::new("delother");
    let playing = completed_download_record(1, "d1Keep000001", "Keep Playing", &media, false);
    let other = completed_download_record(2, "d1Other00001", "Unrelated", &media, false);
    let other_video = media.0.join("Unrelated.d1Other00001.video.webm");
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(1, vec![playing, other]);
    app.apply_actions(vec![UiAction::DownloadPlay(1)], &ctx);
    deferred_offline_load(&mut app);
    let owner_uri = app
        .downloads
        .active_local_play
        .as_ref()
        .unwrap()
        .uri
        .clone();
    app.playback.begin_load(
        owner_uri,
        3,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );

    // Deleting another download leaves the playing one untouched.
    app.apply_actions(
        vec![UiAction::DownloadDelete {
            download_id: 2,
            remove_files: true,
        }],
        &ctx,
    );
    assert!(app.watch.is_some(), "offline watch keeps presenting");
    assert!(app.download_owns_active_playback(1));
    assert!(app.playback.expected_uri.is_some());
    assert!(!other_video.exists(), "unrelated files removed");
    assert!(
        media
            .0
            .join("Keep Playing.d1Keep000001.video.webm")
            .exists(),
        "the playing download's files stay"
    );
}

#[test]
fn cross_profile_delete_is_refused_and_keeps_entry_and_files() {
    // D3: a stale delete action for another profile's download (the page
    // lists only the active profile's items) must be refused with a notice
    // — the entry, its record and its files stay untouched.
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let media = TempMediaDir::new("crossprofile");
    let mut other_profile =
        completed_download_record(31, "d3Cross001", "Other Profile Item", &media, false);
    other_profile.profile_id = 77; // a different, non-active profile
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(77, vec![other_profile]);
    let video_file = media.0.join("Other Profile Item.d3Cross001.video.webm");
    assert!(video_file.exists());

    // The active profile is 1: deleting profile 77's item is refused.
    assert_eq!(app.lib.active_profile_id, 1);
    app.apply_actions(
        vec![UiAction::DownloadDelete {
            download_id: 31,
            remove_files: true,
        }],
        &ctx,
    );
    // The item, its files and its playable plan survive untouched.
    assert!(
        video_file.exists(),
        "other profile's files must not be deleted"
    );
    assert!(
        app.downloads
            .manager
            .as_ref()
            .unwrap()
            .entry_profile(31)
            .is_some(),
        "the other profile's entry must be kept"
    );
    assert!(
        app.downloads
            .manager
            .as_ref()
            .unwrap()
            .local_playback_plan(31)
            .is_some(),
        "the other profile's plan must be kept"
    );
    assert!(
        app.downloads
            .last_notice
            .as_ref()
            .is_some_and(|(n, _)| n.contains("another profile")),
        "the refusal must be reported: {:?}",
        app.downloads.last_notice
    );
    // The refusal never stopped or reset any playback state (nothing was
    // playing to begin with — assert the untouched idle baseline).
    assert_eq!(app.playback.phase, PlaybackPhase::Idle);

    // A same-profile delete still works normally through the same path.
    let same = completed_download_record(32, "d3Same0000001", "Own Profile Item", &media, false);
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(1, vec![same]);
    let own_file = media.0.join("Own Profile Item.d3Same0000001.video.webm");
    assert!(own_file.exists());
    app.apply_actions(
        vec![UiAction::DownloadDelete {
            download_id: 32,
            remove_files: true,
        }],
        &ctx,
    );
    assert!(!own_file.exists(), "own-profile delete removes the files");
    assert!(
        app.downloads
            .manager
            .as_ref()
            .unwrap()
            .entry_profile(32)
            .is_none(),
        "own-profile delete removes the entry"
    );
}

#[test]
fn online_watch_supersedes_offline_playback_ownership() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let media = TempMediaDir::new("supersede");
    let record = completed_download_record(11, "d1Old000001", "Offline First", &media, false);
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(1, vec![record]);
    app.apply_actions(vec![UiAction::DownloadPlay(11)], &ctx);
    deferred_offline_load(&mut app);
    let owner_uri = app
        .downloads
        .active_local_play
        .as_ref()
        .unwrap()
        .uri
        .clone();
    app.playback.begin_load(
        owner_uri,
        4,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );

    // Opening a different video online takes over: the claim is dropped
    // and the fresh watch resolves online as usual.
    app.navigate(Route::Watch("d1NewVid0001".to_owned()), &ctx);
    assert!(
        app.downloads.active_local_play.is_none(),
        "an online watch supersedes the offline ownership claim"
    );
    assert!(app.watch.is_none() && app.loading_watch);
    app.backend.send_test(BgMessage::Watch {
        epoch: app.account_epoch,
        gen_id: app.watch_gen,
        video_id: "d1NewVid0001".to_owned(),
        sub_seq: 0,
        res: Ok(Box::new(WatchLoad {
            streams: PlayerStreams {
                video_id: "d1NewVid0001".to_owned(),
                title: "Online Second".to_owned(),
                author: "Net Channel".to_owned(),
                is_live: false,
                is_active_live: false,
                is_upcoming: false,
                is_live_dvr_enabled: false,
                videos: vec![MediaFormat {
                    itag: 247,
                    is_video: true,
                    codec: "vp9".to_owned(),
                    width: 1920,
                    height: 1080,
                    quality_tier: 1080,
                    fps: 30,
                    bitrate: 2_000_000,
                    content_length: Some(2_000_000),
                    dynamic_range: DynamicRange::Sdr,
                    bit_depth: 8,
                    audio_lang: None,
                    audio_label: None,
                    is_default_audio: false,
                    url: "https://media.invalid/v".to_owned(),
                }],
                audios: vec![MediaFormat {
                    itag: 251,
                    is_video: false,
                    codec: "opus".to_owned(),
                    width: 0,
                    height: 0,
                    quality_tier: 0,
                    fps: 0,
                    bitrate: 128_000,
                    content_length: Some(128_000),
                    dynamic_range: DynamicRange::Sdr,
                    bit_depth: 16,
                    audio_lang: None,
                    audio_label: None,
                    is_default_audio: true,
                    url: "https://media.invalid/a".to_owned(),
                }],
                hls_manifest_url: None,
                captions: Vec::new(),
                translation_languages: Vec::new(),
                playback_ua: VISIONOS_UA.to_owned(),
            },
            details: WatchDetails {
                title: "Online Second".to_owned(),
                channel: "Net Channel".to_owned(),
                ..Default::default()
            },
        })),
    });
    // One frame drains the background message (as `draw_app` does).
    app.drain_messages(&ctx);
    let w = app.watch.as_ref().expect("online watch applied");
    assert_eq!(w.streams.video_id, "d1NewVid0001");
    // Deleting the previously-playing download must not touch the new
    // online playback (the claim is already gone).
    assert!(!app.download_owns_active_playback(11));
}

#[test]
fn offline_playback_failures_never_schedule_online_recovery() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    let media = TempMediaDir::new("norecover");
    let record = completed_download_record(21, "d1Rec000001", "No Recovery", &media, false);
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(1, vec![record]);
    app.apply_actions(vec![UiAction::DownloadPlay(21)], &ctx);
    deferred_offline_load(&mut app);
    let owner_uri = app
        .downloads
        .active_local_play
        .as_ref()
        .unwrap()
        .uri
        .clone();
    app.playback.begin_load(
        owner_uri,
        9,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    assert!(app.offline_playback_active());

    // A local-file failure reports honestly instead of arming the online
    // recovery pipeline (no re-resolve of an offline session).
    app.try_schedule_recovery("local file read failed".to_owned());
    assert_eq!(app.playback.phase, PlaybackPhase::Error);
    assert!(app.playback.recovery_due.is_none());
    assert!(!app.playback.recovering);
    assert!(app.error.is_some());
}

#[test]
fn offline_watch_renders_through_existing_surfaces() {
    // The offline watch must present through the same surfaces an online
    // one uses: the Watch page renders it, and after navigating away the
    // mini-player gate (`watch.is_some()`) keeps holding instead of
    // dropping to an invisible audio-only playback.
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = YtApp::new_headless();
    let media = TempMediaDir::new("drawsmoke");
    let record = completed_download_record(31, "d1Draw00001", "Draw Smoke", &media, false);
    app.downloads
        .manager
        .as_ref()
        .unwrap()
        .load_records(1, vec![record]);
    app.apply_actions(vec![UiAction::DownloadPlay(31)], &ctx);
    deferred_offline_load(&mut app);
    // Simulate the loaded player (what `mpv.load` + `begin_load` record).
    let owner_uri = app
        .downloads
        .active_local_play
        .as_ref()
        .unwrap()
        .uri
        .clone();
    app.playback.begin_load(
        owner_uri,
        11,
        PendingRestore {
            seek_pos: None,
            paused: false,
        },
        false,
        false,
    );
    app.status.phase = app.playback.phase;
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 900.0))),
        ..Default::default()
    };
    // Watch page frame.
    let mut out = ctx.run_ui(raw.clone(), |ui| app.draw_app(ui, None));
    out.textures_delta.clear();
    assert!(matches!(app.current_route(), Route::Watch(_)));
    assert!(app.watch.is_some());
    // Navigating back to the Downloads page keeps the watch presented (the
    // mini-player condition `route.watch_id().is_none() && watch.is_some()`).
    app.navigate(Route::Library(crate::ui::LibrarySection::Downloads), &ctx);
    let mut out = ctx.run_ui(raw, |ui| app.draw_app(ui, None));
    out.textures_delta.clear();
    assert!(app.current_route().watch_id().is_none());
    assert!(
        app.watch.is_some(),
        "the mini-player presentation gate must hold for offline playback"
    );
    assert!(app.download_owns_active_playback(31));
}

// ---------------------------------------------------------------------------
// D2B: external download destination persistence
// ---------------------------------------------------------------------------

#[test]
fn external_download_destination_is_remembered_and_restored() {
    use crate::downloads::{DownloadDestination, DownloadQualityChoice, DownloadRequest};

    // A local fixture InnerTube endpoint so the enqueued item never touches
    // the real network (the engine's transfer fails harmlessly against it).
    struct FixtureDir(std::path::PathBuf);
    impl Drop for FixtureDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let root =
        FixtureDir(std::env::temp_dir().join(format!("yt-rs-d2b-dest-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&root.0);
    std::fs::create_dir_all(&root.0).unwrap();
    let server = crate::downloads::fixtures::spawn(
        |req: &crate::downloads::fixtures::FixtureRequest, base: &str| {
            if req.path.contains("/youtubei/v1/player") || req.path.contains("/youtubei/v1/next") {
                return crate::downloads::fixtures::FixtureResponse::Json(
                    crate::downloads::fixtures::player_body(base, 1024, 512),
                );
            }
            crate::downloads::fixtures::FixtureResponse::Status(404)
        },
    );
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let api = crate::api::InnerTubeSession::with_base_url(format!("http://{}", server.base), None);

    let export_dir = root.0.join("exports");
    std::fs::create_dir_all(&export_dir).unwrap();
    let dir_str = export_dir.to_string_lossy().to_string();

    {
        let mut app = YtApp::new_headless_with_storage(&root.0);
        wait_snapshot_ready(&mut app);
        assert_eq!(app.lib.downloads_external_dir, "");

        // Swap in the fixture-backed manager (no real network).
        app.downloads.manager = Some(crate::downloads::DownloadManager::new(
            crate::downloads::DownloadDeps {
                rt: rt.handle().clone(),
                http: crate::api::build_http_client(),
                api: std::sync::Arc::new(api),
                ui_ctx: None,
            },
        ));
        let ctx = egui::Context::default();

        // A Managed destination never touches the remembered folder.
        app.apply_actions(
            vec![UiAction::DownloadEnqueue {
                request: DownloadRequest {
                    video_id: "d2bManaged01".to_owned(),
                    title: "Managed".to_owned(),
                    channel_name: "C".to_owned(),
                    thumb_url: String::new(),
                    quality: DownloadQualityChoice::Video {
                        tier: 1080,
                        fps: None,
                    },
                    destination: DownloadDestination::Managed,
                },
            }],
            &ctx,
        );
        assert_eq!(app.lib.downloads_external_dir, "");

        // A rejected external destination (folder missing) is NOT remembered.
        app.apply_actions(
            vec![UiAction::DownloadEnqueue {
                request: DownloadRequest {
                    video_id: "d2bMissing01".to_owned(),
                    title: "Missing".to_owned(),
                    channel_name: "C".to_owned(),
                    thumb_url: String::new(),
                    quality: DownloadQualityChoice::Video {
                        tier: 1080,
                        fps: None,
                    },
                    destination: DownloadDestination::External {
                        directory: root.0.join("no-such-folder"),
                        file_name: "x".to_owned(),
                    },
                },
            }],
            &ctx,
        );
        assert_eq!(app.lib.downloads_external_dir, "");

        // A successful external enqueue remembers the folder through the
        // existing profile settings pipeline.
        app.apply_actions(
            vec![UiAction::DownloadEnqueue {
                request: DownloadRequest {
                    video_id: "d2bExternal01".to_owned(),
                    title: "External".to_owned(),
                    channel_name: "C".to_owned(),
                    thumb_url: String::new(),
                    quality: DownloadQualityChoice::Video {
                        tier: 1080,
                        fps: None,
                    },
                    destination: DownloadDestination::External {
                        directory: export_dir.clone(),
                        file_name: "My Export".to_owned(),
                    },
                },
            }],
            &ctx,
        );
        assert_eq!(app.lib.downloads_external_dir, dir_str);
        let saved = app.current_profile_settings();
        assert_eq!(saved.downloads_external_dir, dir_str);
        app.flush_dirty_settings(true);
        app.flush_and_shutdown_storage();
    }

    // The folder survives an application restart (profile settings).
    let mut app2 = YtApp::new_headless_with_storage(&root.0);
    wait_snapshot_ready(&mut app2);
    assert_eq!(
        app2.lib.downloads_external_dir, dir_str,
        "remembered external folder must be restored from profile settings"
    );
    assert_eq!(
        app2.current_profile_settings().downloads_external_dir,
        dir_str
    );
    rt.shutdown_timeout(std::time::Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&root.0);
}

#[test]
fn motion_mini_reversal_reuses_current_surface_and_session() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.watch = Some(mock_watch("5C_HPTJg5ek", "Motion"));
    let generation = app.watch_gen;
    let frame = egui::Rect::from_min_size(egui::pos2(12., 65.), egui::vec2(800., 450.));
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::unique("last-browse-bounds"),
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 720.)),
        )
    });
    crate::ui::motion::record_surface(&ctx, frame, 0.);
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    assert_eq!(app.exit_morph.as_ref().unwrap().from, frame);
    let mid = frame.translate(egui::vec2(45., 65.));
    crate::ui::motion::record_surface(&ctx, mid, 5.);
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    let seed = app.morph_seed.as_ref().unwrap();
    assert_eq!((seed.from, seed.start_radius), (mid, 5.));
    assert_eq!(app.watch_gen, generation);
    assert!(app.exit_morph.is_none());
}

#[test]
fn motion_draws_one_live_texture_through_mini_resize_and_return() {
    let ctx = egui::Context::default();
    let mut app = YtApp::new_headless();
    app.navigate(Route::Watch("5C_HPTJg5ek".into()), &ctx);
    app.watch = Some(mock_watch("5C_HPTJg5ek", "One surface"));
    app.status.width = 1920;
    app.status.height = 1080;
    app.status.phase = PlaybackPhase::Playing;
    let texture = egui::TextureId::User(702);
    let draw = |app: &mut YtApp, w| {
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, 760.))),
                ..Default::default()
            },
            |ui| app.draw_app(ui, Some(texture)),
        );
        out.textures_delta.clear();
        let visible: Vec<_> = out
            .shapes
            .iter()
            .filter(|s| s.shape.texture_id() == texture)
            .collect();
        assert_eq!(
            visible.len(),
            1,
            "route={:?}, seed={}, exit={}, last={:?}",
            app.current_route(),
            app.morph_seed.is_some(),
            app.exit_morph.is_some(),
            crate::ui::motion::last_surface(&ctx)
        );
        let r = visible[0].shape.visual_bounding_rect();
        assert!(visible[0].clip_rect.contains_rect(r.shrink(1.0)));
        assert!((r.aspect_ratio() - 16. / 9.).abs() < 0.02);
        r
    };
    let watch = draw(&mut app, 1280.);
    let generation = app.watch_gen;
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    app.exit_morph.as_mut().unwrap().started =
        std::time::Instant::now() - std::time::Duration::from_millis(140);
    let mid = draw(&mut app, 1180.);
    assert!(mid.width() < watch.width());
    app.apply_actions(vec![UiAction::ToggleMiniPlayer], &ctx);
    let seed = app.morph_seed.as_ref().unwrap();
    assert!((seed.from.center() - mid.center()).length() < 1.0);
    draw(&mut app, 1180.);
    assert_eq!(app.watch_gen, generation);
}
