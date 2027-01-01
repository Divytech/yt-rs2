//! Native Downloads page and Download dialog.
//!
//! Visual layout mirrors `yt-rs-download-manager-reference.html` using the
//! existing egui theme tokens (Light / Dark / AMOLED Black). All state,
//! progress, sizes, speeds, ETAs and selectable quality options come directly
//! from `crate::downloads`; nothing is fabricated.
//!
//! Authorization gate: the backend (`resolve_for_download` / `PlayerStreams`)
//! does not yet expose an explicit download-authorization / entitlement flag.
//! Stream availability alone never authorizes downloading, so production
//! callers pass `source_authorized: None` and the Download triggers/confirm
//! button remain disabled until the backend supplies that contract.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Id, Order, Rect, RichText, Role, ScrollArea,
    Sense, Shadow, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2,
};

use crate::downloads::{
    DestinationKind, DownloadDestination, DownloadId, DownloadItemView, DownloadKind,
    DownloadQualityChoice, DownloadQualityOption, DownloadRequest, DownloadStatus,
    resolve_trusted_ffmpeg_path,
};
use crate::thumbs::ThumbCache;

use super::helpers::UiAction;

/// Explicit inline/tooltip explanation shown whenever the backend has not
/// established download authorization for a media item.
pub const DOWNLOAD_AUTH_BLOCKER_NOTE: &str =
    "Download unavailable: the backend does not yet verify download authorization for this video.";

/// Maximum concurrent transfers displayed in the header summary (mirrors
/// `MAX_ACTIVE_TRANSFERS` in `src/downloads/engine.rs`).
const MAX_ACTIVE_SLOTS: usize = 2;

/// Strict authorization check: stream availability (`None`) or explicit
/// denial (`Some(false)`) never enables downloading.
pub fn is_download_source_authorized(source_authorized: Option<bool>) -> bool {
    matches!(source_authorized, Some(true))
}

/// Props supplied by the app layer each frame while `LibrarySection::Downloads`
/// is active.
pub struct DownloadsPageProps<'a> {
    /// Active local profile id (informational; `items` is already scoped via
    /// `DownloadManager::items(active_profile_id)`).
    pub active_profile_id: i64,
    pub private_mode: bool,
    /// Items belonging solely to `active_profile_id`.
    pub items: &'a [DownloadItemView],
    /// True while a private session is active (`private_mode || private_route`).
    pub private_session: bool,
}

/// Initialization payload when opening the Download dialog.
#[derive(Debug, Clone)]
pub struct DownloadDialogInit {
    pub video_id: String,
    pub title: String,
    pub channel_name: String,
    pub thumb_url: String,
    /// Synchronous options already resolved from `PlayerStreams` (when
    /// watching the video). Empty when options must be fetched asynchronously
    /// via `UiAction::DownloadQueryOptions`.
    pub initial_options: Vec<DownloadQualityOption>,
    /// Explicit backend download authorization flag. Production passes `None`
    /// until the backend contract exposes it.
    pub source_authorized: Option<bool>,
    /// D2B: the profile's remembered external download folder (empty =
    /// none remembered). Prefills the external destination field; the
    /// user can still change it freely (edit box or Browse).
    pub remembered_external_dir: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum DownloadsFilter {
    #[default]
    All,
    Active,
    Completed,
    Issues,
}

impl DownloadsFilter {
    const ALL: [Self; 4] = [Self::All, Self::Active, Self::Completed, Self::Issues];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Active => "Active",
            Self::Completed => "Completed",
            Self::Issues => "Issues",
        }
    }
}

#[derive(Debug, Clone, Default)]
struct DownloadsPageState {
    filter: DownloadsFilter,
    query: String,
    cancel_confirm: Option<(DownloadId, String)>,
    delete_confirm: Option<DeleteConfirmState>,
}

#[derive(Debug, Clone)]
struct DeleteConfirmState {
    id: DownloadId,
    title: String,
    remove_files: bool,
    is_managed: bool,
}

type FolderPickResult = Result<Option<PathBuf>, String>;
pub type DownloadOptionsEntry = (u64, String, Result<Vec<DownloadQualityOption>, String>);

#[derive(Clone)]
struct FolderPickerHandle {
    rx: Arc<Mutex<Option<Receiver<FolderPickResult>>>>,
}

impl FolderPickerHandle {
    fn poll(&self) -> Option<Result<Option<PathBuf>, String>> {
        let mut guard = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let rx = guard.as_ref()?;
        match rx.try_recv() {
            Ok(res) => {
                *guard = None;
                Some(res)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                *guard = None;
                Some(Err("Folder picker closed unexpectedly.".to_owned()))
            }
        }
    }
}

#[derive(Clone)]
struct DownloadDialogState {
    video_id: String,
    title: String,
    channel_name: String,
    thumb_url: String,
    source_authorized: Option<bool>,
    loading_options: bool,
    options_error: Option<String>,
    options: Vec<DownloadQualityOption>,
    selected_idx: usize,
    destination: DestinationKind,
    external_dir: String,
    file_name: String,
    validation_error: Option<String>,
    picker: Option<FolderPickerHandle>,
    picker_note: Option<String>,
    queried_tag: Option<u64>,
    ffmpeg_available: bool,
}

fn page_state_id() -> Id {
    Id::unique("downloads-page-state")
}

fn dialog_state_id() -> Id {
    Id::unique("download-dialog-state")
}

/// Open the Download dialog. Clears any stale dialog state and prepares
/// initial options from the backend (`DownloadQueryOptions` is dispatched on
/// the first frame when `initial_options` is empty and the source is
/// authorized).
pub fn open_download_dialog(ctx: &egui::Context, init: DownloadDialogInit) {
    let default_name = sanitize_default_stem(&init.title);
    let loading_options =
        init.initial_options.is_empty() && is_download_source_authorized(init.source_authorized);
    // Prefill the remembered external destination folder (D2B). A folder
    // that no longer exists (removed, unmounted drive, renamed share) is
    // dropped instead of prefilled — picking a valid one via the edit box
    // or Browse stays available, and the enqueue validation still guards
    // the final path.
    let remembered_dir = {
        let candidate = init.remembered_external_dir.trim();
        if !candidate.is_empty()
            && std::path::Path::new(candidate).is_absolute()
            && std::path::Path::new(candidate).is_dir()
        {
            candidate.to_owned()
        } else {
            String::new()
        }
    };
    let state = DownloadDialogState {
        video_id: init.video_id,
        title: init.title,
        channel_name: init.channel_name,
        thumb_url: init.thumb_url,
        source_authorized: init.source_authorized,
        loading_options,
        options_error: None,
        options: init.initial_options,
        selected_idx: 0,
        destination: DestinationKind::Managed,
        external_dir: remembered_dir,
        file_name: default_name,
        validation_error: None,
        picker: None,
        picker_note: None,
        queried_tag: None,
        ffmpeg_available: resolve_trusted_ffmpeg_path().is_some(),
    };
    ctx.data_mut(|d| d.insert_temp(dialog_state_id(), state));
    ctx.request_repaint();
}

/// Close and discard any open Download dialog or confirmation modals (called
/// on browsing-identity switches and private-session transitions).
pub fn clear_download_dialogs(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<DownloadDialogState>(dialog_state_id());
        if let Some(mut page) = d.get_temp::<DownloadsPageState>(page_state_id()) {
            page.cancel_confirm = None;
            page.delete_confirm = None;
            d.insert_temp(page_state_id(), page);
        }
    });
}

fn sanitize_default_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches([' ', '.']);
    if trimmed.is_empty() {
        "video".to_owned()
    } else {
        trimmed.chars().take(120).collect()
    }
}

/// Human-readable byte size using decimal units (matching the approved HTML
/// reference). Never fabricates unknown totals.
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1_000.0;
    const MB: f64 = 1_000_000.0;
    const GB: f64 = 1_000_000_000.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        if b >= 100.0 * MB {
            format!("{:.0} MB", b / MB)
        } else {
            format!("{:.1} MB", b / MB)
        }
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Human-readable transfer speed (`bytes/s`).
pub fn format_speed(bps: f64) -> String {
    if !bps.is_finite() || bps <= 0.0 {
        return String::new();
    }
    format!("{}/s", format_bytes(bps.round() as u64))
}

/// Human-readable ETA duration.
pub fn format_eta(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return String::new();
    }
    let total = secs.ceil() as u64;
    if total >= 3600 {
        let h = total / 3600;
        let m = (total % 3600) / 60;
        if m == 0 {
            format!("{h} hr left")
        } else {
            format!("{h} hr {m} min left")
        }
    } else if total >= 60 {
        let m = total / 60;
        let s = total % 60;
        if s == 0 || m >= 10 {
            format!("{m} min left")
        } else {
            format!("{m} min {s} sec left")
        }
    } else {
        format!("{total} sec left")
    }
}

fn is_active_status(status: &DownloadStatus) -> bool {
    matches!(
        status,
        DownloadStatus::Queued
            | DownloadStatus::Resolving
            | DownloadStatus::Running
            | DownloadStatus::Paused
            | DownloadStatus::Merging
    )
}

fn is_issue_status(status: &DownloadStatus) -> bool {
    matches!(
        status,
        DownloadStatus::Failed { .. } | DownloadStatus::Cancelled
    )
}

fn is_completed_status(status: &DownloadStatus) -> bool {
    matches!(status, DownloadStatus::Completed)
}

fn status_accent_color(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(0xFF, 0x41, 0x64)
    } else {
        Color32::from_rgb(0xAE, 0x3B, 0x56)
    }
}

fn good_color(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(0x74, 0xC6, 0xA1)
    } else {
        Color32::from_rgb(0x1E, 0x7A, 0x53)
    }
}

fn failure_color(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(0xF2, 0x9B, 0x90)
    } else {
        Color32::from_rgb(0xA6, 0x2E, 0x2E)
    }
}

fn paused_bar_color(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(0xA0, 0xA4, 0xAE)
    } else {
        Color32::from_rgb(0x7C, 0x80, 0x8A)
    }
}

fn selected_tint(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(0x35, 0x26, 0x2E)
    } else {
        Color32::from_rgb(0xFF, 0xE7, 0xE9)
    }
}

fn row_hover_tint(ui: &Ui) -> Color32 {
    let hov = ui.visuals().widgets.hovered.bg_fill;
    Color32::from_rgba_unmultiplied(hov.r(), hov.g(), hov.b(), 42)
}

fn spawn_windows_folder_picker() -> Result<FolderPickerHandle, String> {
    #[cfg(windows)]
    {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("yt-rs-folder-picker".to_owned())
            .spawn(move || {
                let res = run_windows_folder_dialog();
                let _ = tx.send(res);
            })
            .map_err(|e| format!("Could not open folder picker: {e}"))?;
        Ok(FolderPickerHandle {
            rx: Arc::new(Mutex::new(Some(rx))),
        })
    }
    #[cfg(not(windows))]
    {
        Err("Native folder picker is only available on Windows.".to_owned())
    }
}

#[cfg(windows)]
fn run_windows_folder_dialog() -> Result<Option<PathBuf>, String> {
    let system_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let ps = system_root
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    let script = concat!(
        "Add-Type -AssemblyName System.Windows.Forms; ",
        "$d = New-Object System.Windows.Forms.FolderBrowserDialog; ",
        "$d.Description = 'Choose download folder'; ",
        "$d.ShowNewFolderButton = $true; ",
        "if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { ",
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; ",
        "Write-Output $d.SelectedPath }"
    );
    let mut cmd = std::process::Command::new(ps);
    cmd.args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script]);
    crate::platform::configure_background_command(&mut cmd);
    let output = cmd
        .output()
        .map_err(|e| format!("Failed to start folder picker: {e}"))?;
    if !output.status.success() {
        return Err("Folder picker exited with an error.".to_owned());
    }
    let path_str = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if path_str.is_empty() {
        Ok(None)
    } else {
        Ok(Some(PathBuf::from(path_str)))
    }
}

