use crate::platform::events::{GlobalHotkeySpec, MediaSnapshot};

#[derive(Debug, Clone)]
pub enum ShellCommand {
    SetTrayEnabled(bool),
    SetSmtcEnabled(bool),
    SetTaskbarEnabled(bool),
    UpdateMedia(MediaSnapshot),
    ShowNotification {
        title: String,
        body: String,
        route: String,
    },
    SetGlobalHotkeys(Vec<GlobalHotkeySpec>),
    Shutdown,
}

#[cfg(windows)]
pub use imp::{WinShellHandle, init_app_identity, read_clipboard_text};

#[cfg(not(windows))]
pub fn init_app_identity() {}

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

#[cfg(windows)]
#[allow(clippy::upper_case_acronyms)]
mod imp {
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};

    use libloading::Library;

    use super::ShellCommand;
    use crate::platform::events::{GlobalHotkeySpec, MediaSnapshot, PlatformEvent};
    use crate::platform::to_wide;

    type HWND = *mut c_void;
    type HINSTANCE = *mut c_void;
    type HICON = *mut c_void;
    type HMENU = *mut c_void;
    type HBITMAP = *mut c_void;
    type HDC = *mut c_void;
    type HGLOBAL = *mut c_void;
    type HSTRING = *mut c_void;
    type HRESULT = i32;

    const WM_DESTROY: u32 = 0x0002;
    const WM_DISPLAYCHANGE: u32 = 0x007E;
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

    const PBT_APMSUSPEND: usize = 0x0004;
    const PBT_APMRESUMESUSPEND: usize = 0x0007;
    const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;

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
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const CLSCTX_INPROC_SERVER: u32 = 0x1;

    const TBPF_NOPROGRESS: u32 = 0x0;
    const TBPF_INDETERMINATE: u32 = 0x1;
    const TBPF_NORMAL: u32 = 0x2;
    const TBPF_PAUSED: u32 = 0x8;

    const GW_OWNER: u32 = 4;
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOOLWINDOW: isize = 0x0000_0080;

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

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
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

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct BitmapInfo {
        bmi_header: BitmapInfoHeader,
        bmi_colors: [u32; 1],
    }

    #[repr(C)]
    struct IconInfo {
        f_icon: i32,
        x_hotspot: u32,
        y_hotspot: u32,
        hbm_mask: HBITMAP,
        hbm_color: HBITMAP,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
        fn GetCurrentProcessId() -> u32;
        fn GlobalLock(h: HGLOBAL) -> *const c_void;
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
        fn CreateIconIndirect(info: *const IconInfo) -> HICON;
        fn DestroyIcon(icon: HICON) -> i32;
        fn RegisterHotKey(hwnd: HWND, id: i32, mods: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: HWND, id: i32) -> i32;
        fn EnumWindows(cb: unsafe extern "system" fn(HWND, isize) -> i32, lparam: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: HWND) -> i32;
        fn IsWindow(hwnd: HWND) -> i32;
        fn GetWindow(hwnd: HWND, cmd: u32) -> HWND;
        fn GetWindowTextW(hwnd: HWND, buf: *mut u16, max_count: i32) -> i32;
        fn OpenClipboard(hwnd: HWND) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> HGLOBAL;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn Shell_NotifyIconW(msg: u32, data: *mut NotifyIconDataW) -> i32;
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> HRESULT;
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

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateDIBSection(
            hdc: HDC,
            pbmi: *const BitmapInfo,
            usage: u32,
            bits: *mut *mut c_void,
            section: *mut c_void,
            offset: u32,
        ) -> HBITMAP;
        fn CreateBitmap(w: i32, h: i32, planes: u32, bpp: u32, bits: *const c_void) -> HBITMAP;
        fn DeleteObject(obj: *mut c_void) -> i32;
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

    /// Generates a crisp 32x32 red play-badge HICON in memory (no external .ico asset required).
    fn create_app_icon() -> HICON {
        const SIZE: i32 = 32;
        let bmi = BitmapInfo {
            bmi_header: BitmapInfoHeader {
                bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                bi_width: SIZE,
                bi_height: -SIZE,
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: 0,
                bi_size_image: 0,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [0],
        };
        let mut bits: *mut c_void = null_mut();
        // SAFETY: Standard Win32 DIB creation for 32x32 BGRA icon bitmap.
        unsafe {
            let color =
                CreateDIBSection(null_mut(), &raw const bmi, 0, &raw mut bits, null_mut(), 0);
            if color.is_null() || bits.is_null() {
                return null_mut();
            }
            let px = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (SIZE * SIZE * 4) as usize);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let idx = ((y * SIZE + x) * 4) as usize;
                    let in_box = (2..30).contains(&x) && (5..27).contains(&y);
                    // White right-pointing play triangle centered inside red rounded-like rect.
                    let dy = (y - 16).abs();
                    let in_tri = (12..=23).contains(&x) && dy * 2 <= (23 - x) + 1;
                    let (b, g, r, a) = if in_tri {
                        (255u8, 255u8, 255u8, 255u8)
                    } else if in_box {
                        (38u8, 36u8, 224u8, 255u8)
                    } else {
                        (0u8, 0u8, 0u8, 0u8)
                    };
                    px[idx] = b;
                    px[idx + 1] = g;
                    px[idx + 2] = r;
                    px[idx + 3] = a;
                }
            }
            let mask = CreateBitmap(SIZE, SIZE, 1, 1, null());
            let info = IconInfo {
                f_icon: 1,
                x_hotspot: 0,
                y_hotspot: 0,
                hbm_mask: mask,
                hbm_color: color,
            };
            let icon = CreateIconIndirect(&raw const info);
            DeleteObject(color);
            if !mask.is_null() {
                DeleteObject(mask);
            }
            icon
        }
    }

    fn find_main_app_hwnd(shell_hwnd: HWND) -> Option<HWND> {
        struct Search {
            pid: u32,
            skip: HWND,
            found: HWND,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lparam: isize) -> i32 {
            // SAFETY: `lparam` points to stack `Search` valid during `EnumWindows`.
            let s = unsafe { &mut *(lparam as *mut Search) };
            if hwnd == s.skip {
                return 1;
            }
            let mut pid = 0u32;
            // SAFETY: Win32 window queries on valid enumerated HWND.
            unsafe {
                GetWindowThreadProcessId(hwnd, &raw mut pid);
                if pid != s.pid || IsWindowVisible(hwnd) == 0 {
                    return 1;
                }
                if !GetWindow(hwnd, GW_OWNER).is_null() {
                    return 1;
                }
                if (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW) != 0 {
                    return 1;
                }
                let mut buf = [0u16; 256];
                let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
                if len <= 0 {
                    return 1;
                }
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                if title.contains("yt-rs") && !title.starts_with("PiP —") {
                    s.found = hwnd;
                    return 0;
                }
            }
            1
        }
        // SAFETY: Stack `Search` lives across synchronous `EnumWindows`.
        let mut search = Search {
            pid: unsafe { GetCurrentProcessId() },
            skip: shell_hwnd,
            found: null_mut(),
        };
        unsafe {
            EnumWindows(cb, (&raw mut search) as isize);
        }
        (!search.found.is_null()).then_some(search.found)
    }

    // Minimal frozen Windows 7+ COM ITaskbarList3 wrapper (IUnknown + ITaskbarList + ITaskbarList2 + ITaskbarList3).
    struct TaskbarProgress {
        ptr: *mut *const usize,
        last_state: u32,
        last_permille: u64,
    }

    impl TaskbarProgress {
        fn create() -> Option<Self> {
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
                return None;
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
                return None;
            }
            Some(Self {
                ptr,
                last_state: u32::MAX,
                last_permille: u64::MAX,
            })
        }

        fn update(&mut self, hwnd: HWND, enabled: bool, snap: &MediaSnapshot) {
            let (state, permille) = if !enabled || !snap.has_media || snap.private_mode {
                (TBPF_NOPROGRESS, 0)
            } else if snap.loading {
                (TBPF_INDETERMINATE, 0)
            } else if snap.duration_secs > 1.0 && !snap.is_live {
                let frac = (snap.position_secs / snap.duration_secs).clamp(0.0, 1.0);
                let p = (frac * 1000.0).round() as u64;
                let st = if snap.paused {
                    TBPF_PAUSED
                } else {
                    TBPF_NORMAL
                };
                (st, p)
            } else {
                (TBPF_NOPROGRESS, 0)
            };

            let state_changed = state != self.last_state;
            if state_changed {
                self.last_state = state;
                // SAFETY: Slot 10 is `ITaskbarList3::SetProgressState`.
                unsafe {
                    let vtbl = *self.ptr;
                    let func: unsafe extern "system" fn(*mut c_void, HWND, u32) -> HRESULT =
                        std::mem::transmute(*vtbl.add(10));
                    func(self.ptr.cast(), hwnd, state);
                }
            }
            if matches!(state, TBPF_NORMAL | TBPF_PAUSED)
                && (state_changed || permille != self.last_permille)
            {
                self.last_permille = permille;
                // SAFETY: Slot 9 is `ITaskbarList3::SetProgressValue`.
                unsafe {
                    let vtbl = *self.ptr;
                    let func: unsafe extern "system" fn(*mut c_void, HWND, u64, u64) -> HRESULT =
                        std::mem::transmute(*vtbl.add(9));
                    func(self.ptr.cast(), hwnd, permille, 1000);
                }
            }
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

    struct ShellState {
        hwnd: HWND,
        icon: HICON,
        tx: Sender<PlatformEvent>,
        wake: Arc<dyn Fn() + Send + Sync>,
        cmd_rx: Receiver<ShellCommand>,
        tray_added: bool,
        smtc_enabled: bool,
        taskbar_enabled: bool,
        media: MediaSnapshot,
        last_notify_route: String,
        hotkey_ids: HashMap<i32, String>,
        smtc: Option<WinSmtc>,
        taskbar: Option<TaskbarProgress>,
        main_hwnd: Option<HWND>,
        _wts_lib: Option<Library>,
        wts_unreg: Option<unsafe extern "system" fn(HWND) -> i32>,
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
            if self.main_hwnd.is_some_and(|h| unsafe { IsWindow(h) == 0 }) {
                self.main_hwnd = None;
            }
            if self.main_hwnd.is_none() {
                self.main_hwnd = find_main_app_hwnd(self.hwnd);
            }
            if let (Some(tb), Some(main_hwnd)) = (&mut self.taskbar, self.main_hwnd) {
                tb.update(main_hwnd, self.taskbar_enabled, &self.media);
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
                    ShellCommand::SetTaskbarEnabled(on) => {
                        self.taskbar_enabled = on;
                        self.sync_media_outputs();
                    }
                    ShellCommand::UpdateMedia(snap) => {
                        self.media = snap;
                        self.sync_media_outputs();
                    }
                    ShellCommand::ShowNotification { title, body, route } => {
                        self.show_balloon(&title, &body, route);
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
            if let (Some(mut tb), Some(main_hwnd)) = (self.taskbar.take(), self.main_hwnd) {
                tb.update(main_hwnd, false, &MediaSnapshot::default());
            }
            if let Some(unreg) = self.wts_unreg.take() {
                // SAFETY: Unregisters WTS session lock/unlock notification on owned HWND.
                unsafe { unreg(self.hwnd) };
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
                    let icon = create_app_icon();
                    // SAFETY: Registers window class and creates hidden top-level broadcast-receiving HWND.
                    let (hinst, hwnd) = unsafe {
                        let hinst = GetModuleHandleW(null());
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
                        let hwnd = CreateWindowExW(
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
                        );
                        (hinst, hwnd)
                    };
                    if hwnd.is_null() {
                        if !icon.is_null() {
                            // SAFETY: Releases icon created above on early window creation failure.
                            unsafe { DestroyIcon(icon) };
                        }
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

                    let taskbar = TaskbarProgress::create();
                    let mut state = Box::new(ShellState {
                        hwnd,
                        icon,
                        tx,
                        wake,
                        cmd_rx,
                        tray_added: false,
                        smtc_enabled: false,
                        taskbar_enabled: false,
                        media: MediaSnapshot::default(),
                        last_notify_route: String::new(),
                        hotkey_ids: HashMap::new(),
                        smtc: None,
                        taskbar,
                        main_hwnd: None,
                        _wts_lib: wts_lib,
                        wts_unreg,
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
                    if !state.icon.is_null() {
                        // SAFETY: Destroys icon created via `CreateIconIndirect`.
                        unsafe { DestroyIcon(state.icon) };
                    }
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
