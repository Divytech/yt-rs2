//! Signed-out Home Feed — Part C: compact Content region settings UI.
//!
//! Lives under `Storage and privacy > Content filters` and reuses the existing
//! settings design tokens, row layout, popup surface, and Part A region
//! contract (`detect_system_region`, `normalize_region`,
//! `GlobalConfig.content_region`). Selections persist through the existing
//! `StorageCmd::SaveGlobalConfig` pipeline and apply on the next app launch
//! (no live region switch or cache invalidation while parallel backend work is
//! in flight).

use std::sync::OnceLock;

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Key, Margin, Modifiers, Pos2, Rect, ScrollArea, Sense,
    Shadow, Stroke, StrokeKind, TextEdit, Ui,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use crate::api::{detect_system_region, normalize_region};

use super::design;
use super::helpers::UiAction;
use super::library_views::{
    SETTINGS_CARD_PAD, SETTINGS_DROPDOWN_H, SETTINGS_ROW_MIN_H, SettingsPalette,
    popup_enter_progress, settings_group, settings_lerp_color, settings_row_layout,
};

const REGION_MENU_RADIUS: u8 = 11;
const REGION_ROW_H: f32 = 34.0;
const REGION_POPUP_MAX_LIST_H: f32 = 280.0;

/// All 249 officially assigned ISO 3166-1 alpha-2 codes paired with their
/// display names, sorted alphabetically by name.
const ISO_COUNTRIES: [(&str, &str); 249] = [
    ("AF", "Afghanistan"),
    ("AX", "Åland Islands"),
    ("AL", "Albania"),
    ("DZ", "Algeria"),
    ("AS", "American Samoa"),
    ("AD", "Andorra"),
    ("AO", "Angola"),
    ("AI", "Anguilla"),
    ("AQ", "Antarctica"),
    ("AG", "Antigua and Barbuda"),
    ("AR", "Argentina"),
    ("AM", "Armenia"),
    ("AW", "Aruba"),
    ("AU", "Australia"),
    ("AT", "Austria"),
    ("AZ", "Azerbaijan"),
    ("BS", "Bahamas"),
    ("BH", "Bahrain"),
    ("BD", "Bangladesh"),
    ("BB", "Barbados"),
    ("BY", "Belarus"),
    ("BE", "Belgium"),
    ("BZ", "Belize"),
    ("BJ", "Benin"),
    ("BM", "Bermuda"),
    ("BT", "Bhutan"),
    ("BO", "Bolivia"),
    ("BQ", "Bonaire, Sint Eustatius and Saba"),
    ("BA", "Bosnia and Herzegovina"),
    ("BW", "Botswana"),
    ("BV", "Bouvet Island"),
    ("BR", "Brazil"),
    ("IO", "British Indian Ocean Territory"),
    ("BN", "Brunei Darussalam"),
    ("BG", "Bulgaria"),
    ("BF", "Burkina Faso"),
    ("BI", "Burundi"),
    ("CV", "Cabo Verde"),
    ("KH", "Cambodia"),
    ("CM", "Cameroon"),
    ("CA", "Canada"),
    ("KY", "Cayman Islands"),
    ("CF", "Central African Republic"),
    ("TD", "Chad"),
    ("CL", "Chile"),
    ("CN", "China"),
    ("CX", "Christmas Island"),
    ("CC", "Cocos (Keeling) Islands"),
    ("CO", "Colombia"),
    ("KM", "Comoros"),
    ("CG", "Congo"),
    ("CD", "Congo (Democratic Republic)"),
    ("CK", "Cook Islands"),
    ("CR", "Costa Rica"),
    ("CI", "Côte d'Ivoire"),
    ("HR", "Croatia"),
    ("CU", "Cuba"),
    ("CW", "Curaçao"),
    ("CY", "Cyprus"),
    ("CZ", "Czechia"),
    ("DK", "Denmark"),
    ("DJ", "Djibouti"),
    ("DM", "Dominica"),
    ("DO", "Dominican Republic"),
    ("EC", "Ecuador"),
    ("EG", "Egypt"),
    ("SV", "El Salvador"),
    ("GQ", "Equatorial Guinea"),
    ("ER", "Eritrea"),
    ("EE", "Estonia"),
    ("SZ", "Eswatini"),
    ("ET", "Ethiopia"),
    ("FK", "Falkland Islands"),
    ("FO", "Faroe Islands"),
    ("FJ", "Fiji"),
    ("FI", "Finland"),
    ("FR", "France"),
    ("GF", "French Guiana"),
    ("PF", "French Polynesia"),
    ("TF", "French Southern Territories"),
    ("GA", "Gabon"),
    ("GM", "Gambia"),
    ("GE", "Georgia"),
    ("DE", "Germany"),
    ("GH", "Ghana"),
    ("GI", "Gibraltar"),
    ("GR", "Greece"),
    ("GL", "Greenland"),
    ("GD", "Grenada"),
    ("GP", "Guadeloupe"),
    ("GU", "Guam"),
    ("GT", "Guatemala"),
    ("GG", "Guernsey"),
    ("GN", "Guinea"),
    ("GW", "Guinea-Bissau"),
    ("GY", "Guyana"),
    ("HT", "Haiti"),
    ("HM", "Heard Island and McDonald Islands"),
    ("VA", "Holy See"),
    ("HN", "Honduras"),
    ("HK", "Hong Kong"),
    ("HU", "Hungary"),
    ("IS", "Iceland"),
    ("IN", "India"),
    ("ID", "Indonesia"),
    ("IR", "Iran"),
    ("IQ", "Iraq"),
    ("IE", "Ireland"),
    ("IM", "Isle of Man"),
    ("IL", "Israel"),
    ("IT", "Italy"),
    ("JM", "Jamaica"),
    ("JP", "Japan"),
    ("JE", "Jersey"),
    ("JO", "Jordan"),
    ("KZ", "Kazakhstan"),
    ("KE", "Kenya"),
    ("KI", "Kiribati"),
    ("KP", "Korea (North)"),
    ("KR", "Korea (South)"),
    ("KW", "Kuwait"),
    ("KG", "Kyrgyzstan"),
    ("LA", "Laos"),
    ("LV", "Latvia"),
    ("LB", "Lebanon"),
    ("LS", "Lesotho"),
    ("LR", "Liberia"),
    ("LY", "Libya"),
    ("LI", "Liechtenstein"),
    ("LT", "Lithuania"),
    ("LU", "Luxembourg"),
    ("MO", "Macao"),
    ("MG", "Madagascar"),
    ("MW", "Malawi"),
    ("MY", "Malaysia"),
    ("MV", "Maldives"),
    ("ML", "Mali"),
    ("MT", "Malta"),
    ("MH", "Marshall Islands"),
    ("MQ", "Martinique"),
    ("MR", "Mauritania"),
    ("MU", "Mauritius"),
    ("YT", "Mayotte"),
    ("MX", "Mexico"),
    ("FM", "Micronesia"),
    ("MD", "Moldova"),
    ("MC", "Monaco"),
    ("MN", "Mongolia"),
    ("ME", "Montenegro"),
    ("MS", "Montserrat"),
    ("MA", "Morocco"),
    ("MZ", "Mozambique"),
    ("MM", "Myanmar"),
    ("NA", "Namibia"),
    ("NR", "Nauru"),
    ("NP", "Nepal"),
    ("NL", "Netherlands"),
    ("NC", "New Caledonia"),
    ("NZ", "New Zealand"),
    ("NI", "Nicaragua"),
    ("NE", "Niger"),
    ("NG", "Nigeria"),
    ("NU", "Niue"),
    ("NF", "Norfolk Island"),
    ("MK", "North Macedonia"),
    ("MP", "Northern Mariana Islands"),
    ("NO", "Norway"),
    ("OM", "Oman"),
    ("PK", "Pakistan"),
    ("PW", "Palau"),
    ("PS", "Palestine"),
    ("PA", "Panama"),
    ("PG", "Papua New Guinea"),
    ("PY", "Paraguay"),
    ("PE", "Peru"),
    ("PH", "Philippines"),
    ("PN", "Pitcairn"),
    ("PL", "Poland"),
    ("PT", "Portugal"),
    ("PR", "Puerto Rico"),
    ("QA", "Qatar"),
    ("RE", "Réunion"),
    ("RO", "Romania"),
    ("RU", "Russia"),
    ("RW", "Rwanda"),
    ("BL", "Saint Barthélemy"),
    ("SH", "Saint Helena"),
    ("KN", "Saint Kitts and Nevis"),
    ("LC", "Saint Lucia"),
    ("MF", "Saint Martin"),
    ("PM", "Saint Pierre and Miquelon"),
    ("VC", "Saint Vincent and the Grenadines"),
    ("WS", "Samoa"),
    ("SM", "San Marino"),
    ("ST", "Sao Tome and Principe"),
    ("SA", "Saudi Arabia"),
    ("SN", "Senegal"),
    ("RS", "Serbia"),
    ("SC", "Seychelles"),
    ("SL", "Sierra Leone"),
    ("SG", "Singapore"),
    ("SX", "Sint Maarten"),
    ("SK", "Slovakia"),
    ("SI", "Slovenia"),
    ("SB", "Solomon Islands"),
    ("SO", "Somalia"),
    ("ZA", "South Africa"),
    ("GS", "South Georgia and the South Sandwich Islands"),
    ("SS", "South Sudan"),
    ("ES", "Spain"),
    ("LK", "Sri Lanka"),
    ("SD", "Sudan"),
    ("SR", "Suriname"),
    ("SJ", "Svalbard and Jan Mayen"),
    ("SE", "Sweden"),
    ("CH", "Switzerland"),
    ("SY", "Syria"),
    ("TW", "Taiwan"),
    ("TJ", "Tajikistan"),
    ("TZ", "Tanzania"),
    ("TH", "Thailand"),
    ("TL", "Timor-Leste"),
    ("TG", "Togo"),
    ("TK", "Tokelau"),
    ("TO", "Tonga"),
    ("TT", "Trinidad and Tobago"),
    ("TN", "Tunisia"),
    ("TR", "Türkiye"),
    ("TM", "Turkmenistan"),
    ("TC", "Turks and Caicos Islands"),
    ("TV", "Tuvalu"),
    ("UG", "Uganda"),
    ("UA", "Ukraine"),
    ("AE", "United Arab Emirates"),
    ("GB", "United Kingdom"),
    ("US", "United States"),
    ("UM", "United States Minor Outlying Islands"),
    ("UY", "Uruguay"),
    ("UZ", "Uzbekistan"),
    ("VU", "Vanuatu"),
    ("VE", "Venezuela"),
    ("VN", "Vietnam"),
    ("VG", "Virgin Islands (British)"),
    ("VI", "Virgin Islands (U.S.)"),
    ("WF", "Wallis and Futuna"),
    ("EH", "Western Sahara"),
    ("YE", "Yemen"),
    ("ZM", "Zambia"),
    ("ZW", "Zimbabwe"),
];