/// Draw the Downloads library page for the active device profile.
pub fn draw_downloads_page(
    ui: &mut Ui,
    props: &DownloadsPageProps<'_>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let mut state = ui
        .ctx()
        .data(|d| d.get_temp::<DownloadsPageState>(page_state_id()))
        .unwrap_or_default();

    let running_count = props
        .items
        .iter()
        .filter(|it| matches!(it.status, DownloadStatus::Running))
        .count();
    let completed_count = props
        .items
        .iter()
        .filter(|it| is_completed_status(&it.status))
        .count();
    let paused_count = props
        .items
        .iter()
        .filter(|it| matches!(it.status, DownloadStatus::Paused))
        .count();

    let any_active_motion = props.items.iter().any(|it| {
        matches!(
            it.status,
            DownloadStatus::Running | DownloadStatus::Resolving | DownloadStatus::Merging
        ) && it.total_bytes.is_none()
    });
    if any_active_motion && ui.style().animation_time > 0.0 {
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

    let avail_w = ui.available_width();
    let compact = avail_w < 540.0;
    let medium = avail_w < 780.0;
    let pad_x = if compact {
        12.0
    } else if medium {
        20.0
    } else {
        36.0
    };
    let pad_top = if compact {
        16.0
    } else if medium {
        22.0
    } else {
        28.0
    };

    ScrollArea::vertical()
        .id_salt(("downloads-page-scroll", props.active_profile_id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let content_w = (ui.available_width() - pad_x * 2.0).clamp(240.0, 1280.0);
            let outer_margin = ((ui.available_width() - content_w) * 0.5).max(pad_x);
            ui.add_space(pad_top);
            ui.horizontal(|ui| {
                ui.add_space(outer_margin);
                ui.vertical(|ui| {
                    ui.set_width(content_w);
                    draw_header(
                        ui,
                        compact,
                        running_count,
                        completed_count,
                        paused_count,
                        props.private_mode || props.private_session,
                        acts,
                    );
                    if props.private_mode || props.private_session {
                        ui.add_space(12.0);
                        draw_private_banner(ui);
                    }
                    ui.add_space(20.0);
                    draw_filter_bar(ui, compact, &mut state);
                    ui.add_space(22.0);
                    draw_grouped_list(ui, props, &mut state, compact, medium, thumbs, acts);
                    ui.add_space(40.0);
                });
            });
        });

    draw_cancel_confirm_dialog(ui.ctx(), &mut state, acts);
    draw_delete_confirm_dialog(ui.ctx(), &mut state, acts);

    ui.ctx().data_mut(|d| d.insert_temp(page_state_id(), state));
}

fn draw_header(
    ui: &mut Ui,
    compact: bool,
    running_count: usize,
    completed_count: usize,
    paused_count: usize,
    private_active: bool,
    acts: &mut Vec<UiAction>,
) {
    let muted = ui.visuals().weak_text_color();
    let heading_size = if compact { 24.0 } else { 30.0 };
    let summary_text =
        format!("{running_count} / {MAX_ACTIVE_SLOTS} downloading · {completed_count} completed");

    if compact {
        ui.label(
            RichText::new("Downloads")
                .size(heading_size)
                .strong()
                .color(ui.visuals().text_color()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new("Manage downloads and watch saved videos offline.")
                .size(12.5)
                .color(muted),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(summary_text).size(12.0).color(muted));
            if paused_count > 0 {
                let btn = egui::Button::new(RichText::new("Resume interrupted").size(12.5))
                    .fill(ui.visuals().faint_bg_color)
                    .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                    .corner_radius(CornerRadius::same(7));
                if ui
                    .add_enabled(!private_active, btn)
                    .on_disabled_hover_text("Unavailable during private sessions.")
                    .clicked()
                {
                    acts.push(UiAction::DownloadResumeInterrupted);
                }
            }
        });
    } else {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Downloads")
                        .size(heading_size)
                        .strong()
                        .color(ui.visuals().text_color()),
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new("Manage downloads and watch saved videos offline.")
                        .size(13.0)
                        .color(muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                ui.vertical(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(summary_text).size(13.0).color(muted));
                    });
                    if paused_count > 0 {
                        ui.add_space(8.0);
                        let btn = egui::Button::new(RichText::new("Resume interrupted").size(12.5))
                            .fill(ui.visuals().faint_bg_color)
                            .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                            .corner_radius(CornerRadius::same(7));
                        if ui
                            .add_enabled(!private_active, btn)
                            .on_disabled_hover_text("Unavailable during private sessions.")
                            .clicked()
                        {
                            acts.push(UiAction::DownloadResumeInterrupted);
                        }
                    }
                });
            });
        });
    }
}

fn draw_private_banner(ui: &mut Ui) {
    let warn = ui.visuals().warn_fg_color;
    egui::Frame::NONE
        .fill(ui.visuals().window_fill)
        .stroke(Stroke::new(1.0, warn.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Private session active")
                        .size(13.0)
                        .strong()
                        .color(warn),
                );
                ui.label(
                    RichText::new("New downloads are disabled during private sessions.")
                        .size(12.5)
                        .color(ui.visuals().weak_text_color()),
                );
            });
        });
}

fn draw_filter_bar(ui: &mut Ui, compact: bool, state: &mut DownloadsPageState) {
    let border = ui.visuals().window_stroke.color;
    let accent = status_accent_color(ui);
    let muted = ui.visuals().weak_text_color();

    let draw_tabs = |ui: &mut Ui, state: &mut DownloadsPageState| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for filter in DownloadsFilter::ALL {
                let active = state.filter == filter;
                let pad_x = if compact { 10.0 } else { 14.0 };
                let label = filter.label();
                let font = FontId::proportional(13.5);
                let text_color = if active {
                    ui.visuals().text_color()
                } else {
                    muted
                };
                let galley = ui
                    .painter()
                    .layout_no_wrap(label.to_owned(), font, text_color);
                let desired = vec2(galley.size().x + pad_x * 2.0, 38.0);
                let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    if !active {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius {
                                nw: 8,
                                ne: 8,
                                sw: 0,
                                se: 0,
                            },
                            ui.visuals().widgets.hovered.bg_fill,
                        );
                    }
                }
                ui.painter().galley(
                    pos2(
                        rect.center().x - galley.size().x * 0.5,
                        rect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    text_color,
                );
                if active {
                    let bar = Rect::from_min_max(
                        pos2(rect.left(), rect.bottom() - 2.0),
                        pos2(rect.right(), rect.bottom()),
                    );
                    ui.painter().rect_filled(bar, 0.0, accent);
                }
                resp.widget_info(|| WidgetInfo::selected(Role::Button, true, active, label));
                if resp.clicked() {
                    state.filter = filter;
                }
            }
        });
    };

    let draw_search = |ui: &mut Ui, width: f32, state: &mut DownloadsPageState| {
        egui::Frame::NONE
            .fill(ui.visuals().window_fill)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width((width - 22.0).max(120.0));
                ui.horizontal(|ui| {
                    ui.label(RichText::new("⌕").size(14.0).color(muted));
                    let edit = TextEdit::singleline(&mut state.query)
                        .hint_text("Search downloads")
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .id(Id::unique("downloads-search-input"));
                    ui.add(edit);
                });
            });
    };

    if compact {
        draw_tabs(ui, state);
        ui.add_space(6.0);
        draw_search(ui, ui.available_width(), state);
    } else {
        ui.horizontal(|ui| {
            draw_tabs(ui, state);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                draw_search(ui, 240.0, state);
            });
        });
    }

    let line_y = ui.cursor().top();
    let line_rect = Rect::from_min_max(
        pos2(ui.max_rect().left(), line_y),
        pos2(ui.max_rect().right(), line_y),
    );
    ui.painter().line_segment(
        [line_rect.left_top(), line_rect.right_top()],
        Stroke::new(1.0, border),
    );
}

fn draw_grouped_list(
    ui: &mut Ui,
    props: &DownloadsPageProps<'_>,
    state: &mut DownloadsPageState,
    compact: bool,
    medium: bool,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let q = state.query.trim().to_lowercase();
    let matches_query = |it: &&DownloadItemView| -> bool {
        if q.is_empty() {
            return true;
        }
        it.title.to_lowercase().contains(&q) || it.channel_name.to_lowercase().contains(&q)
    };

    let active_items: Vec<&DownloadItemView> = props
        .items
        .iter()
        .filter(|it| is_active_status(&it.status))
        .filter(matches_query)
        .collect();
    let completed_items: Vec<&DownloadItemView> = props
        .items
        .iter()
        .filter(|it| is_completed_status(&it.status))
        .filter(matches_query)
        .collect();
    let issue_items: Vec<&DownloadItemView> = props
        .items
        .iter()
        .filter(|it| is_issue_status(&it.status))
        .filter(matches_query)
        .collect();

    let mut groups: Vec<(&str, Vec<&DownloadItemView>)> = Vec::new();
    match state.filter {
        DownloadsFilter::All => {
            if !active_items.is_empty() {
                groups.push(("In progress", active_items));
            }
            if !completed_items.is_empty() {
                groups.push(("Downloaded", completed_items));
            }
            if !issue_items.is_empty() {
                groups.push(("Needs attention", issue_items));
            }
        }
        DownloadsFilter::Active => {
            if !active_items.is_empty() {
                groups.push(("In progress", active_items));
            }
        }
        DownloadsFilter::Completed => {
            if !completed_items.is_empty() {
                groups.push(("Downloaded", completed_items));
            }
        }
        DownloadsFilter::Issues => {
            if !issue_items.is_empty() {
                groups.push(("Needs attention", issue_items));
            }
        }
    }

    if groups.is_empty() {
        draw_empty_state(ui, !q.is_empty(), state.filter);
        return;
    }

    let muted = ui.visuals().weak_text_color();
    let border = ui.visuals().window_stroke.color;
    let surface = ui.visuals().window_fill;
    let private_active = props.private_mode || props.private_session;

    for (title, rows) in groups {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .size(15.0)
                    .strong()
                    .color(ui.visuals().text_color()),
            );
            ui.label(
                RichText::new(rows.len().to_string())
                    .size(13.0)
                    .color(muted),
            );
        });
        ui.add_space(10.0);

        egui::Frame::NONE
            .fill(surface)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(13))
            .inner_margin(egui::Margin::ZERO)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (idx, item) in rows.iter().enumerate() {
                    draw_download_row(
                        ui,
                        item,
                        compact,
                        medium,
                        private_active,
                        thumbs,
                        state,
                        acts,
                    );
                    if idx + 1 < rows.len() {
                        let y = ui.cursor().top();
                        ui.painter().line_segment(
                            [
                                pos2(ui.max_rect().left(), y),
                                pos2(ui.max_rect().right(), y),
                            ],
                            Stroke::new(1.0, border),
                        );
                    }
                }
            });
        ui.add_space(if compact { 20.0 } else { 26.0 });
    }
}

