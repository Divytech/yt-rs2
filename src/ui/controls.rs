use std::collections::HashSet;

use eframe::egui::{self, RichText, Ui};

use crate::api::{Comment, CommentSortOption, SPONSOR_CATEGORIES, parse_sb_categories};
use crate::mpv::ToneMapping;
use crate::storage::{AutoplayPolicy, RepeatMode};
use crate::streams::net::{BufferProfile, PowerMode};
use crate::streams::quality::QualityMode;
use crate::thumbs::ThumbCache;

use super::components::paint_rich_text_interactive;
use super::helpers::{UiAction, WatchControls, fmt_time};

pub fn overlay_visibility(ui: &Ui, bar: egui::Rect, paused: bool) -> f32 {
    let id = ui.scope_id().with("controls-active");
    let (now, active) = ui.input(|i| {
        (
            i.time,
            i.pointer.delta() != egui::Vec2::ZERO
                || i.pointer.any_down()
                || i.pointer.hover_pos().is_some_and(|pos| bar.contains(pos))
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Key { .. })),
        )
    });
    let keep = paused || egui::Popup::is_any_open(ui.ctx()) || ui.ctx().egui_wants_keyboard_input();
    let elapsed = ui.data_mut(|d| {
        let previous = d.get_temp::<f64>(id);
        if active || keep || previous.is_none() {
            d.insert_temp(id, now);
            0.0
        } else {
            now - previous.unwrap_or(now)
        }
    });
    let shown = elapsed < 2.5;
    if shown && !keep {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(2.5 - elapsed));
    }
    if !shown {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    }
    super::design::motion(ui, id, shown)
}

