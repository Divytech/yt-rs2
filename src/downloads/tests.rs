//! Download manager backend: integration tests against local HTTP
//! fixtures and synthetic media (see `fixtures.rs`). No real network access,
//! no real Google services, no real account is ever contacted.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::fixtures::{self, FixtureRequest, FixtureResponse, FixtureServer, MediaBytes};
use super::model::{
    DownloadDestination, DownloadEvent, DownloadNetPhase, DownloadQualityChoice, DownloadRequest,
    DownloadStatus,
};
use super::{DownloadDeps, DownloadItemView, DownloadManager};
use crate::api::InnerTubeSession;
use crate::storage::StoragePaths;
use crate::storage::models::DownloadRecord;
use crate::storage::worker::{StorageCmd, StorageEvent, StorageWorker};

const VIDEO_LEN: usize = 4 * 1024 * 1024;
const AUDIO_LEN: usize = 512 * 1024;
const PROFILE: i64 = 1;

/// Scripted media behaviour; shared mutable so tests can flip the source
/// mid-run (failure → recovery).
#[derive(Clone)]
enum Mode {
    /// Proper 206 + Content-Range.
    Proper,
    /// 206 whose Content-Range start disagrees with the request.
    LieStart,
    /// The first video media response is truncated after `after` bytes;
    /// later responses are proper (one simulated interruption).
    TruncateOnce(usize),
    /// Proper ranged responses, drip-fed (deterministic pause windows).
    Slow,
    /// Proper until the Nth video media request; then the media is gone
    /// (404).
    Flaky(usize),
    /// Every media response is 416.
    All416,
    /// Proper until the Nth video media request; then every response
    /// ignores Range (200 + full body).
    NoRangeAfter(usize),
}

struct Harness {
    paths: StoragePaths,
    manager: DownloadManager,
    worker: StorageWorker,
    rt: tokio::runtime::Runtime,
    video: Arc<Vec<u8>>,
    audio: Arc<Vec<u8>>,
    server: FixtureServer,
    mode: Arc<Mutex<Mode>>,
    root: PathBuf,
}

impl Harness {
    fn new(tag: &str, mode: Mode) -> Self {
        let root = temp_root(tag);
        let paths = StoragePaths::for_root(&root);
        paths.ensure_dirs().unwrap();
        let worker = StorageWorker::spawn(paths.clone(), PROFILE, None).unwrap();
        let video = MediaBytes::of(VIDEO_LEN);
        let audio = MediaBytes::of(AUDIO_LEN);
        let video_data = Arc::clone(&video.data);
        let audio_data = Arc::clone(&audio.data);
        let mode_cell = Arc::new(Mutex::new(mode));
        let mode_cell2 = Arc::clone(&mode_cell);
        let video_hits = Arc::new(AtomicUsize::new(0));
        let video_hits2 = Arc::clone(&video_hits);
        let server = fixtures::spawn(move |req: &FixtureRequest, base: &str| -> FixtureResponse {
            if req.path.contains("/youtubei/v1/next") {
                return FixtureResponse::Json(fixtures::next_body());
            }
            if req.path.contains("/youtubei/v1/player") {
                return FixtureResponse::Json(fixtures::player_body(base, VIDEO_LEN, AUDIO_LEN));
            }
            let media = MediaBytes {
                data: if req.path.ends_with("/media/video") {
                    Arc::clone(&video_data)
                } else {
                    Arc::clone(&audio_data)
                },
            };
            if req.path.ends_with("/media/audio") {
                // Audio always serves properly unless the script says the
                // media is gone.
                return match &*mode_cell2.lock().unwrap() {
                    Mode::Flaky(n) if video_hits2.load(Ordering::SeqCst) > *n => {
                        FixtureResponse::Status(404)
                    }
                    Mode::All416 => FixtureResponse::Status(416),
                    _ => media.ranged(req),
                };
            }
            if req.path.ends_with("/media/video") {
                let n = video_hits2.fetch_add(1, Ordering::SeqCst);
                let mode = mode_cell2.lock().unwrap().clone();
                return match mode {
                    Mode::Proper => media.ranged(req),
                    Mode::LieStart => {
                        // Lie only on the second request: a partial already
                        // exists, and the engine must discard it rather than
                        // append incompatible bytes.
                        if n == 1 {
                            media.lying_start(req)
                        } else {
                            media.ranged(req)
                        }
                    }
                    Mode::TruncateOnce(after) => {
                        if n == 0 {
                            media.truncated(req, after)
                        } else {
                            media.ranged(req)
                        }
                    }
                    Mode::Slow => media.slow(req, 8 * 1024, Duration::from_millis(5)),
                    Mode::Flaky(gone_after) => {
                        if n > gone_after {
                            FixtureResponse::Status(404)
                        } else {
                            media.ranged(req)
                        }
                    }
                    Mode::All416 => FixtureResponse::Status(416),
                    Mode::NoRangeAfter(flip) => {
                        if n > flip {
                            media.full()
                        } else {
                            media.ranged(req)
                        }
                    }
                };
            }
            FixtureResponse::Status(404)
        });
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
        let manager = DownloadManager::new(DownloadDeps {
            rt: rt.handle().clone(),
            http: crate::api::build_http_client(),
            api: Arc::new(api),
            ui_ctx: None,
        });
        manager.set_storage(Some(worker.cmd_tx()), &paths);
        Self {
            paths,
            manager,
            worker,
            rt,
            video: video.data,
            audio: audio.data,
            server,
            mode: mode_cell,
            root,
        }
    }

    fn set_mode(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
    }

    fn teardown(self) {
        let Harness {
            root,
            rt,
            mut worker,
            ..
        } = self;
        rt.shutdown_timeout(Duration::from_secs(5));
        worker.shutdown_and_flush();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Stop this session's runtime and worker but keep the files and the
    /// fixture server alive; the restart-recovery test builds its second
    /// session on the result.
    fn hibernate(self) -> Hibernated {
        let Harness {
            paths,
            manager,
            server,
            root,
            rt,
            mut worker,
            ..
        } = self;
        drop(manager);
        rt.shutdown_timeout(Duration::from_secs(5));
        worker.shutdown_and_flush();
        let requests = server.requests_handle();
        Hibernated {
            root,
            server_base: server.base,
            requests,
            paths,
        }
    }
}

/// The surviving pieces of a hibernated harness.
struct Hibernated {
    root: PathBuf,
    server_base: String,
    requests: Arc<Mutex<Vec<FixtureRequest>>>,
    paths: StoragePaths,
}

fn temp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "yt-rs-dl-{tag}-{}-{}",
        std::process::id(),
        Instant::now().elapsed().as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if pred() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

fn status_of(manager: &DownloadManager, id: u64) -> Option<DownloadStatus> {
    manager
        .items(PROFILE)
        .into_iter()
        .find(|v| v.id == id)
        .map(|v| v.status.clone())
}

fn view_of(manager: &DownloadManager, id: u64) -> Option<DownloadItemView> {
    manager.items(PROFILE).into_iter().find(|v| v.id == id)
}

fn request(video_id: &str, title: &str, quality: DownloadQualityChoice) -> DownloadRequest {
    DownloadRequest {
        video_id: video_id.to_owned(),
        title: title.to_owned(),
        channel_name: "Fixture Channel".to_owned(),
        thumb_url: String::new(),
        quality,
        destination: DownloadDestination::Managed,
    }
}

fn quality() -> DownloadQualityChoice {
    DownloadQualityChoice::Video {
        tier: 1080,
        fps: None,
    }
}

fn query_records(worker: &StorageWorker, profile: i64) -> Vec<DownloadRecord> {
    worker.send(StorageCmd::QueryDownloads {
        epoch: 1,
        profile_id: profile,
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        while let Some(ev) = worker.try_recv() {
            if let StorageEvent::DownloadsLoaded {
                records: Ok(records),
                profile_id: p,
                ..
            } = ev
                && p == profile
            {
                return records;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("storage worker did not answer QueryDownloads in time");
}

fn managed_file(root: &std::path::Path, profile: i64, glob: &str) -> Option<PathBuf> {
    let dir = root
        .join("data")
        .join("downloads")
        .join(profile.to_string());
    let mut found = None;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.contains(glob) {
                found = Some(e.path());
            }
        }
    }
    found
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn successful_download_completes_with_exact_bytes_and_record() {
    let h = Harness::new("success", Mode::Proper);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .expect("enqueue");
    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "download should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    // Exact bytes, nothing invented.
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    let af = managed_file(&h.root, PROFILE, ".audio.").expect("audio file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    assert_eq!(std::fs::read(&af).unwrap(), *h.audio);
    assert!(
        managed_file(&h.root, PROFILE, ".part").is_none(),
        "no partials left"
    );
    let view = view_of(&h.manager, id).unwrap();
    assert_eq!(view.downloaded_bytes, view.total_bytes.unwrap());
    assert_eq!(view.percent(), Some(100.0));
    // Record persisted as completed with stored paths.
    let records = query_records(&h.worker, PROFILE);
    let rec = records.iter().find(|r| r.download_id == id).unwrap();
    assert_eq!(rec.status, "completed");
    assert!(rec.local_paths_json.is_some());
    assert_eq!(rec.video_itag, Some(137));
    assert_eq!(rec.audio_itag, Some(251));
    // Multi-chunk Range download actually happened.
    let starts: Vec<Option<u64>> = h
        .server
        .requests()
        .iter()
        .filter(|r| r.path.ends_with("/media/video"))
        .map(|r| r.range_start)
        .collect();
    assert!(starts.len() >= 4, "expected 4 chunks, got {starts:?}");
    assert_eq!(starts[0], Some(0));
    h.teardown();
}

#[test]
fn pause_and_resume_complete_from_partial() {
    let h = Harness::new("pause", Mode::Slow);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(20), || {
            view_of(&h.manager, id)
                .map(|v| v.downloaded_bytes > 64 * 1024)
                .unwrap_or(false)
        }),
        "download should make progress before pause"
    );
    assert!(h.manager.pause(id));
    assert!(wait_until(Duration::from_secs(10), || {
        matches!(status_of(&h.manager, id), Some(DownloadStatus::Paused))
    }));
    // The partial file is a proper prefix of the source.
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("partial video");
    let partial = std::fs::read(&vf).unwrap();
    assert!(partial.len() < VIDEO_LEN);
    assert_eq!(&partial[..], &h.video[..partial.len()]);
    let paused_len = partial.len() as u64;
    // The paused state is persisted.
    assert!(wait_until(Duration::from_secs(10), || {
        query_records(&h.worker, PROFILE)
            .iter()
            .find(|r| r.download_id == id)
            .map(|r| r.status == "paused")
            .unwrap_or(false)
    }));
    assert!(h.manager.resume(id));
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "resumed download should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("final video");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    // Resume continued from the paused prefix.
    assert!(
        h.server
            .requests()
            .iter()
            .any(|r| { r.path.ends_with("/media/video") && r.range_start == Some(paused_len) }),
        "resume should issue a Range at the paused prefix"
    );
    h.teardown();
}

#[test]
fn lying_content_range_discards_partial_and_restarts() {
    let h = Harness::new("lie", Mode::LieStart);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "download should complete despite the lying server, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    h.teardown();
}

#[test]
fn no_range_support_on_resume_restarts_from_zero() {
    // Proper ranged chunks first, then the server starts ignoring Range:
    // the engine must discard the partial instead of appending a full body.
    let h = Harness::new("norange", Mode::NoRangeAfter(1));
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "restart-from-zero should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    h.teardown();
}

#[test]
fn always_416_fails_honestly() {
    let h = Harness::new("r416", Mode::All416);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(
                status_of(&h.manager, id),
                Some(DownloadStatus::Failed { kind, .. })
                    if kind == super::model::DownloadFailureKind::SourceUnavailable
            )
        }),
        "416 should fail honestly, status: {:?}",
        status_of(&h.manager, id)
    );
    h.teardown();
}

#[test]
fn interrupted_network_body_retries_and_completes() {
    // First chunk response truncates at 0 bytes; the engine retries from
    // the file length and completes.
    let h = Harness::new("truncate", Mode::TruncateOnce(0));
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "truncated bodies should retry to completion, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    h.teardown();
}

#[test]
fn cancel_discards_partial_then_retry_redownloads() {
    let h = Harness::new("cancel", Mode::Slow);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(wait_until(Duration::from_secs(20), || {
        view_of(&h.manager, id)
            .map(|v| v.downloaded_bytes > 64 * 1024)
            .unwrap_or(false)
    }));
    assert!(h.manager.cancel(id));
    assert!(wait_until(Duration::from_secs(10), || {
        matches!(status_of(&h.manager, id), Some(DownloadStatus::Cancelled))
    }));
    assert!(managed_file(&h.root, PROFILE, ".part").is_none());
    // Retry re-arms the same item.
    assert!(h.manager.retry(id));
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "retried download should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    h.teardown();
}

#[test]
fn retry_after_source_failure_resumes_kept_partial() {
    // The source disappears after the first chunk: the item fails with the
    // partial kept; flipping the fixture back on and retrying completes
    // from the partial.
    let h = Harness::new("retry", Mode::Flaky(1));
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(
                status_of(&h.manager, id),
                Some(DownloadStatus::Failed { .. })
            )
        }),
        "source loss should fail the download, status: {:?}",
        status_of(&h.manager, id)
    );
    // The partial survived the failure.
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("kept partial");
    let partial_len = std::fs::read(&vf).unwrap().len() as u64;
    assert!(partial_len > 0);
    // Turn the source back on and retry.
    h.set_mode(Mode::Proper);
    assert!(h.manager.retry(id));
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "retried download should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    // The retry continued from the kept partial.
    assert!(
        h.server.requests().iter().any(|r| {
            r.path.ends_with("/media/video")
                && r.range_start == Some(partial_len)
                && r.range_end.is_some()
        }),
        "retry should issue a Range at the kept partial"
    );
    h.teardown();
}