fn draw_empty_state(ui: &mut Ui, has_query: bool, filter: DownloadsFilter) {
    let border = ui.visuals().window_stroke.color;
    let muted = ui.visuals().weak_text_color();
    let (heading, subtitle) = if has_query {
        ("No matching downloads", "Try another title or channel.")
    } else if filter == DownloadsFilter::All {
        (
            "No downloads yet",
            "Authorized videos you download will appear here for offline playback.",
        )
    } else {
        (
            "Nothing here yet",
            "Downloads will appear here when their status changes.",
        )
    };

    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 152.0), Sense::hover());
    paint_dashed_rect(ui, rect, 12.0, Stroke::new(1.0, border));

    ui.painter().text(
        pos2(rect.center().x, rect.center().y - 32.0),
        Align2::CENTER_CENTER,
        "↓",
        FontId::proportional(28.0),
        muted,
    );
    ui.painter().text(
        pos2(rect.center().x, rect.center().y + 2.0),
        Align2::CENTER_CENTER,
        heading,
        FontId::proportional(16.0),
        ui.visuals().text_color(),
    );
    ui.painter().text(
        pos2(rect.center().x, rect.center().y + 26.0),
        Align2::CENTER_CENTER,
        subtitle,
        FontId::proportional(13.0),
        muted,
    );
}

fn paint_dashed_rect(ui: &Ui, rect: Rect, radius: f32, stroke: Stroke) {
    let p = ui.painter();
    let dash = 6.0;
    let gap = 5.0;
    let draw_h = |y: f32| {
        let mut x = rect.left() + radius;
        let end = rect.right() - radius;
        while x < end {
            let x2 = (x + dash).min(end);
            p.line_segment([pos2(x, y), pos2(x2, y)], stroke);
            x += dash + gap;
        }
    };
    let draw_v = |x: f32| {
        let mut y = rect.top() + radius;
        let end = rect.bottom() - radius;
        while y < end {
            let y2 = (y + dash).min(end);
            p.line_segment([pos2(x, y), pos2(x, y2)], stroke);
            y += dash + gap;
        }
    };
    draw_h(rect.top());
    draw_h(rect.bottom());
    draw_v(rect.left());
    draw_v(rect.right());
}

#[allow(clippy::too_many_arguments)]
fn draw_download_row(
    ui: &mut Ui,
    item: &DownloadItemView,
    compact: bool,
    medium: bool,
    private_active: bool,
    thumbs: &mut ThumbCache,
    state: &mut DownloadsPageState,
    acts: &mut Vec<UiAction>,
) {
    let thumb_w: f32 = if compact {
        82.0
    } else if medium {
        102.0
    } else {
        128.0
    };
    let thumb_h = (thumb_w * 9.0 / 16.0).round();
    let pad = if compact { 10.0 } else { 14.0 };
    let gap = if compact { 10.0 } else { 15.0 };

    let row_resp = egui::Frame::NONE
        .inner_margin(egui::Margin::same(pad as i8))
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - pad * 2.0).max(160.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                // Thumbnail + quality badge.
                let (thumb_rect, _) =
                    ui.allocate_exact_size(vec2(thumb_w, thumb_h), Sense::hover());
                draw_item_thumb(ui, thumb_rect, item, thumbs);

                // Middle info + right actions.
                if compact {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - thumb_w - gap).max(100.0));
                        draw_item_body(ui, item, compact);
                        ui.add_space(6.0);
                        draw_item_actions(ui, item, medium, private_active, state, acts);
                    });
                } else {
                    let actions_reserve = if medium { 128.0 } else { 164.0 };
                    let body_w = (ui.available_width() - actions_reserve - gap).max(120.0);
                    ui.vertical(|ui| {
                        ui.set_width(body_w);
                        draw_item_body(ui, item, compact);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        draw_item_actions(ui, item, medium, private_active, state, acts);
                    });
                }
            });
        })
        .response;

    if row_resp.hovered() {
        ui.painter()
            .rect_filled(row_resp.rect, 0.0, row_hover_tint(ui));
    }
}

fn draw_item_thumb(ui: &mut Ui, rect: Rect, item: &DownloadItemView, thumbs: &mut ThumbCache) {
    let radius = 8.0;
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(radius as u8),
        ui.visuals().faint_bg_color,
    );
    let has_thumb = !item.thumb_url.trim().is_empty();
    if has_thumb {
        thumbs.paint_cover(ui, rect, &item.thumb_url, radius);
    } else {
        let icon = match item.kind {
            DownloadKind::AudioOnly => "♪",
            DownloadKind::Video => "▶",
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(22.0),
            ui.visuals().weak_text_color(),
        );
    }
    if !item.quality_label.trim().is_empty() {
        let badge_text = item.quality_label.as_str();
        let font = FontId::proportional(10.5);
        let galley = ui
            .painter()
            .layout_no_wrap(badge_text.to_owned(), font, Color32::WHITE);
        let bpad = vec2(5.5, 2.0);
        let bsize = galley.size() + bpad * 2.0;
        let brect = Rect::from_min_size(rect.max - bsize - vec2(5.0, 5.0), bsize);
        ui.painter().rect_filled(
            brect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(0, 0, 0, 188),
        );
        ui.painter()
            .galley(brect.min + bpad, galley, Color32::WHITE);
    }
}

fn draw_item_body(ui: &mut Ui, item: &DownloadItemView, compact: bool) {
    let muted = ui.visuals().weak_text_color();
    let title_size = if compact { 13.5 } else { 15.0 };
    let title_label = if compact {
        egui::Label::new(
            RichText::new(&item.title)
                .size(title_size)
                .strong()
                .color(ui.visuals().text_color()),
        )
        .wrap()
    } else {
        egui::Label::new(
            RichText::new(&item.title)
                .size(title_size)
                .strong()
                .color(ui.visuals().text_color()),
        )
        .truncate()
    };
    ui.add(title_label).on_hover_text(&item.title);

    let dest_label = match (item.destination_kind, &item.status) {
        (DestinationKind::Managed, _) => "Offline in yt-rs",
        (DestinationKind::External, DownloadStatus::Completed) => "Exported files",
        (DestinationKind::External, _) => "Save to files",
    };
    let meta_text = if item.channel_name.trim().is_empty() {
        dest_label.to_owned()
    } else {
        format!("{} · {dest_label}", item.channel_name)
    };
    ui.label(RichText::new(meta_text).size(12.0).color(muted));

    if matches!(
        item.status,
        DownloadStatus::Running
            | DownloadStatus::Resolving
            | DownloadStatus::Paused
            | DownloadStatus::Merging
    ) {
        ui.add_space(6.0);
        draw_progress_bar(ui, item);
        ui.add_space(3.0);
    } else {
        ui.add_space(4.0);
    }

    draw_status_line(ui, item);
}

fn draw_progress_bar(ui: &mut Ui, item: &DownloadItemView) {
    let max_w = ui.available_width().clamp(80.0, 460.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(max_w, 5.0), Sense::hover());
    let track = ui.visuals().faint_bg_color;
    let fill_color = if matches!(item.status, DownloadStatus::Paused) {
        paused_bar_color(ui)
    } else {
        status_accent_color(ui)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(3), track);

    match item.percent() {
        Some(pct) => {
            let frac = (pct / 100.0).clamp(0.0, 1.0) as f32;
            let bar = Rect::from_min_size(rect.min, vec2(rect.width() * frac, rect.height()));
            ui.painter()
                .rect_filled(bar, CornerRadius::same(3), fill_color);
            let label = format!("{:.0}% downloaded", pct.round());
            resp.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &label));
        }
        None => {
            let seg_w = (rect.width() * 0.26).max(24.0);
            let phase = if ui.style().animation_time == 0.0 {
                0.0
            } else {
                let t = ui.ctx().input(|i| i.time) as f32;
                let s = (t / 1.8 * std::f32::consts::PI).sin();
                s.abs()
            };
            let x = rect.left() + (rect.width() - seg_w) * phase;
            let bar = Rect::from_min_size(pos2(x, rect.top()), vec2(seg_w, rect.height()));
            ui.painter()
                .rect_filled(bar, CornerRadius::same(3), fill_color);
            resp.widget_info(|| {
                WidgetInfo::labeled(Role::ProgressIndicator, true, "Progress unknown")
            });
        }
    }
}

