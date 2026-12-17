use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::platform::events::PlatformEvent;

pub const MAX_IPC_PAYLOAD: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcCommand {
    Activate,
    OpenTarget {
        target: String,
        start_secs: Option<u64>,
        pip: bool,
    },
    EnqueueVideo {
        video_id: String,
    },
    TogglePip,
}

impl IpcCommand {
    pub fn validate(&self) -> bool {
        match self {
            Self::Activate | Self::TogglePip => true,
            Self::OpenTarget { target, .. } => {
                !target.is_empty() && target.len() <= 1024 && !target.chars().any(char::is_control)
            }
            Self::EnqueueVideo { video_id } => crate::api::is_video_id(video_id),
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        if !self.validate() {
            return Err("invalid IPC payload".into());
        }
        let bytes = serde_json::to_vec(self).map_err(|e| format!("serialize ipc: {e}"))?;
        if bytes.len() > MAX_IPC_PAYLOAD {
            return Err("IPC payload exceeds size cap".into());
        }
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() || bytes.len() > MAX_IPC_PAYLOAD {
            return None;
        }
        let cmd: Self = serde_json::from_slice(bytes).ok()?;
        cmd.validate().then_some(cmd)
    }
}

/// Stable user-scoped endpoint ID derived from the active local data directory so portable
/// installs and multi-user sessions never collide.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn endpoint_token() -> String {
    let dir = crate::platform::data_dir();
    let mut h = Sha1::new();
    h.update(dir.to_string_lossy().as_bytes());
    let digest = h.finalize();
    let mut hex = String::with_capacity(16);
    for b in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    format!("yt-rs-v1-{hex}")
}

/// Attempts to forward a command to an already-running primary instance.
/// Returns `Ok(true)` if forwarded cleanly, `Ok(false)` if no primary instance is listening.
pub fn try_forward_to_existing(cmd: &IpcCommand) -> Result<bool, String> {
    let payload = cmd.encode()?;
    #[cfg(windows)]
    {
        win_pipe::send(&endpoint_token(), &payload)
    }
    #[cfg(unix)]
    {
        unix_sock::send(&payload)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = payload;
        Ok(false)
    }
}

pub struct InstanceServer {
    stop: Arc<AtomicBool>,
    #[cfg(windows)]
    token: String,
    thread: Option<JoinHandle<()>>,
}

impl InstanceServer {
    /// Starts the single-instance local IPC listener. Fails gracefully (returns `None`) if an
    /// instance is already active or the OS pipe cannot be created.
    pub fn start(tx: Sender<PlatformEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        #[cfg(windows)]
        let token = endpoint_token();
        #[cfg(windows)]
        let thread = win_pipe::spawn_server(token.clone(), Arc::clone(&stop), tx, wake)?;
        #[cfg(unix)]
        let thread = unix_sock::spawn_server(Arc::clone(&stop), tx, wake)?;
        #[cfg(not(any(windows, unix)))]
        let thread = {
            let _ = (tx, wake);
            return None;
        };
        Some(Self {
            stop,
            #[cfg(windows)]
            token,
            thread: Some(thread),
        })
    }

    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Unblock the accept/connect wait cleanly.
        #[cfg(windows)]
        {
            let _ = win_pipe::send(&self.token, b"{}");
        }
        #[cfg(unix)]
        {
            let _ = unix_sock::send(b"{}");
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(unix_sock::socket_path());
        }
    }
}

impl Drop for InstanceServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(windows)]
#[allow(clippy::upper_case_acronyms)]
mod win_pipe {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;
    use std::thread::{self, JoinHandle};

    use super::{IpcCommand, MAX_IPC_PAYLOAD};
    use crate::platform::events::PlatformEvent;
    use crate::platform::to_wide;

