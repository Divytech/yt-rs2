use crate::platform::events::{GlobalHotkeySpec, MediaSnapshot};

#[derive(Debug, Clone)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum ShellCommand {
    SetTrayEnabled(bool),
    SetSmtcEnabled(bool),
    UpdateMedia(MediaSnapshot),
    ShowNotification {
        title: String,
        body: String,
        route: String,
    },
    SetGlobalHotkeys(Vec<GlobalHotkeySpec>),
    Shutdown,
}

pub(crate) const TASKBAR_NO_PROGRESS: u32 = 0x0;
pub(crate) const TASKBAR_INDETERMINATE: u32 = 0x1;
pub(crate) const TASKBAR_NORMAL: u32 = 0x2;
pub(crate) const TASKBAR_PAUSED: u32 = 0x8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TaskbarState {
    pub state: u32,
    pub permille: u64,
}

impl Default for TaskbarState {
    fn default() -> Self {
        Self {
            state: TASKBAR_NO_PROGRESS,
            permille: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TaskbarSyncPlan {
    pub apply_state: bool,
    pub apply_value: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn compute_taskbar_state(enabled: bool, snap: &MediaSnapshot) -> TaskbarState {
    if !enabled || !snap.has_media || snap.private_mode {
        TaskbarState {
            state: TASKBAR_NO_PROGRESS,
            permille: 0,
        }
    } else if snap.loading {
        TaskbarState {
            state: TASKBAR_INDETERMINATE,
            permille: 0,
        }
    } else if snap.ended {
        // Genuine completion clears the indicator (TBPF_NOPROGRESS: "dismiss the progress
        // bar when the operation is complete"). The keep-open core-paused flag must not
        // be surfaced as a full yellow paused bar at 1000 permille.
        TaskbarState {
            state: TASKBAR_NO_PROGRESS,
            permille: 0,
        }
    } else if snap.duration_secs.is_finite()
        && snap.position_secs.is_finite()
        && snap.duration_secs > 1.0
        && !snap.is_live
    {
        let frac = (snap.position_secs / snap.duration_secs).clamp(0.0, 1.0);
        let permille = (frac * 1000.0).round() as u64;
        let state = if snap.paused {
            TASKBAR_PAUSED
        } else {
            TASKBAR_NORMAL
        };
        TaskbarState { state, permille }
    } else {
        TaskbarState {
            state: TASKBAR_NO_PROGRESS,
            permille: 0,
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn is_main_app_window_title(title: &str) -> bool {
    !title.starts_with("PiP —")
        && (title == "yt-rs" || title.starts_with("yt-rs ") || title.ends_with("— yt-rs"))
}

/// Notification delivery backend. Microsoft documents (`Shell_NotifyIconW` remarks)
/// that on Windows 11 legacy tray balloons surface only as transient banner
/// notifications that "will not be displayed in the Notification Center", while
/// toast notifications sent through `ToastNotificationManager` with a registered
/// AUMID behave as regular platform toasts (banner + retained Notification Center
/// entry). WIN-DESKTOP-003.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotificationBackend {
    /// WinRT toast attributed to the app's AUMID: visible banner and retained in the
    /// Windows Notification Center until the user dismisses it.
    WinRtToast,
    /// Legacy `Shell_NotifyIcon` balloon: transient banner on Windows 11, never
    /// retained in the Notification Center. Kept as the fallback path.
    TrayBalloon,
    None,
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn pick_notification_backend(
    toast_ready: bool,
    tray_ready: bool,
) -> NotificationBackend {
    match (toast_ready, tray_ready) {
        (true, _) => NotificationBackend::WinRtToast,
        (false, true) => NotificationBackend::TrayBalloon,
        (false, false) => NotificationBackend::None,
    }
}

/// Session-level health of the WinRT toast pipeline. A failed `IToastNotifier::Show`
/// (HRESULT < 0) permanently downgrades delivery to the legacy balloon for this
/// session, mirroring the taskbar tracker's HRESULT-checked applied-state cache.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Default)]
pub(crate) struct ToastHealth {
    broken: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl ToastHealth {
    pub fn usable(&self) -> bool {
        !self.broken
    }

    pub fn record_result(&mut self, ok: bool) {
        if !ok {
            self.broken = true;
        }
    }
}

/// Builds the adaptive toast payload (`ToastGeneric` binding, one heading and one
/// body line) with XML-safe text: `&`, `<`, `>` are escaped and control characters
/// that XML 1.0 forbids are stripped, so any user-visible error message loads.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn toast_notification_xml(title: &str, body: &str) -> String {
    fn escape_into(dst: &mut String, s: &str) {
        for ch in s.chars() {
            match ch {
                '&' => dst.push_str("&amp;"),
                '<' => dst.push_str("&lt;"),
                '>' => dst.push_str("&gt;"),
                '\t' | '\n' | '\r' => dst.push(ch),
                c if (c as u32) < 0x20 => {}
                c => dst.push(c),
            }
        }
    }
    let mut xml = String::with_capacity(96 + title.len() + body.len());
    xml.push_str("<toast><visual><binding template=\"ToastGeneric\"><text>");
    escape_into(&mut xml, title);
    xml.push_str("</text><text>");
    escape_into(&mut xml, body);
    xml.push_str("</text></binding></visual></toast>");
    xml
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TaskbarProgressTracker {
    button_ready: bool,
    desired: TaskbarState,
    applied: Option<TaskbarState>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl TaskbarProgressTracker {
    pub fn new(button_ready: bool) -> Self {
        Self {
            button_ready,
            desired: TaskbarState::default(),
            applied: None,
        }
    }

    pub fn is_button_ready(&self) -> bool {
        self.button_ready
    }

    pub fn on_button_created(&mut self) {
        self.button_ready = true;
        // Taskbar button creation / Explorer restart drops previous shell state; force re-sync.
        self.applied = None;
    }

    pub fn set_desired(&mut self, desired: TaskbarState) {
        self.desired = desired;
    }

    pub fn desired(&self) -> TaskbarState {
        self.desired
    }

    pub fn plan_sync(&self) -> Option<TaskbarSyncPlan> {
        if !self.button_ready {
            return None;
        }
        let apply_state = self.applied.is_none_or(|p| p.state != self.desired.state);
        let needs_value = matches!(self.desired.state, TASKBAR_NORMAL | TASKBAR_PAUSED);
        let value_changed = self
            .applied
            .is_none_or(|p| p.permille != self.desired.permille);
        let apply_value = needs_value && (apply_state || value_changed);
        if !apply_state && !apply_value {
            return None;
        }
        Some(TaskbarSyncPlan {
            apply_state,
            apply_value,
        })
    }

    pub fn record_result(&mut self, state_ok: bool, value_ok: bool) {
        if !state_ok {
            self.applied = None;
        } else if matches!(self.desired.state, TASKBAR_NORMAL | TASKBAR_PAUSED) && !value_ok {
            self.applied = Some(TaskbarState {
                state: self.desired.state,
                permille: u64::MAX,
            });
        } else {
            self.applied = Some(self.desired);
        }
    }
}

/// Logical hit-test regions synced from the unified main-window header (`(0, 0)` client origin).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MainChromeHitMap {
    pub fullscreen: bool,
    pub active: bool,
    pub drag_rects: [Option<[f32; 4]>; 4],
    pub max_btn_rect: Option<[f32; 4]>,
    pub header_height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeHit {
    Client,
    Caption,
    MaxButton,
}

fn rect_contains(rect: [f32; 4], x: f32, y: f32) -> bool {
    x >= rect[0] && x <= rect[2] && y >= rect[1] && y <= rect[3]
}

/// Resolves whether a logical client-space point inside the unified header hits
/// the maximize button (for Windows 11 Snap Layouts), a draggable region, or client UI.
pub fn resolve_header_hit(lx: f32, ly: f32, map: &MainChromeHitMap) -> ChromeHit {
    if !map.active || map.fullscreen || ly < 0.0 || ly > map.header_height {
        return ChromeHit::Client;
    }
    if map.max_btn_rect.is_some_and(|r| rect_contains(r, lx, ly)) {
        return ChromeHit::MaxButton;
    }
    if map
        .drag_rects
        .iter()
        .flatten()
        .any(|&r| rect_contains(r, lx, ly))
    {
        return ChromeHit::Caption;
    }
    ChromeHit::Client
}

/// Resolves Windows resize-border `HT*` hit-test codes for all 8 edges and corners.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn resolve_border_hit(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    border_px: i32,
    corner_px: i32,
) -> Option<isize> {
    if w <= 0 || h <= 0 || x < 0 || y < 0 || x >= w || y >= h {
        return None;
    }
    let left_edge = x < border_px;
    let right_edge = x >= w - border_px;
    let top_edge = y < border_px;
    let bottom_edge = y >= h - border_px;
    let left_corner = x < corner_px;
    let right_corner = x >= w - corner_px;
    let top_corner = y < corner_px;
    let bottom_corner = y >= h - corner_px;

    if (top_edge && left_corner) || (left_edge && top_corner) {
        Some(13) // HTTOPLEFT
    } else if (top_edge && right_corner) || (right_edge && top_corner) {
        Some(14) // HTTOPRIGHT
    } else if (bottom_edge && left_corner) || (left_edge && bottom_corner) {
        Some(16) // HTBOTTOMLEFT
    } else if (bottom_edge && right_corner) || (right_edge && bottom_corner) {
        Some(17) // HTBOTTOMRIGHT
    } else if left_edge {
        Some(10) // HTLEFT
    } else if right_edge {
        Some(11) // HTRIGHT
    } else if top_edge {
        Some(12) // HTTOP
    } else if bottom_edge {
        Some(15) // HTBOTTOM
    } else {
        None
    }
}

#[cfg(windows)]
pub use imp::{
    WinShellHandle, WinTaskbarProgress, init_app_identity, max_btn_nc_hovered, open_url_in_browser,
    read_clipboard_text, sync_main_window_chrome, write_clipboard_text,
};

#[cfg(not(windows))]
pub fn init_app_identity() {}

#[cfg(not(windows))]
pub fn sync_main_window_chrome(_map: MainChromeHitMap) {}

#[cfg(not(windows))]
pub fn max_btn_nc_hovered() -> bool {
    false
}

#[cfg(not(windows))]
pub struct WinShellHandle;

#[cfg(not(windows))]
impl WinShellHandle {
    pub fn start(
        _tx: std::sync::mpsc::Sender<crate::platform::events::PlatformEvent>,
        _wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        None
    }

    pub fn send(&self, _cmd: ShellCommand) {}

    pub fn shutdown(&mut self) {}
}

#[cfg(not(windows))]
#[derive(Default)]
pub struct WinTaskbarProgress {
    /// Last snapshot delivered by `update_media` (read by the headless
    /// playback-state synchronization regression tests).
    #[cfg_attr(not(test), allow(dead_code))]
    last: Option<MediaSnapshot>,
}

#[cfg(not(windows))]
impl WinTaskbarProgress {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub fn new_headless() -> Self {
        Self::default()
    }

    pub fn set_enabled(&mut self, _enabled: bool) {}

    pub fn update_media(&mut self, snap: &MediaSnapshot) {
        self.last = Some(snap.clone());
    }

    pub fn shutdown(&mut self) {}

    #[cfg(test)]
    pub fn last_media(&self) -> Option<&MediaSnapshot> {
        self.last.as_ref()
    }
}

#[cfg(windows)]
#[allow(clippy::upper_case_acronyms)]
mod imp {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};

    use libloading::Library;

    use super::{
        ChromeHit, MainChromeHitMap, NotificationBackend, ShellCommand, TaskbarProgressTracker,
        TaskbarState, TaskbarSyncPlan, ToastHealth, compute_taskbar_state,
        is_main_app_window_title, pick_notification_backend, resolve_border_hit,
        resolve_header_hit, toast_notification_xml,
    };
    use crate::platform::events::{GlobalHotkeySpec, MediaSnapshot, PlatformEvent};
    use crate::platform::to_wide;

    type HWND = *mut c_void;
    type HINSTANCE = *mut c_void;
    type HICON = *mut c_void;
    type HMENU = *mut c_void;

    type HGLOBAL = *mut c_void;
    type HSTRING = *mut c_void;
    type HRESULT = i32;

    const WM_DESTROY: u32 = 0x0002;
    const WM_SIZE: u32 = 0x0005;
    const WM_GETMINMAXINFO: u32 = 0x0024;
    const WM_DISPLAYCHANGE: u32 = 0x007E;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_NCCALCSIZE: u32 = 0x0083;
    const WM_NCHITTEST: u32 = 0x0084;
    const WM_NCMOUSEMOVE: u32 = 0x00A0;
    const WM_NCLBUTTONDOWN: u32 = 0x00A1;
    const WM_NCLBUTTONUP: u32 = 0x00A2;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_NCMOUSELEAVE: u32 = 0x02A2;
    const WM_COMMAND: u32 = 0x0111;
    const WM_POWERBROADCAST: u32 = 0x0218;
    const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
    const WM_HOTKEY: u32 = 0x0312;
    const WM_APPCOMMAND: u32 = 0x0319;
    const WM_USER: u32 = 0x0400;
    const WM_TRAY_ICON: u32 = WM_USER + 1;
    const WM_SHELL_CMD: u32 = WM_USER + 2;

    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_LBUTTONDBLCLK: u32 = 0x0203;
    const WM_RBUTTONUP: u32 = 0x0205;
    const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;

    const HTCAPTION: isize = 2;
    const HTMAXBUTTON: isize = 9;
    const GWL_STYLE: i32 = -16;
    const WS_SYSMENU: isize = 0x0008_0000;
    const WS_THICKFRAME: isize = 0x0004_0000;
    const WS_MINIMIZEBOX: isize = 0x0002_0000;
    const WS_MAXIMIZEBOX: isize = 0x0001_0000;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;
    const SW_MAXIMIZE: i32 = 3;
    const SW_RESTORE: i32 = 9;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_DONOTROUND: u32 = 1;
    const DWMWCP_ROUND: u32 = 2;
    const TME_LEAVE: u32 = 0x0000_0002;
    const TME_NONCLIENT: u32 = 0x0000_0010;

    const PBT_APMSUSPEND: usize = 0x0004;
    const PBT_APMRESUMESUSPEND: usize = 0x0007;
    const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;

    // powerbase.h: `PowerRegisterSuspendResumeNotification` requires this flag and a
    // `DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS` recipient (callback + context).
    const DEVICE_NOTIFY_CALLBACK: u32 = 0x0000_0002;

    const WTS_SESSION_LOCK: usize = 0x7;
    const WTS_SESSION_UNLOCK: usize = 0x8;
    const NOTIFY_FOR_THIS_SESSION: u32 = 0;

    const APPCOMMAND_MEDIA_NEXTTRACK: u16 = 11;
    const APPCOMMAND_MEDIA_PREVIOUSTRACK: u16 = 12;
    const APPCOMMAND_MEDIA_STOP: u16 = 13;
    const APPCOMMAND_MEDIA_PLAY_PAUSE: u16 = 14;
    const APPCOMMAND_MEDIA_PLAY: u16 = 46;
    const APPCOMMAND_MEDIA_PAUSE: u16 = 47;

    const NIM_ADD: u32 = 0x0000_0000;
    const NIM_MODIFY: u32 = 0x0000_0001;
    const NIM_DELETE: u32 = 0x0000_0002;
    const NIF_MESSAGE: u32 = 0x0000_0001;
    const NIF_ICON: u32 = 0x0000_0002;
    const NIF_TIP: u32 = 0x0000_0004;
    const NIF_INFO: u32 = 0x0000_0010;
    const NIIF_INFO: u32 = 0x0000_0001;

    const MF_STRING: u32 = 0x0000_0000;
    const MF_GRAYED: u32 = 0x0000_0001;
    const MF_CHECKED: u32 = 0x0000_0008;
    const MF_SEPARATOR: u32 = 0x0000_0800;
    const TPM_RIGHTBUTTON: u32 = 0x0002;
    const TPM_RETURNCMD: u32 = 0x0100;

    const MENU_RESTORE: usize = 1001;
    const MENU_PLAY_PAUSE: usize = 1002;
    const MENU_PREV: usize = 1003;
    const MENU_NEXT: usize = 1004;
    const MENU_STOP: usize = 1005;
    const MENU_PIP: usize = 1006;
    const MENU_ON_TOP: usize = 1007;
    const MENU_QUIT: usize = 1008;

    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;
    const SW_SHOWNORMAL: i32 = 1;
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const CLSCTX_INPROC_SERVER: u32 = 0x1;

    const GW_OWNER: u32 = 4;
    const GWLP_WNDPROC: i32 = -4;
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    const MSGFLT_ALLOW: u32 = 1;

    type HKEY = *mut c_void;
    const HKEY_CURRENT_USER: HKEY = 0x8000_0001usize as HKEY;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    const APP_USER_MODEL_ID: &str = "yt-rs.Desktop";

    const S_OK: HRESULT = 0;
    const E_NOINTERFACE: HRESULT = 0x8000_4002u32 as i32;

    #[repr(C)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Guid {
        d1: u32,
        d2: u16,
        d3: u16,
        d4: [u8; 8],
    }

    const GUID_ZERO: Guid = Guid {
        d1: 0,
        d2: 0,
        d3: 0,
        d4: [0; 8],
    };
    const IID_IUNKNOWN: Guid = Guid {
        d1: 0x0000_0000,
        d2: 0x0000,
        d3: 0x0000,
        d4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IAGILEOBJECT: Guid = Guid {
        d1: 0x94EA_2B94,
        d2: 0xE9CC,
        d3: 0x49E0,
        d4: [0xC0, 0xFF, 0xEE, 0x64, 0xCA, 0x8F, 0x5B, 0x90],
    };
    static CLSID_TASKBAR_LIST: Guid = Guid {
        d1: 0x56FD_F344,
        d2: 0xFD6D,
        d3: 0x11D0,
        d4: [0x95, 0x8A, 0x00, 0x60, 0x97, 0xC9, 0xA0, 0x90],
    };
    static IID_ITASKBAR_LIST3: Guid = Guid {
        d1: 0xEA1A_FB91,
        d2: 0x9E28,
        d3: 0x4B86,
        d4: [0x90, 0xE9, 0x9E, 0x9F, 0x8A, 0x5E, 0xEF, 0xAF],
    };
    static IID_SMTC_INTEROP: Guid = Guid {
        d1: 0xDDB0_472D,
        d2: 0xC911,
        d3: 0x4A1F,
        d4: [0x86, 0xD9, 0xDC, 0x3D, 0x71, 0xA9, 0x5F, 0x5A],
    };
    static IID_SMTC: Guid = Guid {
        d1: 0x99FA_3FF4,
        d2: 0x1742,
        d3: 0x42A6,
        d4: [0x90, 0x2E, 0x08, 0x7D, 0x41, 0xF9, 0x65, 0xEC],
    };
    static IID_IURI_FACTORY: Guid = Guid {
        d1: 0x44A9_796F,
        d2: 0x723E,
        d3: 0x4FDF,
        d4: [0xA2, 0x18, 0x03, 0x3E, 0x75, 0xB0, 0xC0, 0x84],
    };
    static IID_RAS_REF_STATICS: Guid = Guid {
        d1: 0x8573_09DC,
        d2: 0x3FBF,
        d3: 0x4E7D,
        d4: [0x98, 0x6F, 0xEF, 0x3B, 0x1A, 0x07, 0xA9, 0x64],
    };
    const IID_SMTC_BUTTON_HANDLER: Guid = Guid {
        d1: 0x0557_E996,
        d2: 0x7B23,
        d3: 0x5BAE,
        d4: [0xAA, 0x81, 0xEA, 0x0D, 0x67, 0x11, 0x43, 0xA4],
    };
    // windows.ui.notifications.h: statics returned by `RoGetActivationFactory`.
    // `CreateToastNotifier` is slot 6, `CreateToastNotifierWithId` slot 7 and
    // `GetTemplateContent` slot 8 (IInspectable occupies slots 3-5).
    static IID_TOAST_MANAGER_STATICS: Guid = Guid {
        d1: 0x50AC_103F,
        d2: 0xD235,
        d3: 0x4598,
        d4: [0xBB, 0xEF, 0x98, 0xFE, 0x4D, 0x1A, 0x3A, 0xD4],
    };
    static IID_TOAST_NOTIFICATION_FACTORY: Guid = Guid {
        d1: 0x0412_4B20,
        d2: 0x82C6,
        d3: 0x4229,
        d4: [0xB1, 0x09, 0xFD, 0x9E, 0xD4, 0x66, 0x2B, 0x53],
    };
    // windows.data.xml.dom.h: `LoadXml` is `IXmlDocumentIO` slot 6; the activated
    // instance is QI'd to both `IXmlDocumentIO` (loading) and `IXmlDocument`
    // (factory parameter).
    static IID_XML_DOCUMENT: Guid = Guid {
        d1: 0xF7F3_A506,
        d2: 0x1E87,
        d3: 0x42D6,
        d4: [0xBC, 0xFB, 0xB8, 0xC8, 0x09, 0xFA, 0x54, 0x94],
    };
    static IID_XML_DOCUMENT_IO: Guid = Guid {
        d1: 0x6CD0_E74E,
        d2: 0xEE65,
        d3: 0x4489,
        d4: [0x9E, 0xBF, 0xCA, 0x43, 0xE8, 0x7B, 0xA6, 0x37],
    };
    // combase.h: `IActivationFactory::ActivateInstance` is slot 6.
    static IID_ACTIVATION_FACTORY: Guid = Guid {
        d1: 0x0000_0035,
        d2: 0x0000,
        d3: 0x0000,
        d4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    // shobjidl_core.h / objidl.h / propsys.h for the documented Start-Menu
    // shortcut pattern: `IShellLinkW::SetPath` slot 20, `IPropertyStore::SetValue`
    // slot 4 (+`Commit` slot 5), `IPersistFile::Save` slot 6.
    static CLSID_SHELL_LINK: Guid = Guid {
        d1: 0x0002_1401,
        d2: 0x0000,
        d3: 0x0000,
        d4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    static IID_ISHELL_LINK_W: Guid = Guid {
        d1: 0x0002_14F9,
        d2: 0x0000,
        d3: 0x0000,
        d4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    static IID_IPERSIST_FILE: Guid = Guid {
        d1: 0x0000_010B,
        d2: 0x0000,
        d3: 0x0000,
        d4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    static IID_IPROPERTY_STORE: Guid = Guid {
        d1: 0x886D_8EEB,
        d2: 0x8CF2,
        d3: 0x4446,
        d4: [0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99],
    };
    /// propsys.h `PKEY_AppUserModel_ID` (fmtid 9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3, pid 5).
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PropertyKey {
        fmtid: Guid,
        pid: u32,
    }
    const PKEY_APP_USER_MODEL_ID: PropertyKey = PropertyKey {
        fmtid: Guid {
            d1: 0x9F4C_2855,
            d2: 0x9F79,
            d3: 0x4B39,
            d4: [0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3],
        },
        pid: 5,
    };

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: WinRect,
        rc_work: WinRect,
        flags: u32,
    }

    #[repr(C)]
    struct MinMaxInfo {
        pt_reserved: Point,
        pt_max_size: Point,
        pt_max_position: Point,
        pt_min_track_size: Point,
        pt_max_track_size: Point,
    }

    #[repr(C)]
    struct NcCalcSizeParams {
        rgrc: [WinRect; 3],
        lppos: *mut c_void,
    }

    #[repr(C)]
    struct TrackMouseEventInfo {
        cb_size: u32,
        dw_flags: u32,
        hwnd_track: HWND,
        dw_hover_time: u32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: HWND,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
    }

    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(HWND, u32, usize, isize) -> isize,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: HINSTANCE,
        h_icon: HICON,
        h_cursor: HICON,
        hbr_background: *mut c_void,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
        h_icon_sm: HICON,
    }

    #[repr(C)]
    struct NotifyIconDataW {
        cb_size: u32,
        hwnd: HWND,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: HICON,
        sz_tip: [u16; 128],
        dw_state: u32,
        dw_state_mask: u32,
        sz_info: [u16; 256],
        u_timeout_or_version: u32,
        sz_info_title: [u16; 64],
        dw_info_flags: u32,
        guid_item: Guid,
        h_balloon_icon: HICON,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
        fn GetModuleFileNameW(module: HINSTANCE, path: *mut u16, max_count: u32) -> u32;
        fn GetEnvironmentVariableW(name: *const u16, buf: *mut u16, max_count: u32) -> u32;
        fn GetFileAttributesW(path: *const u16) -> u32;
        fn GetCurrentThreadId() -> u32;
        fn GlobalAlloc(flags: u32, bytes: usize) -> HGLOBAL;
        fn GlobalFree(h: HGLOBAL) -> HGLOBAL;
        fn GlobalLock(h: HGLOBAL) -> *mut c_void;
        fn GlobalUnlock(h: HGLOBAL) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassExW(wc: *const WndClassExW) -> u16;
        fn UnregisterClassW(class_name: *const u16, hinst: HINSTANCE) -> i32;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: HWND,
            menu: HMENU,
            hinst: HINSTANCE,
            param: *mut c_void,
        ) -> HWND;
        fn DestroyWindow(hwnd: HWND) -> i32;
        fn DefWindowProcW(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize;
        fn GetMessageW(msg: *mut Msg, hwnd: HWND, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn PostMessageW(hwnd: HWND, msg: u32, w: usize, l: isize) -> i32;
        fn PostQuitMessage(code: i32);
        fn SetWindowLongPtrW(hwnd: HWND, idx: i32, val: isize) -> isize;
        fn GetWindowLongPtrW(hwnd: HWND, idx: i32) -> isize;
        fn CallWindowProcW(prev: isize, hwnd: HWND, msg: u32, w: usize, l: isize) -> isize;
        fn RegisterWindowMessageW(string: *const u16) -> u32;
        fn ChangeWindowMessageFilterEx(
            hwnd: HWND,
            message: u32,
            action: u32,
            change_filter_struct: *mut c_void,
        ) -> i32;
        fn CreatePopupMenu() -> HMENU;
        fn AppendMenuW(menu: HMENU, flags: u32, id: usize, text: *const u16) -> i32;
        fn TrackPopupMenu(
            menu: HMENU,
            flags: u32,
            x: i32,
            y: i32,
            reserved: i32,
            hwnd: HWND,
            rect: *const c_void,
        ) -> i32;
        fn DestroyMenu(menu: HMENU) -> i32;
        fn GetCursorPos(pt: *mut Point) -> i32;
        fn SetForegroundWindow(hwnd: HWND) -> i32;
        fn LoadIconW(instance: HINSTANCE, name: *const u16) -> HICON;
        fn RegisterHotKey(hwnd: HWND, id: i32, mods: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: HWND, id: i32) -> i32;
        fn EnumThreadWindows(
            thread_id: u32,
            cb: unsafe extern "system" fn(HWND, isize) -> i32,
            lparam: isize,
        ) -> i32;
        fn IsWindowVisible(hwnd: HWND) -> i32;
        fn IsWindow(hwnd: HWND) -> i32;
        fn IsZoomed(hwnd: HWND) -> i32;
        fn ShowWindow(hwnd: HWND, cmd_show: i32) -> i32;
        fn SetWindowPos(
            hwnd: HWND,
            insert_after: HWND,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn GetClientRect(hwnd: HWND, rect: *mut WinRect) -> i32;
        fn ScreenToClient(hwnd: HWND, pt: *mut Point) -> i32;
        fn GetDpiForWindow(hwnd: HWND) -> u32;
        fn MonitorFromWindow(hwnd: HWND, flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(hmon: *mut c_void, info: *mut MonitorInfo) -> i32;
        fn TrackMouseEvent(event_track: *mut TrackMouseEventInfo) -> i32;
        fn GetParent(hwnd: HWND) -> HWND;
        fn GetWindow(hwnd: HWND, cmd: u32) -> HWND;
        fn GetWindowTextW(hwnd: HWND, buf: *mut u16, max_count: i32) -> i32;
        fn OpenClipboard(hwnd: HWND) -> i32;
        fn EmptyClipboard() -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> HGLOBAL;
        fn SetClipboardData(format: u32, h: HGLOBAL) -> HGLOBAL;
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: HWND,
            attribute: u32,
            value: *const c_void,
            size: u32,
        ) -> HRESULT;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn Shell_NotifyIconW(msg: u32, data: *mut NotifyIconDataW) -> i32;
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> HRESULT;
        fn ShellExecuteW(
            hwnd: HWND,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_cmd: i32,
        ) -> HINSTANCE;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegCreateKeyExW(
            hkey: HKEY,
            sub_key: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            sam: u32,
            sec: *const c_void,
            result: *mut HKEY,
            disposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            hkey: HKEY,
            value_name: *const u16,
            reserved: u32,
            typ: u32,
            data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegCloseKey(hkey: HKEY) -> i32;
    }

    /// Registers a user-scoped HKCU AppUserModelId DisplayName and stamps the process AUMID
    /// before any window or SMTC session is created so Windows 10/11 displays "yt-rs".
    pub fn init_app_identity() {
        let sub_w = to_wide(&format!(
            r"Software\Classes\AppUserModelId\{APP_USER_MODEL_ID}"
        ));
        let name_w = to_wide("DisplayName");
        let val_w = to_wide("yt-rs");
        let aumid_w = to_wide(APP_USER_MODEL_ID);
        // SAFETY: Non-elevated HKCU registry write + process-wide AUMID call before UI start.
        unsafe {
            let mut hkey: HKEY = null_mut();
            let rc = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                sub_w.as_ptr(),
                0,
                null(),
                0,
                KEY_SET_VALUE,
                null(),
                &raw mut hkey,
                null_mut(),
            );
            if rc == 0 && !hkey.is_null() {
                let bytes = std::slice::from_raw_parts(
                    val_w.as_ptr().cast::<u8>(),
                    val_w.len() * std::mem::size_of::<u16>(),
                );
                RegSetValueExW(
                    hkey,
                    name_w.as_ptr(),
                    0,
                    REG_SZ,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                );
                RegCloseKey(hkey);
            }
            SetCurrentProcessExplicitAppUserModelID(aumid_w.as_ptr());
        }
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> HRESULT;
        fn CoUninitialize();
        fn CoCreateInstance(
            clsid: *const Guid,
            outer: *mut c_void,
            cls_ctx: u32,
            riid: *const Guid,
            out: *mut *mut c_void,
        ) -> HRESULT;
    }

    pub fn read_clipboard_text() -> Option<String> {
        // SAFETY: Opens clipboard strictly for read on explicit user action, copies UTF-16, closes immediately.
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return None;
            }
            let out = (|| -> Option<String> {
                let handle = GetClipboardData(CF_UNICODETEXT);
                if handle.is_null() {
                    return None;
                }
                let ptr = GlobalLock(handle) as *const u16;
                if ptr.is_null() {
                    return None;
                }
                let mut len = 0usize;
                while len < 8192 && *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let text = String::from_utf16_lossy(slice);
                GlobalUnlock(handle);
                Some(text)
            })();
            CloseClipboard();
            out
        }
    }

    pub fn write_clipboard_text(text: &str) -> bool {
        let wide = crate::platform::to_wide(text);
        let Some(bytes) = wide.len().checked_mul(std::mem::size_of::<u16>()) else {
            return false;
        };
        // SAFETY: Allocates moveable global memory, copies NUL-terminated UTF-16,
        // and only transfers ownership to the clipboard on successful SetClipboardData.
        unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if mem.is_null() {
                return false;
            }
            let dst = GlobalLock(mem) as *mut u16;
            if dst.is_null() {
                GlobalFree(mem);
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            GlobalUnlock(mem);
            if OpenClipboard(null_mut()) == 0 {
                GlobalFree(mem);
                return false;
            }
            let set = EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, mem).is_null();
            CloseClipboard();
            if !set {
                GlobalFree(mem);
            }
            set
        }
    }

    pub fn open_url_in_browser(url: &str) -> bool {
        if !crate::platform::is_http_url(url) {
            return false;
        }
        let verb = crate::platform::to_wide("open");
        let wide_url = crate::platform::to_wide(url);
        // SAFETY: Passes NUL-terminated UTF-16 strings for a validated http/https URL
        // directly to ShellExecuteW without invoking a shell command line.
        unsafe {
            let rc = ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                wide_url.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
            (rc as isize) > 32
        }
    }

    fn copy_wide_into<const N: usize>(dst: &mut [u16; N], src: &str) {
        dst.fill(0);
        for (slot, unit) in dst
            .iter_mut()
            .take(N.saturating_sub(1))
            .zip(src.encode_utf16())
        {
            *slot = unit;
        }
    }

    fn find_ui_thread_main_hwnd() -> Option<HWND> {
        struct Search {
            visible_found: HWND,
            fallback_found: HWND,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lparam: isize) -> i32 {
            // SAFETY: `lparam` points to stack `Search` valid during `EnumThreadWindows`.
            let s = unsafe { &mut *(lparam as *mut Search) };
            // SAFETY: Win32 window queries on valid enumerated HWND owned by the UI thread.
            unsafe {
                if !GetParent(hwnd).is_null() || !GetWindow(hwnd, GW_OWNER).is_null() {
                    return 1;
                }
                if (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW) != 0 {
                    return 1;
                }
                let mut buf = [0u16; 512];
                let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
                if len <= 0 {
                    return 1;
                }
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                if !is_main_app_window_title(&title) {
                    return 1;
                }
                if IsWindowVisible(hwnd) != 0 {
                    s.visible_found = hwnd;
                    return 0;
                }
                if s.fallback_found.is_null() {
                    s.fallback_found = hwnd;
                }
            }
            1
        }
        // SAFETY: Stack `Search` lives across synchronous `EnumThreadWindows` on the UI thread.
        let mut search = Search {
            visible_found: null_mut(),
            fallback_found: null_mut(),
        };
        unsafe {
            EnumThreadWindows(GetCurrentThreadId(), cb, (&raw mut search) as isize);
        }
        if !search.visible_found.is_null() {
            Some(search.visible_found)
        } else if !search.fallback_found.is_null() {
            Some(search.fallback_found)
        } else {
            None
        }
    }

    // Minimal frozen Windows 7+ COM ITaskbarList3 wrapper (IUnknown + ITaskbarList + ITaskbarList2 + ITaskbarList3).
    struct TaskbarProgress {
        ptr: *mut *const usize,
    }

    impl TaskbarProgress {
        fn create() -> Result<Self, HRESULT> {
            let mut raw: *mut c_void = null_mut();
            // SAFETY: Standard COM activation of shell `CLSID_TaskbarList` for `IID_ITaskbarList3`.
            let hr = unsafe {
                CoCreateInstance(
                    &raw const CLSID_TASKBAR_LIST,
                    null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &raw const IID_ITASKBAR_LIST3,
                    &raw mut raw,
                )
            };
            if hr < 0 || raw.is_null() {
                return Err(if hr < 0 { hr } else { E_NOINTERFACE });
            }
            let ptr = raw.cast::<*const usize>();
            // SAFETY: Slot 3 is `ITaskbarList::HrInit`.
            let hr_init = unsafe {
                let vtbl = *ptr;
                let func: unsafe extern "system" fn(*mut c_void) -> HRESULT =
                    std::mem::transmute(*vtbl.add(3));
                func(raw)
            };
            if hr_init < 0 {
                // SAFETY: Slot 2 is `IUnknown::Release`.
                unsafe {
                    let vtbl = *ptr;
                    let rel: unsafe extern "system" fn(*mut c_void) -> u32 =
                        std::mem::transmute(*vtbl.add(2));
                    rel(raw);
                }
                return Err(hr_init);
            }
            Ok(Self { ptr })
        }

        fn apply(
            &mut self,
            hwnd: HWND,
            plan: TaskbarSyncPlan,
            desired: TaskbarState,
        ) -> (bool, bool, HRESULT, HRESULT) {
            let mut state_ok = true;
            let mut hr_state = S_OK;
            if plan.apply_state {
                // SAFETY: Slot 10 is `ITaskbarList3::SetProgressState`.
                hr_state = unsafe {
                    let vtbl = *self.ptr;
                    let func: unsafe extern "system" fn(*mut c_void, HWND, u32) -> HRESULT =
                        std::mem::transmute(*vtbl.add(10));
                    func(self.ptr.cast(), hwnd, desired.state)
                };
                state_ok = hr_state >= 0;
            }
            let mut value_ok = true;
            let mut hr_val = S_OK;
            if plan.apply_value && state_ok {
                // SAFETY: Slot 9 is `ITaskbarList3::SetProgressValue`.
                hr_val = unsafe {
                    let vtbl = *self.ptr;
                    let func: unsafe extern "system" fn(*mut c_void, HWND, u64, u64) -> HRESULT =
                        std::mem::transmute(*vtbl.add(9));
                    func(self.ptr.cast(), hwnd, desired.permille, 1000)
                };
                value_ok = hr_val >= 0;
            }
            (state_ok, value_ok, hr_state, hr_val)
        }
    }

    impl Drop for TaskbarProgress {
        fn drop(&mut self) {
            if !self.ptr.is_null() {
                // SAFETY: Slot 2 is `IUnknown::Release`.
                unsafe {
                    let vtbl = *self.ptr;
                    let rel: unsafe extern "system" fn(*mut c_void) -> u32 =
                        std::mem::transmute(*vtbl.add(2));
                    rel(self.ptr.cast());
                }
                self.ptr = null_mut();
            }
        }
    }

    static HOOKED_HWND: AtomicIsize = AtomicIsize::new(0);
    static PREV_WND_PROC: AtomicIsize = AtomicIsize::new(0);
    static WM_TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
    static CHROME_STATE: Mutex<MainChromeHitMap> = Mutex::new(MainChromeHitMap {
        fullscreen: false,
        active: false,
        drag_rects: [None; 4],
        max_btn_rect: None,
        header_height: 0.0,
    });
    static CHROME_FULLSCREEN: AtomicBool = AtomicBool::new(false);
    static CHROME_STYLED_HWND: AtomicIsize = AtomicIsize::new(0);
    static CHROME_LAST_CORNER_PREF: AtomicU32 = AtomicU32::new(0);
    static MAX_BTN_NC_HOVER: AtomicBool = AtomicBool::new(false);

    fn monitor_info_for_hwnd(hwnd: HWND) -> Option<MonitorInfo> {
        // SAFETY: `hwnd` is a valid main window handle; `info.cb_size` is initialized.
        unsafe {
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if hmon.is_null() {
                return None;
            }
            let mut info = MonitorInfo {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                rc_monitor: WinRect::default(),
                rc_work: WinRect::default(),
                flags: 0,
            };
            (GetMonitorInfoW(hmon, &raw mut info) != 0).then_some(info)
        }
    }

    fn dpi_scale_for_hwnd(hwnd: HWND) -> f32 {
        // SAFETY: `GetDpiForWindow` returns 0 only for invalid windows; fallback to 96 DPI.
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            1.0
        } else {
            (dpi as f32 / 96.0).max(0.5)
        }
    }

    fn update_window_corner_pref(hwnd: HWND, square: bool) {
        if hwnd.is_null() {
            return;
        }
        let pref = if square {
            DWMWCP_DONOTROUND
        } else {
            DWMWCP_ROUND
        };
        if CHROME_LAST_CORNER_PREF.swap(pref, Ordering::AcqRel) == pref {
            return;
        }
        // SAFETY: `pref` is valid for 4 bytes during `DwmSetWindowAttribute`.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const pref).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    fn ensure_main_wndproc_hooked(hwnd: HWND) {
        if PREV_WND_PROC.load(Ordering::Acquire) == 0 {
            // SAFETY: `hwnd` belongs to `GetCurrentThreadId()` and we preserve `GWLP_USERDATA`.
            let prev = unsafe {
                SetWindowLongPtrW(hwnd, GWLP_WNDPROC, taskbar_wnd_proc as *const () as isize)
            };
            if prev != 0 {
                PREV_WND_PROC.store(prev, Ordering::Release);
                HOOKED_HWND.store(hwnd as isize, Ordering::Release);
            }
        }
    }

    fn apply_frameless_main_styles(hwnd: HWND) {
        if hwnd.is_null() || CHROME_STYLED_HWND.load(Ordering::Acquire) == hwnd as isize {
            return;
        }
        if CHROME_FULLSCREEN.load(Ordering::Acquire) {
            return;
        }
        ensure_main_wndproc_hooked(hwnd);
        // SAFETY: Restores standard resize/snap/min/max/sysmenu style bits on the main
        // frameless window without `WS_CAPTION` (WM_NCCALCSIZE suppresses the frame).
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let want = style | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU;
            if want != style {
                SetWindowLongPtrW(hwnd, GWL_STYLE, want);
            }
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            CHROME_STYLED_HWND.store(hwnd as isize, Ordering::Release);
            let square = IsZoomed(hwnd) != 0 || CHROME_FULLSCREEN.load(Ordering::Acquire);
            update_window_corner_pref(hwnd, square);
        }
    }

    pub fn sync_main_window_chrome(map: MainChromeHitMap) {
        let prev_fs = CHROME_FULLSCREEN.swap(map.fullscreen, Ordering::AcqRel);
        if let Ok(mut guard) = CHROME_STATE.try_lock() {
            *guard = map;
        }
        let mut hwnd = CHROME_STYLED_HWND.load(Ordering::Acquire) as HWND;
        if hwnd.is_null() || unsafe { IsWindow(hwnd) == 0 } {
            hwnd = find_ui_thread_main_hwnd().unwrap_or(null_mut());
            if !hwnd.is_null() && !map.fullscreen {
                apply_frameless_main_styles(hwnd);
            }
        }
        if !hwnd.is_null() {
            let square = map.fullscreen || unsafe { IsZoomed(hwnd) != 0 };
            update_window_corner_pref(hwnd, square);
            if prev_fs && !map.fullscreen {
                // SAFETY: Re-applies frame geometry after exiting native fullscreen.
                unsafe {
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    pub fn max_btn_nc_hovered() -> bool {
        MAX_BTN_NC_HOVER.load(Ordering::Acquire)
    }

    struct UiTaskbarState {
        hwnd: HWND,
        com_owned: bool,
        com: Option<TaskbarProgress>,
        tracker: TaskbarProgressTracker,
        warned_error: bool,
    }

    thread_local! {
        static UI_TASKBAR: RefCell<Option<UiTaskbarState>> = const { RefCell::new(None) };
    }

    thread_local! {
        /// Lossless `TaskbarButtonCreated` latch: `taskbar_wnd_proc` records Explorer's
        /// handshake before trying to borrow `UI_TASKBAR`, so the event survives the COM
        /// STA message-pump re-entrancy of `apply_pending` (Microsoft requires the message
        /// before any `ITaskbarList3` call, and it re-fires after every Explorer restart).
        static BUTTON_CREATED_PENDING: Cell<bool> = const { Cell::new(false) };
    }

    impl UiTaskbarState {
        fn apply_pending(&mut self) {
            if unsafe { IsWindow(self.hwnd) == 0 } {
                return;
            }
            let Some(plan) = self.tracker.plan_sync() else {
                return;
            };
            if self.com.is_none() {
                match TaskbarProgress::create() {
                    Ok(tb) => self.com = Some(tb),
                    Err(hr) => {
                        self.log_hr_once("CoCreateInstance/HrInit", hr);
                        return;
                    }
                }
            }
            let desired = self.tracker.desired();
            if let Some(tb) = &mut self.com {
                let (state_ok, value_ok, hr_state, hr_val) = tb.apply(self.hwnd, plan, desired);
                self.tracker.record_result(state_ok, value_ok);
                if crate::diagnostics::trace_enabled() {
                    println!(
                        "TRACE_TASKBAR state={} permille={} hr_state=0x{:08x} hr_val=0x{:08x}",
                        desired.state, desired.permille, hr_state as u32, hr_val as u32
                    );
                }
                if !state_ok {
                    self.log_hr_once("SetProgressState", hr_state);
                } else if !value_ok {
                    self.log_hr_once("SetProgressValue", hr_val);
                }
            }
        }

        fn log_hr_once(&mut self, op: &str, hr: HRESULT) {
            if crate::diagnostics::trace_enabled() {
                println!("TRACE_TASKBAR error_op={op} hr=0x{:08x}", hr as u32);
            }
            if !self.warned_error {
                self.warned_error = true;
                crate::platform::logging::log_warn(&format!(
                    "Windows taskbar progress {op} failed (HRESULT 0x{:08x})",
                    hr as u32
                ));
            }
        }

        fn handle_button_created(&mut self) {
            self.tracker.on_button_created();
            // Re-create ITaskbarList3 so Explorer restarts re-bind cleanly to the new taskbar.
            self.com = None;
            if crate::diagnostics::trace_enabled() {
                let h = self.hwnd as usize;
                println!("TRACE_TASKBAR event=button_created hwnd=0x{h:x}");
            }
            self.apply_pending();
        }

        /// Consumes a `TaskbarButtonCreated` recorded by the wndproc while the UI state
        /// was borrowed (COM STA message-pump re-entrancy) and re-syncs shell state.
        /// Idempotent; at-least-once delivery because the wndproc records before any borrow.
        fn consume_button_created(&mut self) {
            if BUTTON_CREATED_PENDING.with(|latch| latch.replace(false)) {
                self.handle_button_created();
            }
        }
    }

    fn unhook_taskbar_wndproc(hwnd: HWND) {
        let prev = PREV_WND_PROC.swap(0, Ordering::AcqRel);
        HOOKED_HWND.store(0, Ordering::Release);
        if prev != 0 && !hwnd.is_null() && unsafe { IsWindow(hwnd) != 0 } {
            let current = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
            if current == taskbar_wnd_proc as *const () as isize {
                // SAFETY: Restores original winit/eframe WndProc on the UI thread owning `hwnd`.
                unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, prev) };
            }
        }
    }

    unsafe extern "system" fn taskbar_wnd_proc(
        hwnd: HWND,
        msg: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        let prev = PREV_WND_PROC.load(Ordering::Acquire);
        let hooked = HOOKED_HWND.load(Ordering::Acquire);
        let wm_tbc = WM_TASKBAR_CREATED.load(Ordering::Acquire);

        if hwnd as isize == hooked {
            if wm_tbc != 0 && msg == wm_tbc {
                // Record the handshake first: the immediate handling below is skipped when
                // `apply_pending`'s COM RPC is pumping messages with `UI_TASKBAR` borrowed,
                // and the pending latch is then consumed on the next UI-thread sync.
                BUTTON_CREATED_PENDING.with(|latch| latch.set(true));
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    UI_TASKBAR.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut()
                            && let Some(st) = guard.as_mut()
                        {
                            st.consume_button_created();
                        }
                    });
                }));
            } else if msg == WM_NCCALCSIZE
                && w_param != 0
                && !CHROME_FULLSCREEN.load(Ordering::Acquire)
            {
                let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // SAFETY: Win32 guarantees `l_param` points to `NCCALCSIZE_PARAMS` when `w_param != 0`.
                    let params = unsafe { &mut *(l_param as *mut NcCalcSizeParams) };
                    if unsafe { IsZoomed(hwnd) != 0 }
                        && let Some(mi) = monitor_info_for_hwnd(hwnd)
                    {
                        params.rgrc[0] = mi.rc_work;
                    }
                    0isize
                }));
                if let Ok(rc) = handled {
                    return rc;
                }
            } else if msg == WM_GETMINMAXINFO
                && l_param != 0
                && !CHROME_FULLSCREEN.load(Ordering::Acquire)
            {
                let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // SAFETY: Win32 guarantees `l_param` points to `MINMAXINFO` for `WM_GETMINMAXINFO`.
                    let info = unsafe { &mut *(l_param as *mut MinMaxInfo) };
                    if let Some(mi) = monitor_info_for_hwnd(hwnd) {
                        info.pt_max_position = Point {
                            x: mi.rc_work.left - mi.rc_monitor.left,
                            y: mi.rc_work.top - mi.rc_monitor.top,
                        };
                        info.pt_max_size = Point {
                            x: mi.rc_work.right - mi.rc_work.left,
                            y: mi.rc_work.bottom - mi.rc_work.top,
                        };
                    }
                    let scale = dpi_scale_for_hwnd(hwnd);
                    info.pt_min_track_size = Point {
                        x: (480.0 * scale).round() as i32,
                        y: (360.0 * scale).round() as i32,
                    };
                    0isize
                }));
                if let Ok(rc) = handled {
                    return rc;
                }
            } else if msg == WM_NCHITTEST && !CHROME_FULLSCREEN.load(Ordering::Acquire) {
                let hit = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let sx = (l_param as i16) as i32;
                    let sy = ((l_param >> 16) as i16) as i32;
                    let mut pt = Point { x: sx, y: sy };
                    let mut rc = WinRect::default();
                    // SAFETY: `hwnd` is valid; `pt` and `rc` are initialized stack structs.
                    unsafe {
                        if ScreenToClient(hwnd, &raw mut pt) == 0
                            || GetClientRect(hwnd, &raw mut rc) == 0
                        {
                            return None;
                        }
                    }
                    let cw = rc.right - rc.left;
                    let ch = rc.bottom - rc.top;
                    let scale = dpi_scale_for_hwnd(hwnd);
                    if unsafe { IsZoomed(hwnd) == 0 } {
                        let border_px = (6.0 * scale).round().max(5.0) as i32;
                        let corner_px = (12.0 * scale).round().max(10.0) as i32;
                        if let Some(ht) =
                            resolve_border_hit(pt.x, pt.y, cw, ch, border_px, corner_px)
                        {
                            return Some(ht);
                        }
                    }
                    if let Ok(guard) = CHROME_STATE.try_lock() {
                        let lx = pt.x as f32 / scale;
                        let ly = pt.y as f32 / scale;
                        match resolve_header_hit(lx, ly, &guard) {
                            ChromeHit::MaxButton => return Some(HTMAXBUTTON),
                            ChromeHit::Caption => return Some(HTCAPTION),
                            ChromeHit::Client => {}
                        }
                    }
                    None
                }));
                if let Ok(Some(ht)) = hit {
                    return ht;
                }
            } else if msg == WM_NCMOUSEMOVE {
                if w_param == HTMAXBUTTON as usize {
                    MAX_BTN_NC_HOVER.store(true, Ordering::Release);
                    let mut tme = TrackMouseEventInfo {
                        cb_size: std::mem::size_of::<TrackMouseEventInfo>() as u32,
                        dw_flags: TME_LEAVE | TME_NONCLIENT,
                        hwnd_track: hwnd,
                        dw_hover_time: 0,
                    };
                    // SAFETY: Stack `TrackMouseEventInfo` with initialized `cb_size`.
                    unsafe {
                        TrackMouseEvent(&raw mut tme);
                    }
                } else {
                    MAX_BTN_NC_HOVER.store(false, Ordering::Release);
                }
            } else if msg == WM_NCMOUSELEAVE || msg == WM_MOUSEMOVE {
                MAX_BTN_NC_HOVER.store(false, Ordering::Release);
            } else if msg == WM_NCLBUTTONDOWN && w_param == HTMAXBUTTON as usize {
                // Suppress Windows drawing the classic non-client caption button; Windows 11
                // Snap Layouts hover popup still works because `WM_NCHITTEST` returned `HTMAXBUTTON`.
                return 0;
            } else if msg == WM_NCLBUTTONUP && w_param == HTMAXBUTTON as usize {
                MAX_BTN_NC_HOVER.store(false, Ordering::Release);
                // SAFETY: Valid main window handle on its owning UI thread.
                unsafe {
                    let cmd = if IsZoomed(hwnd) != 0 {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    };
                    ShowWindow(hwnd, cmd);
                }
                return 0;
            } else if msg == WM_SIZE {
                let square =
                    CHROME_FULLSCREEN.load(Ordering::Acquire) || unsafe { IsZoomed(hwnd) != 0 };
                update_window_corner_pref(hwnd, square);
            } else if msg == WM_NCDESTROY {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    CHROME_STYLED_HWND.store(0, Ordering::Release);
                    CHROME_LAST_CORNER_PREF.store(0, Ordering::Release);
                    MAX_BTN_NC_HOVER.store(false, Ordering::Release);
                    unhook_taskbar_wndproc(hwnd);
                    UI_TASKBAR.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            *guard = None;
                        }
                    });
                }));
            }
        }

        if prev != 0 {
            // SAFETY: Calls original window procedure preserved in `PREV_WND_PROC`.
            unsafe { CallWindowProcW(prev, hwnd, msg, w_param, l_param) }
        } else {
            // SAFETY: Fallback default window processing if original WndProc was already cleared.
            unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) }
        }
    }

    /// Drives Windows 7+ `ITaskbarList3` progress from the UI thread that owns the main `HWND`,
    /// waiting for/re-syncing on `TaskbarButtonCreated` per Microsoft Shell documentation.
    pub struct WinTaskbarProgress {
        active: bool,
        enabled: bool,
        last_snap: MediaSnapshot,
    }

    impl WinTaskbarProgress {
        pub fn new() -> Self {
            let mut this = Self {
                active: true,
                enabled: false,
                last_snap: MediaSnapshot::default(),
            };
            this.ensure_attached();
            this
        }

        #[cfg(test)]
        pub fn new_headless() -> Self {
            Self {
                active: false,
                enabled: false,
                last_snap: MediaSnapshot::default(),
            }
        }

        pub fn set_enabled(&mut self, enabled: bool) {
            self.enabled = enabled;
            self.sync_desired();
        }

        pub fn update_media(&mut self, snap: &MediaSnapshot) {
            self.last_snap = snap.clone();
            self.sync_desired();
        }

        #[cfg(test)]
        pub fn last_media(&self) -> Option<&MediaSnapshot> {
            Some(&self.last_snap)
        }

        pub fn shutdown(&mut self) {
            if !self.active {
                return;
            }
            self.active = false;
            UI_TASKBAR.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut()
                    && let Some(mut st) = guard.take()
                {
                    if st.tracker.is_button_ready() && unsafe { IsWindow(st.hwnd) != 0 } {
                        st.tracker.set_desired(TaskbarState::default());
                        st.apply_pending();
                    }
                    let hwnd = st.hwnd;
                    let com_owned = st.com_owned;
                    drop(st.com.take());
                    unhook_taskbar_wndproc(hwnd);
                    if com_owned {
                        // SAFETY: Balanced with `CoInitializeEx` in `ensure_attached`.
                        unsafe { CoUninitialize() };
                    }
                }
            });
        }

        fn sync_desired(&mut self) {
            if !self.active {
                return;
            }
            self.ensure_attached();
            let desired = compute_taskbar_state(self.enabled, &self.last_snap);
            UI_TASKBAR.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut()
                    && let Some(st) = guard.as_mut()
                {
                    // A TaskbarButtonCreated dispatched during a COM message pump cannot
                    // borrow the state; drain it here so the handshake is never lost.
                    st.consume_button_created();
                    st.tracker.set_desired(desired);
                    st.apply_pending();
                }
            });
        }

        fn ensure_attached(&mut self) {
            if !self.active {
                return;
            }
            let valid = UI_TASKBAR.with(|cell| {
                cell.try_borrow().ok().is_some_and(|g| {
                    g.as_ref()
                        .is_some_and(|st| unsafe { IsWindow(st.hwnd) != 0 })
                })
            });
            if valid {
                return;
            }
            let Some(hwnd) = find_ui_thread_main_hwnd() else {
                return;
            };
            let msg_name = to_wide("TaskbarButtonCreated");
            // SAFETY: Registers the standard Explorer message and allows it across UIPI if elevated.
            let wm_tbc = unsafe { RegisterWindowMessageW(msg_name.as_ptr()) };
            if wm_tbc != 0 {
                WM_TASKBAR_CREATED.store(wm_tbc, Ordering::Release);
                unsafe { ChangeWindowMessageFilterEx(hwnd, wm_tbc, MSGFLT_ALLOW, null_mut()) };
            }
            // SAFETY: Ensure STA COM is active on the UI thread owning `hwnd`.
            let com_owned = unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED) >= 0 };
            let visible_now = unsafe { IsWindowVisible(hwnd) != 0 };
            let desired = compute_taskbar_state(self.enabled, &self.last_snap);
            let mut tracker = TaskbarProgressTracker::new(visible_now);
            tracker.set_desired(desired);

            // Install WndProc hook and frameless native styles on the UI thread owning `hwnd`.
            ensure_main_wndproc_hooked(hwnd);
            apply_frameless_main_styles(hwnd);

            UI_TASKBAR.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    let mut st = UiTaskbarState {
                        hwnd,
                        com_owned,
                        com: None,
                        tracker,
                        warned_error: false,
                    };
                    if crate::diagnostics::trace_enabled() {
                        println!(
                            "TRACE_TASKBAR event=attached hwnd=0x{:x} visible={} wm_tbc=0x{:x}",
                            hwnd as usize, visible_now, wm_tbc
                        );
                    }
                    if visible_now {
                        st.apply_pending();
                    }
                    *guard = Some(st);
                }
            });
        }
    }

    impl Default for WinTaskbarProgress {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Drop for WinTaskbarProgress {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    // Native Windows 10/11 SMTC over combase.dll WinRT ABI (zero extra Cargo crates).
    #[repr(C)]
    struct ButtonHandlerVtbl {
        qi: unsafe extern "system" fn(*mut ButtonHandler, *const Guid, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut ButtonHandler) -> u32,
        release: unsafe extern "system" fn(*mut ButtonHandler) -> u32,
        invoke: unsafe extern "system" fn(*mut ButtonHandler, *mut c_void, *mut c_void) -> HRESULT,
    }

    #[repr(C)]
    struct ButtonHandler {
        vtbl: *const ButtonHandlerVtbl,
        refs: AtomicU32,
        tx: Sender<PlatformEvent>,
        wake: Arc<dyn Fn() + Send + Sync>,
    }

    static BUTTON_HANDLER_VTBL: ButtonHandlerVtbl = ButtonHandlerVtbl {
        qi: bh_qi,
        add_ref: bh_add_ref,
        release: bh_release,
        invoke: bh_invoke,
    };

    unsafe extern "system" fn bh_qi(
        this: *mut ButtonHandler,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        if riid.is_null() || ppv.is_null() {
            return E_NOINTERFACE;
        }
        // SAFETY: Valid COM pointer arguments from WinRT runtime.
        let id = unsafe { *riid };
        if id == IID_IUNKNOWN || id == IID_IAGILEOBJECT || id == IID_SMTC_BUTTON_HANDLER {
            // SAFETY: Increment COM reference count before handing out interface pointer.
            unsafe {
                bh_add_ref(this);
                *ppv = this.cast();
            }
            S_OK
        } else {
            // SAFETY: COM requires zeroing `*ppv` on `E_NOINTERFACE`.
            unsafe { *ppv = null_mut() };
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn bh_add_ref(this: *mut ButtonHandler) -> u32 {
        // SAFETY: Valid live `ButtonHandler` owned by COM refcount.
        unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
    }

    unsafe extern "system" fn bh_release(this: *mut ButtonHandler) -> u32 {
        // SAFETY: Matches `Box::into_raw` allocation; frees exactly when refcount hits zero.
        let prev = unsafe { (*this).refs.fetch_sub(1, Ordering::Release) };
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
                drop(Box::from_raw(this));
            }));
        }
        prev.saturating_sub(1)
    }

    unsafe extern "system" fn bh_invoke(
        this: *mut ButtonHandler,
        _sender: *mut c_void,
        args: *mut c_void,
    ) -> HRESULT {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if this.is_null() || args.is_null() {
                return;
            }
            // SAFETY: `args` is `ISystemMediaTransportControlsButtonPressedEventArgs`; slot 6 is `get_Button`.
            let mut btn = -1i32;
            let hr = unsafe {
                let obj = args.cast::<*const usize>();
                let vtbl = *obj;
                let get_btn: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT =
                    std::mem::transmute(*vtbl.add(6));
                get_btn(args, &raw mut btn)
            };
            if hr < 0 {
                return;
            }
            let ev = match btn {
                0 => PlatformEvent::MediaPlay,
                1 => PlatformEvent::MediaPause,
                2 => PlatformEvent::MediaStop,
                6 => PlatformEvent::MediaNext,
                7 => PlatformEvent::MediaPrev,
                _ => return,
            };
            // SAFETY: `this` is valid for the duration of the COM callback.
            let h = unsafe { &*this };
            if h.tx.send(ev).is_ok() {
                (h.wake)();
            }
        }));
        S_OK
    }

    struct WinSmtc {
        _combase: Library,
        ro_get_factory:
            unsafe extern "system" fn(HSTRING, *const Guid, *mut *mut c_void) -> HRESULT,
        create_hstr: unsafe extern "system" fn(*const u16, u32, *mut HSTRING) -> HRESULT,
        delete_hstr: unsafe extern "system" fn(HSTRING) -> HRESULT,
        smtc: *mut *const usize,
        updater: *mut *const usize,
        token: i64,
        last_video_id: String,
        last_title: String,
        last_channel: String,
        last_status: i32,
        last_enabled: bool,
    }

    impl WinSmtc {
        fn create(
            hwnd: HWND,
            tx: Sender<PlatformEvent>,
            wake: Arc<dyn Fn() + Send + Sync>,
        ) -> Option<Self> {
            // Load system `combase.dll` strictly from System32 (never app dir / CWD).
            let combase = crate::platform::load_system32_library("combase.dll").ok()?;
            type RoGetFactoryFn =
                unsafe extern "system" fn(HSTRING, *const Guid, *mut *mut c_void) -> HRESULT;
            type WinCreateStrFn =
                unsafe extern "system" fn(*const u16, u32, *mut HSTRING) -> HRESULT;
            type WinDeleteStrFn = unsafe extern "system" fn(HSTRING) -> HRESULT;

            // SAFETY: Resolves documented WinRT entry points from `combase.dll`.
            let (ro_get_factory, create_hstr, delete_hstr) = unsafe {
                let f1 = *combase
                    .get::<RoGetFactoryFn>(b"RoGetActivationFactory\0")
                    .ok()?;
                let f2 = *combase
                    .get::<WinCreateStrFn>(b"WindowsCreateString\0")
                    .ok()?;
                let f3 = *combase
                    .get::<WinDeleteStrFn>(b"WindowsDeleteString\0")
                    .ok()?;
                (f1, f2, f3)
            };

            let class_w = to_wide("Windows.Media.SystemMediaTransportControls");
            let mut hclass: HSTRING = null_mut();
            // SAFETY: Valid UTF-16 class name and output pointer.
            if unsafe {
                create_hstr(
                    class_w.as_ptr(),
                    (class_w.len() - 1) as u32,
                    &raw mut hclass,
                )
            } < 0
            {
                return None;
            }
            let mut interop_raw: *mut c_void = null_mut();
            // SAFETY: Activates `ISystemMediaTransportControlsInterop` factory.
            let hr = unsafe {
                let r = ro_get_factory(hclass, &raw const IID_SMTC_INTEROP, &raw mut interop_raw);
                delete_hstr(hclass);
                r
            };
            if hr < 0 || interop_raw.is_null() {
                return None;
            }

            let mut smtc_raw: *mut c_void = null_mut();
            // SAFETY: `ISystemMediaTransportControlsInterop` slot 6 is `GetForWindow`; release factory after.
            let hr2 = unsafe {
                let obj = interop_raw.cast::<*const usize>();
                let vtbl = *obj;
                let get_for_window: unsafe extern "system" fn(
                    *mut c_void,
                    HWND,
                    *const Guid,
                    *mut *mut c_void,
                ) -> HRESULT = std::mem::transmute(*vtbl.add(6));
                let r = get_for_window(interop_raw, hwnd, &raw const IID_SMTC, &raw mut smtc_raw);
                let rel: unsafe extern "system" fn(*mut c_void) -> u32 =
                    std::mem::transmute(*vtbl.add(2));
                rel(interop_raw);
                r
            };
            if hr2 < 0 || smtc_raw.is_null() {
                return None;
            }
            let smtc = smtc_raw.cast::<*const usize>();

            let mut updater_raw: *mut c_void = null_mut();
            // SAFETY: `ISystemMediaTransportControls` slot 8 is `get_DisplayUpdater`.
            let hr3 = unsafe {
                let vtbl = *smtc;
                let get_up: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT =
                    std::mem::transmute(*vtbl.add(8));
                get_up(smtc_raw, &raw mut updater_raw)
            };
            if hr3 < 0 || updater_raw.is_null() {
                unsafe { Self::com_release(smtc) };
                return None;
            }

            let handler = Box::into_raw(Box::new(ButtonHandler {
                vtbl: &raw const BUTTON_HANDLER_VTBL,
                refs: AtomicU32::new(1),
                tx,
                wake,
            }));
            let mut token = 0i64;
            // SAFETY: Slot 32 is `add_ButtonPressed`; release our initial ref after registration.
            let hr4 = unsafe {
                let vtbl = *smtc;
                let add_bp: unsafe extern "system" fn(
                    *mut c_void,
                    *mut c_void,
                    *mut i64,
                ) -> HRESULT = std::mem::transmute(*vtbl.add(32));
                let r = add_bp(smtc_raw, handler.cast(), &raw mut token);
                bh_release(handler);
                r
            };
            if hr4 < 0 {
                token = 0;
            }

            Some(Self {
                _combase: combase,
                ro_get_factory,
                create_hstr,
                delete_hstr,
                smtc,
                updater: updater_raw.cast::<*const usize>(),
                token,
                last_video_id: String::new(),
                last_title: String::new(),
                last_channel: String::new(),
                last_status: -1,
                last_enabled: false,
            })
        }

        unsafe fn com_release(ptr: *mut *const usize) {
            if !ptr.is_null() {
                unsafe {
                    let vtbl = *ptr;
                    let rel: unsafe extern "system" fn(*mut c_void) -> u32 =
                        std::mem::transmute(*vtbl.add(2));
                    rel(ptr.cast());
                }
            }
        }

        fn put_bool(&self, slot: usize, val: bool) {
            // SAFETY: Calls verified `ISystemMediaTransportControls` boolean property setter slot.
            unsafe {
                let vtbl = *self.smtc;
                let f: unsafe extern "system" fn(*mut c_void, u8) -> HRESULT =
                    std::mem::transmute(*vtbl.add(slot));
                f(self.smtc.cast(), u8::from(val));
            }
        }

        fn clear(&mut self) {
            if !self.last_enabled && self.last_status == 0 {
                return;
            }
            self.last_enabled = false;
            self.last_status = 0;
            self.last_video_id.clear();
            self.last_title.clear();
            self.last_channel.clear();
            // SAFETY: Calls `DisplayUpdater::ClearAll` (slot 16), `Update` (slot 17), `put_PlaybackStatus(0)` (slot 7), `put_IsEnabled(false)` (slot 11).
            unsafe {
                let u_vtbl = *self.updater;
                let clear_all: unsafe extern "system" fn(*mut c_void) -> HRESULT =
                    std::mem::transmute(*u_vtbl.add(16));
                let update: unsafe extern "system" fn(*mut c_void) -> HRESULT =
                    std::mem::transmute(*u_vtbl.add(17));
                clear_all(self.updater.cast());
                update(self.updater.cast());

                let s_vtbl = *self.smtc;
                let put_st: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT =
                    std::mem::transmute(*s_vtbl.add(7));
                put_st(self.smtc.cast(), 0);
            }
            self.put_bool(11, false);
        }

        fn sync(&mut self, enabled: bool, snap: &MediaSnapshot) {
            if !enabled || !snap.has_media || snap.private_mode {
                self.clear();
                return;
            }
            if !self.last_enabled {
                self.last_enabled = true;
                self.put_bool(11, true); // IsEnabled
                self.put_bool(13, true); // IsPlayEnabled
                self.put_bool(15, true); // IsStopEnabled
                self.put_bool(17, true); // IsPauseEnabled
            }
            self.put_bool(25, snap.can_prev); // IsPreviousEnabled
            self.put_bool(27, snap.can_next); // IsNextEnabled

            let status = if snap.playing && !snap.paused {
                3 // Playing
            } else if snap.paused {
                4 // Paused
            } else {
                2 // Stopped
            };
            if status != self.last_status {
                self.last_status = status;
                // SAFETY: Slot 7 is `put_PlaybackStatus`.
                unsafe {
                    let vtbl = *self.smtc;
                    let put_st: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT =
                        std::mem::transmute(*vtbl.add(7));
                    put_st(self.smtc.cast(), status);
                }
            }

            if snap.video_id != self.last_video_id
                || snap.title != self.last_title
                || snap.channel != self.last_channel
            {
                let vid_changed = snap.video_id != self.last_video_id;
                self.last_video_id.clone_from(&snap.video_id);
                self.last_title.clone_from(&snap.title);
                self.last_channel.clone_from(&snap.channel);
                let title_w = to_wide(&snap.title);
                let chan_w = to_wide(&snap.channel);
                let app_id_w = to_wide("yt-rs");
                // SAFETY: Updates `DisplayUpdater` type=Video(2), AppMediaId, `VideoProperties`, optional Thumbnail, and calls `Update()`.
                unsafe {
                    let u_vtbl = *self.updater;
                    let put_type: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT =
                        std::mem::transmute(*u_vtbl.add(7));
                    put_type(self.updater.cast(), 2);

                    let put_app_id: unsafe extern "system" fn(*mut c_void, HSTRING) -> HRESULT =
                        std::mem::transmute(*u_vtbl.add(9));
                    let mut h_app: HSTRING = null_mut();
                    if (self.create_hstr)(
                        app_id_w.as_ptr(),
                        (app_id_w.len() - 1) as u32,
                        &raw mut h_app,
                    ) >= 0
                    {
                        put_app_id(self.updater.cast(), h_app);
                        (self.delete_hstr)(h_app);
                    }

                    let get_vp: unsafe extern "system" fn(
                        *mut c_void,
                        *mut *mut c_void,
                    ) -> HRESULT = std::mem::transmute(*u_vtbl.add(13));
                    let mut vp_raw: *mut c_void = null_mut();
                    if get_vp(self.updater.cast(), &raw mut vp_raw) >= 0 && !vp_raw.is_null() {
                        let vp = vp_raw.cast::<*const usize>();
                        let vp_vtbl = *vp;
                        let put_title: unsafe extern "system" fn(*mut c_void, HSTRING) -> HRESULT =
                            std::mem::transmute(*vp_vtbl.add(7));
                        let put_sub: unsafe extern "system" fn(*mut c_void, HSTRING) -> HRESULT =
                            std::mem::transmute(*vp_vtbl.add(9));
                        let mut h_title: HSTRING = null_mut();
                        let mut h_sub: HSTRING = null_mut();
                        if (self.create_hstr)(
                            title_w.as_ptr(),
                            (title_w.len() - 1) as u32,
                            &raw mut h_title,
                        ) >= 0
                        {
                            put_title(vp_raw, h_title);
                            (self.delete_hstr)(h_title);
                        }
                        if (self.create_hstr)(
                            chan_w.as_ptr(),
                            (chan_w.len() - 1) as u32,
                            &raw mut h_sub,
                        ) >= 0
                        {
                            put_sub(vp_raw, h_sub);
                            (self.delete_hstr)(h_sub);
                        }
                        Self::com_release(vp);
                    }
                    if vid_changed {
                        let vid = &snap.video_id;
                        let thumb_url = crate::api::is_video_id(vid)
                            .then(|| format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg"));
                        self.set_thumbnail_url(thumb_url.as_deref());
                    }
                    let update: unsafe extern "system" fn(*mut c_void) -> HRESULT =
                        std::mem::transmute(*u_vtbl.add(17));
                    update(self.updater.cast());
                }
            }
        }

        unsafe fn set_thumbnail_url(&self, url: Option<&str>) {
            let u_vtbl = unsafe { *self.updater };
            let put_thumb: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT =
                unsafe { std::mem::transmute(*u_vtbl.add(11)) };
            let Some(url) = url else {
                unsafe { put_thumb(self.updater.cast(), null_mut()) };
                return;
            };

            let make_hstr = |s: &str| -> Option<HSTRING> {
                let w = to_wide(s);
                let mut h: HSTRING = null_mut();
                let hr =
                    unsafe { (self.create_hstr)(w.as_ptr(), (w.len() - 1) as u32, &raw mut h) };
                (hr >= 0 && !h.is_null()).then_some(h)
            };

            let Some(h_uri_cls) = make_hstr("Windows.Foundation.Uri") else {
                return;
            };
            let mut uri_fac_raw: *mut c_void = null_mut();
            let hr_uf = unsafe {
                let r = (self.ro_get_factory)(
                    h_uri_cls,
                    &raw const IID_IURI_FACTORY,
                    &raw mut uri_fac_raw,
                );
                (self.delete_hstr)(h_uri_cls);
                r
            };
            if hr_uf < 0 || uri_fac_raw.is_null() {
                return;
            }
            let uri_fac = uri_fac_raw.cast::<*const usize>();

            let mut uri_raw: *mut c_void = null_mut();
            if let Some(h_url) = make_hstr(url) {
                unsafe {
                    let f_vtbl = *uri_fac;
                    let create_uri: unsafe extern "system" fn(
                        *mut c_void,
                        HSTRING,
                        *mut *mut c_void,
                    ) -> HRESULT = std::mem::transmute(*f_vtbl.add(6));
                    let _ = create_uri(uri_fac_raw, h_url, &raw mut uri_raw);
                    (self.delete_hstr)(h_url);
                }
            }
            unsafe { Self::com_release(uri_fac) };
            if uri_raw.is_null() {
                return;
            }
            let uri_obj = uri_raw.cast::<*const usize>();

            let Some(h_ras_cls) = make_hstr("Windows.Storage.Streams.RandomAccessStreamReference")
            else {
                unsafe { Self::com_release(uri_obj) };
                return;
            };
            let mut ras_fac_raw: *mut c_void = null_mut();
            let hr_rf = unsafe {
                let r = (self.ro_get_factory)(
                    h_ras_cls,
                    &raw const IID_RAS_REF_STATICS,
                    &raw mut ras_fac_raw,
                );
                (self.delete_hstr)(h_ras_cls);
                r
            };
            if hr_rf < 0 || ras_fac_raw.is_null() {
                unsafe { Self::com_release(uri_obj) };
                return;
            }
            let ras_fac = ras_fac_raw.cast::<*const usize>();

            let mut stream_ref_raw: *mut c_void = null_mut();
            unsafe {
                let r_vtbl = *ras_fac;
                let from_uri: unsafe extern "system" fn(
                    *mut c_void,
                    *mut c_void,
                    *mut *mut c_void,
                ) -> HRESULT = std::mem::transmute(*r_vtbl.add(7));
                if from_uri(ras_fac_raw, uri_raw, &raw mut stream_ref_raw) >= 0
                    && !stream_ref_raw.is_null()
                {
                    put_thumb(self.updater.cast(), stream_ref_raw);
                    Self::com_release(stream_ref_raw.cast::<*const usize>());
                }
                Self::com_release(ras_fac);
                Self::com_release(uri_obj);
            }
        }
    }

    impl Drop for WinSmtc {
        fn drop(&mut self) {
            self.clear();
            // SAFETY: Unregisters ButtonPressed handler and releases COM interfaces.
            unsafe {
                if self.token != 0 {
                    let vtbl = *self.smtc;
                    let rem: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT =
                        std::mem::transmute(*vtbl.add(33));
                    rem(self.smtc.cast(), self.token);
                    self.token = 0;
                }
                Self::com_release(self.updater);
                Self::com_release(self.smtc);
            }
        }
    }

    /// WinRT toast backend (WIN-DESKTOP-003). Microsoft's `Shell_NotifyIconW`
    /// remarks document that on Windows 11 legacy balloons are transient banners
    /// that "will not be displayed in the Notification Center", and "How to enable
    /// desktop toast notifications through an AppUserModelID" requires a Start-Menu
    /// shortcut stamped with the AUMID or the platform silently drops every toast
    /// from a classic desktop app. This notifier delivers regular platform toasts
    /// attributed to `APP_USER_MODEL_ID`: visible banner plus a retained
    /// Notification Center entry.
    struct WinToast {
        _combase: Library,
        create_hstr: unsafe extern "system" fn(*const u16, u32, *mut HSTRING) -> HRESULT,
        delete_hstr: unsafe extern "system" fn(HSTRING) -> HRESULT,
        ro_get_factory:
            unsafe extern "system" fn(HSTRING, *const Guid, *mut *mut c_void) -> HRESULT,
        notifier: *mut *const usize,
        health: ToastHealth,
    }

    impl WinToast {
        /// Resolves the toast factory entry points from `combase.dll` (strict
        /// System32 loading) and creates the process-AUMID notifier. `None` simply
        /// keeps the legacy balloon as the delivery backend.
        fn create() -> Option<Self> {
            let combase = crate::platform::load_system32_library("combase.dll").ok()?;
            type WinCreateStrFn =
                unsafe extern "system" fn(*const u16, u32, *mut HSTRING) -> HRESULT;
            type WinDeleteStrFn = unsafe extern "system" fn(HSTRING) -> HRESULT;
            type RoGetFactoryFn =
                unsafe extern "system" fn(HSTRING, *const Guid, *mut *mut c_void) -> HRESULT;
            // SAFETY: Resolves documented WinRT entry points from `combase.dll`.
            let (ro_get_factory, create_hstr, delete_hstr) = unsafe {
                let f1 = *combase
                    .get::<RoGetFactoryFn>(b"RoGetActivationFactory\0")
                    .ok()?;
                let f2 = *combase
                    .get::<WinCreateStrFn>(b"WindowsCreateString\0")
                    .ok()?;
                let f3 = *combase
                    .get::<WinDeleteStrFn>(b"WindowsDeleteString\0")
                    .ok()?;
                (f1, f2, f3)
            };

            let mut statics_raw: *mut c_void = null_mut();
            // SAFETY: Valid UTF-16 class name; the statics interface is requested by
            // GUID from the activation factory and released below.
            unsafe {
                let class_w = to_wide("Windows.UI.Notifications.ToastNotificationManager");
                let mut hclass: HSTRING = null_mut();
                if create_hstr(
                    class_w.as_ptr(),
                    (class_w.len() - 1) as u32,
                    &raw mut hclass,
                ) < 0
                {
                    return None;
                }
                let hr = ro_get_factory(hclass, &IID_TOAST_MANAGER_STATICS, &raw mut statics_raw);
                delete_hstr(hclass);
                if hr < 0 || statics_raw.is_null() {
                    return None;
                }
            }
            // `CreateToastNotifierWithId` is IToastNotificationManagerStatics slot 7.
            let mut notifier_raw: *mut c_void = null_mut();
            // SAFETY: The AUMID string matches the shortcut written by
            // `ensure_toast_shortcut`; notifier released in `Drop`.
            unsafe {
                let aumid_w = to_wide(APP_USER_MODEL_ID);
                let mut h_aumid: HSTRING = null_mut();
                let created = create_hstr(
                    aumid_w.as_ptr(),
                    (aumid_w.len() - 1) as u32,
                    &raw mut h_aumid,
                ) >= 0;
                let hr = if created {
                    let vtbl = *statics_raw.cast::<*const usize>();
                    let create_notifier: unsafe extern "system" fn(
                        *mut c_void,
                        HSTRING,
                        *mut *mut c_void,
                    ) -> HRESULT = std::mem::transmute(*vtbl.add(7));
                    let r = create_notifier(statics_raw, h_aumid, &raw mut notifier_raw);
                    delete_hstr(h_aumid);
                    r
                } else {
                    E_NOINTERFACE
                };
                WinSmtc::com_release(statics_raw.cast::<*const usize>());
                if hr < 0 || notifier_raw.is_null() {
                    return None;
                }
            }
            Some(Self {
                _combase: combase,
                create_hstr,
                delete_hstr,
                ro_get_factory,
                notifier: notifier_raw.cast(),
                health: ToastHealth::default(),
            })
        }

        fn ready(&self) -> bool {
            self.health.usable()
        }

        /// Shows one toast. A failed HRESULT permanently downgrades this session to
        /// the legacy balloon (no flapping), mirroring the taskbar tracker's
        /// HRESULT-checked caching.
        fn show(&mut self, xml: &str) -> bool {
            if !self.ready() {
                return false;
            }
            let ok = self.build_and_show(xml);
            self.health.record_result(ok);
            ok
        }

        fn build_and_show(&self, xml: &str) -> bool {
            let Some(doc) = self.load_xml_document(xml) else {
                return false;
            };
            // `IToastNotificationFactory::CreateToastNotification` is slot 6.
            let mut toast_raw: *mut c_void = null_mut();
            // SAFETY: Factory requested by GUID from combase and released below; the
            // document is consumed by the created notification.
            unsafe {
                let class_w = to_wide("Windows.UI.Notifications.ToastNotification");
                let mut hclass: HSTRING = null_mut();
                if (self.create_hstr)(
                    class_w.as_ptr(),
                    (class_w.len() - 1) as u32,
                    &raw mut hclass,
                ) < 0
                {
                    WinSmtc::com_release(doc);
                    return false;
                }
                let mut factory_raw: *mut c_void = null_mut();
                let hr_f = (self.ro_get_factory)(
                    hclass,
                    &IID_TOAST_NOTIFICATION_FACTORY,
                    &raw mut factory_raw,
                );
                (self.delete_hstr)(hclass);
                if hr_f < 0 || factory_raw.is_null() {
                    WinSmtc::com_release(doc);
                    return false;
                }
                let vtbl = *factory_raw.cast::<*const usize>();
                let create_toast: unsafe extern "system" fn(
                    *mut c_void,
                    *mut c_void,
                    *mut *mut c_void,
                ) -> HRESULT = std::mem::transmute(*vtbl.add(6));
                let hr_t = create_toast(factory_raw, doc.cast(), &raw mut toast_raw);
                WinSmtc::com_release(factory_raw.cast::<*const usize>());
                if hr_t < 0 || toast_raw.is_null() {
                    WinSmtc::com_release(doc);
                    return false;
                }
                // `IToastNotifier::Show` is slot 6.
                let n_vtbl = *self.notifier;
                let show: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT =
                    std::mem::transmute(*n_vtbl.add(6));
                let hr_show = show(self.notifier.cast(), toast_raw);
                WinSmtc::com_release(toast_raw.cast::<*const usize>());
                WinSmtc::com_release(doc);
                hr_show >= 0
            }
        }

        /// Activates `Windows.Data.Xml.Dom.XmlDocument`, loads the payload via
        /// `IXmlDocumentIO::LoadXml` (slot 6) and QIs the instance to `IXmlDocument`
        /// for the toast factory parameter.
        fn load_xml_document(&self, xml: &str) -> Option<*mut *const usize> {
            let mut instance_raw: *mut c_void = null_mut();
            // SAFETY: Standard WinRT activation via `IActivationFactory` (slot 6);
            // the instance and its interfaces are released in `Drop`-balanced order
            // inside this function.
            unsafe {
                let class_w = to_wide("Windows.Data.Xml.Dom.XmlDocument");
                let mut hclass: HSTRING = null_mut();
                if (self.create_hstr)(
                    class_w.as_ptr(),
                    (class_w.len() - 1) as u32,
                    &raw mut hclass,
                ) < 0
                {
                    return None;
                }
                let mut factory_raw: *mut c_void = null_mut();
                let hr_f =
                    (self.ro_get_factory)(hclass, &IID_ACTIVATION_FACTORY, &raw mut factory_raw);
                (self.delete_hstr)(hclass);
                if hr_f < 0 || factory_raw.is_null() {
                    return None;
                }
                let vtbl = *factory_raw.cast::<*const usize>();
                let activate: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT =
                    std::mem::transmute(*vtbl.add(6));
                let hr_a = activate(factory_raw, &raw mut instance_raw);
                WinSmtc::com_release(factory_raw.cast::<*const usize>());
                if hr_a < 0 || instance_raw.is_null() {
                    return None;
                }
            }
            let mut io_raw: *mut c_void = null_mut();
            // SAFETY: QI (slot 0) to `IXmlDocumentIO`, then `LoadXml` (slot 6) with a
            // transient HSTRING.
            let loaded = unsafe {
                let qi: unsafe extern "system" fn(
                    *mut c_void,
                    *const Guid,
                    *mut *mut c_void,
                ) -> HRESULT = std::mem::transmute(*(*instance_raw.cast::<*const usize>()).add(0));
                let hr_qi = qi(instance_raw, &IID_XML_DOCUMENT_IO, &raw mut io_raw);
                if hr_qi < 0 || io_raw.is_null() {
                    WinSmtc::com_release(instance_raw.cast::<*const usize>());
                    return None;
                }
                let xml_w = to_wide(xml);
                let mut hxml: HSTRING = null_mut();
                if (self.create_hstr)(xml_w.as_ptr(), (xml_w.len() - 1) as u32, &raw mut hxml) < 0 {
                    WinSmtc::com_release(io_raw.cast::<*const usize>());
                    WinSmtc::com_release(instance_raw.cast::<*const usize>());
                    return None;
                }
                let io_vtbl = *io_raw.cast::<*const usize>();
                let load_xml: unsafe extern "system" fn(*mut c_void, HSTRING) -> HRESULT =
                    std::mem::transmute(*io_vtbl.add(6));
                let hr_l = load_xml(io_raw, hxml);
                (self.delete_hstr)(hxml);
                WinSmtc::com_release(io_raw.cast::<*const usize>());
                hr_l >= 0
            };
            if !loaded {
                // SAFETY: releases the activation reference on the LoadXml failure path.
                unsafe { WinSmtc::com_release(instance_raw.cast::<*const usize>()) };
                return None;
            }
            let mut doc_raw: *mut c_void = null_mut();
            // SAFETY: Final QI to `IXmlDocument` for the factory parameter; the
            // instance reference is released after.
            unsafe {
                let qi: unsafe extern "system" fn(
                    *mut c_void,
                    *const Guid,
                    *mut *mut c_void,
                ) -> HRESULT = std::mem::transmute(*(*instance_raw.cast::<*const usize>()).add(0));
                let hr = qi(instance_raw, &IID_XML_DOCUMENT, &raw mut doc_raw);
                WinSmtc::com_release(instance_raw.cast::<*const usize>());
                if hr < 0 || doc_raw.is_null() {
                    return None;
                }
            }
            Some(doc_raw.cast())
        }
    }

    impl Drop for WinToast {
        fn drop(&mut self) {
            // SAFETY: Releases the cached notifier; balanced with `create`.
            unsafe { WinSmtc::com_release(self.notifier) };
        }
    }

    /// `PROPVARIANT` carrying `VT_LPWSTR` for `IPropertyStore::SetValue`
    /// (Windows copies the string; no COM allocator needed). Padded to the full
    /// 24-byte x64 `PROPVARIANT` size so the callee never over-reads the stack.
    #[repr(C)]
    struct PropVariantString {
        vt: u16,
        reserved: [u16; 3],
        value: *const u16,
        tail: [u64; 1],
    }

    /// Microsoft's documented pattern for enabling desktop toasts ("How to enable
    /// desktop toast notifications through an AppUserModelID"): a user-scoped
    /// Start-Menu shortcut carrying `System.AppUserModel.ID` must exist, or the
    /// toast platform silently drops every toast from a classic desktop app. The
    /// installer already creates the same AUMID shortcut; portable invocations get
    /// this lazily created one (created only when missing). Runs on the shell
    /// thread after STA COM initialization. Failure is silent: delivery then stays
    /// on the legacy balloon backend.
    fn ensure_toast_shortcut() {
        const INVALID_FILE_ATTRIBUTES: u32 = 0xFFFF_FFFF;
        const MAX_PATH_U16: u32 = 260;
        let mut appdata = [0u16; 260];
        // SAFETY: Bounded APPDATA query with a 260-unit buffer.
        let appdata_len = unsafe {
            GetEnvironmentVariableW(
                to_wide("APPDATA").as_ptr(),
                appdata.as_mut_ptr(),
                MAX_PATH_U16,
            )
        };
        if appdata_len == 0 || appdata_len >= 260 {
            return;
        }
        let programs = r"\Microsoft\Windows\Start Menu\Programs";
        let mut path: Vec<u16> = appdata[..appdata_len as usize].to_vec();
        path.extend_from_slice(&to_wide(&format!("{programs}\\yt-rs.lnk")));
        // The installer already stamps the same AUMID on its Start-Menu shortcut
        // (packaging/windows/yt-rs.iss), so installed builds keep a single entry.
        let mut installer_path: Vec<u16> = appdata[..appdata_len as usize].to_vec();
        installer_path.extend_from_slice(&to_wide(&format!("{programs}\\yt-rs\\yt-rs.lnk")));
        // SAFETY: Read-only attribute probes of user-scoped paths.
        if unsafe { GetFileAttributesW(path.as_ptr()) } != INVALID_FILE_ATTRIBUTES
            || unsafe { GetFileAttributesW(installer_path.as_ptr()) } != INVALID_FILE_ATTRIBUTES
        {
            return;
        }
        let mut exe = [0u16; 260];
        // SAFETY: Bounded module path query for the current executable.
        let exe_len = unsafe { GetModuleFileNameW(null_mut(), exe.as_mut_ptr(), MAX_PATH_U16) };
        if exe_len == 0 || exe_len >= 260 {
            return;
        }
        // SAFETY: The documented shortcut sequence: CoCreateInstance(CLSID_ShellLink)
        // -> SetPath -> IPropertyStore::SetValue(PKEY_AppUserModel_ID) -> Commit ->
        // IPersistFile::Save. Every interface is released on all exits.
        unsafe {
            let mut link_raw: *mut c_void = null_mut();
            if CoCreateInstance(
                &CLSID_SHELL_LINK,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_ISHELL_LINK_W,
                &raw mut link_raw,
            ) < 0
                || link_raw.is_null()
            {
                return;
            }
            let link_vtbl = *link_raw.cast::<*const usize>();
            // `IShellLinkW::SetPath` is slot 20.
            let set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT =
                std::mem::transmute(*link_vtbl.add(20));
            let hr_path = set_path(link_raw, exe.as_ptr());

            let mut store_raw: *mut c_void = null_mut();
            let qi: unsafe extern "system" fn(
                *mut c_void,
                *const Guid,
                *mut *mut c_void,
            ) -> HRESULT = std::mem::transmute(*link_vtbl.add(0));
            let hr_store = if hr_path >= 0 {
                qi(link_raw, &IID_IPROPERTY_STORE, &raw mut store_raw)
            } else {
                E_NOINTERFACE
            };

            let mut saved = false;
            if hr_store >= 0 && !store_raw.is_null() {
                let store_vtbl = *store_raw.cast::<*const usize>();
                let set_value: unsafe extern "system" fn(
                    *mut c_void,
                    *const PropertyKey,
                    *const PropVariantString,
                ) -> HRESULT = std::mem::transmute(*store_vtbl.add(4));
                let commit: unsafe extern "system" fn(*mut c_void) -> HRESULT =
                    std::mem::transmute(*store_vtbl.add(5));
                // VT_LPWSTR = 31; the AUMID must match `APP_USER_MODEL_ID` used for
                // `CreateToastNotifierWithId`.
                let aumid_w = to_wide(APP_USER_MODEL_ID);
                let prop = PropVariantString {
                    vt: 31,
                    reserved: [0; 3],
                    value: aumid_w.as_ptr(),
                    tail: [0; 1],
                };
                if set_value(store_raw, &PKEY_APP_USER_MODEL_ID, &prop) >= 0
                    && commit(store_raw) >= 0
                {
                    let mut file_raw: *mut c_void = null_mut();
                    let hr_file = qi(link_raw, &IID_IPERSIST_FILE, &raw mut file_raw);
                    if hr_file >= 0 && !file_raw.is_null() {
                        let file_vtbl = *file_raw.cast::<*const usize>();
                        // `IPersistFile::Save` is slot 6 (TRUE = remember).
                        let save: unsafe extern "system" fn(
                            *mut c_void,
                            *const u16,
                            i32,
                        ) -> HRESULT = std::mem::transmute(*file_vtbl.add(6));
                        saved = save(file_raw, path.as_ptr(), 1) >= 0;
                        WinSmtc::com_release(file_raw.cast::<*const usize>());
                    }
                }
                WinSmtc::com_release(store_raw.cast::<*const usize>());
            }
            WinSmtc::com_release(link_raw.cast::<*const usize>());
            let _ = saved;
        }
    }

    /// Callback context owned by the shell thread for
    /// `PowerRegisterSuspendResumeNotification` (WIN-DESKTOP-002).
    struct PowerNotifyContext {
        tx: Sender<PlatformEvent>,
        wake: Arc<dyn Fn() + Send + Sync>,
    }

    /// `DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS` (powrprof.h): callback + context pair.
    #[repr(C)]
    struct DeviceNotifySubscribeParameters {
        callback: unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> u32,
        context: *mut c_void,
    }

    /// Owns one `PowerRegisterSuspendResumeNotification` registration: the loaded
    /// powrprof.dll, the `HPOWERNOTIFY` and the leaked callback context, all released
    /// by `cleanup()` from `ShellState::cleanup` (both shutdown paths).
    struct PowerNotifyRegistration {
        _lib: Library,
        unreg: unsafe extern "system" fn(*mut c_void),
        handle: *mut c_void,
        ctx: *mut PowerNotifyContext,
    }

    impl PowerNotifyRegistration {
        unsafe fn cleanup(&mut self) {
            // SAFETY: `handle` came from `PowerRegisterSuspendResumeNotification`;
            // unregistering first guarantees the callback can no longer run before
            // the leaked context is reclaimed.
            if !self.handle.is_null() {
                unsafe { (self.unreg)(self.handle) };
                self.handle = null_mut();
            }
            if !self.ctx.is_null() {
                unsafe { drop(Box::from_raw(self.ctx)) };
                self.ctx = null_mut();
            }
        }
    }

    // SAFETY: Context pointer came from `Box::into_raw` in
    // `register_suspend_resume_notify` and stays valid until cleanup. Only thread-safe
    // primitives (mpsc sender + repaint request) are touched; the documented `Type`
    // values are PBT_APMSUSPEND / PBT_APMRESUMESUSPEND / PBT_APMRESUMEAUTOMATIC.
    unsafe extern "system" fn power_suspend_resume_callback(
        ctx: *mut c_void,
        kind: u32,
        _setting: *mut c_void,
    ) -> u32 {
        let ctx = unsafe { &*(ctx as *const PowerNotifyContext) };
        let ev = match kind as usize {
            PBT_APMSUSPEND => Some(PlatformEvent::SystemSuspend),
            PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC => Some(PlatformEvent::SystemResume),
            _ => None,
        };
        if let Some(ev) = ev
            && ctx.tx.send(ev).is_ok()
        {
            (ctx.wake)();
        }
        0 // ERROR_SUCCESS
    }

    /// Registers the documented suspend/resume callback (`PowerRegisterSuspendResumeNotification`,
    /// powerbase.h / powrprof.dll, Windows 8+) which delivers `PBT_APMSUSPEND` and
    /// `PBT_APMRESUMESUSPEND`/`PBT_APMRESUMEAUTOMATIC` through the callback on Modern
    /// Standby hosts where the legacy `WM_POWERBROADCAST` never reaches windows
    /// (observed in the 2026-12-18 smoke: Kernel-Power 506/507 confirmed sleep and
    /// wake while the shell HWND received no broadcast). WIN-DESKTOP-002. The legacy
    /// `WM_POWERBROADCAST` handler stays registered as the classic-S3 fallback; both
    /// paths emit the same idempotent `PlatformEvent`s.
    unsafe fn register_suspend_resume_notify(
        tx: Sender<PlatformEvent>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<PowerNotifyRegistration> {
        type PowerReg = unsafe extern "system" fn(u32, *mut c_void, *mut *mut c_void) -> u32;
        type PowerUnreg = unsafe extern "system" fn(*mut c_void);
        // `powrprof.dll` is resolved strictly from System32, mirroring wtsapi32.dll
        // (`load_system32_library` is a safe function; no unsafe block is needed).
        let lib = crate::platform::load_system32_library("powrprof.dll").ok()?;
        let reg = unsafe {
            *lib.get::<PowerReg>(b"PowerRegisterSuspendResumeNotification\0")
                .ok()?
        };
        let unreg = unsafe {
            *lib.get::<PowerUnreg>(b"PowerUnregisterSuspendResumeNotification\0")
                .ok()?
        };
        let ctx = Box::into_raw(Box::new(PowerNotifyContext { tx, wake }));
        let mut params = DeviceNotifySubscribeParameters {
            callback: power_suspend_resume_callback,
            context: ctx.cast(),
        };
        let mut handle: *mut c_void = null_mut();
        // SAFETY: `DEVICE_NOTIFY_CALLBACK` (2) with a `DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS`
        // recipient per powerbase.h; returns ERROR_SUCCESS (0) on success.
        let ok = unsafe {
            reg(
                DEVICE_NOTIFY_CALLBACK,
                (&raw mut params).cast(),
                &raw mut handle,
            ) == 0
        };
        if ok {
            Some(PowerNotifyRegistration {
                _lib: lib,
                unreg,
                handle,
                ctx,
            })
        } else {
            // SAFETY: registration failed; reclaim the unused context.
            unsafe { drop(Box::from_raw(ctx)) };
            None
        }
    }

    struct ShellState {
        hwnd: HWND,
        icon: HICON,
        tx: Sender<PlatformEvent>,
        wake: Arc<dyn Fn() + Send + Sync>,
        cmd_rx: Receiver<ShellCommand>,
        tray_added: bool,
        smtc_enabled: bool,
        media: MediaSnapshot,
        last_notify_route: String,
        hotkey_ids: HashMap<i32, String>,
        smtc: Option<WinSmtc>,
        toast: Option<WinToast>,
        _wts_lib: Option<Library>,
        wts_unreg: Option<unsafe extern "system" fn(HWND) -> i32>,
        power_notify: Option<PowerNotifyRegistration>,
    }

    impl ShellState {
        fn emit(&self, ev: PlatformEvent) {
            if self.tx.send(ev).is_ok() {
                (self.wake)();
            }
        }

        fn ensure_tray(&mut self, want: bool) {
            if want == self.tray_added {
                return;
            }
            let mut nid = self.base_nid();
            if want {
                nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
                self.fill_tooltip(&mut nid);
                // SAFETY: Registers tray icon bound to our hidden shell HWND.
                if unsafe { Shell_NotifyIconW(NIM_ADD, &raw mut nid) } != 0 {
                    self.tray_added = true;
                }
            } else {
                // SAFETY: Removes tray icon cleanly without leaving a ghost icon.
                unsafe { Shell_NotifyIconW(NIM_DELETE, &raw mut nid) };
                self.tray_added = false;
            }
        }

        fn base_nid(&self) -> NotifyIconDataW {
            NotifyIconDataW {
                cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
                hwnd: self.hwnd,
                u_id: 1,
                u_flags: 0,
                u_callback_message: WM_TRAY_ICON,
                h_icon: self.icon,
                sz_tip: [0; 128],
                dw_state: 0,
                dw_state_mask: 0,
                sz_info: [0; 256],
                u_timeout_or_version: 0,
                sz_info_title: [0; 64],
                dw_info_flags: 0,
                guid_item: GUID_ZERO,
                h_balloon_icon: null_mut(),
            }
        }

        fn fill_tooltip(&self, nid: &mut NotifyIconDataW) {
            let tip = if self.media.private_mode {
                "yt-rs (Private Session)".to_owned()
            } else if self.media.has_media && !self.media.title.is_empty() {
                let st = if self.media.paused {
                    "Paused"
                } else {
                    "Playing"
                };
                format!("yt-rs — {st}: {}", self.media.title)
            } else {
                "yt-rs".to_owned()
            };
            copy_wide_into(&mut nid.sz_tip, &tip);
        }

        fn refresh_tray_tip(&self) {
            if !self.tray_added {
                return;
            }
            let mut nid = self.base_nid();
            nid.u_flags = NIF_TIP;
            self.fill_tooltip(&mut nid);
            // SAFETY: Updates existing tray icon tooltip.
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw mut nid) };
        }

        /// Delivers a desktop notification. A WinRT toast attributed to the AUMID is
        /// preferred (banner + retained Notification Center entry, WIN-DESKTOP-003);
        /// the legacy balloon remains the fallback. Toast activation launches the
        /// AUMID shortcut's target, which the single-instance forwarder routes back
        /// to the running app.
        /// ponytail: no ToastActivatorCLSID is registered, so toasts cannot carry the
        /// notification route; upgrade when deep-linked activation is needed.
        fn show_notification(&mut self, title: &str, body: &str, route: String) {
            let toast_ready = self.toast.as_ref().is_some_and(WinToast::ready);
            // The balloon arm self-heals a missing tray icon, so it stays a viable
            // fallback whenever the toast pipeline is not ready.
            let backend = pick_notification_backend(toast_ready, true);
            if crate::diagnostics::trace_enabled() {
                eprintln!("[yt-rs shell] notification backend: {backend:?}");
            }
            if backend == NotificationBackend::WinRtToast
                && let Some(toast) = &mut self.toast
                && toast.show(&toast_notification_xml(title, body))
            {
                return;
            }
            self.show_balloon(title, body, route);
        }

        fn show_balloon(&mut self, title: &str, body: &str, route: String) {
            if !self.tray_added {
                self.ensure_tray(true);
            }
            if !self.tray_added {
                return;
            }
            self.last_notify_route = route;
            let mut nid = self.base_nid();
            nid.u_flags = NIF_INFO;
            nid.dw_info_flags = NIIF_INFO;
            copy_wide_into(&mut nid.sz_info_title, title);
            copy_wide_into(&mut nid.sz_info, body);
            // SAFETY: Displays Win32 shell notification via owned tray icon.
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw mut nid) };
        }

        fn show_tray_menu(&mut self) {
            // SAFETY: Standard Win32 popup menu attached to our shell HWND.
            unsafe {
                let menu = CreatePopupMenu();
                if menu.is_null() {
                    return;
                }
                let add = |flags: u32, id: usize, label: &str| {
                    let w = to_wide(label);
                    AppendMenuW(menu, flags, id, w.as_ptr());
                };
                add(MF_STRING, MENU_RESTORE, "Open / Restore yt-rs");
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                let play_lbl = if self.media.paused { "Play" } else { "Pause" };
                let media_flags = if self.media.has_media {
                    MF_STRING
                } else {
                    MF_STRING | MF_GRAYED
                };
                add(media_flags, MENU_PLAY_PAUSE, play_lbl);
                add(
                    if self.media.can_prev {
                        MF_STRING
                    } else {
                        MF_STRING | MF_GRAYED
                    },
                    MENU_PREV,
                    "Previous Video",
                );
                add(
                    if self.media.can_next {
                        MF_STRING
                    } else {
                        MF_STRING | MF_GRAYED
                    },
                    MENU_NEXT,
                    "Next Video",
                );
                add(media_flags, MENU_STOP, "Stop Playback");
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                add(
                    if self.media.pip_active {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING
                    },
                    MENU_PIP,
                    "Picture-in-Picture",
                );
                add(
                    if self.media.always_on_top {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING
                    },
                    MENU_ON_TOP,
                    "Always on Top",
                );
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                add(MF_STRING, MENU_QUIT, "Exit yt-rs");

                let mut pt = Point::default();
                GetCursorPos(&raw mut pt);
                SetForegroundWindow(self.hwnd);
                let cmd = TrackPopupMenu(
                    menu,
                    TPM_RIGHTBUTTON | TPM_RETURNCMD,
                    pt.x,
                    pt.y,
                    0,
                    self.hwnd,
                    null(),
                ) as usize;
                DestroyMenu(menu);

                match cmd {
                    MENU_RESTORE => self.emit(PlatformEvent::TrayRestore),
                    MENU_PLAY_PAUSE => self.emit(PlatformEvent::MediaPlayPause),
                    MENU_PREV => self.emit(PlatformEvent::MediaPrev),
                    MENU_NEXT => self.emit(PlatformEvent::MediaNext),
                    MENU_STOP => self.emit(PlatformEvent::MediaStop),
                    MENU_PIP => self.emit(PlatformEvent::TrayTogglePip),
                    MENU_ON_TOP => self.emit(PlatformEvent::TrayToggleAlwaysOnTop),
                    MENU_QUIT => self.emit(PlatformEvent::TrayQuit),
                    _ => {}
                }
            }
        }

        fn apply_hotkeys(&mut self, specs: Vec<GlobalHotkeySpec>) {
            for id in self.hotkey_ids.keys().copied() {
                // SAFETY: Unregisters previously registered hotkey ID on owned HWND.
                unsafe { UnregisterHotKey(self.hwnd, id) };
            }
            self.hotkey_ids.clear();
            for (idx, spec) in specs.into_iter().enumerate() {
                let id = (idx as i32) + 1;
                // SAFETY: Registers optional user-enabled global hotkey via OS API (never a hook).
                if unsafe { RegisterHotKey(self.hwnd, id, spec.win_mods, spec.win_vk) } != 0 {
                    self.hotkey_ids.insert(id, spec.action_id);
                }
            }
        }

        fn sync_media_outputs(&mut self) {
            self.refresh_tray_tip();
            if self.smtc_enabled && self.smtc.is_none() {
                self.smtc = WinSmtc::create(self.hwnd, self.tx.clone(), Arc::clone(&self.wake));
            }
            if let Some(smtc) = &mut self.smtc {
                smtc.sync(self.smtc_enabled, &self.media);
            }
        }

        fn process_commands(&mut self) {
            while let Ok(cmd) = self.cmd_rx.try_recv() {
                match cmd {
                    ShellCommand::SetTrayEnabled(on) => {
                        self.ensure_tray(on);
                    }
                    ShellCommand::SetSmtcEnabled(on) => {
                        self.smtc_enabled = on;
                        if !on && let Some(smtc) = &mut self.smtc {
                            smtc.clear();
                        }
                        self.sync_media_outputs();
                    }
                    ShellCommand::UpdateMedia(snap) => {
                        self.media = snap;
                        self.sync_media_outputs();
                    }
                    ShellCommand::ShowNotification { title, body, route } => {
                        self.show_notification(&title, &body, route);
                    }
                    ShellCommand::SetGlobalHotkeys(specs) => {
                        self.apply_hotkeys(specs);
                    }
                    ShellCommand::Shutdown => {
                        self.cleanup();
                        // SAFETY: Destroys hidden shell window to end `GetMessageW` loop cleanly.
                        unsafe { DestroyWindow(self.hwnd) };
                        return;
                    }
                }
            }
        }

        fn cleanup(&mut self) {
            self.apply_hotkeys(Vec::new());
            self.ensure_tray(false);
            if let Some(mut smtc) = self.smtc.take() {
                smtc.clear();
            }
            if let Some(unreg) = self.wts_unreg.take() {
                // SAFETY: Unregisters WTS session lock/unlock notification on owned HWND.
                unsafe { unreg(self.hwnd) };
            }
            if let Some(mut power) = self.power_notify.take() {
                // SAFETY: Balanced with `register_suspend_resume_notify`.
                unsafe { power.cleanup() };
            }
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            let ptr = GetWindowLongPtrW(hwnd, -21 /* GWLP_USERDATA */) as *mut ShellState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                match msg {
                    WM_SHELL_CMD => {
                        st.process_commands();
                        return 0;
                    }
                    WM_TRAY_ICON => {
                        let ev = (l_param as u32) & 0xFFFF;
                        match ev {
                            WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                                st.emit(PlatformEvent::TrayRestore);
                            }
                            WM_RBUTTONUP => {
                                st.show_tray_menu();
                            }
                            NIN_BALLOONUSERCLICK => {
                                if !st.last_notify_route.is_empty() {
                                    let route = st.last_notify_route.clone();
                                    st.emit(PlatformEvent::NotificationClicked(route));
                                } else {
                                    st.emit(PlatformEvent::TrayRestore);
                                }
                            }
                            _ => {}
                        }
                        return 0;
                    }
                    WM_HOTKEY => {
                        if let Some(action_id) = st.hotkey_ids.get(&(w_param as i32)).cloned() {
                            st.emit(PlatformEvent::GlobalHotkey(action_id));
                        }
                        return 0;
                    }
                    WM_APPCOMMAND => {
                        let cmd = (((l_param as u32) >> 16) & 0x0FFF) as u16;
                        match cmd {
                            APPCOMMAND_MEDIA_PLAY => st.emit(PlatformEvent::MediaPlay),
                            APPCOMMAND_MEDIA_PAUSE => st.emit(PlatformEvent::MediaPause),
                            APPCOMMAND_MEDIA_PLAY_PAUSE => st.emit(PlatformEvent::MediaPlayPause),
                            APPCOMMAND_MEDIA_STOP => st.emit(PlatformEvent::MediaStop),
                            APPCOMMAND_MEDIA_NEXTTRACK => st.emit(PlatformEvent::MediaNext),
                            APPCOMMAND_MEDIA_PREVIOUSTRACK => st.emit(PlatformEvent::MediaPrev),
                            _ => {}
                        }
                        return 1;
                    }
                    WM_POWERBROADCAST => {
                        match w_param {
                            PBT_APMSUSPEND => st.emit(PlatformEvent::SystemSuspend),
                            PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC => {
                                st.emit(PlatformEvent::SystemResume);
                            }
                            _ => {}
                        }
                        return 1;
                    }
                    WM_WTSSESSION_CHANGE => {
                        match w_param {
                            WTS_SESSION_LOCK => st.emit(PlatformEvent::SessionLocked),
                            WTS_SESSION_UNLOCK => st.emit(PlatformEvent::SessionUnlocked),
                            _ => {}
                        }
                        return 0;
                    }
                    WM_DISPLAYCHANGE => {
                        st.emit(PlatformEvent::DisplayChanged);
                        return 0;
                    }
                    WM_COMMAND => return 0,
                    WM_DESTROY => {
                        PostQuitMessage(0);
                        return 0;
                    }
                    _ => {}
                }
            }
            DefWindowProcW(hwnd, msg, w_param, l_param)
        }));
        res.unwrap_or(0)
    }

    pub struct WinShellHandle {
        cmd_tx: Mutex<Option<Sender<ShellCommand>>>,
        hwnd: Arc<AtomicIsize>,
        thread: Option<JoinHandle<()>>,
    }

    impl WinShellHandle {
        pub fn start(tx: Sender<PlatformEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
            let (cmd_tx, cmd_rx) = mpsc::channel::<ShellCommand>();
            let (ready_tx, ready_rx) = mpsc::channel::<isize>();
            let hwnd_atomic = Arc::new(AtomicIsize::new(0));
            let hwnd_clone = Arc::clone(&hwnd_atomic);

            let thread = thread::Builder::new()
                .name("yt-rs-win-shell".into())
                .spawn(move || {
                    // SAFETY: STA COM initialization on dedicated Win32 message-pump thread.
                    let com_ok =
                        unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED) >= 0 };
                    let class_name = to_wide("yt-rs-native-shell-v1");
                    let title = to_wide("yt-rs");
                    // SAFETY: build.rs embeds icon resource 1. LoadIconW returns a
                    // shared handle owned by Windows for the life of this module.
                    let hinst = unsafe { GetModuleHandleW(null()) };
                    let icon = unsafe { LoadIconW(hinst, std::ptr::without_provenance(1)) };
                    // SAFETY: Registers window class and creates hidden top-level broadcast-receiving HWND.
                    let hwnd = unsafe {
                        let wc = WndClassExW {
                            cb_size: std::mem::size_of::<WndClassExW>() as u32,
                            style: 0,
                            lpfn_wnd_proc: wnd_proc,
                            cb_cls_extra: 0,
                            cb_wnd_extra: 0,
                            h_instance: hinst,
                            h_icon: icon,
                            h_cursor: null_mut(),
                            hbr_background: null_mut(),
                            lpsz_menu_name: null(),
                            lpsz_class_name: class_name.as_ptr(),
                            h_icon_sm: icon,
                        };
                        RegisterClassExW(&raw const wc);
                        CreateWindowExW(
                            0,
                            class_name.as_ptr(),
                            title.as_ptr(),
                            0,
                            0,
                            0,
                            0,
                            0,
                            null_mut(),
                            null_mut(),
                            hinst,
                            null_mut(),
                        )
                    };
                    if hwnd.is_null() {
                        let _ = ready_tx.send(0);
                        if com_ok {
                            // SAFETY: Balanced with `CoInitializeEx`.
                            unsafe { CoUninitialize() };
                        }
                        return;
                    }

                    // Dynamically load wtsapi32.dll strictly from System32 for session lock/unlock events.
                    let (wts_lib, wts_unreg) = unsafe {
                        if let Ok(lib) = crate::platform::load_system32_library("wtsapi32.dll") {
                            type WtsReg = unsafe extern "system" fn(HWND, u32) -> i32;
                            type WtsUnreg = unsafe extern "system" fn(HWND) -> i32;
                            let reg_ok = lib
                                .get::<WtsReg>(b"WTSRegisterSessionNotification\0")
                                .is_ok_and(|f| f(hwnd, NOTIFY_FOR_THIS_SESSION) != 0);
                            let unreg = if reg_ok {
                                lib.get::<WtsUnreg>(b"WTSUnRegisterSessionNotification\0")
                                    .ok()
                                    .map(|f| *f)
                            } else {
                                None
                            };
                            (Some(lib), unreg)
                        } else {
                            (None, None)
                        }
                    };

                    // Modern Standby hosts do not reliably deliver the legacy WM_POWERBROADCAST
                    // suspend/resume broadcast to windows (2026-12-18 smoke: Kernel-Power
                    // 506/507 confirmed sleep and wake while the shell HWND received nothing),
                    // so also register the documented suspend/resume callback
                    // (WIN-DESKTOP-002). The wnd_proc WM_POWERBROADCAST arm stays as the
                    // classic-S3 fallback; both emit the same idempotent events.
                    let power_notify =
                        unsafe { register_suspend_resume_notify(tx.clone(), Arc::clone(&wake)) };

                    // WIN-DESKTOP-003: Microsoft requires the AUMID Start-Menu shortcut
                    // to exist before the first toast, so both setup steps run at
                    // shell-thread startup (STA COM already initialized above).
                    ensure_toast_shortcut();
                    let toast = WinToast::create();

                    let mut state = Box::new(ShellState {
                        hwnd,
                        icon,
                        tx,
                        wake,
                        cmd_rx,
                        tray_added: false,
                        smtc_enabled: false,
                        media: MediaSnapshot::default(),
                        last_notify_route: String::new(),
                        hotkey_ids: HashMap::new(),
                        smtc: None,
                        toast,
                        _wts_lib: wts_lib,
                        wts_unreg,
                        power_notify,
                    });

                    // SAFETY: Stores pointer to boxed `ShellState` in `GWLP_USERDATA` for lifetime of message loop.
                    unsafe {
                        SetWindowLongPtrW(hwnd, -21, (&raw mut *state) as isize);
                    }
                    hwnd_clone.store(hwnd as isize, Ordering::SeqCst);
                    let _ = ready_tx.send(hwnd as isize);

                    let mut msg = Msg {
                        hwnd: null_mut(),
                        message: 0,
                        w_param: 0,
                        l_param: 0,
                        time: 0,
                        pt: Point::default(),
                    };
                    // Event-driven Win32 message loop: 0% CPU while idle.
                    // SAFETY: Standard Win32 `GetMessageW` / `DispatchMessageW` loop on thread-owned HWND.
                    unsafe {
                        while GetMessageW(&raw mut msg, null_mut(), 0, 0) > 0 {
                            TranslateMessage(&raw const msg);
                            DispatchMessageW(&raw const msg);
                        }
                        SetWindowLongPtrW(hwnd, -21, 0);
                    }
                    state.cleanup();
                    drop(state);
                    // SAFETY: Unregisters window class and uninitializes COM on worker exit.
                    unsafe {
                        UnregisterClassW(class_name.as_ptr(), hinst);
                        if com_ok {
                            CoUninitialize();
                        }
                    }
                })
                .ok()?;

            if ready_rx.recv().ok().unwrap_or(0) == 0 {
                let _ = thread.join();
                return None;
            }
            Some(Self {
                cmd_tx: Mutex::new(Some(cmd_tx)),
                hwnd: hwnd_atomic,
                thread: Some(thread),
            })
        }

        pub fn send(&self, cmd: ShellCommand) {
            if let Ok(guard) = self.cmd_tx.lock()
                && let Some(tx) = guard.as_ref()
                && tx.send(cmd).is_ok()
            {
                let h = self.hwnd.load(Ordering::SeqCst) as HWND;
                if !h.is_null() {
                    // SAFETY: Wakes the event-driven shell thread via `PostMessageW`.
                    unsafe { PostMessageW(h, WM_SHELL_CMD, 0, 0) };
                }
            }
        }

        pub fn shutdown(&mut self) {
            self.send(ShellCommand::Shutdown);
            if let Ok(mut guard) = self.cmd_tx.lock() {
                guard.take();
            }
            if let Some(h) = self.thread.take() {
                let _ = h.join();
            }
        }
    }

    impl Drop for WinShellHandle {
        fn drop(&mut self) {
            self.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn playing_snap(pos: f64, dur: f64) -> MediaSnapshot {
        MediaSnapshot {
            video_id: "aqz-KE-bpKQ".to_owned(),
            title: "Big Buck Bunny".to_owned(),
            channel: "Blender".to_owned(),
            playing: true,
            duration_secs: dur,
            position_secs: pos,
            has_media: true,
            ..Default::default()
        }
    }

    #[test]
    fn compute_taskbar_state_covers_playback_loading_paused_live_and_private() {
        let snap = playing_snap(50.0, 200.0);
        assert_eq!(
            compute_taskbar_state(true, &snap),
            TaskbarState {
                state: TASKBAR_NORMAL,
                permille: 250,
            }
        );
        assert_eq!(
            compute_taskbar_state(false, &snap),
            TaskbarState {
                state: TASKBAR_NO_PROGRESS,
                permille: 0,
            }
        );

        let mut paused = snap.clone();
        paused.paused = true;
        assert_eq!(
            compute_taskbar_state(true, &paused),
            TaskbarState {
                state: TASKBAR_PAUSED,
                permille: 250,
            }
        );

        let mut loading = snap.clone();
        loading.loading = true;
        assert_eq!(
            compute_taskbar_state(true, &loading),
            TaskbarState {
                state: TASKBAR_INDETERMINATE,
                permille: 0,
            }
        );

        let mut live = snap.clone();
        live.is_live = true;
        assert_eq!(
            compute_taskbar_state(true, &live),
            TaskbarState {
                state: TASKBAR_NO_PROGRESS,
                permille: 0,
            }
        );

        let mut private = snap;
        private.private_mode = true;
        assert_eq!(
            compute_taskbar_state(true, &private),
            TaskbarState {
                state: TASKBAR_NO_PROGRESS,
                permille: 0,
            }
        );
    }

    #[test]
    fn taskbar_tracker_defers_until_button_created_retries_on_hresult_error_and_reapplies() {
        let mut tracker = TaskbarProgressTracker::new(false);
        let active = TaskbarState {
            state: TASKBAR_NORMAL,
            permille: 250,
        };
        tracker.set_desired(active);
        // Before TaskbarButtonCreated arrives, COM calls must not fire or poison cache.
        assert_eq!(tracker.plan_sync(), None);

        // Once TaskbarButtonCreated arrives, both state and value are scheduled.
        tracker.on_button_created();
        assert_eq!(
            tracker.plan_sync(),
            Some(TaskbarSyncPlan {
                apply_state: true,
                apply_value: true,
            })
        );

        // Failed SetProgressState must NOT cache applied state, so next tick retries.
        tracker.record_result(false, false);
        assert_eq!(
            tracker.plan_sync(),
            Some(TaskbarSyncPlan {
                apply_state: true,
                apply_value: true,
            })
        );

        // If state succeeds but value fails, only value is retried.
        tracker.record_result(true, false);
        assert_eq!(
            tracker.plan_sync(),
            Some(TaskbarSyncPlan {
                apply_state: false,
                apply_value: true,
            })
        );

        // Once both succeed, identical state/permille produces no redundant COM calls.
        tracker.record_result(true, true);
        assert_eq!(tracker.plan_sync(), None);

        // Explorer restart delivers TaskbarButtonCreated again, forcing full re-apply.
        tracker.on_button_created();
        assert_eq!(
            tracker.plan_sync(),
            Some(TaskbarSyncPlan {
                apply_state: true,
                apply_value: true,
            })
        );
    }

    #[test]
    fn main_app_window_title_filter_matches_main_and_rejects_pip_and_helpers() {
        assert!(is_main_app_window_title("yt-rs"));
        assert!(is_main_app_window_title("yt-rs (Safe Mode)"));
        assert!(is_main_app_window_title("yt-rs (Private Session)"));
        assert!(is_main_app_window_title("Big Buck Bunny — yt-rs"));
        assert!(is_main_app_window_title(
            "[Audio] Blender Open Movie — yt-rs"
        ));
        assert!(!is_main_app_window_title("PiP — Big Buck Bunny"));
        assert!(!is_main_app_window_title("PiP — yt-rs"));
        assert!(!is_main_app_window_title(""));
        assert!(!is_main_app_window_title("Default IME"));
    }

    #[test]
    fn taskbar_button_created_marked_while_state_is_borrowed_is_consumed_on_next_sync() {
        // COM STA RPCs (CoCreateInstance/SetProgress*) pump messages while `UI_TASKBAR`
        // is borrowed; a TaskbarButtonCreated dispatched during that pump cannot borrow
        // the state and must not be lost, or the indicator stays invisible after an
        // Explorer restart with the tracker cache still marked "applied".
        let latch = Cell::new(false);
        let mut tracker = TaskbarProgressTracker::new(true);
        tracker.set_desired(TaskbarState {
            state: TASKBAR_NORMAL,
            permille: 250,
        });
        tracker.record_result(true, true);
        assert_eq!(tracker.plan_sync(), None);

        // The wndproc records the handshake while the UI state stays borrowed.
        latch.set(true);
        assert_eq!(tracker.plan_sync(), None);

        // The next UI-thread sync drains the latch and forces a full re-apply.
        if latch.replace(false) {
            tracker.on_button_created();
        }
        assert_eq!(
            tracker.plan_sync(),
            Some(TaskbarSyncPlan {
                apply_state: true,
                apply_value: true,
            })
        );
        assert!(!latch.get());
    }

    #[test]
    fn taskbar_button_created_before_attach_activates_deferred_tracker_on_first_sync() {
        // The handshake can fire while `ensure_attached` is still constructing the UI
        // state (its own COM calls pump messages); the first later sync must make the
        // tracker ready instead of waiting forever for a message already consumed.
        let latch = Cell::new(false);
        latch.set(true);
        let mut tracker = TaskbarProgressTracker::new(false);
        tracker.set_desired(TaskbarState {
            state: TASKBAR_NORMAL,
            permille: 250,
        });
        assert_eq!(tracker.plan_sync(), None);
        if latch.replace(false) {
            tracker.on_button_created();
        }
        assert_eq!(
            tracker.plan_sync(),
            Some(TaskbarSyncPlan {
                apply_state: true,
                apply_value: true,
            })
        );
    }

    #[test]
    fn toast_notification_xml_escapes_markup_and_drops_control_characters() {
        // WIN-DESKTOP-003: the toast payload must load through IXmlDocumentIO::LoadXml
        // for any user-visible error message, so markup characters are escaped and
        // XML-invalid control characters are stripped.
        assert_eq!(
            toast_notification_xml("yt-rs <Playback> & Errors", "Stream failed \u{7}<>&\"'"),
            "<toast><visual><binding template=\"ToastGeneric\">\
             <text>yt-rs &lt;Playback&gt; &amp; Errors</text>\
             <text>Stream failed &lt;&gt;&amp;\"'</text>\
             </binding></visual></toast>"
        );
        // Tab stays valid XML; \u{1} is dropped.
        let stripped = toast_notification_xml("t", "a\u{1}b\tc");
        assert!(stripped.contains("ab\tc"));
        assert!(!stripped.contains('\u{1}'));
    }

    #[test]
    fn notification_backend_prefers_winrt_toast_over_legacy_balloon() {
        // WIN-DESKTOP-003: Microsoft documents that Windows 11 tray balloons never
        // reach the Notification Center, so a healthy WinRT toast pipeline must win
        // whenever it is available; the balloon is only the fallback.
        assert_eq!(
            pick_notification_backend(true, true),
            NotificationBackend::WinRtToast
        );
        assert_eq!(
            pick_notification_backend(true, false),
            NotificationBackend::WinRtToast
        );
        assert_eq!(
            pick_notification_backend(false, true),
            NotificationBackend::TrayBalloon
        );
        assert_eq!(
            pick_notification_backend(false, false),
            NotificationBackend::None
        );
    }

    #[test]
    fn failed_toast_show_downgrades_delivery_to_the_legacy_balloon() {
        // A failed IToastNotifier::Show HRESULT must latch to the balloon for the
        // rest of the session instead of flapping between backends, mirroring the
        // taskbar tracker's HRESULT-checked applied-state cache.
        let mut health = ToastHealth::default();
        assert_eq!(
            pick_notification_backend(health.usable(), true),
            NotificationBackend::WinRtToast
        );
        health.record_result(false);
        assert_eq!(
            pick_notification_backend(health.usable(), true),
            NotificationBackend::TrayBalloon
        );
        // A later success must not revive the pipeline.
        health.record_result(true);
        assert_eq!(
            pick_notification_backend(health.usable(), true),
            NotificationBackend::TrayBalloon
        );
    }

    #[test]
    fn resolve_border_hit_maps_all_eight_edges_and_corners() {
        let (w, h, b, c) = (1000, 700, 6, 12);
        assert_eq!(resolve_border_hit(1, 1, w, h, b, c), Some(13)); // HTTOPLEFT
        assert_eq!(resolve_border_hit(998, 1, w, h, b, c), Some(14)); // HTTOPRIGHT
        assert_eq!(resolve_border_hit(1, 698, w, h, b, c), Some(16)); // HTBOTTOMLEFT
        assert_eq!(resolve_border_hit(998, 698, w, h, b, c), Some(17)); // HTBOTTOMRIGHT
        assert_eq!(resolve_border_hit(500, 2, w, h, b, c), Some(12)); // HTTOP
        assert_eq!(resolve_border_hit(500, 697, w, h, b, c), Some(15)); // HTBOTTOM
        assert_eq!(resolve_border_hit(2, 350, w, h, b, c), Some(10)); // HTLEFT
        assert_eq!(resolve_border_hit(997, 350, w, h, b, c), Some(11)); // HTRIGHT
        assert_eq!(resolve_border_hit(500, 350, w, h, b, c), None);
        assert_eq!(resolve_border_hit(-1, 5, w, h, b, c), None);
        assert_eq!(resolve_border_hit(1000, 5, w, h, b, c), None);
    }

    #[test]
    fn resolve_header_hit_handles_caption_max_button_fullscreen_and_inactive() {
        let map = MainChromeHitMap {
            fullscreen: false,
            active: true,
            drag_rects: [Some([100.0, 0.0, 220.0, 56.0]), None, None, None],
            max_btn_rect: Some([1160.0, 3.0, 1189.0, 32.0]),
            header_height: 56.0,
        };
        assert_eq!(resolve_header_hit(150.0, 28.0, &map), ChromeHit::Caption);
        assert_eq!(resolve_header_hit(1175.0, 18.0, &map), ChromeHit::MaxButton);
        assert_eq!(resolve_header_hit(400.0, 28.0, &map), ChromeHit::Client);
        assert_eq!(resolve_header_hit(150.0, 60.0, &map), ChromeHit::Client);

        let fs_map = MainChromeHitMap {
            fullscreen: true,
            ..map
        };
        assert_eq!(resolve_header_hit(150.0, 28.0, &fs_map), ChromeHit::Client);
        assert_eq!(resolve_header_hit(1175.0, 18.0, &fs_map), ChromeHit::Client);

        let inactive_map = MainChromeHitMap {
            active: false,
            ..map
        };
        assert_eq!(
            resolve_header_hit(150.0, 28.0, &inactive_map),
            ChromeHit::Client
        );
    }
}