#[test]
fn restart_recovery_auto_resumes_from_partial() {
    // Session one: start a slow download, "shut down" mid-flight.
    let h = Harness::new("restart", Mode::Slow);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(wait_until(Duration::from_secs(20), || {
        view_of(&h.manager, id)
            .map(|v| v.downloaded_bytes > 128 * 1024)
            .unwrap_or(false)
    }));
    // Simulate application shutdown: flush records, stop the runtime and
    // the worker.
    h.manager.flush_for_shutdown();
    assert!(wait_until(Duration::from_secs(10), || {
        query_records(&h.worker, PROFILE)
            .iter()
            .find(|r| r.download_id == id)
            .map(|r| r.status == "running")
            .unwrap_or(false)
    }));
    let partial_len = std::fs::read(managed_file(&h.root, PROFILE, ".video.").expect("partial"))
        .expect("read")
        .len();
    let Hibernated {
        root,
        server_base,
        requests,
        paths,
    } = h.hibernate();
    // Session two: fresh runtime + manager adopt the records; the
    // interrupted item auto-resumes.
    let rt2 = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let mut worker2 = StorageWorker::spawn(paths.clone(), PROFILE, None).unwrap();
    let api2 = InnerTubeSession::with_base_url(format!("http://{server_base}"), None);
    let manager2 = DownloadManager::new(DownloadDeps {
        rt: rt2.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api2),
        ui_ctx: None,
    });
    manager2.set_storage(Some(worker2.cmd_tx()), &paths);
    manager2.load_records(PROFILE, query_records(&worker2, PROFILE));
    assert!(
        wait_until(Duration::from_secs(60), || {
            manager2
                .items(PROFILE)
                .iter()
                .find(|v| v.id == id)
                .map(|v| matches!(v.status, DownloadStatus::Completed))
                .unwrap_or(false)
        }),
        "interrupted download should auto-resume after restart, status: {:?}",
        manager2
            .items(PROFILE)
            .iter()
            .find(|v| v.id == id)
            .map(|v| v.status.clone())
    );
    assert!(
        requests.lock().unwrap().iter().any(|r| {
            r.path.ends_with("/media/video") && r.range_start == Some(partial_len as u64)
        }),
        "restart recovery should issue a Range at the persisted partial"
    );
    let vf = managed_file(&root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *video_bytes());
    rt2.shutdown_timeout(Duration::from_secs(5));
    worker2.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root);
}

fn video_bytes() -> Vec<u8> {
    // Deterministic — identical to MediaBytes::of(VIDEO_LEN).
    let mut data = Vec::with_capacity(VIDEO_LEN);
    let mut x: u32 = 0x1234_5678;
    for _ in 0..VIDEO_LEN {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        data.push((x >> 24) as u8);
    }
    data
}

#[test]
fn profile_isolation_keeps_records_and_files_apart() {
    let h = Harness::new("profiles", Mode::Proper);
    h.worker.send(StorageCmd::CreateProfile {
        name: "Second".to_owned(),
    });
    let second_profile = loop {
        let mut found = None;
        while let Some(ev) = h.worker.try_recv() {
            if let StorageEvent::ProfilesListed(profiles) = ev
                && let Some(p) = profiles.iter().find(|p| p.name == "Second")
            {
                found = Some(p.id);
            }
        }
        if let Some(id) = found {
            break id;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let id1 = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Video One", quality()))
        .unwrap();
    let id2 = h
        .manager
        .enqueue(
            second_profile,
            request("FIXTUREVID2", "Video Two", quality()),
        )
        .unwrap();
    assert!(wait_until(Duration::from_secs(30), || {
        matches!(status_of(&h.manager, id1), Some(DownloadStatus::Completed))
            && h.manager
                .items(second_profile)
                .iter()
                .find(|v| v.id == id2)
                .map(|v| matches!(v.status, DownloadStatus::Completed))
                .unwrap_or(false)
    }));
    let p1 = h.manager.items(PROFILE);
    assert!(p1.iter().all(|v| v.profile_id == PROFILE));
    assert!(p1.iter().any(|v| v.id == id1));
    assert!(!p1.iter().any(|v| v.id == id2));
    let p2 = h.manager.items(second_profile);
    assert!(p2.iter().any(|v| v.id == id2));
    assert!(!p2.iter().any(|v| v.id == id1));
    assert!(managed_file(&h.root, PROFILE, "Video One").is_some());
    assert!(managed_file(&h.root, second_profile, "Video Two").is_some());
    // Records are profile-scoped in the database as well.
    let rec1 = query_records(&h.worker, PROFILE);
    assert!(rec1.iter().any(|r| r.download_id == id1));
    assert!(!rec1.iter().any(|r| r.download_id == id2));
    let rec2 = query_records(&h.worker, second_profile);
    assert!(rec2.iter().any(|r| r.download_id == id2));
    assert!(!rec2.iter().any(|r| r.download_id == id1));
    h.teardown();
}

#[test]
fn private_session_rejects_new_downloads() {
    let h = Harness::new("private", Mode::Proper);
    h.manager.set_private_session(true);
    let err = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap_err();
    assert!(err.contains("private session"), "got: {err}");
    h.manager.set_private_session(false);
    assert!(
        h.manager
            .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
            .is_ok()
    );
    h.teardown();
}

#[test]
fn duplicates_and_invalid_input_are_rejected() {
    let h = Harness::new("dupes", Mode::Slow);
    let req = request("FIXTUREVID1", "Fixture Video", quality());
    let _id = h.manager.enqueue(PROFILE, req.clone()).unwrap();
    let err = h.manager.enqueue(PROFILE, req.clone()).unwrap_err();
    assert!(err.contains("already"), "got: {err}");
    let other = DownloadRequest {
        quality: DownloadQualityChoice::AudioOnly { lang: None },
        ..req.clone()
    };
    assert!(h.manager.enqueue(PROFILE, other).is_ok());
    let bad = DownloadRequest {
        video_id: "has space".to_owned(),
        ..req.clone()
    };
    assert!(h.manager.enqueue(PROFILE, bad).is_err());
    let ext = DownloadRequest {
        destination: DownloadDestination::External {
            directory: PathBuf::from("relative/dir"),
            file_name: "x".to_owned(),
        },
        ..req.clone()
    };
    assert!(h.manager.enqueue(PROFILE, ext).is_err());
    let missing = DownloadRequest {
        destination: DownloadDestination::External {
            directory: h.root.join("does-not-exist"),
            file_name: "x".to_owned(),
        },
        ..req
    };
    assert!(h.manager.enqueue(PROFILE, missing).is_err());
    h.teardown();
}

#[test]
fn unavailable_quality_fails_honestly() {
    let h = Harness::new("quality", Mode::Proper);
    let id = h
        .manager
        .enqueue(
            PROFILE,
            request(
                "FIXTUREVID1",
                "Fixture Video",
                DownloadQualityChoice::Video {
                    tier: 2160,
                    fps: None,
                },
            ),
        )
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(
                status_of(&h.manager, id),
                Some(DownloadStatus::Failed { kind, .. })
                    if kind == super::model::DownloadFailureKind::QualityUnavailable
            )
        }),
        "missing quality should fail honestly, status: {:?}",
        status_of(&h.manager, id)
    );
    h.teardown();
}

#[test]
fn external_destination_export_and_ffmpeg_behaviour() {
    let h = Harness::new("external", Mode::Proper);
    let out_dir = h.root.join("export");
    std::fs::create_dir_all(&out_dir).unwrap();
    let id = h
        .manager
        .enqueue(
            PROFILE,
            DownloadRequest {
                video_id: "FIXTUREVID1".to_owned(),
                title: "Fixture Video".to_owned(),
                channel_name: "Fixture Channel".to_owned(),
                thumb_url: String::new(),
                quality: quality(),
                destination: DownloadDestination::External {
                    directory: out_dir.clone(),
                    file_name: "My Export!".to_owned(),
                },
            },
        )
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "external export should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let names: Vec<String> = std::fs::read_dir(&out_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    let view = view_of(&h.manager, id).unwrap();
    if names.len() == 1 {
        // FFmpeg merged the two tracks into a single export.
        assert!(names[0].starts_with("My Export"), "{names:?}");
        let merged = out_dir.join(&names[0]);
        assert!(merged.metadata().unwrap().len() > VIDEO_LEN as u64);
        assert!(view.merge_note.is_none(), "no note expected after a merge");
    } else {
        // Honest fallback: two visible separate tracks with sanitized
        // names, plus a recorded reason. Synthetic media bytes are not
        // real streams, so an available FFmpeg may legitimately fail to
        // stream-copy them — both outcomes keep separate tracks.
        assert!(
            names
                .iter()
                .any(|n| n.contains("My Export") && n.contains("video")),
            "visible video track missing: {names:?}"
        );
        assert!(
            names
                .iter()
                .any(|n| n.contains("My Export") && n.contains("audio")),
            "visible audio track missing: {names:?}"
        );
        assert!(
            view.merge_note.as_deref().unwrap_or("").contains("FFmpeg"),
            "merge note should mention FFmpeg: {:?}",
            view.merge_note
        );
    }
    h.teardown();
}

#[test]
fn unwritable_destination_fails_with_clear_kind() {
    let h = Harness::new("readonly", Mode::Proper);
    let out_dir = h.root.join("readonly-export");
    std::fs::create_dir_all(&out_dir).unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(
        &out_dir,
        std::os::unix::fs::PermissionsExt::from_mode(0o555),
    )
    .unwrap();
    #[cfg(windows)]
    {
        // `set_readonly` on a directory does not block creating files on Windows;
        // placing a directory at the first item's `.part` path triggers Access Denied.
        std::fs::create_dir_all(out_dir.join(".x.1.video.part")).unwrap();
    }
    let id = h
        .manager
        .enqueue(
            PROFILE,
            DownloadRequest {
                video_id: "FIXTUREVID1".to_owned(),
                title: "Fixture Video".to_owned(),
                channel_name: "Fixture Channel".to_owned(),
                thumb_url: String::new(),
                quality: quality(),
                destination: DownloadDestination::External {
                    directory: out_dir,
                    file_name: "x".to_owned(),
                },
            },
        )
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(
                status_of(&h.manager, id),
                Some(DownloadStatus::Failed { kind, retryable, .. })
                    if kind == super::model::DownloadFailureKind::DestinationIo && retryable
            )
        }),
        "read-only destination should fail honestly, status: {:?}",
        status_of(&h.manager, id)
    );
    h.teardown();
}

#[test]
fn delete_removes_record_and_files() {
    let h = Harness::new("delete", Mode::Proper);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(wait_until(Duration::from_secs(30), || {
        matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
    }));
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert!(h.manager.delete(id, true));
    assert!(wait_until(Duration::from_secs(10), || !vf.exists()));
    assert!(!h.manager.items(PROFILE).iter().any(|v| v.id == id));
    assert!(wait_until(Duration::from_secs(10), || {
        !query_records(&h.worker, PROFILE)
            .iter()
            .any(|r| r.download_id == id)
    }));
    h.teardown();
}

// ---------------------------------------------------------------------------
// D3: deletion, file-removal failure, cross-profile id allocation
// ---------------------------------------------------------------------------

