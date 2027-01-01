//! FP4.5D.10 — Minimal floating Picture-in-Picture (PiP) player UI.
//!
//! Renders the frameless PiP viewport overlay with the actual `yt-rs` icon,
//! top window actions (Minimize / Return / Close), center transport
//! (Back 10s / Play-Pause / Forward 10s), bottom seek bar + timestamp +
//! mute/volume + captions toggle, and immediate 150 ms enter/leave fading.

use std::sync::OnceLock;
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Event, FontId, Key, Mesh,
    PointerButton, Pos2, Rect, ResizeDirection, Response, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use crate::api::CaptionCue;
use crate::mpv::PlaybackStatus;
use crate::thumbs::ThumbCache;

use super::helpers::{UiAction, fit_aspect, fmt_time};

/// Opacity fade duration for PiP controls (both enter and immediate leave).
pub const PIP_FADE_SECS: f32 = 0.15;
/// Hover background transition duration for PiP control buttons.
pub const PIP_HOVER_SECS: f32 = 0.14;
/// Breakpoint (logical px) below which controls scale to compact sizing.
pub const PIP_COMPACT_WIDTH: f32 = 430.0;
/// Minimum supported PiP window width (logical px).
pub const PIP_MIN_WIDTH: f32 = 260.0;
/// Default fallback aspect ratio when video dimensions are not yet known.
pub const PIP_DEFAULT_ASPECT: f32 = 16.0 / 9.0;
/// Seek step used by Back 10s / Forward 10s buttons and arrow keys.
pub const PIP_SEEK_STEP_SECS: f64 = 10.0;
/// Resize handle thicknesses matching the reference frame.
const PIP_EDGE_HIT: f32 = 5.0;
const PIP_CORNER_HIT: f32 = 11.0;
/// Minimum non-zero volume fallback when unmuting from zero with no prior value.
const PIP_FALLBACK_VOLUME: f64 = 75.0;

/// Embedded repository application icon (`packaging/windows/yt-rs.ico`).
const YT_RS_ICO: &[u8] = include_bytes!("../../packaging/windows/yt-rs.ico");

/// Responsive dimensions for the PiP overlay at a given logical viewport width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipMetrics {
    pub compact: bool,
    pub icon_size: f32,
    pub title_size: f32,
    pub top_pad_l: f32,
    pub top_pad_r: f32,
    pub top_pad_y: f32,
    pub title_gap: f32,
    pub win_btn: f32,
    pub win_icon: f32,
    pub win_gap: f32,
    pub skip_btn: f32,
    pub skip_icon: f32,
    pub play_btn: f32,
    pub play_icon: f32,
    pub transport_gap: f32,
    pub bottom_pad_x: f32,
    pub bottom_pad_y: f32,
    pub bottom_gap: f32,
    pub bottom_btn: f32,
    pub bottom_icon: f32,
    pub time_size: f32,
    pub vol_slider_w: f32,
    pub vol_group_gap: f32,
    pub bottom_actions_gap: f32,
    pub top_shade_h: f32,
    pub bottom_shade_h: f32,
}

impl PipMetrics {
    pub fn for_size(size: Vec2) -> Self {
        let w = size.x.max(1.0);
        let h = size.y.max(1.0);
        let compact = w <= PIP_COMPACT_WIDTH;
        let max_shade = (h * 0.45).max(24.0);
        let mut m = if compact {
            Self {
                compact: true,
                icon_size: 16.0,
                title_size: 11.0,
                top_pad_l: 7.0,
                top_pad_r: 5.0,
                top_pad_y: 4.0,
                title_gap: 5.0,
                win_btn: 24.0,
                win_icon: 13.0,
                win_gap: 2.0,
                skip_btn: 33.0,
                skip_icon: 21.0,
                play_btn: 39.0,
                play_icon: 21.0,
                transport_gap: 7.0,
                bottom_pad_x: 8.0,
                bottom_pad_y: 4.0,
                bottom_gap: 0.0,
                bottom_btn: 24.0,
                bottom_icon: 15.0,
                time_size: 10.0,
                vol_slider_w: 50.0,
                vol_group_gap: 4.0,
                bottom_actions_gap: 3.0,
                top_shade_h: 62.0_f32.min(max_shade),
                bottom_shade_h: 78.0_f32.min(max_shade),
            }
        } else {
            Self {
                compact: false,
                icon_size: 19.0,
                title_size: 13.0,
                top_pad_l: 10.0,
                top_pad_r: 8.0,
                top_pad_y: 7.0,
                title_gap: 8.0,
                win_btn: 28.0,
                win_icon: 15.0,
                win_gap: 2.0,
                skip_btn: 40.0,
                skip_icon: 26.0,
                play_btn: 48.0,
                play_icon: 25.0,
                transport_gap: 15.0,
                bottom_pad_x: 12.0,
                bottom_pad_y: 7.0,
                bottom_gap: 4.0,
                bottom_btn: 27.0,
                bottom_icon: 17.0,
                time_size: 11.0,
                vol_slider_w: 72.0,
                vol_group_gap: 6.0,
                bottom_actions_gap: 8.0,
                top_shade_h: 78.0_f32.min(max_shade),
                bottom_shade_h: 100.0_f32.min(max_shade),
            }
        };
        // Extra-narrow safety: shrink volume slider before overlapping timestamps or buttons.
        let inner_w = (w - m.bottom_pad_x * 2.0).max(0.0);
        let min_time_and_btns = 86.0 + m.bottom_btn * 2.0 + m.bottom_actions_gap + m.vol_group_gap;
        if inner_w < min_time_and_btns + m.vol_slider_w {
            m.vol_slider_w = (inner_w - min_time_and_btns).clamp(0.0, m.vol_slider_w);
        }
        m
    }
}

/// Persistent per-session UI state for the PiP viewport.
#[derive(Debug, Clone)]
pub struct PipUiState {
    pub alpha: f32,
    pub target_visible: bool,
    pub last_time: Option<f64>,
    pub keyboard_mode: bool,
    pub gesture_active: bool,
    pub last_nonzero_volume: f64,
    pub last_inner_size: Option<Vec2>,
    pub last_aspect: f32,
    pub pending_resize_target: Option<Vec2>,
    pub rounded_applied_for: Option<String>,
    /// Tracks pointer-down drag position on the seek bar for smooth scrubbing.
    pub seek_dragging: bool,
    pub volume_dragging: bool,
}

impl Default for PipUiState {
    fn default() -> Self {
        Self {
            alpha: 0.0,
            target_visible: false,
            last_time: None,
            keyboard_mode: false,
            gesture_active: false,
            last_nonzero_volume: 100.0,
            last_inner_size: None,
            last_aspect: PIP_DEFAULT_ASPECT,
            pending_resize_target: None,
            rounded_applied_for: None,
            seek_dragging: false,
            volume_dragging: false,
        }
    }
}

impl PipUiState {
    /// Reset transient hover/gesture state when PiP closes or reopens.
    pub fn reset_visibility(&mut self) {
        self.alpha = 0.0;
        self.target_visible = false;
        self.last_time = None;
        self.keyboard_mode = false;
        self.gesture_active = false;
        self.seek_dragging = false;
        self.volume_dragging = false;
        self.rounded_applied_for = None;
        self.pending_resize_target = None;
    }

    /// Record any positive playback volume so unmuting from zero restores it.
    pub fn observe_volume(&mut self, volume: f64) {
        if volume.is_finite() && volume > 0.0 {
            self.last_nonzero_volume = volume.clamp(1.0, 100.0);
        }
    }

    /// Advance the immediate enter/leave opacity transition (no inactivity timer).
    /// Returns `(alpha, still_animating, remaining_secs)`.
    pub fn step_visibility(
        &mut self,
        now: f64,
        visible: bool,
        reduced_motion: bool,
    ) -> (f32, bool, f32) {
        self.target_visible = visible;
        let target = if visible { 1.0 } else { 0.0 };
        if reduced_motion || PIP_FADE_SECS <= 0.0 {
            self.alpha = target;
            self.last_time = Some(now);
            return (self.alpha, false, 0.0);
        }
        let dt = match self.last_time {
            Some(prev) => (now - prev).clamp(0.0, 0.25) as f32,
            None => 0.0,
        };
        self.last_time = Some(now);
        let step = dt / PIP_FADE_SECS;
        if visible {
            self.alpha = (self.alpha + step).min(1.0);
        } else {
            self.alpha = (self.alpha - step).max(0.0);
        }
        let dist = (target - self.alpha).abs();
        let animating = dist > 0.001;
        if !animating {
            self.alpha = target;
        }
        (self.alpha, animating, dist * PIP_FADE_SECS)
    }

    /// Compute the volume and mute actions required to toggle mute while restoring prior volume.
    pub fn toggle_mute_actions(&self, current_volume: f64, currently_muted: bool) -> Vec<UiAction> {
        let mut out = Vec::new();
        let silent = currently_muted || current_volume <= 0.0;
        if silent {
            if current_volume <= 0.0 {
                let restore =
                    if self.last_nonzero_volume.is_finite() && self.last_nonzero_volume > 0.0 {
                        self.last_nonzero_volume.clamp(1.0, 100.0)
                    } else {
                        PIP_FALLBACK_VOLUME
                    };
                out.push(UiAction::SetVolume(restore));
            }
            if currently_muted {
                out.push(UiAction::ToggleMute);
            }
        } else {
            out.push(UiAction::ToggleMute);
        }
        out
    }
}