fn draw_status_line(ui: &mut Ui, item: &DownloadItemView) {
    let muted = ui.visuals().weak_text_color();
    let ink = ui.visuals().text_color();
    let (status_label, status_color) = match &item.status {
        DownloadStatus::Queued => ("Queued", ink),
        DownloadStatus::Resolving => ("Resolving", ink),
        DownloadStatus::Running => (
            // Transient network feedback: while the engine is waiting for
            // or retrying the connection, that is the honest status — never
            // a claim of being disconnected (no OS-level evidence is used).
            match item.net_phase {
                crate::downloads::DownloadNetPhase::Downloading => "Downloading",
                phase => phase.label(),
            },
            ink,
        ),
        DownloadStatus::Paused => ("Paused", ink),
        DownloadStatus::Merging => ("Processing", ink),
        DownloadStatus::Completed => ("Completed", good_color(ui)),
        DownloadStatus::Failed { .. } => ("Failed", failure_color(ui)),
        DownloadStatus::Cancelled => ("Cancelled", ink),
    };

    let mut parts: Vec<String> = Vec::new();
    match &item.status {
        DownloadStatus::Running => {
            if let Some(pct) = item.percent() {
                parts.push(format!("{:.0}%", pct.round()));
            }
            // While the transfer is waiting for / retrying the connection,
            // the speed and ETA would be misleading — progress is preserved
            // and shown, throughput readouts are not.
            if item.net_phase == crate::downloads::DownloadNetPhase::Downloading {
                if item.speed_bps > 1.0 {
                    parts.push(format_speed(item.speed_bps));
                }
                if let Some(eta) = item.eta_secs {
                    let txt = format_eta(eta);
                    if !txt.is_empty() {
                        parts.push(txt);
                    }
                }
            }
        }
        DownloadStatus::Paused => {
            if let Some(pct) = item.percent() {
                parts.push(format!("{:.0}%", pct.round()));
            }
        }
        _ => {}
    }

    if is_completed_status(&item.status) {
        if let Some(total) = item.total_bytes {
            parts.push(format_bytes(total));
        } else if item.downloaded_bytes > 0 {
            parts.push(format_bytes(item.downloaded_bytes));
        }
    } else if item.downloaded_bytes > 0 {
        if let Some(total) = item.total_bytes {
            parts.push(format!(
                "{} / {}",
                format_bytes(item.downloaded_bytes),
                format_bytes(total)
            ));
        } else {
            parts.push(format_bytes(item.downloaded_bytes));
        }
    } else if let Some(total) = item.total_bytes
        && matches!(
            item.status,
            DownloadStatus::Queued | DownloadStatus::Resolving
        )
    {
        parts.push(format_bytes(total));
    }

    if let DownloadStatus::Failed { kind, detail, .. } = &item.status {
        let msg = if !detail.trim().is_empty() {
            detail.as_str()
        } else if let Some(err) = item.error_detail.as_deref() {
            err
        } else {
            kind.label()
        };
        parts.push(msg.to_owned());
    }

    if let Some(note) = item.merge_note.as_deref()
        && !note.trim().is_empty()
    {
        parts.push(note.to_owned());
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if is_completed_status(&item.status) {
            ui.label(RichText::new("✓").size(12.0).color(good_color(ui)));
        }
        ui.label(
            RichText::new(status_label)
                .size(12.0)
                .strong()
                .color(status_color),
        );
        if !parts.is_empty() {
            ui.label(
                RichText::new(format!("· {}", parts.join(" · ")))
                    .size(12.0)
                    .color(muted),
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_item_actions(
    ui: &mut Ui,
    item: &DownloadItemView,
    medium: bool,
    private_active: bool,
    state: &mut DownloadsPageState,
    acts: &mut Vec<UiAction>,
) {
    let id = item.id;
    let primary_btn = |ui: &mut Ui, label: &str, icon: &str, enabled: bool| -> bool {
        let text = if medium {
            icon.to_owned()
        } else {
            format!("{icon} {label}")
        };
        let btn = egui::Button::new(RichText::new(text).size(12.5))
            .fill(ui.visuals().faint_bg_color)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(34.0, 32.0));
        let resp = ui.add_enabled(enabled, btn);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
        resp.on_hover_text(label).clicked()
    };
    let icon_btn = |ui: &mut Ui, label: &str, icon: &str, danger: bool| -> bool {
        let color = if danger {
            failure_color(ui)
        } else {
            ui.visuals().weak_text_color()
        };
        let btn = egui::Button::new(RichText::new(icon).size(14.0).color(color))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(32.0, 32.0));
        let resp = ui.add(btn);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        resp.on_hover_text(label).clicked()
    };

    match &item.status {
        DownloadStatus::Running | DownloadStatus::Queued | DownloadStatus::Resolving => {
            if icon_btn(ui, "Cancel", "✕", true) {
                state.cancel_confirm = Some((id, item.title.clone()));
            }
            if !matches!(item.status, DownloadStatus::Resolving)
                && icon_btn(ui, "Pause", "⏸", false)
            {
                acts.push(UiAction::DownloadPause(id));
            }
        }
        DownloadStatus::Merging => {
            if icon_btn(ui, "Cancel", "✕", true) {
                state.cancel_confirm = Some((id, item.title.clone()));
            }
        }
        DownloadStatus::Paused => {
            if icon_btn(ui, "Cancel", "✕", true) {
                state.cancel_confirm = Some((id, item.title.clone()));
            }
            if primary_btn(ui, "Resume", "▶", !private_active) {
                acts.push(UiAction::DownloadResume(id));
            }
        }
        DownloadStatus::Completed => {
            if icon_btn(ui, "Remove", "🗑", true) {
                let is_managed = item.destination_kind == DestinationKind::Managed;
                state.delete_confirm = Some(DeleteConfirmState {
                    id,
                    title: item.title.clone(),
                    remove_files: is_managed,
                    is_managed,
                });
            }
            if primary_btn(ui, "Play", "▶", true) {
                acts.push(UiAction::DownloadPlay(id));
            }
        }
        DownloadStatus::Failed { retryable, .. } => {
            if icon_btn(ui, "Remove", "🗑", true) {
                let is_managed = item.destination_kind == DestinationKind::Managed;
                state.delete_confirm = Some(DeleteConfirmState {
                    id,
                    title: item.title.clone(),
                    remove_files: is_managed,
                    is_managed,
                });
            }
            if *retryable && primary_btn(ui, "Retry", "↻", !private_active) {
                acts.push(UiAction::DownloadRetry(id));
            }
        }
        DownloadStatus::Cancelled => {
            if icon_btn(ui, "Remove", "🗑", true) {
                let is_managed = item.destination_kind == DestinationKind::Managed;
                state.delete_confirm = Some(DeleteConfirmState {
                    id,
                    title: item.title.clone(),
                    remove_files: is_managed,
                    is_managed,
                });
            }
            if primary_btn(ui, "Retry", "↻", !private_active) {
                acts.push(UiAction::DownloadRetry(id));
            }
        }
    }
}

fn draw_cancel_confirm_dialog(
    ctx: &egui::Context,
    state: &mut DownloadsPageState,
    acts: &mut Vec<UiAction>,
) {
    let Some((id, title)) = state.cancel_confirm.clone() else {
        return;
    };
    let screen = ctx.content_rect();
    let mut keep = false;
    let mut confirm = false;

    egui::Area::new(Id::unique("download-cancel-backdrop"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(140));
            if resp.clicked() {
                keep = true;
            }
        });

    egui::Area::new(Id::unique("download-cancel-card"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let dlg_w = (screen.width() - 32.0).clamp(260.0, 420.0);
            ui.set_width(dlg_w);
            egui::Frame::NONE
                .fill(ui.visuals().window_fill)
                .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                .corner_radius(CornerRadius::same(14))
                .shadow(Shadow {
                    offset: [0, 18],
                    blur: 48,
                    spread: 0,
                    color: Color32::from_black_alpha(120),
                })
                .inner_margin(egui::Margin::same(22))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Cancel download?")
                            .size(20.0)
                            .strong()
                            .color(ui.visuals().text_color()),
                    );
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(&title)
                            .size(13.5)
                            .strong()
                            .color(ui.visuals().text_color()),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Incomplete files will be discarded.")
                            .size(13.0)
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(18.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let warn_btn = egui::Button::new(
                            RichText::new("Cancel download").color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(0xA6, 0x43, 0x4B))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(vec2(0.0, 34.0));
                        if ui.add(warn_btn).clicked() {
                            confirm = true;
                        }
                        let keep_btn = egui::Button::new("Keep downloading")
                            .fill(ui.visuals().faint_bg_color)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(vec2(0.0, 34.0));
                        if ui.add(keep_btn).clicked() {
                            keep = true;
                        }
                    });
                });
        });

    if confirm {
        acts.push(UiAction::DownloadCancel(id));
        state.cancel_confirm = None;
    } else if keep || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.cancel_confirm = None;
    }
}

fn draw_delete_confirm_dialog(
    ctx: &egui::Context,
    state: &mut DownloadsPageState,
    acts: &mut Vec<UiAction>,
) {
    let Some(mut dlg) = state.delete_confirm.clone() else {
        return;
    };
    let screen = ctx.content_rect();
    let mut cancel = false;
    let mut confirm = false;

    egui::Area::new(Id::unique("download-delete-backdrop"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(140));
            if resp.clicked() {
                cancel = true;
            }
        });

    egui::Area::new(Id::unique("download-delete-card"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let dlg_w = (screen.width() - 32.0).clamp(260.0, 440.0);
            ui.set_width(dlg_w);
            egui::Frame::NONE
                .fill(ui.visuals().window_fill)
                .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                .corner_radius(CornerRadius::same(14))
                .shadow(Shadow {
                    offset: [0, 18],
                    blur: 48,
                    spread: 0,
                    color: Color32::from_black_alpha(120),
                })
                .inner_margin(egui::Margin::same(22))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Remove download?")
                            .size(20.0)
                            .strong()
                            .color(ui.visuals().text_color()),
                    );
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(&dlg.title)
                            .size(13.5)
                            .color(ui.visuals().text_color()),
                    );
                    ui.add_space(12.0);
                    egui::Frame::NONE
                        .fill(ui.visuals().faint_bg_color)
                        .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(egui::Margin::same(11))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.checkbox(&mut dlg.remove_files, "Also delete saved files");
                            let hint = if dlg.is_managed {
                                "Uncheck to remove only the download record."
                            } else {
                                "External files are kept unless you check this box."
                            };
                            ui.label(
                                RichText::new(hint)
                                    .size(12.0)
                                    .color(ui.visuals().weak_text_color()),
                            );
                        });
                    ui.add_space(18.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let rm_btn =
                            egui::Button::new(RichText::new("Remove").color(Color32::WHITE))
                                .fill(Color32::from_rgb(0xA6, 0x43, 0x4B))
                                .corner_radius(CornerRadius::same(8))
                                .min_size(vec2(0.0, 34.0));
                        if ui.add(rm_btn).clicked() {
                            confirm = true;
                        }
                        let c_btn = egui::Button::new("Cancel")
                            .fill(ui.visuals().faint_bg_color)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(vec2(0.0, 34.0));
                        if ui.add(c_btn).clicked() {
                            cancel = true;
                        }
                    });
                });
        });

    if confirm {
        acts.push(UiAction::DownloadDelete {
            download_id: dlg.id,
            remove_files: dlg.remove_files,
        });
        state.delete_confirm = None;
    } else if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.delete_confirm = None;
    } else {
        state.delete_confirm = Some(dlg);
    }
}

