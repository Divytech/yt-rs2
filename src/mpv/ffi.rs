use std::ffi::{CStr, c_char, c_int, c_ulong, c_void};

use libloading::Library;

use crate::platform;

pub(crate) const MPV_CLIENT_API_MAJOR: c_ulong = 2;

pub(crate) const MPV_FORMAT_NONE: c_int = 0;
pub(crate) const MPV_FORMAT_STRING: c_int = 1;
pub(crate) const MPV_FORMAT_FLAG: c_int = 3;
pub(crate) const MPV_FORMAT_INT64: c_int = 4;
pub(crate) const MPV_FORMAT_DOUBLE: c_int = 5;
pub(crate) const MPV_FORMAT_NODE: c_int = 6;
pub(crate) const MPV_FORMAT_NODE_ARRAY: c_int = 7;
pub(crate) const MPV_FORMAT_NODE_MAP: c_int = 8;

pub(crate) const MPV_ERROR_LOADING_FAILED: c_int = -13;
pub(crate) const MPV_ERROR_GENERIC: c_int = -20;

pub(crate) const MPV_RENDER_PARAM_INVALID: c_int = 0;
pub(crate) const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
pub(crate) const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
pub(crate) const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
pub(crate) const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
pub(crate) const MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;
pub(crate) const MPV_RENDER_UPDATE_FRAME: u64 = 1;

pub(crate) const MPV_EVENT_NONE: c_int = 0;
pub(crate) const MPV_EVENT_SHUTDOWN: c_int = 1;
pub(crate) const MPV_EVENT_LOG_MESSAGE: c_int = 2;
pub(crate) const MPV_EVENT_COMMAND_REPLY: c_int = 5;
pub(crate) const MPV_EVENT_START_FILE: c_int = 6;
pub(crate) const MPV_EVENT_END_FILE: c_int = 7;
pub(crate) const MPV_EVENT_FILE_LOADED: c_int = 8;
pub(crate) const MPV_EVENT_SEEK: c_int = 20;
pub(crate) const MPV_EVENT_PLAYBACK_RESTART: c_int = 21;
pub(crate) const MPV_EVENT_PROPERTY_CHANGE: c_int = 22;

pub(crate) const MPV_END_FILE_REASON_EOF: c_int = 0;
pub(crate) const MPV_END_FILE_REASON_STOP: c_int = 2;
pub(crate) const MPV_END_FILE_REASON_QUIT: c_int = 3;
pub(crate) const MPV_END_FILE_REASON_ERROR: c_int = 4;
pub(crate) const MPV_END_FILE_REASON_REDIRECT: c_int = 5;

#[repr(C)]
pub(crate) union MpvNodeValue {
    pub(crate) string: *mut c_char,
    pub(crate) flag: c_int,
    pub(crate) int64: i64,
    pub(crate) double_: f64,
    pub(crate) list: *mut MpvNodeList,
    pub(crate) ba: *mut c_void,
}

#[repr(C)]
pub(crate) struct MpvNode {
    pub(crate) u: MpvNodeValue,
    pub(crate) format: c_int,
}

impl Default for MpvNode {
    fn default() -> Self {
        Self {
            u: MpvNodeValue { int64: 0 },
            format: MPV_FORMAT_NONE,
        }
    }
}

#[repr(C)]
pub(crate) struct MpvNodeList {
    pub(crate) num: c_int,
    pub(crate) values: *mut MpvNode,
    pub(crate) keys: *mut *mut c_char,
}

#[repr(C)]
pub(crate) struct MpvEvent {
    pub(crate) event_id: c_int,
    pub(crate) error: c_int,
    pub(crate) reply_userdata: u64,
    pub(crate) data: *mut c_void,
}

#[repr(C)]
pub(crate) struct MpvEventLogMessage {
    pub(crate) prefix: *const c_char,
    pub(crate) level: *const c_char,
    pub(crate) text: *const c_char,
    pub(crate) log_level: c_int,
}

#[repr(C)]
pub(crate) struct MpvEventProperty {
    pub(crate) name: *const c_char,
    pub(crate) format: c_int,
    pub(crate) data: *mut c_void,
}

#[repr(C)]
pub(crate) struct MpvEventStartFile {
    pub(crate) playlist_entry_id: i64,
}