/// Ask the storage worker for the global id floor (the app wiring used at
/// startup / `attach_storage`).
fn query_id_floor(worker: &StorageWorker) -> u64 {
    worker.send(StorageCmd::QueryDownloadsIdFloor);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        while let Some(ev) = worker.try_recv() {
            if let StorageEvent::DownloadsIdFloor { floor: Ok(floor) } = ev {
                return floor;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("storage worker did not answer QueryDownloadsIdFloor in time");
}

#[test]
fn delete_during_active_transfer_waits_for_cleanup_and_removes_everything() {
    // A live item is deleted mid-transfer: the engine task must be
    // cancelled and wind down (handles closed) before the partial and the
    // record are removed — nothing is left on disk and nothing silently
    // swallowed.
    let h = Harness::new("deletelive", Mode::Slow);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(wait_until(Duration::from_secs(20), || {
        view_of(&h.manager, id)
            .map(|v| v.downloaded_bytes > 64 * 1024)
            .unwrap_or(false)
    }));
    assert!(h.manager.delete(id, true));
    // The row leaves the page immediately.
    assert!(!h.manager.items(PROFILE).iter().any(|v| v.id == id));
    // ... and the cleanup completes: partial gone, record gone.
    assert!(wait_until(Duration::from_secs(20), || {
        managed_file(&h.root, PROFILE, ".video.").is_none()
            && managed_file(&h.root, PROFILE, ".audio.").is_none()
    }));
    assert!(wait_until(Duration::from_secs(10), || {
        !query_records(&h.worker, PROFILE)
            .iter()
            .any(|r| r.download_id == id)
    }));
    // No silent failure surfaced as a notice either.
    assert!(
        !h.manager
            .take_events()
            .iter()
            .any(|ev| matches!(ev, DownloadEvent::DeleteFailed { .. }))
    );
    h.teardown();
}

#[test]
fn delete_file_failure_keeps_record_reports_and_recovers() {
    // A permission failure during file removal must NOT silently discard
    // the record: the row stays, the failure is reported, and a retry
    // after the cause is fixed completes the delete.
    let h = Harness::new("deletefail", Mode::Proper);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(wait_until(Duration::from_secs(30), || {
        matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
    }));
    assert!(
        managed_file(&h.root, PROFILE, ".video.").is_some(),
        "completed video file expected"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = h
            .root
            .join("data")
            .join("downloads")
            .join(PROFILE.to_string());
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        assert!(h.manager.delete(id, true));
        // The row is back (kept, retryable) and the failure is reported.
        assert!(wait_until(Duration::from_secs(10), || h
            .manager
            .items(PROFILE)
            .iter()
            .any(|v| v.id == id)));
        assert!(
            h.manager
                .take_events()
                .iter()
                .any(|ev| matches!(ev, DownloadEvent::DeleteFailed { .. }))
        );
        // The record was NOT discarded.
        assert!(
            query_records(&h.worker, PROFILE)
                .iter()
                .any(|r| r.download_id == id)
        );
        // Fixing the cause and deleting again succeeds (recovery/retry).
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(h.manager.delete(id, true));
        assert!(wait_until(Duration::from_secs(10), || {
            managed_file(&h.root, PROFILE, ".video.").is_none()
        }));
        assert!(wait_until(Duration::from_secs(10), || {
            !query_records(&h.worker, PROFILE)
                .iter()
                .any(|r| r.download_id == id)
        }));
    }
    h.teardown();
}

#[test]
fn external_delete_record_only_keeps_files() {
    // Unchecking "Also delete saved files" (the external default) removes
    // only the record; the exported files stay.
    let h = Harness::new("extkeep", Mode::Proper);
    let out_dir = h.root.join("export");
    std::fs::create_dir_all(&out_dir).unwrap();
    let id = h
        .manager
        .enqueue(
            PROFILE,
            DownloadRequest {
                video_id: "FIXTUREVID1".to_owned(),
                title: "Fixture Video".to_owned(),
                channel_name: "Fixture Channel".to_owned(),
                thumb_url: String::new(),
                quality: quality(),
                destination: DownloadDestination::External {
                    directory: out_dir.clone(),
                    file_name: "Keep Me".to_owned(),
                },
            },
        )
        .unwrap();
    assert!(wait_until(Duration::from_secs(60), || {
        matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
    }));
    let names: Vec<String> = std::fs::read_dir(&out_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(!names.is_empty(), "exported files expected: {names:?}");
    assert!(h.manager.delete(id, false));
    assert!(!h.manager.items(PROFILE).iter().any(|v| v.id == id));
    assert!(wait_until(Duration::from_secs(10), || {
        !query_records(&h.worker, PROFILE)
            .iter()
            .any(|r| r.download_id == id)
    }));
    // The files survive a record-only removal.
    let names_after: Vec<String> = std::fs::read_dir(&out_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(names_after, names, "files must be untouched");
    h.teardown();
}

#[test]
fn external_delete_with_files_removes_export_and_stale_partials() {
    // Explicitly checking "Also delete saved files" removes the finalized
    // export, a leftover `.part` and even a stale FFmpeg merge temp —
    // only this download's exact files, nothing else in the folder.
    let h = Harness::new("extrm", Mode::Proper);
    let out_dir = h.root.join("export");
    std::fs::create_dir_all(&out_dir).unwrap();
    let id = h
        .manager
        .enqueue(
            PROFILE,
            DownloadRequest {
                video_id: "FIXTUREVID1".to_owned(),
                title: "Fixture Video".to_owned(),
                channel_name: "Fixture Channel".to_owned(),
                thumb_url: String::new(),
                quality: quality(),
                destination: DownloadDestination::External {
                    directory: out_dir.clone(),
                    file_name: "Remove Me".to_owned(),
                },
            },
        )
        .unwrap();
    assert!(wait_until(Duration::from_secs(60), || {
        matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
    }));
    // A foreign file in the same folder must survive the delete.
    let foreign = out_dir.join("unrelated-notes.txt");
    std::fs::write(&foreign, b"user data").unwrap();
    // A stale merge temp of the merged output stem (crash leftover shape).
    let view = view_of(&h.manager, id).unwrap();
    let merged_stem = view
        .local_paths
        .iter()
        .find_map(|p| {
            let name = p.file_name()?.to_string_lossy().to_string();
            let stem = name
                .strip_suffix(".mp4")
                .or_else(|| name.strip_suffix(".mkv"))?;
            Some(stem.to_owned())
        })
        .map(|stem| out_dir.join(format!(".{stem}.mp4.merge.part")));
    if let Some(temp) = merged_stem {
        std::fs::write(&temp, b"stale").unwrap();
    }
    assert!(h.manager.delete(id, true));
    assert!(wait_until(Duration::from_secs(15), || {
        view_of(&h.manager, id).is_none() && h.manager.items(PROFILE).iter().all(|v| v.id != id)
    }));
    // The exported files and the stale temp are gone; the foreign file and
    // the folder itself survive.
    assert!(wait_until(Duration::from_secs(10), || {
        std::fs::read_dir(&out_dir)
            .map(|rd| {
                rd.flatten()
                    .all(|e| e.file_name().to_string_lossy() == "unrelated-notes.txt")
            })
            .unwrap_or(false)
    }));
    assert!(foreign.exists(), "unrelated files must never be deleted");
    assert!(wait_until(Duration::from_secs(10), || {
        !query_records(&h.worker, PROFILE)
            .iter()
            .any(|r| r.download_id == id)
    }));
    h.teardown();
}

#[test]
fn id_floor_prevents_cross_profile_id_reuse_after_restart() {
    // The reported collision: a restart on an empty second profile used to
    // re-allocate id 1 (already owned by profile 1) and silently overwrite
    // its row. The storage-reported global id floor must lift the
    // allocator above every persisted id.
    let h = Harness::new("idfloor", Mode::Proper);
    h.worker.send(StorageCmd::CreateProfile {
        name: "Second".to_owned(),
    });
    let second_profile = loop {
        let mut found = None;
        while let Some(ev) = h.worker.try_recv() {
            if let StorageEvent::ProfilesListed(profiles) = ev
                && let Some(p) = profiles.iter().find(|p| p.name == "Second")
            {
                found = Some(p.id);
            }
        }
        if let Some(id) = found {
            break id;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let id1 = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Video One", quality()))
        .unwrap();
    assert!(wait_until(Duration::from_secs(30), || {
        matches!(status_of(&h.manager, id1), Some(DownloadStatus::Completed))
    }));
    let Hibernated {
        root,
        server_base,
        paths,
        ..
    } = h.hibernate();

    // Session two starts on the empty second profile — its records are
    // empty, exactly the collision scenario.
    let rt2 = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let mut worker2 = StorageWorker::spawn(paths.clone(), second_profile, None).unwrap();
    let api2 = InnerTubeSession::with_base_url(format!("http://{server_base}"), None);
    let manager2 = DownloadManager::new(DownloadDeps {
        rt: rt2.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api2),
        ui_ctx: None,
    });
    manager2.set_storage(Some(worker2.cmd_tx()), &paths);
    manager2.load_records(second_profile, Vec::new());
    // The app wiring (connect_storage): the storage worker answers the
    // global id floor and the manager adopts it.
    let floor = query_id_floor(&worker2);
    assert!(floor >= id1, "floor must cover profile 1's id, got {floor}");
    manager2.note_id_floor(floor);
    let id2 = manager2
        .enqueue(
            second_profile,
            request("FIXTUREVID2", "Video Two", quality()),
        )
        .expect("enqueue on the empty profile");
    assert_ne!(id2, id1, "must not re-allocate another profile's id");
    assert!(id2 > floor);
    // Profile 1's row is intact (not overwritten by the new record).
    assert!(wait_until(Duration::from_secs(30), || {
        query_records(&worker2, PROFILE)
            .iter()
            .any(|r| r.download_id == id1 && r.video_id == "FIXTUREVID1")
    }));
    rt2.shutdown_timeout(Duration::from_secs(5));
    worker2.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn concurrency_limit_bounds_active_transfers() {
    let h = Harness::new("limit", Mode::Slow);
    for n in 0..4u32 {
        h.manager
            .enqueue(
                PROFILE,
                request(&format!("FIXVID{n:05}"), "Fixture Video", quality()),
            )
            .unwrap();
    }
    // Only MAX_ACTIVE_TRANSFERS items are Running simultaneously.
    assert!(
        wait_until(Duration::from_secs(30), || {
            h.manager
                .items(PROFILE)
                .iter()
                .filter(|v| matches!(v.status, DownloadStatus::Running))
                .count()
                == 2
        }),
        "expected exactly two running downloads"
    );
    h.teardown();
}

#[test]
fn local_playback_plan_requires_completion() {
    let h = Harness::new("plan", Mode::Proper);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(wait_until(Duration::from_secs(30), || {
        matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
    }));
    let plan = h.manager.local_playback_plan(id).expect("playback plan");
    assert_eq!(plan.video_id, "FIXTUREVID1");
    let video = plan.video_path.expect("video track");
    let audio = plan.audio_path.expect("audio track");
    assert!(video.is_file());
    assert!(audio.is_file());
    assert!(video.to_string_lossy().contains(".video."));
    assert!(audio.to_string_lossy().contains(".audio."));
    // An incomplete item never produces a plan.
    let other = h
        .manager
        .enqueue(
            PROFILE,
            request(
                "FIXTUREVID9",
                "Another Video",
                DownloadQualityChoice::Video {
                    tier: 2160,
                    fps: None,
                },
            ),
        )
        .unwrap();
    assert!(wait_until(Duration::from_secs(30), || {
        !matches!(status_of(&h.manager, other), Some(DownloadStatus::Queued))
    }));
    assert!(h.manager.local_playback_plan(other).is_none());
    h.teardown();
}

#[test]
fn events_report_completion() {
    let h = Harness::new("events", Mode::Proper);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(wait_until(Duration::from_secs(30), || {
        h.manager
            .take_events()
            .iter()
            .any(|ev| matches!(ev, DownloadEvent::Completed { id: seen, .. } if *seen == id))
    }));
    h.teardown();
}

#[test]
fn live_stream_source_is_refused() {
    // The fixture player body must report isLive — a dedicated fixture
    // server injects the flag at the JSON layer.
    let root2 = temp_root("live2");
    let paths2 = StoragePaths::for_root(&root2);
    paths2.ensure_dirs().unwrap();
    let mut worker = StorageWorker::spawn(paths2.clone(), PROFILE, None).unwrap();
    let server = fixtures::spawn(|req: &FixtureRequest, base: &str| -> FixtureResponse {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            let body = fixtures::player_body(base, VIDEO_LEN, AUDIO_LEN)
                .replace("\"isLive\":false", "\"isLive\":true");
            return FixtureResponse::Json(body);
        }
        FixtureResponse::Status(404)
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
    let manager = DownloadManager::new(DownloadDeps {
        rt: rt.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api),
        ui_ctx: None,
    });
    manager.set_storage(Some(worker.cmd_tx()), &paths2);
    let id = manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(
                status_of(&manager, id),
                Some(DownloadStatus::Failed { kind, .. })
                    if kind == super::model::DownloadFailureKind::LiveStream
            )
        }),
        "live sources must be refused, status: {:?}",
        status_of(&manager, id)
    );
    rt.shutdown_timeout(Duration::from_secs(5));
    worker.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root2);
}

#[test]
fn d4b1_archived_live_broadcast_downloads_like_finite_media() {
    // D4B.1 (A2/A6/A10, engine level): the archive VOD of a finished broadcast
    // resolves with historical livestream metadata (`isLiveContent=true`,
    // `isLive=false` — the reported M7lc1UVf-VE shape). The eligibility gate must
    // treat it as finite media and the transfer must complete byte-exact through
    // the real engine, exactly like an ordinary finite video.
    let root2 = temp_root("d4b1arch");
    let paths2 = StoragePaths::for_root(&root2);
    paths2.ensure_dirs().unwrap();
    let mut worker = StorageWorker::spawn(paths2.clone(), PROFILE, None).unwrap();
    let video = MediaBytes::of(VIDEO_LEN);
    let audio = MediaBytes::of(AUDIO_LEN);
    let video_data = Arc::clone(&video.data);
    let audio_data = Arc::clone(&audio.data);
    let server = fixtures::spawn(move |req: &FixtureRequest, base: &str| -> FixtureResponse {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            // Finished broadcast: historical livestream metadata only.
            let body = fixtures::player_body(base, VIDEO_LEN, AUDIO_LEN).replace(
                "\"isLive\":false",
                "\"isLive\":false,\"isLiveContent\":true",
            );
            return FixtureResponse::Json(body);
        }
        let media = MediaBytes {
            data: if req.path.ends_with("/media/video") {
                Arc::clone(&video_data)
            } else {
                Arc::clone(&audio_data)
            },
        };
        media.ranged(req)
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
    let manager = DownloadManager::new(DownloadDeps {
        rt: rt.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api),
        ui_ctx: None,
    });
    manager.set_storage(Some(worker.cmd_tx()), &paths2);
    let id = manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(status_of(&manager, id), Some(DownloadStatus::Completed))
        }),
        "an archived broadcast must download like finite media, status: {:?}",
        status_of(&manager, id)
    );
    // Byte-exact files, nothing invented.
    let vf = managed_file(&root2, PROFILE, ".video.").expect("video file");
    let af = managed_file(&root2, PROFILE, ".audio.").expect("audio file");
    assert_eq!(std::fs::read(&vf).unwrap(), *video.data);
    assert_eq!(std::fs::read(&af).unwrap(), *audio.data);
    assert!(
        managed_file(&root2, PROFILE, ".part").is_none(),
        "no partials left"
    );
    rt.shutdown_timeout(Duration::from_secs(5));
    worker.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root2);
}

