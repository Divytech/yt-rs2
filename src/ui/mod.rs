mod components;
mod design;
mod icons;
mod shell;
mod timeline;
pub use design::{install as install_design, motion};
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
    SearchPageProps, WatchPageProps, feed_page, fullscreen_watch_page, mini_player_bar,
    search_page, watch_page,
};

#[cfg(test)]
mod tests {
    use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    use super::UiAction;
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
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                events,
                ..Default::default()
            };
            ctx.run_ui(raw, &mut draw).textures_delta.clear();
        }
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
}
