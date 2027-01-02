use std::sync::OnceLock;

use super::{LibrarySection, UiAction, design, icons::Icon};
use crate::{
    backend::BrowseTab,
    storage::{ProfileSummary, SearchHistoryItem},
};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Key, Margin, Rect, Sense, Shadow, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2,
};

/// Target height (logical px) for the unified native window header (FP4.5D.10.1).
pub const UNIFIED_HEADER_HEIGHT: f32 = 56.0;
/// Hover transition for window caption controls (120 ms, within 110–140 ms spec).
const CAPTION_HOVER_SECS: f32 = 0.12;
/// Watch-only overlay drawer width (logical px) and hamburger-to-cross morph duration.
pub const WATCH_DRAWER_W: f32 = 224.0;
pub const WATCH_MENU_MORPH_SECS: f32 = design::SIDEBAR_ANIM_SECS;
/// Embedded repository application icon (`packaging/windows/yt-rs.ico`).
const YT_RS_ICO: &[u8] = include_bytes!("../../packaging/windows/yt-rs.ico");

#[derive(Debug, Clone, Copy, PartialEq)]
struct HeaderMetrics {
    pad_left: f32,
    gap: f32,
    left_gap: f32,
    nav_gap: f32,
    btn_w: f32,
    btn_h: f32,
    icon_size: f32,
    brand_font: f32,
    brand_pad_x: f32,
    brand_mr: f32,
    show_brand_text: bool,
    drag_left_min: f32,
    drag_left_max: f32,
    drag_right_min: f32,
    search_gap: f32,
    search_min_w: f32,
    search_max_w: f32,
    search_h: f32,
    search_act_w: f32,
    search_act_r: f32,
    clear_w: f32,
    clear_h: f32,
    pill_h: f32,
    pill_r_bl: f32,
    pill_pad_l: f32,
    pill_pad_r: f32,
    pill_gap: f32,
    avatar_size: f32,
    divider_h: f32,
    cap_w: f32,
    cap_h: f32,
    cap_gap: f32,
    cap_icon: f32,
    show_private_text: bool,
}

impl HeaderMetrics {
    fn for_width(width: f32, private_mode: bool) -> Self {
        let mut m = Self {
            pad_left: 12.0,
            gap: 8.0,
            left_gap: 5.0,
            nav_gap: 4.0,
            btn_w: 32.0,
            btn_h: 34.0,
            icon_size: 19.0,
            brand_font: 16.0,
            brand_pad_x: 4.0,
            brand_mr: 5.0,
            show_brand_text: true,
            drag_left_min: 9.0,
            drag_left_max: 70.0,
            drag_right_min: 10.0,
            search_gap: 5.0,
            search_min_w: 110.0,
            search_max_w: 690.0,
            search_h: 36.0,
            search_act_w: 36.0,
            search_act_r: 9.0,
            clear_w: 27.0,
            clear_h: 31.0,
            pill_h: 34.0,
            pill_r_bl: 17.0,
            pill_pad_l: 4.0,
            pill_pad_r: 5.0,
            pill_gap: 4.0,
            avatar_size: 28.0,
            divider_h: 18.0,
            cap_w: 29.0,
            cap_h: 29.0,
            cap_gap: 1.0,
            cap_icon: 13.0,
            show_private_text: private_mode && width > design::RAIL_BREAKPOINT,
        };
        if width <= 940.0 {
            m.pad_left = 8.0;
            m.gap = 5.0;
            m.left_gap = 3.0;
            m.brand_mr = 2.0;
            m.brand_pad_x = 2.0;
            m.nav_gap = 1.0;
            m.btn_w = 30.0;
            m.search_gap = 4.0;
            m.search_act_w = 34.0;
            m.drag_left_max = 40.0;
        }
        if width <= 650.0 {
            m.pad_left = 5.0;
            m.gap = 3.0;
            m.left_gap = 1.0;
            m.nav_gap = 1.0;
            m.btn_w = 27.0;
            m.btn_h = 32.0;
            m.brand_font = 14.0;
            m.brand_mr = 0.0;
            m.brand_pad_x = 2.0;
            m.icon_size = 17.0;
            m.search_gap = 3.0;
            m.search_min_w = 98.0;
            m.search_h = 32.0;
            m.search_act_w = 29.0;
            m.search_act_r = 7.0;
            m.clear_w = 20.0;
            m.clear_h = 24.0;
            m.drag_left_min = 4.0;
            m.drag_right_min = 5.0;
            m.pill_h = 31.0;
            m.pill_r_bl = 16.0;
            m.pill_pad_l = 3.0;
            m.pill_pad_r = 4.0;
            m.pill_gap = 3.0;
            m.avatar_size = 25.0;
            m.divider_h = 15.0;
            m.cap_w = 26.0;
            m.cap_h = 26.0;
            m.cap_gap = 0.0;
            m.cap_icon = 12.0;
        }
        if width <= 480.0 {
            m.show_brand_text = false;
            m.brand_pad_x = 0.0;
            m.btn_w = 25.0;
            m.search_act_w = 27.0;
            m.search_min_w = 94.0;
            m.gap = 2.0;
            m.drag_left_min = 3.0;
            m.drag_right_min = 3.0;
            m.pill_pad_r = 3.0;
            m.pill_gap = 2.0;
            m.cap_w = 24.0;
            m.cap_h = 25.0;
        }
        m
    }
}

/// Pure, testable geometry for the unified `56 px` native header and attached top-right pill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnifiedHeaderLayout {
    pub header: Rect,
    pub left_zone: Rect,
    pub menu_btn: Rect,
    pub brand_rect: Rect,
    pub show_brand_text: bool,
    pub back_btn: Rect,
    pub forward_btn: Rect,
    pub refresh_btn: Rect,
    pub left_drag_gap: Rect,
    pub search_zone: Rect,
    pub search_field: Rect,
    pub search_clear_btn: Rect,
    pub search_submit_btn: Rect,
    pub search_paste_btn: Rect,
    pub right_drag_gap: Rect,
    pub private_badge: Option<Rect>,
    pub show_private_text: bool,
    pub pill_rect: Rect,
    pub pill_radius_bl: f32,
    pub avatar_btn: Rect,
    pub pill_divider: Rect,
    pub min_btn: Rect,
    pub max_btn: Rect,
    pub close_btn: Rect,
    pub below_pill_drag: Rect,
    metrics: HeaderMetrics,
}

impl UnifiedHeaderLayout {
    /// Returns dedicated draggable regions (brand area, left/right gaps, and empty strip below pill).
    #[cfg(test)]
    pub fn drag_rects(&self) -> [Rect; 4] {
        [
            self.brand_rect,
            self.left_drag_gap,
            self.right_drag_gap,
            self.below_pill_drag,
        ]
    }

    /// Returns all interactive header widget rects (must never intersect any drag region).
    #[cfg(test)]
    pub fn interactive_rects(&self) -> Vec<(&'static str, Rect)> {
        let mut out = vec![
            ("menu", self.menu_btn),
            ("back", self.back_btn),
            ("forward", self.forward_btn),
            ("refresh", self.refresh_btn),
            ("search_field", self.search_field),
            ("search_clear", self.search_clear_btn),
            ("search_submit", self.search_submit_btn),
            ("search_paste", self.search_paste_btn),
            ("avatar", self.avatar_btn),
            ("minimize", self.min_btn),
            ("maximize", self.max_btn),
            ("close", self.close_btn),
        ];
        if let Some(pb) = self.private_badge {
            out.push(("private_badge", pb));
        }
        out
    }

    pub fn to_chrome_hit_map(
        self,
        header_origin_y: f32,
        fullscreen: bool,
        account_popup_open: bool,
    ) -> crate::platform::win_shell::MainChromeHitMap {
        let norm = |r: Rect| -> Option<[f32; 4]> {
            if r.width() > 0.5 && r.height() > 0.5 {
                Some([
                    r.left(),
                    r.top() - header_origin_y,
                    r.right(),
                    r.bottom() - header_origin_y,
                ])
            } else {
                None
            }
        };
        crate::platform::win_shell::MainChromeHitMap {
            fullscreen,
            active: true,
            drag_rects: [
                norm(self.brand_rect),
                norm(self.left_drag_gap),
                norm(self.right_drag_gap),
                if account_popup_open {
                    None
                } else {
                    norm(self.below_pill_drag)
                },
            ],
            max_btn_rect: norm(self.max_btn),
            header_height: self.header.height(),
        }
    }
}

/// Computes the exact non-overlapping layout of the FP4.5D.10.1 unified header for any width.
pub fn compute_unified_header_layout(
    header: Rect,
    brand_text_w: f32,
    private_mode: bool,
) -> UnifiedHeaderLayout {
    let m = HeaderMetrics::for_width(header.width(), private_mode);
    let cy = header.center().y;

    // Attached top-right pill: margin-top 0, margin-right 0, rounded bottom-left only.
    let cap_total_w = m.cap_w * 3.0 + m.cap_gap * 2.0;
    let pill_w =
        m.pill_pad_l + m.avatar_size + m.pill_gap + 1.0 + m.pill_gap + cap_total_w + m.pill_pad_r;
    let pill_rect = Rect::from_min_max(
        pos2(header.right() - pill_w, header.top()),
        pos2(header.right(), header.top() + m.pill_h),
    );
    let pill_cy = pill_rect.center().y;

    let mut px = pill_rect.left() + m.pill_pad_l;
    let avatar_btn = Rect::from_center_size(
        pos2(px + m.avatar_size * 0.5, pill_cy),
        vec2(m.avatar_size, m.avatar_size),
    );
    px += m.avatar_size + m.pill_gap;
    let pill_divider = Rect::from_center_size(pos2(px + 0.5, pill_cy), vec2(1.0, m.divider_h));
    px += 1.0 + m.pill_gap;
    let min_btn = Rect::from_center_size(pos2(px + m.cap_w * 0.5, pill_cy), vec2(m.cap_w, m.cap_h));
    px += m.cap_w + m.cap_gap;
    let max_btn = Rect::from_center_size(pos2(px + m.cap_w * 0.5, pill_cy), vec2(m.cap_w, m.cap_h));
    px += m.cap_w + m.cap_gap;
    let close_btn =
        Rect::from_center_size(pos2(px + m.cap_w * 0.5, pill_cy), vec2(m.cap_w, m.cap_h));

    let below_pill_drag = Rect::from_min_max(
        pos2(pill_rect.left(), pill_rect.bottom()),
        pos2(pill_rect.right(), header.bottom()),
    );

    // Optional private badge sits cleanly to the left of the attached pill.
    let (private_badge, right_edge) = if private_mode {
        let badge_w = if m.show_private_text { 74.0 } else { 26.0 };
        let badge_h = 26.0;
        let br = Rect::from_min_size(
            pos2(pill_rect.left() - m.gap - badge_w, cy - badge_h * 0.5),
            vec2(badge_w, badge_h),
        );
        (Some(br), br.left())
    } else {
        (None, pill_rect.left())
    };

    // Left zone: sidebar toggle, draggable brand (real icon + optional text), nav buttons.
    let mut lx = header.left() + m.pad_left;
    let menu_btn = Rect::from_min_size(pos2(lx, cy - m.btn_h * 0.5), vec2(m.btn_w, m.btn_h));
    lx = menu_btn.right() + m.left_gap;

    let brand_inner_w = if m.show_brand_text {
        m.icon_size + 6.0 + brand_text_w.max(24.0)
    } else {
        m.icon_size
    };
    let brand_w = m.brand_pad_x * 2.0 + brand_inner_w;
    let brand_rect = Rect::from_min_size(pos2(lx, header.top() + 8.0), vec2(brand_w, 40.0));
    lx = brand_rect.right() + m.brand_mr + m.left_gap;

    let back_btn = Rect::from_min_size(pos2(lx, cy - m.btn_h * 0.5), vec2(m.btn_w, m.btn_h));
    lx = back_btn.right() + m.nav_gap;
    let forward_btn = Rect::from_min_size(pos2(lx, cy - m.btn_h * 0.5), vec2(m.btn_w, m.btn_h));
    lx = forward_btn.right() + m.nav_gap;
    let refresh_btn = Rect::from_min_size(pos2(lx, cy - m.btn_h * 0.5), vec2(m.btn_w, m.btn_h));
    let left_zone = Rect::from_min_max(
        pos2(menu_btn.left(), header.top()),
        pos2(refresh_btn.right(), header.bottom()),
    );

    // Search zone + balanced draggable gaps between left zone and right cluster.
    let mid_left = left_zone.right() + m.gap;
    let mid_right = (right_edge - m.gap).max(mid_left);
    let mid_avail = mid_right - mid_left;
    let fixed_gaps = m.drag_left_min + m.drag_right_min + m.gap * 2.0;
    let search_w = (mid_avail - fixed_gaps)
        .min(m.search_max_w)
        .max(m.search_min_w.min((mid_avail - m.gap * 2.0).max(60.0)));
    let slack = (mid_avail - search_w - m.gap * 2.0).max(0.0);
    let left_drag_w = (slack * 0.5).clamp(
        m.drag_left_min.min(slack),
        m.drag_left_max.max(m.drag_left_min),
    );
    let right_drag_w = (slack - left_drag_w).max(0.0);

    let left_drag_gap = Rect::from_min_max(
        pos2(mid_left, header.top()),
        pos2(mid_left + left_drag_w, header.bottom()),
    );
    let search_x = left_drag_gap.right() + m.gap;
    let search_zone = Rect::from_min_size(
        pos2(search_x, cy - m.search_h * 0.5),
        vec2(search_w.max(60.0), m.search_h),
    );
    let right_drag_gap = Rect::from_min_max(
        pos2(search_zone.right() + m.gap, header.top()),
        pos2(
            (search_zone.right() + m.gap + right_drag_w).max(search_zone.right() + m.gap),
            header.bottom(),
        ),
    );

    let field_w = (search_zone.width() - m.search_act_w * 2.0 - m.search_gap * 2.0).max(32.0);
    let search_field = Rect::from_min_size(search_zone.min, vec2(field_w, m.search_h));
    let clear_right_pad = if m.search_h <= 32.0 { 2.0 } else { 4.0 };
    let search_clear_btn = Rect::from_center_size(
        pos2(
            search_field.right() - clear_right_pad - m.clear_w * 0.5,
            search_field.center().y,
        ),
        vec2(m.clear_w, m.clear_h),
    );
    let search_submit_btn = Rect::from_min_size(
        pos2(search_field.right() + m.search_gap, search_zone.top()),
        vec2(m.search_act_w, m.search_h),
    );
    let search_paste_btn = Rect::from_min_size(
        pos2(search_submit_btn.right() + m.search_gap, search_zone.top()),
        vec2(m.search_act_w, m.search_h),
    );

    UnifiedHeaderLayout {
        header,
        left_zone,
        menu_btn,
        brand_rect,
        show_brand_text: m.show_brand_text,
        back_btn,
        forward_btn,
        refresh_btn,
        left_drag_gap,
        search_zone,
        search_field,
        search_clear_btn,
        search_submit_btn,
        search_paste_btn,
        right_drag_gap,
        private_badge,
        show_private_text: m.show_private_text,
        pill_rect,
        pill_radius_bl: m.pill_r_bl,
        avatar_btn,
        pill_divider,
        min_btn,
        max_btn,
        close_btn,
        below_pill_drag,
        metrics: m,
    }
}

