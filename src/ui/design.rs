//! Shared palette, type scale, focus treatment and motion policy.
use crate::storage::global::Scheme;
use eframe::egui::{self, Color32, FontId, Rect, Response, Stroke, TextStyle, Theme, Ui, vec2};

pub const GAP: f32 = 14.0;
pub const CARD_META: f32 = 80.0;
pub const RAIL_BREAKPOINT: f32 = 850.0;
/// FP4.5D.4 navigation shell dimensions and timing tokens.
pub const HEADER_HEIGHT: f32 = 60.0;
pub const HEADER_COMPACT_BREAKPOINT: f32 = 620.0;
pub const HEADER_COMPACT_HEIGHT: f32 = 104.0;
pub const SIDEBAR_EXPANDED_W: f32 = 224.0;
pub const SIDEBAR_COLLAPSED_W: f32 = 56.0;
pub const SIDEBAR_ANIM_SECS: f32 = 0.22;
pub const NAV_ITEM_HEIGHT: f32 = 38.0;
pub const NAV_ICON_SIZE: f32 = 20.0;
pub const NAV_ITEM_RADIUS: u8 = 8;
pub const NAV_SECTION_GAP: f32 = 12.0;
pub const SEARCH_INPUT_HEIGHT: f32 = 38.0;
pub const SEARCH_INPUT_RADIUS: f32 = 19.0;
pub const ACCOUNT_AVATAR_SIZE: f32 = 36.0;
pub const SHELL_POPUP_RADIUS: f32 = 12.0;
pub const SHELL_POPUP_ANIM_SECS: f32 = 0.15;
pub const ANCHORED_MENU_SECS: f32 = 0.18;
pub const SHELL_HOVER_SECS: f32 = 0.14;
pub const NAV_ACCENT_STRIP_W: f32 = 3.0;
/// Shared-element morph durations (seconds) — FP4.5C locked specifications.
pub const MORPH_SECS: f32 = 0.28; // Card -> Watch, Watch <-> Video/Audio mini-player
pub const MORPH_BACK_CARD_SECS: f32 = MORPH_SECS; // Watch -> original video card
pub const MORPH_CONTROLS_FADE_SECS: f32 = 0.08; // Destination controls fade-in (final 80 ms)
pub const MORPH_THUMB_XFADE_SECS: f32 = 0.10; // Thumbnail -> decoded frame crossfade (when required)
/// Seekbar accent color used across Watch timeline and mini-players (`#FF0033`).
pub const SEEKBAR_COLOR: Color32 = Color32::from_rgb(0xFF, 0x00, 0x33);
/// Translucent popup background shared by Home/Search menus and the Watch nav drawer.
/// Preserves alpha `212`: `RGBA(8, 8, 8, 212)` (Dark) / `RGBA(248, 248, 248, 212)` (Light).
pub fn menu_bg(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgba_unmultiplied(8, 8, 8, 212)
    } else {
        Color32::from_rgba_unmultiplied(248, 248, 248, 212)
    }
}
/// Translucent popup background for shell popovers, menus, dropdowns and dialogs.
/// Preserves alpha `240`: `RGBA(8, 8, 8, 240)` (Dark) / `RGBA(248, 248, 248, 240)` (Light).
pub fn shell_popup_bg(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgba_unmultiplied(8, 8, 8, 240)
    } else {
        Color32::from_rgba_unmultiplied(248, 248, 248, 240)
    }
}
/// FP4.5D.5 channel page dimensions and timing tokens (approved reference:
/// banner `clamp(86px, 13vw, 152px)` r12, avatar 80px, title `clamp(22, 2.1vw, 30)`,
/// subscribe 37px, tab underline 3px `#FF0033`, search expansion 180ms, popover 150ms,
/// community card r12, menus `RGBA(8, 8, 8, 240)`).
pub const CHANNEL_BANNER_MIN_H: f32 = 86.0;
pub const CHANNEL_BANNER_MAX_H: f32 = 152.0;
pub const CHANNEL_BANNER_VW: f32 = 0.13;
pub const CHANNEL_BANNER_RADIUS: f32 = 12.0;
pub const CHANNEL_AVATAR_SIZE: f32 = 80.0;
pub const CHANNEL_AVATAR_COMPACT: f32 = 68.0;
pub const CHANNEL_AVATAR_NARROW: f32 = 54.0;
pub const CHANNEL_TITLE_MIN_SIZE: f32 = 24.0;
pub const CHANNEL_TITLE_MAX_SIZE: f32 = 30.0;
pub const CHANNEL_TITLE_VW: f32 = 0.021;
pub const CHANNEL_TITLE_COMPACT: f32 = 23.0;
pub const CHANNEL_TITLE_NARROW: f32 = 19.0;
pub const CHANNEL_ACTION_H: f32 = 37.0;
pub const CHANNEL_ACTION_H_NARROW: f32 = 32.0;
pub const CHANNEL_TAB_H: f32 = 46.0;
pub const CHANNEL_TAB_H_NARROW: f32 = 39.0;
pub const CHANNEL_TAB_BAR_H: f32 = 48.0;
pub const CHANNEL_TAB_UNDERLINE_H: f32 = 3.0;
pub const CHANNEL_TAB_UNDERLINE_SECS: f32 = 0.18;
pub const CHANNEL_SEARCH_EXPAND_SECS: f32 = 0.18;
pub const CHANNEL_SEARCH_INPUT_W: f32 = 214.0;
pub const CHANNEL_SEARCH_INPUT_W_COMPACT: f32 = 158.0;
pub const CHANNEL_SEARCH_TOGGLE: f32 = 34.0;
pub const CHANNEL_MENU_ENTER_SECS: f32 = 0.15;
pub const CHANNEL_ABOUT_W: f32 = 540.0;
pub const CHANNEL_ABOUT_ENTER_SECS: f32 = 0.16;
pub const CHANNEL_ABOUT_RADIUS: f32 = 13.0;
/// Translucent channel About dialog background.
/// Preserves alpha `245`: `RGBA(12, 12, 12, 245)` (Dark) / `RGBA(248, 248, 248, 245)` (Light).
pub fn channel_about_bg(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgba_unmultiplied(12, 12, 12, 245)
    } else {
        Color32::from_rgba_unmultiplied(248, 248, 248, 245)
    }
}
pub const COMMUNITY_CARD_RADIUS: f32 = 12.0;
pub const COMMUNITY_MAX_W: f32 = 680.0;
pub const COMMUNITY_GAP: f32 = 14.0;
pub const COMMUNITY_AVATAR: f32 = 36.0;
pub const CHANNEL_APPEAR_SECS: f32 = 0.18;
pub const MENU_BORDER: Color32 = Color32::from_rgb(0x46, 0x51, 0x5D);

