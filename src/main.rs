#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalog;
mod cleaner;
mod clipboard;
mod config;
mod content_search;
mod daemon;
mod demo;
mod i18n;
mod index;
mod platform;
mod query;
mod semantic;
mod thumbnails;
mod ui;
mod updater;

use config::AppConfig;
use eframe::egui;
use std::sync::Arc;
use ui::app::BlinkFindApp;

pub const APP_ICON_PNG_BYTES: &[u8] = include_bytes!("../assets/logo_app.png");
pub const APP_ICON_ICO_BYTES: &[u8] = include_bytes!("../assets/blinkfind.ico");

struct CliArgs {
    is_daemon: bool,
    is_ui: bool,
    open_path: Option<String>,
    force_full: Option<bool>,
    start_rebuild: bool,
    demo_mode: bool,
}

fn parse_cli() -> CliArgs {
    let args: Vec<String> = std::env::args().collect();
    let mut out = CliArgs {
        is_daemon: false,
        is_ui: false,
        open_path: None,
        force_full: None,
        start_rebuild: false,
        demo_mode: false,
    };
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--daemon" => {
                out.is_daemon = true;
                i += 1;
            }
            "--ui" => {
                out.is_ui = true;
                i += 1;
            }
            "--rebuild" => {
                out.start_rebuild = true;
                i += 1;
            }
            "--demo" => {
                out.demo_mode = true;
                i += 1;
            }
            "--mode" if i + 1 < args.len() => {
                match args[i + 1].to_ascii_lowercase().as_str() {
                    "mini" => out.force_full = Some(false),
                    "full" => out.force_full = Some(true),
                    _ => {}
                }
                i += 2;
            }
            "--path" | "-p" if i + 1 < args.len() => {
                let p = args[i + 1].trim_matches('"').trim().to_string();
                if !p.is_empty() {
                    out.open_path = Some(p);
                }
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }
    out
}

fn load_window_icon() -> Option<Arc<egui::IconData>> {
    let img = image::load_from_memory(APP_ICON_PNG_BYTES)
        .ok()?
        .resize_exact(48, 48, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result<()> {
    // Log exact panic location (if any) to config dir before process abort
    std::panic::set_hook(Box::new(|info| {
        let path = AppConfig::config_dir().join("crash.log");
        let _ = std::fs::write(&path, format!("{}\n", info));
    }));

    let cli = parse_cli();

    // Pure ultra-lightweight resident tray & global hotkey daemon (~10–15 MB RAM, 0.00% CPU!)
    if cli.is_daemon {
        daemon::run_daemon();
        return Ok(());
    }

    // Ensure the lightweight background tray/hotkey daemon is running whenever UI launches
    if !cli.demo_mode {
        daemon::ensure_daemon_running();
    }
    let managed_by_daemon = cli.demo_mode || cli.is_ui || daemon::is_daemon_running();

    let _single_instance = if cli.demo_mode {
        None
    } else {
        match platform::acquire_single_instance(cli.open_path.as_deref()) {
            Some(guard) => Some(guard),
            None => return Ok(()),
        }
    };

    let cfg = AppConfig::load();
    let start_full = match cli.force_full {
        Some(f) => f,
        None => !cfg.start_in_mini_mode || cli.open_path.is_some(),
    };
    let initial_size = if !start_full {
        [620.0, 196.0]
    } else if let Some(sz) = cfg.full_size {
        [sz[0].max(840.0), sz[1].max(540.0)]
    } else {
        [1180.0, 748.0]
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("BlinkFind")
        .with_inner_size(initial_size)
        .with_min_inner_size([440.0, 168.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true);

    if let Some(pos) = cfg.window_pos {
        if pos[0] >= -50.0 && pos[1] >= -50.0 && pos[0] < 7680.0 && pos[1] < 4320.0 {
            viewport = viewport.with_position(pos);
        }
    }

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let open_path = cli.open_path;
    let force_full = cli.force_full;
    let start_rebuild = cli.start_rebuild;
    let demo_mode = cli.demo_mode;
    eframe::run_native(
        "BlinkFind",
        options,
        Box::new(move |cc| {
            Ok(Box::new(BlinkFindApp::new(
                cc,
                open_path,
                managed_by_daemon,
                force_full,
                start_rebuild,
                demo_mode,
            )))
        }),
    )
}
