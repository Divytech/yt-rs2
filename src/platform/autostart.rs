/// Opt-in launch-at-login registration (user-scoped only; never requires admin privileges).
pub fn set_launch_at_startup(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        win_run::set(enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("Launch at startup is currently implemented for Windows (HKCU) only.".into())
    }
}

pub fn is_launch_at_startup_enabled() -> bool {
    #[cfg(windows)]
    {
        win_run::is_enabled()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
#[allow(clippy::upper_case_acronyms)]
mod win_run {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    use crate::platform::to_wide;

    type HKEY = *mut c_void;
    const HKEY_CURRENT_USER: HKEY = 0x8000_0001usize as HKEY;
    const KEY_READ: u32 = 0x20019;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    const ERROR_SUCCESS: i32 = 0;
    const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE_NAME: &str = "yt-rs";

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(
            hkey: HKEY,
            sub_key: *const u16,
            options: u32,
            sam: u32,
            result: *mut HKEY,
        ) -> i32;
        fn RegSetValueExW(
            hkey: HKEY,
            value_name: *const u16,
            reserved: u32,
            typ: u32,
            data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegDeleteValueW(hkey: HKEY, value_name: *const u16) -> i32;
        fn RegQueryValueExW(
            hkey: HKEY,
            value_name: *const u16,
            reserved: *mut u32,
            typ: *mut u32,
            data: *mut u8,
            cb_data: *mut u32,
        ) -> i32;
        fn RegCloseKey(hkey: HKEY) -> i32;
    }

    pub fn set(enabled: bool) -> Result<(), String> {
        let cmd_w = if enabled {
            let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
            let exe_str = exe
                .to_str()
                .ok_or_else(|| "executable path is not valid UTF-8".to_owned())?;
            Some(to_wide(&format!("\"{exe_str}\" --autostart")))
        } else {
            None
        };
        let sub_w = to_wide(RUN_SUBKEY);
        let name_w = to_wide(VALUE_NAME);
        let mut hkey: HKEY = null_mut();
        // SAFETY: Opens existing HKCU Run key for value write/delete only.
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                sub_w.as_ptr(),
                0,
                KEY_SET_VALUE,
                &raw mut hkey,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed ({rc})"));
        }
        let op_rc = if let Some(cmd_w) = cmd_w {
            // SAFETY: Valid open HKEY and NUL-terminated UTF-16 command string.
            unsafe {
                RegSetValueExW(
                    hkey,
                    name_w.as_ptr(),
                    0,
                    REG_SZ,
                    cmd_w.as_ptr().cast(),
                    (cmd_w.len() * 2) as u32,
                )
            }
        } else {
            // SAFETY: Deletes only our own `yt-rs` Run value.
            unsafe { RegDeleteValueW(hkey, name_w.as_ptr()) }
        };
        // SAFETY: Close opened HKEY.
        unsafe { RegCloseKey(hkey) };
        if op_rc == ERROR_SUCCESS || (!enabled && op_rc == 2) {
            Ok(())
        } else {
            Err(format!("registry update failed ({op_rc})"))
        }
    }

    pub fn is_enabled() -> bool {
        let sub_w = to_wide(RUN_SUBKEY);
        let name_w = to_wide(VALUE_NAME);
        let mut hkey: HKEY = null_mut();
        // SAFETY: Read-only probe of HKCU Run value.
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                sub_w.as_ptr(),
                0,
                KEY_READ,
                &raw mut hkey,
            )
        };
        if rc != ERROR_SUCCESS {
            return false;
        }
        let mut typ = 0u32;
        let mut size = 0u32;
        // SAFETY: Probes value existence with null output buffer.
        let q = unsafe {
            let r = RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                null_mut(),
                &raw mut typ,
                null_mut(),
                &raw mut size,
            );
            RegCloseKey(hkey);
            r
        };
        q == ERROR_SUCCESS && size > 2
    }
}
