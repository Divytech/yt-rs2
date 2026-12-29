use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Rect, TextureHandle, TextureOptions, Ui};
use image::ImageReader;
use image::imageops::FilterType;
use reqwest::Client;
use tokio::runtime::Handle;
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;

use crate::storage::disk_cache::{DiskThumbBacking, parse_thumb_cache_directives};

pub const MAX_CACHE_BYTES: usize = 24 * 1024 * 1024;
pub const MINIMIZED_TRIM_BYTES: usize = 6 * 1024 * 1024;
const MAX_INFLIGHT: usize = 8;
const MAX_THUMB_BYTES: usize = 4 * 1024 * 1024;
const MAX_DECODE_ALLOC_BYTES: u64 = 16 * 1024 * 1024;
const MAX_THUMB_DIM: u32 = 4096;
const HQ_THUMB_MAX_DIM: u32 = 1920;
const FAILED_COOLDOWN: Duration = Duration::from_secs(30);

struct ReadyThumb {
    tex: TextureHandle,
    bytes: usize,
    last_used: u64,
}

enum ThumbEntry {
    Loading,
    Ready(ReadyThumb),
    Failed(Instant),
}

struct DecodedThumb {
    gen_id: u64,
    key: String,
    image: Option<ColorImage>,
}

pub fn quantize_thumb_px(logical_w: f32, logical_h: f32, ppp: f32) -> (u32, u32) {
    let w = (logical_w.max(1.0) * ppp.clamp(1.0, 2.5)).round() as u32;
    let h = (logical_h.max(1.0) * ppp.clamp(1.0, 2.5)).round() as u32;
    if h > w {
        // Portrait surfaces (Shorts player): preserve vertical detail instead of
        // clamping to the 360 px landscape thumbnail ceiling.
        if w <= 360 && h <= 640 {
            (360, 640)
        } else if w <= 540 && h <= 960 {
            (540, 960)
        } else if w <= 720 && h <= 1280 {
            (720, 1280)
        } else {
            (1080, 1920)
        }
    } else if w <= 320 && h <= 180 {
        (320, 180)
    } else if w <= 480 && h <= 270 {
        (480, 270)
    } else {
        (640, 360)
    }
}

pub struct ThumbCache {
    rt: Handle,
    http: Client,
    sem: Arc<Semaphore>,
    tx: Sender<DecodedThumb>,
    rx: Receiver<DecodedThumb>,
    entries: HashMap<String, ThumbEntry>,
    inflight_tasks: HashMap<String, AbortHandle>,
    disk: Option<DiskThumbBacking>,
    mem_hits: AtomicU64,
    mem_misses: AtomicU64,
    total_bytes: usize,
    tick: u64,
    gen_id: u64,
}