/// Draw the Download dialog when open. Consumes backend-resolved quality
/// options from `last_options` (when queried asynchronously) and enforces both
/// private-session and explicit source-authorization gates.
pub fn draw_download_dialog(
    ctx: &egui::Context,
    private_session: bool,
    options_request_tag: u64,
    last_options: Option<&DownloadOptionsEntry>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    if private_session {
        ctx.data_mut(|d| d.remove::<DownloadDialogState>(dialog_state_id()));
        return;
    }
    let Some(mut dlg) = ctx.data(|d| d.get_temp::<DownloadDialogState>(dialog_state_id())) else {
        return;
    };

    // Issue async options query once if needed and authorized.
    if dlg.loading_options && dlg.queried_tag.is_none() && dlg.options.is_empty() {
        dlg.queried_tag = Some(options_request_tag.wrapping_add(1));
        acts.push(UiAction::DownloadQueryOptions {
            video_id: dlg.video_id.clone(),
        });
    }

    // Consume matching backend options response.
    if dlg.loading_options
        && let Some((tag, video_id, result)) = last_options
        && video_id == &dlg.video_id
        && dlg.queried_tag.is_none_or(|expected| *tag >= expected)
    {
        dlg.loading_options = false;
        match result {
            Ok(opts) => {
                dlg.options = opts.clone();
                dlg.selected_idx = 0;
                dlg.options_error = None;
            }
            Err(err) => {
                dlg.options_error = Some(err.clone());
            }
        }
    }

    // Poll native folder picker result without blocking the UI thread.
    if let Some(picker) = dlg.picker.clone() {
        if let Some(res) = picker.poll() {
            dlg.picker = None;
            match res {
                Ok(Some(path)) => {
                    dlg.external_dir = path.to_string_lossy().to_string();
                    dlg.picker_note = None;
                    dlg.validation_error = None;
                }
                Ok(None) => {
                    dlg.picker_note = None;
                }
                Err(err) => {
                    dlg.picker_note = Some(err);
                }
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }

    let screen = ctx.content_rect();
    let mut close = false;
    let mut submit = false;
    let authorized = is_download_source_authorized(dlg.source_authorized);
    let selected_opt = dlg.options.get(dlg.selected_idx).cloned();
    let is_audio_only = selected_opt
        .as_ref()
        .is_some_and(|o| matches!(o.choice, DownloadQualityChoice::AudioOnly { .. }));

    egui::Area::new(Id::unique("download-dialog-backdrop"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(145));
            if resp.clicked() {
                close = true;
            }
        });

    egui::Area::new(Id::unique("download-dialog-card"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let dlg_w = (screen.width() - 30.0).clamp(280.0, 458.0);
            ui.set_width(dlg_w);
            egui::Frame::NONE
                .fill(ui.visuals().window_fill)
                .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                .corner_radius(CornerRadius::same(16))
                .shadow(Shadow {
                    offset: [0, 22],
                    blur: 60,
                    spread: 0,
                    color: Color32::from_black_alpha(140),
                })
                .inner_margin(egui::Margin::same(22))
                .show(ui, |ui| {
                    let muted = ui.visuals().weak_text_color();
                    let border = ui.visuals().window_stroke.color;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Download video")
                                .size(21.0)
                                .strong()
                                .color(ui.visuals().text_color()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let x_btn =
                                egui::Button::new(RichText::new("✕").size(15.0).color(muted))
                                .fill(Color32::TRANSPARENT)
                                .corner_radius(CornerRadius::same(7))
                                .min_size(vec2(30.0, 30.0));
                            if ui.add(x_btn).on_hover_text("Close").clicked() {
                                close = true;
                            }
                        });
                    });

                    ui.add_space(12.0);
                    // Preview row.
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let (trect, _) = ui.allocate_exact_size(vec2(104.0, 58.0), Sense::hover());
                        ui.painter().rect_filled(
                            trect,
                            CornerRadius::same(8),
                            ui.visuals().faint_bg_color,
                        );
                        if !dlg.thumb_url.trim().is_empty() {
                            thumbs.paint_cover(ui, trect, &dlg.thumb_url, 8.0);
                        } else {
                            ui.painter().text(
                                trect.center(),
                                Align2::CENTER_CENTER,
                                "▶",
                                FontId::proportional(20.0),
                                muted,
                            );
                        }
                        ui.vertical(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&dlg.title)
                                        .size(14.0)
                                        .strong()
                                        .color(ui.visuals().text_color()),
                                )
                                .truncate(),
                            );
                            if !dlg.channel_name.trim().is_empty() {
                                ui.label(RichText::new(&dlg.channel_name).size(12.0).color(muted));
                            }
                        });
                    });

                    ui.add_space(12.0);
                    ui.painter().line_segment(
                        [
                            pos2(ui.max_rect().left(), ui.cursor().top()),
                            pos2(ui.max_rect().right(), ui.cursor().top()),
                        ],
                        Stroke::new(1.0, border),
                    );
                    ui.add_space(14.0);

                    // Quality selector (strictly from backend).
                    ui.label(
                        RichText::new("Quality")
                            .size(13.0)
                            .strong()
                            .color(ui.visuals().text_color()),
                    );
                    ui.add_space(6.0);
                    if dlg.loading_options {
                        ui.label(
                            RichText::new("Loading available qualities…")
                                .size(13.0)
                                .color(muted),
                        );
                    } else if let Some(err) = dlg.options_error.as_deref() {
                        ui.label(RichText::new(err).size(12.5).color(failure_color(ui)));
                    } else if dlg.options.is_empty() {
                        ui.label(
                            RichText::new(if authorized {
                                "No downloadable formats are available for this video."
                            } else {
                                "Qualities are unavailable until download authorization is verified."
                            })
                            .size(12.5)
                            .color(muted),
                        );
                    } else {
                        let format_opt = |opt: &DownloadQualityOption| -> String {
                            match opt.estimated_size {
                                Some(sz) => format!("{} · {}", opt.label, format_bytes(sz)),
                                None => opt.label.clone(),
                            }
                        };
                        let current_label = dlg
                            .options
                            .get(dlg.selected_idx)
                            .map(format_opt)
                            .unwrap_or_default();
                        egui::ComboBox::from_id_salt("download-quality-select")
                            .width(ui.available_width())
                            .selected_text(current_label)
                            .show_ui(ui, |ui| {
                                for (i, opt) in dlg.options.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut dlg.selected_idx,
                                        i,
                                        format_opt(opt),
                                    );
                                }
                            });
                    }

                    ui.add_space(16.0);
                    // Destination radios.
                    ui.label(
                        RichText::new("Save to")
                            .size(13.0)
                            .strong()
                            .color(ui.visuals().text_color()),
                    );
                    ui.add_space(6.0);
                    egui::Frame::NONE
                        .fill(ui.visuals().window_fill)
                        .stroke(Stroke::new(1.0, border))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(egui::Margin::ZERO)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let managed_active = dlg.destination == DestinationKind::Managed;
                            draw_destination_choice(
                                ui,
                                managed_active,
                                "Offline in yt-rs",
                                "Stored in this device profile. Play without an internet connection.",
                                || {
                                    dlg.destination = DestinationKind::Managed;
                                    dlg.validation_error = None;
                                },
                            );
                            ui.painter().line_segment(
                                [
                                    pos2(ui.max_rect().left(), ui.cursor().top()),
                                    pos2(ui.max_rect().right(), ui.cursor().top()),
                                ],
                                Stroke::new(1.0, border),
                            );
                            let external_active = dlg.destination == DestinationKind::External;
                            draw_destination_choice(
                                ui,
                                external_active,
                                "Save as files",
                                "Export to a folder you choose.",
                                || {
                                    dlg.destination = DestinationKind::External;
                                    dlg.validation_error = None;
                                },
                            );
                        });

                    if dlg.destination == DestinationKind::External {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("Folder")
                                .size(13.0)
                                .strong()
                                .color(ui.visuals().text_color()),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let browse_w = 82.0;
                            let input_w = (ui.available_width() - browse_w - 8.0).max(100.0);
                            ui.add(
                                TextEdit::singleline(&mut dlg.external_dir)
                                    .hint_text("Choose an absolute folder path")
                                    .desired_width(input_w),
                            );
                            let picking = dlg.picker.is_some();
                            let browse_btn = egui::Button::new(if picking {
                                "Opening…"
                            } else {
                                "Browse"
                            })
                            .fill(ui.visuals().faint_bg_color)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(vec2(browse_w, 32.0));
                            if ui.add_enabled(!picking, browse_btn).clicked() {
                                match spawn_windows_folder_picker() {
                                    Ok(handle) => {
                                        dlg.picker = Some(handle);
                                        dlg.picker_note = None;
                                    }
                                    Err(err) => {
                                        dlg.picker_note = Some(err);
                                    }
                                }
                            }
                        });
                        if let Some(note) = dlg.picker_note.as_deref() {
                            ui.add_space(4.0);
                            ui.label(RichText::new(note).size(12.0).color(muted));
                        }
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("File name")
                                .size(13.0)
                                .strong()
                                .color(ui.visuals().text_color()),
                        );
                        ui.add_space(6.0);
                        ui.add(
                            TextEdit::singleline(&mut dlg.file_name)
                                .hint_text("File name (without extension)")
                                .desired_width(ui.available_width()),
                        );
                        if !is_audio_only {
                            ui.add_space(10.0);
                            let ffmpeg_note = if dlg.ffmpeg_available {
                                "FFmpeg detected: compatible video and audio tracks will be merged with stream copy."
                            } else {
                                "FFmpeg not detected: video and audio tracks will be saved as separate files."
                            };
                            ui.label(RichText::new(ffmpeg_note).size(12.0).color(muted));
                        }
                    }

                    if !authorized {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(DOWNLOAD_AUTH_BLOCKER_NOTE)
                                .size(12.0)
                                .color(ui.visuals().warn_fg_color),
                        );
                    }
                    if let Some(err) = dlg.validation_error.as_deref() {
                        ui.add_space(8.0);
                        ui.label(RichText::new(err).size(12.0).color(failure_color(ui)));
                    }

                    ui.add_space(18.0);
                    let can_enqueue = authorized && !dlg.loading_options && selected_opt.is_some();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let primary_fill = if can_enqueue {
                            ui.visuals().text_color()
                        } else {
                            ui.visuals().faint_bg_color
                        };
                        let primary_fg = if can_enqueue {
                            ui.visuals().window_fill
                        } else {
                            muted
                        };
                        let enqueue_btn = egui::Button::new(
                            RichText::new("Download").strong().color(primary_fg),
                        )
                        .fill(primary_fill)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(vec2(96.0, 36.0));
                        let resp = ui.add_enabled(can_enqueue, enqueue_btn);
                        let resp = if !authorized {
                            resp.on_disabled_hover_text(DOWNLOAD_AUTH_BLOCKER_NOTE)
                        } else {
                            resp
                        };
                        if resp.clicked() {
                            submit = true;
                        }
                        let cancel_btn = egui::Button::new("Cancel")
                            .fill(ui.visuals().faint_bg_color)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(vec2(82.0, 36.0));
                        if ui.add(cancel_btn).clicked() {
                            close = true;
                        }
                    });
                });
        });

    if submit
        && authorized
        && let Some(opt) = selected_opt
    {
        match build_destination(&dlg) {
            Ok(destination) => {
                acts.push(UiAction::DownloadEnqueue {
                    request: DownloadRequest {
                        video_id: dlg.video_id.clone(),
                        title: dlg.title.clone(),
                        channel_name: dlg.channel_name.clone(),
                        thumb_url: dlg.thumb_url.clone(),
                        quality: opt.choice,
                        destination,
                    },
                });
                close = true;
            }
            Err(msg) => {
                dlg.validation_error = Some(msg);
            }
        }
    }

    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<DownloadDialogState>(dialog_state_id()));
    } else {
        ctx.data_mut(|d| d.insert_temp(dialog_state_id(), dlg));
    }
}

fn build_destination(dlg: &DownloadDialogState) -> Result<DownloadDestination, String> {
    match dlg.destination {
        DestinationKind::Managed => Ok(DownloadDestination::Managed),
        DestinationKind::External => {
            let dir = PathBuf::from(dlg.external_dir.trim());
            if dlg.external_dir.trim().is_empty() || !dir.is_absolute() {
                return Err("Choose a valid absolute destination folder.".to_owned());
            }
            let name = dlg.file_name.trim().to_owned();
            if name.is_empty() {
                return Err("Enter a file name.".to_owned());
            }
            Ok(DownloadDestination::External {
                directory: dir,
                file_name: name,
            })
        }
    }
}

fn draw_destination_choice(
    ui: &mut Ui,
    selected: bool,
    title: &str,
    desc: &str,
    on_select: impl FnOnce(),
) {
    let fill = if selected {
        selected_tint(ui)
    } else {
        Color32::TRANSPARENT
    };
    let mut picked = false;
    let resp = egui::Frame::NONE
        .fill(fill)
        .inner_margin(egui::Margin::same(11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut active = selected;
            ui.horizontal(|ui| {
                picked |= ui.radio_value(&mut active, true, "").clicked();
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(title)
                            .size(13.0)
                            .strong()
                            .color(ui.visuals().text_color()),
                    );
                    ui.label(
                        RichText::new(desc)
                            .size(12.0)
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            });
        })
        .response;
    let click = ui.interact(resp.rect, ui.make_persistent_id(title), Sense::click());
    if click.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if picked || click.clicked() {
        on_select();
    }
}