fn extract_ico_png_frame(ico_bytes: &[u8], target_px: u16) -> Option<&[u8]> {
    if ico_bytes.len() < 6 {
        return None;
    }
    let img_type = u16::from_le_bytes([ico_bytes[2], ico_bytes[3]]);
    let count = u16::from_le_bytes([ico_bytes[4], ico_bytes[5]]) as usize;
    if img_type != 1 || count == 0 || ico_bytes.len() < 6 + count * 16 {
        return None;
    }
    let mut best: Option<(u32, &[u8])> = None;
    for idx in 0..count {
        let base = 6 + idx * 16;
        let w = match ico_bytes[base] {
            0 => 256u16,
            v => u16::from(v),
        };
        let size = u32::from_le_bytes([
            ico_bytes[base + 8],
            ico_bytes[base + 9],
            ico_bytes[base + 10],
            ico_bytes[base + 11],
        ]) as usize;
        let offset = u32::from_le_bytes([
            ico_bytes[base + 12],
            ico_bytes[base + 13],
            ico_bytes[base + 14],
            ico_bytes[base + 15],
        ]) as usize;
        if offset
            .checked_add(size)
            .is_none_or(|end| end > ico_bytes.len())
        {
            continue;
        }
        let slice = &ico_bytes[offset..offset + size];
        if !slice.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
            continue;
        }
        let score = if w >= target_px {
            u32::from(w - target_px)
        } else {
            1000 + u32::from(target_px - w)
        };
        if best.is_none_or(|(bs, _)| score < bs) {
            best = Some((score, slice));
        }
    }
    best.map(|(_, s)| s)
}

fn header_app_icon_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    static ICON_CACHE: OnceLock<Option<egui::ColorImage>> = OnceLock::new();
    let key = egui::Id::unique("yt-rs-header-app-icon-tex");
    if let Some(handle) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return Some(handle);
    }
    let img = ICON_CACHE
        .get_or_init(|| {
            let png = extract_ico_png_frame(YT_RS_ICO, 48)?;
            let decoded = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
            let rgba = decoded.to_rgba8();
            Some(egui::ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            ))
        })
        .clone()?;
    let handle = ctx.load_texture("yt-rs-header-app-icon", img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
    Some(handle)
}

pub fn last_header_chrome_map_id() -> egui::Id {
    egui::Id::unique("fp45d10_1-header-chrome-map")
}

pub struct NavBarProps<'a> {
    pub recent: &'a [SearchHistoryItem],
    pub queue: bool,
    pub expanded: bool,
    pub can_back: bool,
    pub can_forward: bool,
    pub active_tab: Option<BrowseTab>,
    pub active_library: Option<LibrarySection>,
    pub active_profile_id: i64,
    pub profiles: &'a [ProfileSummary],
    pub private_mode: bool,
    pub safe_mode: bool,
    pub hwdec_on: bool,
    pub signed_in: bool,
    pub signing_in: bool,
    pub account_name: Option<&'a str>,
    /// Google account profile picture (Part C): the signed-in account's
    /// genuine avatar, already resolved through the existing image/texture
    /// cache for this frame (`None` while loading, unavailable or signed out —
    /// the existing initials fallback renders then). The texture id is only
    /// used within the frame it was resolved in; private sessions keep the
    /// existing private icon.
    pub account_avatar: Option<egui::TextureId>,
    pub suggestions: &'a [String],
    pub focus_search: bool,
    pub always_on_top: bool,
    pub can_refresh: bool,
    pub loading: bool,
    pub maximized: bool,
    pub window_controls: bool,
    pub watch_mode: bool,
    pub shorts_active: bool,
    pub account_playlists_active: bool,
    pub account_liked_active: bool,
    /// Browsing identities: `true` when the *active browsing identity* is
    /// the connected Google account (and not a private session) — the
    /// permission gate for the sidebar's account-only destinations and
    /// account actions. Deliberately separate from `signed_in` (connected
    /// account availability): a connected account with local-profile
    /// browsing keeps the account popup available while its destinations
    /// stay inaccessible.
    pub account_browsing: bool,
}

#[derive(Clone, Copy)]
struct ShellPalette {
    header_bg: Color32,
    rail_bg: Color32,
    border: Color32,
    search_bg: Color32,
    search_focus_bg: Color32,
    search_border: Color32,
    search_focus_border: Color32,
    submit_bg: Color32,
    submit_hover_bg: Color32,
    submit_border: Color32,
    icon_hover: Color32,
    icon_fg: Color32,
    icon_disabled_fg: Color32,
    brand_fg: Color32,
    nav_hover: Color32,
    nav_active: Color32,
    nav_fg: Color32,
    nav_active_fg: Color32,
    rail_label: Color32,
    private_bg: Color32,
    private_border: Color32,
    private_fg: Color32,
    avatar_border: Color32,
    avatar_ring: Color32,
    text_fg: Color32,
    hint_fg: Color32,
    focus_ring: Color32,
    pill_bg: Color32,
    pill_border: Color32,
    pill_divider: Color32,
    cap_fg: Color32,
    cap_hover: Color32,
}

impl ShellPalette {
    fn from_visuals(v: &egui::Visuals) -> Self {
        if !v.dark_mode {
            return Self {
                header_bg: v.window_fill,
                rail_bg: v.faint_bg_color,
                border: v.window_stroke.color,
                search_bg: v.faint_bg_color,
                search_focus_bg: v.window_fill,
                search_border: v.window_stroke.color,
                search_focus_border: v.hyperlink_color,
                submit_bg: v.faint_bg_color,
                submit_hover_bg: v.widgets.hovered.bg_fill,
                submit_border: v.window_stroke.color,
                icon_hover: Color32::from_black_alpha(16),
                icon_fg: v.text_color(),
                icon_disabled_fg: v.weak_text_color().gamma_multiply(0.55),
                brand_fg: v.text_color(),
                nav_hover: v.widgets.hovered.bg_fill,
                nav_active: v.selection.bg_fill,
                nav_fg: v.text_color(),
                nav_active_fg: v.text_color(),
                rail_label: v.weak_text_color(),
                private_bg: Color32::from_rgb(0xED, 0xE7, 0xF6),
                private_border: Color32::from_rgb(0xB3, 0x9D, 0xDB),
                private_fg: Color32::from_rgb(0x4A, 0x37, 0x75),
                avatar_border: v.window_stroke.color,
                avatar_ring: Color32::from_black_alpha(24),
                text_fg: v.text_color(),
                hint_fg: v.weak_text_color(),
                focus_ring: v.selection.stroke.color,
                pill_bg: Color32::from_rgba_unmultiplied(0xE6, 0xE9, 0xEF, 0xC8),
                pill_border: Color32::from_black_alpha(26),
                pill_divider: Color32::from_black_alpha(36),
                cap_fg: v.text_color(),
                cap_hover: Color32::from_black_alpha(18),
            };
        }
        let black = v.panel_fill == Color32::BLACK;
        if black {
            return Self {
                header_bg: Color32::from_rgb(0x0A, 0x0A, 0x0C),
                rail_bg: Color32::from_rgb(0x05, 0x05, 0x07),
                border: Color32::from_rgb(0x26, 0x26, 0x2B),
                search_bg: Color32::from_rgb(0x14, 0x14, 0x18),
                search_focus_bg: Color32::from_rgb(0x1A, 0x1A, 0x20),
                search_border: Color32::from_rgb(0x32, 0x32, 0x3B),
                search_focus_border: Color32::from_rgb(0x7F, 0x98, 0xB2),
                submit_bg: Color32::from_rgb(0x19, 0x19, 0x20),
                submit_hover_bg: Color32::from_rgb(0x27, 0x27, 0x31),
                submit_border: Color32::from_rgb(0x32, 0x32, 0x3B),
                icon_hover: Color32::from_white_alpha(20),
                icon_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC),
                icon_disabled_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC).gamma_multiply(0.35),
                brand_fg: Color32::from_rgb(0xF0, 0xF3, 0xF6),
                nav_hover: Color32::from_rgb(0x1D, 0x1D, 0x24),
                nav_active: Color32::from_rgb(0x25, 0x25, 0x2D),
                nav_fg: Color32::from_rgb(0xD0, 0xD6, 0xDE),
                nav_active_fg: Color32::WHITE,
                rail_label: Color32::from_rgb(0x9C, 0xA6, 0xB0),
                private_bg: Color32::from_rgb(0x2B, 0x24, 0x38),
                private_border: Color32::from_rgb(0x58, 0x4F, 0x6E),
                private_fg: Color32::from_rgb(0xD4, 0xCA, 0xEA),
                avatar_border: Color32::from_rgb(0x6B, 0x80, 0x90),
                avatar_ring: Color32::from_white_alpha(24),
                text_fg: Color32::from_rgb(0xF0, 0xF3, 0xF6),
                hint_fg: Color32::from_rgb(0x95, 0xA0, 0xAC),
                focus_ring: Color32::from_rgb(0xA2, 0xCB, 0xFD),
                pill_bg: Color32::from_rgba_unmultiplied(0x10, 0x13, 0x17, 0xB8),
                pill_border: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x16),
                pill_divider: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x22),
                cap_fg: Color32::from_rgb(0xE0, 0xE4, 0xE7),
                cap_hover: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x16),
            };
        }
        Self {
            header_bg: Color32::from_rgb(0x20, 0x23, 0x28),
            rail_bg: Color32::from_rgb(0x1C, 0x20, 0x25),
            border: Color32::from_rgb(0x36, 0x3D, 0x45),
            search_bg: Color32::from_rgb(0x27, 0x2C, 0x33),
            search_focus_bg: Color32::from_rgb(0x2A, 0x31, 0x39),
            search_border: Color32::from_rgb(0x41, 0x4A, 0x54),
            search_focus_border: Color32::from_rgb(0x7F, 0x98, 0xB2),
            submit_bg: Color32::from_rgb(0x2C, 0x33, 0x3C),
            submit_hover_bg: Color32::from_rgb(0x3A, 0x44, 0x4F),
            submit_border: Color32::from_rgb(0x40, 0x49, 0x53),
            icon_hover: Color32::from_white_alpha(20),
            icon_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC),
            icon_disabled_fg: Color32::from_rgb(0xC9, 0xD2, 0xDC).gamma_multiply(0.35),
            brand_fg: Color32::from_rgb(0xF0, 0xF3, 0xF6),
            nav_hover: Color32::from_rgb(0x2E, 0x36, 0x3E),
            nav_active: Color32::from_rgb(0x32, 0x3A, 0x44),
            nav_fg: Color32::from_rgb(0xD0, 0xD6, 0xDE),
            nav_active_fg: Color32::WHITE,
            rail_label: Color32::from_rgb(0x9C, 0xA6, 0xB0),
            private_bg: Color32::from_rgb(0x36, 0x30, 0x44),
            private_border: Color32::from_rgb(0x58, 0x4F, 0x6E),
            private_fg: Color32::from_rgb(0xD4, 0xCA, 0xEA),
            avatar_border: Color32::from_rgb(0x7B, 0x95, 0xA5),
            avatar_ring: Color32::from_white_alpha(22),
            text_fg: Color32::from_rgb(0xF0, 0xF3, 0xF6),
            hint_fg: Color32::from_rgb(0x9C, 0xA6, 0xB0),
            focus_ring: Color32::from_rgb(0xA2, 0xCB, 0xFD),
            pill_bg: Color32::from_rgba_unmultiplied(0x10, 0x13, 0x17, 0xA8),
            pill_border: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x16),
            pill_divider: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x22),
            cap_fg: Color32::from_rgb(0xE0, 0xE4, 0xE7),
            cap_hover: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x16),
        }
    }
}

struct ShellPopupColors {
    border: Color32,
    text: Color32,
    muted: Color32,
    subtext: Color32,
    icon: Color32,
    row_hover: Color32,
    row_active: Color32,
    row_selected: Color32,
    selected_fg: Color32,
    divider: Color32,
    check: Color32,
    switch_off_bg: Color32,
    switch_off_border: Color32,
    switch_off_knob: Color32,
    switch_on_bg: Color32,
    switch_on_border: Color32,
}

impl ShellPopupColors {
    fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                border: Color32::from_rgb(0x48, 0x51, 0x5C),
                text: Color32::from_rgb(0xE2, 0xE7, 0xEE),
                muted: Color32::from_rgb(0xA1, 0xAD, 0xBA),
                subtext: Color32::from_rgb(0x9A, 0xA8, 0xB5),
                icon: Color32::from_rgb(0xA9, 0xB7, 0xC3),
                row_hover: Color32::from_white_alpha(20),
                row_active: Color32::from_white_alpha(12),
                row_selected: Color32::from_rgb(0x34, 0x3D, 0x49),
                selected_fg: Color32::WHITE,
                divider: Color32::from_white_alpha(29),
                check: Color32::from_rgb(0xB2, 0xD9, 0xBF),
                switch_off_bg: Color32::from_rgb(0x3A, 0x42, 0x4B),
                switch_off_border: Color32::from_rgb(0x62, 0x6D, 0x79),
                switch_off_knob: Color32::from_rgb(0xD3, 0xD9, 0xDE),
                switch_on_bg: Color32::from_rgb(0x9C, 0x29, 0x4B),
                switch_on_border: Color32::from_rgb(0xBD, 0x53, 0x6E),
            }
        } else {
            let pp = design::PopupPalette::for_theme(false);
            Self {
                border: pp.border,
                text: pp.text,
                muted: pp.muted,
                subtext: pp.muted,
                icon: pp.icon,
                row_hover: pp.hover_bg,
                row_active: Color32::from_black_alpha(14),
                row_selected: pp.selected_bg,
                selected_fg: pp.selected_fg,
                divider: pp.divider,
                check: Color32::from_rgb(0x1E, 0x7E, 0x45),
                switch_off_bg: Color32::from_rgb(0xD4, 0xD9, 0xE2),
                switch_off_border: Color32::from_rgb(0x9A, 0xA3, 0xB2),
                switch_off_knob: Color32::WHITE,
                switch_on_bg: Color32::from_rgb(0x9C, 0x29, 0x4B),
                switch_on_border: Color32::from_rgb(0xBD, 0x53, 0x6E),
            }
        }
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn header_icon_btn_sized(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    label: &str,
    tooltip: &str,
    enabled: bool,
    pal: ShellPalette,
) -> bool {
    let id = ui.make_persistent_id(label);
    let resp = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("hdr-hover"),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let p = ui.painter();
        if hover_t > 0.0 {
            p.rect_filled(
                rect,
                CornerRadius::same(7),
                pal.icon_hover.gamma_multiply(hover_t),
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(7),
                Stroke::new(1.5, pal.focus_ring),
                StrokeKind::Inside,
            );
        }
        let fg = if enabled {
            pal.icon_fg
        } else {
            pal.icon_disabled_fg
        };
        let center = pos2(
            rect.center().x,
            rect.center().y + f32::from(enabled && resp.is_pointer_button_down_on()),
        );
        icon.paint_at(p, center, fg);
    }
    resp.on_hover_text(tooltip).clicked() && enabled
}