/// Clamp a native resize rectangle (`WM_SIZING` edge codes `1..=8`) to exact `aspect`
/// while keeping the opposite edge or corner anchored.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn clamp_sizing_rect(edge: usize, rect: [i32; 4], aspect: f32, min_w: i32) -> [i32; 4] {
    let [mut l, mut t, mut r, mut b] = rect;
    let a = if aspect.is_finite() && aspect > 0.1 {
        aspect.clamp(0.4, 3.5)
    } else {
        PIP_DEFAULT_ASPECT
    };
    let min_w = min_w.max(1);
    let min_h = ((min_w as f32 / a).round() as i32).max(1);
    let w = (r - l).max(1);
    let h = (b - t).max(1);
    match edge {
        // WMSZ_LEFT / WMSZ_RIGHT: width drives height.
        1 => {
            let nw = w.max(min_w);
            let nh = ((nw as f32 / a).round() as i32).max(min_h);
            l = r - nw;
            b = t + nh;
        }
        2 => {
            let nw = w.max(min_w);
            let nh = ((nw as f32 / a).round() as i32).max(min_h);
            r = l + nw;
            b = t + nh;
        }
        // WMSZ_TOP / WMSZ_BOTTOM: height drives width.
        3 => {
            let nh = h.max(min_h);
            let nw = ((nh as f32 * a).round() as i32).max(min_w);
            t = b - nh;
            r = l + nw;
        }
        6 => {
            let nh = h.max(min_h);
            let nw = ((nh as f32 * a).round() as i32).max(min_w);
            b = t + nh;
            r = l + nw;
        }
        // Corner drags: project onto the aspect diagonal so growing and shrinking track smoothly.
        4 | 5 | 7 | 8 => {
            let proj_w = 0.5 * (w as f32 + h as f32 * a);
            let nw = proj_w.round().max(min_w as f32) as i32;
            let nh = ((nw as f32 / a).round() as i32).max(min_h);
            match edge {
                4 => {
                    l = r - nw;
                    t = b - nh;
                }
                5 => {
                    r = l + nw;
                    t = b - nh;
                }
                7 => {
                    l = r - nw;
                    b = t + nh;
                }
                _ => {
                    r = l + nw;
                    b = t + nh;
                }
            }
        }
        _ => return rect,
    }
    [l, t, r, b]
}

/// Safe video aspect ratio derived from actual decoded video dimensions.
pub fn pip_aspect_ratio(video_w: i64, video_h: i64) -> f32 {
    if video_w > 0 && video_h > 0 {
        (video_w as f32 / video_h as f32).clamp(0.4, 3.5)
    } else {
        PIP_DEFAULT_ASPECT
    }
}

/// Given a previous and current PiP inner size, returns a corrected inner size locked
/// to `aspect` if the ratio drifted meaningfully. Adjusts the non-dominant axis.
pub fn enforce_pip_aspect(prev: Vec2, cur: Vec2, aspect: f32, min_w: f32) -> Option<Vec2> {
    if !cur.x.is_finite() || !cur.y.is_finite() || cur.x <= 1.0 || cur.y <= 1.0 {
        return None;
    }
    let a = if aspect.is_finite() && aspect > 0.1 {
        aspect.clamp(0.4, 3.5)
    } else {
        PIP_DEFAULT_ASPECT
    };
    let expected_h = cur.x / a;
    if (cur.y - expected_h).abs() <= 2.5 {
        return None;
    }
    let dw = (cur.x - prev.x).abs();
    let dh = (cur.y - prev.y).abs() * a;
    let raw_w = if dh > dw { cur.y * a } else { cur.x };
    let w = raw_w.max(min_w).round();
    let h = (w / a).round().max(1.0);
    if (cur.x - w).abs() <= 2.5 && (cur.y - h).abs() <= 2.5 {
        None
    } else {
        Some(vec2(w, h))
    }
}

/// Hit-test the 8 resize zones around the borderless PiP window frame.
pub fn resize_hit_at(rect: Rect, pos: Pos2) -> Option<(ResizeDirection, CursorIcon)> {
    if !rect.contains(pos) {
        return None;
    }
    let left = pos.x - rect.min.x <= PIP_CORNER_HIT;
    let right = rect.max.x - pos.x <= PIP_CORNER_HIT;
    let top = pos.y - rect.min.y <= PIP_CORNER_HIT;
    let bottom = rect.max.y - pos.y <= PIP_CORNER_HIT;
    if top && left {
        return Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe));
    }
    if top && right {
        return Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw));
    }
    if bottom && left {
        return Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw));
    }
    if bottom && right {
        return Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe));
    }
    let edge_l = pos.x - rect.min.x <= PIP_EDGE_HIT;
    let edge_r = rect.max.x - pos.x <= PIP_EDGE_HIT;
    let edge_t = pos.y - rect.min.y <= PIP_EDGE_HIT;
    let edge_b = rect.max.y - pos.y <= PIP_EDGE_HIT;
    if edge_t {
        Some((ResizeDirection::North, CursorIcon::ResizeVertical))
    } else if edge_b {
        Some((ResizeDirection::South, CursorIcon::ResizeVertical))
    } else if edge_l {
        Some((ResizeDirection::West, CursorIcon::ResizeHorizontal))
    } else if edge_r {
        Some((ResizeDirection::East, CursorIcon::ResizeHorizontal))
    } else {
        None
    }
}

/// Inputs for rendering the PiP viewport contents (kept decoupled from `YtApp`).
pub struct PipRenderProps<'a> {
    pub title: &'a str,
    pub active_video_id: Option<&'a str>,
    pub placeholder_url: Option<&'a str>,
    pub tex_id: Option<egui::TextureId>,
    pub retained_size: Option<(i64, i64)>,
    pub status: &'a PlaybackStatus,
    /// True only for an *active* broadcast (LIVE label).
    pub is_live: bool,
    /// D4B.1 (DVR pass): active broadcast supports DVR-window seeking.
    pub dvr_enabled: bool,
    pub volume: f64,
    pub captions_available: bool,
    pub captions_enabled: bool,
    pub caption_cues: &'a [CaptionCue],
    pub sub_font_scale: f32,
    pub reduced_motion: bool,
    pub scroll_wheel_volume: bool,
    pub suppress_placeholder: bool,
}

/// Decode the best embedded PNG frame from `packaging/windows/yt-rs.ico`.
pub fn extract_ico_png(ico_bytes: &[u8], target_px: u16) -> Option<&[u8]> {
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
        // Prefer the smallest frame >= target_px (sharp downsampling without huge memory).
        let score = if w >= target_px {
            u32::from(w - target_px)
        } else {
            1000 + u32::from(target_px - w)
        };
        if best.is_none_or(|(best_score, _)| score < best_score) {
            best = Some((score, slice));
        }
    }
    best.map(|(_, s)| s)
}

fn decode_app_icon() -> Option<egui::ColorImage> {
    static ICON_CACHE: OnceLock<Option<egui::ColorImage>> = OnceLock::new();
    ICON_CACHE
        .get_or_init(|| {
            let png = extract_ico_png(YT_RS_ICO, 48)?;
            let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            Some(egui::ColorImage::from_rgba_unmultiplied(
                size,
                rgba.as_raw(),
            ))
        })
        .clone()
}

fn app_icon_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let key = egui::Id::unique("yt-rs-pip-app-icon-tex");
    if let Some(handle) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return Some(handle);
    }
    let img = decode_app_icon()?;
    let handle = ctx.load_texture("yt-rs-pip-app-icon", img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
    Some(handle)
}

/// Apply native rounded corners on Windows 11 (`DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`).
#[cfg(windows)]
pub fn apply_native_rounded_corners(window_title: &str) {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> *mut c_void;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            attribute: u32,
            value: *const c_void,
            size: u32,
        ) -> i32;
    }

    let wide: Vec<u16> = std::ffi::OsStr::new(window_title)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated UTF-16; `pref` is valid for 4 bytes during the call.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
        if !hwnd.is_null() {
            let pref: u32 = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const pref).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn apply_native_rounded_corners(_window_title: &str) {}

/// Lock the borderless PiP HWND's interactive resize loop (`WM_SIZING`) to the exact
/// video aspect ratio so dragging any edge or corner never stretches or letterboxes.
#[cfg(windows)]
pub fn sync_pip_aspect_lock(window_title: &str, aspect: f32, min_width_px: f32) {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicI32, AtomicIsize, AtomicU32, Ordering};

    const GWLP_WNDPROC: i32 = -4;
    const WM_SIZING: u32 = 0x0214;
    const WM_NCDESTROY: u32 = 0x0082;

    #[repr(C)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> *mut c_void;
        fn IsWindow(hwnd: *mut c_void) -> i32;
        fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: *mut c_void, index: i32, new_long: isize) -> isize;
        fn CallWindowProcW(
            prev: isize,
            hwnd: *mut c_void,
            msg: u32,
            wparam: usize,
            lparam: isize,
        ) -> isize;
    }

    static PIP_LOCK_ASPECT_BITS: AtomicU32 = AtomicU32::new(PIP_DEFAULT_ASPECT.to_bits());
    static PIP_LOCK_MIN_W_PX: AtomicI32 = AtomicI32::new(260);
    static PIP_LOCKED_HWND: AtomicIsize = AtomicIsize::new(0);
    static PIP_ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "system" fn pip_aspect_wndproc(
        hwnd: *mut c_void,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        let orig = PIP_ORIG_WNDPROC.load(Ordering::Acquire);
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if msg == WM_SIZING && lparam != 0 {
                // SAFETY: Win32 guarantees `lparam` points to a mutable `RECT` for `WM_SIZING`.
                let rect = unsafe { &mut *(lparam as *mut WinRect) };
                let aspect = f32::from_bits(PIP_LOCK_ASPECT_BITS.load(Ordering::Acquire));
                let min_w = PIP_LOCK_MIN_W_PX.load(Ordering::Acquire);
                let [l, t, r, b] = clamp_sizing_rect(
                    wparam,
                    [rect.left, rect.top, rect.right, rect.bottom],
                    aspect,
                    min_w,
                );
                rect.left = l;
                rect.top = t;
                rect.right = r;
                rect.bottom = b;
                return Some(1);
            }
            if msg == WM_NCDESTROY && orig != 0 {
                // Restore the original wndproc and clear globals so PiP reopen re-installs cleanly.
                // SAFETY: `hwnd` is valid during `WM_NCDESTROY` and `orig` was returned by `SetWindowLongPtrW`.
                unsafe {
                    let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, orig);
                }
                PIP_LOCKED_HWND.store(0, Ordering::Release);
                PIP_ORIG_WNDPROC.store(0, Ordering::Release);
            }
            None
        }));
        if let Ok(Some(handled)) = res {
            return handled;
        }
        if orig != 0 {
            // SAFETY: `orig` is the prior valid window procedure for `hwnd`.
            unsafe { CallWindowProcW(orig, hwnd, msg, wparam, lparam) }
        } else {
            0
        }
    }

    let safe_aspect = if aspect.is_finite() && aspect > 0.1 {
        aspect.clamp(0.4, 3.5)
    } else {
        PIP_DEFAULT_ASPECT
    };
    PIP_LOCK_ASPECT_BITS.store(safe_aspect.to_bits(), Ordering::Release);
    PIP_LOCK_MIN_W_PX.store(min_width_px.round().max(1.0) as i32, Ordering::Release);

    let prev = PIP_LOCKED_HWND.load(Ordering::Acquire);
    if prev != 0 {
        // SAFETY: `IsWindow` safely probes whether the cached handle is still alive.
        if unsafe { IsWindow(prev as *mut c_void) } != 0 {
            return;
        }
        PIP_LOCKED_HWND.store(0, Ordering::Release);
        PIP_ORIG_WNDPROC.store(0, Ordering::Release);
    }

    let wide: Vec<u16> = std::ffi::OsStr::new(window_title)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated UTF-16; subclass runs on the same UI thread that owns the HWND.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
        if hwnd.is_null() {
            return;
        }
        let target_proc = pip_aspect_wndproc as *const () as usize as isize;
        let current_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if current_proc == 0 || current_proc == target_proc {
            return;
        }
        let orig = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, target_proc);
        if orig != 0 {
            PIP_ORIG_WNDPROC.store(orig, Ordering::Release);
            PIP_LOCKED_HWND.store(hwnd as isize, Ordering::Release);
        }
    }
}