/// Theme-aware semantic colors shared by non-overlay popups, menus, drawers,
/// dropdowns and dialogs. Dark mode preserves the existing palette; Light mode
/// pairs dark readable foregrounds and subtle dark-alpha fills with near-white
/// translucent surfaces (`menu_bg(false)`, `shell_popup_bg(false)`, `channel_about_bg(false)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupPalette {
    pub border: Color32,
    pub divider: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub icon: Color32,
    pub hover_bg: Color32,
    pub active_bg: Color32,
    pub selected_bg: Color32,
    pub selected_fg: Color32,
    pub check: Color32,
    pub danger: Color32,
    pub danger_icon: Color32,
    pub danger_hover_bg: Color32,
    pub link: Color32,
    pub input_bg: Color32,
    pub input_stroke: Color32,
}

impl PopupPalette {
    pub fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                border: MENU_BORDER,
                divider: Color32::from_rgb(0x35, 0x3B, 0x43),
                text: Color32::from_rgb(0xEC, 0xF0, 0xF4),
                muted: Color32::from_rgb(0xA4, 0xAF, 0xBA),
                icon: Color32::from_rgb(0xAA, 0xB9, 0xC8),
                hover_bg: Color32::from_white_alpha(21),
                active_bg: Color32::from_white_alpha(38),
                selected_bg: Color32::from_rgb(0x34, 0x3D, 0x49),
                selected_fg: Color32::WHITE,
                check: Color32::from_rgb(0xE8, 0x7A, 0x94),
                danger: Color32::from_rgb(0xFF, 0xA4, 0xB8),
                danger_icon: Color32::from_rgb(0xFF, 0x8A, 0xA3),
                danger_hover_bg: Color32::from_rgba_unmultiplied(0xA4, 0x3C, 0x53, 48),
                link: Color32::from_rgb(155, 197, 236),
                input_bg: Color32::from_rgb(0x20, 0x26, 0x2D),
                input_stroke: Color32::from_rgb(0x41, 0x4D, 0x5A),
            }
        } else {
            Self {
                border: Color32::from_rgb(0xC9, 0xCE, 0xD8),
                divider: Color32::from_black_alpha(28),
                text: Color32::from_rgb(0x1B, 0x1C, 0x24),
                muted: Color32::from_rgb(0x56, 0x59, 0x65),
                icon: Color32::from_rgb(0x46, 0x4C, 0x59),
                hover_bg: Color32::from_black_alpha(18),
                active_bg: Color32::from_black_alpha(32),
                selected_bg: Color32::from_rgb(0xDF, 0xE2, 0xE9),
                selected_fg: Color32::from_rgb(0x1B, 0x1C, 0x24),
                check: Color32::from_rgb(0xAE, 0x29, 0x29),
                danger: Color32::from_rgb(0xB0, 0x2A, 0x43),
                danger_icon: Color32::from_rgb(0xB0, 0x2A, 0x43),
                danger_hover_bg: Color32::from_rgba_unmultiplied(0xB0, 0x2A, 0x43, 24),
                link: Color32::from_rgb(0x12, 0x5C, 0x98),
                input_bg: Color32::WHITE,
                input_stroke: Color32::from_rgb(0xC9, 0xCE, 0xD8),
            }
        }
    }

    pub fn from_ui(ui: &Ui) -> Self {
        Self::for_theme(ui.visuals().dark_mode)
    }
}

/// Builds a theme-matched egui `Style` for non-overlay popup menus/dialogs so
/// buttons, separators and nested `egui::menu` submenus remain legible in both
/// Light and Dark modes (including runtime System theme switching).
pub fn popup_menu_style(
    ctx: &egui::Context,
    dark: bool,
    bg: Color32,
) -> std::sync::Arc<egui::Style> {
    let pal = PopupPalette::for_theme(dark);
    let mut mv = (*ctx.style_of(if dark { Theme::Dark } else { Theme::Light })).clone();
    mv.visuals.override_text_color = Some(if dark {
        Color32::from_rgb(230, 237, 243)
    } else {
        pal.text
    });
    mv.visuals.window_fill = bg;
    mv.visuals.window_stroke = Stroke::new(1.0, pal.border);
    mv.visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    mv.visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    mv.visuals.widgets.hovered.bg_fill = if dark {
        Color32::from_white_alpha(24)
    } else {
        pal.hover_bg
    };
    mv.visuals.widgets.hovered.weak_bg_fill = mv.visuals.widgets.hovered.bg_fill;
    mv.visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    mv.visuals.widgets.active.bg_fill = pal.active_bg;
    mv.visuals.widgets.active.weak_bg_fill = pal.active_bg;
    mv.visuals.widgets.active.bg_stroke = Stroke::NONE;
    mv.visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
    mv.visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
    std::sync::Arc::new(mv)
}