/// Show the latest download manager backend notice as a transient bottom toast.
pub fn draw_download_notice_toast(ctx: &egui::Context, last_notice: Option<&(String, Instant)>) {
    let Some((msg, at)) = last_notice else {
        return;
    };
    let elapsed = at.elapsed();
    if elapsed >= Duration::from_secs(5) {
        return;
    }
    ctx.request_repaint_after(Duration::from_millis(250));
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("download-notice-toast"))
        .order(Order::Tooltip)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
        .show(ctx, |ui| {
            let max_w = (screen.width() - 48.0).clamp(180.0, 520.0);
            egui::Frame::NONE
                .fill(ui.visuals().window_fill)
                .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                .corner_radius(CornerRadius::same(9))
                .shadow(Shadow {
                    offset: [0, 8],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_black_alpha(96),
                })
                .inner_margin(egui::Margin::symmetric(16, 10))
                .show(ui, |ui| {
                    ui.set_max_width(max_w);
                    ui.label(
                        RichText::new(msg)
                            .size(13.0)
                            .color(ui.visuals().text_color()),
                    );
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{DynamicRange, MediaFormat, PlayerStreams};
    use crate::downloads::{DownloadFailureKind, download_options};
    use crate::storage::global::Scheme;
    use crate::ui::design;
    use eframe::egui::Pos2;

    fn test_thumbs() -> (tokio::runtime::Runtime, ThumbCache) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let cache = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        (rt, cache)
    }

    fn make_item(
        id: DownloadId,
        profile_id: i64,
        title: &str,
        status: DownloadStatus,
    ) -> DownloadItemView {
        DownloadItemView {
            id,
            profile_id,
            video_id: format!("vid_{id:07}"),
            title: title.to_owned(),
            channel_name: "Test Channel".to_owned(),
            thumb_url: String::new(),
            kind: DownloadKind::Video,
            status,
            net_phase: crate::downloads::DownloadNetPhase::Downloading,
            quality_label: "1080p60".to_owned(),
            destination_kind: DestinationKind::Managed,
            downloaded_bytes: 50_000_000,
            total_bytes: Some(100_000_000),
            speed_bps: 2_500_000.0,
            eta_secs: Some(20.0),
            created_at: 100,
            updated_at: 100,
            error_detail: None,
            merge_note: None,
            local_paths: Vec::new(),
        }
    }

    fn collect_texts(out: &egui::FullOutput) -> Vec<String> {
        let mut texts = Vec::new();
        for shape in &out.shapes {
            if let egui::Shape::Text(t) = &shape.shape {
                texts.push(t.galley.job.text.clone());
            }
        }
        texts
    }

    fn node_center(out: &egui::FullOutput, label: &str) -> Option<(Pos2, bool)> {
        out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes.iter().find_map(|(_, n)| {
                (n.label() == Some(label)).then_some(n.bounds()?).map(|b| {
                    (
                        pos2(
                            (b.x0 as f32 + b.x1 as f32) * 0.5,
                            (b.y0 as f32 + b.y1 as f32) * 0.5,
                        ),
                        n.is_disabled(),
                    )
                })
            })
        })
    }

    fn node_center_last(out: &egui::FullOutput, label: &str) -> Option<(Pos2, bool)> {
        out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes.iter().rev().find_map(|(_, n)| {
                (n.label() == Some(label)).then_some(n.bounds()?).map(|b| {
                    (
                        pos2(
                            (b.x0 as f32 + b.x1 as f32) * 0.5,
                            (b.y0 as f32 + b.y1 as f32) * 0.5,
                        ),
                        n.is_disabled(),
                    )
                })
            })
        })
    }

    fn run_page(
        ctx: &egui::Context,
        props: &DownloadsPageProps<'_>,
        thumbs: &mut ThumbCache,
        events: Vec<egui::Event>,
        acts: &mut Vec<UiAction>,
    ) -> egui::FullOutput {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1600.0))),
                events,
                ..Default::default()
            },
            |ui| {
                draw_downloads_page(ui, props, thumbs, acts);
            },
        );
        out.textures_delta.clear();
        out
    }

    fn click_events(pos: Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    /// Press half of a realistic (multi-frame) click: pointer moves to the
    /// widget and the button goes down this frame.
    fn press_events(pos: Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    /// Release half: the button goes up a frame later, at the same spot.
    fn release_events(pos: Pos2) -> Vec<egui::Event> {
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    /// Click a widget across frames the way a real user does (press, hold,
    /// release in later frames) and settle one extra frame (centered
    /// `egui::Area`s need it to report final AccessKit bounds). Returns the
    /// settled frame's output.
    fn click_across_frames(
        ctx: &egui::Context,
        props: &DownloadsPageProps<'_>,
        thumbs: &mut ThumbCache,
        pos: Pos2,
        acts: &mut Vec<UiAction>,
    ) -> egui::FullOutput {
        let _ = run_page(ctx, props, thumbs, press_events(pos), acts);
        let _ = run_page(ctx, props, thumbs, release_events(pos), acts);
        run_page(ctx, props, thumbs, Vec::new(), acts)
    }

    // ---- D3: delete confirmation reliability (realistic cross-frame
    // clicks) ------------------------------------------

    #[test]
    fn delete_confirmation_cancel_leaves_everything_unchanged() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        let items = vec![make_item(5, 1, "Managed One", DownloadStatus::Completed)];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &items,
            private_session: false,
        };
        let mut acts = Vec::new();
        // Open the delete confirmation with a cross-frame click.
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let (rm_pos, disabled) = node_center(&out, "Remove").expect("Remove missing");
        assert!(!disabled);
        let out = click_across_frames(&ctx, &props, &mut thumbs, rm_pos, &mut acts);
        assert!(acts.is_empty());
        let (_cancel_pos, _) = node_center(&out, "Cancel").expect("dialog Cancel missing");
        // The checkbox is visible with the record/files distinction.
        let (cb_pos, cb_disabled) =
            node_center(&out, "Also delete saved files").expect("checkbox missing");
        assert!(!cb_disabled);

        // Cancelling with a cross-frame click dispatches nothing and closes
        // the dialog.
        let out = click_across_frames(&ctx, &props, &mut thumbs, cb_pos, &mut acts);
        assert!(acts.is_empty(), "toggling must not delete yet: {acts:?}");
        let (cancel_pos, _) = node_center(&out, "Cancel").expect("dialog Cancel missing");
        let _ = click_across_frames(&ctx, &props, &mut thumbs, cancel_pos, &mut acts);
        assert!(
            acts.is_empty(),
            "cancel must leave everything unchanged: {acts:?}"
        );
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        assert!(
            node_center(&out, "Also delete saved files").is_none(),
            "the dialog must be closed after cancel"
        );
        // The row is still there with its actions available.
        assert!(node_center(&out, "Remove").is_some());
        assert_eq!(acts, Vec::<UiAction>::new());
    }

    #[test]
    fn delete_confirmation_checkbox_toggles_with_cross_frame_clicks() {
        // Managed default: files ARE deleted (checkbox pre-checked); a
        // realistic uncheck then confirm dispatches remove_files = false.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        let items = vec![make_item(7, 1, "Managed Two", DownloadStatus::Completed)];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &items,
            private_session: false,
        };
        let mut acts = Vec::new();
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let (rm_pos, _) = node_center(&out, "Remove").expect("Remove missing");
        let out = click_across_frames(&ctx, &props, &mut thumbs, rm_pos, &mut acts);
        let (cb_pos, _) = node_center(&out, "Also delete saved files").expect("checkbox missing");
        let out = click_across_frames(&ctx, &props, &mut thumbs, cb_pos, &mut acts);
        assert!(acts.is_empty());
        let (confirm_pos, _) = node_center_last(&out, "Remove").expect("confirm Remove missing");
        let _ = click_across_frames(&ctx, &props, &mut thumbs, confirm_pos, &mut acts);
        assert_eq!(
            acts,
            vec![UiAction::DownloadDelete {
                download_id: 7,
                remove_files: false,
            }],
            "unchecking must dispatch a record-only removal"
        );
    }

    #[test]
    fn external_delete_confirmation_requires_explicit_check() {
        // External default: files are KEPT (checkbox starts unchecked); the
        // user must explicitly check it to delete the exported files.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        let mut ext = make_item(4, 1, "External Two", DownloadStatus::Completed);
        ext.destination_kind = DestinationKind::External;
        let items = vec![ext];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &items,
            private_session: false,
        };
        let mut acts = Vec::new();
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let (rm_pos, _) = node_center(&out, "Remove").expect("Remove missing");
        let out = click_across_frames(&ctx, &props, &mut thumbs, rm_pos, &mut acts);
        assert!(
            node_center(&out, "Also delete saved files").is_some(),
            "the checkbox must be visible"
        );
        // First confirm without checking: record-only removal (files kept).
        let (confirm_pos, _) = node_center_last(&out, "Remove").expect("confirm Remove missing");
        let _ = click_across_frames(&ctx, &props, &mut thumbs, confirm_pos, &mut acts);
        assert_eq!(
            acts,
            vec![UiAction::DownloadDelete {
                download_id: 4,
                remove_files: false,
            }],
            "external default must keep the files"
        );
        acts.clear();
        // Second round: explicitly check the box, then confirm.
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let (rm_pos, _) = node_center(&out, "Remove").expect("Remove missing");
        let out = click_across_frames(&ctx, &props, &mut thumbs, rm_pos, &mut acts);
        let (cb_pos, _) = node_center(&out, "Also delete saved files").expect("checkbox missing");
        let out = click_across_frames(&ctx, &props, &mut thumbs, cb_pos, &mut acts);
        let (confirm_pos, _) = node_center_last(&out, "Remove").expect("confirm Remove missing");
        let _ = click_across_frames(&ctx, &props, &mut thumbs, confirm_pos, &mut acts);
        assert_eq!(
            acts,
            vec![UiAction::DownloadDelete {
                download_id: 4,
                remove_files: true,
            }],
            "an explicit check must delete the files"
        );
    }

    fn sample_streams() -> PlayerStreams {
        PlayerStreams {
            video_id: "dQw4w9WgXcQ".to_owned(),
            title: "Original Footage".to_owned(),
            author: "Personal".to_owned(),
            is_live: false,
            is_active_live: false,
            is_upcoming: false,
            is_live_dvr_enabled: false,
            videos: vec![MediaFormat {
                itag: 248,
                is_video: true,
                codec: "vp9".to_owned(),
                width: 1920,
                height: 1080,
                quality_tier: 1080,
                fps: 60,
                bitrate: 4_000_000,
                content_length: Some(80_000_000),
                dynamic_range: DynamicRange::Sdr,
                bit_depth: 8,
                audio_lang: None,
                audio_label: None,
                is_default_audio: false,
                url: "https://example.invalid/v".to_owned(),
            }],
            audios: vec![MediaFormat {
                itag: 251,
                is_video: false,
                codec: "opus".to_owned(),
                width: 0,
                height: 0,
                quality_tier: 0,
                fps: 0,
                bitrate: 128_000,
                content_length: None,
                dynamic_range: DynamicRange::Sdr,
                bit_depth: 16,
                audio_lang: Some("en".to_owned()),
                audio_label: Some("English".to_owned()),
                is_default_audio: true,
                url: "https://example.invalid/a".to_owned(),
            }],
            hls_manifest_url: None,
            captions: Vec::new(),
            translation_languages: Vec::new(),
            playback_ua: crate::api::VISIONOS_UA.to_owned(),
        }
    }

    #[test]
    fn renders_all_eight_states_filters_search_and_empty_states() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        let items = vec![
            make_item(1, 1, "Queued Clip", DownloadStatus::Queued),
            make_item(2, 1, "Resolving Clip", DownloadStatus::Resolving),
            make_item(3, 1, "Running Clip", DownloadStatus::Running),
            make_item(4, 1, "Paused Clip", DownloadStatus::Paused),
            make_item(5, 1, "Merging Clip", DownloadStatus::Merging),
            make_item(6, 1, "Completed Clip", DownloadStatus::Completed),
            make_item(
                7,
                1,
                "Failed Clip",
                DownloadStatus::Failed {
                    kind: DownloadFailureKind::Network,
                    detail: "Connection lost".to_owned(),
                    retryable: true,
                },
            ),
            make_item(8, 1, "Cancelled Clip", DownloadStatus::Cancelled),
        ];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &items,
            private_session: false,
        };
        let mut acts = Vec::new();
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let texts = collect_texts(&out);
        for needle in [
            "Queued",
            "Resolving",
            "Downloading",
            "Paused",
            "Processing",
            "Completed",
            "Failed",
            "Cancelled",
            "Connection lost",
            "Resume interrupted",
        ] {
            assert!(
                texts.iter().any(|t| t.contains(needle)),
                "missing state text {needle:?} in {texts:?}"
            );
        }

        // Filter to Completed.
        let (tab_pos, _) = node_center(&out, "Completed").expect("Completed tab missing");
        let _ = run_page(&ctx, &props, &mut thumbs, click_events(tab_pos), &mut acts);
        let out_c = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let tc = collect_texts(&out_c);
        assert!(tc.iter().any(|t| t.contains("Completed Clip")));
        assert!(!tc.iter().any(|t| t.contains("Running Clip")));

        // Filter to Issues.
        let (issues_pos, _) = node_center(&out_c, "Issues").expect("Issues tab missing");
        let _ = run_page(
            &ctx,
            &props,
            &mut thumbs,
            click_events(issues_pos),
            &mut acts,
        );
        let out_i = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let ti = collect_texts(&out_i);
        assert!(ti.iter().any(|t| t.contains("Failed Clip")));
        assert!(ti.iter().any(|t| t.contains("Cancelled Clip")));
        assert!(!ti.iter().any(|t| t.contains("Completed Clip")));

        // Search no match shows empty state.
        ctx.data_mut(|d| {
            let mut st = d
                .get_temp::<DownloadsPageState>(page_state_id())
                .unwrap_or_default();
            st.query = "nonexistent-xyz".to_owned();
            d.insert_temp(page_state_id(), st);
        });
        let out_empty = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let te = collect_texts(&out_empty);
        assert!(te.iter().any(|t| t.contains("No matching downloads")));

        // Empty queue shows honest empty message.
        let empty_props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &[],
            private_session: false,
        };
        ctx.data_mut(|d| d.insert_temp(page_state_id(), DownloadsPageState::default()));
        let out_none = run_page(&ctx, &empty_props, &mut thumbs, Vec::new(), &mut acts);
        assert!(
            collect_texts(&out_none)
                .iter()
                .any(|t| t.contains("No downloads yet"))
        );
    }

    #[test]
    fn unknown_size_does_not_fabricate_progress_speed_or_eta() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        let mut item = make_item(42, 1, "Unknown Size Stream", DownloadStatus::Running);
        item.downloaded_bytes = 2_000_000;
        item.total_bytes = None;
        item.speed_bps = 0.0;
        item.eta_secs = None;
        assert_eq!(item.percent(), None);

        let items = vec![item];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &items,
            private_session: false,
        };
        let mut acts = Vec::new();
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let texts = collect_texts(&out);
        assert!(texts.iter().any(|t| t.contains("2.0 MB")));
        assert!(!texts.iter().any(|t| t.contains('%')));
        assert!(!texts.iter().any(|t| t.contains("/s")));
        assert!(!texts.iter().any(|t| t.contains("left")));
        assert!(
            node_center(&out, "Progress unknown").is_some(),
            "expected honest indeterminate progress label"
        );
    }

    #[test]
    fn action_dispatch_and_delete_confirmation_defaults() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        let mut ext_done = make_item(2, 1, "External Export", DownloadStatus::Completed);
        ext_done.destination_kind = DestinationKind::External;
        let items = vec![
            make_item(1, 1, "Active One", DownloadStatus::Running),
            ext_done,
            make_item(3, 1, "Paused One", DownloadStatus::Paused),
            make_item(
                4,
                1,
                "Failed One",
                DownloadStatus::Failed {
                    kind: DownloadFailureKind::Network,
                    detail: "Timed out".to_owned(),
                    retryable: true,
                },
            ),
        ];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &items,
            private_session: false,
        };
        let mut acts = Vec::new();
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);

        // Pause button.
        let (pause_pos, _) = node_center(&out, "Pause").expect("Pause missing");
        let _ = run_page(
            &ctx,
            &props,
            &mut thumbs,
            click_events(pause_pos),
            &mut acts,
        );
        assert!(acts.contains(&UiAction::DownloadPause(1)));
        acts.clear();

        // Resume button.
        let (resume_pos, _) = node_center(&out, "Resume").expect("Resume missing");
        let _ = run_page(
            &ctx,
            &props,
            &mut thumbs,
            click_events(resume_pos),
            &mut acts,
        );
        assert!(acts.contains(&UiAction::DownloadResume(3)));
        acts.clear();

        // Resume interrupted header button.
        let (ri_pos, _) =
            node_center(&out, "Resume interrupted").expect("Resume interrupted missing");
        let _ = run_page(&ctx, &props, &mut thumbs, click_events(ri_pos), &mut acts);
        assert!(acts.contains(&UiAction::DownloadResumeInterrupted));
        acts.clear();

        // Retry button.
        let (retry_pos, _) = node_center(&out, "Retry").expect("Retry missing");
        let _ = run_page(
            &ctx,
            &props,
            &mut thumbs,
            click_events(retry_pos),
            &mut acts,
        );
        assert!(acts.contains(&UiAction::DownloadRetry(4)));
        acts.clear();

        // Play completed item.
        let (play_pos, _) = node_center(&out, "Play").expect("Play missing");
        let _ = run_page(&ctx, &props, &mut thumbs, click_events(play_pos), &mut acts);
        assert!(acts.contains(&UiAction::DownloadPlay(2)));
        acts.clear();

        // Cancel confirmation modal (pick the topmost "Cancel" button, i.e. item 1).
        let cancel_pos = out
            .platform_output
            .accesskit_update
            .as_ref()
            .and_then(|u| {
                u.nodes
                    .iter()
                    .filter(|(_, n)| n.label() == Some("Cancel"))
                    .filter_map(|(_, n)| n.bounds())
                    .min_by(|a, b| a.y0.total_cmp(&b.y0))
                    .map(|b| {
                        pos2(
                            (b.x0 as f32 + b.x1 as f32) * 0.5,
                            (b.y0 as f32 + b.y1 as f32) * 0.5,
                        )
                    })
            })
            .expect("Cancel missing");
        let _ = run_page(
            &ctx,
            &props,
            &mut thumbs,
            click_events(cancel_pos),
            &mut acts,
        );
        assert!(acts.is_empty(), "cancel must require confirmation first");
        // Settle one extra frame so the centered `egui::Area` reports final AccessKit bounds.
        let _ = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let out_cm = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let (confirm_c_pos, _) =
            node_center(&out_cm, "Cancel download").expect("Cancel download confirm missing");
        let _ = run_page(
            &ctx,
            &props,
            &mut thumbs,
            click_events(confirm_c_pos),
            &mut acts,
        );
        assert!(
            acts.contains(&UiAction::DownloadCancel(1)),
            "expected DownloadCancel(1), got {acts:?}"
        );
        acts.clear();

        // Delete confirmation default: External keeps files by default (remove_files = false).
        // Pick topmost "Remove" (Downloaded -> External Export, id = 2) and bottommost
        // "Remove" in the next modal frame (centered Foreground confirm dialog).
        let out_d0 = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let rm_pos = out_d0
            .platform_output
            .accesskit_update
            .as_ref()
            .and_then(|u| {
                u.nodes
                    .iter()
                    .filter(|(_, n)| n.label() == Some("Remove"))
                    .filter_map(|(_, n)| n.bounds())
                    .min_by(|a, b| a.y0.total_cmp(&b.y0))
                    .map(|b| {
                        pos2(
                            (b.x0 as f32 + b.x1 as f32) * 0.5,
                            (b.y0 as f32 + b.y1 as f32) * 0.5,
                        )
                    })
            })
            .expect("Remove missing");
        let _ = run_page(&ctx, &props, &mut thumbs, click_events(rm_pos), &mut acts);
        let _ = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let out_dm = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let confirm_rm_pos = out_dm
            .platform_output
            .accesskit_update
            .as_ref()
            .and_then(|u| {
                u.nodes
                    .iter()
                    .filter(|(_, n)| n.label() == Some("Remove"))
                    .filter_map(|(_, n)| n.bounds())
                    .max_by(|a, b| a.y0.total_cmp(&b.y0))
                    .map(|b| {
                        pos2(
                            (b.x0 as f32 + b.x1 as f32) * 0.5,
                            (b.y0 as f32 + b.y1 as f32) * 0.5,
                        )
                    })
            })
            .expect("Confirm Remove missing");
        let _ = run_page(
            &ctx,
            &props,
            &mut thumbs,
            click_events(confirm_rm_pos),
            &mut acts,
        );
        assert!(
            acts.contains(&UiAction::DownloadDelete {
                download_id: 2,
                remove_files: false,
            }),
            "expected DownloadDelete(2, false), got {acts:?}"
        );
    }

    #[test]
    fn managed_delete_confirmation_defaults_to_removing_files() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        let items = vec![make_item(9, 1, "Managed Export", DownloadStatus::Completed)];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &items,
            private_session: false,
        };
        let mut acts = Vec::new();
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let (rm_pos, _) = node_center(&out, "Remove").expect("Remove missing");
        let _ = run_page(&ctx, &props, &mut thumbs, click_events(rm_pos), &mut acts);
        let out_dm = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let (confirm_pos, _) = node_center_last(&out_dm, "Remove").expect("Confirm Remove missing");
        let _ = run_page(
            &ctx,
            &props,
            &mut thumbs,
            click_events(confirm_pos),
            &mut acts,
        );
        assert_eq!(
            acts,
            vec![UiAction::DownloadDelete {
                download_id: 9,
                remove_files: true,
            }]
        );
    }

    #[test]
    fn private_session_blocks_actions_and_clears_open_dialog() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        open_download_dialog(
            &ctx,
            DownloadDialogInit {
                video_id: "dQw4w9WgXcQ".to_owned(),
                title: "Clip".to_owned(),
                channel_name: "Author".to_owned(),
                thumb_url: String::new(),
                initial_options: download_options(&sample_streams()),
                source_authorized: Some(true),
                remembered_external_dir: String::new(),
            },
        );
        let mut acts = Vec::new();
        let mut out_priv = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 860.0))),
                ..Default::default()
            },
            |_| {
                draw_download_dialog(&ctx, true, 0, None, &mut thumbs, &mut acts);
            },
        );
        out_priv.textures_delta.clear();
        assert!(
            ctx.data(|d| d.get_temp::<DownloadDialogState>(dialog_state_id()))
                .is_none(),
            "private session must clear open download dialog"
        );
        assert!(acts.is_empty());

        let items = vec![make_item(1, 1, "Paused Clip", DownloadStatus::Paused)];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: true,
            items: &items,
            private_session: true,
        };
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let texts = collect_texts(&out);
        assert!(texts.iter().any(|t| t.contains("Private session active")));
        let (_, ri_disabled) = node_center(&out, "Resume interrupted").unwrap();
        assert!(
            ri_disabled,
            "Resume interrupted must be disabled in private mode"
        );
    }

    #[test]
    fn authorization_gate_disables_confirm_until_explicitly_authorized() {
        assert!(!is_download_source_authorized(None));
        assert!(!is_download_source_authorized(Some(false)));
        assert!(is_download_source_authorized(Some(true)));

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        let opts = download_options(&sample_streams());
        assert_eq!(opts.len(), 2);

        // Unauthorized (None): confirm disabled and blocker notice visible.
        open_download_dialog(
            &ctx,
            DownloadDialogInit {
                video_id: "dQw4w9WgXcQ".to_owned(),
                title: "Original Footage".to_owned(),
                channel_name: "Personal".to_owned(),
                thumb_url: String::new(),
                initial_options: opts.clone(),
                source_authorized: None,
                remembered_external_dir: String::new(),
            },
        );
        let mut acts = Vec::new();
        let mut out_s = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1000.0))),
                ..Default::default()
            },
            |_| {
                draw_download_dialog(&ctx, false, 0, None, &mut thumbs, &mut acts);
            },
        );
        out_s.textures_delta.clear();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1000.0))),
                ..Default::default()
            },
            |_| {
                draw_download_dialog(&ctx, false, 0, None, &mut thumbs, &mut acts);
            },
        );
        out.textures_delta.clear();
        let texts = collect_texts(&out);
        assert!(
            texts
                .iter()
                .any(|t| t.contains("does not yet verify download authorization")),
            "missing auth blocker note in {texts:?}"
        );
        let (_, dl_disabled) = node_center(&out, "Download").expect("Download button missing");
        assert!(dl_disabled, "unauthorized dialog must disable Download");

        // Explicitly authorized (Some(true)): confirm enabled and dispatches Enqueue.
        open_download_dialog(
            &ctx,
            DownloadDialogInit {
                video_id: "dQw4w9WgXcQ".to_owned(),
                title: "Original Footage".to_owned(),
                channel_name: "Personal".to_owned(),
                thumb_url: String::new(),
                initial_options: opts,
                source_authorized: Some(true),
                remembered_external_dir: String::new(),
            },
        );
        let mut out_as = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1000.0))),
                ..Default::default()
            },
            |_| {
                draw_download_dialog(&ctx, false, 0, None, &mut thumbs, &mut acts);
            },
        );
        out_as.textures_delta.clear();
        let mut out_auth = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1000.0))),
                ..Default::default()
            },
            |_| {
                draw_download_dialog(&ctx, false, 0, None, &mut thumbs, &mut acts);
            },
        );
        out_auth.textures_delta.clear();
        let (dl_pos, dl_disabled) = node_center(&out_auth, "Download").expect("Download missing");
        assert!(!dl_disabled, "authorized dialog must enable Download");
        let mut out_click = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1000.0))),
                events: click_events(dl_pos),
                ..Default::default()
            },
            |_| {
                draw_download_dialog(&ctx, false, 0, None, &mut thumbs, &mut acts);
            },
        );
        out_click.textures_delta.clear();
        assert!(
            matches!(
                acts.as_slice(),
                [UiAction::DownloadEnqueue { request }]
                    if request.video_id == "dQw4w9WgXcQ"
                        && request.destination == DownloadDestination::Managed
            ),
            "expected DownloadEnqueue action, got {acts:?}"
        );
    }

    #[test]
    fn dialog_queries_backend_options_and_validates_external_destination() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        open_download_dialog(
            &ctx,
            DownloadDialogInit {
                video_id: "dQw4w9WgXcQ".to_owned(),
                title: "Query Video".to_owned(),
                channel_name: "Personal".to_owned(),
                thumb_url: String::new(),
                initial_options: Vec::new(),
                source_authorized: Some(true),
                remembered_external_dir: String::new(),
            },
        );
        let mut acts = Vec::new();
        let mut out_q1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 860.0))),
                ..Default::default()
            },
            |_| {
                draw_download_dialog(&ctx, false, 3, None, &mut thumbs, &mut acts);
            },
        );
        out_q1.textures_delta.clear();
        assert_eq!(
            acts,
            vec![UiAction::DownloadQueryOptions {
                video_id: "dQw4w9WgXcQ".to_owned(),
            }]
        );
        acts.clear();

        // Feed backend options response with unknown estimated_size.
        let opts = download_options(&sample_streams());
        let response = (4u64, "dQw4w9WgXcQ".to_owned(), Ok(opts));
        let mut out_q2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 860.0))),
                ..Default::default()
            },
            |_| {
                draw_download_dialog(&ctx, false, 4, Some(&response), &mut thumbs, &mut acts);
            },
        );
        out_q2.textures_delta.clear();
        let dlg = ctx
            .data(|d| d.get_temp::<DownloadDialogState>(dialog_state_id()))
            .expect("dialog should remain open");
        assert!(!dlg.loading_options);
        assert_eq!(dlg.options.len(), 2);
        assert_eq!(dlg.options[0].estimated_size, None);

        // Switching to External without an absolute path must fail validation.
        let mut bad = dlg;
        bad.destination = DestinationKind::External;
        bad.external_dir = "relative/path".to_owned();
        assert!(build_destination(&bad).is_err());
    }

    #[test]
    fn profile_isolation_shows_only_passed_profile_items() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        let all = [
            make_item(1, 1, "Profile One Item", DownloadStatus::Completed),
            make_item(2, 2, "Profile Two Item", DownloadStatus::Completed),
        ];
        let p1_items: Vec<DownloadItemView> =
            all.iter().filter(|i| i.profile_id == 1).cloned().collect();
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &p1_items,
            private_session: false,
        };
        let mut acts = Vec::new();
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let texts = collect_texts(&out);
        assert!(texts.iter().any(|t| t.contains("Profile One Item")));
        assert!(!texts.iter().any(|t| t.contains("Profile Two Item")));
    }

    #[test]
    fn formatters_are_clean_and_honest() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(4_500), "4 KB");
        assert_eq!(format_bytes(24_200_000), "24.2 MB");
        assert_eq!(format_bytes(242_000_000), "242 MB");
        assert_eq!(format_bytes(1_240_000_000), "1.24 GB");
        assert_eq!(format_speed(0.0), "");
        assert_eq!(format_speed(5_800_000.0), "5.8 MB/s");
        assert_eq!(format_eta(42.0), "42 sec left");
        assert_eq!(format_eta(125.0), "2 min 5 sec left");
        assert_eq!(format_eta(3600.0), "1 hr left");
    }
    #[test]
    fn dialog_prefills_remembered_external_dir_and_drops_missing_folders() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, _thumbs) = test_thumbs();
        let base = std::env::temp_dir().join(format!(
            "yt-rs-dl-dialog-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        // A remembered folder that still exists prefills the external
        // destination field.
        open_download_dialog(
            &ctx,
            DownloadDialogInit {
                video_id: "dQw4w9WgXcQ".to_owned(),
                title: "Remember".to_owned(),
                channel_name: "Author".to_owned(),
                thumb_url: String::new(),
                initial_options: download_options(&sample_streams()),
                source_authorized: Some(true),
                remembered_external_dir: base.to_string_lossy().to_string(),
            },
        );
        let dlg = ctx
            .data(|d| d.get_temp::<DownloadDialogState>(dialog_state_id()))
            .expect("dialog state");
        assert_eq!(
            dlg.external_dir,
            base.to_string_lossy().to_string(),
            "existing remembered folder must be prefilled"
        );

        // A remembered folder that vanished (unmounted drive, deleted
        // directory) is dropped instead of prefilled — graceful, and the
        // Browse button / edit box still let the user pick a new one.
        open_download_dialog(
            &ctx,
            DownloadDialogInit {
                video_id: "dQw4w9WgXcQ".to_owned(),
                title: "Gone".to_owned(),
                channel_name: "Author".to_owned(),
                thumb_url: String::new(),
                initial_options: download_options(&sample_streams()),
                source_authorized: Some(true),
                remembered_external_dir: base.join("vanished").to_string_lossy().to_string(),
            },
        );
        let dlg = ctx
            .data(|d| d.get_temp::<DownloadDialogState>(dialog_state_id()))
            .expect("dialog state");
        assert_eq!(dlg.external_dir, "", "missing folder must not be prefilled");

        // Nothing remembered: empty stays empty.
        open_download_dialog(
            &ctx,
            DownloadDialogInit {
                video_id: "dQw4w9WgXcQ".to_owned(),
                title: "Fresh".to_owned(),
                channel_name: "Author".to_owned(),
                thumb_url: String::new(),
                initial_options: download_options(&sample_streams()),
                source_authorized: Some(true),
                remembered_external_dir: String::new(),
            },
        );
        let dlg = ctx
            .data(|d| d.get_temp::<DownloadDialogState>(dialog_state_id()))
            .expect("dialog state");
        assert_eq!(dlg.external_dir, "");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// D4A: while an item is Running, the honest network phase is shown
    /// ("Waiting for connection" / "Retrying connection" instead of a
    /// plain "Downloading"), and the speed/ETA readout is hidden while the
    /// transfer is stalled (a stale sample would mislead).
    #[test]
    fn network_stall_shows_honest_phase_and_hides_speed_and_eta() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();

        // A stalled item: Running + WaitingForConnection, with the raw
        // speed/ETA fields still populated (the engine keeps its last real
        // sample — the UI must not show them while stalled).
        let mut waiting = make_item(21, 1, "Waiting Clip", DownloadStatus::Running);
        waiting.net_phase = crate::downloads::DownloadNetPhase::WaitingForConnection;
        let mut retrying = make_item(22, 1, "Retrying Clip", DownloadStatus::Running);
        retrying.net_phase = crate::downloads::DownloadNetPhase::RetryingConnection;
        let stalled = vec![waiting, retrying];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &stalled,
            private_session: false,
        };
        let mut acts = Vec::new();
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let texts = collect_texts(&out);
        for needle in ["Waiting for connection", "Retrying connection"] {
            assert!(
                texts.iter().any(|t| t.contains(needle)),
                "missing network phase text {needle:?} in {texts:?}"
            );
        }
        assert!(
            !texts.iter().any(|t| t.contains("/s")),
            "no speed readout while stalled, got {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("left")),
            "no ETA readout while stalled, got {texts:?}"
        );
        // Progress is still shown (preserved downloaded bytes).
        assert!(texts.iter().any(|t| t.contains("50%")));

        // A healthy running item keeps the plain Downloading label and
        // its speed/ETA readout.
        let flowing = vec![make_item(23, 1, "Flowing Clip", DownloadStatus::Running)];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &flowing,
            private_session: false,
        };
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let texts = collect_texts(&out);
        assert!(
            texts.iter().any(|t| t.contains("Downloading")),
            "healthy item shows Downloading, got {texts:?}"
        );
        assert!(texts.iter().any(|t| t.contains("/s")));

        // Once the transfer resumes, the phase returns to Downloading and
        // the readout comes back.
        let mut recovered = make_item(21, 1, "Waiting Clip", DownloadStatus::Running);
        recovered.net_phase = crate::downloads::DownloadNetPhase::Downloading;
        let items = vec![recovered];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &items,
            private_session: false,
        };
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let texts = collect_texts(&out);
        assert!(texts.iter().any(|t| t.contains("Downloading")));
        assert!(texts.iter().any(|t| t.contains("/s")));
        assert!(
            !texts
                .iter()
                .any(|t| t.contains("Waiting for connection") || t.contains("Retrying connection")),
            "no stale phase text after recovery, got {texts:?}"
        );
    }

    /// D4A: Pause stays actionable on a stalled item (a network
    /// interruption must never freeze the controls).
    #[test]
    fn pause_is_actionable_while_stalled() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        design::install(&ctx, Scheme::Dark, true);
        let (_rt, mut thumbs) = test_thumbs();
        let mut waiting = make_item(31, 1, "Stalled Clip", DownloadStatus::Running);
        waiting.net_phase = crate::downloads::DownloadNetPhase::RetryingConnection;
        let items = vec![waiting];
        let props = DownloadsPageProps {
            active_profile_id: 1,
            private_mode: false,
            items: &items,
            private_session: false,
        };
        let mut acts = Vec::new();
        let out = run_page(&ctx, &props, &mut thumbs, Vec::new(), &mut acts);
        let (pause_pos, disabled) =
            node_center(&out, "Pause").expect("Pause button on stalled item");
        assert!(!disabled, "Pause must stay enabled while stalled");
        let _ = run_page(
            &ctx,
            &props,
            &mut thumbs,
            click_events(pause_pos),
            &mut acts,
        );
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::DownloadPause(31))),
            "pause click on a stalled item must dispatch, got {acts:?}"
        );
    }
}