pub fn watch_controls(ui: &mut Ui, ctrl: &WatchControls<'_>, acts: &mut Vec<UiAction>) {
    use super::icons::Icon;
    super::timeline::timeline(ui, ctrl, acts);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if Icon::PrevTrack.button(ui, "Previous") {
            acts.push(UiAction::PrevQueue);
        }
        let (icon, name) = if ctrl.status.paused {
            (Icon::Play, "Play")
        } else {
            (Icon::Pause, "Pause")
        };
        if icon.button(ui, name) {
            acts.push(UiAction::TogglePause);
        }
        if Icon::NextTrack.button(ui, "Next") {
            acts.push(UiAction::NextQueue);
        }
        if Icon::Stop.button(ui, "Stop") {
            acts.push(UiAction::Stop);
        }
        if ui
            .button(if ctrl.status.muted { "Unmute" } else { "Mute" })
            .clicked()
        {
            acts.push(UiAction::ToggleMute);
        }
        if ctrl.is_live {
            ui.colored_label(ui.visuals().error_fg_color, "LIVE");
        } else {
            ui.label(format!(
                "{} / {}",
                fmt_time(ctrl.status.time_pos),
                fmt_time(ctrl.status.duration)
            ));
        }
        if ui
            .button(if ctrl.fullscreen {
                "Exit Full"
            } else {
                "Fullscreen"
            })
            .clicked()
        {
            acts.push(UiAction::ToggleFullscreen);
        }
        let sb_btn = egui::Button::new("SB").fill(if ctrl.sponsor_skip {
            ui.visuals().selection.bg_fill
        } else {
            ui.visuals().faint_bg_color
        });
        if ui
            .add(sb_btn)
            .on_hover_text("SponsorBlock auto-skip")
            .clicked()
        {
            acts.push(UiAction::ToggleSponsorBlock);
        }

        let stats_btn = egui::Button::new("Stats").fill(if ctrl.show_stats {
            ui.visuals().selection.bg_fill
        } else {
            ui.visuals().faint_bg_color
        });
        if ui
            .add(stats_btn)
            .on_hover_text("Toggle Stats for Nerds")
            .clicked()
        {
            acts.push(UiAction::ToggleStats);
        }

        if ui
            .selectable_label(ctrl.audio_only, "Audio")
            .on_hover_text("Toggle Audio-Only mode (stops video stream)")
            .clicked()
        {
            acts.push(UiAction::ToggleAudioOnly);
        }
        if ui
            .selectable_label(ctrl.pip_open, "PiP")
            .on_hover_text("Toggle Picture-in-Picture window (Ctrl+Shift+P)")
            .clicked()
        {
            acts.push(UiAction::TogglePip);
        }
        if ui
            .button("Miniplayer")
            .on_hover_text("Switch to the floating mini-player while browsing (I)")
            .clicked()
        {
            acts.push(UiAction::ToggleMiniPlayer);
        }

        ui.menu_button("Playback", |ui| {
            ui.set_min_width(205.0);
            ui.menu_button(format!("Quality: {}", ctrl.quality.label()), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("quality-scroll")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for preset in [
                            QualityMode::Auto,
                            QualityMode::BestAvailable,
                            QualityMode::BatterySaver,
                            QualityMode::DataSaver,
                        ] {
                            if ui
                                .selectable_label(ctrl.quality == preset, preset.label())
                                .clicked()
                            {
                                acts.push(UiAction::SelectQuality(preset));
                                ui.close();
                            }
                        }
                        if !ctrl.variants.is_empty() {
                            ui.separator();
                        }
                        for (h, fps_list) in ctrl.variants {
                            if fps_list.len() > 1 {
                                for &fps in fps_list {
                                    let opt = QualityMode::Manual {
                                        height: *h,
                                        fps: Some(fps),
                                    };
                                    if ui
                                        .selectable_label(ctrl.quality == opt, opt.label())
                                        .clicked()
                                    {
                                        acts.push(UiAction::SelectQuality(opt));
                                        ui.close();
                                    }
                                }
                            } else {
                                let opt = QualityMode::Manual {
                                    height: *h,
                                    fps: None,
                                };
                                if ui
                                    .selectable_label(ctrl.quality == opt, opt.label())
                                    .clicked()
                                {
                                    acts.push(UiAction::SelectQuality(opt));
                                    ui.close();
                                }
                            }
                        }
                        if ctrl.has_hls
                            && ui
                                .selectable_label(ctrl.quality == QualityMode::Hls, "HLS")
                                .clicked()
                        {
                            acts.push(UiAction::SelectQuality(QualityMode::Hls));
                            ui.close();
                        }
                    });
            });

            if ctrl.audio_tracks.len() > 1 {
                let cur_label = ctrl
                    .selected_audio_lang
                    .and_then(|l| ctrl.audio_tracks.iter().find(|t| t.lang == l))
                    .map_or_else(|| "Audio: Auto".to_owned(), |t| format!("Aud: {}", t.lang));
                ui.menu_button(cur_label, |ui| {
                    if ui
                        .selectable_label(ctrl.selected_audio_lang.is_none(), "Default")
                        .clicked()
                    {
                        acts.push(UiAction::SelectAudioLang(None));
                        ui.close();
                    }
                    for tr in ctrl.audio_tracks {
                        if ui
                            .selectable_label(
                                ctrl.selected_audio_lang == Some(tr.lang.as_str()),
                                &tr.label,
                            )
                            .clicked()
                        {
                            acts.push(UiAction::SelectAudioLang(Some(tr.lang.clone())));
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button(tr!(phase6_save_audio)).clicked() {
                        acts.push(UiAction::SaveAudioPreference);
                        ui.close();
                    }
                });
            }

            if !ctrl.captions.is_empty() {
                let cc_label = ctrl
                    .selected_caption
                    .and_then(|i| ctrl.captions.get(i))
                    .map_or_else(
                        || "CC: Off".to_owned(),
                        |c| match ctrl.selected_tlang {
                            Some(tl) => format!("CC: {}->{tl}", c.lang),
                            None => format!("CC: {}", c.lang),
                        },
                    );
                ui.menu_button(cc_label, |ui| {
                    if ui
                        .selectable_label(ctrl.selected_caption.is_none(), "Off")
                        .clicked()
                    {
                        acts.push(UiAction::SelectCaption(None));
                        ui.close();
                    }
                    for (idx, tr) in ctrl.captions.iter().enumerate() {
                        let txt = if tr.is_auto {
                            format!("{} (auto)", tr.label)
                        } else {
                            tr.label.clone()
                        };
                        if ui
                            .selectable_label(
                                ctrl.selected_caption == Some(idx) && ctrl.selected_tlang.is_none(),
                                txt,
                            )
                            .clicked()
                        {
                            acts.push(UiAction::SelectCaption(Some(idx)));
                            ui.close();
                        }
                    }
                    if let Some(sel_idx) = ctrl.selected_caption
                        && !ctrl.translation_languages.is_empty()
                    {
                        ui.separator();
                        ui.menu_button("Translate captions", |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("tlang-scroll")
                                .max_height(240.0)
                                .show(ui, |ui| {
                                    for tl in ctrl.translation_languages {
                                        if ui
                                            .selectable_label(
                                                ctrl.selected_tlang == Some(tl.code.as_str()),
                                                &tl.name,
                                            )
                                            .clicked()
                                        {
                                            acts.push(UiAction::SelectCaptionTranslated {
                                                track: sel_idx,
                                                tlang: Some(tl.code.clone()),
                                            });
                                            ui.close();
                                        }
                                    }
                                });
                        });
                    }
                    ui.separator();
                    let mut sc = ctrl.sub_font_scale;
                    if ui
                        .add(egui::Slider::new(&mut sc, 0.6..=2.0).text("Scale"))
                        .changed()
                    {
                        acts.push(UiAction::SetSubFontScale(sc));
                    }
                    let mut bm = ctrl.sub_bottom_margin;
                    if ui
                        .add(egui::Slider::new(&mut bm, 4.0..=160.0).text("Bottom"))
                        .changed()
                    {
                        acts.push(UiAction::SetSubBottomMargin(bm));
                    }
                    let mut alpha = ctrl.sub_bg_alpha;
                    if ui
                        .add(egui::Slider::new(&mut alpha, 0..=255).text("BG"))
                        .changed()
                    {
                        acts.push(UiAction::SetSubBgAlpha(alpha));
                    }
                });
            }
            ui.separator();
            let mut vol = ctrl.volume;
            ui.horizontal_wrapped(|ui| {
                ui.label("Volume");
                if ui
                    .add(egui::Slider::new(&mut vol, 0.0..=100.0).suffix("%"))
                    .changed()
                {
                    acts.push(UiAction::SetVolume(vol));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Speed");
                for &sp in &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
                    let selected = (ctrl.speed - sp).abs() < 0.01;
                    if ui.selectable_label(selected, format!("{sp}x")).clicked() {
                        acts.push(UiAction::SetSpeed(sp));
                    }
                }
            });
            ui.menu_button("Advanced", |ui| {
                ui.set_min_width(210.0);
                ui.horizontal(|ui| {
                    if ui
                        .button("Step -1f")
                        .on_hover_text("Frame step backward (,)")
                        .clicked()
                    {
                        acts.push(UiAction::FrameStep(false));
                    }
                    if ui
                        .button("Step +1f")
                        .on_hover_text("Frame step forward (.)")
                        .clicked()
                    {
                        acts.push(UiAction::FrameStep(true));
                    }
                    if ui
                        .button("Shot")
                        .on_hover_text("Save screenshot (S)")
                        .clicked()
                    {
                        acts.push(UiAction::TakeScreenshot);
                        ui.close();
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            ctrl.repeat_mode != RepeatMode::Off,
                            ctrl.repeat_mode.label(),
                        )
                        .clicked()
                    {
                        acts.push(UiAction::CycleRepeatMode);
                    }
                    if ui
                        .selectable_label(
                            ctrl.autoplay_policy != AutoplayPolicy::Off,
                            format!("Autoplay: {}", ctrl.autoplay_policy.label()),
                        )
                        .clicked()
                    {
                        acts.push(UiAction::ToggleAutoplay);
                    }
                });
                ui.menu_button("SponsorBlock Categories", |ui| {
                    if ui.button("Don't skip on this channel").clicked() {
                        acts.push(UiAction::ToggleSbExcludeCurrentChannel);
                        ui.close();
                    }
                    ui.separator();
                    let active_cats = parse_sb_categories(ctrl.sb_categories);
                    for &cat in SPONSOR_CATEGORIES {
                        let on = active_cats.iter().any(|c| c == cat);
                        if ui.selectable_label(on, cat).clicked() {
                            acts.push(UiAction::ToggleSbCategory(cat.to_owned()));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    let mut ryd = ctrl.ryd_enabled;
                    if ui.checkbox(&mut ryd, "RYD Dislikes").changed() {
                        acts.push(UiAction::SetRydEnabled(ryd));
                    }
                    let mut da = ctrl.dearrow_enabled;
                    if ui.checkbox(&mut da, "DeArrow Titles").changed() {
                        acts.push(UiAction::SetDeArrowEnabled(da));
                    }
                });
                if ui
                    .selectable_label(ctrl.loudnorm, "Normalize audio (-16 LUFS)")
                    .clicked()
                {
                    acts.push(UiAction::ToggleLoudnorm);
                }
                ui.menu_button("Audio Device", |ui| {
                    if ui.button("Refresh list").clicked() {
                        acts.push(UiAction::RefreshAudioDevices);
                    }
                    ui.separator();
                    if ctrl.audio_devices.is_empty() {
                        if ui
                            .selectable_label(ctrl.selected_audio_device == "auto", "Autoselect")
                            .clicked()
                        {
                            acts.push(UiAction::SelectAudioDevice("auto".into()));
                            ui.close();
                        }
                    } else {
                        for dev in ctrl.audio_devices {
                            let sel = ctrl.selected_audio_device == dev.name;
                            if ui.selectable_label(sel, &dev.description).clicked() {
                                acts.push(UiAction::SelectAudioDevice(dev.name.clone()));
                                ui.close();
                            }
                        }
                    }
                });
                ui.menu_button(format!("HDR Map: {}", ctrl.tone_mapping.label()), |ui| {
                    ui.label(
                        RichText::new("Output FBO is 8-bit SDR; maps PQ/HLG cleanly:")
                            .size(11.0)
                            .color(ui.visuals().weak_text_color()),
                    );
                    for tm in ToneMapping::ALL {
                        if ui
                            .selectable_label(ctrl.tone_mapping == tm, tm.label())
                            .clicked()
                        {
                            acts.push(UiAction::SelectToneMapping(tm));
                            ui.close();
                        }
                    }
                });
                if ui
                    .add_enabled(
                        !ctrl.safe_mode,
                        egui::Button::selectable(ctrl.interpolation, "Frame interpolation"),
                    )
                    .on_disabled_hover_text("Disabled in safe mode")
                    .clicked()
                {
                    acts.push(UiAction::ToggleInterpolation);
                }
                ui.menu_button("Buffer Profile", |ui| {
                    for profile in BufferProfile::ALL {
                        if ui
                            .selectable_label(ctrl.buffer_profile == profile, profile.label())
                            .clicked()
                        {
                            acts.push(UiAction::SelectBufferProfile(profile));
                            ui.close();
                        }
                    }
                });
                ui.menu_button(format!("Power: {}", ctrl.power_mode.label()), |ui| {
                    for pm in PowerMode::ALL {
                        if ui
                            .selectable_label(ctrl.power_mode == pm, pm.label())
                            .clicked()
                        {
                            acts.push(UiAction::SelectPowerMode(pm));
                            ui.close();
                        }
                    }
                });
            });
        });
    });
}

