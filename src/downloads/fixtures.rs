//! Download manager tests: local HTTP fixture server.
//!
//! A minimal, dependency-free HTTP/1.1 server on 127.0.0.1 that serves both
//! the fixture InnerTube endpoints (`/youtubei/v1/next`, `/youtubei/v1/player`)
//! and synthetic media bytes with scripted Range behaviour — no real network
//! access and no real Google services are ever contacted.

use std::io::{BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// One parsed fixture request.
#[derive(Debug, Clone)]
pub struct FixtureRequest {
    #[allow(dead_code)]
    pub method: String,
    pub path: String,
    pub range_start: Option<u64>,
    pub range_end: Option<u64>,
    pub connection_close: bool,
    #[allow(dead_code)]
    pub body: String,
}

/// One scripted fixture response. Handlers build these through
/// `MediaBytes` helpers so Range slicing stays consistent.
pub enum FixtureResponse {
    /// JSON body (200) — InnerTube endpoints.
    Json(String),
    /// Bare status code with an empty body (416, 500, ...).
    Status(u16),
    /// 200 with the full body (Range ignored).
    Full200(Vec<u8>),
    /// Proper `206` + `Content-Range` for `body` served at byte `start` of
    /// a `total`-byte object.
    Range206 {
        body: Vec<u8>,
        start: u64,
        total: u64,
    },
    /// `206` headers for the ranged body, but only `after` bytes are written
    /// before the connection drops (simulated network interruption).
    Truncated {
        body: Vec<u8>,
        start: u64,
        total: u64,
        after: usize,
    },
    /// `206` headers with the ranged body drip-fed in `piece`-byte writes,
    /// `delay` apart (deterministic pause/cancel windows).
    Slow {
        body: Vec<u8>,
        start: u64,
        total: u64,
        piece: usize,
        delay: Duration,
    },
    /// `206` headers followed by the body served at a fixed paced rate
    /// (`bps` bytes per second), *held* (nothing written, connection kept
    /// open) while `gate` is false. Used to reproduce a mid-transfer
    /// network interruption with identical bandwidth on both sides of
    /// the outage: the same pacing applies before and after the hold.
    /// While `kill` is set *and* the gate is closed, an in-flight body is
    /// terminated instead (the connection breaks mid-body — the fast
    /// transport-error variant of the interruption, like an unreachable
    /// network). `counter` accumulates the body bytes actually written so
    /// tests can measure the real server-side transfer rate.
    Paced {
        body: Vec<u8>,
        start: u64,
        total: u64,
        bps: u32,
        gate: Arc<AtomicBool>,
        kill: Arc<AtomicBool>,
        counter: Arc<AtomicU64>,
    },
    /// Accept the request and drop the connection without any response
    /// (transport-level interruption; the client sees a connection error).
    Drop,
}

/// Deterministic synthetic media bytes.
pub struct MediaBytes {
    pub data: Arc<Vec<u8>>,
}

impl MediaBytes {
    pub fn of(len: usize) -> Self {
        let mut data = Vec::with_capacity(len);
        let mut x: u32 = 0x1234_5678;
        for _ in 0..len {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            data.push((x >> 24) as u8);
        }
        Self {
            data: Arc::new(data),
        }
    }

    fn slice_for(&self, req: &FixtureRequest) -> (u64, Vec<u8>) {
        let len = self.data.len() as u64;
        let (start, end) = match (req.range_start, req.range_end) {
            (Some(s), Some(e)) => (s, e.min(len.saturating_sub(1))),
            (Some(s), None) => (s, len.saturating_sub(1)),
            _ => (0, len.saturating_sub(1)),
        };
        if start >= len {
            return (0, Vec::new());
        }
        (start, self.data[start as usize..=end as usize].to_vec())
    }

    /// Proper 206 + Content-Range (416 when the range is unsatisfiable).
    pub fn ranged(&self, req: &FixtureRequest) -> FixtureResponse {
        let len = self.data.len() as u64;
        let (start, body) = self.slice_for(req);
        if body.is_empty() && req.range_start.is_some_and(|s| s >= len) {
            return FixtureResponse::Status(416);
        }
        FixtureResponse::Range206 {
            body,
            start,
            total: len,
        }
    }

    /// 206 whose Content-Range start disagrees with the requested start.
    pub fn lying_start(&self, req: &FixtureRequest) -> FixtureResponse {
        let len = self.data.len() as u64;
        let (start, body) = self.slice_for(req);
        if body.is_empty() {
            return FixtureResponse::Status(416);
        }
        let lie = start.saturating_add(4096).min(len.saturating_sub(1));
        FixtureResponse::Range206 {
            body,
            start: lie,
            total: len,
        }
    }

    /// 200 with the full body, ignoring any Range header.
    pub fn full(&self) -> FixtureResponse {
        FixtureResponse::Full200(self.data.to_vec())
    }

    /// Ranged response truncated after `after` bytes.
    pub fn truncated(&self, req: &FixtureRequest, after: usize) -> FixtureResponse {
        let len = self.data.len() as u64;
        let (start, body) = self.slice_for(req);
        FixtureResponse::Truncated {
            body,
            start,
            total: len,
            after,
        }
    }

    /// Ranged response drip-fed slowly (deterministic pause windows).
    pub fn slow(&self, req: &FixtureRequest, piece: usize, delay: Duration) -> FixtureResponse {
        let len = self.data.len() as u64;
        let (start, body) = self.slice_for(req);
        FixtureResponse::Slow {
            body,
            start,
            total: len,
            piece,
            delay,
        }
    }

    /// Ranged response paced at `bps` bytes/second, held while `gate` is
    /// false (see [`FixtureResponse::Paced`]). `counter` receives the body
    /// bytes actually written; while `kill` is set and the gate is closed,
    /// the in-flight body is terminated mid-stream instead of held.
    #[allow(clippy::too_many_arguments)]
    pub fn paced(
        &self,
        req: &FixtureRequest,
        bps: u32,
        gate: Arc<AtomicBool>,
        kill: Arc<AtomicBool>,
        counter: Arc<AtomicU64>,
    ) -> FixtureResponse {
        let len = self.data.len() as u64;
        let (start, body) = self.slice_for(req);
        FixtureResponse::Paced {
            body,
            start,
            total: len,
            bps,
            gate,
            kill,
            counter,
        }
    }
}

pub struct FixtureServer {
    #[allow(dead_code)]
    pub port: u16,
    pub base: String,
    requests: Arc<Mutex<Vec<FixtureRequest>>>,
}

impl FixtureServer {
    pub fn requests(&self) -> Vec<FixtureRequest> {
        self.requests.lock().unwrap().clone()
    }

    /// Shared handle to the captured requests (survives the server
    /// wrapper — used by restart tests that span two managers).
    pub fn requests_handle(&self) -> Arc<Mutex<Vec<FixtureRequest>>> {
        Arc::clone(&self.requests)
    }
}

/// Spawn the fixture server. The handler runs on every request and
/// receives the server's own base URL (`http://127.0.0.1:<port>`) so
/// self-referencing fixture bodies (media URLs in `/player` responses)
/// can be built correctly.
pub fn spawn<H>(handler: H) -> FixtureServer
where
    H: Fn(&FixtureRequest, &str) -> FixtureResponse + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
    let port = listener.local_addr().unwrap().port();
    let base: Arc<OnceLock<String>> = Arc::new(OnceLock::new());
    let base_for_handler = Arc::clone(&base);
    let requests: Arc<Mutex<Vec<FixtureRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let handler = Arc::new(handler);
    let reqs = Arc::clone(&requests);
    let counter = Arc::new(AtomicUsize::new(0));
    std::thread::Builder::new()
        .name("dl-fixture".to_owned())
        .spawn(move || {
            for conn in listener.incoming() {
                let Ok(stream) = conn else { break };
                let handler = Arc::clone(&handler);
                let reqs = Arc::clone(&reqs);
                let counter = Arc::clone(&counter);
                let base = Arc::clone(&base_for_handler);
                std::thread::spawn(move || {
                    let _seq = counter.fetch_add(1, Ordering::SeqCst);
                    let _ = serve_one(stream, &handler, &reqs, &base);
                });
            }
        })
        .expect("spawn fixture thread");
    base.set(format!("http://127.0.0.1:{port}"))
        .expect("set fixture base once");
    FixtureServer {
        port,
        base: format!("127.0.0.1:{port}"),
        requests,
    }
}