/// Returns `true` when wheel/trackpad scrolling happens outside `popup_rect`,
/// so anchored menus and popovers dismiss instead of floating over scrolled content.
pub fn scrolled_outside(ctx: &egui::Context, popup_rect: Rect) -> bool {
    if !popup_rect.is_positive() {
        return false;
    }
    ctx.input(|i| {
        let scrolled = i.smooth_scroll_delta.x.abs() > 0.5
            || i.smooth_scroll_delta.y.abs() > 0.5
            || i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::MouseWheel { delta, .. }
                        if delta.x.abs() > 0.5 || delta.y.abs() > 0.5
                )
            });
        scrolled
            && i.pointer
                .hover_pos()
                .is_none_or(|p| !popup_rect.contains(p))
    })
}
/// FP4.5D.6 local playlist redesign tokens (logical pixels / seconds).
pub const PLAYLIST_CARD_RADIUS: f32 = 12.0;
pub const PLAYLIST_COVER_RADIUS: f32 = 10.0;
pub const PLAYLIST_CARD_MIN_W: f32 = 225.0;
pub const PLAYLIST_CARD_COL_GAP: f32 = 16.0;
pub const PLAYLIST_CARD_ROW_GAP: f32 = 22.0;
pub const PLAYLIST_DETAIL_BREAKPOINT: f32 = 850.0;
pub const PLAYLIST_SUMMARY_MIN_W: f32 = 238.0;
pub const PLAYLIST_SUMMARY_MAX_W: f32 = 300.0;
pub const PLAYLIST_SUMMARY_RADIUS: f32 = 13.0;
pub const PLAYLIST_ROW_MIN_H: f32 = 80.0;
pub const PLAYLIST_ROW_THUMB_W: f32 = 112.0;
pub const PLAYLIST_ROW_THUMB_H: f32 = 63.0;
pub const PLAYLIST_ROW_RADIUS: f32 = 10.0;
pub const PLAYLIST_BUTTON_H: f32 = 36.0;
pub const PLAYLIST_ICON_BTN: f32 = 32.0;
pub const PLAYLIST_TITLE_SIZE: f32 = 14.0;
pub const PLAYLIST_META_SIZE: f32 = 12.0;
pub const PLAYLIST_APPEAR_SECS: f32 = 0.18;
pub const PLAYLIST_MENU_W: f32 = 232.0;
pub const PLAYLIST_MENU_RADIUS: f32 = 11.0;
pub const PLAYLIST_DIALOG_W: f32 = 410.0;
pub const PLAYLIST_DIALOG_RADIUS: f32 = 14.0;
/// Playlist detail video list row sizing (online and local detail views only).
pub const PLAYLIST_DETAIL_ROW_TITLE_SIZE: f32 = 16.0;
pub const PLAYLIST_DETAIL_ROW_META_SIZE: f32 = 13.0;
pub const PLAYLIST_DETAIL_ROW_TEXT_GAP: f32 = 16.0;

/// Responsive `(row_height, thumb_width, thumb_height)` for playlist detail video rows.
pub fn playlist_detail_row_metrics(avail_w: f32) -> (f32, f32, f32) {
    if avail_w >= 900.0 {
        (124.0, 192.0, 108.0)
    } else if avail_w >= 600.0 {
        (106.0, 160.0, 90.0)
    } else {
        (
            PLAYLIST_ROW_MIN_H,
            PLAYLIST_ROW_THUMB_W,
            PLAYLIST_ROW_THUMB_H,
        )
    }
}

/// FP4.5D.7A local/account history layout tokens (logical pixels / seconds).
pub const HISTORY_PAGE_TITLE_SIZE: f32 = 28.0;
pub const HISTORY_GROUP_TITLE_SIZE: f32 = 18.0;
pub const HISTORY_THUMB_RADIUS: f32 = 10.0;
pub const HISTORY_ROW_RADIUS: f32 = 10.0;
pub const HISTORY_ROW_GAP: f32 = 3.0;
pub const HISTORY_PROGRESS_H: f32 = 3.0;
pub const HISTORY_AUTO_LOAD_PX: f32 = 420.0;
pub const HISTORY_MAX_WIDTH: f32 = 1496.0;
pub const HISTORY_MENU_W: f32 = 236.0;
pub const HISTORY_MENU_RADIUS: f32 = 11.0;

/// D4B.1 responsive library list alignment: the title block is top-anchored to
/// its thumbnail with this fixed offset (logical px, inside the approved
/// 4–8 px band), instead of drifting toward the row's vertical center as
/// thumbnails grow.
pub const LIBRARY_LIST_TEXT_TOP_OFFSET: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HistoryRowMetrics {
    pub thumb_w: f32,
    pub thumb_h: f32,
    pub min_row_h: f32,
    pub text_gap: f32,
    pub title_size: f32,
    pub meta_size: f32,
    pub pad: f32,
    pub dots_size: f32,
    pub compact: bool,
    /// D4B.1: `true` for the responsive library list geometry
    /// ([`library_list_metrics`]) — the text block top-anchors to the
    /// thumbnail (see [`library_text_block_top`]). `false` keeps the legacy
    /// vertically-centered text block for views that were not part of the
    /// responsive redesign (e.g. Local Favorites on `history_row_metrics`).
    pub top_align_text: bool,
}

/// Responsive row geometry for local and account history based on available list width.
pub fn history_row_metrics(avail_w: f32) -> HistoryRowMetrics {
    if avail_w >= 900.0 {
        HistoryRowMetrics {
            thumb_w: 192.0,
            thumb_h: 108.0,
            min_row_h: 124.0,
            text_gap: 16.0,
            title_size: 16.0,
            meta_size: 13.0,
            pad: 8.0,
            dots_size: 32.0,
            compact: false,
            top_align_text: false,
        }
    } else if avail_w >= 600.0 {
        HistoryRowMetrics {
            thumb_w: 160.0,
            thumb_h: 90.0,
            min_row_h: 106.0,
            text_gap: 16.0,
            title_size: 16.0,
            meta_size: 13.0,
            pad: 8.0,
            dots_size: 32.0,
            compact: false,
            top_align_text: false,
        }
    } else if avail_w >= 296.0 {
        HistoryRowMetrics {
            thumb_w: 112.0,
            thumb_h: 63.0,
            min_row_h: 80.0,
            text_gap: 12.0,
            title_size: 14.0,
            meta_size: 12.0,
            pad: 8.0,
            dots_size: 32.0,
            compact: true,
            top_align_text: false,
        }
    } else {
        HistoryRowMetrics {
            thumb_w: 86.0,
            thumb_h: 48.375,
            min_row_h: 80.0,
            text_gap: 7.0,
            title_size: 14.0,
            meta_size: 12.0,
            pad: 5.0,
            dots_size: 26.0,
            compact: true,
            top_align_text: false,
        }
    }
}