#[repr(C)]
pub(crate) struct MpvEventEndFile {
    pub(crate) reason: c_int,
    pub(crate) error: c_int,
    pub(crate) playlist_entry_id: i64,
    pub(crate) playlist_insert_id: i64,
    pub(crate) playlist_insert_num_entries: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct MpvRenderParam {
    pub(crate) kind: c_int,
    pub(crate) data: *mut c_void,
}

#[repr(C)]
pub(crate) struct MpvOpenglInitParams {
    pub(crate) get_proc_address:
        Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> *const c_void>,
    pub(crate) get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
pub(crate) struct MpvOpenglFbo {
    pub(crate) fbo: c_int,
    pub(crate) w: c_int,
    pub(crate) h: c_int,
    pub(crate) internal_format: c_int,
}

#[repr(C)]
pub(crate) struct MpvStreamCbInfo {
    pub(crate) cookie: *mut c_void,
    pub(crate) read_fn: Option<unsafe extern "C" fn(*mut c_void, *mut c_char, u64) -> i64>,
    pub(crate) seek_fn: Option<unsafe extern "C" fn(*mut c_void, i64) -> i64>,
    pub(crate) size_fn: Option<unsafe extern "C" fn(*mut c_void) -> i64>,
    pub(crate) close_fn: Option<unsafe extern "C" fn(*mut c_void)>,
    pub(crate) cancel_fn: Option<unsafe extern "C" fn(*mut c_void)>,
}

pub(crate) type MpvOpenRoFn =
    unsafe extern "C" fn(*mut c_void, *mut c_char, *mut MpvStreamCbInfo) -> c_int;

pub(crate) struct MpvApi {
    // `_lib` MUST be declared last so it is dropped only after all handles using its function pointers.
    pub(crate) client_api_version: unsafe extern "C" fn() -> c_ulong,
    pub(crate) create: unsafe extern "C" fn() -> *mut c_void,
    pub(crate) initialize: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub(crate) terminate_destroy: unsafe extern "C" fn(*mut c_void),
    pub(crate) set_option_string:
        unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    pub(crate) set_property:
        unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
    pub(crate) set_property_string:
        unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    pub(crate) get_property:
        unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
    pub(crate) get_property_string: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
    pub(crate) observe_property:
        unsafe extern "C" fn(*mut c_void, u64, *const c_char, c_int) -> c_int,
    pub(crate) command: unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int,
    pub(crate) command_async: unsafe extern "C" fn(*mut c_void, u64, *const *const c_char) -> c_int,
    pub(crate) free: unsafe extern "C" fn(*mut c_void),
    pub(crate) free_node_contents: unsafe extern "C" fn(*mut MpvNode),
    pub(crate) error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    pub(crate) request_log_messages: unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int,
    pub(crate) set_wakeup_callback:
        unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    pub(crate) wait_event: unsafe extern "C" fn(*mut c_void, f64) -> *mut MpvEvent,
    pub(crate) render_context_create:
        unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvRenderParam) -> c_int,
    pub(crate) render_context_set_update_callback:
        unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    pub(crate) render_context_update: unsafe extern "C" fn(*mut c_void) -> u64,
    pub(crate) render_context_render:
        unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int,
    pub(crate) render_context_free: unsafe extern "C" fn(*mut c_void),
    pub(crate) stream_cb_add_ro:
        unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void, MpvOpenRoFn) -> c_int,
    _lib: Library,
}

impl MpvApi {
    pub(crate) fn load() -> Result<Self, String> {
        Self::from_library(load_mpv_library()?)
    }

    fn from_library(lib: Library) -> Result<Self, String> {
        // SAFETY: All queried symbols match `libmpv` 2.x C-ABI signatures, and `Library`
        // outlives every function pointer because `_lib` is held inside `MpvApi`.
        let api = unsafe {
            macro_rules! sym {
                ($name:literal) => {
                    *lib.get($name).map_err(|e| {
                        format!("missing symbol {}: {e}", String::from_utf8_lossy($name))
                    })?
                };
            }
            Self {
                client_api_version: sym!(b"mpv_client_api_version\0"),
                create: sym!(b"mpv_create\0"),
                initialize: sym!(b"mpv_initialize\0"),
                terminate_destroy: sym!(b"mpv_terminate_destroy\0"),
                set_option_string: sym!(b"mpv_set_option_string\0"),
                set_property: sym!(b"mpv_set_property\0"),
                set_property_string: sym!(b"mpv_set_property_string\0"),
                get_property: sym!(b"mpv_get_property\0"),
                get_property_string: sym!(b"mpv_get_property_string\0"),
                observe_property: sym!(b"mpv_observe_property\0"),
                command: sym!(b"mpv_command\0"),
                command_async: sym!(b"mpv_command_async\0"),
                free: sym!(b"mpv_free\0"),
                free_node_contents: sym!(b"mpv_free_node_contents\0"),
                error_string: sym!(b"mpv_error_string\0"),
                request_log_messages: sym!(b"mpv_request_log_messages\0"),
                set_wakeup_callback: sym!(b"mpv_set_wakeup_callback\0"),
                wait_event: sym!(b"mpv_wait_event\0"),
                render_context_create: sym!(b"mpv_render_context_create\0"),
                render_context_set_update_callback: sym!(
                    b"mpv_render_context_set_update_callback\0"
                ),
                render_context_update: sym!(b"mpv_render_context_update\0"),
                render_context_render: sym!(b"mpv_render_context_render\0"),
                render_context_free: sym!(b"mpv_render_context_free\0"),
                stream_cb_add_ro: sym!(b"mpv_stream_cb_add_ro\0"),
                _lib: lib,
            }
        };
        // SAFETY: `mpv_client_api_version` takes no arguments and returns `(major << 16) | minor`.
        let raw_ver = unsafe { (api.client_api_version)() };
        let major = raw_ver >> 16;
        if major != MPV_CLIENT_API_MAJOR {
            let minor = raw_ver & 0xFFFF;
            return Err(format!(
                "incompatible libmpv API version {major}.{minor} (expected {MPV_CLIENT_API_MAJOR}.x)"
            ));
        }
        Ok(api)
    }