#[cfg(not(windows))]
pub fn sync_pip_aspect_lock(_window_title: &str, _aspect: f32, _min_width_px: f32) {}

/// Vertical alpha gradient rectangle (top-to-bottom) used for top/bottom overlay shades.
fn paint_vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    top_color: Color32,
    mid_y_frac: f32,
    mid_color: Color32,
    bottom_color: Color32,
) {
    let mid_y = rect.min.y + rect.height() * mid_y_frac.clamp(0.0, 1.0);
    let mut mesh = Mesh::default();
    let rows = [
        (rect.min.y, top_color),
        (mid_y, mid_color),
        (rect.max.y, bottom_color),
    ];
    for (y, col) in rows {
        mesh.colored_vertex(pos2(rect.min.x, y), col);
        mesh.colored_vertex(pos2(rect.max.x, y), col);
    }
    mesh.add_triangle(0, 1, 3);
    mesh.add_triangle(0, 3, 2);
    mesh.add_triangle(2, 3, 5);
    mesh.add_triangle(2, 5, 4);
    painter.add(egui::Shape::mesh(mesh));
}

fn hover_anim(ui: &Ui, id: egui::Id, active: bool, reduced_motion: bool) -> f32 {
    if reduced_motion || ui.style().animation_time == 0.0 {
        f32::from(active)
    } else {
        ui.ctx().animate_bool_with_time(id, active, PIP_HOVER_SECS)
    }
}

fn focus_ring(painter: &egui::Painter, rect: Rect, radius: CornerRadius, has_focus: bool) {
    if has_focus {
        painter.rect_stroke(
            rect.expand(1.5),
            radius,
            Stroke::new(2.0, Color32::from_rgb(0xA8, 0xCB, 0xFF)),
            StrokeKind::Outside,
        );
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        ch(a.r(), b.r()),
        ch(a.g(), b.g()),
        ch(a.b(), b.b()),
        ch(a.a(), b.a()),
    )
}

#[derive(Clone, Copy)]
enum PipIcon {
    Minimize,
    Return,
    Close,
    SkipBack10,
    SkipForward10,
    Play,
    Pause,
    Volume,
    Muted,
    Captions,
}

fn paint_pip_icon(painter: &egui::Painter, icon: PipIcon, center: Pos2, size: f32, color: Color32) {
    let s = size / 24.0;
    let p = |x: f32, y: f32| center + vec2((x - 12.0) * s, (y - 12.0) * s);
    let stroke = Stroke::new((1.85 * s).clamp(1.2, 2.2), color);
    match icon {
        PipIcon::Minimize => {
            painter.line_segment([p(5.0, 15.5), p(19.0, 15.5)], stroke);
        }
        PipIcon::Return => {
            // Outer screen outline with return arrow pointing back to main player.
            let r = Rect::from_min_max(p(3.0, 5.0), p(21.0, 19.0));
            painter.rect_stroke(
                r,
                CornerRadius::same((2.0 * s).max(1.0) as u8),
                stroke,
                StrokeKind::Middle,
            );
            painter.line_segment([p(15.5, 14.5), p(9.5, 8.5)], stroke);
            painter.line_segment([p(9.5, 8.5), p(14.5, 8.5)], stroke);
            painter.line_segment([p(9.5, 8.5), p(9.5, 13.5)], stroke);
        }
        PipIcon::Close => {
            painter.line_segment([p(6.0, 6.0), p(18.0, 18.0)], stroke);
            painter.line_segment([p(18.0, 6.0), p(6.0, 18.0)], stroke);
        }
        PipIcon::SkipBack10 | PipIcon::SkipForward10 => {
            let dir = if matches!(icon, PipIcon::SkipForward10) {
                1.0_f32
            } else {
                -1.0_f32
            };
            let arc_stroke = Stroke::new((1.9 * s).clamp(1.3, 2.1), color);
            let r = 8.4 * s;
            let start = -std::f32::consts::FRAC_PI_2;
            let steps = 18usize;
            let pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let frac = i as f32 / steps as f32;
                    let ang = start + dir * frac * (std::f32::consts::TAU * 0.80);
                    center + vec2(ang.cos() * r, ang.sin() * r)
                })
                .collect();
            painter.add(egui::Shape::line(pts, arc_stroke));
            // Arrowhead at top of the circle.
            let tip = center + vec2(-dir * 1.4 * s, -r);
            let wing1 = tip + vec2(dir * 3.8 * s, -2.8 * s);
            let wing2 = tip + vec2(dir * 3.8 * s, 3.0 * s);
            painter.line_segment([tip, wing1], arc_stroke);
            painter.line_segment([tip, wing2], arc_stroke);
            painter.text(
                center + vec2(0.0, 0.5 * s),
                Align2::CENTER_CENTER,
                "10",
                FontId::proportional((8.6 * s).clamp(7.0, 10.5)),
                color,
            );
        }
        PipIcon::Play => {
            let pts = vec![p(8.5, 5.5), p(19.0, 12.0), p(8.5, 18.5)];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        PipIcon::Pause => {
            let r = (1.1 * s).max(1.0) as u8;
            painter.rect_filled(
                Rect::from_min_max(p(7.0, 5.5), p(10.4, 18.5)),
                CornerRadius::same(r),
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(p(13.6, 5.5), p(17.0, 18.5)),
                CornerRadius::same(r),
                color,
            );
        }
        PipIcon::Volume | PipIcon::Muted => {
            let cone = vec![
                p(4.0, 9.5),
                p(7.5, 9.5),
                p(12.0, 5.5),
                p(12.0, 18.5),
                p(7.5, 14.5),
                p(4.0, 14.5),
            ];
            painter.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));
            if matches!(icon, PipIcon::Volume) {
                for (rad, span) in [(3.6 * s, 0.65_f32), (6.5 * s, 0.85_f32)] {
                    let origin = p(12.5, 12.0);
                    let pts: Vec<Pos2> = (0..=8)
                        .map(|i| {
                            let a = -span + (span * 2.0) * (i as f32 / 8.0);
                            origin + vec2(a.cos() * rad, a.sin() * rad)
                        })
                        .collect();
                    painter.add(egui::Shape::line(pts, stroke));
                }
            } else {
                painter.line_segment([p(15.2, 9.0), p(20.2, 15.0)], stroke);
                painter.line_segment([p(20.2, 9.0), p(15.2, 15.0)], stroke);
            }
        }
        PipIcon::Captions => {
            let r = Rect::from_min_max(p(2.5, 5.0), p(21.5, 19.0));
            painter.rect_stroke(
                r,
                CornerRadius::same((2.5 * s).max(1.0) as u8),
                stroke,
                StrokeKind::Middle,
            );
            painter.text(
                center + vec2(0.0, 0.2 * s),
                Align2::CENTER_CENTER,
                "CC",
                FontId::proportional((8.2 * s).clamp(7.0, 10.5)),
                color,
            );
        }
    }
}

struct PipBtnSpec<'a> {
    size: Vec2,
    icon: PipIcon,
    icon_size: f32,
    label: &'a str,
    enabled: bool,
    base_bg: Color32,
    hover_bg: Color32,
    border: Option<Stroke>,
    radius: CornerRadius,
    pressed_state: Option<bool>,
    reduced_motion: bool,
}