fn header_icon_btn(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    tooltip: &str,
    enabled: bool,
    pal: ShellPalette,
) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
    header_icon_btn_sized(ui, r, icon, label, tooltip, enabled, pal)
}

fn action_box_btn_at(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    label: &str,
    radius: u8,
    pal: ShellPalette,
) -> bool {
    let resp = ui.interact(rect, ui.make_persistent_id(label), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("box-hover"),
            resp.hovered() || resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        let fill = lerp_color(pal.submit_bg, pal.submit_hover_bg, hover_t);
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(radius), fill);
        p.rect_stroke(
            rect,
            CornerRadius::same(radius),
            Stroke::new(1.0, pal.submit_border),
            StrokeKind::Inside,
        );
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(radius),
                Stroke::new(1.5, pal.focus_ring),
                StrokeKind::Inside,
            );
        }
        let center = pos2(
            rect.center().x,
            rect.center().y + f32::from(resp.is_pointer_button_down_on()),
        );
        icon.paint_at(p, center, pal.icon_fg);
    }
    resp.on_hover_text(label).clicked()
}

#[derive(Clone, Copy)]
enum CaptionIcon {
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn paint_caption_icon(
    p: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    kind: CaptionIcon,
    color: Color32,
) {
    let stroke = Stroke::new(1.25, color);
    let half = size * 0.42;
    match kind {
        CaptionIcon::Minimize => {
            p.line_segment(
                [
                    pos2(center.x - half, center.y + 0.5),
                    pos2(center.x + half, center.y + 0.5),
                ],
                stroke,
            );
        }
        CaptionIcon::Maximize => {
            let r = Rect::from_center_size(center, vec2(half * 1.9, half * 1.9));
            p.rect_stroke(r, CornerRadius::ZERO, stroke, StrokeKind::Middle);
        }
        CaptionIcon::Restore => {
            let s = half * 1.55;
            let front =
                Rect::from_min_size(pos2(center.x - half, center.y - half * 0.55), vec2(s, s));
            p.rect_stroke(front, CornerRadius::ZERO, stroke, StrokeKind::Middle);
            let off = half * 0.45;
            let bx0 = front.left() + off;
            let by0 = front.top() - off;
            let bx1 = front.right() + off;
            let by1 = front.bottom() - off;
            p.line_segment([pos2(bx0, front.top()), pos2(bx0, by0)], stroke);
            p.line_segment([pos2(bx0, by0), pos2(bx1, by0)], stroke);
            p.line_segment([pos2(bx1, by0), pos2(bx1, by1)], stroke);
            p.line_segment([pos2(bx1, by1), pos2(front.right(), by1)], stroke);
        }
        CaptionIcon::Close => {
            let c = half * 0.92;
            p.line_segment(
                [
                    pos2(center.x - c, center.y - c),
                    pos2(center.x + c, center.y + c),
                ],
                stroke,
            );
            p.line_segment(
                [
                    pos2(center.x + c, center.y - c),
                    pos2(center.x - c, center.y + c),
                ],
                stroke,
            );
        }
    }
}

fn paint_attached_pill_border(p: &egui::Painter, rect: Rect, radius_bl: f32, color: Color32) {
    let r = radius_bl.clamp(0.0, rect.width().min(rect.height()));
    let mut pts = Vec::with_capacity(14);
    pts.push(pos2(rect.left() + 0.5, rect.top()));
    pts.push(pos2(rect.left() + 0.5, rect.bottom() - r));
    let cx = rect.left() + 0.5 + r;
    let cy = rect.bottom() - 0.5 - r;
    let segs = 10;
    for i in 1..segs {
        let a = std::f32::consts::PI - (std::f32::consts::FRAC_PI_2 * (i as f32 / segs as f32));
        pts.push(pos2(cx + a.cos() * r, cy + a.sin() * r));
    }
    pts.push(pos2(rect.left() + r, rect.bottom() - 0.5));
    pts.push(pos2(rect.right(), rect.bottom() - 0.5));
    p.add(egui::Shape::line(pts, Stroke::new(1.0, color)));
}

fn caption_circle_btn(
    ui: &mut Ui,
    rect: Rect,
    kind: CaptionIcon,
    icon_size: f32,
    label: &str,
    force_hover: bool,
    pal: ShellPalette,
) -> bool {
    let close_danger = matches!(kind, CaptionIcon::Close);
    let resp = ui.interact(
        rect,
        ui.make_persistent_id(("fp45d10_1-cap", label)),
        Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let active = force_hover || resp.hovered() || resp.has_focus();
        let hover_t = design::timed_bool(ui, resp.id.with("cap-hover"), active, CAPTION_HOVER_SECS);
        let p = ui.painter();
        let r_pill = (rect.width().min(rect.height()) * 0.5).round() as u8;
        if hover_t > 0.0 {
            let bg = if close_danger {
                Color32::from_rgb(0xBC, 0x34, 0x44).gamma_multiply(hover_t)
            } else {
                pal.cap_hover.gamma_multiply(hover_t)
            };
            p.rect_filled(rect, CornerRadius::same(r_pill), bg);
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(r_pill),
                Stroke::new(1.5, pal.focus_ring),
                StrokeKind::Inside,
            );
        }
        let fg = if close_danger && hover_t > 0.25 {
            Color32::WHITE
        } else {
            pal.cap_fg
        };
        paint_caption_icon(p, rect.center(), icon_size, kind, fg);
    }
    resp.on_hover_text(label).clicked()
}

fn handle_header_drag_region(ui: &mut Ui, rect: Rect, id_salt: &str, acts: &mut Vec<UiAction>) {
    if rect.width() <= 0.5 || rect.height() <= 0.5 {
        return;
    }
    let resp = ui.interact(rect, egui::Id::unique(id_salt), Sense::click_and_drag());
    if resp.double_clicked() {
        acts.push(UiAction::WindowToggleMaximize);
    } else if resp.drag_started_by(egui::PointerButton::Primary) {
        acts.push(UiAction::WindowStartDrag);
    }
}

fn account_popup_id() -> egui::Id {
    egui::Id::unique("fp45d4-account-popup-open")
}

fn suggestions_dismissed_id() -> egui::Id {
    egui::Id::unique("fp45d4-suggestions-dismissed")
}

fn active_profile_name<'a>(p: &'a NavBarProps<'_>) -> &'a str {
    p.profiles
        .iter()
        .find(|pr| pr.id == p.active_profile_id)
        .map(|pr| pr.name.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| p.account_name.filter(|s| !s.trim().is_empty()))
        .unwrap_or("")
}

fn watch_nav_drawer_id() -> egui::Id {
    egui::Id::unique("watch-overlay-nav-open")
}

fn paint_hamburger_morph(p: &egui::Painter, center: egui::Pos2, t: f32, color: Color32) {
    let half = 8.0_f32;
    let st = Stroke::new(1.7, color);
    let angle = t * std::f32::consts::FRAC_PI_4;
    let (sin_a, cos_a) = angle.sin_cos();
    let dy = 5.0 * (1.0 - t);
    // Top bar rotates +45 deg around center.
    let top_c = pos2(center.x, center.y - dy);
    p.line_segment(
        [
            pos2(top_c.x - half * cos_a, top_c.y - half * sin_a),
            pos2(top_c.x + half * cos_a, top_c.y + half * sin_a),
        ],
        st,
    );
    // Middle bar fades out and contracts horizontally as t -> 1.
    let mid_alpha = (1.0 - t * 1.35).clamp(0.0, 1.0);
    if mid_alpha > 0.02 {
        let mid_half = half * (1.0 - 0.7 * t);
        p.line_segment(
            [
                pos2(center.x - mid_half, center.y),
                pos2(center.x + mid_half, center.y),
            ],
            Stroke::new(1.7, color.gamma_multiply(mid_alpha)),
        );
    }
    // Bottom bar rotates -45 deg around center.
    let bot_c = pos2(center.x, center.y + dy);
    p.line_segment(
        [
            pos2(bot_c.x - half * cos_a, bot_c.y + half * sin_a),
            pos2(bot_c.x + half * cos_a, bot_c.y - half * sin_a),
        ],
        st,
    );
}

fn watch_menu_btn_sized(ui: &mut Ui, rect: Rect, open: bool, pal: ShellPalette) -> bool {
    let label = if open {
        "Close navigation"
    } else {
        "Open navigation"
    };
    let id = ui.make_persistent_id("Toggle navigation");
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, open, "Toggle navigation")
    });
    let morph_t = design::smoothstep(super::motion::phase(
        ui,
        watch_nav_drawer_id().with("slide"),
        open ^ resp.clicked(),
        WATCH_MENU_MORPH_SECS,
    ));
    if ui.is_rect_visible(rect) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("hdr-hover"),
            resp.hovered() || resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        let p = ui.painter();
        if hover_t > 0.0 {
            p.rect_filled(
                rect,
                CornerRadius::same(7),
                pal.icon_hover.gamma_multiply(hover_t),
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                rect,
                CornerRadius::same(7),
                Stroke::new(1.5, pal.focus_ring),
                StrokeKind::Inside,
            );
        }
        let center = pos2(
            rect.center().x,
            rect.center().y + f32::from(resp.is_pointer_button_down_on()),
        );
        paint_hamburger_morph(p, center, morph_t, pal.icon_fg);
    }
    resp.on_hover_text(label).clicked()
}