#[derive(Clone, Debug)]
struct RegionDropdownState {
    anchor: Rect,
    opened_at: f64,
    query: String,
    focus_search: bool,
}

fn region_dropdown_id() -> egui::Id {
    egui::Id::unique("part-c-content-region-dropdown")
}

fn cached_system_region() -> Option<&'static str> {
    static DETECTED: OnceLock<Option<String>> = OnceLock::new();
    DETECTED
        .get_or_init(|| detect_system_region().and_then(|r| normalize_region(&r)))
        .as_deref()
}

/// Returns the display name for a validated ISO 3166-1 alpha-2 country code.
pub(super) fn region_name(code: &str) -> Option<&'static str> {
    let norm = normalize_region(code)?;
    ISO_COUNTRIES
        .iter()
        .find_map(|&(c, name)| (c == norm).then_some(name))
}

pub(super) fn format_region_option(name: &str, code: &str) -> String {
    format!("{name} ({code})")
}

pub(super) fn automatic_region_label(detected: Option<&str>) -> String {
    match detected.and_then(normalize_region) {
        Some(code) => {
            let display = region_name(&code).unwrap_or(&code);
            format!("Automatic ({display})")
        }
        None => "Automatic (system region)".to_owned(),
    }
}

pub(super) fn region_selector_label(manual: Option<&str>, detected: Option<&str>) -> String {
    match manual.and_then(normalize_region) {
        Some(code) => {
            let name = region_name(&code).unwrap_or(&code);
            format_region_option(name, &code)
        }
        None => automatic_region_label(detected),
    }
}