/// Interpolates `(thumb_w, text_gap, title_size, meta_size, pad, dots_size)` across
/// the approved library list width anchors (600, 900, 1200, 1500+ px).
/// Keeps strict `16:9` aspect ratio and clamps thumbnails to at most `384 × 216 px`.
pub fn library_list_metrics(avail_w: f32) -> HistoryRowMetrics {
    const ANCHORS: [(f32, [f32; 6]); 4] = [
        // (width, [thumb_w, text_gap, title_size, meta_size, pad, dots_size])
        (600.0, [160.0, 16.0, 15.0, 12.5, 8.0, 32.0]),
        (900.0, [224.0, 18.0, 16.0, 13.0, 8.0, 32.0]),
        (1200.0, [320.0, 20.0, 17.5, 13.5, 10.0, 34.0]),
        (1500.0, [384.0, 22.0, 18.5, 14.0, 12.0, 36.0]),
    ];

    if avail_w < 296.0 {
        let thumb_w = 86.0_f32;
        return HistoryRowMetrics {
            thumb_w,
            thumb_h: thumb_w * 9.0 / 16.0,
            min_row_h: 80.0,
            text_gap: 7.0,
            title_size: 14.0,
            meta_size: 12.0,
            pad: 5.0,
            dots_size: 26.0,
            compact: true,
            top_align_text: true,
        };
    }
    if avail_w < 600.0 {
        return HistoryRowMetrics {
            thumb_w: 112.0,
            thumb_h: 63.0,
            min_row_h: 80.0,
            text_gap: 12.0,
            title_size: 14.0,
            meta_size: 12.0,
            pad: 8.0,
            dots_size: 32.0,
            compact: true,
            top_align_text: true,
        };
    }

    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let vals = if avail_w >= 1500.0 {
        ANCHORS[3].1
    } else {
        let mut out = ANCHORS[0].1;
        for w in ANCHORS.windows(2) {
            let (w0, v0) = w[0];
            let (w1, v1) = w[1];
            if avail_w >= w0 && avail_w < w1 {
                let t = (avail_w - w0) / (w1 - w0);
                for (o, (&a, &b)) in out.iter_mut().zip(v0.iter().zip(v1.iter())) {
                    *o = lerp(a, b, t);
                }
                break;
            }
        }
        out
    };

    let thumb_w = vals[0].min(384.0);
    let thumb_h = thumb_w * 9.0 / 16.0;
    let min_row_h = (thumb_h + 16.0).max(80.0);
    HistoryRowMetrics {
        thumb_w,
        thumb_h,
        min_row_h,
        text_gap: vals[1],
        title_size: vals[2],
        meta_size: vals[3],
        pad: vals[4],
        dots_size: vals[5],
        compact: false,
        top_align_text: true,
    }
}

/// D4B.1: vertical top of a row's text block for these metrics.
///
/// Rows drawn with the responsive library list geometry
/// (`HistoryRowMetrics::top_align_text`) anchor their title to the top of
/// the thumbnail plus [`LIBRARY_LIST_TEXT_TOP_OFFSET`] — the offset stays
/// constant at every window width and the block never drifts toward the
/// row's vertical center as thumbnails grow. Legacy geometry (views that
/// were not part of the responsive redesign, e.g. Local Favorites) keeps
/// its approved vertically-centered placement.
pub fn library_text_block_top(
    metrics: &HistoryRowMetrics,
    row_rect: Rect,
    thumb_rect: Rect,
    block_h: f32,
) -> f32 {
    if metrics.top_align_text {
        thumb_rect.top() + LIBRARY_LIST_TEXT_TOP_OFFSET
    } else {
        (row_rect.center().y - block_h * 0.5).max(row_rect.top() + 4.0)
    }
}

/// FP4.5D.7B account and local subscriptions layout tokens (logical pixels / seconds).
pub const SUBS_PAGE_TITLE_SIZE: f32 = 28.0;
pub const SUBS_SECTION_TITLE_SIZE: f32 = 18.0;
pub const SUBS_MAX_WIDTH: f32 = 1700.0;
pub const SUBS_PANEL_MIN_W: f32 = 256.0;
pub const SUBS_PANEL_MAX_W: f32 = 296.0;
pub const SUBS_PANEL_COMPACT_MIN_W: f32 = 216.0;
pub const SUBS_PANEL_COMPACT_MAX_W: f32 = 250.0;
pub const SUBS_PANEL_COMPACT_BP: f32 = 1000.0;
pub const SUBS_PANEL_STACK_BP: f32 = 700.0;
pub const SUBS_CHANNEL_AVATAR: f32 = 40.0;
pub const SUBS_CHANNEL_ROW_H: f32 = 62.0;
pub const SUBS_CARD_AVATAR: f32 = 36.0;
pub const SUBS_CARD_MIN_W: f32 = 234.0;
pub const SUBS_CARD_COMPACT_MIN_W: f32 = 212.0;
pub const SUBS_CARD_COMPACT_BP: f32 = 550.0;
pub const SUBS_THUMB_RADIUS: f32 = 10.0;
pub const SUBS_CARD_RADIUS: f32 = 12.0;
pub const SUBS_CARD_PAD: f32 = 4.0;
pub const SUBS_CARD_META: f32 = 96.0;
pub const SUBS_TITLE_SIZE: f32 = 15.0;
pub const SUBS_TITLE_COMPACT_SIZE: f32 = 14.0;
pub const SUBS_META_SIZE: f32 = 12.5;
pub const SUBS_META_SMALL_SIZE: f32 = 12.0;
pub const SUBS_GRID_GAP_X: f32 = 16.0;
pub const SUBS_GRID_GAP_Y: f32 = 24.0;
pub const SUBS_BTN_H: f32 = 36.0;
pub const SUBS_CHIP_H: f32 = 32.0;
pub const SUBS_SEARCH_H: f32 = 38.0;
pub const SUBS_SEARCH_RADIUS: f32 = 19.0;
pub const SUBS_MENU_W: f32 = 240.0;
pub const SUBS_MENU_RADIUS: f32 = 11.0;
pub const SUBS_DIALOG_W: f32 = 430.0;
pub const SUBS_DIALOG_RADIUS: f32 = 14.0;
pub const SUBS_APPEAR_SECS: f32 = 0.18;
pub const SUBS_AUTO_LOAD_PX: f32 = 420.0;