pub fn nav_bar(ui: &mut Ui, p: &NavBarProps<'_>, input: &mut String, acts: &mut Vec<UiAction>) {
    let pal = ShellPalette::from_visuals(ui.visuals());
    let avail_w = ui.available_width();
    let wide = avail_w > design::RAIL_BREAKPOINT;
    let drawer_id = watch_nav_drawer_id();
    let mut drawer_open = if p.watch_mode {
        ui.ctx()
            .data(|d| d.get_temp::<bool>(drawer_id))
            .unwrap_or(false)
    } else {
        ui.ctx().data_mut(|d| d.remove::<bool>(drawer_id));
        false
    };
    if drawer_open
        && ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        drawer_open = false;
        ui.ctx().data_mut(|d| d.insert_temp(drawer_id, false));
    }

    let header_resp = if p.window_controls {
        let account_open = ui
            .ctx()
            .data(|d| d.get_temp::<f64>(account_popup_id()))
            .is_some();
        egui::Panel::top("nav-bar")
            .exact_size(UNIFIED_HEADER_HEIGHT)
            .frame(egui::Frame::NONE.fill(pal.header_bg))
            .show(ui, |ui| {
                let full = ui.max_rect();
                let m0 = HeaderMetrics::for_width(full.width(), p.private_mode);
                let brand_text_w = if m0.show_brand_text {
                    ui.painter()
                        .layout_no_wrap(
                            "yt-rs".to_owned(),
                            FontId::proportional(m0.brand_font),
                            pal.brand_fg,
                        )
                        .size()
                        .x
                } else {
                    0.0
                };
                let layout = compute_unified_header_layout(full, brand_text_w, p.private_mode);

                // Dedicated draggable header regions (never overlap interactive controls).
                handle_header_drag_region(ui, layout.brand_rect, "fp45d10_1-drag-brand", acts);
                handle_header_drag_region(ui, layout.left_drag_gap, "fp45d10_1-drag-left", acts);
                handle_header_drag_region(ui, layout.right_drag_gap, "fp45d10_1-drag-right", acts);
                if !account_open {
                    handle_header_drag_region(
                        ui,
                        layout.below_pill_drag,
                        "fp45d10_1-drag-below-pill",
                        acts,
                    );
                }

                // Store logical hit-map so runner forwards it to Win32 WM_NCHITTEST.
                let hit_map = layout.to_chrome_hit_map(full.top(), false, account_open);
                ui.ctx()
                    .data_mut(|d| d.insert_temp(last_header_chrome_map_id(), hit_map));

                if p.watch_mode {
                    if watch_menu_btn_sized(ui, layout.menu_btn, drawer_open, pal) {
                        drawer_open = !drawer_open;
                        ui.ctx().data_mut(|d| d.insert_temp(drawer_id, drawer_open));
                    }
                } else {
                    let toggle_tip = if !wide {
                        "Navigation is compact at this width"
                    } else if p.expanded {
                        "Collapse navigation"
                    } else {
                        "Expand navigation"
                    };
                    if header_icon_btn_sized(
                        ui,
                        layout.menu_btn,
                        Icon::Menu,
                        "Toggle navigation",
                        toggle_tip,
                        true,
                        pal,
                    ) && wide
                    {
                        acts.push(UiAction::ToggleSidebar);
                    }
                }
                let icon_rect = Rect::from_center_size(
                    pos2(
                        layout.brand_rect.left()
                            + layout.metrics.brand_pad_x
                            + layout.metrics.icon_size * 0.5,
                        layout.brand_rect.center().y,
                    ),
                    vec2(layout.metrics.icon_size, layout.metrics.icon_size),
                );
                if let Some(tex) = header_app_icon_texture(ui.ctx()) {
                    ui.painter().image(
                        tex.id(),
                        icon_rect,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                if layout.show_brand_text {
                    ui.painter().text(
                        pos2(icon_rect.right() + 6.0, layout.brand_rect.center().y),
                        Align2::LEFT_CENTER,
                        "yt-rs",
                        FontId::proportional(layout.metrics.brand_font),
                        pal.brand_fg,
                    );
                }
                if header_icon_btn_sized(
                    ui,
                    layout.back_btn,
                    Icon::Back,
                    "Back",
                    "Back (Alt+Left)",
                    p.can_back,
                    pal,
                ) {
                    acts.push(UiAction::Back);
                }
                if header_icon_btn_sized(
                    ui,
                    layout.forward_btn,
                    Icon::Next,
                    "Forward",
                    "Forward (Alt+Right)",
                    p.can_forward,
                    pal,
                ) {
                    acts.push(UiAction::Forward);
                }
                if header_icon_btn_sized(
                    ui,
                    layout.refresh_btn,
                    Icon::Refresh,
                    tr!(phase6_refresh),
                    tr!(phase6_refresh),
                    p.can_refresh && !p.loading,
                    pal,
                ) {
                    acts.push(UiAction::RefreshBrowse);
                }

                // Center cluster: rounded search field + clear + submit + paste.
                search_box_in_rects(
                    ui,
                    p,
                    input,
                    layout.search_field,
                    layout.search_clear_btn,
                    layout.search_submit_btn,
                    layout.search_paste_btn,
                    layout.metrics.search_act_r as u8,
                    pal,
                    acts,
                );

                // Optional Private badge left of the attached pill.
                if let Some(cr) = layout.private_badge {
                    let cp = ui.painter();
                    cp.rect_filled(cr, CornerRadius::same(6), pal.private_bg);
                    cp.rect_stroke(
                        cr,
                        CornerRadius::same(6),
                        Stroke::new(1.0, pal.private_border),
                        StrokeKind::Inside,
                    );
                    if layout.show_private_text {
                        Icon::Private.paint_at(
                            cp,
                            pos2(cr.left() + 13.0, cr.center().y),
                            pal.private_fg,
                        );
                        cp.text(
                            pos2(cr.left() + 26.0, cr.center().y),
                            Align2::LEFT_CENTER,
                            "Private",
                            FontId::proportional(11.5),
                            pal.private_fg,
                        );
                    } else {
                        Icon::Private.paint_at(cp, cr.center(), pal.private_fg);
                    }
                }

                // Attached top-right account + window-control pill (top: 0, right: 0).
                let pill_cr = CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: layout.pill_radius_bl.round() as u8,
                    se: 0,
                };
                ui.painter()
                    .rect_filled(layout.pill_rect, pill_cr, pal.pill_bg);
                paint_attached_pill_border(
                    ui.painter(),
                    layout.pill_rect,
                    layout.pill_radius_bl,
                    pal.pill_border,
                );

                let avatar_rect = paint_account_avatar_button_at(ui, layout.avatar_btn, p, pal);
                ui.painter().line_segment(
                    [
                        pos2(layout.pill_divider.center().x, layout.pill_divider.top()),
                        pos2(layout.pill_divider.center().x, layout.pill_divider.bottom()),
                    ],
                    Stroke::new(1.0, pal.pill_divider),
                );
                if caption_circle_btn(
                    ui,
                    layout.min_btn,
                    CaptionIcon::Minimize,
                    layout.metrics.cap_icon,
                    "Minimize",
                    false,
                    pal,
                ) {
                    acts.push(UiAction::WindowMinimize);
                }
                let (max_icon, max_label) = if p.maximized {
                    (CaptionIcon::Restore, "Restore down")
                } else {
                    (CaptionIcon::Maximize, "Maximize")
                };
                if caption_circle_btn(
                    ui,
                    layout.max_btn,
                    max_icon,
                    layout.metrics.cap_icon,
                    max_label,
                    crate::platform::win_shell::max_btn_nc_hovered(),
                    pal,
                ) {
                    acts.push(UiAction::WindowToggleMaximize);
                }
                if caption_circle_btn(
                    ui,
                    layout.close_btn,
                    CaptionIcon::Close,
                    layout.metrics.cap_icon,
                    "Close",
                    false,
                    pal,
                ) {
                    acts.push(UiAction::WindowClose);
                }

                account_popup(ui.ctx(), avatar_rect, p, acts);
            })
    } else {
        ui.ctx().data_mut(|d| {
            d.remove::<crate::platform::win_shell::MainChromeHitMap>(last_header_chrome_map_id())
        });
        let compact_header = avail_w <= design::HEADER_COMPACT_BREAKPOINT;
        let header_h = if compact_header {
            design::HEADER_COMPACT_HEIGHT
        } else {
            design::HEADER_HEIGHT
        };

        egui::Panel::top("nav-bar")
            .exact_size(header_h)
            .frame(egui::Frame::NONE.fill(pal.header_bg))
            .show(ui, |ui| {
                let full = ui.max_rect();
                let pad_x = if compact_header {
                    9.0
                } else if !wide {
                    10.0
                } else {
                    16.0
                };
                let show_private_text = p.private_mode && wide;
                let private_chip_w = if p.private_mode {
                    if show_private_text { 76.0 } else { 28.0 }
                } else {
                    0.0
                };
                let right_w = design::ACCOUNT_AVATAR_SIZE
                    + if private_chip_w > 0.0 {
                        private_chip_w + 8.0
                    } else {
                        0.0
                    };
                let brand_w = if full.width() >= 360.0 {
                    let sz = if wide { 19.0 } else { 16.0 };
                    let g = ui.painter().layout_no_wrap(
                        "yt-rs".to_owned(),
                        FontId::proportional(sz),
                        pal.brand_fg,
                    );
                    g.size().x + if wide { 10.0 } else { 4.0 }
                } else {
                    0.0
                };
                let left_gap = if !wide { 3.0 } else { 8.0 };
                let left_w = 34.0 * 4.0
                    + left_gap * 3.0
                    + if brand_w > 0.0 {
                        brand_w + left_gap
                    } else {
                        0.0
                    };

                let (left_rect, right_rect, search_rect) = if compact_header {
                    let row1_y = full.top() + (47.0 - 36.0) * 0.5;
                    let lr = Rect::from_min_size(
                        pos2(full.left() + pad_x, row1_y),
                        vec2(
                            left_w.min((full.width() - right_w - pad_x * 2.0 - 8.0).max(0.0)),
                            36.0,
                        ),
                    );
                    let rr = Rect::from_min_size(
                        pos2(full.right() - pad_x - right_w, row1_y),
                        vec2(right_w, 36.0),
                    );
                    let sr = Rect::from_min_size(
                        pos2(full.left() + pad_x, full.top() + 52.0),
                        vec2(
                            (full.width() - pad_x * 2.0).max(160.0),
                            design::SEARCH_INPUT_HEIGHT,
                        ),
                    );
                    (lr, rr, sr)
                } else {
                    let row_y = full.center().y - design::SEARCH_INPUT_HEIGHT * 0.5;
                    let inner_left = full.left() + pad_x;
                    let inner_right = full.right() - pad_x;
                    let gap = if wide { 18.0 } else { 9.0 };
                    let side_max = left_w.max(right_w);
                    let centered_w =
                        (inner_right - inner_left - (side_max + gap) * 2.0).clamp(0.0, 680.0);
                    let free_w = (inner_right - inner_left - left_w - right_w - gap * 2.0)
                        .clamp(120.0, 680.0);
                    let (search_x, search_w) = if centered_w >= 260.0 || centered_w >= free_w {
                        let w = centered_w.max(free_w.min(260.0));
                        (full.center().x - w * 0.5, w)
                    } else {
                        let avail_mid = (inner_right - right_w - gap) - (inner_left + left_w + gap);
                        let w = avail_mid.clamp(120.0, 680.0);
                        let x = inner_left + left_w + gap + ((avail_mid - w) * 0.5).max(0.0);
                        (x, w)
                    };
                    let lr = Rect::from_min_size(pos2(inner_left, row_y), vec2(left_w, 38.0));
                    let rr = Rect::from_min_size(
                        pos2(inner_right - right_w, row_y),
                        vec2(right_w, 38.0),
                    );
                    let sr = Rect::from_min_size(
                        pos2(search_x, row_y),
                        vec2(search_w, design::SEARCH_INPUT_HEIGHT),
                    );
                    (lr, rr, sr)
                };

                // Left cluster: toggle menu, brand, back, forward, refresh.
                let mut left_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                left_ui.spacing_mut().item_spacing.x = left_gap;
                if p.watch_mode {
                    let (mr, _) = left_ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                    if watch_menu_btn_sized(&mut left_ui, mr, drawer_open, pal) {
                        drawer_open = !drawer_open;
                        ui.ctx().data_mut(|d| d.insert_temp(drawer_id, drawer_open));
                    }
                } else {
                    let toggle_tip = if !wide {
                        "Navigation is compact at this width"
                    } else if p.expanded {
                        "Collapse navigation"
                    } else {
                        "Expand navigation"
                    };
                    if header_icon_btn(
                        &mut left_ui,
                        Icon::Menu,
                        "Toggle navigation",
                        toggle_tip,
                        true,
                        pal,
                    ) && wide
                    {
                        acts.push(UiAction::ToggleSidebar);
                    }
                }
                if brand_w > 0.0 {
                    let sz = if wide { 19.0 } else { 16.0 };
                    left_ui.label(
                        egui::RichText::new("yt-rs")
                            .strong()
                            .size(sz)
                            .color(pal.brand_fg),
                    );
                    left_ui.add_space(if wide { 6.0 } else { 2.0 });
                }
                if header_icon_btn(
                    &mut left_ui,
                    Icon::Back,
                    "Back",
                    "Back (Alt+Left)",
                    p.can_back,
                    pal,
                ) {
                    acts.push(UiAction::Back);
                }
                if header_icon_btn(
                    &mut left_ui,
                    Icon::Next,
                    "Forward",
                    "Forward (Alt+Right)",
                    p.can_forward,
                    pal,
                ) {
                    acts.push(UiAction::Forward);
                }
                if header_icon_btn(
                    &mut left_ui,
                    Icon::Refresh,
                    tr!(phase6_refresh),
                    tr!(phase6_refresh),
                    p.can_refresh && !p.loading,
                    pal,
                ) {
                    acts.push(UiAction::RefreshBrowse);
                }

                // Center cluster: pill search field + submit + paste.
                let mut search_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(search_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                search_box(&mut search_ui, p, input, search_rect.width(), pal, acts);

                // Right cluster: optional Private badge + 36px circular account avatar.
                let mut right_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(right_rect)
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                );
                right_ui.spacing_mut().item_spacing.x = 8.0;
                let avatar_rect = paint_account_avatar_button(&mut right_ui, p, pal);
                if p.private_mode {
                    let chip_size = vec2(private_chip_w, 26.0);
                    let (cr, _) = right_ui.allocate_exact_size(chip_size, Sense::hover());
                    let cp = right_ui.painter();
                    cp.rect_filled(cr, CornerRadius::same(6), pal.private_bg);
                    cp.rect_stroke(
                        cr,
                        CornerRadius::same(6),
                        Stroke::new(1.0, pal.private_border),
                        StrokeKind::Inside,
                    );
                    if show_private_text {
                        Icon::Private.paint_at(
                            cp,
                            pos2(cr.left() + 13.0, cr.center().y),
                            pal.private_fg,
                        );
                        cp.text(
                            pos2(cr.left() + 26.0, cr.center().y),
                            Align2::LEFT_CENTER,
                            "Private",
                            FontId::proportional(11.5),
                            pal.private_fg,
                        );
                    } else {
                        Icon::Private.paint_at(cp, cr.center(), pal.private_fg);
                    }
                }
                account_popup(ui.ctx(), avatar_rect, p, acts);
            })
    };
    let hr = header_resp.response.rect;
    ui.painter().line_segment(
        [
            pos2(hr.left(), hr.bottom() - 0.5),
            pos2(hr.right(), hr.bottom() - 0.5),
        ],
        Stroke::new(1.0, pal.border),
    );

    if p.watch_mode {
        draw_watch_overlay_drawer(ui, p, hr.bottom(), drawer_id, drawer_open, pal, acts);
        return;
    }

    // Sidebar with smooth 220ms width animation (56px collapsed -> 224px expanded).
    let t = design::smoothstep(super::motion::phase(
        ui,
        egui::Id::unique("rail-open"),
        wide && p.expanded,
        design::SIDEBAR_ANIM_SECS,
    ));
    let rail_w = design::SIDEBAR_COLLAPSED_W
        + (design::SIDEBAR_EXPANDED_W - design::SIDEBAR_COLLAPSED_W) * t;
    let pad_x = 6.0 + 2.0 * t;
    let item_w = (rail_w - pad_x * 2.0 - 1.0).max(38.0);
    let sidebar_pal = super::sidebar::SidebarPalette {
        bg: pal.rail_bg,
        border: pal.border,
        nav_hover: pal.nav_hover,
        nav_active: pal.nav_active,
        nav_fg: pal.nav_fg,
        nav_active_fg: pal.nav_active_fg,
        label_fg: pal.rail_label,
        focus_ring: pal.focus_ring,
    };
    let nav_resp = egui::Panel::left("navigation")
        .resizable(false)
        .exact_size(rail_w)
        .frame(egui::Frame::NONE.fill(sidebar_pal.bg).inner_margin(Margin {
            left: pad_x.round() as i8,
            right: pad_x.round() as i8,
            top: 10,
            bottom: 8,
        }))
        .show(ui, |ui| {
            let total_h = ui.available_height().max(0.0);
            let _ = super::sidebar::draw_sidebar_contents(
                ui,
                p,
                super::sidebar::SidebarLayout {
                    scroll_salt: "rail-scroll",
                    item_w,
                    total_h,
                    expand_t: t,
                    wide_browse: wide,
                    pal: sidebar_pal,
                },
                acts,
            );
        });
    let nr = nav_resp.response.rect;
    ui.painter().line_segment(
        [
            pos2(nr.right() - 0.5, nr.top()),
            pos2(nr.right() - 0.5, nr.bottom()),
        ],
        Stroke::new(1.0, pal.border),
    );
}