#[test]
fn d4b1_upcoming_live_source_is_refused() {
    // D4B.1 (A4, engine level): an upcoming/scheduled broadcast (isUpcoming,
    // isLiveContent already true) is refused conservatively and never treated as
    // completed downloadable media.
    let root2 = temp_root("d4b1up");
    let paths2 = StoragePaths::for_root(&root2);
    paths2.ensure_dirs().unwrap();
    let mut worker = StorageWorker::spawn(paths2.clone(), PROFILE, None).unwrap();
    let server = fixtures::spawn(|req: &FixtureRequest, base: &str| -> FixtureResponse {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            let body = fixtures::player_body(base, VIDEO_LEN, AUDIO_LEN).replace(
                "\"isLive\":false",
                "\"isLive\":false,\"isLiveContent\":true,\"isUpcoming\":true",
            );
            return FixtureResponse::Json(body);
        }
        FixtureResponse::Status(404)
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
    let manager = DownloadManager::new(DownloadDeps {
        rt: rt.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api),
        ui_ctx: None,
    });
    manager.set_storage(Some(worker.cmd_tx()), &paths2);
    let id = manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(
                status_of(&manager, id),
                Some(DownloadStatus::Failed { kind, .. })
                    if kind == super::model::DownloadFailureKind::LiveStream
            )
        }),
        "an upcoming broadcast must be refused, status: {:?}",
        status_of(&manager, id)
    );
    rt.shutdown_timeout(Duration::from_secs(5));
    worker.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root2);
}

#[test]
fn query_options_lists_qualities_async() {
    let h = Harness::new("qopts", Mode::Proper);
    h.manager.query_options(7, "FIXTUREVID1".to_owned());
    assert!(wait_until(Duration::from_secs(30), || {
        h.manager.take_events().iter().any(|ev| {
            matches!(ev, DownloadEvent::OptionsReady { tag, result: Ok(opts), .. }
                if *tag == 7 && !opts.is_empty())
        })
    }));
    h.teardown();
}

#[test]
fn records_survive_worker_restart_and_id_allocator_advances() {
    let h = Harness::new("ids", Mode::Proper);
    let first = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(wait_until(Duration::from_secs(30), || {
        matches!(
            status_of(&h.manager, first),
            Some(DownloadStatus::Completed)
        )
    }));
    // A second manager on the same storage allocates ids past the max
    // persisted one.
    let rt2 = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api2 = InnerTubeSession::with_base_url(format!("http://{}", h.server.base), None);
    let manager2 = DownloadManager::new(DownloadDeps {
        rt: rt2.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api2),
        ui_ctx: None,
    });
    manager2.set_storage(Some(h.worker.cmd_tx()), &h.paths);
    manager2.load_records(PROFILE, query_records(&h.worker, PROFILE));
    let second = manager2
        .enqueue(PROFILE, request("FIXTUREVID2", "Another Video", quality()))
        .unwrap();
    assert!(
        second > first,
        "id allocator should advance past persisted ids"
    );
    rt2.shutdown_timeout(Duration::from_secs(5));
    h.teardown();
}

#[test]
fn slow_drip_rotates_with_connection_close_and_completes() {
    let root = temp_root("slowdrip");
    let paths = StoragePaths::for_root(&root);
    paths.ensure_dirs().unwrap();
    let mut worker = StorageWorker::spawn(paths.clone(), PROFILE, None).unwrap();
    let video = MediaBytes::of(VIDEO_LEN);
    let audio = MediaBytes::of(AUDIO_LEN);
    let video_data = Arc::clone(&video.data);
    let audio_data = Arc::clone(&audio.data);
    let server = fixtures::spawn(move |req: &FixtureRequest, base: &str| -> FixtureResponse {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            return FixtureResponse::Json(fixtures::player_body(base, VIDEO_LEN, AUDIO_LEN));
        }
        if req.path.ends_with("/media/audio") {
            return MediaBytes {
                data: Arc::clone(&audio_data),
            }
            .ranged(req);
        }
        if req.path.ends_with("/media/video") {
            let media = MediaBytes {
                data: Arc::clone(&video_data),
            };
            // First request without Connection: close drip-feeds ~13 KiB/s
            // (< 64 KiB in 2 s); retry with Connection: close runs full speed.
            if req.range_start == Some(0) && !req.connection_close {
                return media.slow(req, 8 * 1024, Duration::from_millis(600));
            }
            return media.ranged(req);
        }
        FixtureResponse::Status(404)
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
    let manager = DownloadManager::new(DownloadDeps {
        rt: rt.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api),
        ui_ctx: None,
    });
    manager.set_storage(Some(worker.cmd_tx()), &paths);
    let started = Instant::now();
    let id = manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(20), || {
            matches!(status_of(&manager, id), Some(DownloadStatus::Completed))
        }),
        "slow-drip download should rotate and complete, status: {:?}",
        status_of(&manager, id)
    );
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "slow-drip rotation should recover fast, took {:?}",
        started.elapsed()
    );
    let vf = managed_file(&root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *video.data);
    assert!(
        server
            .requests()
            .iter()
            .any(|r| r.path.ends_with("/media/video") && r.connection_close),
        "expected a retry with Connection: close after slow-drip stall"
    );
    rt.shutdown_timeout(Duration::from_secs(5));
    worker.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn large_track_uses_parallel_2mib_chunks_and_exact_bytes() {
    const LARGE_VIDEO_LEN: usize = 10 * 1024 * 1024;
    let root = temp_root("parallel");
    let paths = StoragePaths::for_root(&root);
    paths.ensure_dirs().unwrap();
    let mut worker = StorageWorker::spawn(paths.clone(), PROFILE, None).unwrap();
    let video = MediaBytes::of(LARGE_VIDEO_LEN);
    let audio = MediaBytes::of(AUDIO_LEN);
    let video_data = Arc::clone(&video.data);
    let audio_data = Arc::clone(&audio.data);
    let in_flight = Arc::new(AtomicUsize::new(0));
    let max_in_flight = Arc::new(AtomicUsize::new(0));
    let in_flight2 = Arc::clone(&in_flight);
    let max_in_flight2 = Arc::clone(&max_in_flight);
    let server = fixtures::spawn(move |req: &FixtureRequest, base: &str| -> FixtureResponse {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            return FixtureResponse::Json(fixtures::player_body(base, LARGE_VIDEO_LEN, AUDIO_LEN));
        }
        if req.path.ends_with("/media/audio") {
            return MediaBytes {
                data: Arc::clone(&audio_data),
            }
            .ranged(req);
        }
        if req.path.ends_with("/media/video") {
            let cur = in_flight2.fetch_add(1, Ordering::SeqCst) + 1;
            max_in_flight2.fetch_max(cur, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(80));
            let resp = MediaBytes {
                data: Arc::clone(&video_data),
            }
            .ranged(req);
            in_flight2.fetch_sub(1, Ordering::SeqCst);
            return resp;
        }
        FixtureResponse::Status(404)
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
    let manager = DownloadManager::new(DownloadDeps {
        rt: rt.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api),
        ui_ctx: None,
    });
    manager.set_storage(Some(worker.cmd_tx()), &paths);
    let id = manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(status_of(&manager, id), Some(DownloadStatus::Completed))
        }),
        "parallel large download should complete, status: {:?}",
        status_of(&manager, id)
    );
    let vf = managed_file(&root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *video.data);
    let video_reqs: Vec<FixtureRequest> = server
        .requests()
        .into_iter()
        .filter(|r| r.path.ends_with("/media/video"))
        .collect();
    assert_eq!(video_reqs[0].range_start, Some(0));
    assert_eq!(
        video_reqs[0].range_end,
        Some(super::engine::CHUNK_BYTES - 1),
        "initial probe should stay 1 MiB"
    );
    assert!(
        video_reqs.iter().skip(1).any(|r| {
            matches!(
                (r.range_start, r.range_end),
                (Some(s), Some(e)) if e - s + 1 == super::engine::PARALLEL_CHUNK_BYTES
            )
        }),
        "expected 2 MiB parallel Range requests after probe, got: {video_reqs:?}"
    );
    assert!(
        max_in_flight.load(Ordering::SeqCst) >= 2,
        "expected overlapping parallel video Range requests, max_in_flight={}",
        max_in_flight.load(Ordering::SeqCst)
    );
    rt.shutdown_timeout(Duration::from_secs(5));
    worker.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn local_playback_plan_carries_ownership_and_media_shape() {
    // Managed video download: ownership fields + separate track pair.
    let h = Harness::new("planmeta", Mode::Proper);
    let id = h
        .manager
        .enqueue(
            PROFILE,
            DownloadRequest {
                video_id: "FIXTUREVID1".to_owned(),
                title: "Fixture Video".to_owned(),
                channel_name: "Fixture Channel".to_owned(),
                thumb_url: "https://example.invalid/thumb.jpg".to_owned(),
                quality: quality(),
                destination: DownloadDestination::Managed,
            },
        )
        .unwrap();
    assert!(wait_until(Duration::from_secs(30), || {
        matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
    }));
    let plan = h.manager.local_playback_plan(id).expect("plan");
    assert_eq!(plan.profile_id, PROFILE);
    assert_eq!(plan.download_id, id);
    assert_eq!(plan.video_id, "FIXTUREVID1");
    assert_eq!(plan.title, "Fixture Video");
    assert_eq!(plan.channel_name, "Fixture Channel");
    assert_eq!(plan.thumb_url, "https://example.invalid/thumb.jpg");
    assert!(!plan.audio_only);
    assert!(plan.video_path.as_ref().unwrap().is_file());
    assert!(plan.audio_path.as_ref().unwrap().is_file());
    assert!(
        plan.video_path
            .unwrap()
            .to_string_lossy()
            .contains(".video.")
    );
    assert!(
        plan.audio_path
            .unwrap()
            .to_string_lossy()
            .contains(".audio.")
    );
    h.teardown();

    // Audio-only download: a single playable file flagged audio-only.
    let h = Harness::new("planaudio", Mode::Proper);
    let id = h
        .manager
        .enqueue(
            PROFILE,
            request(
                "FIXTUREVID2",
                "Audio Fixture",
                DownloadQualityChoice::AudioOnly { lang: None },
            ),
        )
        .unwrap();
    assert!(wait_until(Duration::from_secs(30), || {
        matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
    }));
    let plan = h.manager.local_playback_plan(id).expect("audio plan");
    assert!(plan.audio_only);
    let single = plan
        .audio_path
        .as_ref()
        .or(plan.video_path.as_ref())
        .expect("single audio file");
    assert!(single.is_file());
    assert!(
        plan.video_path.is_none() || plan.video_path == plan.audio_path,
        "audio-only plans expose exactly one distinct playable file"
    );
    h.teardown();
}

// ---------------------------------------------------------------------------
// D2B: progress reporting regression tests (verified buffered bytes)
// ---------------------------------------------------------------------------

/// Track the video partial's on-disk length while the fixture stalls the
/// first parallel chunk, so later chunks can only be counted through the
/// verified buffered-byte accounting.
fn partial_len(root: &std::path::Path, profile: i64) -> u64 {
    managed_file(root, profile, ".part")
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .unwrap_or(0)
}