fn pip_icon_button(ui: &mut Ui, id: egui::Id, spec: PipBtnSpec<'_>) -> Response {
    let sense = if spec.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(spec.size, sense);
    resp.widget_info(|| {
        if let Some(p) = spec.pressed_state {
            WidgetInfo::selected(egui::Role::Button, spec.enabled, p, spec.label)
        } else {
            WidgetInfo::labeled(egui::Role::Button, spec.enabled, spec.label)
        }
    });
    let hovered = spec.enabled && (resp.hovered() || resp.has_focus());
    let h = hover_anim(ui, id.with("hover"), hovered, spec.reduced_motion);
    let bg = lerp_color(spec.base_bg, spec.hover_bg, h);
    let press_scale = if spec.enabled && resp.is_pointer_button_down_on() {
        0.94
    } else {
        1.0
    };
    let draw_rect = Rect::from_center_size(rect.center(), rect.size() * press_scale);
    if bg.a() > 0 {
        ui.painter().rect_filled(draw_rect, spec.radius, bg);
    }
    if let Some(st) = spec.border {
        ui.painter()
            .rect_stroke(draw_rect, spec.radius, st, StrokeKind::Inside);
    }
    focus_ring(
        ui.painter(),
        rect,
        spec.radius,
        spec.enabled && resp.has_focus(),
    );
    let fg = if spec.enabled {
        Color32::WHITE
    } else {
        Color32::from_white_alpha(115)
    };
    paint_pip_icon(
        ui.painter(),
        spec.icon,
        draw_rect.center(),
        spec.icon_size,
        fg,
    );
    if spec.enabled {
        resp.on_hover_text(spec.label)
    } else {
        resp
    }
}

struct PipSliderSpec<'a> {
    fraction: f32,
    track_h: f32,
    hover_track_h: f32,
    thumb_d: f32,
    hover_thumb_d: f32,
    enabled: bool,
    label: &'a str,
    show_thumb: bool,
}

/// Custom rounded horizontal slider matching the PiP seek and volume bar styling.
fn pip_slider(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    spec: PipSliderSpec<'_>,
) -> (Response, Option<f32>) {
    let sense = if spec.enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, id, sense);
    let clamped = spec.fraction.clamp(0.0, 1.0);
    resp.widget_info(|| WidgetInfo::slider(spec.enabled, (clamped * 100.0) as f64, spec.label));
    let active = spec.enabled && (resp.hovered() || resp.dragged() || resp.has_focus());
    let th = if active {
        spec.hover_track_h
    } else {
        spec.track_h
    };
    let td = if active {
        spec.hover_thumb_d
    } else {
        spec.thumb_d
    };
    let pad = (spec.hover_thumb_d * 0.5).max(3.0);
    let track_l = rect.min.x + pad;
    let track_r = (rect.max.x - pad).max(track_l + 1.0);
    let track_w = track_r - track_l;
    let cy = rect.center().y;
    let full_track = Rect::from_min_max(pos2(track_l, cy - th * 0.5), pos2(track_r, cy + th * 0.5));
    let track_radius = CornerRadius::same((th * 0.5).ceil().max(1.0) as u8);
    let fill_x = track_l + track_w * clamped;
    ui.painter().rect_filled(
        full_track,
        track_radius,
        Color32::from_rgba_unmultiplied(255, 255, 255, if spec.enabled { 67 } else { 42 }),
    );
    if clamped > 0.0 && spec.enabled {
        let filled = Rect::from_min_max(full_track.min, pos2(fill_x, full_track.max.y));
        ui.painter()
            .rect_filled(filled, track_radius, Color32::from_rgb(0xF4, 0xF4, 0xF5));
    }
    if spec.show_thumb && spec.enabled {
        let thumb_center = pos2(fill_x, cy);
        ui.painter().circle_filled(
            thumb_center + vec2(0.0, 1.0),
            td * 0.5 + 0.5,
            Color32::from_black_alpha(120),
        );
        ui.painter()
            .circle_filled(thumb_center, td * 0.5, Color32::WHITE);
    }
    focus_ring(
        ui.painter(),
        full_track.expand2(vec2(3.0, 5.0)),
        CornerRadius::same(4),
        spec.enabled && resp.has_focus(),
    );
    let new_frac = if spec.enabled && (resp.clicked() || resp.dragged()) {
        resp.interact_pointer_pos()
            .map(|p| ((p.x - track_l) / track_w).clamp(0.0, 1.0))
    } else {
        None
    };
    (resp, new_frac)
}

/// Caption pill positioned at 12% bottom when controls are hidden, 17% when visible.
fn paint_pip_caption(ui: &Ui, rect: Rect, text: &str, font_scale: f32, controls_visible: bool) {
    if text.trim().is_empty() || rect.width() < 120.0 || rect.height() < 60.0 {
        return;
    }
    let bottom_frac = if controls_visible { 0.17 } else { 0.12 };
    let px = (rect.width() * 0.026 * font_scale.clamp(0.7, 1.6)).clamp(10.0, 20.0);
    let font = FontId::proportional(px);
    let max_w = (rect.width() * 0.84).max(80.0);
    let galley = ui
        .painter()
        .layout(text.to_owned(), font, Color32::WHITE, max_w);
    let pad = vec2(8.0, 3.0);
    let box_size = galley.size() + pad * 2.0;
    let bottom_y = rect.max.y - rect.height() * bottom_frac;
    let min = pos2(
        rect.center().x - box_size.x * 0.5,
        (bottom_y - box_size.y).max(rect.min.y + 8.0),
    );
    let bg = Rect::from_min_size(min, box_size);
    ui.painter().rect_filled(
        bg,
        CornerRadius::same(4),
        Color32::from_rgba_unmultiplied(0, 0, 0, 187),
    );
    ui.painter().galley(bg.min + pad, galley, Color32::WHITE);
}

/// D4B.1: PiP seek enablement. Finite/archived broadcasts seek normally;
/// an active broadcast seeks only with DVR support and reported seekable
/// ranges. Emitted targets are range-validated again in the app layer.
fn pip_can_seek(
    is_live: bool,
    dvr_enabled: bool,
    seekable: bool,
    duration: f64,
    has_seekable_ranges: bool,
) -> bool {
    seekable && duration > 1.0 && (!is_live || (dvr_enabled && has_seekable_ranges))
}