fn draw_watch_overlay_drawer(
    ui: &Ui,
    p: &NavBarProps<'_>,
    top: f32,
    drawer_id: egui::Id,
    drawer_open: bool,
    pal: ShellPalette,
    acts: &mut Vec<UiAction>,
) {
    let drawer_t = design::smoothstep(super::motion::phase(
        ui,
        drawer_id.with("slide"),
        drawer_open,
        design::SIDEBAR_ANIM_SECS,
    ));
    if drawer_t <= 0.0 && !drawer_open {
        return;
    }
    let ctx = ui.ctx();
    let screen = ctx.content_rect();
    let drawer_h = (screen.bottom() - top).max(0.0);
    let drawer_w = WATCH_DRAWER_W.min((screen.width() * 0.85).max(160.0));
    let drawer_x = screen.left() - drawer_w * (1.0 - drawer_t);

    let drawer_right = (drawer_x + drawer_w).clamp(screen.left(), screen.right());
    let outside_w = (screen.right() - drawer_right).max(0.0);
    let mut outside_clicked = false;
    if drawer_open && outside_w > 0.0 {
        egui::Area::new(egui::Id::unique("watch-drawer-outside-catcher"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(drawer_right, top))
            .show(ctx, |ui| {
                let (_, resp) = ui.allocate_exact_size(vec2(outside_w, drawer_h), Sense::click());
                if resp.clicked() {
                    outside_clicked = true;
                }
            });
    }

    let sidebar_pal = super::sidebar::SidebarPalette {
        bg: design::menu_bg(ctx.global_style().visuals.dark_mode),
        border: pal.border,
        nav_hover: pal.nav_hover,
        nav_active: pal.nav_active,
        nav_fg: pal.nav_fg,
        nav_active_fg: pal.nav_active_fg,
        label_fg: pal.rail_label,
        focus_ring: pal.focus_ring,
    };
    let mut picked_nav = false;
    egui::Area::new(egui::Id::unique("watch-overlay-nav-drawer"))
        .order(egui::Order::Tooltip)
        .interactable(drawer_open)
        .enabled(drawer_open)
        .constrain(false)
        .fade_in(false)
        .fixed_pos(pos2(drawer_x, top))
        .show(ctx, |ui| {
            ui.set_width(drawer_w);
            egui::Frame::NONE
                .fill(sidebar_pal.bg)
                .stroke(Stroke::new(1.0, pal.border))
                .inner_margin(Margin {
                    left: 8,
                    right: 8,
                    top: 10,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    // Subtract inner_margin (8+8 x, 10+8 y) and 1px Frame stroke per side
                    // so the painted drawer matches WATCH_DRAWER_W x drawer_h exactly.
                    let item_w = (drawer_w - 18.0).max(120.0);
                    let total_h = (drawer_h - 20.0).max(0.0);
                    ui.set_width(item_w);
                    ui.set_min_height(total_h);
                    if super::sidebar::draw_sidebar_contents(
                        ui,
                        p,
                        super::sidebar::SidebarLayout {
                            scroll_salt: "watch-drawer-scroll",
                            item_w,
                            total_h,
                            expand_t: 1.0,
                            wide_browse: false,
                            pal: sidebar_pal,
                        },
                        acts,
                    ) {
                        picked_nav = true;
                    }
                });
        });

    if outside_clicked || picked_nav {
        ctx.data_mut(|d| d.insert_temp(drawer_id, false));
    }
}

fn paint_account_avatar_button_at(
    ui: &mut Ui,
    r: Rect,
    p: &NavBarProps<'_>,
    pal: ShellPalette,
) -> Rect {
    let size = r.width().min(r.height());
    let resp = ui.interact(
        r,
        ui.make_persistent_id("fp45d4-account-avatar-btn"),
        Sense::click(),
    );
    let tip = if p.private_mode {
        "Private session · account and profile"
    } else {
        "Account and profile"
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Account and profile"));
    let open = ui
        .ctx()
        .data(|d| d.get_temp::<f64>(account_popup_id()))
        .is_some();
    if ui.is_rect_visible(r) {
        let ring_t = design::timed_bool(
            ui,
            resp.id.with("avatar-ring"),
            open || resp.hovered() || resp.has_focus(),
            design::SHELL_HOVER_SECS,
        );
        let painter = ui.painter();
        let radius = size * 0.5;
        if ring_t > 0.0 {
            painter.circle_stroke(
                r.center(),
                radius + 1.5,
                Stroke::new(2.5, pal.avatar_ring.gamma_multiply(ring_t)),
            );
        }
        if p.private_mode {
            painter.circle_filled(r.center(), radius, pal.private_bg);
            Icon::Private.paint_at(painter, r.center(), pal.private_fg);
        } else {
            // Part C: the signed-in account's genuine Google avatar (already
            // resolved through the existing image/texture cache) paints in the
            // unchanged circular size/design; every other case keeps the
            // existing fallbacks (local profile initials / generic user icon).
            if p.signed_in
                && p.account_browsing
                && let Some(tex_id) = p.account_avatar
            {
                let mesh_uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                egui::Image::new((tex_id, r.size()))
                    .uv(mesh_uv)
                    .corner_radius(CornerRadius::same(radius.ceil() as u8))
                    .paint_at(ui, r);
            } else {
                let name = active_profile_name(p);
                if name.is_empty() {
                    painter.circle_filled(r.center(), radius, Color32::from_rgb(0x48, 0x67, 0x77));
                    Icon::User.paint_at(painter, r.center(), Color32::from_rgb(0xE3, 0xF3, 0xF8));
                } else {
                    design::paint_initials_avatar(ui, r, name);
                }
            }
        }
        painter.circle_stroke(
            r.center(),
            radius,
            Stroke::new(
                1.0,
                if resp.has_focus() {
                    pal.focus_ring
                } else if p.private_mode {
                    pal.private_border
                } else {
                    pal.avatar_border
                },
            ),
        );
    }
    if resp.on_hover_text(tip).clicked() {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        ctx.data_mut(|d| {
            if open {
                d.remove::<f64>(account_popup_id());
            } else {
                d.insert_temp(account_popup_id(), now);
                d.insert_temp(suggestions_dismissed_id(), true);
            }
        });
    }
    r
}

fn paint_account_avatar_button(ui: &mut Ui, p: &NavBarProps<'_>, pal: ShellPalette) -> Rect {
    let size = design::ACCOUNT_AVATAR_SIZE;
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_account_avatar_button_at(ui, r, p, pal)
}

fn account_popup(ctx: &egui::Context, anchor: Rect, p: &NavBarProps<'_>, acts: &mut Vec<UiAction>) {
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        ctx.data_mut(|d| d.remove::<f64>(account_popup_id()));
    }
    let open = ctx.data(|d| d.get_temp::<f64>(account_popup_id()).is_some());
    let id = egui::Id::unique("fp45d4-account-popup-area");
    super::motion::Popover::identity(
        ctx,
        id,
        id.with((
            p.active_profile_id,
            p.signed_in,
            p.private_mode,
            p.account_browsing,
        )),
    );
    let motion = super::motion::Popover::begin(ctx, id, anchor.center(), open);
    if !open {
        return;
    }
    let screen = ctx.content_rect();
    let popup_w = 288.0_f32.min((screen.width() - 20.0).max(190.0));
    let raw_x = anchor.right() - popup_w;
    let raw_y = anchor.bottom() + 9.0;
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - popup_w - 8.0).max(min_x);
    let pos_x = raw_x.clamp(min_x, max_x);
    let pos_y = raw_y.max(screen.top() + 8.0);
    let max_h = (screen.bottom() - pos_y - 12.0).max(140.0);

    let dark = ctx.global_style().visuals.dark_mode;
    let pp = ShellPopupColors::for_theme(dark);
    let mut close_now = false;
    let mut popup_rect = Rect::NOTHING;
    egui::Area::new(id)
        .fade_in(false)
        .order(egui::Order::Tooltip)
        .fixed_pos(pos2(pos_x, pos_y))
        .show(ctx, |ui| {
            ui.set_width(popup_w);
            let frame = egui::Frame::NONE
                .fill(design::shell_popup_bg(dark))
                .stroke(Stroke::new(1.0, pp.border))
                .corner_radius(CornerRadius::same(design::SHELL_POPUP_RADIUS as u8))
                .shadow(Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 0,
                    color: Color32::from_black_alpha(150),
                })
                .inner_margin(Margin::same(7))
                .show(ui, |ui| {
                    let inner_w = popup_w - 14.0;
                    ui.set_width(inner_w);
                    egui::ScrollArea::vertical()
                        .id_salt("fp45d4-account-popup-scroll")
                        .max_height(max_h)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            account_section_label(ui, "Google account", &pp);
                            if p.signed_in {
                                let acct_active = !p.private_mode && p.account_browsing;
                                let av_tex = if p.private_mode {
                                    None
                                } else {
                                    p.account_avatar
                                };
                                let av_name = if p.private_mode || av_tex.is_some() {
                                    None
                                } else {
                                    p.account_name
                                };
                                let label = p.account_name.unwrap_or("Google account");
                                if account_row_inner(
                                    ui,
                                    inner_w,
                                    Some(Icon::User),
                                    av_name,
                                    av_tex,
                                    label,
                                    true,
                                    acct_active,
                                    None,
                                    None,
                                    &pp,
                                ) {
                                    acts.push(UiAction::SelectAccountBrowsing);
                                    close_now = true;
                                }
                                if account_row(
                                    ui,
                                    inner_w,
                                    Some(Icon::User),
                                    None,
                                    "Sign out",
                                    true,
                                    false,
                                    None,
                                    None,
                                    &pp,
                                ) {
                                    acts.push(UiAction::SignOut);
                                    close_now = true;
                                }
                            } else {
                                let (sum_r, _) =
                                    ui.allocate_exact_size(vec2(inner_w, 34.0), Sense::hover());
                                let sp = ui.painter();
                                sp.text(
                                    pos2(sum_r.left() + 10.0, sum_r.top() + 8.0),
                                    Align2::LEFT_CENTER,
                                    "Signed out",
                                    FontId::proportional(13.0),
                                    pp.text,
                                );
                                sp.text(
                                    pos2(sum_r.left() + 10.0, sum_r.top() + 24.0),
                                    Align2::LEFT_CENTER,
                                    "Sign in to access Google account features",
                                    FontId::proportional(11.0),
                                    pp.subtext,
                                );
                                let label = if p.signing_in {
                                    "Signing in…"
                                } else {
                                    "Sign in"
                                };
                                if account_row(
                                    ui,
                                    inner_w,
                                    Some(Icon::User),
                                    None,
                                    label,
                                    !p.signing_in,
                                    false,
                                    None,
                                    None,
                                    &pp,
                                ) {
                                    acts.push(UiAction::SignIn);
                                    close_now = true;
                                }
                            }
                            popup_divider(ui, inner_w, &pp);
                            account_section_label(ui, "Local profile", &pp);
                            for profile in p.profiles {
                                let active = !p.private_mode
                                    && !p.account_browsing
                                    && profile.id == p.active_profile_id;
                                if account_row(
                                    ui,
                                    inner_w,
                                    None,
                                    Some(profile.name.as_str()),
                                    &profile.name,
                                    true,
                                    active,
                                    None,
                                    None,
                                    &pp,
                                ) {
                                    acts.push(UiAction::SwitchProfile(profile.id));
                                    close_now = true;
                                }
                            }
                            if account_row(
                                ui,
                                inner_w,
                                Some(Icon::Drive),
                                None,
                                "Manage profiles and data",
                                true,
                                false,
                                None,
                                None,
                                &pp,
                            ) {
                                acts.push(UiAction::OpenLibrary(LibrarySection::Storage));
                                close_now = true;
                            }
                            if account_row(
                                ui,
                                inner_w,
                                Some(Icon::Private),
                                None,
                                "Private session",
                                true,
                                p.private_mode,
                                Some(p.private_mode),
                                None,
                                &pp,
                            ) {
                                acts.push(UiAction::TogglePrivateSession);
                            }
                            popup_divider(ui, inner_w, &pp);
                            if account_row(
                                ui,
                                inner_w,
                                Some(Icon::Pin),
                                None,
                                "Always on top",
                                true,
                                p.always_on_top,
                                Some(p.always_on_top),
                                None,
                                &pp,
                            ) {
                                acts.push(UiAction::ToggleAlwaysOnTop);
                            }
                            if account_row(
                                ui,
                                inner_w,
                                Some(Icon::Chip),
                                None,
                                "Hardware decoding",
                                !p.safe_mode,
                                p.hwdec_on,
                                Some(p.hwdec_on),
                                Some("Disabled in safe mode"),
                                &pp,
                            ) {
                                acts.push(UiAction::ToggleHwdec);
                            }
                            if account_row(
                                ui,
                                inner_w,
                                Some(Icon::Settings),
                                None,
                                "Settings",
                                true,
                                false,
                                None,
                                None,
                                &pp,
                            ) {
                                acts.push(UiAction::OpenLibrary(LibrarySection::Desktop));
                                close_now = true;
                            }
                        });
                });
            popup_rect = motion.finish(
                ctx,
                frame.response.rect,
                egui::Id::unique((p.active_profile_id, p.signed_in, p.private_mode)),
            );
        });

    let outside = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .press_origin()
                .is_some_and(|pt| !popup_rect.contains(pt) && !anchor.contains(pt))
    });
    if close_now || outside {
        ctx.data_mut(|d| d.remove::<f64>(account_popup_id()));
    }
}

fn account_section_label(ui: &mut Ui, text: &str, pp: &ShellPopupColors) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    ui.painter().text(
        pos2(r.left() + 10.0, r.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(11.0),
        pp.muted,
    );
}

fn popup_divider(ui: &mut Ui, width: f32, pp: &ShellPopupColors) {
    ui.add_space(3.0);
    let (r, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(r.left() + 3.0, r.center().y),
            pos2(r.right() - 3.0, r.center().y),
        ],
        Stroke::new(1.0, pp.divider),
    );
    ui.add_space(3.0);
}

#[allow(clippy::too_many_arguments)]
fn account_row(
    ui: &mut Ui,
    width: f32,
    icon: Option<Icon>,
    avatar_name: Option<&str>,
    label: &str,
    enabled: bool,
    active: bool,
    switch_on: Option<bool>,
    disabled_tip: Option<&str>,
    pp: &ShellPopupColors,
) -> bool {
    account_row_inner(
        ui,
        width,
        icon,
        avatar_name,
        None,
        label,
        enabled,
        active,
        switch_on,
        disabled_tip,
        pp,
    )
}