#[test]
fn parallel_progress_counts_buffered_out_of_order_chunks() {
    // A 10 MiB track fans out to parallel Range workers after the probe
    // chunk. The fixture delays the FIRST parallel chunk (offset 1 MiB), so
    // the workers for the following chunks finish while the contiguous
    // `.part` prefix cannot advance — exactly the situation that used to
    // freeze the progress bar and then jump.
    const LARGE_VIDEO_LEN: usize = 10 * 1024 * 1024;
    let root = temp_root("progress-stall");
    let paths = StoragePaths::for_root(&root);
    paths.ensure_dirs().unwrap();
    let mut worker = StorageWorker::spawn(paths.clone(), PROFILE, None).unwrap();
    let video = MediaBytes::of(LARGE_VIDEO_LEN);
    let audio = MediaBytes::of(AUDIO_LEN);
    let video_data = Arc::clone(&video.data);
    let audio_data = Arc::clone(&audio.data);
    let stall_until = Arc::new(Mutex::new(Instant::now() + Duration::from_millis(900)));
    let stall_until2 = Arc::clone(&stall_until);
    let server = fixtures::spawn(move |req: &FixtureRequest, base: &str| -> FixtureResponse {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            return FixtureResponse::Json(fixtures::player_body(base, LARGE_VIDEO_LEN, AUDIO_LEN));
        }
        if req.path.ends_with("/media/audio") {
            return MediaBytes {
                data: Arc::clone(&audio_data),
            }
            .ranged(req);
        }
        if req.path.ends_with("/media/video") {
            // The first parallel chunk (offset 1 MiB, right after the
            // 1 MiB probe) is held back until the stall window passes.
            if req.range_start == Some(super::engine::CHUNK_BYTES)
                && Instant::now() < *stall_until2.lock().unwrap()
            {
                std::thread::sleep(Duration::from_millis(250));
            }
            return MediaBytes {
                data: Arc::clone(&video_data),
            }
            .ranged(req);
        }
        FixtureResponse::Status(404)
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
    let manager = DownloadManager::new(DownloadDeps {
        rt: rt.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api),
        ui_ctx: None,
    });
    manager.set_storage(Some(worker.cmd_tx()), &paths);
    let id = manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();

    // While the first parallel chunk is stalled, verified later chunks
    // arrive out of order: the progress readout must already include them
    // (buffered bytes) and keep moving while the on-disk prefix is frozen.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut saw_buffered_ahead = false;
    let mut last_reported = 0u64;
    let mut progress_moved_while_stalled = false;
    while Instant::now() < deadline {
        let Some(view) = view_of(&manager, id) else {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        if matches!(view.status, DownloadStatus::Running) {
            let on_disk = partial_len(&root, PROFILE);
            if view.downloaded_bytes > on_disk {
                saw_buffered_ahead = true;
                if view.downloaded_bytes > last_reported {
                    progress_moved_while_stalled = true;
                }
                last_reported = last_reported.max(view.downloaded_bytes);
            }
            if matches!(status_of(&manager, id), Some(DownloadStatus::Completed)) {
                break;
            }
        }
        if matches!(status_of(&manager, id), Some(DownloadStatus::Completed)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(
        saw_buffered_ahead,
        "verified out-of-order chunks must be counted while the contiguous prefix stalls"
    );
    assert!(
        progress_moved_while_stalled,
        "progress must keep moving during an out-of-order stall"
    );

    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(status_of(&manager, id), Some(DownloadStatus::Completed))
        }),
        "stalled-first-chunk download should complete, status: {:?}",
        status_of(&manager, id)
    );
    let vf = managed_file(&root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *video.data);
    // Exact accounting: no double counting, nothing invented.
    let view = view_of(&manager, id).unwrap();
    assert_eq!(view.total_bytes, Some((LARGE_VIDEO_LEN + AUDIO_LEN) as u64));
    assert_eq!(view.downloaded_bytes, view.total_bytes.unwrap());
    assert_eq!(view.percent(), Some(100.0));
    rt.shutdown_timeout(Duration::from_secs(5));
    worker.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn parallel_progress_across_retries_does_not_double_count() {
    // The first parallel chunk (offset 1 MiB) is truncated mid-body on its
    // first delivery: the worker retries the same range internally. The
    // partially received bytes were never verified, so they must not be
    // counted, and the retried delivery must be counted exactly once —
    // the final readout equals the true total, never more.
    const LARGE_VIDEO_LEN: usize = 10 * 1024 * 1024;
    let root = temp_root("progress-retry");
    let paths = StoragePaths::for_root(&root);
    paths.ensure_dirs().unwrap();
    let mut worker = StorageWorker::spawn(paths.clone(), PROFILE, None).unwrap();
    let video = MediaBytes::of(LARGE_VIDEO_LEN);
    let audio = MediaBytes::of(AUDIO_LEN);
    let video_data = Arc::clone(&video.data);
    let audio_data = Arc::clone(&audio.data);
    let truncated_once = Arc::new(AtomicUsize::new(0));
    let truncated_once2 = Arc::clone(&truncated_once);
    let server = fixtures::spawn(move |req: &FixtureRequest, base: &str| -> FixtureResponse {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            return FixtureResponse::Json(fixtures::player_body(base, LARGE_VIDEO_LEN, AUDIO_LEN));
        }
        if req.path.ends_with("/media/audio") {
            return MediaBytes {
                data: Arc::clone(&audio_data),
            }
            .ranged(req);
        }
        if req.path.ends_with("/media/video") {
            if req.range_start == Some(super::engine::CHUNK_BYTES)
                && truncated_once2.fetch_add(1, Ordering::SeqCst) == 0
            {
                let media = MediaBytes {
                    data: Arc::clone(&video_data),
                };
                return media.truncated(req, 64 * 1024);
            }
            return MediaBytes {
                data: Arc::clone(&video_data),
            }
            .ranged(req);
        }
        FixtureResponse::Status(404)
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
    let manager = DownloadManager::new(DownloadDeps {
        rt: rt.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api),
        ui_ctx: None,
    });
    manager.set_storage(Some(worker.cmd_tx()), &paths);
    let id = manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(30), || {
            matches!(status_of(&manager, id), Some(DownloadStatus::Completed))
        }),
        "retried parallel chunk should complete, status: {:?}",
        status_of(&manager, id)
    );
    // Byte-exact file and honest totals: the truncated partial delivery
    // must not have been counted and the retry counted exactly once.
    let vf = managed_file(&root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *video.data);
    let view = view_of(&manager, id).unwrap();
    assert_eq!(view.downloaded_bytes, view.total_bytes.unwrap());
    assert_eq!(view.total_bytes, Some((LARGE_VIDEO_LEN + AUDIO_LEN) as u64));
    // The persisted record agrees (no inflated checkpoint values).
    let records = query_records(&worker, PROFILE);
    let rec = records.iter().find(|r| r.download_id == id).unwrap();
    assert_eq!(rec.status, "completed");
    assert_eq!(rec.downloaded_bytes, rec.total_bytes.unwrap_or(0));
    rt.shutdown_timeout(Duration::from_secs(5));
    worker.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn pause_drops_buffered_bytes_and_reported_progress_matches_disk() {
    // Pausing mid-parallel-transfer discards the reorder buffer: the
    // reported progress must fall back to the contiguous on-disk prefix
    // (the partial file a resume trusts), never keep buffered bytes.
    const LARGE_VIDEO_LEN: usize = 10 * 1024 * 1024;
    let root = temp_root("progress-pause");
    let paths = StoragePaths::for_root(&root);
    paths.ensure_dirs().unwrap();
    let mut worker = StorageWorker::spawn(paths.clone(), PROFILE, None).unwrap();
    let video = MediaBytes::of(LARGE_VIDEO_LEN);
    let audio = MediaBytes::of(AUDIO_LEN);
    let video_data = Arc::clone(&video.data);
    let audio_data = Arc::clone(&audio.data);
    let stall_forever = Arc::new(Mutex::new(true));
    let stall_forever2 = Arc::clone(&stall_forever);
    let server = fixtures::spawn(move |req: &FixtureRequest, base: &str| -> FixtureResponse {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            return FixtureResponse::Json(fixtures::player_body(base, LARGE_VIDEO_LEN, AUDIO_LEN));
        }
        if req.path.ends_with("/media/audio") {
            return MediaBytes {
                data: Arc::clone(&audio_data),
            }
            .ranged(req);
        }
        if req.path.ends_with("/media/video") {
            // Hold the first parallel chunk back indefinitely until the
            // test pauses the item.
            if req.range_start == Some(super::engine::CHUNK_BYTES)
                && *stall_forever2.lock().unwrap()
            {
                std::thread::sleep(Duration::from_millis(200));
            }
            return MediaBytes {
                data: Arc::clone(&video_data),
            }
            .ranged(req);
        }
        FixtureResponse::Status(404)
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
    let manager = DownloadManager::new(DownloadDeps {
        rt: rt.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api),
        ui_ctx: None,
    });
    manager.set_storage(Some(worker.cmd_tx()), &paths);
    let id = manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    // Wait until buffered bytes exist (progress ahead of the disk prefix).
    assert!(
        wait_until(Duration::from_secs(15), || {
            view_of(&manager, id)
                .map(|v| v.downloaded_bytes > partial_len(&root, PROFILE))
                .unwrap_or(false)
        }),
        "expected buffered progress before pausing"
    );
    assert!(manager.pause(id));
    assert!(wait_until(Duration::from_secs(15), || {
        matches!(status_of(&manager, id), Some(DownloadStatus::Paused))
    }));
    let view = view_of(&manager, id).unwrap();
    let on_disk = partial_len(&root, PROFILE);
    assert_eq!(
        view.downloaded_bytes, on_disk,
        "paused readout must equal the on-disk prefix (buffer dropped)"
    );
    // The persisted paused record agrees with the disk truth.
    assert!(wait_until(Duration::from_secs(10), || {
        query_records(&worker, PROFILE)
            .iter()
            .find(|r| r.download_id == id)
            .map(|r| r.status == "paused" && r.downloaded_bytes == on_disk)
            .unwrap_or(false)
    }));
    // Let the stall go and resume: the download completes byte-exactly
    // from the paused prefix (resume semantics unchanged).
    *stall_forever.lock().unwrap() = false;
    assert!(manager.resume(id));
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&manager, id), Some(DownloadStatus::Completed))
        }),
        "resumed download should complete, status: {:?}",
        status_of(&manager, id)
    );
    let vf = managed_file(&root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *video.data);
    let view = view_of(&manager, id).unwrap();
    assert_eq!(view.downloaded_bytes, view.total_bytes.unwrap());
    rt.shutdown_timeout(Duration::from_secs(5));
    worker.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn merged_external_export_yields_single_file_playback_plan() {
    // D1 regression: a merged external export must surface exactly one
    // playable file to the offline player (the merged container), while
    // the separate-tracks fallback keeps the video+audio pair.
    let h = Harness::new("plan-merge", Mode::Proper);
    let out_dir = h.root.join("export");
    std::fs::create_dir_all(&out_dir).unwrap();
    let id = h
        .manager
        .enqueue(
            PROFILE,
            DownloadRequest {
                video_id: "FIXTUREVID1".to_owned(),
                title: "Fixture Video".to_owned(),
                channel_name: "Fixture Channel".to_owned(),
                thumb_url: String::new(),
                quality: quality(),
                destination: DownloadDestination::External {
                    directory: out_dir.clone(),
                    file_name: "Merged Export".to_owned(),
                },
            },
        )
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "external export should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let merged = out_dir.join("Merged Export.mkv");
    let plan = h.manager.local_playback_plan(id).expect("plan");
    assert!(!plan.audio_only);
    if merged.is_file() {
        // Real FFmpeg merged the tracks into one container (this sandbox
        // has a trusted FFmpeg): exactly one playable file, no phantom
        // audio track, ownership intact.
        assert_eq!(plan.video_path.as_deref(), Some(merged.as_path()));
        assert!(
            plan.audio_path.is_none(),
            "merged export must not expose a separate audio file: {plan:?}"
        );
        assert!(merged.metadata().unwrap().len() > 0);
    } else {
        // Honest fallback (no FFmpeg / merge refused): two separate track
        // files play through the same pair-based mechanism as managed
        // downloads — still a valid offline playback plan.
        assert!(
            plan.video_path
                .as_ref()
                .is_some_and(|p| { p.is_file() && p.to_string_lossy().contains(".video.") })
        );
        assert!(
            plan.audio_path
                .as_ref()
                .is_some_and(|p| { p.is_file() && p.to_string_lossy().contains(".audio.") })
        );
        let view = view_of(&h.manager, id).unwrap();
        assert!(
            view.merge_note.as_deref().unwrap_or("").contains("FFmpeg"),
            "separate-track fallback must record why: {:?}",
            view.merge_note
        );
    }
    h.teardown();
}

/// End-to-end external export with REAL media: synthetic-but-valid video and
/// audio files generated by the trusted FFmpeg are served through the local
/// fixture server, downloaded by the engine, and stream-copy merged by the
/// real FFmpeg into one decodable container. Skipped when no trusted FFmpeg
/// exists (the honest missing-FFmpeg path is covered elsewhere).
#[test]
fn external_export_merges_real_media_into_single_playable_file() {
    fn run_sync(ffmpeg: &std::path::Path, args: &[&str]) {
        let mut cmd = std::process::Command::new(ffmpeg);
        cmd.args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        crate::platform::configure_background_command(&mut cmd);
        let out = cmd.output().expect("run ffmpeg");
        assert!(
            out.status.success(),
            "fixture generation failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let Some(ffmpeg) = crate::downloads::resolve_trusted_ffmpeg_path() else {
        eprintln!("no trusted FFmpeg present; skipping real-media e2e merge test");
        return;
    };
    let root = temp_root("e2e-real-merge");
    let media_dir = root.join("fixtures");
    std::fs::create_dir_all(&media_dir).unwrap();
    // Real VP9 video-only and Opus audio-only tracks (the fixture `player`
    // advertises vp9/opus, so the engine selects the Matroska container).
    let video_file = media_dir.join("real.video.webm");
    let audio_file = media_dir.join("real.audio.webm");
    run_sync(
        &ffmpeg,
        &[
            "-y",
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=160x120:rate=10",
            "-c:v",
            "libvpx-vp9",
            video_file.to_str().unwrap(),
        ],
    );
    run_sync(
        &ffmpeg,
        &[
            "-y",
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:a",
            "libopus",
            audio_file.to_str().unwrap(),
        ],
    );
    let video_bytes = std::fs::read(&video_file).unwrap();
    let audio_bytes = std::fs::read(&audio_file).unwrap();
    assert!(!video_bytes.is_empty() && !audio_bytes.is_empty());

    let paths = StoragePaths::for_root(&root);
    paths.ensure_dirs().unwrap();
    let mut worker = StorageWorker::spawn(paths.clone(), PROFILE, None).unwrap();
    let video_data = Arc::new(video_bytes);
    let audio_data = Arc::new(audio_bytes);
    let v_len = video_data.len();
    let a_len = audio_data.len();
    let server = fixtures::spawn(move |req: &FixtureRequest, base: &str| -> FixtureResponse {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            return FixtureResponse::Json(fixtures::player_body(base, v_len, a_len));
        }
        if req.path.ends_with("/media/video") {
            return MediaBytes {
                data: Arc::clone(&video_data),
            }
            .ranged(req);
        }
        if req.path.ends_with("/media/audio") {
            return MediaBytes {
                data: Arc::clone(&audio_data),
            }
            .ranged(req);
        }
        FixtureResponse::Status(404)
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
    let manager = DownloadManager::new(DownloadDeps {
        rt: rt.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api),
        ui_ctx: None,
    });
    manager.set_storage(Some(worker.cmd_tx()), &paths);
    let out_dir = root.join("export");
    std::fs::create_dir_all(&out_dir).unwrap();
    let id = manager
        .enqueue(
            PROFILE,
            DownloadRequest {
                video_id: "FIXTUREVID1".to_owned(),
                title: "Fixture Video".to_owned(),
                channel_name: "Fixture Channel".to_owned(),
                thumb_url: String::new(),
                quality: quality(),
                destination: DownloadDestination::External {
                    directory: out_dir.clone(),
                    file_name: "Real Media".to_owned(),
                },
            },
        )
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&manager, id), Some(DownloadStatus::Completed))
        }),
        "real-media external export should complete, status: {:?}",
        status_of(&manager, id)
    );
    // Exactly one file: the merged Matroska container.
    let entries: Vec<String> = std::fs::read_dir(&out_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    let view = view_of(&manager, id).unwrap();
    let merged = out_dir.join("Real Media.mkv");
    assert!(
        entries.len() == 1 && merged.is_file(),
        "expected exactly one merged file, got: {entries:?} (merge_note: {:?})",
        view.merge_note
    );
    assert!(
        view.merge_note.is_none(),
        "successful merge carries no note"
    );
    assert!(
        merged.metadata().unwrap().len() > v_len as u64,
        "merged file must contain both tracks"
    );
    // The merged container decodes fully (real playability, not just size).
    let mut probe = std::process::Command::new(&ffmpeg);
    probe
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-i",
            merged.to_str().unwrap(),
            "-f",
            "null",
            "-",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::platform::configure_background_command(&mut probe);
    let probe_out = probe.output().expect("probe merged file");
    assert!(
        probe_out.status.success(),
        "merged file must decode cleanly: {}",
        String::from_utf8_lossy(&probe_out.stderr)
    );
    // D1 contract: the offline playback plan exposes the single merged file.
    let plan = manager.local_playback_plan(id).expect("plan");
    assert!(!plan.audio_only);
    assert_eq!(plan.video_path.as_deref(), Some(merged.as_path()));
    assert!(plan.audio_path.is_none());
    rt.shutdown_timeout(Duration::from_secs(5));
    worker.shutdown_and_flush();
    let _ = std::fs::remove_dir_all(&root);
}