/// FP4.5D.7C Favorites and Watch Later layout tokens (logical pixels / seconds).
/// Row breakpoints reuse `history_row_metrics` (identical 192x108/124, 160x90/106, 112x63/80 specs).
pub const COLLECTION_MAX_WIDTH: f32 = 1510.0;
pub const COLLECTION_SECTION_ICON: f32 = 58.0;
pub const COLLECTION_SECTION_ICON_COMPACT: f32 = 44.0;
pub const COLLECTION_SECTION_ICON_RADIUS: f32 = 14.0;
pub const COLLECTION_ROW_GAP: f32 = 3.0;
pub const COLLECTION_HANDLE_W: f32 = 28.0;
pub const COLLECTION_HANDLE_COMPACT_W: f32 = 22.0;
pub const COLLECTION_BTN_H: f32 = 36.0;
pub const COLLECTION_SEARCH_H: f32 = 38.0;
pub const COLLECTION_SEARCH_RADIUS: f32 = 19.0;
pub const COLLECTION_MENU_W: f32 = 245.0;
pub const COLLECTION_MENU_RADIUS: f32 = 11.0;
pub const COLLECTION_DIALOG_W: f32 = 425.0;
pub const COLLECTION_DIALOG_RADIUS: f32 = 14.0;
pub const COLLECTION_APPEAR_SECS: f32 = 0.18;
pub const COLLECTION_AUTO_LOAD_PX: f32 = 420.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubsGridMetrics {
    pub cols: usize,
    pub card_w: f32,
    pub thumb_w: f32,
    pub thumb_h: f32,
    pub card_h: f32,
    pub title_size: f32,
    pub compact: bool,
}