pub struct RepliesView<'a> {
    pub parent: &'a str,
    pub items: &'a [Comment],
    pub continuation: Option<&'a str>,
    pub loading: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn comments_section(
    ui: &mut Ui,
    comments: &[Comment],
    sorts: &[CommentSortOption],
    expanded: &HashSet<String>,
    loading: bool,
    has_more: bool,
    height_cache: &mut Vec<(f32, f32)>,
    replies: Option<&RepliesView<'_>>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) -> bool {
    let mut load_more = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("Comments ({})", comments.len()))
                .size(15.0)
                .strong(),
        );
        for opt in sorts {
            if ui.selectable_label(opt.selected, &opt.label).clicked() && !opt.selected && !loading
            {
                acts.push(UiAction::SortComments(opt.token.clone()));
            }
        }
    });
    ui.add_space(4.0);
    if loading && comments.is_empty() {
        ui.label(RichText::new("Loading comments...").color(ui.visuals().weak_text_color()));
        return false;
    }
    if height_cache.len() != comments.len() {
        height_cache.resize(comments.len(), (0.0, 0.0));
    }
    let avail_w = ui.available_width();
    let clip = ui.clip_rect();
    for (idx, c) in comments.iter().enumerate() {
        let (cached_w, cached_h) = height_cache[idx];
        let y_top = ui.cursor().top();
        if cached_h > 0.0
            && (cached_w - avail_w).abs() < 2.0
            && (y_top + cached_h < clip.min.y - 40.0 || y_top > clip.max.y + 40.0)
        {
            ui.allocate_space(egui::vec2(avail_w, cached_h));
            ui.add_space(5.0);
            continue;
        }
        let resp = egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width((avail_w - 20.0).max(1.0));
                ui.horizontal_wrapped(|ui| {
                    if !c.author_avatar.is_empty() {
                        let (av_rect, _) =
                            ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                        thumbs.paint(ui, av_rect, &c.author_avatar, 10.0);
                    }
                    if c.is_pinned {
                        ui.label(
                            RichText::new("Pinned")
                                .size(10.5)
                                .strong()
                                .color(ui.visuals().hyperlink_color),
                        );
                    }
                    ui.label(
                        RichText::new(&c.author)
                            .size(12.0)
                            .strong()
                            .color(ui.visuals().text_color()),
                    );
                    if !c.published.is_empty() {
                        ui.label(
                            RichText::new(&c.published)
                                .size(11.5)
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                    if c.is_edited {
                        ui.label(
                            RichText::new("(edited)")
                                .size(10.5)
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                    if !c.likes.is_empty() {
                        ui.label(
                            RichText::new(format!("👍 {}", c.likes))
                                .size(11.5)
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                    if c.is_hearted {
                        ui.label(
                            RichText::new("♥ Creator")
                                .size(11.0)
                                .color(ui.visuals().error_fg_color),
                        );
                    }
                });
                let is_long = c.text.len() > 260 || c.text.lines().count() > 4;
                let is_expanded = expanded.contains(&c.id);
                if is_long && !is_expanded {
                    let preview: String = c.text.chars().take(240).collect();
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{preview}..."))
                                .size(12.5)
                                .color(ui.visuals().text_color()),
                        )
                        .wrap(),
                    );
                    if !c.id.is_empty() && ui.small_button("Read more").clicked() {
                        acts.push(UiAction::ToggleExpandComment(c.id.clone()));
                    }
                } else {
                    paint_rich_text_interactive(ui, &c.text, acts);
                    if is_long && !c.id.is_empty() && ui.small_button("Show less").clicked() {
                        acts.push(UiAction::ToggleExpandComment(c.id.clone()));
                    }
                }
                if let Some(thread) = replies.filter(|reply| reply.parent == c.id) {
                    if ui.small_button(tr!(phase6_hide_replies)).clicked() {
                        acts.push(UiAction::HideReplies);
                    }
                    egui::ScrollArea::vertical()
                        .id_salt(("replies", &c.id))
                        .max_height(240.0)
                        .show_rows(
                            ui,
                            ui.spacing().interact_size.y,
                            thread.items.len(),
                            |ui, rows| {
                                for reply in &thread.items[rows] {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.strong(&reply.author);
                                        paint_rich_text_interactive(ui, &reply.text, acts);
                                    });
                                }
                            },
                        );
                    if thread.loading {
                        ui.spinner();
                    } else if let Some(token) = thread.continuation
                        && ui.small_button(tr!(phase6_more_replies)).clicked()
                    {
                        acts.push(UiAction::LoadReplies {
                            parent: c.id.clone(),
                            token: token.to_owned(),
                        });
                    }
                } else if let Some(token) = &c.reply_token
                    && !c.id.is_empty()
                    && ui.small_button(tr!(phase6_show_replies)).clicked()
                {
                    acts.push(UiAction::LoadReplies {
                        parent: c.id.clone(),
                        token: token.clone(),
                    });
                }
            });
        height_cache[idx] = (avail_w, resp.response.rect.height());
        ui.add_space(5.0);
    }
    if has_more {
        let resp = ui.button(if loading {
            "Loading..."
        } else {
            "Load more comments"
        });
        // Keyboard focus arriving on this button must scroll it into view:
        // PHASE9 recorded focus landing below the visible viewport.
        super::design::scroll_focused_into_view(ui, &resp);
        if resp.clicked() && !loading {
            load_more = true;
        }
    }
    load_more
}