fn serve_one<H>(
    stream: TcpStream,
    handler: &Arc<H>,
    requests: &Arc<Mutex<Vec<FixtureRequest>>>,
    base: &Arc<OnceLock<String>>,
) -> std::io::Result<()>
where
    H: Fn(&FixtureRequest, &str) -> FixtureResponse,
{
    let mut stream = stream;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = std::io::BufReader::new(stream.try_clone()?);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        if line == "\r\n" || line.is_empty() {
            break;
        }
        head.push_str(&line);
        if head.len() > 64 * 1024 {
            return Ok(());
        }
    }
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or_default().to_owned();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let path = parts.next().unwrap_or("/").to_owned();
    let mut content_length = 0usize;
    let mut range_start: Option<u64> = None;
    let mut range_end: Option<u64> = None;
    let mut connection_close = false;
    for line in head.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            content_length = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = lower.strip_prefix("connection:") {
            connection_close = v.to_ascii_lowercase().contains("close");
        } else if lower.strip_prefix("range:").is_some() {
            let spec = line[6..].trim();
            let spec = spec.strip_prefix("bytes=").unwrap_or(spec);
            let spec = spec.strip_prefix("bytes ").unwrap_or(spec);
            if let Some((s, e)) = spec.split_once('-') {
                range_start = (!s.is_empty()).then(|| s.trim().parse().ok()).flatten();
                range_end = (!e.is_empty()).then(|| e.trim().parse().ok()).flatten();
            }
        }
    }
    let mut body = vec![0u8; content_length.min(1024 * 1024)];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }
    let req = FixtureRequest {
        method,
        path,
        range_start,
        range_end,
        connection_close,
        body: String::from_utf8_lossy(&body).to_string(),
    };
    requests.lock().unwrap().push(req.clone());
    let base_url = base.get().cloned().unwrap_or_default();
    let resp = handler(&req, &base_url);
    write_response(&mut stream, &resp)
}