// ---------------------------------------------------------------------------
// D2A: mid-transfer rejection and refresh regressions
// ---------------------------------------------------------------------------

impl Harness {
    /// A harness whose fixture handler is fully scripted by the test
    /// (client-aware `/player` bodies, rejection windows, expiry stamps).
    /// Same plumbing as [`Harness::new`]; the `mode` cell is a dummy
    /// because scripted tests drive behaviour through their handler
    /// instead of `set_mode`.
    fn with_handler<H>(tag: &str, handler: H) -> Self
    where
        H: Fn(&FixtureRequest, &str) -> FixtureResponse + Send + Sync + 'static,
    {
        let root = temp_root(tag);
        let paths = StoragePaths::for_root(&root);
        paths.ensure_dirs().unwrap();
        let worker = StorageWorker::spawn(paths.clone(), PROFILE, None).unwrap();
        let server = fixtures::spawn(handler);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
        let manager = DownloadManager::new(DownloadDeps {
            rt: rt.handle().clone(),
            http: crate::api::build_http_client(),
            api: Arc::new(api),
            ui_ctx: None,
        });
        manager.set_storage(Some(worker.cmd_tx()), &paths);
        Self {
            paths,
            manager,
            worker,
            rt,
            video: MediaBytes::of(VIDEO_LEN).data,
            audio: MediaBytes::of(AUDIO_LEN).data,
            server,
            mode: Arc::new(Mutex::new(Mode::Proper)),
            root,
        }
    }
}

/// Primary-client (VISIONOS-style) fixture `/player` body: itag 137 video
/// plus itag 251 audio at the shared fixture media paths. `expire_in`
/// stamps an `expire=` query inside the engine's refresh margin (None
/// means long-lived URLs).
fn primary_player_body(media_base: &str, expire_in: Option<u64>) -> String {
    let stamp = expire_in
        .map(|secs| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            format!("?expire={}", now.saturating_add(secs))
        })
        .unwrap_or_default();
    format!(
        r#"{{"playabilityStatus":{{"status":"OK"}},"videoDetails":{{"videoId":"FIXVID000000001","title":"Fixture Video","author":"Fixture Channel","isLive":false}},"streamingData":{{"adaptiveFormats":[{{"itag":137,"url":"{media_base}/media/video{stamp}","mimeType":"video/webm; codecs=\"vp9\"","bitrate":2500000,"contentLength":"{VIDEO_LEN}","qualityLabel":"1080p","width":1920,"height":1080,"fps":30}},{{"itag":251,"url":"{media_base}/media/audio{stamp}","mimeType":"audio/webm; codecs=\"opus\"","bitrate":128000,"contentLength":"{AUDIO_LEN}","audioTrack":{{"id":"en.3","displayName":"English original","audioIsDefault":true}}}}]}}}}"#
    )
}

/// Fallback-client (IOS_PRODUCER-style) fixture `/player` body: a
/// different representation (itag 136 H.264 video + itag 140 AAC audio)
/// at alternate paths that stay healthy — what the client chain answers
/// with when the primary client degrades mid-transfer.
fn fallback_player_body(media_base: &str) -> String {
    format!(
        r#"{{"playabilityStatus":{{"status":"OK"}},"videoDetails":{{"videoId":"FIXVID000000001","title":"Fixture Video","author":"Fixture Channel","isLive":false}},"streamingData":{{"adaptiveFormats":[{{"itag":136,"url":"{media_base}/media/video-ios","mimeType":"video/mp4; codecs=\"avc1.4d401f\"","bitrate":2000000,"contentLength":"{VIDEO_LEN}","qualityLabel":"1080p","width":1920,"height":1080,"fps":30}},{{"itag":140,"url":"{media_base}/media/audio-ios","mimeType":"audio/mp4; codecs=\"mp4a.40.2\"","bitrate":128000,"contentLength":"{AUDIO_LEN}","audioTrack":{{"id":"en.3","displayName":"English original","audioIsDefault":true}}}}]}}}}"#
    )
}

/// Primary-client body whose video itag was rotated away upstream (only
/// the audio representation remains).
fn rotated_player_body(media_base: &str) -> String {
    format!(
        r#"{{"playabilityStatus":{{"status":"OK"}},"videoDetails":{{"videoId":"FIXVID000000001","title":"Fixture Video","author":"Fixture Channel","isLive":false}},"streamingData":{{"adaptiveFormats":[{{"itag":251,"url":"{media_base}/media/audio","mimeType":"audio/webm; codecs=\"opus\"","bitrate":128000,"contentLength":"{AUDIO_LEN}","audioTrack":{{"id":"en.3","displayName":"English original","audioIsDefault":true}}}}]}}}}"#
    )
}

/// Serve a plain byte slice with proper `206` + `Content-Range`.
fn ranged_slice(data: &[u8], req: &FixtureRequest) -> FixtureResponse {
    let len = data.len() as u64;
    let end = req
        .range_end
        .unwrap_or(len.saturating_sub(1))
        .min(len.saturating_sub(1));
    let start = req.range_start.unwrap_or(0);
    if start >= len || start > end {
        return FixtureResponse::Status(416);
    }
    FixtureResponse::Range206 {
        body: data[start as usize..=end as usize].to_vec(),
        start,
        total: len,
    }
}

fn player_request_count(h: &Harness) -> usize {
    h.server
        .requests()
        .iter()
        .filter(|r| r.path.contains("/youtubei/v1/player"))
        .count()
}

/// D2A regression: a transient mid-transfer 403 window used to kill
/// downloads with a terminal "the downloaded quality is no longer
/// available upstream" instead of riding it out. Failure chain: the 403
/// was classified as URL expiry; the re-resolve's own CDN verification
/// probed media URLs still inside the rejection window, so the primary
/// client was rejected and the chain answered from a fallback client
/// whose format set lacks the active itag. The engine must ride the
/// window out with bounded backoffs, refresh without degrading the
/// resolution, keep the requested representation byte-exact, and never
/// touch the fallback representation.
#[test]
fn mid_transfer_rejection_window_recovers_without_quality_loss() {
    let video = MediaBytes::of(VIDEO_LEN);
    let audio = MediaBytes::of(AUDIO_LEN);
    let mut fallback_video = (*video.data).clone();
    fallback_video.reverse();
    let fallback_audio: Vec<u8> = audio.data.iter().map(|b| !b).collect();
    let video_data = Arc::clone(&video.data);
    let audio_data = Arc::clone(&audio.data);
    let video_requests = Arc::new(AtomicUsize::new(0));
    let window_until: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
    let h = Harness::with_handler("reject-window", move |req: &FixtureRequest, base: &str| {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            if req.body.contains("\"clientName\":\"IOS_PRODUCER\"") {
                return FixtureResponse::Json(fallback_player_body(base));
            }
            return FixtureResponse::Json(primary_player_body(base, None));
        }
        if req.path.ends_with("/media/video") {
            let n = video_requests.fetch_add(1, Ordering::SeqCst);
            let mut window = window_until.lock().unwrap();
            if window.is_none() && n >= 2 {
                // Transient rejection window on the primary URLs: the
                // source keeps serving again a few seconds later.
                *window = Some(Instant::now() + Duration::from_secs(6));
            }
            if window.is_some_and(|until| Instant::now() < until) {
                return FixtureResponse::Status(403);
            }
            drop(window);
            return MediaBytes {
                data: Arc::clone(&video_data),
            }
            .ranged(req);
        }
        if req.path.ends_with("/media/audio") {
            if window_until
                .lock()
                .unwrap()
                .is_some_and(|until| Instant::now() < until)
            {
                return FixtureResponse::Status(403);
            }
            return MediaBytes {
                data: Arc::clone(&audio_data),
            }
            .ranged(req);
        }
        // The fallback client's representation stays reachable the whole
        // time — the degraded path is temptingly available.
        if req.path.ends_with("/media/video-ios") {
            return ranged_slice(&fallback_video, req);
        }
        if req.path.ends_with("/media/audio-ios") {
            return ranged_slice(&fallback_audio, req);
        }
        FixtureResponse::Status(404)
    });
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(90), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "a transient 403 window must not lose the download, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    let af = managed_file(&h.root, PROFILE, ".audio.").expect("audio file");
    assert_eq!(
        std::fs::read(&vf).unwrap(),
        *h.video,
        "video bytes must stay exact through the window"
    );
    assert_eq!(
        std::fs::read(&af).unwrap(),
        *h.audio,
        "audio bytes must stay exact through the window"
    );
    // The active representation never changed: not one byte (not even a
    // reachability probe) went to the fallback representation.
    assert!(
        h.server.requests().iter().all(|r| {
            !r.path.contains("/media/video-ios") && !r.path.contains("/media/audio-ios")
        }),
        "the fallback representation must never be touched"
    );
    let player_calls = player_request_count(&h);
    assert!(player_calls >= 2, "a URL refresh must have happened");
    assert!(
        player_calls <= 6,
        "no resolution storm: {player_calls} /player calls"
    );
    h.teardown();
}

/// Multiple consecutive authorized transfers against the same source must
/// all complete byte-exact — no cross-item state degradation.
#[test]
fn consecutive_authorized_transfers_complete_repeatedly() {
    let h = Harness::new("consecutive", Mode::Proper);
    for i in 1..=3i64 {
        let id = h
            .manager
            .enqueue(
                PROFILE,
                request(&format!("FIXTUREVID{i}"), "Fixture Video", quality()),
            )
            .unwrap();
        assert!(
            wait_until(Duration::from_secs(60), || {
                matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
            }),
            "download {i} should complete, status: {:?}",
            status_of(&h.manager, id)
        );
        let vf =
            managed_file(&h.root, PROFILE, &format!("FIXTUREVID{i}.video.")).expect("video file");
        let af =
            managed_file(&h.root, PROFILE, &format!("FIXTUREVID{i}.audio.")).expect("audio file");
        assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
        assert_eq!(std::fs::read(&af).unwrap(), *h.audio);
    }
    assert_eq!(player_request_count(&h), 3);
    h.teardown();
}

/// Authorized URLs that expire within the refresh margin are re-resolved
/// (same itags, fresh URLs) and the download completes.
#[test]
fn near_expiry_urls_refresh_and_complete() {
    let player_calls = Arc::new(AtomicUsize::new(0));
    let calls_seen = Arc::clone(&player_calls);
    let video_data = Arc::clone(&MediaBytes::of(VIDEO_LEN).data);
    let audio_data = Arc::clone(&MediaBytes::of(AUDIO_LEN).data);
    let h = Harness::with_handler("expiring-urls", move |req: &FixtureRequest, base: &str| {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            let n = player_calls.fetch_add(1, Ordering::SeqCst);
            // The first resolution hands out URLs that expire inside the
            // engine's 90 s margin; every later answer is long-lived.
            let expiring = (n == 0).then_some(30);
            return FixtureResponse::Json(primary_player_body(base, expiring));
        }
        if req.path.ends_with("/media/video") {
            return MediaBytes {
                data: Arc::clone(&video_data),
            }
            .ranged(req);
        }
        if req.path.ends_with("/media/audio") {
            return MediaBytes {
                data: Arc::clone(&audio_data),
            }
            .ranged(req);
        }
        FixtureResponse::Status(404)
    });
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "expiring URLs should refresh and complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    let af = managed_file(&h.root, PROFILE, ".audio.").expect("audio file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    assert_eq!(std::fs::read(&af).unwrap(), *h.audio);
    assert_eq!(
        calls_seen.load(Ordering::SeqCst),
        2,
        "exactly one refresh for the expiring URLs"
    );
    h.teardown();
}