    type HANDLE = *mut c_void;
    const INVALID_HANDLE_VALUE: HANDLE = (-1isize) as HANDLE;
    const PIPE_ACCESS_INBOUND: u32 = 0x0000_0001;
    const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
    const PIPE_TYPE_MESSAGE: u32 = 0x0000_0004;
    const PIPE_READMODE_MESSAGE: u32 = 0x0000_0002;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;
    const ERROR_PIPE_CONNECTED: u32 = 535;
    const ERROR_PIPE_BUSY: u32 = 231;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateNamedPipeW(
            name: *const u16,
            open_mode: u32,
            pipe_mode: u32,
            max_instances: u32,
            out_buf: u32,
            in_buf: u32,
            default_timeout: u32,
            security: *const c_void,
        ) -> HANDLE;
        fn ConnectNamedPipe(pipe: HANDLE, overlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(pipe: HANDLE) -> i32;
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *const c_void,
            creation: u32,
            flags: u32,
            template: HANDLE,
        ) -> HANDLE;
        fn WaitNamedPipeW(name: *const u16, timeout_ms: u32) -> i32;
        fn ReadFile(
            file: HANDLE,
            buf: *mut u8,
            len: u32,
            read: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn WriteFile(
            file: HANDLE,
            buf: *const u8,
            len: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(h: HANDLE) -> i32;
        fn GetLastError() -> u32;
    }

    fn pipe_name(token: &str) -> Vec<u16> {
        to_wide(&format!(r"\\.\pipe\{token}"))
    }

    pub fn send(token: &str, payload: &[u8]) -> Result<bool, String> {
        let name = pipe_name(token);
        for _ in 0..3 {
            // SAFETY: Valid NUL-terminated UTF-16 pipe name; write-only client handle.
            let h = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_WRITE,
                    0,
                    null(),
                    OPEN_EXISTING,
                    0,
                    null_mut(),
                )
            };
            if h != INVALID_HANDLE_VALUE {
                let mut written = 0u32;
                // SAFETY: `h` is valid; `payload` lives across synchronous `WriteFile`.
                let ok = unsafe {
                    let r = WriteFile(
                        h,
                        payload.as_ptr(),
                        payload.len() as u32,
                        &raw mut written,
                        null_mut(),
                    );
                    CloseHandle(h);
                    r
                };
                return Ok(ok != 0 && written as usize == payload.len());
            }
            // SAFETY: Reads thread-local Win32 error code from `CreateFileW`.
            let err = unsafe { GetLastError() };
            if err == ERROR_PIPE_BUSY {
                // SAFETY: Valid pipe name; bounded 300ms wait.
                unsafe { WaitNamedPipeW(name.as_ptr(), 300) };
                continue;
            }
            return Ok(false);
        }
        Ok(false)
    }

    struct SendHandle(HANDLE);
    // SAFETY: Pipe HANDLE ownership is transferred exclusively to the dedicated IPC server thread.
    unsafe impl Send for SendHandle {}

    pub fn spawn_server(
        token: String,
        stop: Arc<AtomicBool>,
        tx: Sender<PlatformEvent>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<JoinHandle<()>> {
        let name = pipe_name(&token);
        // SAFETY: Creates a local-only single-instance inbound named pipe (`PIPE_REJECT_REMOTE_CLIENTS`).
        let h = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                MAX_IPC_PAYLOAD as u32,
                500,
                null(),
            )
        };
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let pipe = SendHandle(h);
        thread::Builder::new()
            .name("yt-rs-ipc".into())
            .spawn(move || {
                let pipe = pipe;
                let mut buf = [0u8; MAX_IPC_PAYLOAD + 1];
                while !stop.load(Ordering::SeqCst) {
                    // SAFETY: Blocking wait on owned named pipe handle until a client connects.
                    let connected = unsafe {
                        ConnectNamedPipe(pipe.0, null_mut()) != 0
                            || GetLastError() == ERROR_PIPE_CONNECTED
                    };
                    if stop.load(Ordering::SeqCst) {
                        // SAFETY: Disconnect before exiting loop.
                        unsafe { DisconnectNamedPipe(pipe.0) };
                        break;
                    }
                    if connected {
                        let mut read_len = 0u32;
                        // SAFETY: Reads at most `MAX_IPC_PAYLOAD + 1` bytes into stack buffer.
                        let ok = unsafe {
                            ReadFile(
                                pipe.0,
                                buf.as_mut_ptr(),
                                buf.len() as u32,
                                &raw mut read_len,
                                null_mut(),
                            )
                        };
                        if ok != 0
                            && (read_len as usize) <= MAX_IPC_PAYLOAD
                            && let Some(cmd) = IpcCommand::decode(&buf[..read_len as usize])
                            && tx.send(PlatformEvent::Ipc(cmd)).is_ok()
                        {
                            wake();
                        }
                        // SAFETY: Reset pipe handle for the next incoming client.
                        unsafe { DisconnectNamedPipe(pipe.0) };
                    }
                }
                // SAFETY: Release owned pipe handle on worker exit.
                unsafe { CloseHandle(pipe.0) };
            })
            .ok()
    }
}

#[cfg(unix)]
mod unix_sock {
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use super::{IpcCommand, MAX_IPC_PAYLOAD};
    use crate::platform::events::PlatformEvent;

    pub fn socket_path() -> PathBuf {
        crate::platform::data_dir().join("yt-rs-ipc.sock")
    }

    pub fn send(payload: &[u8]) -> Result<bool, String> {
        let path = socket_path();
        let Ok(mut stream) = UnixStream::connect(&path) else {
            return Ok(false);
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        stream
            .write_all(payload)
            .map_err(|e| format!("write ipc: {e}"))?;
        Ok(true)
    }

    pub fn spawn_server(
        stop: Arc<AtomicBool>,
        tx: Sender<PlatformEvent>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<JoinHandle<()>> {
        let path = socket_path();
        if let Some(parent) = path.parent() {
            let _ = crate::platform::create_private_dir(parent);
        }
        if path.exists() {
            if UnixStream::connect(&path).is_ok() {
                return None;
            }
            let _ = std::fs::remove_file(&path);
        }
        let listener = UnixListener::bind(&path).ok()?;
        let _ = crate::platform::restrict_file_permissions(&path);
        thread::Builder::new()
            .name("yt-rs-ipc".into())
            .spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = conn else { continue };
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = Vec::new();
                    if stream
                        .take((MAX_IPC_PAYLOAD + 1) as u64)
                        .read_to_end(&mut buf)
                        .is_ok()
                        && let Some(cmd) = IpcCommand::decode(&buf)
                        && tx.send(PlatformEvent::Ipc(cmd)).is_ok()
                    {
                        wake();
                    }
                }
            })
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_command_roundtrips_and_rejects_oversized_or_malformed() {
        let cmd = IpcCommand::OpenTarget {
            target: "https://youtu.be/5C_HPTJg5ek".into(),
            start_secs: Some(25),
            pip: true,
        };
        let bytes = cmd.encode().unwrap();
        assert_eq!(IpcCommand::decode(&bytes), Some(cmd));

        let bad = IpcCommand::OpenTarget {
            target: "bad\r\ninjection".into(),
            start_secs: None,
            pip: false,
        };
        assert!(bad.encode().is_err());

        let huge = vec![b' '; MAX_IPC_PAYLOAD + 10];
        assert!(IpcCommand::decode(&huge).is_none());
        assert!(IpcCommand::decode(b"not-json").is_none());

        let bad_vid = IpcCommand::EnqueueVideo {
            video_id: "not-valid!".into(),
        };
        assert!(bad_vid.encode().is_err());
    }
}
