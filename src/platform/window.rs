#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl MonitorRect {
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn intersection_area(self, x: f32, y: f32, w: f32, h: f32) -> f32 {
        let ix = (self.right().min(x + w) - self.x.max(x)).max(0.0);
        let iy = (self.bottom().min(y + h) - self.y.max(y)).max(0.0);
        ix * iy
    }
}

/// Clamps window coordinates and dimensions to visible monitor work areas so windows restored
/// after unplugging a monitor or changing DPI never land off-screen.
pub fn clamp_rect_to_monitors(
    x: Option<f32>,
    y: Option<f32>,
    w: f32,
    h: f32,
    min_w: f32,
    min_h: f32,
    monitors: &[MonitorRect],
) -> (Option<f32>, Option<f32>, f32, f32) {
    let mut cw = if w.is_finite() { w.max(min_w) } else { min_w };
    let mut ch = if h.is_finite() { h.max(min_h) } else { min_h };
    if monitors.is_empty() {
        return (x, y, cw, ch);
    }
    let (Some(px), Some(py)) = (x, y) else {
        let primary = monitors[0];
        cw = cw.min(primary.w.max(min_w));
        ch = ch.min(primary.h.max(min_h));
        return (None, None, cw, ch);
    };
    if !px.is_finite() || !py.is_finite() {
        return (None, None, cw, ch);
    }

    // Pick monitor with largest overlap; if completely off-screen, snap to primary monitor.
    let target = monitors
        .iter()
        .copied()
        .max_by(|a, b| {
            a.intersection_area(px, py, cw, ch)
                .total_cmp(&b.intersection_area(px, py, cw, ch))
        })
        .unwrap_or(monitors[0]);

    let has_visible_overlap = target.intersection_area(px, py, cw, ch) >= 64.0 * 64.0;
    let m = if has_visible_overlap {
        target
    } else {
        monitors[0]
    };

    cw = cw.min(m.w.max(min_w));
    ch = ch.min(m.h.max(min_h));
    let max_x = (m.right() - cw).max(m.x);
    let max_y = (m.bottom() - ch).max(m.y);
    let cx = if has_visible_overlap {
        px.clamp(m.x, max_x)
    } else {
        (m.x + (m.w - cw) * 0.5).clamp(m.x, max_x)
    };
    let cy = if has_visible_overlap {
        py.clamp(m.y, max_y)
    } else {
        (m.y + (m.h - ch) * 0.5).clamp(m.y, max_y)
    };
    (Some(cx), Some(cy), cw, ch)
}

/// Enumerates active monitor work areas (logical-equivalent DIP coordinates where available).
pub fn visible_monitors() -> Vec<MonitorRect> {
    #[cfg(windows)]
    {
        win_mon::enumerate()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
mod win_mon {
    use std::ffi::c_void;
    use std::ptr::null;

    use super::MonitorRect;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        flags: u32,
    }

    const MONITORINFOF_PRIMARY: u32 = 1;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayMonitors(
            hdc: *mut c_void,
            clip: *const Rect,
            cb: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut Rect, isize) -> i32,
            data: isize,
        ) -> i32;
        fn GetMonitorInfoW(hmon: *mut c_void, info: *mut MonitorInfo) -> i32;
    }

    unsafe extern "system" fn enum_cb(
        hmon: *mut c_void,
        _hdc: *mut c_void,
        _rect: *mut Rect,
        data: isize,
    ) -> i32 {
        let mut info = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            rc_monitor: Rect::default(),
            rc_work: Rect::default(),
            flags: 0,
        };
        // SAFETY: `hmon` is provided by Win32; `info.cb_size` is initialized; `data` points to `Vec<(bool, MonitorRect)>`.
        unsafe {
            if GetMonitorInfoW(hmon, &raw mut info) != 0 {
                let list = &mut *(data as *mut Vec<(bool, MonitorRect)>);
                let r = info.rc_work;
                let w = (r.right - r.left) as f32;
                let h = (r.bottom - r.top) as f32;
                if w > 100.0 && h > 100.0 {
                    list.push((
                        (info.flags & MONITORINFOF_PRIMARY) != 0,
                        MonitorRect {
                            x: r.left as f32,
                            y: r.top as f32,
                            w,
                            h,
                        },
                    ));
                }
            }
        }
        1
    }

    pub fn enumerate() -> Vec<MonitorRect> {
        let mut list: Vec<(bool, MonitorRect)> = Vec::new();
        // SAFETY: Passes pointer to stack `list` valid for synchronous `EnumDisplayMonitors`.
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                null(),
                enum_cb,
                (&raw mut list) as isize,
            );
        }
        // Place primary monitor first so fallback snapping always targets primary display.
        list.sort_by_key(|(primary, _)| !*primary);
        list.into_iter().map(|(_, rect)| rect).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_disconnected_monitor_window_back_to_primary() {
        let primary = MonitorRect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1040.0,
        };
        let (x, y, w, h) = clamp_rect_to_monitors(
            Some(2500.0),
            Some(100.0),
            1200.0,
            720.0,
            480.0,
            360.0,
            &[primary],
        );
        assert!(x.is_some_and(|v| (0.0..=720.0).contains(&v)));
        assert!(y.is_some_and(|v| (0.0..=320.0).contains(&v)));
        assert_eq!(w, 1200.0);
        assert_eq!(h, 720.0);
    }

    #[test]
    fn preserves_valid_secondary_monitor_position() {
        let mons = [
            MonitorRect {
                x: 0.0,
                y: 0.0,
                w: 1920.0,
                h: 1040.0,
            },
            MonitorRect {
                x: 1920.0,
                y: 0.0,
                w: 1920.0,
                h: 1040.0,
            },
        ];
        let (x, y, w, h) =
            clamp_rect_to_monitors(Some(2100.0), Some(120.0), 800.0, 450.0, 320.0, 180.0, &mons);
        assert_eq!(x, Some(2100.0));
        assert_eq!(y, Some(120.0));
        assert_eq!(w, 800.0);
        assert_eq!(h, 450.0);
    }
}
