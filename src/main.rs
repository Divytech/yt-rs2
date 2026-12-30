include!("../locales/en-US/library.rs");

mod api;
mod app;
mod auth;
mod backend;
mod diagnostics;
mod downloads;
mod error;
mod mpv;
mod platform;
mod render;
mod storage;
mod streams;
mod thumbs;
mod ui;

use std::path::PathBuf;

use eframe::egui;

const DEFAULT_VIDEO: &str = "5C_HPTJg5ek";

// ICO entries in the packaged resource contain PNG images at four sizes.
fn app_icon() -> Option<egui::IconData> {
    let ico = include_bytes!("../packaging/windows/yt-rs.ico");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let entry = ico[6..]
        .as_chunks::<16>()
        .0
        .iter()
        .take(count)
        .max_by_key(|e| if e[0] == 0 { 256 } else { e[0] as usize })?;
    let start = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
    let len = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
    let img = image::load_from_memory(ico.get(start..start.checked_add(len)?)?)
        .ok()?
        .into_rgba8();
    Some(egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}

#[test]
fn native_window_icon_decodes_from_packaged_resource() {
    let icon = app_icon().expect("missing embedded icon");
    assert_eq!((icon.width, icon.height), (256, 256));
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == auth::LOGIN_FLAG)
        && let Some(dir) = args.get(1)
    {
        auth::child_main(PathBuf::from(dir));
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "--probe") {
        let query = args[1..].join(" ");
        let query = if query.trim().is_empty() {
            DEFAULT_VIDEO.to_owned()
        } else {
            query
        };
        if let Err(e) = diagnostics::run_probe(&query) {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    let cli_launch = match platform::cli::parse_cli(&args) {
        platform::cli::CliAction::PrintHelp(text) => {
            println!("{text}");
            return Ok(());
        }
        platform::cli::CliAction::PrintVersion(ver) => {
            println!("{ver}");
            return Ok(());
        }
        platform::cli::CliAction::RegisterProtocol => {
            if let Err(e) = platform::deeplink::register_protocol() {
                eprintln!("Failed to register yt-rs:// protocol: {e}");
                std::process::exit(1);
            }
            println!("Registered yt-rs:// protocol handler.");
            return Ok(());
        }
        platform::cli::CliAction::UnregisterProtocol => {
            if let Err(e) = platform::deeplink::unregister_protocol() {
                eprintln!("Failed to unregister yt-rs:// protocol: {e}");
                std::process::exit(1);
            }
            println!("Unregistered yt-rs:// protocol handler.");
            return Ok(());
        }
        platform::cli::CliAction::CleanupUserRegistrations => {
            let mut failed = false;
            if let Err(e) = platform::autostart::set_launch_at_startup(false) {
                eprintln!("Failed to remove startup registration: {e}");
                failed = true;
            }
            if let Err(e) = platform::deeplink::unregister_protocol() {
                eprintln!("Failed to remove yt-rs:// protocol registration: {e}");
                failed = true;
            }
            if failed {
                std::process::exit(1);
            }
            println!("Removed user-scoped autostart and yt-rs:// protocol registrations.");
            return Ok(());
        }
        platform::cli::CliAction::ExportDiagnostics(launch) => {
            apply_portable_cli(&launch);
            let paths = storage::StoragePaths::resolve();
            let input = platform::logging::DiagnosticBundleInput {
                logs_dir: &paths.logs_dir,
                exports_dir: &paths.exports_dir,
                storage_mode: paths.portable_status.label(),
                safe_mode: launch.safe_mode,
                hwdec_enabled: !launch.safe_mode,
                hwdec_active: "cli-export",
                video_codec: "none",
                audio_device: "default",
                buffer_profile: "default",
                power_mode: "default",
                private_mode: launch.private,
            };
            match platform::logging::export_diagnostic_bundle(&input) {
                Ok(out) => {
                    println!("Exported sanitized diagnostics to: {}", out.display());
                    return Ok(());
                }
                Err(e) => {
                    eprintln!("Failed to export diagnostics: {e}");
                    std::process::exit(1);
                }
            }
        }
        platform::cli::CliAction::Error(msg) => {
            eprintln!("Error: {msg}\nRun `yt-rs --help` for usage.");
            std::process::exit(2);
        }
        platform::cli::CliAction::Run(launch) => launch,
    };

    apply_portable_cli(&cli_launch);
    let paths = storage::StoragePaths::resolve();
    platform::logging::init_logging(&paths.logs_dir, cli_launch.safe_mode);
    platform::logging::install_panic_hook(paths.logs_dir.clone(), cli_launch.safe_mode);
    if let platform::PortableStatus::ReadOnlyFallback { attempted } = &paths.portable_status {
        platform::logging::log_warn(&format!(
            "Portable directory '{}' is not writable; fell back to standard per-user storage.",
            attempted.display()
        ));
    }

    let settings_start = std::time::Instant::now();
    let mut global_cfg = storage::GlobalConfig::load(&paths.global_config_path());
    if diagnostics::trace_enabled() {
        println!(
            "TRACE_GLOBAL_SETTINGS elapsed_ms={:.3}",
            settings_start.elapsed().as_secs_f64() * 1000.0
        );
    }

    if global_cfg.desktop.single_instance && !cli_launch.new_instance && !cli_launch.safe_mode {
        let cmd = if let Some(target) = &cli_launch.target {
            if cli_launch.enqueue {
                if let Some(platform::deeplink::DeepLinkTarget::EnqueueVideo(id)) =
                    platform::deeplink::parse_deep_link(target)
                {
                    platform::instance::IpcCommand::EnqueueVideo { video_id: id }
                } else if let Some(api::YouTubeLink::Video(v)) = api::parse_youtube_link(target) {
                    platform::instance::IpcCommand::EnqueueVideo { video_id: v.id }
                } else {
                    platform::instance::IpcCommand::OpenTarget {
                        target: target.clone(),
                        start_secs: cli_launch.start_secs,
                        pip: cli_launch.pip,
                    }
                }
            } else {
                platform::instance::IpcCommand::OpenTarget {
                    target: target.clone(),
                    start_secs: cli_launch.start_secs,
                    pip: cli_launch.pip,
                }
            }
        } else if cli_launch.pip {
            platform::instance::IpcCommand::TogglePip
        } else {
            platform::instance::IpcCommand::Activate
        };
        if matches!(platform::instance::try_forward_to_existing(&cmd), Ok(true)) {
            return Ok(());
        }
    }

    let route_args: Vec<String> = match (&cli_launch.target, cli_launch.enqueue) {
        (Some(t), false) => vec![t.clone()],
        _ => Vec::new(),
    };
    let mut initial_route = app::parse_initial_route(&route_args);
    if let Some(secs) = cli_launch.start_secs {
        initial_route = match initial_route {
            app::Route::Watch(id) => app::Route::WatchLink(api::VideoLink {
                id,
                start: Some(secs),
                playlist: None,
                is_short: false,
            }),
            app::Route::WatchLink(mut link) => {
                link.start = Some(secs);
                app::Route::WatchLink(link)
            }
            other => other,
        };
    }

    let monitors = platform::window::visible_monitors();
    let (clamped_x, clamped_y, clamped_w, clamped_h) = platform::window::clamp_rect_to_monitors(
        global_cfg.window.x,
        global_cfg.window.y,
        global_cfg.window.width,
        global_cfg.window.height,
        480.0,
        360.0,
        &monitors,
    );
    global_cfg.window.x = clamped_x;
    global_cfg.window.y = clamped_y;
    global_cfg.window.width = clamped_w;
    global_cfg.window.height = clamped_h;

    let mut vp = egui::ViewportBuilder::default()
        .with_inner_size([clamped_w, clamped_h])
        .with_min_inner_size([480.0, 360.0])
        .with_title(if cli_launch.safe_mode {
            "yt-rs (Safe Mode)"
        } else {
            "yt-rs"
        });
    #[cfg(windows)]
    {
        vp = vp.with_decorations(false);
    }
    if let Some(icon) = app_icon() {
        vp = vp.with_icon(icon);
    }
    if let (Some(x), Some(y)) = (clamped_x, clamped_y) {
        vp = vp.with_position([x, y]);
    }
    if !cli_launch.safe_mode {
        if global_cfg.window.maximized {
            vp = vp.with_maximized(true);
        }
        if global_cfg.desktop.always_on_top {
            vp = vp.with_always_on_top();
        }
    }
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: !diagnostics::no_vsync(),
            ..Default::default()
        },
        viewport: vp,
        ..Default::default()
    };
    platform::init_app_identity();
    eframe::run_native(
        "yt-rs",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::YtApp::new(
                cc,
                initial_route,
                cli_launch,
                paths,
                global_cfg,
            )))
        }),
    )
}

fn apply_portable_cli(launch: &platform::cli::CliLaunch) {
    if let Some(dir) = &launch.portable_dir {
        platform::set_portable_request(platform::PortableRequest::CustomDir(dir.clone()));
    } else if launch.portable {
        platform::set_portable_request(platform::PortableRequest::ExeSibling);
    }
}