/// A genuine access denial — every representation keeps answering 403
/// even after fresh resolutions — fails honestly and retryably, keeps
/// the partial intact, and never escalates into a retry storm.
#[test]
fn genuine_access_denial_fails_honestly_without_retry_storm() {
    let video_requests = Arc::new(AtomicUsize::new(0));
    let video_data = Arc::clone(&MediaBytes::of(VIDEO_LEN).data);
    let h = Harness::with_handler("denied", move |req: &FixtureRequest, base: &str| {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            if req.body.contains("\"clientName\":\"IOS_PRODUCER\"") {
                return FixtureResponse::Json(fallback_player_body(base));
            }
            return FixtureResponse::Json(primary_player_body(base, None));
        }
        // Every media URL of every representation starts refusing a few
        // requests in and never recovers (a genuine access restriction no
        // URL refresh can clear).
        if !req.path.ends_with("/media/video") {
            return FixtureResponse::Status(403);
        }
        if video_requests.fetch_add(1, Ordering::SeqCst) >= 2 {
            return FixtureResponse::Status(403);
        }
        MediaBytes {
            data: Arc::clone(&video_data),
        }
        .ranged(req)
    });
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(90), || {
            matches!(
                status_of(&h.manager, id),
                Some(DownloadStatus::Failed {
                    kind,
                    retryable,
                    ..
                }) if kind == super::model::DownloadFailureKind::SourceUnavailable
                    && retryable
            )
        }),
        "a genuine 403 denial should fail honestly as a retryable source rejection, status: {:?}",
        status_of(&h.manager, id)
    );
    // Partial integrity: the kept partial is a strict prefix of the
    // original representation (the denial started after data flowed).
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("kept partial");
    let partial = std::fs::read(&vf).unwrap();
    assert!(!partial.is_empty(), "some bytes flowed before the denial");
    assert!(
        h.video.starts_with(&partial),
        "the kept partial must be a strict prefix of the source bytes"
    );
    let player_calls = player_request_count(&h);
    assert!(
        player_calls <= 6,
        "no resolution storm: {player_calls} /player calls"
    );
    h.teardown();
}

/// The requested quality genuinely disappearing upstream (the refreshed
/// metadata from the same client no longer lists the active itag) fails
/// honestly with `QualityUnavailable` — the engine never silently
/// switches representations mid-transfer.
#[test]
fn representation_rotation_fails_honestly_with_quality_unavailable() {
    let player_calls = Arc::new(AtomicUsize::new(0));
    let calls_seen = Arc::clone(&player_calls);
    let video_data = Arc::clone(&MediaBytes::of(VIDEO_LEN).data);
    let audio_data = Arc::clone(&MediaBytes::of(AUDIO_LEN).data);
    let h = Harness::with_handler("rotated", move |req: &FixtureRequest, base: &str| {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            let n = player_calls.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                // First answer is valid but expires soon, forcing the
                // refresh that observes the rotation.
                return FixtureResponse::Json(primary_player_body(base, Some(30)));
            }
            return FixtureResponse::Json(rotated_player_body(base));
        }
        if req.path.ends_with("/media/video") {
            return MediaBytes {
                data: Arc::clone(&video_data),
            }
            .ranged(req);
        }
        if req.path.ends_with("/media/audio") {
            return MediaBytes {
                data: Arc::clone(&audio_data),
            }
            .ranged(req);
        }
        FixtureResponse::Status(404)
    });
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(
                status_of(&h.manager, id),
                Some(DownloadStatus::Failed { kind, .. })
                    if kind == super::model::DownloadFailureKind::QualityUnavailable
            )
        }),
        "rotated formats should fail honestly, status: {:?}",
        status_of(&h.manager, id)
    );
    let view = view_of(&h.manager, id).expect("view");
    assert!(
        view.error_detail
            .as_deref()
            .is_some_and(|d| d.contains("no longer available")),
        "honest rotation detail, got: {:?}",
        view.error_detail
    );
    assert_eq!(
        calls_seen.load(Ordering::SeqCst),
        2,
        "the rotation was observed on the single refresh"
    );
    h.teardown();
}