/// Responsive card grid geometry for account and local subscriptions.
pub fn subs_grid_metrics(avail_w: f32) -> SubsGridMetrics {
    let safe_w = avail_w.max(180.0);
    let compact = safe_w <= SUBS_CARD_COMPACT_BP;
    let min_card = if compact {
        SUBS_CARD_COMPACT_MIN_W
    } else {
        SUBS_CARD_MIN_W
    };
    let title_size = if compact {
        SUBS_TITLE_COMPACT_SIZE
    } else {
        SUBS_TITLE_SIZE
    };
    let gap = SUBS_GRID_GAP_X;
    let cols = ((safe_w + gap) / (min_card + gap)).floor().clamp(1.0, 9.0) as usize;
    let card_w = ((safe_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(140.0);
    let thumb_w = (card_w - SUBS_CARD_PAD * 2.0).max(80.0);
    let thumb_h = (thumb_w * 9.0 / 16.0).round();
    let card_h = thumb_h + SUBS_CARD_META + SUBS_CARD_PAD * 2.0;
    SubsGridMetrics {
        cols,
        card_w,
        thumb_w,
        thumb_h,
        card_h,
        title_size,
        compact,
    }
}

/// Responsive left channel-panel width and inter-column gap for local subscriptions.
pub fn subs_channel_panel_metrics(avail_w: f32) -> (f32, f32) {
    if avail_w <= SUBS_PANEL_COMPACT_BP {
        let w = (avail_w * 0.28).clamp(SUBS_PANEL_COMPACT_MIN_W, SUBS_PANEL_COMPACT_MAX_W);
        (w, 16.0)
    } else {
        let w = (avail_w * 0.23).clamp(SUBS_PANEL_MIN_W, SUBS_PANEL_MAX_W);
        (w, 23.0)
    }
}

pub fn install(ctx: &egui::Context, scheme: Scheme, reduced_motion: bool) {
    ctx.set_theme(match scheme {
        Scheme::System => egui::ThemePreference::System,
        Scheme::Light => egui::ThemePreference::Light,
        Scheme::Dark | Scheme::Black => egui::ThemePreference::Dark,
    });
    for theme in [Theme::Dark, Theme::Light] {
        ctx.style_mut_of(theme, |style| {
            let dark = theme == Theme::Dark;
            let pair = |night, day| Color32::from_hex(if dark { night } else { day }).unwrap();
            let ink = pair("#ecedf0", "#1b1c24");
            let muted = pair("#afb2be", "#565965");
            let accent = pair("#ff8882", "#ae2929");
            let panel = if dark && scheme == Scheme::Black {
                Color32::BLACK
            } else {
                pair("#131417", "#f9f9fb")
            };
            let surface = pair("#202126", "#ffffff");
            let raised = pair("#292b31", "#ebedf1");
            let hover = pair("#363840", "#dfe2e9");
            let selected = pair("#512b30", "#ffded9");
            let edge = pair("#373941", "#d9dbe2");
            let v = &mut style.visuals;
            v.panel_fill = panel;
            v.window_fill = surface;
            v.extreme_bg_color = surface;
            v.faint_bg_color = raised;
            v.weak_text_color = Some(muted);
            v.hyperlink_color = pair("#8dcaff", "#125c98");
            v.error_fg_color = accent;
            v.warn_fg_color = pair("#ffca7d", "#854700");
            v.selection.bg_fill = selected;
            v.selection.stroke = Stroke::new(1.5, accent);
            v.window_stroke = Stroke::new(1.0, edge);
            let w = &mut v.widgets;
            for (state, fill) in [
                (&mut w.noninteractive, surface),
                (&mut w.inactive, raised),
                (&mut w.hovered, hover),
                (&mut w.active, selected),
                (&mut w.open, selected),
            ] {
                state.bg_fill = fill;
                state.weak_bg_fill = fill;
                state.bg_stroke = Stroke::NONE;
                state.fg_stroke = Stroke::new(1.5, ink);
                state.corner_radius = 6.into();
                state.expansion = 0.0;
            }
            w.noninteractive.bg_stroke = Stroke::new(1.0, edge);
            w.active.bg_stroke = v.selection.stroke;
            w.hovered.bg_stroke = Stroke::new(1.0, muted);
            style.spacing.item_spacing = vec2(7.0, 6.0);
            style.spacing.button_padding = vec2(9.0, 4.0);
            style.spacing.interact_size.y = 27.0;
            style.animation_time = if reduced_motion { 0.0 } else { 0.15 };
            for (kind, size) in [
                (TextStyle::Body, 14.0),
                (TextStyle::Button, 14.0),
                (TextStyle::Heading, 19.0),
                (TextStyle::Small, 12.0),
            ] {
                style.text_styles.insert(kind, FontId::proportional(size));
            }
        });
    }
    ctx.request_repaint();
}

pub fn motion(ui: &Ui, id: egui::Id, active: bool) -> f32 {
    if ui.style().animation_time == 0.0 {
        return f32::from(active);
    }
    ui.ctx().animate_bool_responsive(id, active)
}

/// Easing shared by non-morph UI transitions (matches `animate_bool_responsive`).
pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Smoothstep easing for FP4.5C shared-element morphs (`u * u * (3 - 2 * u)`).
pub fn smoothstep(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Normalized linear progress `u` and smoothstep eased factor `t` for a morph clock.
pub fn morph_progress(elapsed: f32, duration: f32) -> (f32, f32) {
    if duration <= 0.0 {
        return (1.0, 1.0);
    }
    let u = (elapsed / duration).clamp(0.0, 1.0);
    (u, smoothstep(u))
}

/// Destination controls opacity ramp over the final `MORPH_CONTROLS_FADE_SECS` (80 ms).
pub fn morph_controls_alpha(elapsed: f32, duration: f32) -> f32 {
    if duration <= 0.0 {
        return 1.0;
    }
    let start = (duration - MORPH_CONTROLS_FADE_SECS).max(0.0);
    if elapsed <= start {
        0.0
    } else if elapsed >= duration {
        1.0
    } else {
        smoothstep((elapsed - start) / (duration - start).max(0.001))
    }
}

fn animation_secs(ui: &Ui) -> f32 {
    ui.style().animation_time.max(0.0)
}

fn eased_progress(ui: &Ui, started: f64) -> f32 {
    let dur = animation_secs(ui);
    if dur <= 0.0 {
        return 1.0;
    }
    let t = ((ui.input(|i| i.time) - started) as f32 / dur).clamp(0.0, 1.0);
    if t < 1.0 {
        let remaining = (dur * (1.0 - t)).max(0.001);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
    }
    ease_out_cubic(t)
}

/// One-shot appear fade for content that just became visible (e.g. the first
/// feed cards after the skeleton). Unlike [`motion`], a fresh id starts at 0
/// and eases to 1 over `style.animation_time`; reduced motion is instant.
pub fn appear(ui: &Ui, id: egui::Id) -> f32 {
    // NOTE: `ui.input` and `ui.data_mut` share the context write lock, so the
    // input read must complete before entering `data_mut` (nested acquisition
    // would trip egui's deadlock watchdog).
    let now = ui.input(|i| i.time);
    let started = ui.data_mut(|d| {
        let key = id.with("appear-start");
        *d.get_temp_mut_or_insert_with(key, || now)
    });
    eased_progress(ui, started)
}

/// Appear fade that restarts whenever `key` changes (route navigation,
/// fullscreen enter/exit). Reduced motion is instant.
pub fn appear_on_change(ui: &Ui, id: egui::Id, key: u64) -> f32 {
    let now = ui.input(|i| i.time);
    let started = ui.data_mut(|d| {
        let slot = id.with("appear-change");
        let entry = d.get_temp_mut_or_insert_with(slot, || (key, now));
        if entry.0 != key {
            *entry = (key, now);
        }
        entry.1
    });
    eased_progress(ui, started)
}

/// Smooth eased bool transition with an explicit duration (seconds).
/// Returns exact `0.0`/`1.0` under reduced motion and stops repainting when settled.
pub fn timed_bool(ui: &Ui, id: egui::Id, active: bool, secs: f32) -> f32 {
    if ui.style().animation_time == 0.0 || secs <= 0.0 {
        return f32::from(active);
    }
    let raw = ui.ctx().animate_bool_with_time(id, active, secs);
    ease_out_cubic(raw)
}

/// One-shot appear fade over an explicit duration (seconds); instant under reduced motion.
pub fn timed_appear(ui: &Ui, id: egui::Id, secs: f32) -> f32 {
    if ui.style().animation_time == 0.0 || secs <= 0.0 {
        return 1.0;
    }
    let now = ui.input(|i| i.time);
    let started = ui.data_mut(|d| {
        let key = id.with("timed-appear-start");
        *d.get_temp_mut_or_insert_with(key, || now)
    });
    let t = ((now - started) as f32 / secs).clamp(0.0, 1.0);
    if t < 1.0 {
        let remaining = (secs * (1.0 - t)).max(0.001);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(remaining as f64));
    }
    ease_out_cubic(t)
}

/// Deterministic circular initials avatar fallback when no channel/author image URL is available.
pub fn paint_initials_avatar(ui: &Ui, rect: egui::Rect, name: &str) {
    const PALETTE: &[(u8, u8, u8)] = &[
        (0x36, 0x4B, 0x54),
        (0x3D, 0x46, 0x63),
        (0x3C, 0x52, 0x43),
        (0x5E, 0x42, 0x3D),
        (0x4E, 0x3E, 0x59),
        (0x38, 0x4A, 0x5C),
    ];
    let hash = name.bytes().fold(2166136261u32, |acc, b| {
        acc.wrapping_mul(16777619) ^ b as u32
    });
    let (r, g, b) = PALETTE[(hash as usize) % PALETTE.len()];
    let bg = Color32::from_rgb(r, g, b);
    let fg = Color32::from_rgb(0xEC, 0xF3, 0xF6);
    let ch_str: String = name
        .trim()
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_owned());
    let radius = rect.width().min(rect.height()) * 0.5;
    ui.painter().circle_filled(rect.center(), radius, bg);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        ch_str,
        FontId::proportional((rect.height() * 0.39).clamp(11.0, 16.0)),
        fg,
    );
}