impl ThumbCache {
    pub fn new(rt: Handle, http: Client) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            rt,
            http,
            sem: Arc::new(Semaphore::new(MAX_INFLIGHT)),
            tx,
            rx,
            entries: HashMap::new(),
            inflight_tasks: HashMap::new(),
            disk: None,
            mem_hits: AtomicU64::new(0),
            mem_misses: AtomicU64::new(0),
            total_bytes: 0,
            tick: 1,
            gen_id: 1,
        }
    }

    pub fn set_disk_backing(&mut self, disk: Option<DiskThumbBacking>) {
        self.disk = disk;
    }

    pub fn cache_hit_stats(&self) -> (u64, u64, u64, u64) {
        let (dh, dm) = self.disk.as_ref().map_or((0, 0), |d| d.stats());
        (
            self.mem_hits.load(Ordering::Relaxed),
            self.mem_misses.load(Ordering::Relaxed),
            dh,
            dm,
        )
    }

    pub fn clear(&mut self) {
        self.gen_id = self.gen_id.wrapping_add(1);
        for (_, h) in self.inflight_tasks.drain() {
            h.abort();
        }
        self.entries.clear();
        self.total_bytes = 0;
    }

    pub fn begin_frame(&mut self) {
        self.tick = self.tick.saturating_add(1);
    }

    #[cfg(test)]
    pub(crate) fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn trim_to_bytes(&mut self, max_bytes: usize) {
        while self.total_bytes > max_bytes {
            let victim = self
                .entries
                .iter()
                .filter_map(|(k, v)| match v {
                    ThumbEntry::Ready(r) if r.last_used.saturating_add(1) < self.tick => {
                        Some((k.clone(), r.last_used))
                    }
                    _ => None,
                })
                .min_by_key(|(_, used)| *used)
                .map(|(k, _)| k);
            let Some(k) = victim else {
                break;
            };
            if let Some(ThumbEntry::Ready(removed)) = self.entries.remove(&k) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.bytes);
            }
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            if msg.gen_id != self.gen_id {
                continue;
            }
            self.inflight_tasks.remove(&msg.key);
            let entry = match msg.image {
                Some(img) => {
                    let bytes = img.size[0] * img.size[1] * 4;
                    let tex = ctx.load_texture(&msg.key, img, TextureOptions::LINEAR);
                    self.total_bytes = self.total_bytes.saturating_add(bytes);
                    ThumbEntry::Ready(ReadyThumb {
                        tex,
                        bytes,
                        last_used: self.tick,
                    })
                }
                None => ThumbEntry::Failed(Instant::now()),
            };
            if let Some(ThumbEntry::Ready(prev)) = self.entries.insert(msg.key, entry) {
                self.total_bytes = self.total_bytes.saturating_sub(prev.bytes);
            }
        }
        if self.total_bytes > MAX_CACHE_BYTES {
            self.trim_to_bytes(MAX_CACHE_BYTES);
        }
    }

    /// Returns the cached texture ID and natural pixel size for `url` (starting
    /// a background fetch if missing) without painting it directly.
    pub fn texture(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        url: &str,
    ) -> Option<(egui::TextureId, egui::Vec2)> {
        if url.is_empty() || !url.starts_with("https://") {
            return None;
        }
        let expired_failure = matches!(
            self.entries.get(url),
            Some(ThumbEntry::Failed(at)) if at.elapsed() >= FAILED_COOLDOWN
        );
        if expired_failure {
            self.entries.remove(url);
        }

        match self.entries.get_mut(url) {
            Some(ThumbEntry::Ready(ready)) => {
                self.mem_hits.fetch_add(1, Ordering::Relaxed);
                ready.last_used = self.tick;
                Some((ready.tex.id(), ready.tex.size_vec2()))
            }
            Some(ThumbEntry::Loading | ThumbEntry::Failed(_)) => None,
            None => {
                self.mem_misses.fetch_add(1, Ordering::Relaxed);
                self.entries.insert(url.to_owned(), ThumbEntry::Loading);
                let tx = self.tx.clone();
                let http = self.http.clone();
                let rt = self.rt.clone();
                let sem = Arc::clone(&self.sem);
                let disk = self.disk.clone().filter(|disk| !disk.is_private());
                let key = url.to_owned();
                let url_req = key.clone();
                let gen_id = self.gen_id;
                let ctx = ui.ctx().clone();
                let (max_w, max_h) =
                    quantize_thumb_px(rect.width(), rect.height(), ui.ctx().pixels_per_point());
                let jh = self.rt.spawn(async move {
                    let _permit = match sem.acquire_owned().await {
                        Ok(p) => p,
                        Err(_) => return,
                    };
                    let image =
                        download_thumb(&rt, &http, disk.as_ref(), &url_req, max_w, max_h).await;
                    let _ = tx.send(DecodedThumb {
                        gen_id,
                        key: url_req,
                        image,
                    });
                    ctx.request_repaint();
                });
                self.inflight_tasks.insert(key, jh.abort_handle());
                None
            }
        }
    }

    /// Fetch the first reachable HTTPS candidate at original quality (capped at `1920 px`
    /// longest side) under an `hq:` cache key so small grid thumbnails never cap the Shorts
    /// player poster, while reusing raw disk-cached bytes without extra network fetches.
    pub fn texture_hq(
        &mut self,
        ui: &mut Ui,
        urls: &[String],
    ) -> Option<(egui::TextureId, egui::Vec2)> {
        let valid: Vec<String> = urls
            .iter()
            .filter(|u| u.starts_with("https://"))
            .cloned()
            .collect();
        let primary = valid.first()?;
        let cache_key = format!("hq:{primary}");
        let expired_failure = matches!(
            self.entries.get(&cache_key),
            Some(ThumbEntry::Failed(at)) if at.elapsed() >= FAILED_COOLDOWN
        );
        if expired_failure {
            self.entries.remove(&cache_key);
        }

        match self.entries.get_mut(&cache_key) {
            Some(ThumbEntry::Ready(ready)) => {
                self.mem_hits.fetch_add(1, Ordering::Relaxed);
                ready.last_used = self.tick;
                Some((ready.tex.id(), ready.tex.size_vec2()))
            }
            Some(ThumbEntry::Loading | ThumbEntry::Failed(_)) => None,
            None => {
                self.mem_misses.fetch_add(1, Ordering::Relaxed);
                self.entries.insert(cache_key.clone(), ThumbEntry::Loading);
                let tx = self.tx.clone();
                let http = self.http.clone();
                let rt = self.rt.clone();
                let sem = Arc::clone(&self.sem);
                let disk = self.disk.clone().filter(|disk| !disk.is_private());
                let key_task = cache_key.clone();
                let gen_id = self.gen_id;
                let ctx = ui.ctx().clone();
                let jh = self.rt.spawn(async move {
                    let _permit = match sem.acquire_owned().await {
                        Ok(p) => p,
                        Err(_) => return,
                    };
                    let image = download_thumb_candidates(
                        &rt,
                        &http,
                        disk.as_ref(),
                        &valid,
                        HQ_THUMB_MAX_DIM,
                        HQ_THUMB_MAX_DIM,
                    )
                    .await;
                    let _ = tx.send(DecodedThumb {
                        gen_id,
                        key: key_task,
                        image,
                    });
                    ctx.request_repaint();
                });
                self.inflight_tasks.insert(cache_key, jh.abort_handle());
                None
            }
        }
    }

    pub fn paint(&mut self, ui: &mut Ui, rect: Rect, url: &str, rounding: f32) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter()
            .rect_filled(rect, rounding, ui.visuals().faint_bg_color);
        if let Some((tex_id, _)) = self.texture(ui, rect, url) {
            let mesh_uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            egui::Image::new((tex_id, rect.size()))
                .uv(mesh_uv)
                .corner_radius(rounding)
                .paint_at(ui, rect);
        }
    }

    /// Paint a thumbnail cropped to fill `rect` without distortion or baked-in
    /// 4:3 letterbox bars (e.g. YouTube `hqdefault.jpg` drawn into 16:9 history rows).
    pub fn paint_cover(&mut self, ui: &mut Ui, rect: Rect, url: &str, rounding: f32) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter()
            .rect_filled(rect, rounding, ui.visuals().faint_bg_color);
        if let Some((tex_id, tex_size)) = self.texture(ui, rect, url) {
            let mesh_uv = crate::ui::cover_uv(tex_size, rect.size());
            egui::Image::new((tex_id, rect.size()))
                .uv(mesh_uv)
                .corner_radius(rounding)
                .paint_at(ui, rect);
        }
    }
}