/// Transfers under active local playback are paced, not broken: the item
/// completes byte-exact while the aggregate rate stays capped.
#[test]
fn download_completes_while_playback_is_active() {
    let h = Harness::new("playback-active", Mode::Proper);
    h.manager.set_playback_active(true);
    let id = h
        .manager
        .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
        .unwrap();
    let started = Instant::now();
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "download under active playback should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    // The pacer must have throttled the aggregate to its ~4 MiB/s cap:
    // (VIDEO_LEN + AUDIO_LEN) at that rate is a hard floor on elapsed time.
    let floor = (VIDEO_LEN + AUDIO_LEN) as f64 / (4.0 * 1024.0 * 1024.0);
    assert!(
        started.elapsed().as_secs_f64() + 0.1 >= floor,
        "pacer should throttle the transfer (elapsed {:?}, floor {floor:.2}s)",
        started.elapsed()
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    h.teardown();
}

// ---------------------------------------------------------------------------
// D4A: network interruption status, automatic recovery, and the
// post-reconnection throughput readout. All scenarios use controlled
// loopback fixtures with identical scripted bandwidth before and after the
// interruption (see `fixtures::FixtureResponse::Paced`).
// ---------------------------------------------------------------------------

/// Shared scaffolding for the paced-interruption tests: a large synthetic
/// video served at a fixed per-connection rate through a gate that can hold
/// (silent stall) or hard-drop (transport error) the transfer mid-stream.
struct PacedHarness {
    root: PathBuf,
    manager: DownloadManager,
    worker: StorageWorker,
    rt: tokio::runtime::Runtime,
    video: Arc<Vec<u8>>,
    gate: Arc<AtomicBool>,
    counter: Arc<AtomicU64>,
    hard_drop: Arc<AtomicBool>,
}

/// Serializes the paced-interruption tests: each spins its own tokio
/// runtime, fixture-server threads and multi-MiB per-second pacing, so
/// running several at once starves a loaded test machine and turns the
/// engine's honest wire-read cadence into artificial starvation.
static PACED_TEST_GATE: Mutex<()> = Mutex::new(());

/// Build a harness whose video bytes are paced at `bps` per connection.
/// `hard_drop` switches the interruption style: while the gate is closed,
/// either the body is silently held (connection stays open) or every new
/// video request is dropped outright.
fn paced_harness(tag: &str, video_len: usize, bps: u32) -> PacedHarness {
    let root = temp_root(tag);
    let paths = StoragePaths::for_root(&root);
    paths.ensure_dirs().unwrap();
    let worker = StorageWorker::spawn(paths.clone(), PROFILE, None).unwrap();
    let video = MediaBytes::of(video_len);
    let audio = MediaBytes::of(AUDIO_LEN);
    let video_data = Arc::clone(&video.data);
    let audio_data = Arc::clone(&audio.data);
    let gate = Arc::new(AtomicBool::new(true));
    let counter = Arc::new(AtomicU64::new(0));
    let hard_drop = Arc::new(AtomicBool::new(false));
    let gate_media = Arc::clone(&gate);
    let counter_media = Arc::clone(&counter);
    let drop_media = Arc::clone(&hard_drop);
    let server = fixtures::spawn(move |req: &FixtureRequest, base: &str| -> FixtureResponse {
        if req.path.contains("/youtubei/v1/next") {
            return FixtureResponse::Json(fixtures::next_body());
        }
        if req.path.contains("/youtubei/v1/player") {
            return FixtureResponse::Json(fixtures::player_body(base, video_len, AUDIO_LEN));
        }
        if req.path.ends_with("/media/audio") {
            return MediaBytes {
                data: Arc::clone(&audio_data),
            }
            .ranged(req);
        }
        if req.path.ends_with("/media/video") {
            if drop_media.load(Ordering::SeqCst) && !gate_media.load(Ordering::SeqCst) {
                return FixtureResponse::Drop;
            }
            return MediaBytes {
                data: Arc::clone(&video_data),
            }
            .paced(
                req,
                bps,
                Arc::clone(&gate_media),
                Arc::clone(&drop_media),
                Arc::clone(&counter_media),
            );
        }
        FixtureResponse::Status(404)
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let api = InnerTubeSession::with_base_url(format!("http://{}", server.base), None);
    let manager = DownloadManager::new(DownloadDeps {
        rt: rt.handle().clone(),
        http: crate::api::build_http_client(),
        api: Arc::new(api),
        ui_ctx: None,
    });
    manager.set_storage(Some(worker.cmd_tx()), &paths);
    PacedHarness {
        root,
        manager,
        worker,
        rt,
        video: video.data,
        gate,
        counter,
        hard_drop,
    }
}

impl PacedHarness {
    fn enqueue(&self) -> u64 {
        self.manager
            .enqueue(PROFILE, request("FIXTUREVID1", "Fixture Video", quality()))
            .unwrap()
    }

    fn teardown(self) {
        let PacedHarness {
            root,
            rt,
            mut worker,
            ..
        } = self;
        rt.shutdown_timeout(Duration::from_secs(5));
        worker.shutdown_and_flush();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Wait until verified bytes are flowing (progress advanced at least
    /// `bytes` beyond `from`).
    fn wait_progress(&self, id: u64, from: u64, bytes: u64) -> bool {
        wait_until(Duration::from_secs(20), || {
            view_of(&self.manager, id).is_some_and(|v| v.downloaded_bytes >= from + bytes)
        })
    }
}

/// A silent mid-transfer interruption (nothing flows, connection stays
/// open — the loopback stand-in for a Wi-Fi drop) surfaces the honest
/// `Waiting for connection` phase while the item keeps its `Running`
/// status, hides the misleading speed/ETA readout, preserves progress, and
/// the transfer automatically returns to `Downloading` and completes when
/// connectivity returns. The identical pacing applies on both sides.
#[test]
fn network_stall_shows_waiting_status_and_recovers() {
    let _paced = PACED_TEST_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let h = paced_harness("d4a-waiting", 6 * 1024 * 1024, 2_000_000);
    let id = h.enqueue();
    let base = view_of(&h.manager, id).expect("view").downloaded_bytes;
    assert!(
        h.wait_progress(id, base, 2 * 1024 * 1024),
        "transfer should be flowing before the interruption"
    );
    let before = view_of(&h.manager, id).expect("view");
    assert_eq!(before.net_phase, DownloadNetPhase::Downloading);
    assert!(before.speed_bps > 1.0, "paced transfer should show a speed");

    // Interrupt: hold every in-flight body (silent stall).
    h.gate.store(false, Ordering::SeqCst);
    let stalled = wait_until(Duration::from_secs(5), || {
        matches!(
            view_of(&h.manager, id),
            Some(v) if v.net_phase == DownloadNetPhase::WaitingForConnection
        )
    });
    let during = view_of(&h.manager, id).expect("view");
    assert!(
        stalled,
        "silent stall should surface WaitingForConnection, phase: {:?}",
        during.net_phase
    );
    assert_eq!(during.status, DownloadStatus::Running);
    // The speed/ETA readout is hidden by the Downloads UI while the
    // phase is not Downloading (regression-tested in the UI tests); the
    // raw value may still hold the last real sample.

    // Progress is preserved: the on-disk partial is a strict prefix of the
    // source bytes, and the reported readout never regressed.
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("partial exists");
    let partial = std::fs::read(&vf).unwrap();
    assert!(!partial.is_empty(), "some bytes flowed before the stall");
    assert!(
        h.video.starts_with(&partial),
        "the kept partial must be a strict prefix of the source bytes"
    );
    assert!(
        during.downloaded_bytes >= before.downloaded_bytes,
        "reported progress must never regress"
    );

    // Reconnect: same scripted bandwidth, automatic recovery.
    h.gate.store(true, Ordering::SeqCst);
    assert!(
        wait_until(Duration::from_secs(8), || {
            matches!(
                view_of(&h.manager, id),
                Some(v) if v.net_phase == DownloadNetPhase::Downloading
            )
        }),
        "transfer should return to Downloading after reconnection"
    );
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "stall-recovery download should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    h.teardown();
}

/// A hard transport interruption (connection dropped, requests refused)
/// surfaces `Retrying connection` while the engine backs off and retries
/// with fresh connections, then recovers and completes byte-exact when the
/// link returns.
#[test]
fn hard_connection_drop_shows_retrying_status_and_recovers() {
    let _paced = PACED_TEST_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let h = paced_harness("d4a-retrying", 6 * 1024 * 1024, 2_000_000);
    h.hard_drop.store(true, Ordering::SeqCst);
    let id = h.enqueue();
    let base = view_of(&h.manager, id).expect("view").downloaded_bytes;
    assert!(
        h.wait_progress(id, base, 1024 * 1024),
        "transfer should flow before the drop window"
    );

    // Interrupt: every new video request is refused at the transport level
    // and in-flight bodies are killed mid-stream (fast transport errors).
    // The gate reopens the moment the phase is observed so the bounded
    // transient budget is never exhausted (the same way a real Wi-Fi
    // blip is shorter than the engine's retry budget).
    h.gate.store(false, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut phase_at_stall = DownloadNetPhase::Downloading;
    let mut stall_seen = false;
    while Instant::now() < deadline {
        if let Some(v) = view_of(&h.manager, id)
            && v.net_phase != DownloadNetPhase::Downloading
        {
            phase_at_stall = v.net_phase;
            h.gate.store(true, Ordering::SeqCst);
            stall_seen = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        stall_seen,
        "transport errors should surface a stalled phase"
    );
    assert_eq!(
        phase_at_stall,
        DownloadNetPhase::RetryingConnection,
        "killed connections should surface RetryingConnection"
    );
    let during = view_of(&h.manager, id).expect("view");
    assert_eq!(during.status, DownloadStatus::Running);
    // (speed/ETA hidden by the UI while not Downloading — see UI tests)

    // Reconnected: automatic recovery with the same scripted pacing.
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "drop-recovery download should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    h.teardown();
}

/// Throughput diagnosis: with identical scripted bandwidth before and
/// after an interruption, the *actual* transferred rate recovers to the
/// pre-interruption rate (no engine-level slowdown — the parallel workers,
/// chunk sizes and connection reuse are unaffected by the outage), and the
/// *displayed* speed reflects that real rate instead of dividing the
/// resumed bytes by the outage length. This is the regression for the
/// reported "post-recovery speed fluctuates and stays below 5 MB/s".
#[test]
fn displayed_speed_is_accurate_after_reconnection() {
    let _paced = PACED_TEST_GATE.lock().unwrap_or_else(|e| e.into_inner());
    // A 96 MiB video: the fixed wall-clock measurement windows below can
    // never exhaust the post-recovery runway, no matter how loaded the
    // test machine is (a loaded machine only stretches the wall time).
    let h = paced_harness("d4a-speed", 96 * 1024 * 1024, 2_000_000);
    let id = h.enqueue();

    // Steady pre-interruption flow: measure the actual server-side rate.
    // The interruption is deliberately early in the item so the
    // post-recovery phase has a long runway to observe the readout
    // before the item completes.
    let base = view_of(&h.manager, id).expect("view").downloaded_bytes;
    assert!(
        h.wait_progress(id, base, 2 * 1024 * 1024),
        "transfer should be flowing before the interruption"
    );
    let (t0, c0) = (Instant::now(), h.counter.load(Ordering::SeqCst));
    std::thread::sleep(Duration::from_millis(1200));
    let pre_actual = (h.counter.load(Ordering::SeqCst) - c0) as f64 / t0.elapsed().as_secs_f64();
    assert!(
        pre_actual >= 2.5 * 1024.0 * 1024.0,
        "sanity: paced parallel transfer should move at a real rate, got {pre_actual:.0} B/s"
    );

    // Interrupt, wait for the honest stall status, reconnect.
    h.gate.store(false, Ordering::SeqCst);
    assert!(
        wait_until(Duration::from_secs(5), || {
            matches!(
                view_of(&h.manager, id),
                Some(v) if v.net_phase != DownloadNetPhase::Downloading
            )
        }),
        "interruption should surface a stalled phase"
    );
    std::thread::sleep(Duration::from_millis(1500)); // outage window
    let stalled_progress = view_of(&h.manager, id).expect("view").downloaded_bytes;
    h.gate.store(true, Ordering::SeqCst);

    // Post-reconnection actual rate over a settled window.
    assert!(
        wait_until(Duration::from_secs(10), || {
            matches!(
                view_of(&h.manager, id),
                Some(v) if v.net_phase == DownloadNetPhase::Downloading
            )
        }),
        "transfer should resume after reconnection"
    );
    let (t1, c1) = (Instant::now(), h.counter.load(Ordering::SeqCst));
    std::thread::sleep(Duration::from_millis(1500));
    let post_actual = (h.counter.load(Ordering::SeqCst) - c1) as f64 / t1.elapsed().as_secs_f64();

    // The diagnosis: identical fixture bandwidth before and after the
    // interruption, and the engine's actual throughput recovers with it.
    assert!(
        post_actual >= pre_actual * 0.6,
        "actual transfer rate must recover after reconnection (pre {pre_actual:.0} B/s, post {post_actual:.0} B/s)"
    );

    // The displayed (smoothed) speed must reflect the real recovered rate
    // within a short settle — not the outage-length-divided under-read.
    // (Polled with a generous bound: under parallel-test load the fixture
    // threads and emission cadence slow down together.)
    let mut displayed_max = 0.0f64;
    let settle_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < settle_deadline {
        std::thread::sleep(Duration::from_millis(200));
        if let Some(v) = view_of(&h.manager, id) {
            displayed_max = displayed_max.max(v.speed_bps);
        }
        if displayed_max >= post_actual * 0.5 {
            break;
        }
    }
    assert!(
        displayed_max >= post_actual * 0.5,
        "displayed speed should reflect the recovered rate (displayed {displayed_max:.0} B/s, actual {post_actual:.0} B/s)"
    );
    assert!(
        displayed_max <= post_actual * 2.5 + 1024.0 * 1024.0,
        "displayed speed should not wildly overstate (displayed {displayed_max:.0} B/s, actual {post_actual:.0} B/s)"
    );

    // Progress never regressed across the interruption and the item
    // completes byte-exact with the same pacing on both sides.
    let now_progress = view_of(&h.manager, id).expect("view").downloaded_bytes;
    assert!(now_progress >= stalled_progress, "progress preserved");
    assert!(
        wait_until(Duration::from_secs(120), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "diagnosis download should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    h.teardown();
}

/// Repeated disconnect/reconnect cycles: each interruption surfaces the
/// stalled phase, each reconnection returns to Downloading automatically,
/// and the item still completes byte-exact.
#[test]
fn repeated_disconnect_reconnect_completes() {
    let _paced = PACED_TEST_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let h = paced_harness("d4a-repeated", 6 * 1024 * 1024, 2_000_000);
    let id = h.enqueue();
    let base = view_of(&h.manager, id).expect("view").downloaded_bytes;
    assert!(h.wait_progress(id, base, 1024 * 1024));

    let mut stalls_seen = 0usize;
    let mut recoveries = 0usize;
    for cycle in 0..2 {
        let _ = cycle;
        h.gate.store(false, Ordering::SeqCst);
        if wait_until(Duration::from_secs(5), || {
            matches!(
                view_of(&h.manager, id),
                Some(v) if v.net_phase != DownloadNetPhase::Downloading
            )
        }) {
            stalls_seen += 1;
        }
        std::thread::sleep(Duration::from_millis(1200));
        h.gate.store(true, Ordering::SeqCst);
        if wait_until(Duration::from_secs(10), || {
            matches!(
                view_of(&h.manager, id),
                Some(v) if v.net_phase == DownloadNetPhase::Downloading
            )
        }) {
            recoveries += 1;
        }
    }
    assert_eq!(stalls_seen, 2, "both interruptions should be surfaced");
    assert_eq!(recoveries, 2, "both reconnections should resume transfer");

    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "repeated-interruption download should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    h.teardown();
}

/// Pause stays responsive during a connection stall (the engine's stall
/// ticks let it notice the request without waiting for read timeouts),
/// keeps the partial as a strict prefix, and resume completes the item.
#[test]
fn pause_during_connection_stall_keeps_partial_and_resumes() {
    let _paced = PACED_TEST_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let h = paced_harness("d4a-pause", 6 * 1024 * 1024, 2_000_000);
    let id = h.enqueue();
    let base = view_of(&h.manager, id).expect("view").downloaded_bytes;
    assert!(h.wait_progress(id, base, 1024 * 1024));

    h.gate.store(false, Ordering::SeqCst);
    assert!(
        wait_until(Duration::from_secs(5), || {
            matches!(
                view_of(&h.manager, id),
                Some(v) if v.net_phase != DownloadNetPhase::Downloading
            )
        }),
        "interruption should surface a stalled phase"
    );
    let paused_ok = h.manager.pause(id);
    assert!(paused_ok, "pause request is accepted while stalled");
    assert!(
        wait_until(Duration::from_secs(4), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Paused))
        }),
        "pause should be honoured promptly during a stall, status: {:?}",
        status_of(&h.manager, id)
    );

    // The kept partial is a strict prefix of the source bytes.
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("kept partial");
    let partial = std::fs::read(&vf).unwrap();
    assert!(!partial.is_empty());
    assert!(h.video.starts_with(&partial));

    // Reconnect, resume: completes from the kept partial.
    h.gate.store(true, Ordering::SeqCst);
    assert!(h.manager.resume(id), "resume should be accepted");
    assert!(
        wait_until(Duration::from_secs(60), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Completed))
        }),
        "resumed download should complete, status: {:?}",
        status_of(&h.manager, id)
    );
    let vf = managed_file(&h.root, PROFILE, ".video.").expect("video file");
    assert_eq!(std::fs::read(&vf).unwrap(), *h.video);
    h.teardown();
}

/// Cancel stays responsive during a connection stall and discards the
/// partial (cancel semantics: no half files left behind).
#[test]
fn cancel_during_connection_stall_discards_partial() {
    let _paced = PACED_TEST_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let h = paced_harness("d4a-cancel", 6 * 1024 * 1024, 2_000_000);
    let id = h.enqueue();
    let base = view_of(&h.manager, id).expect("view").downloaded_bytes;
    assert!(h.wait_progress(id, base, 1024 * 1024));

    h.gate.store(false, Ordering::SeqCst);
    assert!(
        wait_until(Duration::from_secs(5), || {
            matches!(
                view_of(&h.manager, id),
                Some(v) if v.net_phase != DownloadNetPhase::Downloading
            )
        }),
        "interruption should surface a stalled phase"
    );
    let cancel_ok = h.manager.cancel(id);
    assert!(cancel_ok, "cancel request is accepted while stalled");
    assert!(
        wait_until(Duration::from_secs(4), || {
            matches!(status_of(&h.manager, id), Some(DownloadStatus::Cancelled))
        }),
        "cancel should be honoured promptly during a stall, status: {:?}",
        status_of(&h.manager, id)
    );
    wait_until(Duration::from_secs(5), || {
        managed_file(&h.root, PROFILE, ".video.").is_none()
    });
    assert!(
        managed_file(&h.root, PROFILE, ".video.").is_none(),
        "cancel must discard the partial file"
    );
    h.teardown();
}

/// Unit-level regression for the throughput-readout root cause: after an
/// interruption, the speed window must re-anchor instead of dividing the
/// resumed bytes by the idle gap (the pre-D4A behaviour dragged the
/// displayed speed down by the whole outage length).
#[test]
fn speed_estimator_reanchors_after_interruption_gap() {
    let progress = super::engine::ProgressShared::new();
    // Steady pre-interruption flow: ~1 MiB every 60 ms ≈ 17 MB/s.
    for _ in 0..18 {
        progress.add_bytes("video", 1024 * 1024);
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        progress.speed_bps() > 10.0 * 1024.0 * 1024.0,
        "pre-interruption speed should be real, got {} B/s",
        progress.speed_bps()
    );

    // A silent gap (no error classified yet): the inactivity check
    // surfaces the honest waiting phase and zeroes the misleading speed.
    std::thread::sleep(Duration::from_millis(1400));
    assert!(
        progress.check_net_stall(),
        "inactivity should be detected after the stall threshold"
    );
    assert_eq!(progress.net_phase(), DownloadNetPhase::WaitingForConnection);
    // Idle gap comfortably past the stale-window threshold: the reported
    // scenario is a multi-second outage (Wi-Fi drop), so the resume below
    // re-anchors the window at its first arrivals. (Sub-second blips can
    // still leak into one sample — see KNOWN_ISSUES, D4A.)
    std::thread::sleep(Duration::from_millis(1200));

    // Identical flow resumes. Capture the FIRST speed sample emitted
    // after the interruption and compare it against the actually achieved
    // resume rate (rate-relative so a loaded test machine cannot skew it):
    // with the re-anchoring fix the first sample measures only resumed
    // bytes over resumed time, i.e. ≈ the real rate; the pre-D4A arithmetic
    // instead divided the first resumed batch by the whole idle gap
    // (≈1 MiB / 2 s ≈ 0.5 MB/s — the collapsed readout the user saw right
    // after reconnecting).
    let resume_start = Instant::now();
    let mut resumed_bytes = 0u64;
    let mut first_sample = 0.0f64;
    for _ in 0..14 {
        progress.add_bytes("video", 1024 * 1024);
        resumed_bytes += 1024 * 1024;
        std::thread::sleep(Duration::from_millis(60));
        if progress.speed_bps() > 0.0 {
            first_sample = progress.speed_bps();
            break;
        }
    }
    assert!(
        first_sample > 0.0,
        "the resumed flow must emit a speed sample"
    );
    let resume_rate = resumed_bytes as f64 / resume_start.elapsed().as_secs_f64();
    assert!(
        first_sample >= resume_rate * 0.6,
        "the first post-interruption speed sample must reflect the resumed \
         rate, not the idle-gap-divided one (first sample {:.2} MB/s, actual \
         resumed rate {:.2} MB/s)",
        first_sample / (1024.0 * 1024.0),
        resume_rate / (1024.0 * 1024.0)
    );
    assert_eq!(
        progress.net_phase(),
        DownloadNetPhase::Downloading,
        "arrivals clear the stalled phase"
    );
    // Steady flow keeps the readout at the real rate.
    for _ in 0..8 {
        progress.add_bytes("video", 1024 * 1024);
        std::thread::sleep(Duration::from_millis(60));
    }
    let speed = progress.speed_bps();
    assert!(
        speed >= resume_rate * 0.6,
        "the estimator must track the resumed rate (readout {:.2} MB/s, \
         actual {:.2} MB/s)",
        speed / (1024.0 * 1024.0),
        resume_rate / (1024.0 * 1024.0)
    );
}
