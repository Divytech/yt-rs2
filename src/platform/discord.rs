use std::io::{Read, Write};
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;

/// Default Discord Rich Presence Client ID placeholder; users can override via `YT_DISCORD_APP_ID`.
const DEFAULT_APP_ID: &str = "1356789012345678901";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceActivity {
    pub title: String,
    pub channel: String,
    pub playing: bool,
    pub is_live: bool,
    pub remaining_secs: Option<u64>,
}

#[derive(Debug)]
enum RpcMsg {
    Set(Option<PresenceActivity>),
    Stop,
}

/// Optional, disabled-by-default Discord Rich Presence worker over local Discord IPC pipes.
/// Zero background threads are spawned while disabled; private sessions immediately clear presence.
pub struct DiscordPresence {
    enabled: bool,
    last_sent: Option<PresenceActivity>,
    tx: Option<Sender<RpcMsg>>,
    thread: Option<JoinHandle<()>>,
}

impl Default for DiscordPresence {
    fn default() -> Self {
        Self::new()
    }
}

impl DiscordPresence {
    pub fn new() -> Self {
        Self {
            enabled: false,
            last_sent: None,
            tx: None,
            thread: None,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        if !enabled {
            self.shutdown();
            return;
        }
        let (tx, rx) = mpsc::channel::<RpcMsg>();
        let app_id = std::env::var("YT_DISCORD_APP_ID")
            .ok()
            .filter(|s| s.len() >= 10 && s.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or_else(|| DEFAULT_APP_ID.to_owned());
        self.thread = thread::Builder::new()
            .name("yt-rs-discord-rpc".into())
            .spawn(move || worker_loop(rx, &app_id))
            .ok();
        if self.thread.is_some() {
            self.tx = Some(tx);
        }
    }

    pub fn update(&mut self, activity: Option<PresenceActivity>) {
        if !self.enabled {
            return;
        }
        if self.last_sent == activity {
            return;
        }
        self.last_sent = activity.clone();
        if let Some(tx) = &self.tx {
            let _ = tx.send(RpcMsg::Set(activity));
        }
    }

    pub fn shutdown(&mut self) {
        self.last_sent = None;
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(RpcMsg::Set(None));
            let _ = tx.send(RpcMsg::Stop);
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

impl Drop for DiscordPresence {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn encode_frame(op: u32, payload: &str) -> Vec<u8> {
    let bytes = payload.as_bytes();
    let mut out = Vec::with_capacity(8 + bytes.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

fn build_activity_json(pid: u32, nonce: u64, act: Option<&PresenceActivity>) -> String {
    let Some(a) = act else {
        return serde_json::json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": pid, "activity": serde_json::Value::Null },
            "nonce": nonce.to_string(),
        })
        .to_string();
    };
    let details: String = a.title.chars().take(128).collect();
    let state_prefix = if a.is_live {
        "Watching live"
    } else if a.playing {
        "Watching"
    } else {
        "Paused"
    };
    let state: String = if a.channel.is_empty() {
        state_prefix.to_owned()
    } else {
        format!("{state_prefix} • {}", a.channel)
            .chars()
            .take(128)
            .collect()
    };
    let mut obj = serde_json::json!({
        "details": details,
        "state": state,
        "type": 3,
    });
    if a.playing
        && !a.is_live
        && let Some(rem) = a.remaining_secs
        && let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH)
    {
        obj["timestamps"] = serde_json::json!({ "end": now.as_secs().saturating_add(rem) });
    }
    serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": pid, "activity": obj },
        "nonce": nonce.to_string(),
    })
    .to_string()
}

trait IpcTransport: Read + Write {}
impl<T: Read + Write> IpcTransport for T {}

fn connect_discord() -> Option<Box<dyn IpcTransport>> {
    #[cfg(windows)]
    {
        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{i}");
            if let Ok(f) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)
            {
                return Some(Box::new(f));
            }
        }
        None
    }
    #[cfg(unix)]
    {
        use std::os::unix::net::UnixStream;
        let bases = [
            std::env::var("XDG_RUNTIME_DIR").ok(),
            std::env::var("TMPDIR").ok(),
            Some("/tmp".into()),
        ];
        for base in bases.into_iter().flatten() {
            for i in 0..10 {
                let path = format!("{base}/discord-ipc-{i}");
                if let Ok(s) = UnixStream::connect(path) {
                    let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                    let _ = s.set_write_timeout(Some(std::time::Duration::from_millis(500)));
                    return Some(Box::new(s));
                }
            }
        }
        None
    }
    #[cfg(not(any(windows, unix)))]
    {
        None
    }
}

fn send_frame(stream: &mut dyn IpcTransport, op: u32, payload: &str) -> bool {
    let frame = encode_frame(op, payload);
    if stream.write_all(&frame).is_err() {
        return false;
    }
    let mut hdr = [0u8; 8];
    if stream.read_exact(&mut hdr).is_err() {
        return false;
    }
    let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    if len > 65_536 {
        return false;
    }
    let mut discard = vec![0u8; len];
    stream.read_exact(&mut discard).is_ok()
}

fn worker_loop(rx: mpsc::Receiver<RpcMsg>, app_id: &str) {
    let pid = std::process::id();
    let mut conn: Option<Box<dyn IpcTransport>> = None;
    let mut nonce = 1u64;

    while let Ok(msg) = rx.recv() {
        match msg {
            RpcMsg::Stop => {
                if let Some(mut c) = conn.take() {
                    let _ = c.write_all(&encode_frame(OP_CLOSE, "{}"));
                }
                break;
            }
            RpcMsg::Set(act) => {
                if conn.is_none()
                    && act.is_some()
                    && let Some(mut c) = connect_discord()
                {
                    let hs = serde_json::json!({ "v": 1, "client_id": app_id }).to_string();
                    if send_frame(&mut *c, OP_HANDSHAKE, &hs) {
                        conn = Some(c);
                    }
                }
                if let Some(c) = conn.as_mut() {
                    nonce = nonce.wrapping_add(1);
                    let json = build_activity_json(pid, nonce, act.as_ref());
                    if !send_frame(&mut **c, OP_FRAME, &json) {
                        conn = None;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_discord_ipc_frame_and_clears_when_none() {
        let f = encode_frame(OP_FRAME, r#"{"ok":true}"#);
        assert_eq!(&f[0..4], &OP_FRAME.to_le_bytes());
        assert_eq!(&f[4..8], &(11u32).to_le_bytes());
        assert_eq!(&f[8..], br#"{"ok":true}"#);

        let cleared = build_activity_json(123, 1, None);
        assert!(cleared.contains(r#""activity":null"#));
    }
}