pub(super) fn filter_countries(query: &str) -> Vec<(&'static str, &'static str)> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return ISO_COUNTRIES.to_vec();
    }
    let alias_gb = q == "uk";
    ISO_COUNTRIES
        .iter()
        .copied()
        .filter(|&(code, name)| {
            (alias_gb && code == "GB")
                || code.to_ascii_lowercase().contains(&q)
                || name.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

fn show_automatic_option(query: &str, detected: Option<&str>) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    let label = automatic_region_label(detected).to_ascii_lowercase();
    let code_hit = detected
        .and_then(normalize_region)
        .is_some_and(|c| c.to_ascii_lowercase().contains(&q));
    label.contains(&q) || "system".contains(&q) || code_hit
}

/// Draws the compact `Content region` settings group inside
/// `Storage and privacy > Content filters`.
pub(super) fn draw_content_region_group(
    ui: &mut Ui,
    manual_region: Option<&str>,
    pal: &SettingsPalette,
    acts: &mut Vec<UiAction>,
) {
    draw_content_region_group_with_detected(ui, manual_region, cached_system_region(), pal, acts);
}

fn draw_content_region_group_with_detected(
    ui: &mut Ui,
    manual_region: Option<&str>,
    detected: Option<&str>,
    pal: &SettingsPalette,
    acts: &mut Vec<UiAction>,
) {
    let selected_code = manual_region.and_then(normalize_region);
    let current_label = region_selector_label(selected_code.as_deref(), detected);
    let meta = "Used for signed-out feeds. Restart required to apply changes.";

    settings_group(ui, "Content region", pal, |ui| {
        let avail_w = ui.available_width();
        let stack = avail_w < 520.0;
        let control_w = if stack {
            (avail_w - SETTINGS_CARD_PAD * 2.0).clamp(160.0, 320.0)
        } else {
            (avail_w * 0.36).clamp(200.0, 280.0)
        };
        let layout = settings_row_layout(
            ui,
            true,
            "Content region",
            Some(meta),
            true,
            pal,
            control_w,
            SETTINGS_DROPDOWN_H,
            stack,
            SETTINGS_ROW_MIN_H,
            false,
            true,
        );
        let rect = layout.control;
        let resp = ui.interact(
            rect,
            ui.make_persistent_id("settings-select-content-region"),
            Sense::click(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("Content region: {current_label}"),
            )
        });
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let hover_t = design::timed_bool(
                ui,
                resp.id.with("hov"),
                resp.hovered() || resp.has_focus(),
                design::SHELL_HOVER_SECS,
            );
            let bg = settings_lerp_color(pal.control, pal.hover, hover_t);
            let border = settings_lerp_color(pal.border, pal.muted, hover_t);
            p.rect_filled(rect, CornerRadius::same(8), bg);
            p.rect_stroke(
                rect,
                CornerRadius::same(8),
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
            if resp.has_focus() {
                p.rect_stroke(
                    rect.expand(1.0),
                    CornerRadius::same(9),
                    ui.visuals().selection.stroke,
                    StrokeKind::Inside,
                );
            }
            let mut job = LayoutJob::single_section(
                current_label,
                egui::TextFormat {
                    font_id: FontId::proportional(13.0),
                    color: pal.text,
                    ..Default::default()
                },
            );
            job.wrap = TextWrapping {
                max_width: (rect.width() - 36.0).max(40.0),
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            let galley = p.layout_job(job);
            let gh = galley.size().y;
            p.galley(
                Pos2::new(rect.left() + 10.0, rect.center().y - gh * 0.5),
                galley,
                pal.text,
            );
            let cx = rect.right() - 18.0;
            let cy = rect.center().y;
            let cst = Stroke::new(1.5, pal.muted);
            p.line_segment(
                [Pos2::new(cx, cy - 2.5), Pos2::new(cx + 4.0, cy + 1.5)],
                cst,
            );
            p.line_segment(
                [Pos2::new(cx + 4.0, cy + 1.5), Pos2::new(cx + 8.0, cy - 2.5)],
                cst,
            );
        }
        if resp.hovered() {
            resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
        }

        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let id = region_dropdown_id();
        let mut state: Option<RegionDropdownState> = ctx
            .data(|d| d.get_temp::<Option<RegionDropdownState>>(id))
            .unwrap_or_default();
        if resp.clicked() {
            state = if state.is_some() {
                None
            } else {
                Some(RegionDropdownState {
                    anchor: rect,
                    opened_at: now,
                    query: String::new(),
                    focus_search: true,
                })
            };
        } else if let Some(st) = state.as_mut() {
            st.anchor = rect;
        }

        if let Some(mut st) = state.clone() {
            let (picked, close) =
                draw_region_popup(&ctx, &mut st, selected_code.as_deref(), detected);
            if let Some(choice) = picked {
                let normalized = choice.as_deref().and_then(normalize_region);
                acts.push(UiAction::SetContentRegion(normalized));
            }
            state = if close { None } else { Some(st) };
        }
        ctx.data_mut(|d| d.insert_temp(id, state));
    });
}

fn region_popup_item(ui: &mut Ui, width: f32, label: &str, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, REGION_ROW_H), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.to_owned()));
    if ui.is_rect_visible(rect) {
        let pp = design::PopupPalette::from_ui(ui);
        let p = ui.painter();
        if resp.hovered() || resp.has_focus() {
            p.rect_filled(rect, CornerRadius::same(6), pp.hover_bg);
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(6),
                ui.visuals().selection.stroke,
                StrokeKind::Inside,
            );
        }
        let fg = pp.text;
        let mut job = LayoutJob::single_section(
            label.to_owned(),
            egui::TextFormat {
                font_id: FontId::proportional(13.0),
                color: fg,
                ..Default::default()
            },
        );
        job.wrap = TextWrapping {
            max_width: (width - 36.0).max(40.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let galley = p.layout_job(job);
        let gh = galley.size().y;
        p.galley(
            Pos2::new(rect.left() + 10.0, rect.center().y - gh * 0.5),
            galley,
            fg,
        );
        if selected {
            let cx = rect.right() - 18.0;
            let cy = rect.center().y;
            let cst = Stroke::new(1.6, pp.check);
            p.line_segment(
                [Pos2::new(cx - 4.0, cy), Pos2::new(cx - 1.0, cy + 3.0)],
                cst,
            );
            p.line_segment(
                [Pos2::new(cx - 1.0, cy + 3.0), Pos2::new(cx + 4.5, cy - 4.0)],
                cst,
            );
        }
    }
    resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.clicked()
}