fn decode_and_scale_thumb(bytes: &[u8], max_w: u32, max_h: u32) -> Option<ColorImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_THUMB_DIM);
    limits.max_image_height = Some(MAX_THUMB_DIM);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    if img.width() == 0 || img.height() == 0 {
        return None;
    }
    let scaled = if img.width() > max_w || img.height() > max_h {
        img.resize(max_w, max_h, FilterType::Triangle)
    } else {
        img
    };
    let rgba = scaled.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        &rgba,
    ))
}

async fn download_thumb_candidates(
    rt: &Handle,
    http: &Client,
    disk: Option<&DiskThumbBacking>,
    urls: &[String],
    max_w: u32,
    max_h: u32,
) -> Option<ColorImage> {
    for url in urls {
        if let Some(img) = download_thumb(rt, http, disk, url, max_w, max_h).await {
            return Some(img);
        }
    }
    None
}

async fn download_thumb(
    rt: &Handle,
    http: &Client,
    disk: Option<&DiskThumbBacking>,
    url: &str,
    max_w: u32,
    max_h: u32,
) -> Option<ColorImage> {
    if let Some(d) = disk {
        let d_check = d.clone();
        let u_check = url.to_owned();
        if let Ok(Some(bytes)) = rt
            .spawn_blocking(move || d_check.try_read_bytes(&u_check))
            .await
        {
            let d_corrupt = d.clone();
            let u_corrupt = url.to_owned();
            let decoded = rt
                .spawn_blocking(move || {
                    let img = decode_and_scale_thumb(&bytes, max_w, max_h);
                    if img.is_none() {
                        d_corrupt.report_corrupt(&u_corrupt);
                    }
                    img
                })
                .await
                .ok()
                .flatten();
            if decoded.is_some() {
                return decoded;
            }
        }
    }

    let mut resp = http
        .get(url)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let cache_ttl = parse_thumb_cache_directives(
        resp.headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
    );
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    if resp
        .content_length()
        .is_some_and(|n| n > MAX_THUMB_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        if bytes.len().saturating_add(chunk.len()) > MAX_THUMB_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let disk_store = disk.cloned();
    let url_store = url.to_owned();
    rt.spawn_blocking(move || {
        let img = decode_and_scale_thumb(&bytes, max_w, max_h)?;
        if let (Some(d), Some(ttl)) = (disk_store, cache_ttl) {
            d.store_bytes(&url_store, &mime, ttl, &bytes);
        }
        Some(img)
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn encode_test_png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([20, 120, 220, 255]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn quantizes_and_resizes_oversized_thumbnail_cleanly() {
        assert_eq!(quantize_thumb_px(148.0, 83.0, 1.0), (320, 180));
        assert_eq!(quantize_thumb_px(280.0, 158.0, 1.5), (480, 270));
        // Portrait rects keep vertical detail instead of clamping to 360 px high.
        assert_eq!(quantize_thumb_px(360.0, 640.0, 1.0), (360, 640));
        assert_eq!(quantize_thumb_px(450.0, 800.0, 1.2), (540, 960));
        assert_eq!(quantize_thumb_px(540.0, 960.0, 1.25), (720, 1280));
        let large = encode_test_png(1280, 720);
        let scaled = decode_and_scale_thumb(&large, 320, 180).expect("scaled thumb");
        assert!(scaled.size[0] <= 320 && scaled.size[1] <= 180);
        assert!(scaled.size[0] > 0 && scaled.size[1] > 0);
        // HQ decode preserves original 1280x720 and 720x1280 dimensions untouched.
        let hq =
            decode_and_scale_thumb(&large, HQ_THUMB_MAX_DIM, HQ_THUMB_MAX_DIM).expect("hq thumb");
        assert_eq!(hq.size, [1280, 720]);
    }

    #[test]
    fn evicts_lru_by_byte_budget_and_promotes_recent() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut cache = ThumbCache::new(rt.handle().clone(), Client::new());
        let ctx = egui::Context::default();
        let small = ColorImage::filled([320, 180], egui::Color32::RED);
        let entry_bytes = 320 * 180 * 4;
        for (i, tick) in [(1usize, 1u64), (2, 2), (3, 3)] {
            cache.tick = tick;
            let key = format!("https://example.invalid/{i}.png");
            let tex = ctx.load_texture(&key, small.clone(), TextureOptions::LINEAR);
            cache.entries.insert(
                key,
                ThumbEntry::Ready(ReadyThumb {
                    tex,
                    bytes: entry_bytes,
                    last_used: tick,
                }),
            );
            cache.total_bytes += entry_bytes;
        }
        // Promote item 1 so item 2 becomes oldest LRU.
        cache.tick = 10;
        if let Some(ThumbEntry::Ready(r)) = cache.entries.get_mut("https://example.invalid/1.png") {
            r.last_used = 10;
        }
        cache.trim_to_bytes(entry_bytes * 2);
        assert_eq!(cache.total_bytes(), entry_bytes * 2);
        assert!(cache.entries.contains_key("https://example.invalid/1.png"));
        assert!(!cache.entries.contains_key("https://example.invalid/2.png"));
        assert!(cache.entries.contains_key("https://example.invalid/3.png"));
    }

    #[test]
    fn disk_thumb_cache_serves_hits_and_recovers_from_corrupt_file() {
        use std::collections::HashMap;
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::{RwLock, atomic::AtomicBool, atomic::AtomicUsize};

        let png = encode_test_png(160, 90);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let net_hits = Arc::new(AtomicUsize::new(0));
        let net_hits_srv = Arc::clone(&net_hits);
        let png_srv = png.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(3) {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let req_str = String::from_utf8_lossy(&buf);
                net_hits_srv.fetch_add(1, Ordering::Relaxed);
                let cc = if req_str.contains("/nostore.png") {
                    "no-store"
                } else {
                    "public, max-age=3600"
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nCache-Control: {cc}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    png_srv.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&png_srv);
            }
        });

        let dir =
            std::env::temp_dir().join(format!("yt_rs_thumb_disk_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = crate::storage::StoragePaths::for_root(&dir);
        paths.ensure_dirs().unwrap();
        let backing = DiskThumbBacking::new(
            paths.thumbs_dir.clone(),
            1024 * 1024,
            Arc::new(AtomicBool::new(false)),
            Arc::new(RwLock::new(HashMap::new())),
            None,
        );

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let http = Client::new();
        let url_cached = format!("http://{addr}/cached.png");
        let url_nostore = format!("http://{addr}/nostore.png");

        rt.block_on(async {
            // 1. Cold fetch hits HTTP and persists compressed PNG to disk.
            let img1 =
                download_thumb(rt.handle(), &http, Some(&backing), &url_cached, 160, 90).await;
            assert!(img1.is_some());
            assert_eq!(net_hits.load(Ordering::Relaxed), 1);

            // 2. Second fetch hits disk with zero HTTP traffic.
            let img2 =
                download_thumb(rt.handle(), &http, Some(&backing), &url_cached, 160, 90).await;
            assert!(img2.is_some());
            assert_eq!(net_hits.load(Ordering::Relaxed), 1);
            assert_eq!(backing.stats().0, 1);

            // 3. Corrupt disk file triggers automatic fallback to HTTP & repairs file.
            let key = crate::storage::disk_cache::thumb_cache_key(&url_cached);
            let disk_path = crate::storage::disk_cache::safe_thumb_path(&paths, &key).unwrap();
            std::fs::write(&disk_path, b"corrupt").unwrap();
            let img3 =
                download_thumb(rt.handle(), &http, Some(&backing), &url_cached, 160, 90).await;
            assert!(img3.is_some());
            assert_eq!(net_hits.load(Ordering::Relaxed), 2);
            assert_eq!(std::fs::read(&disk_path).unwrap(), png);

            // 4. Cache-Control: no-store decodes but never writes to disk.
            let img4 =
                download_thumb(rt.handle(), &http, Some(&backing), &url_nostore, 160, 90).await;
            assert!(img4.is_some());
            let nostore_key = crate::storage::disk_cache::thumb_cache_key(&url_nostore);
            assert!(
                !crate::storage::disk_cache::safe_thumb_path(&paths, &nostore_key)
                    .unwrap()
                    .exists()
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