/// Paint the full FP4.5D.10 PiP viewport contents inside `ui`.
///
/// Returns `(video_px_size, want_minimize)`. Caller executes `Minimize` on the
/// PiP viewport context and applies emitted `UiAction`s to the single playback engine.
pub fn draw_pip_ui(
    ui: &mut Ui,
    pip_ctx: &egui::Context,
    state: &mut PipUiState,
    props: &PipRenderProps<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) -> ([i32; 2], bool) {
    let full_rect = ui.available_rect_before_wrap();
    let metrics = PipMetrics::for_size(full_rect.size());
    let bg_color = Color32::from_rgb(0x05, 0x05, 0x06);
    let mut video_px = [0i32; 2];
    let mut want_minimize = false;

    state.observe_volume(props.volume);

    // Track pointer & keyboard state before building widgets.
    let (
        now,
        hover_pos,
        pointer_left_evt,
        any_down,
        primary_pressed,
        tab_pressed,
        key_space,
        key_left,
        key_right,
        key_m,
        key_c,
    ) = pip_ctx.input(|i| {
        let no_mods = !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command;
        let left_evt = i.events.iter().any(|e| matches!(e, Event::PointerGone));
        (
            i.time,
            i.pointer.hover_pos(),
            left_evt,
            i.pointer.any_down(),
            i.pointer.primary_pressed(),
            i.key_pressed(Key::Tab),
            no_mods && i.key_pressed(Key::Space),
            no_mods && i.key_pressed(Key::ArrowLeft),
            no_mods && i.key_pressed(Key::ArrowRight),
            no_mods && i.key_pressed(Key::M),
            no_mods && i.key_pressed(Key::C),
        )
    });

    let pointer_inside = !pointer_left_evt && hover_pos.is_some_and(|p| full_rect.contains(p));
    if !any_down {
        state.gesture_active = false;
        state.seek_dragging = false;
        state.volume_dragging = false;
    }
    if pointer_left_evt && !state.gesture_active && !state.seek_dragging && !state.volume_dragging {
        state.keyboard_mode = false;
    }
    if tab_pressed {
        state.keyboard_mode = true;
    }
    if primary_pressed && !pointer_inside {
        state.keyboard_mode = false;
    }

    let can_seek = pip_can_seek(
        props.is_live,
        props.dvr_enabled,
        props.status.seekable,
        props.status.duration,
        !props.status.buffered_ranges.is_empty(),
    );

    // Keyboard shortcuts inside PiP (when no text input holds focus).
    if !pip_ctx.egui_wants_keyboard_input() {
        if key_space {
            acts.push(UiAction::TogglePause);
        }
        if key_left && can_seek {
            acts.push(UiAction::SeekRelative(-PIP_SEEK_STEP_SECS));
        }
        if key_right && can_seek {
            acts.push(UiAction::SeekRelative(PIP_SEEK_STEP_SECS));
        }
        if key_m {
            acts.extend(state.toggle_mute_actions(props.volume, props.status.muted));
        }
        if key_c && props.captions_available {
            acts.push(UiAction::SelectCaption(if props.captions_enabled {
                None
            } else {
                Some(0)
            }));
        }
    }

    // 1. Video stage filling the entire viewport (letterboxed to actual aspect ratio).
    ui.painter().rect_filled(full_rect, 0.0, bg_color);
    let (vw, vh) = if props.tex_id.is_some()
        && (props.status.width <= 0 || props.status.height <= 0)
        && let Some((rw, rh)) = props.retained_size
    {
        (rw, rh)
    } else {
        (props.status.width, props.status.height)
    };
    let draw_size = fit_aspect(full_rect.size(), vw, vh);
    let video_rect = Rect::from_center_size(full_rect.center(), draw_size);
    let ppp = pip_ctx.pixels_per_point();
    let px = [
        (draw_size.x * ppp).round() as i32,
        (draw_size.y * ppp).round() as i32,
    ];
    if px[0] > 0 && px[1] > 0 {
        video_px = px;
    }

    if let Some(id) = props.tex_id {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(id, video_rect, uv, Color32::WHITE);
    } else if let Some(vid) = props.active_video_id.filter(|v| crate::api::is_video_id(v))
        && !props.suppress_placeholder
    {
        let fallback_url;
        let url = match props.placeholder_url.filter(|u| !u.is_empty()) {
            Some(u) => u,
            None => {
                fallback_url = format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg");
                &fallback_url
            }
        };
        thumbs.paint(ui, video_rect, url, 0.0);
    }

    // 2. Always-visible subtle border (matches #ffffff21 in reference).
    let stage_resp = ui.allocate_rect(full_rect, Sense::click_and_drag());

    // 3. Enabled captions remain visible even when controls are hidden.
    let active_cue = if props.captions_enabled && !props.caption_cues.is_empty() {
        crate::api::active_caption(
            props.caption_cues,
            (props.status.time_pos.max(0.0) * 1000.0) as u64,
        )
    } else {
        None
    };

    // Determine immediate control visibility (zero inactivity timer).
    let controls_target = pointer_inside
        || state.gesture_active
        || state.seek_dragging
        || state.volume_dragging
        || state.keyboard_mode;
    let (alpha, animating, remaining_secs) =
        state.step_visibility(now, controls_target, props.reduced_motion);
    if animating {
        pip_ctx.request_repaint_after(Duration::from_secs_f32(remaining_secs.max(0.008)));
    }

    if let Some(cue) = active_cue {
        paint_pip_caption(
            ui,
            full_rect,
            &cue,
            props.sub_font_scale,
            alpha > 0.05 || controls_target,
        );
    }

    // 4. Edge/corner resize hit zones (always active even while controls are hidden).
    let mut resize_hovered = false;
    if let Some(pos) = hover_pos
        && let Some((dir, cursor)) = resize_hit_at(full_rect, pos)
    {
        let edge_id = ui.scope_id().with(("pip-resize", dir as u8));
        let edge_rect = match dir {
            ResizeDirection::NorthWest => {
                Rect::from_min_size(full_rect.min, vec2(PIP_CORNER_HIT, PIP_CORNER_HIT))
            }
            ResizeDirection::NorthEast => Rect::from_min_size(
                pos2(full_rect.max.x - PIP_CORNER_HIT, full_rect.min.y),
                vec2(PIP_CORNER_HIT, PIP_CORNER_HIT),
            ),
            ResizeDirection::SouthWest => Rect::from_min_size(
                pos2(full_rect.min.x, full_rect.max.y - PIP_CORNER_HIT),
                vec2(PIP_CORNER_HIT, PIP_CORNER_HIT),
            ),
            ResizeDirection::SouthEast => Rect::from_min_size(
                full_rect.max - vec2(PIP_CORNER_HIT, PIP_CORNER_HIT),
                vec2(PIP_CORNER_HIT, PIP_CORNER_HIT),
            ),
            ResizeDirection::North => Rect::from_min_max(
                pos2(full_rect.min.x + PIP_CORNER_HIT, full_rect.min.y),
                pos2(
                    full_rect.max.x - PIP_CORNER_HIT,
                    full_rect.min.y + PIP_EDGE_HIT,
                ),
            ),
            ResizeDirection::South => Rect::from_min_max(
                pos2(
                    full_rect.min.x + PIP_CORNER_HIT,
                    full_rect.max.y - PIP_EDGE_HIT,
                ),
                pos2(full_rect.max.x - PIP_CORNER_HIT, full_rect.max.y),
            ),
            ResizeDirection::West => Rect::from_min_max(
                pos2(full_rect.min.x, full_rect.min.y + PIP_CORNER_HIT),
                pos2(
                    full_rect.min.x + PIP_EDGE_HIT,
                    full_rect.max.y - PIP_CORNER_HIT,
                ),
            ),
            ResizeDirection::East => Rect::from_min_max(
                pos2(
                    full_rect.max.x - PIP_EDGE_HIT,
                    full_rect.min.y + PIP_CORNER_HIT,
                ),
                pos2(full_rect.max.x, full_rect.max.y - PIP_CORNER_HIT),
            ),
        };
        let edge_resp = ui.interact(edge_rect, edge_id, Sense::drag());
        pip_ctx.set_cursor_icon(cursor);
        resize_hovered = true;
        if edge_resp.drag_started_by(PointerButton::Primary) {
            state.gesture_active = true;
            pip_ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }

    // 5. Overlay controls (faded smoothly via `alpha`; completely absent when alpha == 0).
    if alpha > 0.001 {
        ui.set_style(pip_ctx.style_of(egui::Theme::Dark));
        ui.set_opacity(alpha);

        // Top & bottom subtle gradient shades (never dim the whole video).
        let top_shade_rect = Rect::from_min_max(
            full_rect.min,
            pos2(full_rect.max.x, full_rect.min.y + metrics.top_shade_h),
        );
        paint_vertical_gradient(
            ui.painter(),
            top_shade_rect,
            Color32::from_rgba_unmultiplied(5, 6, 8, 207),
            0.52,
            Color32::from_rgba_unmultiplied(5, 6, 8, 102),
            Color32::TRANSPARENT,
        );
        let bot_shade_rect = Rect::from_min_max(
            pos2(full_rect.min.x, full_rect.max.y - metrics.bottom_shade_h),
            full_rect.max,
        );
        paint_vertical_gradient(
            ui.painter(),
            bot_shade_rect,
            Color32::TRANSPARENT,
            0.55,
            Color32::from_rgba_unmultiplied(5, 6, 8, 153),
            Color32::from_rgba_unmultiplied(5, 6, 8, 229),
        );

        // --- TOP OVERLAY ---
        let top_row_h = metrics.win_btn;
        let top_y = full_rect.min.y + metrics.top_pad_y;
        let btns_w = metrics.win_btn * 3.0 + metrics.win_gap * 2.0;
        let title_x = full_rect.min.x + metrics.top_pad_l;
        let btns_x =
            (full_rect.max.x - metrics.top_pad_r - btns_w).max(title_x + metrics.icon_size);
        let drag_title_rect = Rect::from_min_max(
            pos2(title_x, top_y),
            pos2((btns_x - metrics.title_gap).max(title_x), top_y + top_row_h),
        );
        let drag_resp = ui.interact(
            drag_title_rect,
            ui.scope_id().with("pip-title-drag"),
            Sense::click_and_drag(),
        );
        if drag_resp.drag_started_by(PointerButton::Primary) {
            state.gesture_active = true;
            pip_ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        } else if drag_resp.double_clicked() {
            acts.push(UiAction::ReturnToWatch);
        }

        // Actual yt-rs application icon (19×19 px, 16×16 px compact).
        let icon_rect = Rect::from_center_size(
            pos2(
                drag_title_rect.min.x + metrics.icon_size * 0.5,
                drag_title_rect.center().y,
            ),
            vec2(metrics.icon_size, metrics.icon_size),
        );
        if let Some(icon_tex) = app_icon_texture(pip_ctx) {
            ui.painter().image(
                icon_tex.id(),
                icon_rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        // Truncated video title with subtle drop shadow.
        let text_left = icon_rect.max.x + metrics.title_gap;
        if drag_title_rect.max.x > text_left + 12.0 {
            let text_rect =
                Rect::from_min_max(pos2(text_left, drag_title_rect.min.y), drag_title_rect.max);
            let mut title_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(text_rect)
                    .layout(egui::Layout::left_to_right(Align::Center)),
            );
            title_ui.set_clip_rect(text_rect);
            let font = FontId::proportional(metrics.title_size);
            let mut job = egui::text::LayoutJob::single_section(
                props.title.to_owned(),
                egui::text::TextFormat {
                    font_id: font,
                    color: Color32::WHITE,
                    ..Default::default()
                },
            );
            job.wrap = egui::text::TextWrapping {
                max_width: text_rect.width().max(1.0),
                max_rows: 1,
                break_anywhere: false,
                overflow_character: Some('…'),
            };
            let galley = ui.painter().layout_job(job);
            let pos = pos2(
                text_rect.min.x,
                text_rect.center().y - galley.size().y * 0.5,
            );
            ui.painter().galley(
                pos + vec2(0.0, 1.0),
                galley.clone(),
                Color32::from_black_alpha(200),
            );
            ui.painter().galley(pos, galley, Color32::WHITE);
        }

        // Right-side window buttons: Minimize, Return to main player, Close.
        let win_rect = Rect::from_min_size(pos2(btns_x, top_y), vec2(btns_w, top_row_h));
        let mut win_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(win_rect)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        win_ui.spacing_mut().item_spacing = vec2(metrics.win_gap, 0.0);
        let win_r = CornerRadius::same(6);
        let hover_neutral = Color32::from_rgba_unmultiplied(255, 255, 255, 37);
        let hover_close = Color32::from_rgb(0xBC, 0x36, 0x45);
        if pip_icon_button(
            &mut win_ui,
            ui.scope_id().with("pip-min"),
            PipBtnSpec {
                size: vec2(metrics.win_btn, metrics.win_btn),
                icon: PipIcon::Minimize,
                icon_size: metrics.win_icon,
                label: "Minimize PiP",
                enabled: true,
                base_bg: Color32::TRANSPARENT,
                hover_bg: hover_neutral,
                border: None,
                radius: win_r,
                pressed_state: None,
                reduced_motion: props.reduced_motion,
            },
        )
        .clicked()
        {
            want_minimize = true;
        }
        if pip_icon_button(
            &mut win_ui,
            ui.scope_id().with("pip-return"),
            PipBtnSpec {
                size: vec2(metrics.win_btn, metrics.win_btn),
                icon: PipIcon::Return,
                icon_size: metrics.win_icon,
                label: "Return to main player",
                enabled: true,
                base_bg: Color32::TRANSPARENT,
                hover_bg: hover_neutral,
                border: None,
                radius: win_r,
                pressed_state: None,
                reduced_motion: props.reduced_motion,
            },
        )
        .clicked()
        {
            acts.push(UiAction::ReturnToWatch);
        }
        if pip_icon_button(
            &mut win_ui,
            ui.scope_id().with("pip-close"),
            PipBtnSpec {
                size: vec2(metrics.win_btn, metrics.win_btn),
                icon: PipIcon::Close,
                icon_size: metrics.win_icon,
                label: "Close PiP",
                enabled: true,
                base_bg: Color32::TRANSPARENT,
                hover_bg: hover_close,
                border: None,
                radius: win_r,
                pressed_state: None,
                reduced_motion: props.reduced_motion,
            },
        )
        .clicked()
        {
            acts.push(UiAction::TogglePip);
        }

        // --- CENTER TRANSPORT (Back 10s / Play-Pause / Forward 10s) ---
        let transport_w = metrics.skip_btn * 2.0 + metrics.play_btn + metrics.transport_gap * 2.0;
        let transport_h = metrics.play_btn;
        let transport_rect =
            Rect::from_center_size(full_rect.center(), vec2(transport_w, transport_h));
        let mut tr_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(transport_rect)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        tr_ui.spacing_mut().item_spacing = vec2(metrics.transport_gap, 0.0);
        let skip_bg = Color32::from_rgba_unmultiplied(18, 19, 22, 84);
        let skip_hover = Color32::from_rgba_unmultiplied(255, 255, 255, 37);
        let play_bg = Color32::from_rgba_unmultiplied(17, 19, 23, 146);
        let play_hover = Color32::from_rgba_unmultiplied(255, 255, 255, 69);
        let play_border = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24));
        if pip_icon_button(
            &mut tr_ui,
            ui.scope_id().with("pip-back-10"),
            PipBtnSpec {
                size: vec2(metrics.skip_btn, metrics.skip_btn),
                icon: PipIcon::SkipBack10,
                icon_size: metrics.skip_icon,
                label: "Back 10 seconds",
                enabled: can_seek,
                base_bg: skip_bg,
                hover_bg: skip_hover,
                border: None,
                radius: CornerRadius::same((metrics.skip_btn * 0.5).ceil() as u8),
                pressed_state: None,
                reduced_motion: props.reduced_motion,
            },
        )
        .clicked()
        {
            acts.push(UiAction::SeekRelative(-PIP_SEEK_STEP_SECS));
        }
        let is_paused = props.status.paused;
        if pip_icon_button(
            &mut tr_ui,
            ui.scope_id().with("pip-play"),
            PipBtnSpec {
                size: vec2(metrics.play_btn, metrics.play_btn),
                icon: if is_paused {
                    PipIcon::Play
                } else {
                    PipIcon::Pause
                },
                icon_size: metrics.play_icon,
                label: if is_paused { "Play" } else { "Pause" },
                enabled: true,
                base_bg: play_bg,
                hover_bg: play_hover,
                border: Some(play_border),
                radius: CornerRadius::same((metrics.play_btn * 0.5).ceil() as u8),
                pressed_state: None,
                reduced_motion: props.reduced_motion,
            },
        )
        .clicked()
        {
            acts.push(UiAction::TogglePause);
        }
        if pip_icon_button(
            &mut tr_ui,
            ui.scope_id().with("pip-fwd-10"),
            PipBtnSpec {
                size: vec2(metrics.skip_btn, metrics.skip_btn),
                icon: PipIcon::SkipForward10,
                icon_size: metrics.skip_icon,
                label: "Forward 10 seconds",
                enabled: can_seek,
                base_bg: skip_bg,
                hover_bg: skip_hover,
                border: None,
                radius: CornerRadius::same((metrics.skip_btn * 0.5).ceil() as u8),
                pressed_state: None,
                reduced_motion: props.reduced_motion,
            },
        )
        .clicked()
        {
            acts.push(UiAction::SeekRelative(PIP_SEEK_STEP_SECS));
        }

        // --- BOTTOM CONTROLS (Seek bar + Timestamp + Mute/Volume + Captions) ---
        let bot_l = full_rect.min.x + metrics.bottom_pad_x;
        let bot_r = (full_rect.max.x - metrics.bottom_pad_x).max(bot_l + 40.0);
        let row_h = metrics.bottom_btn;
        let seek_h = 18.0;
        let row_y = full_rect.max.y - metrics.bottom_pad_y - row_h;
        let seek_y = row_y - metrics.bottom_gap - seek_h;
        let seek_rect = Rect::from_min_max(pos2(bot_l, seek_y), pos2(bot_r, seek_y + seek_h));

        let seek_frac = if can_seek {
            (props.status.time_pos / props.status.duration).clamp(0.0, 1.0) as f32
        } else if props.is_live {
            1.0
        } else {
            0.0
        };
        let (seek_resp, seek_val) = pip_slider(
            ui,
            ui.scope_id().with("pip-seek"),
            seek_rect,
            PipSliderSpec {
                fraction: seek_frac,
                track_h: 3.0,
                hover_track_h: 4.0,
                thumb_d: 11.0,
                hover_thumb_d: 13.0,
                enabled: can_seek,
                label: "Seek",
                show_thumb: can_seek,
            },
        );
        if seek_resp.dragged() || seek_resp.is_pointer_button_down_on() {
            state.seek_dragging = true;
        }
        if let Some(frac) = seek_val {
            let target = f64::from(frac) * props.status.duration;
            if seek_resp.drag_stopped() || seek_resp.clicked() {
                acts.push(UiAction::Seek(target));
            } else {
                acts.push(UiAction::ScrubSeek(target));
            }
        } else if seek_resp.drag_stopped()
            && let Some(p) = seek_resp.interact_pointer_pos()
        {
            let pad = 6.5_f32;
            let frac = ((p.x - (seek_rect.min.x + pad)) / (seek_rect.width() - pad * 2.0).max(1.0))
                .clamp(0.0, 1.0);
            acts.push(UiAction::Seek(f64::from(frac) * props.status.duration));
        }

        // Bottom left timestamp / LIVE label.
        let time_text = if props.is_live {
            "LIVE".to_owned()
        } else {
            format!(
                "{} / {}",
                fmt_time(props.status.time_pos),
                fmt_time(props.status.duration)
            )
        };
        let time_font = FontId::monospace(metrics.time_size);
        let time_pos = pos2(bot_l, row_y + row_h * 0.5);
        if props.is_live {
            ui.painter().circle_filled(
                time_pos + vec2(4.0, 0.0),
                3.0,
                Color32::from_rgb(0xFF, 0x3B, 0x30),
            );
            ui.painter().text(
                time_pos + vec2(11.0, 0.0),
                Align2::LEFT_CENTER,
                &time_text,
                time_font,
                Color32::WHITE,
            );
        } else {
            ui.painter().text(
                time_pos + vec2(0.0, 1.0),
                Align2::LEFT_CENTER,
                &time_text,
                time_font.clone(),
                Color32::from_black_alpha(190),
            );
            ui.painter().text(
                time_pos,
                Align2::LEFT_CENTER,
                &time_text,
                time_font,
                Color32::WHITE,
            );
        }

        // Bottom right actions: Mute + Volume slider + Captions toggle.
        let has_slider = metrics.vol_slider_w >= 24.0;
        let actions_w = metrics.bottom_btn * 2.0
            + metrics.bottom_actions_gap
            + if has_slider {
                metrics.vol_group_gap + metrics.vol_slider_w
            } else {
                0.0
            };
        let act_x = (bot_r - actions_w).max(bot_l);
        let mut cur_x = act_x;
        let bot_r_rad = CornerRadius::same(6);
        let silent = props.status.muted || props.volume <= 0.0;
        let mute_rect = Rect::from_min_size(pos2(cur_x, row_y), vec2(metrics.bottom_btn, row_h));
        let mut mute_ui = ui.new_child(egui::UiBuilder::new().max_rect(mute_rect));
        if pip_icon_button(
            &mut mute_ui,
            ui.scope_id().with("pip-mute"),
            PipBtnSpec {
                size: vec2(metrics.bottom_btn, row_h),
                icon: if silent {
                    PipIcon::Muted
                } else {
                    PipIcon::Volume
                },
                icon_size: metrics.bottom_icon,
                label: if silent { "Unmute" } else { "Mute" },
                enabled: true,
                base_bg: Color32::TRANSPARENT,
                hover_bg: hover_neutral,
                border: None,
                radius: bot_r_rad,
                pressed_state: None,
                reduced_motion: props.reduced_motion,
            },
        )
        .clicked()
        {
            acts.extend(state.toggle_mute_actions(props.volume, props.status.muted));
        }
        cur_x += metrics.bottom_btn;

        if has_slider {
            cur_x += metrics.vol_group_gap;
            let vol_rect =
                Rect::from_min_size(pos2(cur_x, row_y), vec2(metrics.vol_slider_w, row_h));
            let vol_frac = if props.status.muted {
                0.0
            } else {
                (props.volume / 100.0).clamp(0.0, 1.0) as f32
            };
            let (vol_resp, vol_val) = pip_slider(
                ui,
                ui.scope_id().with("pip-volume"),
                vol_rect,
                PipSliderSpec {
                    fraction: vol_frac,
                    track_h: 3.0,
                    hover_track_h: 3.5,
                    thumb_d: 9.0,
                    hover_thumb_d: 10.5,
                    enabled: true,
                    label: "Volume",
                    show_thumb: true,
                },
            );
            if vol_resp.dragged() || vol_resp.is_pointer_button_down_on() {
                state.volume_dragging = true;
            }
            if let Some(frac) = vol_val {
                let next_vol = (f64::from(frac) * 100.0).clamp(0.0, 100.0);
                if next_vol > 0.0 {
                    state.last_nonzero_volume = next_vol;
                    if props.status.muted {
                        acts.push(UiAction::ToggleMute);
                    }
                }
                acts.push(UiAction::SetVolume(next_vol));
            }
            cur_x += metrics.vol_slider_w;
        }

        cur_x += metrics.bottom_actions_gap;
        let cc_rect = Rect::from_min_size(pos2(cur_x, row_y), vec2(metrics.bottom_btn, row_h));
        let mut cc_ui = ui.new_child(egui::UiBuilder::new().max_rect(cc_rect));
        let cc_bg = if props.captions_enabled && props.captions_available {
            Color32::from_rgba_unmultiplied(255, 255, 255, 48)
        } else {
            Color32::TRANSPARENT
        };
        if pip_icon_button(
            &mut cc_ui,
            ui.scope_id().with("pip-captions"),
            PipBtnSpec {
                size: vec2(metrics.bottom_btn, row_h),
                icon: PipIcon::Captions,
                icon_size: metrics.bottom_icon,
                label: if props.captions_available {
                    if props.captions_enabled {
                        "Hide captions"
                    } else {
                        "Show captions"
                    }
                } else {
                    "Captions unavailable"
                },
                enabled: props.captions_available,
                base_bg: cc_bg,
                hover_bg: hover_neutral,
                border: None,
                radius: bot_r_rad,
                pressed_state: Some(props.captions_enabled && props.captions_available),
                reduced_motion: props.reduced_motion,
            },
        )
        .clicked()
        {
            acts.push(UiAction::SelectCaption(if props.captions_enabled {
                None
            } else {
                Some(0)
            }));
        }
    }

    // 6. Subtle frame border (matching #ffffff21 in reference).
    ui.painter().rect_stroke(
        full_rect.shrink(0.5),
        CornerRadius::same(0),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 33)),
        StrokeKind::Inside,
    );

    // Background drag / click / double-click / scroll wheel on the video surface.
    if !resize_hovered {
        if stage_resp.drag_started_by(PointerButton::Primary) {
            state.gesture_active = true;
            pip_ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        } else if stage_resp.double_clicked() {
            acts.push(UiAction::ReturnToWatch);
        } else if stage_resp.clicked() {
            acts.push(UiAction::TogglePause);
        }
    }
    if props.scroll_wheel_volume && pointer_inside {
        let scroll_y = pip_ctx.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() >= 1.0 {
            let step = if scroll_y > 0.0 { 5.0 } else { -5.0 };
            let next_vol = (props.volume + step).clamp(0.0, 100.0);
            if next_vol > 0.0 {
                state.last_nonzero_volume = next_vol;
            }
            acts.push(UiAction::SetVolume(next_vol));
        }
    }

    (video_px, want_minimize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, RawInput};

    fn test_thumbs() -> (tokio::runtime::Runtime, ThumbCache) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        (rt, thumbs)
    }

    fn base_status() -> PlaybackStatus {
        PlaybackStatus {
            width: 1920,
            height: 1080,
            duration: 300.0,
            time_pos: 120.0,
            seekable: true,
            paused: false,
            muted: false,
            ..Default::default()
        }
    }

    fn collect_labels(
        out: &egui::FullOutput,
    ) -> std::collections::HashMap<String, egui::accesskit::Rect> {
        let mut map = std::collections::HashMap::new();
        if let Some(u) = &out.platform_output.accesskit_update {
            for (_, n) in &u.nodes {
                if let (Some(l), Some(b)) = (n.label(), n.bounds()) {
                    map.insert(l.to_owned(), b);
                }
            }
        }
        map
    }

    #[test]
    fn embeds_real_yt_rs_ico_png_frame() {
        let png =
            extract_ico_png(YT_RS_ICO, 48).expect("embedded 48x48 PNG missing from yt-rs.ico");
        let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .expect("embedded ICO PNG failed to decode");
        assert!(img.width() >= 19 && img.height() >= 19);
        assert!(decode_app_icon().is_some());
    }

    #[test]
    fn immediate_fade_enter_and_leave_without_inactivity_timer() {
        let mut st = PipUiState::default();
        // Start hidden.
        let (a0, anim0, _) = st.step_visibility(0.0, false, false);
        assert_eq!(a0, 0.0);
        assert!(!anim0);

        // Cursor enters -> smoothly ramps up over 150 ms.
        let (a1, anim1, _) = st.step_visibility(0.075, true, false);
        assert!(
            (a1 - 0.5).abs() < 0.01,
            "expected ~0.5 mid fade-in, got {a1}"
        );
        assert!(anim1);
        let (a2, anim2, _) = st.step_visibility(0.15, true, false);
        assert_eq!(a2, 1.0);
        assert!(!anim2);

        // Cursor leaves -> IMMEDIATELY starts fading out (no timer delay!).
        let (a3, anim3, _) = st.step_visibility(0.20, false, false);
        assert!(
            a3 < 1.0 && a3 > 0.5,
            "leave must begin fading immediately: {a3}"
        );
        assert!(anim3);
        let (a4, anim4, _) = st.step_visibility(0.35, false, false);
        assert_eq!(a4, 0.0);
        assert!(!anim4);

        // Reduced motion snaps instantaneously.
        let (r1, ra1, _) = st.step_visibility(1.0, true, true);
        assert_eq!((r1, ra1), (1.0, false));
        let (r2, ra2, _) = st.step_visibility(1.01, false, true);
        assert_eq!((r2, ra2), (0.0, false));
    }

    #[test]
    fn volume_mute_restores_previous_nonzero_volume() {
        let mut st = PipUiState::default();
        st.observe_volume(62.0);
        // Normal mute preserves volume via ToggleMute.
        assert_eq!(
            st.toggle_mute_actions(62.0, false),
            vec![UiAction::ToggleMute]
        );
        // Unmuting while muted with non-zero volume just unmutes.
        assert_eq!(
            st.toggle_mute_actions(62.0, true),
            vec![UiAction::ToggleMute]
        );
        // Unmuting from zero volume restores saved non-zero volume (62.0).
        assert_eq!(
            st.toggle_mute_actions(0.0, false),
            vec![UiAction::SetVolume(62.0)]
        );
        assert_eq!(
            st.toggle_mute_actions(0.0, true),
            vec![UiAction::SetVolume(62.0), UiAction::ToggleMute]
        );
    }

    #[test]
    fn aspect_ratio_locking_and_compact_metrics_scale_without_overlap() {
        assert!((pip_aspect_ratio(1920, 1080) - 16.0 / 9.0).abs() < 0.001);
        assert!((pip_aspect_ratio(1080, 1920) - 9.0 / 16.0).abs() < 0.001);
        assert!((pip_aspect_ratio(0, 0) - 16.0 / 9.0).abs() < 0.001);

        let fixed_w = enforce_pip_aspect(vec2(480.0, 270.0), vec2(640.0, 270.0), 16.0 / 9.0, 260.0)
            .expect("expected height adjustment");
        assert_eq!(fixed_w, vec2(640.0, 360.0));

        let fixed_h = enforce_pip_aspect(vec2(480.0, 270.0), vec2(480.0, 360.0), 16.0 / 9.0, 260.0)
            .expect("expected width adjustment");
        assert_eq!(fixed_h, vec2(640.0, 360.0));

        // Already locked -> no redundant command.
        assert!(
            enforce_pip_aspect(vec2(480.0, 270.0), vec2(640.0, 360.0), 16.0 / 9.0, 260.0).is_none()
        );

        // Native WM_SIZING clamp locks all 8 edges/corners for 16:9, 9:16, and 4:3 videos.
        for ratio in [16.0_f32 / 9.0, 9.0 / 16.0, 4.0 / 3.0] {
            for edge in 1..=8 {
                let r = clamp_sizing_rect(edge, [100, 100, 620, 480], ratio, 260);
                let rw = (r[2] - r[0]) as f32;
                let rh = (r[3] - r[1]) as f32;
                assert!(rw >= 260.0, "edge {edge} ratio {ratio}: width {rw} < 260");
                assert!(
                    (rw / rh - ratio).abs() < 0.02,
                    "edge {edge} expected ratio {ratio}, got {} ({rw}x{rh})",
                    rw / rh
                );
            }
        }
        // Opposite corners stay anchored during diagonal resize.
        let tl = clamp_sizing_rect(4, [100, 100, 620, 480], 16.0 / 9.0, 260);
        assert_eq!((tl[2], tl[3]), (620, 480));
        let br = clamp_sizing_rect(8, [100, 100, 620, 480], 16.0 / 9.0, 260);
        assert_eq!((br[0], br[1]), (100, 100));

        let reg = PipMetrics::for_size(vec2(720.0, 405.0));
        assert!(!reg.compact);
        assert_eq!(reg.icon_size, 19.0);
        assert_eq!(reg.win_btn, 28.0);
        assert_eq!(reg.skip_btn, 40.0);
        assert_eq!(reg.play_btn, 48.0);
        assert_eq!(reg.transport_gap, 15.0);
        assert_eq!(reg.vol_slider_w, 72.0);

        let cmp = PipMetrics::for_size(vec2(360.0, 202.0));
        assert!(cmp.compact);
        assert_eq!(cmp.icon_size, 16.0);
        assert_eq!(cmp.win_btn, 24.0);
        assert_eq!(cmp.skip_btn, 33.0);
        assert_eq!(cmp.play_btn, 39.0);
        assert_eq!(cmp.transport_gap, 7.0);
        assert!(cmp.vol_slider_w <= 50.0);
    }

    #[test]
    fn resize_hit_zones_cover_all_eight_edges_and_corners() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 270.0));
        assert_eq!(
            resize_hit_at(r, pos2(2.0, 2.0)).map(|x| x.0),
            Some(ResizeDirection::NorthWest)
        );
        assert_eq!(
            resize_hit_at(r, pos2(478.0, 2.0)).map(|x| x.0),
            Some(ResizeDirection::NorthEast)
        );
        assert_eq!(
            resize_hit_at(r, pos2(2.0, 268.0)).map(|x| x.0),
            Some(ResizeDirection::SouthWest)
        );
        assert_eq!(
            resize_hit_at(r, pos2(478.0, 268.0)).map(|x| x.0),
            Some(ResizeDirection::SouthEast)
        );
        assert_eq!(
            resize_hit_at(r, pos2(240.0, 2.0)).map(|x| x.0),
            Some(ResizeDirection::North)
        );
        assert_eq!(
            resize_hit_at(r, pos2(240.0, 268.0)).map(|x| x.0),
            Some(ResizeDirection::South)
        );
        assert_eq!(
            resize_hit_at(r, pos2(2.0, 135.0)).map(|x| x.0),
            Some(ResizeDirection::West)
        );
        assert_eq!(
            resize_hit_at(r, pos2(478.0, 135.0)).map(|x| x.0),
            Some(ResizeDirection::East)
        );
        assert!(resize_hit_at(r, pos2(240.0, 135.0)).is_none());
    }

    #[test]
    fn pip_controls_emit_actions_stay_non_overlapping_and_hide_on_leave() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (_rt, mut thumbs) = test_thumbs();
        let mut st = PipUiState::default();
        let status = base_status();
        let props = PipRenderProps {
            title: "A Very Long Video Title That Must Truncate Cleanly With An Ellipsis",
            active_video_id: None,
            placeholder_url: None,
            tex_id: None,
            retained_size: None,
            status: &status,
            is_live: false,
            dvr_enabled: false,
            volume: 80.0,
            captions_available: true,
            captions_enabled: false,
            caption_cues: &[],
            sub_font_scale: 1.0,
            reduced_motion: true,
            scroll_wheel_volume: true,
            suppress_placeholder: true,
        };
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(640.0, 360.0));
        let mut run = |t: f64, events: Vec<Event>, acts: &mut Vec<UiAction>| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(bounds),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = draw_pip_ui(ui, &ctx, &mut st, &props, &mut thumbs, acts);
                },
            );
            out.textures_delta.clear();
            collect_labels(&out)
        };

        let mut acts = Vec::new();
        // Hidden initially before hover.
        let hidden = run(0.0, vec![], &mut acts);
        assert!(!hidden.contains_key("Pause"));

        // Pointer enters -> controls appear immediately (reduced_motion=true).
        let _ = run(
            0.1,
            vec![Event::PointerMoved(pos2(320.0, 180.0))],
            &mut acts,
        );
        let vis = run(
            0.12,
            vec![Event::PointerMoved(pos2(320.0, 180.0))],
            &mut acts,
        );
        for key in [
            "Minimize PiP",
            "Return to main player",
            "Close PiP",
            "Back 10 seconds",
            "Pause",
            "Forward 10 seconds",
            "Seek",
            "Mute",
            "Volume",
            "Show captions",
        ] {
            assert!(vis.contains_key(key), "missing PiP control {key}: {vis:?}");
        }
        // Verify no excluded controls exist.
        assert!(!vis.contains_key("Pin"));
        assert!(!vis.contains_key("More"));
        assert!(!vis.contains_key("Reset"));

        // Verify top-right buttons don't overlap.
        assert!(vis["Minimize PiP"].x1 <= vis["Return to main player"].x0);
        assert!(vis["Return to main player"].x1 <= vis["Close PiP"].x0);
        // Verify center transport buttons don't overlap.
        assert!(vis["Back 10 seconds"].x1 <= vis["Pause"].x0);
        assert!(vis["Pause"].x1 <= vis["Forward 10 seconds"].x0);
        // Verify bottom-right buttons don't overlap.
        assert!(vis["Mute"].x1 <= vis["Volume"].x0);
        assert!(vis["Volume"].x1 <= vis["Show captions"].x0);

        // Moving pointer directly onto a button keeps controls visible (no flicker).
        let fwd = vis["Forward 10 seconds"];
        let fwd_c = pos2(
            (fwd.x0 + fwd.x1) as f32 * 0.5,
            (fwd.y0 + fwd.y1) as f32 * 0.5,
        );
        let over_btn = run(0.15, vec![Event::PointerMoved(fwd_c)], &mut acts);
        assert!(over_btn.contains_key("Forward 10 seconds"));

        // Click Forward 10s.
        let _ = run(
            0.16,
            vec![Event::PointerButton {
                pos: fwd_c,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            &mut acts,
        );
        let _ = run(
            0.18,
            vec![Event::PointerButton {
                pos: fwd_c,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            &mut acts,
        );
        assert!(acts.contains(&UiAction::SeekRelative(10.0)), "{acts:?}");

        // Pointer leaves -> controls hide immediately.
        let left = run(0.20, vec![Event::PointerGone], &mut acts);
        assert!(
            !left.contains_key("Pause"),
            "controls must hide on PointerGone"
        );
    }

    #[test]
    fn pip_can_seek_reflects_broadcast_kind_and_dvr_ranges() {
        // Finite/archived: seekable whenever mpv says so.
        assert!(pip_can_seek(false, false, true, 1344.0, false));
        assert!(!pip_can_seek(false, false, false, 1344.0, true));
        assert!(!pip_can_seek(false, false, true, 1.0, true));
        // Active live without DVR: never seekable.
        assert!(!pip_can_seek(true, false, true, 3600.0, true));
        // Active DVR live: seekable only with reported seekable ranges.
        assert!(pip_can_seek(true, true, true, 3600.0, true));
        assert!(!pip_can_seek(true, true, true, 3600.0, false));
        assert!(!pip_can_seek(true, true, false, 3600.0, true));
    }

    #[test]
    fn pip_respects_live_unseekable_and_unavailable_captions() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (_rt, mut thumbs) = test_thumbs();
        let mut st = PipUiState::default();
        let live_status = PlaybackStatus {
            width: 1920,
            height: 1080,
            duration: 0.0,
            time_pos: 10.0,
            seekable: false,
            paused: false,
            muted: false,
            ..Default::default()
        };
        let props = PipRenderProps {
            title: "Live Stream",
            active_video_id: None,
            placeholder_url: None,
            tex_id: None,
            retained_size: None,
            status: &live_status,
            is_live: true,
            dvr_enabled: false,
            volume: 50.0,
            captions_available: false,
            captions_enabled: false,
            caption_cues: &[],
            sub_font_scale: 1.0,
            reduced_motion: true,
            scroll_wheel_volume: false,
            suppress_placeholder: true,
        };
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 225.0));
        let mut acts = Vec::new();
        let mut out1 = ctx.run_ui(
            RawInput {
                screen_rect: Some(bounds),
                time: Some(0.0),
                events: vec![Event::PointerMoved(pos2(200.0, 110.0))],
                ..Default::default()
            },
            |ui| {
                let _ = draw_pip_ui(ui, &ctx, &mut st, &props, &mut thumbs, &mut acts);
            },
        );
        out1.textures_delta.clear();
        // Press ArrowLeft/ArrowRight/C on live stream with no captions -> must emit nothing!
        let mut out2 = ctx.run_ui(
            RawInput {
                screen_rect: Some(bounds),
                time: Some(0.05),
                events: vec![
                    Event::PointerMoved(pos2(200.0, 110.0)),
                    Event::Key {
                        key: Key::ArrowLeft,
                        physical_key: Some(Key::ArrowLeft),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::ArrowRight,
                        physical_key: Some(Key::ArrowRight),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::C,
                        physical_key: Some(Key::C),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                let _ = draw_pip_ui(ui, &ctx, &mut st, &props, &mut thumbs, &mut acts);
            },
        );
        out2.textures_delta.clear();
        assert!(
            acts.is_empty(),
            "live/no-cc must guard seek & captions: {acts:?}"
        );
    }

    #[test]
    fn pip_keeps_controls_visible_during_active_slider_drag() {
        let mut st = PipUiState::default();
        st.step_visibility(0.0, true, true);
        st.seek_dragging = true;
        // Pointer leaves while seek slider is dragging -> visibility holds at 1.0.
        let pointer_inside = false;
        let visible = pointer_inside || st.gesture_active || st.seek_dragging || st.volume_dragging;
        let (alpha, _, _) = st.step_visibility(0.1, visible, false);
        assert_eq!(alpha, 1.0);
        // Once released, fade begins immediately.
        st.seek_dragging = false;
        let (after, animating, _) = st.step_visibility(0.175, false, false);
        assert!((after - 0.5).abs() < 0.01);
        assert!(animating);
    }

    #[test]
    fn pip_captions_stay_visible_when_controls_hidden_and_lift_when_visible() {
        let ctx = egui::Context::default();
        let (_rt, mut thumbs) = test_thumbs();
        let mut st = PipUiState::default();
        let cues = vec![CaptionCue {
            start_ms: 0,
            end_ms: 10_000,
            text: "Hello PiP".into(),
        }];
        let status = base_status();
        let status = PlaybackStatus {
            time_pos: 1.0,
            ..status
        };
        let props = PipRenderProps {
            title: "Caption Video",
            active_video_id: None,
            placeholder_url: None,
            tex_id: None,
            retained_size: None,
            status: &status,
            is_live: false,
            dvr_enabled: false,
            volume: 80.0,
            captions_available: true,
            captions_enabled: true,
            caption_cues: &cues,
            sub_font_scale: 1.0,
            reduced_motion: true,
            scroll_wheel_volume: false,
            suppress_placeholder: true,
        };
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(640.0, 360.0));
        let find_cap_y = |out: &egui::FullOutput| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == "Hello PiP" => Some(t.pos.y),
                _ => None,
            })
        };
        let mut acts = Vec::new();
        let mut out_hidden = ctx.run_ui(
            RawInput {
                screen_rect: Some(bounds),
                time: Some(0.0),
                ..Default::default()
            },
            |ui| {
                let _ = draw_pip_ui(ui, &ctx, &mut st, &props, &mut thumbs, &mut acts);
            },
        );
        out_hidden.textures_delta.clear();
        let y_hidden = find_cap_y(&out_hidden).expect("caption must render when controls hidden");

        let mut out_vis = ctx.run_ui(
            RawInput {
                screen_rect: Some(bounds),
                time: Some(0.1),
                events: vec![Event::PointerMoved(pos2(320.0, 180.0))],
                ..Default::default()
            },
            |ui| {
                let _ = draw_pip_ui(ui, &ctx, &mut st, &props, &mut thumbs, &mut acts);
            },
        );
        out_vis.textures_delta.clear();
        let y_vis = find_cap_y(&out_vis).expect("caption must render when controls visible");
        assert!(
            y_vis < y_hidden,
            "captions should lift above bottom controls (hidden={y_hidden}, visible={y_vis})"
        );
    }
}