fn draw_region_popup(
    ctx: &egui::Context,
    state: &mut RegionDropdownState,
    selected_code: Option<&str>,
    detected: Option<&str>,
) -> (Option<Option<String>>, bool) {
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        return (None, true);
    }
    let now = ctx.input(|i| i.time);
    let enter_t = popup_enter_progress(ctx, state.opened_at, now);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };
    let screen = ctx.content_rect();
    let pop_w = state
        .anchor
        .width()
        .max(260.0)
        .min((screen.width() - 16.0).max(180.0));
    let show_auto = show_automatic_option(&state.query, detected);
    let matches = filter_countries(&state.query);
    let row_count = usize::from(show_auto) + matches.len();
    let search_h = 34.0;
    let list_h = ((row_count.max(1) as f32) * REGION_ROW_H).min(REGION_POPUP_MAX_LIST_H);
    let est_h = (search_h + 10.0 + list_h + 10.0).min((screen.height() - 16.0).max(96.0));
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - pop_w - 8.0).max(min_x);
    let pos_x = state.anchor.left().clamp(min_x, max_x);
    let base_y = if state.anchor.bottom() + 5.0 + est_h > screen.bottom() - 8.0 {
        (state.anchor.top() - est_h - 5.0).max(screen.top() + 8.0)
    } else {
        (state.anchor.bottom() + 5.0).max(screen.top() + 8.0)
    };
    let pos_y = base_y - (1.0 - enter_t) * 5.0;

    let dark = ctx.global_style().visuals.dark_mode;
    let pp = design::PopupPalette::for_theme(dark);
    let mut picked: Option<Option<String>> = None;
    let mut popup_rect = Rect::NOTHING;
    let _ = egui::Area::new(egui::Id::unique("part-c-content-region-popup"))
        .order(egui::Order::Tooltip)
        .fixed_pos(Pos2::new(pos_x, pos_y))
        .show(ctx, |ui| {
            ui.set_width(pop_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(fade(design::shell_popup_bg(dark)))
                .stroke(Stroke::new(1.0, fade(pp.border)))
                .corner_radius(CornerRadius::same(REGION_MENU_RADIUS))
                .shadow(Shadow {
                    offset: [0, 12],
                    blur: 35,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(153)),
                })
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    let iw = (pop_w - 12.0).max(140.0);
                    ui.set_width(iw);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    egui::Frame::NONE
                        .fill(if dark {
                            Color32::from_white_alpha(18)
                        } else {
                            pp.input_bg
                        })
                        .stroke(Stroke::new(
                            1.0,
                            if dark {
                                Color32::from_white_alpha(40)
                            } else {
                                pp.input_stroke
                            },
                        ))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            let hint_col = if dark {
                                Color32::from_rgb(0x9A, 0xA0, 0xAA)
                            } else {
                                pp.muted
                            };
                            let edit = ui.add_sized(
                                vec2((iw - 16.0).max(100.0), 20.0),
                                TextEdit::singleline(&mut state.query)
                                    .id(egui::Id::unique("part-c-region-search-input"))
                                    .frame(egui::Frame::NONE)
                                    .font(FontId::proportional(13.0))
                                    .text_color(pp.text)
                                    .hint_text(
                                        egui::RichText::new("Search country or code…")
                                            .color(hint_col),
                                    ),
                            );
                            if state.focus_search {
                                edit.request_focus();
                                state.focus_search = false;
                            }
                        });

                    let max_list = (screen.height() - 80.0).clamp(68.0, REGION_POPUP_MAX_LIST_H);
                    ScrollArea::vertical()
                        .id_salt("part-c-region-list")
                        .max_height(max_list)
                        .show(ui, |ui| {
                            ui.set_width(iw);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if show_auto {
                                let auto_label = automatic_region_label(detected);
                                if region_popup_item(ui, iw, &auto_label, selected_code.is_none()) {
                                    picked = Some(None);
                                }
                            }
                            for (code, name) in matches {
                                let label = format_region_option(name, code);
                                let selected = selected_code == Some(code);
                                if region_popup_item(ui, iw, &label, selected) {
                                    picked = Some(Some(code.to_owned()));
                                }
                            }
                            if !show_auto && row_count == 0 {
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new("No matching countries")
                                        .size(12.5)
                                        .color(if dark {
                                            Color32::from_rgb(0x9A, 0xA0, 0xAA)
                                        } else {
                                            pp.muted
                                        }),
                                );
                                ui.add_space(6.0);
                            }
                        });
                });
            popup_rect = frame.response.rect;
        });

    let outside = design::scrolled_outside(ctx, popup_rect)
        || ctx.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer
                    .press_origin()
                    .is_some_and(|p| !popup_rect.contains(p) && !state.anchor.contains(p))
        });
    let close = outside || picked.is_some();
    (picked, close)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, PointerButton, RawInput};

    fn find_label(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
        let update = out.platform_output.accesskit_update.as_ref()?;
        for (_, node) in &update.nodes {
            if node.label() == Some(label)
                && let Some(b) = node.bounds()
            {
                return Some(Pos2::new(
                    (b.x0 as f32 + b.x1 as f32) * 0.5,
                    (b.y0 as f32 + b.y1 as f32) * 0.5,
                ));
            }
        }
        None
    }

    fn run(
        ctx: &egui::Context,
        size: egui::Vec2,
        events: Vec<Event>,
        manual: Option<&str>,
        detected: Option<&str>,
        dark: bool,
        acts: &mut Vec<UiAction>,
    ) -> egui::FullOutput {
        ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                time: Some(1.0),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let pal = super::super::library_views::settings_palette(ui);
                    draw_content_region_group_with_detected(ui, manual, detected, &pal, acts);
                });
            },
        );
        out.textures_delta.clear();
        out
    }

    fn click(
        ctx: &egui::Context,
        size: egui::Vec2,
        pos: Pos2,
        manual: Option<&str>,
        detected: Option<&str>,
        acts: &mut Vec<UiAction>,
    ) -> egui::FullOutput {
        let _ = run(
            ctx,
            size,
            vec![Event::PointerMoved(pos)],
            manual,
            detected,
            true,
            acts,
        );
        let _ = run(
            ctx,
            size,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            manual,
            detected,
            true,
            acts,
        );
        run(
            ctx,
            size,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            manual,
            detected,
            true,
            acts,
        )
    }

    #[test]
    fn iso_country_table_matches_region_validator_exactly() {
        assert_eq!(ISO_COUNTRIES.len(), 249);
        let mut seen = std::collections::HashSet::new();
        for (code, name) in ISO_COUNTRIES {
            assert_eq!(normalize_region(code).as_deref(), Some(code));
            assert!(!name.trim().is_empty(), "empty name for {code}");
            assert!(seen.insert(code), "duplicate code {code}");
        }
        assert_eq!(region_name("IN"), Some("India"));
        assert_eq!(region_name("uk"), Some("United Kingdom"));
        assert_eq!(region_name("XX"), None);
        assert_eq!(automatic_region_label(Some("IN")), "Automatic (India)");
        assert_eq!(
            automatic_region_label(Some("XX")),
            "Automatic (system region)"
        );
        assert_eq!(automatic_region_label(None), "Automatic (system region)");
        assert_eq!(
            region_selector_label(Some("gb"), Some("IN")),
            "United Kingdom (GB)"
        );
        assert_eq!(region_selector_label(None, Some("IN")), "Automatic (India)");
    }

    #[test]
    fn region_filter_matches_name_code_and_uk_alias() {
        let ind = filter_countries("india");
        assert!(ind.iter().any(|&(c, _)| c == "IN"));
        let by_code = filter_countries("us");
        assert!(by_code.iter().any(|&(c, _)| c == "US"));
        let uk = filter_countries("uk");
        assert!(uk.iter().any(|&(c, _)| c == "GB"));
        assert!(filter_countries("zzzzzz").is_empty());
        assert!(show_automatic_option("auto", Some("IN")));
        assert!(show_automatic_option("india", Some("IN")));
        assert!(!show_automatic_option("zzzzzz", Some("IN")));
    }

    #[test]
    fn region_dropdown_selects_manual_and_resets_to_automatic() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let size = vec2(960.0, 720.0);
        let mut acts = Vec::new();

        let out = run(&ctx, size, vec![], None, Some("IN"), true, &mut acts);
        let trig = find_label(&out, "Content region: Automatic (India)").expect("trigger missing");
        let _ = click(&ctx, size, trig, None, Some("IN"), &mut acts);
        // Filter to United Kingdom (let the filtered list settle one frame) and select it.
        let _ = run(
            &ctx,
            size,
            vec![Event::Text("United Kingdom".into())],
            None,
            Some("IN"),
            true,
            &mut acts,
        );
        let opened = run(&ctx, size, vec![], None, Some("IN"), true, &mut acts);
        let gb_pos = find_label(&opened, "United Kingdom (GB)").expect("GB option missing");
        let _ = click(&ctx, size, gb_pos, None, Some("IN"), &mut acts);
        assert_eq!(acts, vec![UiAction::SetContentRegion(Some("GB".into()))]);

        // Re-open with manual GB and reset to Automatic.
        acts.clear();
        let out2 = run(&ctx, size, vec![], Some("GB"), Some("IN"), false, &mut acts);
        let trig2 = find_label(&out2, "Content region: United Kingdom (GB)")
            .expect("manual trigger missing");
        let opened2 = click(&ctx, size, trig2, Some("GB"), Some("IN"), &mut acts);
        let auto_pos = find_label(&opened2, "Automatic (India)").expect("auto option missing");
        let _ = click(&ctx, size, auto_pos, Some("GB"), Some("IN"), &mut acts);
        assert_eq!(acts, vec![UiAction::SetContentRegion(None)]);
    }
}