#[allow(clippy::too_many_arguments)]
fn account_row_inner(
    ui: &mut Ui,
    width: f32,
    icon: Option<Icon>,
    avatar_name: Option<&str>,
    avatar_tex: Option<egui::TextureId>,
    label: &str,
    enabled: bool,
    active: bool,
    switch_on: Option<bool>,
    disabled_tip: Option<&str>,
    pp: &ShellPopupColors,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(
        vec2(width, 36.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, label));
    if ui.is_rect_visible(r) {
        let hover_t = design::timed_bool(
            ui,
            resp.id.with("acct-hover"),
            enabled && (resp.hovered() || resp.has_focus()),
            design::SHELL_HOVER_SECS,
        );
        let painter = ui.painter();
        if active && switch_on.is_none() {
            painter.rect_filled(r, CornerRadius::same(7), pp.row_active);
        }
        if hover_t > 0.0 {
            painter.rect_filled(
                r,
                CornerRadius::same(7),
                pp.row_hover.gamma_multiply(hover_t),
            );
        }
        let fg = if enabled {
            pp.text
        } else {
            pp.text.gamma_multiply(0.45)
        };
        let mut text_x = r.left() + 10.0;
        if let Some(tex_id) = avatar_tex {
            let av_rect =
                Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(25.0, 25.0));
            let mesh_uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            egui::Image::new((tex_id, av_rect.size()))
                .uv(mesh_uv)
                .corner_radius(CornerRadius::same(13))
                .paint_at(ui, av_rect);
            text_x = r.left() + 44.0;
        } else if let Some(av_name) = avatar_name {
            let av_rect =
                Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(25.0, 25.0));
            design::paint_initials_avatar(ui, av_rect, av_name);
            text_x = r.left() + 44.0;
        } else if let Some(ic) = icon {
            ic.paint_at(
                painter,
                pos2(r.left() + 19.0, r.center().y),
                if enabled {
                    pp.icon
                } else {
                    pp.icon.gamma_multiply(0.45)
                },
            );
            text_x = r.left() + 36.0;
        }
        let right_reserve = if switch_on.is_some() {
            46.0
        } else if active {
            28.0
        } else {
            10.0
        };
        let text_clip = Rect::from_min_max(
            pos2(text_x, r.top()),
            pos2(r.right() - right_reserve, r.bottom()),
        );
        painter.with_clip_rect(text_clip).text(
            text_clip.left_center(),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            fg,
        );
        if let Some(on) = switch_on {
            let st = design::timed_bool(ui, resp.id.with("acct-sw"), on, design::SHELL_HOVER_SECS);
            let sw = Rect::from_center_size(pos2(r.right() - 24.5, r.center().y), vec2(29.0, 17.0));
            painter.rect_filled(
                sw,
                CornerRadius::same(9),
                lerp_color(pp.switch_off_bg, pp.switch_on_bg, st),
            );
            painter.rect_stroke(
                sw,
                CornerRadius::same(9),
                Stroke::new(
                    1.0,
                    lerp_color(pp.switch_off_border, pp.switch_on_border, st),
                ),
                StrokeKind::Inside,
            );
            let knob_x = sw.left() + 8.0 + 13.0 * st;
            painter.circle_filled(
                pos2(knob_x, sw.center().y),
                5.5,
                lerp_color(pp.switch_off_knob, Color32::WHITE, st),
            );
        } else if active {
            Icon::Check.paint_at(painter, pos2(r.right() - 18.0, r.center().y), pp.check);
        }
    }
    let clicked = enabled && resp.clicked();
    if !enabled && let Some(tip) = disabled_tip {
        resp.on_hover_text(tip);
    }
    clicked
}

fn search_box(
    ui: &mut Ui,
    p: &NavBarProps<'_>,
    input: &mut String,
    width: f32,
    pal: ShellPalette,
    acts: &mut Vec<UiAction>,
) {
    let gap = 6.0;
    let submit_w = 39.0;
    let paste_w = 38.0;
    let field_w = (width - submit_w - paste_w - gap * 2.0).max(90.0);
    let field_h = design::SEARCH_INPUT_HEIGHT;
    ui.spacing_mut().item_spacing.x = gap;
    let (field_rect, _) = ui.allocate_exact_size(vec2(field_w, field_h), Sense::hover());
    let (submit_rect, _) = ui.allocate_exact_size(vec2(submit_w, field_h), Sense::hover());
    let (paste_rect, _) = ui.allocate_exact_size(vec2(paste_w, field_h), Sense::hover());
    let clear_size = 30.0;
    let clear_rect = Rect::from_center_size(
        pos2(
            field_rect.right() - clear_size * 0.5 - 4.0,
            field_rect.center().y,
        ),
        vec2(clear_size, clear_size),
    );
    search_box_in_rects(
        ui,
        p,
        input,
        field_rect,
        clear_rect,
        submit_rect,
        paste_rect,
        9,
        pal,
        acts,
    );
}