/// Scrolls a widget into view once, exactly when it gains keyboard focus.
/// Fixes the documented defect where focus lands on `Load more comments`
/// (or a virtualized card) below the visible viewport.
pub fn scroll_focused_into_view(ui: &Ui, resp: &Response) {
    let id = resp.id.with("focus-scroll");
    let focused = resp.has_focus();
    let previous = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if focused && !previous {
        resp.scroll_to_me(Some(egui::Align::Center));
    }
    ui.data_mut(|d| d.insert_temp(id, focused));
}

#[cfg(test)]
mod tests {
    use super::{
        MORPH_BACK_CARD_SECS, MORPH_CONTROLS_FADE_SECS, MORPH_SECS, MORPH_THUMB_XFADE_SECS,
        ease_out_cubic, morph_controls_alpha, morph_progress, smoothstep,
    };

    #[test]
    fn easing_is_monotonic_and_bounded() {
        let mut last = -1.0;
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let v = ease_out_cubic(t);
            assert!((0.0..=1.0).contains(&v), "out of range: {v}");
            assert!(v >= last, "not monotonic at {t}");
            last = v;
        }
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_cubic(7.5), 1.0);
    }

    #[test]
    fn morph_window_is_short_and_sane() {
        const { assert!(MORPH_SECS == 0.28) };
        const { assert!(MORPH_BACK_CARD_SECS == 0.28) };
        const { assert!(MORPH_CONTROLS_FADE_SECS == 0.08) };
        const { assert!(MORPH_THUMB_XFADE_SECS == 0.10) };
        assert_eq!(smoothstep(0.0), 0.0);
        assert_eq!(smoothstep(0.5), 0.5);
        assert_eq!(smoothstep(1.0), 1.0);
        assert_eq!(smoothstep(-1.0), 0.0);
        assert_eq!(smoothstep(2.0), 1.0);
        assert_eq!(morph_progress(0.28, 0.28), (1.0, 1.0));
        assert_eq!(morph_controls_alpha(0.0, 0.28), 0.0);
        assert_eq!(morph_controls_alpha(0.20, 0.28), 0.0);
        let mid = morph_controls_alpha(0.24, 0.28);
        assert!(mid > 0.4 && mid < 0.6, "expected ~0.5 mid-fade, got {mid}");
        assert_eq!(morph_controls_alpha(0.28, 0.28), 1.0);
    }

    #[test]
    fn library_list_metrics_matches_anchors_interpolation_and_aspect_ratio() {
        let cases = [
            (400.0, 112.0, 63.0, 80.0),
            (599.0, 112.0, 63.0, 80.0),
            (600.0, 160.0, 90.0, 106.0),
            (900.0, 224.0, 126.0, 142.0),
            (1200.0, 320.0, 180.0, 196.0),
            (1500.0, 384.0, 216.0, 232.0),
            (2560.0, 384.0, 216.0, 232.0),
        ];
        for (w, tw, th, rh) in cases {
            let m = super::library_list_metrics(w);
            assert!(
                (m.thumb_w - tw).abs() < 1e-3,
                "w={w}: thumb_w={}",
                m.thumb_w
            );
            assert!(
                (m.thumb_h - th).abs() < 1e-3,
                "w={w}: thumb_h={}",
                m.thumb_h
            );
            assert!(
                (m.min_row_h - rh).abs() < 1e-3,
                "w={w}: min_row_h={}",
                m.min_row_h
            );
            assert!(
                ((m.thumb_w / m.thumb_h) - (16.0 / 9.0)).abs() < 1e-3,
                "w={w}: broken 16:9 ratio"
            );
        }

        // Midpoint interpolation is strictly monotonic and 16:9.
        let m750 = super::library_list_metrics(750.0);
        assert!((m750.thumb_w - 192.0).abs() < 1e-3);
        assert!((m750.thumb_h - 108.0).abs() < 1e-3);
        assert!((m750.min_row_h - 124.0).abs() < 1e-3);
        let m1050 = super::library_list_metrics(1050.0);
        assert!((m1050.thumb_w - 272.0).abs() < 1e-3);
        assert!((m1050.thumb_h - 153.0).abs() < 1e-3);
        assert!((m1050.min_row_h - 169.0).abs() < 1e-3);
        let m1350 = super::library_list_metrics(1350.0);
        assert!((m1350.thumb_w - 352.0).abs() < 1e-3);
        assert!((m1350.thumb_h - 198.0).abs() < 1e-3);
        assert!((m1350.min_row_h - 214.0).abs() < 1e-3);

        // Existing history_row_metrics stays unchanged for unrelated views.
        let legacy = super::history_row_metrics(1600.0);
        assert_eq!(
            (legacy.thumb_w, legacy.thumb_h, legacy.min_row_h),
            (192.0, 108.0, 124.0)
        );
    }

    #[test]
    fn d4b1_library_rows_top_align_text_and_legacy_rows_stay_centered() {
        // D4B.1 (B1–B3, B6, B8): the redesigned library list geometry top-anchors
        // its text block to the thumbnail (constant 4–8 px offset, independent of
        // thumbnail height) at every width, while the pre-redesign geometry keeps
        // its approved vertically-centered placement.
        let geometry = |m: &super::HistoryRowMetrics| -> (eframe::egui::Rect, eframe::egui::Rect) {
            let row_rect = eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1000.0, m.min_row_h),
            );
            let thumb_rect = eframe::egui::Rect::from_min_size(
                eframe::egui::pos2(
                    row_rect.left() + m.pad,
                    row_rect.center().y - m.thumb_h * 0.5,
                ),
                eframe::egui::vec2(m.thumb_w, m.thumb_h),
            );
            (row_rect, thumb_rect)
        };

        for w in [280.0, 500.0, 750.0, 1050.0, 1350.0, 1700.0] {
            let m = super::library_list_metrics(w);
            assert!(m.top_align_text, "library metrics at {w} must top-align");
            let (row_rect, thumb_rect) = geometry(&m);
            // The title offset from the thumbnail top stays inside the approved
            // 4–8 px band and does not grow with the text block or the thumbnail.
            for block_h in [24.0, 60.0, 120.0] {
                let y = super::library_text_block_top(&m, row_rect, thumb_rect, block_h);
                let off = y - thumb_rect.top();
                assert!(
                    (4.0..=8.0).contains(&off),
                    "title offset {off} px at width {w} (block {block_h})"
                );
            }
            // With tall rows (the wider-window scenario) the block must sit
            // near the top, never at the center.
            if m.min_row_h >= 100.0 {
                let y = super::library_text_block_top(&m, row_rect, thumb_rect, 100.0);
                assert!(
                    (y - row_rect.center().y).abs() > 20.0,
                    "text block drifted toward the vertical center at width {w}"
                );
            }
        }

        for w in [280.0, 500.0, 700.0, 1000.0, 1600.0] {
            let m = super::history_row_metrics(w);
            assert!(!m.top_align_text, "legacy metrics at {w} stay centered");
            let (row_rect, thumb_rect) = geometry(&m);
            let block_h = 40.0;
            let y = super::library_text_block_top(&m, row_rect, thumb_rect, block_h);
            let legacy_y = (row_rect.center().y - block_h * 0.5).max(row_rect.top() + 4.0);
            assert!(
                (y - legacy_y).abs() < 1e-6,
                "legacy centered placement must be preserved exactly"
            );
        }
    }

    fn rel_luminance(c: eframe::egui::Color32) -> f32 {
        let [r, g, b, _] = c.to_srgba_unmultiplied();
        let ch = |v: u8| {
            let s = v as f32 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
    }

    fn contrast_ratio(a: eframe::egui::Color32, b: eframe::egui::Color32) -> f32 {
        let l1 = rel_luminance(a);
        let l2 = rel_luminance(b);
        (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
    }

    #[test]
    fn popup_palette_preserves_alpha_and_readable_contrast_across_themes() {
        use eframe::egui::{Color32, Theme};
        for (dark, want_menu, want_shell, want_about) in [
            (
                true,
                Color32::from_rgba_unmultiplied(8, 8, 8, 212),
                Color32::from_rgba_unmultiplied(8, 8, 8, 240),
                Color32::from_rgba_unmultiplied(12, 12, 12, 245),
            ),
            (
                false,
                Color32::from_rgba_unmultiplied(248, 248, 248, 212),
                Color32::from_rgba_unmultiplied(248, 248, 248, 240),
                Color32::from_rgba_unmultiplied(248, 248, 248, 245),
            ),
        ] {
            let menu = super::menu_bg(dark);
            let shell = super::shell_popup_bg(dark);
            let about = super::channel_about_bg(dark);
            assert_eq!(menu, want_menu);
            assert_eq!(shell, want_shell);
            assert_eq!(about, want_about);
            assert_eq!(menu.a(), 212);
            assert_eq!(shell.a(), 240);
            assert_eq!(about.a(), 245);

            let pp = super::PopupPalette::for_theme(dark);
            for bg in [menu, shell, about] {
                assert!(
                    contrast_ratio(pp.text, bg) >= 10.0,
                    "dark={dark} text contrast too low"
                );
                assert!(
                    contrast_ratio(pp.muted, bg) >= 4.5,
                    "dark={dark} muted contrast too low"
                );
                assert!(
                    contrast_ratio(pp.icon, bg) >= 4.5,
                    "dark={dark} icon contrast too low"
                );
                assert!(
                    contrast_ratio(pp.danger, bg) >= 4.5,
                    "dark={dark} danger contrast too low"
                );
                assert!(
                    contrast_ratio(pp.link, bg) >= 4.5,
                    "dark={dark} link contrast too low"
                );
            }
            assert!(
                contrast_ratio(pp.selected_fg, pp.selected_bg) >= 7.0,
                "dark={dark} selected contrast too low"
            );
            assert!(
                contrast_ratio(pp.text, pp.input_bg) >= 10.0,
                "dark={dark} input text contrast too low"
            );
        }

        // Alpha is strictly identical between Light and Dark variants.
        assert_eq!(super::menu_bg(true).a(), super::menu_bg(false).a());
        assert_eq!(
            super::shell_popup_bg(true).a(),
            super::shell_popup_bg(false).a()
        );
        assert_eq!(
            super::channel_about_bg(true).a(),
            super::channel_about_bg(false).a()
        );

        // Runtime theme switching (Light -> Dark -> Black -> System) updates popup_menu_style.
        let ctx = eframe::egui::Context::default();
        super::install(&ctx, crate::storage::global::Scheme::Light, true);
        let light_style = super::popup_menu_style(&ctx, false, super::shell_popup_bg(false));
        assert_eq!(
            light_style.visuals.window_fill,
            Color32::from_rgba_unmultiplied(248, 248, 248, 240)
        );
        assert!(rel_luminance(light_style.visuals.override_text_color.unwrap()) < 0.1);
        assert_eq!(ctx.theme(), Theme::Light);

        super::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let dark_style = super::popup_menu_style(&ctx, true, super::shell_popup_bg(true));
        assert_eq!(
            dark_style.visuals.window_fill,
            Color32::from_rgba_unmultiplied(8, 8, 8, 240)
        );
        assert!(rel_luminance(dark_style.visuals.override_text_color.unwrap()) > 0.7);
        assert_eq!(ctx.theme(), Theme::Dark);

        super::install(&ctx, crate::storage::global::Scheme::Black, true);
        assert_eq!(ctx.theme(), Theme::Dark);
        super::install(&ctx, crate::storage::global::Scheme::System, true);
        assert_eq!(
            ctx.options(|o| o.theme_preference),
            eframe::egui::ThemePreference::System
        );
    }
}