fn write_response(stream: &mut TcpStream, resp: &FixtureResponse) -> std::io::Result<()> {
    let head = match resp {
        FixtureResponse::Json(body) => format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        ),
        FixtureResponse::Status(code) => format!(
            "HTTP/1.1 {} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            code
        ),
        FixtureResponse::Full200(body) => format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        ),
        FixtureResponse::Range206 { body, start, total } => {
            let end = start + body.len().saturating_sub(1) as u64;
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                end,
                total,
                body.len()
            )
        }
        FixtureResponse::Truncated {
            body, start, total, ..
        } => {
            let end = start + body.len().saturating_sub(1) as u64;
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                end,
                total,
                body.len()
            )
        }
        FixtureResponse::Slow {
            body, start, total, ..
        } => {
            let end = start + body.len().saturating_sub(1) as u64;
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                end,
                total,
                body.len()
            )
        }
        FixtureResponse::Paced {
            body, start, total, ..
        } => {
            let end = start + body.len().saturating_sub(1) as u64;
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                end,
                total,
                body.len()
            )
        }
        FixtureResponse::Drop => String::new(),
    };
    stream.write_all(head.as_bytes())?;
    match resp {
        FixtureResponse::Json(body) => stream.write_all(body.as_bytes()),
        FixtureResponse::Status(_) => Ok(()),
        FixtureResponse::Full200(body) => stream.write_all(body),
        FixtureResponse::Range206 { body, .. } => stream.write_all(body),
        FixtureResponse::Truncated { body, after, .. } => {
            let cut = (*after).min(body.len());
            stream.write_all(&body[..cut])?;
            // Drop the connection without finishing the body.
            Ok(())
        }
        FixtureResponse::Slow {
            body, piece, delay, ..
        } => {
            for chunk in body.chunks((*piece).max(1)) {
                stream.write_all(chunk)?;
                std::thread::sleep(*delay);
            }
            Ok(())
        }
        FixtureResponse::Paced {
            body,
            bps,
            gate,
            kill,
            counter,
            ..
        } => {
            // Fixed pacing on both sides of the interruption: the hold only
            // gates *when* bytes flow, never how fast.
            let piece = 64 * 1024;
            let per = Duration::from_secs_f64(piece as f64 / f64::from((*bps).max(1)));
            for chunk in body.chunks(piece) {
                if kill.load(Ordering::SeqCst) && !gate.load(Ordering::SeqCst) {
                    // Fast transport-error interruption: the connection
                    // breaks mid-body instead of idling out.
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    return Ok(());
                }
                while !gate.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                stream.write_all(chunk)?;
                counter.fetch_add(chunk.len() as u64, Ordering::SeqCst);
                std::thread::sleep(per);
            }
            Ok(())
        }
        FixtureResponse::Drop => {
            // Simulate a dead connection: no response at all.
            let _ = stream.shutdown(std::net::Shutdown::Both);
            Ok(())
        }
    }
}

/// Fixture InnerTube `/next` response (visitorData + details).
pub fn next_body() -> String {
    r#"{"responseContext":{"visitorData":"FIXTURE_VISITOR_123"},"videoDetails":{"videoId":"FIXVID000000001","title":"Fixture Video","author":"Fixture Channel","lengthSeconds":"300"}}"#.to_owned()
}

/// Fixture InnerTube `/player` response: one 1080p30 VP9 video format and
/// one default Opus audio format, both pointing at `media_base`.
pub fn player_body(media_base: &str, video_len: usize, audio_len: usize) -> String {
    format!(
        r#"{{"playabilityStatus":{{"status":"OK"}},"videoDetails":{{"videoId":"FIXVID000000001","title":"Fixture Video","author":"Fixture Channel","isLive":false}},"streamingData":{{"adaptiveFormats":[{{"itag":137,"url":"{media_base}/media/video","mimeType":"video/webm; codecs=\"vp9\"","bitrate":2500000,"contentLength":"{video_len}","qualityLabel":"1080p","width":1920,"height":1080,"fps":30}},{{"itag":251,"url":"{media_base}/media/audio","mimeType":"audio/webm; codecs=\"opus\"","bitrate":128000,"contentLength":"{audio_len}","audioTrack":{{"id":"en.3","displayName":"English original","audioIsDefault":true}}}}]}}}}"#
    )
}