    pub(crate) fn err(&self, code: c_int) -> String {
        // SAFETY: `mpv_error_string` returns a static NUL-terminated ASCII string or NULL.
        unsafe {
            let ptr = (self.error_string)(code);
            if ptr.is_null() {
                format!("mpv error {code}")
            } else {
                CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        }
    }
}

fn load_mpv_library() -> Result<Library, String> {
    let names = platform::mpv_library_names();
    let dirs = platform::mpv_search_dirs();

    for dir in &dirs {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                // SAFETY: `candidate` is an explicit canonical path inside a trusted directory
                // (`exe.parent()` or debug workspace root), never CWD.
                if let Ok(lib) = unsafe { Library::new(&candidate) } {
                    return Ok(lib);
                }
            }
        }
    }
    #[cfg(unix)]
    for name in names {
        // SAFETY: System dynamic-loader resolution on Unix for exact SONAME candidates.
        if let Ok(lib) = unsafe { Library::new(name) } {
            return Ok(lib);
        }
    }
    Err(format!(
        "could not find {} in trusted application directories",
        names[0]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_constants_and_structs_match_mpv_headers() {
        assert_eq!(MPV_FORMAT_NONE, 0);
        assert_eq!(MPV_FORMAT_NODE_MAP, 8);
        assert_eq!(MPV_ERROR_LOADING_FAILED, -13);
        assert_eq!(MPV_ERROR_GENERIC, -20);
        assert_eq!(MPV_EVENT_COMMAND_REPLY, 5);
        assert_eq!(MPV_EVENT_START_FILE, 6);
        assert_eq!(MPV_EVENT_END_FILE, 7);
        assert_eq!(MPV_EVENT_FILE_LOADED, 8);
        assert_eq!(MPV_EVENT_SEEK, 20);
        assert_eq!(MPV_EVENT_PLAYBACK_RESTART, 21);
        assert_eq!(MPV_EVENT_PROPERTY_CHANGE, 22);
        assert_eq!(MPV_END_FILE_REASON_ERROR, 4);
        assert_eq!(MPV_RENDER_PARAM_INVALID, 0);
        assert_eq!(MPV_RENDER_PARAM_OPENGL_FBO, 3);
        assert_eq!(MPV_RENDER_PARAM_FLIP_Y, 4);
        assert_eq!(MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, 12);
        assert_eq!(std::mem::size_of::<MpvOpenglFbo>(), 16);
        assert_eq!(std::mem::size_of::<MpvEventEndFile>(), 32);
        assert_eq!(std::mem::size_of::<MpvEventStartFile>(), 8);
        assert_eq!(
            std::mem::size_of::<MpvRenderParam>(),
            std::mem::size_of::<usize>() * 2
        );
        assert_eq!(
            std::mem::size_of::<MpvNode>(),
            std::mem::size_of::<usize>() * 2
        );
        assert_eq!(
            std::mem::size_of::<MpvNodeList>(),
            std::mem::size_of::<usize>() * 3
        );
        assert_eq!(std::mem::size_of::<MpvEvent>(), 24);
    }

    #[test]
    fn mpv_search_dirs_excludes_untrusted_cwd() {
        let cwd = std::env::current_dir().unwrap();
        let dirs = platform::mpv_search_dirs();
        if let Ok(exe) = std::env::current_exe()
            && let Some(exe_dir) = exe.parent()
            && exe_dir != cwd
            && Path_ne_manifest(&cwd)
        {
            assert!(!dirs.contains(&cwd));
        }
        assert!(!dirs.is_empty());
    }

    #[allow(non_snake_case)]
    fn Path_ne_manifest(p: &std::path::Path) -> bool {
        p != std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn bundled_libmpv_loads_and_matches_api_v2() {
        let candidate = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("dist")
            .join(platform::mpv_library_names()[0]);
        if !candidate.is_file() {
            return;
        }
        // SAFETY: Test the packaged library by absolute path, independent of the
        // test harness location and the application's production search paths.
        let lib = unsafe { Library::new(&candidate) }.expect("load bundled libmpv from dist/");
        let api = MpvApi::from_library(lib).expect("resolve the packaged libmpv API");
        // SAFETY: side-effect-free version getter.
        let ver = unsafe { (api.client_api_version)() };
        assert_eq!(ver >> 16, MPV_CLIENT_API_MAJOR);
    }
}
