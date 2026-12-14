include!("../locales/en-US/library.rs");

mod api;
mod app;
mod auth;
mod backend;
mod diagnostics;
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

    let initial_route = app::parse_initial_route(&args);
    let paths = storage::StoragePaths::resolve();
    let settings_start = std::time::Instant::now();
    let global_cfg = storage::GlobalConfig::load(&paths.global_config_path());
    if diagnostics::trace_enabled() {
        println!(
            "TRACE_GLOBAL_SETTINGS elapsed_ms={:.3}",
            settings_start.elapsed().as_secs_f64() * 1000.0
        );
    }
    let mut vp = egui::ViewportBuilder::default()
        .with_inner_size([global_cfg.window.width, global_cfg.window.height])
        .with_title("yt-rs");
    if let (Some(x), Some(y)) = (global_cfg.window.x, global_cfg.window.y) {
        vp = vp.with_position([x, y]);
    }
    if global_cfg.window.maximized {
        vp = vp.with_maximized(true);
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
    eframe::run_native(
        "yt-rs",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::YtApp::new(
                cc,
                initial_route,
                paths,
                global_cfg,
            )))
        }),
    )
}