#[allow(clippy::too_many_arguments)]
fn search_box_in_rects(
    ui: &mut Ui,
    p: &NavBarProps<'_>,
    input: &mut String,
    field_rect: Rect,
    clear_rect: Rect,
    submit_rect: Rect,
    paste_rect: Rect,
    action_radius: u8,
    pal: ShellPalette,
    acts: &mut Vec<UiAction>,
) {
    let field_h = field_rect.height();
    let pill_r = CornerRadius::same((field_h * 0.5).round() as u8);

    let focus_id = egui::Id::unique("fp45d4-search-pill-focus");
    let prev_focused = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(focus_id))
        .unwrap_or(false);
    let focus_t = design::timed_bool(
        ui,
        focus_id.with("anim"),
        prev_focused,
        design::SHELL_HOVER_SECS,
    );
    let fp = ui.painter();
    fp.rect_filled(
        field_rect,
        pill_r,
        lerp_color(pal.search_bg, pal.search_focus_bg, focus_t),
    );
    fp.rect_stroke(
        field_rect,
        pill_r,
        Stroke::new(
            1.0,
            lerp_color(pal.search_border, pal.search_focus_border, focus_t),
        ),
        StrokeKind::Inside,
    );

    let pad_left = if field_h <= 32.0 { 9.0 } else { 15.0 };
    let edit_left = field_rect.left() + pad_left;
    let edit_right = clear_rect.left() - 2.0;
    let edit_rect = Rect::from_min_max(
        pos2(edit_left, field_rect.center().y - 10.0),
        pos2(
            edit_right.max(edit_left + 32.0),
            field_rect.center().y + 10.0,
        ),
    );
    let mut edit_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(edit_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    edit_ui.visuals_mut().override_text_color = Some(pal.text_fg);
    edit_ui.visuals_mut().widgets.inactive.fg_stroke = Stroke::new(1.0, pal.hint_fg);
    let edit = edit_ui.add(
        egui::TextEdit::singleline(input)
            .frame(egui::Frame::NONE)
            .margin(Margin::ZERO)
            .desired_width(edit_rect.width())
            .hint_text("Search or paste a link")
            .id_salt("main-search"),
    );
    // The placeholder disappears when the field contains text. Keep its accessible name.
    ui.ctx().accesskit_node_builder(edit.id, |node| {
        node.set_label("Search or paste a link");
    });
    if p.focus_search {
        edit.request_focus();
        ui.ctx().data_mut(|d| {
            d.insert_temp(suggestions_dismissed_id(), false);
            d.remove::<f64>(account_popup_id());
        });
    }

    // Clear button nested inside the right end of the pill.
    let clear_enabled = !input.is_empty();
    let clear_resp = ui.interact(
        clear_rect,
        edit.id.with("clear-btn"),
        if clear_enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    clear_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, clear_enabled, "Clear search")
    });
    let clear_hover = design::timed_bool(
        ui,
        clear_resp.id.with("hover"),
        clear_enabled && (clear_resp.hovered() || clear_resp.has_focus()),
        design::SHELL_HOVER_SECS,
    );
    if clear_hover > 0.0 {
        ui.painter().circle_filled(
            clear_rect.center(),
            clear_rect.width().min(clear_rect.height()) * 0.5 - 1.0,
            pal.icon_hover.gamma_multiply(clear_hover),
        );
    }
    Icon::Close.paint_at(
        ui.painter(),
        clear_rect.center(),
        if clear_enabled {
            pal.icon_fg
        } else {
            pal.icon_disabled_fg
        },
    );
    let clear_clicked = clear_resp.on_hover_text("Clear search").clicked() && clear_enabled;

    let submit_clicked =
        action_box_btn_at(ui, submit_rect, Icon::Search, "Search", action_radius, pal);
    let paste_clicked = action_box_btn_at(
        ui,
        paste_rect,
        Icon::Paste,
        "Paste and open link",
        action_radius,
        pal,
    );
    if paste_clicked {
        acts.push(UiAction::PasteAndOpenLink);
    }

    // Suggestion state & keyboard handling (no nested ui.input / ui.data_mut).
    let choice_id = edit.id.with("choice");

    let rect_id = edit.id.with("sug-rect");
    let mut pick = ui.ctx().data(|d| d.get_temp::<usize>(choice_id));
    let mut dismissed = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(suggestions_dismissed_id()))
        .unwrap_or(false);
    let prev_rect = ui.ctx().data(|d| d.get_temp::<Rect>(rect_id));
    let (key_down, key_up, key_enter, key_esc, ptr_in_prev) = ui.input(|i| {
        let down = i.key_pressed(Key::ArrowDown);
        let up = i.key_pressed(Key::ArrowUp);
        let enter = i.key_pressed(Key::Enter);
        let esc = i.key_pressed(Key::Escape);
        let inside = prev_rect.is_some_and(|r| {
            (i.pointer.primary_down() || i.pointer.primary_released())
                && i.pointer.interact_pos().is_some_and(|pt| r.contains(pt))
        });
        (down, up, enter, esc, inside)
    });

    if edit.changed() {
        pick = None;
        dismissed = false;
        acts.push(UiAction::EditSearch);
    }
    if edit.gained_focus() {
        dismissed = false;
        ui.ctx().data_mut(|d| d.remove::<f64>(account_popup_id()));
    }
    if clear_clicked {
        input.clear();
        pick = None;
        dismissed = false;
        edit.request_focus();
        acts.push(UiAction::EditSearch);
    }
    if key_esc && (edit.has_focus() || edit.lost_focus()) {
        dismissed = true;
        pick = None;
    }

    let recent = input.is_empty() && !p.private_mode;
    let choices: Vec<&str> = if recent {
        p.recent.iter().take(6).map(|s| s.query.as_str()).collect()
    } else if !edit.changed() {
        p.suggestions.iter().take(8).map(String::as_str).collect()
    } else {
        Vec::new()
    };
    pick = pick.filter(|&i| i < choices.len());

    let enter = edit.lost_focus() && key_enter;
    let mut submit = None;
    let show_popup =
        !dismissed && !choices.is_empty() && (edit.has_focus() || edit.lost_focus() || ptr_in_prev);

    let area_id = egui::Id::unique("fp45d4-suggestions-area");
    super::motion::Popover::identity(
        ui.ctx(),
        area_id,
        area_id.with((
            p.active_profile_id,
            p.signed_in,
            p.private_mode,
            p.account_browsing,
        )),
    );
    let motion =
        super::motion::Popover::begin(ui.ctx(), area_id, field_rect.center_bottom(), show_popup);
    if show_popup {
        if key_down {
            pick = Some(pick.map_or(0, |v| (v + 1) % choices.len()));
        }
        if key_up {
            pick = Some((pick.unwrap_or(0) + choices.len() - 1) % choices.len());
        }
        let screen = ui.ctx().content_rect();
        let max_pop_w = (screen.width() - 16.0).max(160.0);
        let min_pop_w = 220.0_f32.min(max_pop_w);
        let pop_w = field_rect.width().clamp(min_pop_w, max_pop_w);
        let min_x = screen.left() + 8.0;
        let max_x = (screen.right() - pop_w - 8.0).max(min_x);
        let pop_x = field_rect.left().clamp(min_x, max_x);
        let pop_y = field_rect.bottom() + 7.0;
        let max_h = 340.0_f32.min((screen.bottom() - pop_y - 12.0).max(120.0));
        let mut drawn_rect = Rect::NOTHING;

        let dark = ui.visuals().dark_mode;
        let pp = ShellPopupColors::for_theme(dark);
        egui::Area::new(area_id)
            .fade_in(false)
            .order(egui::Order::Tooltip)
            .fixed_pos(pos2(pop_x, pop_y))
            .show(ui.ctx(), |ui| {
                ui.set_width(pop_w);
                let frame = egui::Frame::NONE
                    .fill(design::shell_popup_bg(dark))
                    .stroke(Stroke::new(1.0, pp.border))
                    .corner_radius(CornerRadius::same(design::SHELL_POPUP_RADIUS as u8))
                    .shadow(Shadow {
                        offset: [0, 12],
                        blur: 32,
                        spread: 0,
                        color: Color32::from_black_alpha(150),
                    })
                    .inner_margin(Margin::same(7))
                    .show(ui, |ui| {
                        let inner_w = pop_w - 14.0;
                        ui.set_width(inner_w);
                        egui::ScrollArea::vertical()
                            .id_salt("fp45d4-suggestions-scroll")
                            .max_height(max_h)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                if recent {
                                    account_section_label(ui, "Recent searches", &pp);
                                }
                                let row_icon = if recent { Icon::Clock } else { Icon::Search };
                                for (i, &choice) in choices.iter().enumerate() {
                                    let (rr, rresp) =
                                        ui.allocate_exact_size(vec2(inner_w, 36.0), Sense::click());
                                    rresp.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::Role::Button,
                                            true,
                                            pick == Some(i),
                                            choice,
                                        )
                                    });
                                    let sel = pick == Some(i);
                                    let hover_t = design::timed_bool(
                                        ui,
                                        rresp.id.with("sug-hover"),
                                        rresp.hovered(),
                                        design::SHELL_HOVER_SECS,
                                    );
                                    let p_sug = ui.painter();
                                    if sel {
                                        p_sug.rect_filled(
                                            rr,
                                            CornerRadius::same(6),
                                            pp.row_selected,
                                        );
                                    } else if hover_t > 0.0 {
                                        p_sug.rect_filled(
                                            rr,
                                            CornerRadius::same(6),
                                            pp.row_selected.gamma_multiply(hover_t),
                                        );
                                    }
                                    row_icon.paint_at(
                                        p_sug,
                                        pos2(rr.left() + 18.0, rr.center().y),
                                        if sel { pp.selected_fg } else { pp.icon },
                                    );
                                    let t_clip = Rect::from_min_max(
                                        pos2(rr.left() + 36.0, rr.top()),
                                        pos2(rr.right() - 10.0, rr.bottom()),
                                    );
                                    p_sug.with_clip_rect(t_clip).text(
                                        t_clip.left_center(),
                                        Align2::LEFT_CENTER,
                                        choice,
                                        FontId::proportional(13.0),
                                        if sel { pp.selected_fg } else { pp.text },
                                    );
                                    if rresp.clicked() {
                                        submit = Some(choice.to_owned());
                                    }
                                }
                            });
                    });
                drawn_rect =
                    motion.finish(ui.ctx(), frame.response.rect, egui::Id::unique(&choices));
            });
        ui.ctx().data_mut(|d| d.insert_temp(rect_id, drawn_rect));
    } else {
        ui.ctx().data_mut(|d| {
            d.remove::<Rect>(rect_id);
        });
    }

    if submit_clicked || enter {
        submit = Some(
            pick.filter(|_| enter)
                .map_or(input.trim(), |i| choices[i])
                .to_owned(),
        );
    }
    if let Some(value) = submit.filter(|s| !s.trim().is_empty()) {
        input.clone_from(&value);
        acts.push(UiAction::SubmitSearch(value));
        edit.surrender_focus();
        pick = None;
        dismissed = true;
    }

    let focused = edit.has_focus();
    ui.ctx().data_mut(|d| {
        d.insert_temp(focus_id, focused);
        d.insert_temp(suggestions_dismissed_id(), dismissed);
        if let Some(i) = pick.filter(|_| show_popup) {
            d.insert_temp(choice_id, i);
        } else {
            d.remove::<usize>(choice_id);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, Pos2, RawInput};

    fn sample_profiles() -> Vec<ProfileSummary> {
        vec![
            ProfileSummary {
                id: 1,
                name: "Default".into(),
                created_at: 0,
            },
            ProfileSummary {
                id: 2,
                name: "Work".into(),
                created_at: 1,
            },
        ]
    }

    fn sample_props<'a>(
        profiles: &'a [ProfileSummary],
        recent: &'a [SearchHistoryItem],
        suggestions: &'a [String],
    ) -> NavBarProps<'a> {
        NavBarProps {
            recent,
            queue: false,
            expanded: true,
            can_back: true,
            can_forward: false,
            active_tab: Some(BrowseTab::Home),
            active_library: None,
            active_profile_id: 1,
            profiles,
            private_mode: false,
            safe_mode: false,
            hwdec_on: true,
            signed_in: false,
            signing_in: false,
            account_name: None,
            account_avatar: None,
            suggestions,
            focus_search: false,
            always_on_top: false,
            can_refresh: true,
            loading: false,
            maximized: false,
            window_controls: false,
            watch_mode: false,
            shorts_active: false,
            account_playlists_active: false,
            account_liked_active: false,
            account_browsing: false,
        }
    }

    fn shape_has_rect(
        shapes: &[egui::epaint::ClippedShape],
        pred: impl Fn(&egui::epaint::RectShape) -> bool,
    ) -> bool {
        fn visit(shape: &egui::Shape, pred: &impl Fn(&egui::epaint::RectShape) -> bool) -> bool {
            match shape {
                egui::Shape::Rect(r) => pred(r),
                egui::Shape::Vec(vs) => vs.iter().any(|s| visit(s, pred)),
                _ => false,
            }
        }
        shapes.iter().any(|cs| visit(&cs.shape, &pred))
    }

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

    #[test]
    fn fp45d4_tokens_and_pill_radius_match_spec() {
        assert_eq!(design::HEADER_HEIGHT, 60.0);
        assert_eq!(design::SIDEBAR_EXPANDED_W, 224.0);
        assert_eq!(design::SIDEBAR_COLLAPSED_W, 56.0);
        assert_eq!(design::SIDEBAR_ANIM_SECS, 0.22);
        assert_eq!(design::NAV_ITEM_HEIGHT, 38.0);
        assert_eq!(design::NAV_ICON_SIZE, 20.0);
        assert_eq!(design::NAV_ITEM_RADIUS, 8);
        assert_eq!(design::NAV_SECTION_GAP, 12.0);
        assert_eq!(design::SEARCH_INPUT_HEIGHT, 38.0);
        assert_eq!(design::SEARCH_INPUT_RADIUS, 19.0);
        assert_eq!(design::ACCOUNT_AVATAR_SIZE, 36.0);
        assert_eq!(design::SHELL_POPUP_RADIUS, 12.0);
        assert_eq!(design::SHELL_POPUP_ANIM_SECS, 0.15);
        assert_eq!(design::ANCHORED_MENU_SECS, 0.18);
        assert_eq!(design::SHELL_HOVER_SECS, 0.14);
        assert_eq!(design::NAV_ACCENT_STRIP_W, 3.0);
        assert_eq!(design::SEEKBAR_COLOR, Color32::from_rgb(0xFF, 0x00, 0x33));
        assert_eq!(
            design::shell_popup_bg(true),
            Color32::from_rgba_unmultiplied(8, 8, 8, 240)
        );
        assert_eq!(
            design::shell_popup_bg(false),
            Color32::from_rgba_unmultiplied(248, 248, 248, 240)
        );
    }

    #[test]
    fn search_field_keeps_its_accessible_name_after_typing() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let profiles = sample_profiles();
        let props = sample_props(&profiles, &[], &[]);
        for query in ["", "rust videos"] {
            let mut input = query.to_owned();
            let mut acts = Vec::new();
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                nav_bar(ui, &props, &mut input, &mut acts);
            });
            out.textures_delta.clear();
            assert!(center_for_label(&out, "Search or paste a link").is_some());
            assert_eq!(input, query);
        }
    }

    #[test]
    fn fp45d4_pill_search_sidebar_accent_and_auto_collapse() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let profiles = sample_profiles();
        let props = sample_props(&profiles, &[], &[]);
        let mut input = String::new();
        let mut acts = Vec::new();

        // Wide window: expanded 190px sidebar, 38px pill with 19px radius, 3px #FF0033 strip.
        let mut wide_out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0))),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        wide_out.textures_delta.clear();
        assert!(shape_has_rect(&wide_out.shapes, |r| {
            (r.rect.height() - 38.0).abs() < 0.5 && r.corner_radius == CornerRadius::same(19)
        }));
        assert!(shape_has_rect(&wide_out.shapes, |r| {
            (r.rect.width() - 3.0).abs() < 0.5 && r.fill == design::SEEKBAR_COLOR
        }));
        let home_wide = center_for_label(&wide_out, "Home").expect("Home missing");
        assert!(home_wide.x < 224.0);

        // Narrow window: auto-collapses to 56px without mutating `props.expanded`.
        let mut narrow_out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        narrow_out.textures_delta.clear();
        let home_narrow = center_for_label(&narrow_out, "Home").expect("Home missing narrow");
        assert!(
            home_narrow.x < 56.0,
            "expected collapsed rail < 56px, got {}",
            home_narrow.x
        );
        assert!(props.expanded);
    }

    #[test]
    fn fp45d4_account_avatar_opens_near_black_popup_with_all_options() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let profiles = sample_profiles();
        let props = sample_props(&profiles, &[], &[]);
        let mut input = String::new();
        let mut acts = Vec::new();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0));

        let mut init = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        init.textures_delta.clear();
        let av = center_for_label(&init, "Account and profile").expect("avatar missing");
        for ev in [
            vec![
                Event::PointerMoved(av),
                Event::PointerButton {
                    pos: av,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![Event::PointerButton {
                pos: av,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        ] {
            let mut o = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events: ev,
                    ..Default::default()
                },
                |ui| nav_bar(ui, &props, &mut input, &mut acts),
            );
            o.textures_delta.clear();
        }
        let mut pop_out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        pop_out.textures_delta.clear();
        assert!(shape_has_rect(&pop_out.shapes, |r| {
            r.fill == design::shell_popup_bg(true) && r.corner_radius == CornerRadius::same(12)
        }));
        for label in [
            "Sign in",
            "Default",
            "Work",
            "Manage profiles and data",
            "Private session",
            "Always on top",
            "Hardware decoding",
            "Settings",
        ] {
            assert!(
                center_for_label(&pop_out, label).is_some(),
                "missing account popup item: {label}"
            );
        }

        // Escape closes the account popup.
        let mut after_esc = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events: vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        after_esc.textures_delta.clear();
        assert!(center_for_label(&after_esc, "Manage profiles and data").is_none());
    }

    #[test]
    fn fp45d4_recent_searches_shown_when_empty_and_suppressed_in_private_mode() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let profiles = sample_profiles();
        let recent = vec![SearchHistoryItem {
            query: "rust desktop".into(),
            searched_at: 0,
        }];
        let mut props = sample_props(&profiles, &recent, &[]);
        props.focus_search = true;
        let mut input = String::new();
        let mut acts = Vec::new();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0));

        let mut o1 = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        o1.textures_delta.clear();
        props.focus_search = false;
        let mut o2 = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        o2.textures_delta.clear();
        assert!(
            center_for_label(&o2, "rust desktop").is_some(),
            "recent search missing when empty & focused"
        );

        // Private mode suppresses recent searches immediately.
        props.private_mode = true;
        let mut o3 = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &props, &mut input, &mut acts),
        );
        o3.textures_delta.clear();
        assert!(
            center_for_label(&o3, "rust desktop").is_none(),
            "recent search must be suppressed in private mode"
        );
    }

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        let inter = a.intersect(b);
        inter.is_positive() && inter.width() * inter.height() > 0.01
    }

    fn click_label(
        ctx: &egui::Context,
        screen: Rect,
        pos: Pos2,
        props: &NavBarProps<'_>,
        input: &mut String,
        acts: &mut Vec<UiAction>,
    ) {
        for events in [
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        ] {
            let mut o = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| nav_bar(ui, props, input, acts),
            );
            o.textures_delta.clear();
        }
    }

    #[test]
    fn fp45d10_1_header_layout_and_attached_pill_across_widths() {
        for width in [1920.0, 1247.0, 850.0, 540.0, 480.0] {
            for private_mode in [false, true] {
                let header = Rect::from_min_size(Pos2::ZERO, vec2(width, UNIFIED_HEADER_HEIGHT));
                let l = compute_unified_header_layout(header, 38.0, private_mode);
                assert!((l.header.height() - 56.0).abs() < 0.01);
                assert!((l.pill_rect.top() - header.top()).abs() < 0.01);
                assert!((l.pill_rect.right() - header.right()).abs() < 0.01);
                let expected_pill_h = if width <= 650.0 { 31.0 } else { 34.0 };
                let expected_r_bl = if width <= 650.0 { 16.0 } else { 17.0 };
                assert!((l.pill_rect.height() - expected_pill_h).abs() < 0.01);
                assert!((l.pill_radius_bl - expected_r_bl).abs() < 0.01);
                assert_eq!(l.show_brand_text, width > 480.0);
                assert!(
                    !rects_overlap(l.left_zone, l.search_zone),
                    "left/search overlap at w={width}, private={private_mode}"
                );
                assert!(
                    !rects_overlap(l.search_zone, l.pill_rect),
                    "search/pill overlap at w={width}, private={private_mode}"
                );
                if let Some(badge) = l.private_badge {
                    assert!(
                        !rects_overlap(l.search_zone, badge),
                        "search/badge overlap at w={width}"
                    );
                    assert!(
                        !rects_overlap(badge, l.pill_rect),
                        "badge/pill overlap at w={width}"
                    );
                }
            }
        }
    }

    #[test]
    fn fp45d10_1_drag_regions_never_overlap_interactive_controls() {
        for width in [1920.0, 1247.0, 850.0, 540.0, 480.0] {
            for private_mode in [false, true] {
                let header = Rect::from_min_size(Pos2::ZERO, vec2(width, UNIFIED_HEADER_HEIGHT));
                let l = compute_unified_header_layout(header, 38.0, private_mode);
                for (di, drag) in l.drag_rects().into_iter().enumerate() {
                    for (name, ctrl) in l.interactive_rects() {
                        assert!(
                            !rects_overlap(drag, ctrl),
                            "drag[{di}] overlaps {name} at w={width}, private={private_mode}"
                        );
                    }
                }
                let map_open = l.to_chrome_hit_map(0.0, false, true);
                assert!(map_open.drag_rects[3].is_none());
                let map_closed = l.to_chrome_hit_map(0.0, false, false);
                assert!(map_closed.drag_rects[3].is_some());
                let map_fs = l.to_chrome_hit_map(0.0, true, false);
                assert_eq!(
                    crate::platform::win_shell::resolve_header_hit(
                        l.brand_rect.center().x,
                        l.brand_rect.center().y,
                        &map_fs
                    ),
                    crate::platform::win_shell::ChromeHit::Client
                );
            }
        }
    }

    #[test]
    fn fp45d10_1_caption_controls_dispatch_and_account_popup_anchor() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let profiles = sample_profiles();
        let mut props = sample_props(&profiles, &[], &[]);
        props.window_controls = true;
        let mut input = String::new();
        let mut acts = Vec::new();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1247.0, 760.0));

        let render = |ctx: &egui::Context,
                      props: &NavBarProps<'_>,
                      input: &mut String,
                      acts: &mut Vec<UiAction>| {
            let mut o = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| nav_bar(ui, props, input, acts),
            );
            o.textures_delta.clear();
            o
        };

        let out = render(&ctx, &props, &mut input, &mut acts);
        let min_p = center_for_label(&out, "Minimize").expect("Minimize missing");
        click_label(&ctx, screen, min_p, &props, &mut input, &mut acts);
        assert!(acts.contains(&UiAction::WindowMinimize));
        acts.clear();

        let max_p = center_for_label(&out, "Maximize").expect("Maximize missing");
        click_label(&ctx, screen, max_p, &props, &mut input, &mut acts);
        assert!(acts.contains(&UiAction::WindowToggleMaximize));
        acts.clear();

        props.maximized = true;
        let max_out = render(&ctx, &props, &mut input, &mut acts);
        let restore_p = center_for_label(&max_out, "Restore down").expect("Restore down missing");
        click_label(&ctx, screen, restore_p, &props, &mut input, &mut acts);
        assert!(acts.contains(&UiAction::WindowToggleMaximize));
        acts.clear();
        props.maximized = false;

        let close_p = center_for_label(&out, "Close").expect("Close missing");
        click_label(&ctx, screen, close_p, &props, &mut input, &mut acts);
        assert!(acts.contains(&UiAction::WindowClose));
        acts.clear();

        let av_p = center_for_label(&out, "Account and profile").expect("avatar missing");
        click_label(&ctx, screen, av_p, &props, &mut input, &mut acts);
        let pop_out = render(&ctx, &props, &mut input, &mut acts);
        assert!(center_for_label(&pop_out, "Manage profiles and data").is_some());
        assert!(!acts.iter().any(|a| matches!(
            a,
            UiAction::WindowMinimize
                | UiAction::WindowToggleMaximize
                | UiAction::WindowClose
                | UiAction::WindowStartDrag
        )));
        let stored_map = ctx
            .data(|d| {
                d.get_temp::<crate::platform::win_shell::MainChromeHitMap>(
                    last_header_chrome_map_id(),
                )
            })
            .expect("chrome hit map missing");
        assert!(stored_map.drag_rects[3].is_none());
    }

    #[test]
    fn fp45d10_1_embedded_app_icon_decodes_cleanly() {
        assert!(extract_ico_png_frame(YT_RS_ICO, 48).is_some());
    }

    #[test]
    fn fp45d11a2d_watch_drawer_matches_gear_bg_and_reserves_no_space() {
        assert_eq!(
            design::menu_bg(true),
            super::super::controls::menu_bg_color()
        );
        assert_eq!(WATCH_DRAWER_W, 224.0);
        assert!((WATCH_MENU_MORPH_SECS - 0.22).abs() < 0.001);

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let profiles = sample_profiles();
        let recent = Vec::new();
        let suggestions = Vec::new();
        let mut props = sample_props(&profiles, &recent, &suggestions);
        props.watch_mode = true;
        props.window_controls = true;
        let mut input = String::new();
        let mut acts = Vec::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));

        // Closed state: permanent left sidebar is absent so full 1280px stays available.
        let mut avail_closed = Rect::NOTHING;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.0),
                ..Default::default()
            },
            |ui| {
                nav_bar(ui, &props, &mut input, &mut acts);
                avail_closed = ui.available_rect_before_wrap();
            },
        );
        out.textures_delta.clear();
        assert!(
            (avail_closed.width() - 1280.0).abs() < 0.5,
            "Watch mode must hide permanent sidebar, got avail_w={}",
            avail_closed.width()
        );

        // Open drawer: content width must remain unchanged at 1280px, fill == gear menu_bg().
        // Frame 1 is egui::Area's invisible sizing_pass (state.is_none()); frame 2 paints.
        ctx.data_mut(|d| d.insert_temp(watch_nav_drawer_id(), true));
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let mut avail_open = Rect::NOTHING;
        let mut out_sizing = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.99),
                ..Default::default()
            },
            |ui| {
                nav_bar(ui, &props, &mut input, &mut acts);
            },
        );
        out_sizing.textures_delta.clear();
        let mut out_open = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| {
                nav_bar(ui, &props, &mut input, &mut acts);
                avail_open = ui.available_rect_before_wrap();
            },
        );
        out_open.textures_delta.clear();
        assert!(
            (avail_open.width() - avail_closed.width()).abs() < 0.5,
            "Watch overlay drawer must not resize content area"
        );
        fn shape_has_drawer_bg(shape: &egui::Shape, fill: Color32, width: f32) -> bool {
            match shape {
                egui::Shape::Rect(r) => r.fill == fill && (r.rect.width() - width).abs() < 1.0,
                egui::Shape::Vec(vs) => vs.iter().any(|v| shape_has_drawer_bg(v, fill, width)),
                _ => false,
            }
        }
        let has_drawer_bg = out_open.shapes.iter().any(|cs| {
            shape_has_drawer_bg(
                &cs.shape,
                super::super::controls::menu_bg_color(),
                WATCH_DRAWER_W,
            )
        });
        assert!(has_drawer_bg, "drawer must paint exact gear menu_bg()");

        // Escape closes drawer.
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.1),
                events: vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                nav_bar(ui, &props, &mut input, &mut acts);
            },
        )
        .textures_delta
        .clear();
        assert!(
            !ctx.data(|d| d.get_temp::<bool>(watch_nav_drawer_id()).unwrap_or(false)),
            "Escape must close Watch overlay drawer"
        );

        // Outside click closes drawer: let the reopened overlay render one frame
        // so egui's hit-testing sees the catcher layer, then press & release.
        ctx.data_mut(|d| d.insert_temp(watch_nav_drawer_id(), true));
        let outside = pos2(700.0, 320.0);
        for (time, events) in [
            (1.15, Vec::new()),
            (
                1.2,
                vec![
                    egui::Event::PointerMoved(outside),
                    egui::Event::PointerButton {
                        pos: outside,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ),
            (
                1.22,
                vec![egui::Event::PointerButton {
                    pos: outside,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            ),
        ] {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    nav_bar(ui, &props, &mut input, &mut acts);
                },
            )
            .textures_delta
            .clear();
        }
        assert!(
            !ctx.data(|d| d.get_temp::<bool>(watch_nav_drawer_id()).unwrap_or(false)),
            "clicking outside must close Watch overlay drawer"
        );

        // Leaving Watch mode clears drawer state and restores permanent sidebar.
        ctx.data_mut(|d| d.insert_temp(watch_nav_drawer_id(), true));
        props.watch_mode = false;
        let mut avail_home = Rect::NOTHING;
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.3),
                ..Default::default()
            },
            |ui| {
                nav_bar(ui, &props, &mut input, &mut acts);
                avail_home = ui.available_rect_before_wrap();
            },
        )
        .textures_delta
        .clear();
        assert!(
            avail_home.width() < 1120.0,
            "non-Watch pages must keep permanent sidebar, got {}",
            avail_home.width()
        );
        assert!(ctx.data(|d| d.get_temp::<bool>(watch_nav_drawer_id()).is_none()));
    }

    #[test]
    fn browsing_identity_switcher_and_header_reflect_active_identity() {
        fn node_selected(out: &egui::FullOutput, label: &str) -> Option<bool> {
            out.platform_output.accesskit_update.as_ref().and_then(|u| {
                u.nodes.iter().find_map(|(_, n)| {
                    (n.label() == Some(label)).then_some(
                        n.is_selected()
                            .or_else(|| n.toggled().map(|t| t == egui::accesskit::Toggled::True))
                            .unwrap_or(false),
                    )
                })
            })
        }
        fn has_texture(shapes: &[egui::epaint::ClippedShape], tex: egui::TextureId) -> bool {
            let needle = format!("{tex:?}");
            shapes
                .iter()
                .any(|cs| format!("{:?}", cs.shape).contains(&needle))
        }

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, crate::storage::global::Scheme::Dark, true);
        let profiles = sample_profiles();
        let tex = egui::TextureId::User(42);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0));
        let mut input = String::new();
        let mut acts = Vec::new();

        // Connected + local: header hides Google avatar; popup keeps it selectable.
        let mut local_props = sample_props(&profiles, &[], &[]);
        local_props.signed_in = true;
        local_props.account_browsing = false;
        local_props.account_name = Some("Ada Lovelace");
        local_props.account_avatar = Some(tex);
        let mut closed = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &local_props, &mut input, &mut acts),
        );
        closed.textures_delta.clear();
        assert!(
            !has_texture(&closed.shapes, tex),
            "header must not show Google avatar while browsing locally"
        );
        let av_btn = center_for_label(&closed, "Account and profile").unwrap();
        click_label(&ctx, screen, av_btn, &local_props, &mut input, &mut acts);
        let mut open_local = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &local_props, &mut input, &mut acts),
        );
        open_local.textures_delta.clear();
        assert_eq!(node_selected(&open_local, "Ada Lovelace"), Some(false));
        assert_eq!(node_selected(&open_local, "Default"), Some(true));
        assert_eq!(node_selected(&open_local, "Work"), Some(false));
        assert!(center_for_label(&open_local, "Sign out").is_some());

        // Clicking Google row emits SelectAccountBrowsing without signing out.
        let acct_pos = center_for_label(&open_local, "Ada Lovelace").unwrap();
        click_label(&ctx, screen, acct_pos, &local_props, &mut input, &mut acts);
        assert!(acts.contains(&UiAction::SelectAccountBrowsing));
        assert!(!acts.contains(&UiAction::SignOut));
        acts.clear();

        // Google identity active: header shows Google avatar; popup checks Google, not local.
        let mut acct_props = sample_props(&profiles, &[], &[]);
        acct_props.signed_in = true;
        acct_props.account_browsing = true;
        acct_props.account_name = Some("Ada Lovelace");
        acct_props.account_avatar = Some(tex);
        let mut o_acct = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &acct_props, &mut input, &mut acts),
        );
        o_acct.textures_delta.clear();
        assert!(
            has_texture(&o_acct.shapes, tex),
            "header must show Google avatar when account identity is active"
        );
        let av_btn = center_for_label(&o_acct, "Account and profile").unwrap();
        click_label(&ctx, screen, av_btn, &acct_props, &mut input, &mut acts);
        let mut open_acct = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &acct_props, &mut input, &mut acts),
        );
        open_acct.textures_delta.clear();
        assert_eq!(node_selected(&open_acct, "Ada Lovelace"), Some(true));
        assert_eq!(node_selected(&open_acct, "Default"), Some(false));

        // Private mode hides identity checkmarks and Google avatar artwork.
        let mut priv_props = sample_props(&profiles, &[], &[]);
        priv_props.signed_in = true;
        priv_props.private_mode = true;
        priv_props.account_browsing = false;
        priv_props.account_name = Some("Ada Lovelace");
        priv_props.account_avatar = Some(tex);
        let mut open_priv = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| nav_bar(ui, &priv_props, &mut input, &mut acts),
        );
        open_priv.textures_delta.clear();
        assert!(!has_texture(&open_priv.shapes, tex));
        assert_eq!(node_selected(&open_priv, "Ada Lovelace"), Some(false));
        assert_eq!(node_selected(&open_priv, "Default"), Some(false));
    }

    #[test]
    fn light_dark_watch_drawer_account_popup_and_suggestions_follow_theme() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let profiles = sample_profiles();
        let recent = vec![SearchHistoryItem {
            query: "rust gui".to_owned(),
            searched_at: 1,
        }];
        let suggestions = vec!["rust async".to_owned(), "rust egui".to_owned()];
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
        let lum = |c: Color32| {
            let [r, g, b, _] = c.to_srgba_unmultiplied();
            0.2126 * (r as f32 / 255.0) + 0.7152 * (g as f32 / 255.0) + 0.0722 * (b as f32 / 255.0)
        };
        let has_fill = |out: &egui::FullOutput, fill: Color32| -> bool {
            fn walk(s: &egui::Shape, fill: Color32) -> bool {
                match s {
                    egui::Shape::Rect(r) => r.fill == fill,
                    egui::Shape::Vec(v) => v.iter().any(|x| walk(x, fill)),
                    _ => false,
                }
            }
            out.shapes.iter().any(|cs| walk(&cs.shape, fill))
        };
        let text_colors = |out: &egui::FullOutput, needle: &str| -> Vec<Color32> {
            fn walk(s: &egui::Shape, needle: &str, out: &mut Vec<Color32>) {
                match s {
                    egui::Shape::Text(t) if t.galley.job.text.contains(needle) => {
                        for sec in &t.galley.job.sections {
                            out.push(sec.format.color);
                        }
                    }
                    egui::Shape::Vec(v) => {
                        for x in v {
                            walk(x, needle, out);
                        }
                    }
                    _ => {}
                }
            }
            let mut cols = Vec::new();
            for cs in &out.shapes {
                walk(&cs.shape, needle, &mut cols);
            }
            cols
        };

        for (idx, (scheme, dark, want_drawer, want_shell)) in [
            (
                crate::storage::global::Scheme::Light,
                false,
                Color32::from_rgba_unmultiplied(248, 248, 248, 212),
                Color32::from_rgba_unmultiplied(248, 248, 248, 240),
            ),
            (
                crate::storage::global::Scheme::Dark,
                true,
                Color32::from_rgba_unmultiplied(8, 8, 8, 212),
                Color32::from_rgba_unmultiplied(8, 8, 8, 240),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let base = idx as f64 * 10.0;
            design::install(&ctx, scheme, true);
            // Dark-mode gear menu preserves RGBA(8, 8, 8, 212).
            assert_eq!(
                super::super::controls::menu_bg_color(),
                Color32::from_rgba_unmultiplied(8, 8, 8, 212)
            );

            // 1. Watch overlapping nav drawer.
            let mut props = sample_props(&profiles, &recent, &suggestions);
            props.watch_mode = true;
            props.window_controls = true;
            let mut input = String::new();
            let mut acts = Vec::new();
            ctx.data_mut(|d| d.insert_temp(watch_nav_drawer_id(), true));
            for dt in [0.99, 1.0] {
                let mut o = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(screen),
                        time: Some(base + dt),
                        ..Default::default()
                    },
                    |ui| nav_bar(ui, &props, &mut input, &mut acts),
                );
                o.textures_delta.clear();
                if dt == 1.0 {
                    assert!(
                        has_fill(&o, want_drawer),
                        "dark={dark} Watch drawer missing {want_drawer:?}"
                    );
                    let cols = text_colors(&o, "Home");
                    assert!(!cols.is_empty(), "dark={dark} drawer Home label missing");
                    for c in cols {
                        assert!(
                            if dark { lum(c) > 0.6 } else { lum(c) < 0.25 },
                            "dark={dark} unreadable drawer text {c:?}"
                        );
                    }
                }
            }
            ctx.data_mut(|d| d.remove::<bool>(watch_nav_drawer_id()));

            // 2. Account popup + 3. Search suggestions (real click focus + ArrowDown selects row 0).
            let anchor = Rect::from_min_size(pos2(1200.0, 12.0), vec2(36.0, 36.0));
            props.watch_mode = false;
            input = "rust".to_owned();
            // Frame 1 locates the search box via AccessKit.
            let mut o0 = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    time: Some(base + 1.7),
                    ..Default::default()
                },
                |ui| nav_bar(ui, &props, &mut input, &mut acts),
            );
            o0.textures_delta.clear();
            let search_pt =
                center_for_label(&o0, "Search or paste a link").expect("search input missing");
            // Click search box to focus it genuinely (which clears account popup unless we reopen).
            click_label(&ctx, screen, search_pt, &props, &mut input, &mut acts);
            ctx.data_mut(|d| d.insert_temp(account_popup_id(), base + 1.8));
            for (dt, events) in [
                (
                    1.9,
                    vec![egui::Event::Key {
                        key: Key::ArrowDown,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                ),
                (2.0, Vec::new()),
            ] {
                let mut o = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(screen),
                        time: Some(base + dt),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        nav_bar(ui, &props, &mut input, &mut acts);
                        account_popup(ui.ctx(), anchor, &props, &mut acts);
                    },
                );
                o.textures_delta.clear();
                if dt == 2.0 {
                    assert!(
                        has_fill(&o, want_shell),
                        "dark={dark} shell popup missing {want_shell:?}"
                    );
                    let pp = ShellPopupColors::for_theme(dark);
                    assert!(
                        has_fill(&o, pp.row_selected),
                        "dark={dark} selected suggestion row bg missing"
                    );
                    let acct_cols = text_colors(&o, "Manage profiles and data");
                    assert!(!acct_cols.is_empty(), "dark={dark} account row missing");
                    for c in acct_cols {
                        assert!(
                            if dark { lum(c) > 0.6 } else { lum(c) < 0.25 },
                            "dark={dark} unreadable account popup text {c:?}"
                        );
                    }
                    let sug_cols = text_colors(&o, "rust async");
                    assert!(!sug_cols.is_empty(), "dark={dark} suggestion text missing");
                    for c in sug_cols {
                        assert!(
                            if dark { lum(c) > 0.6 } else { lum(c) < 0.25 },
                            "dark={dark} unreadable selected suggestion text {c:?}"
                        );
                    }
                }
            }
            ctx.data_mut(|d| {
                d.remove::<f64>(account_popup_id());
            });
        }
    }
}
