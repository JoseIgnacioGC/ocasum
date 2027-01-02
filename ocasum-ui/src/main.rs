#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(feature = "dhat-heap")]
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

#[cfg(not(feature = "dhat-heap"))]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

rust_i18n::i18n!("locales", fallback = "en-US");

mod app;
mod assets;
mod chrome;
mod cli;
mod color_wheel;
mod control_server;
mod cursor_preview;
mod hot_bridge;
mod hot_views;
mod hotkey_recorder;
mod ipc;
mod numeric_input;
mod palettes;
mod single_instance;
mod tokens;
mod updater;
mod views;

use app::OcasumApp;
use assets::OcasumAssets;
use clap::Parser;
use cli::UiCli;
use gpui::{App, Bounds, SharedString, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_component::{Root, TitleBar};
use gpui_platform::application;
use ocasum_core::config::{
    Config, config_path, crashes_dir, load_config, load_daemon_status, logs_dir, status_path,
};
use ocasum_core::logger::LogSettings;
use ocasum_core::{logger, telemetry};
use serde::Serialize;
use single_instance::acquire_single_instance;
use std::io::Write as _;
use std::time::Instant;
use tokens::{brand, layout};
use tracing_subscriber::filter::LevelFilter;

#[derive(Serialize)]
struct UiDiagnoseReport {
    version: String,
    ui_exe: String,
    daemon_exe: Option<String>,
    config_path: String,
    config_exists: bool,
    status_path: String,
    logs_dir: String,
    crashes_dir: String,
    daemon_running: bool,
    daemon_pid: Option<u32>,
    daemon_status_version: String,
    paused: bool,
    logging_enabled: bool,
    recent_log_files: Vec<String>,
    crash_files: Vec<String>,
}

fn list_dir_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

fn print_stdout(text: &str) {
    let _ = std::io::stdout().write_all(text.as_bytes());
    if !text.ends_with('\n') {
        let _ = std::io::stdout().write_all(b"\n");
    }
    let _ = std::io::stdout().flush();
}

fn handle_ui_cli_actions(cli: &UiCli, cfg: &Config) -> bool {
    if cli.reset_stats {
        match telemetry::reset_memory_stats() {
            Ok(()) => print_stdout("Cleared recorded memory telemetry history."),
            Err(e) => print_stdout(&format!("Failed to clear telemetry history: {e}")),
        }
        return true;
    }
    if cli.stats {
        let live_daemon = ipc::daemon_pid().and_then(|pid| {
            telemetry::sample_pid(pid, "daemon", env!("OCASUM_VERSION"), "running")
        });
        let live_ui = telemetry::sample_pid(
            std::process::id(),
            "ui",
            env!("OCASUM_VERSION"),
            "cli",
        );
        let report = telemetry::build_stats_report(cli.days, live_daemon, live_ui);
        print_stdout(&telemetry::format_stats_report(&report, cli.json));
        return true;
    }
    if cli.diagnose {
        let st = load_daemon_status(env!("OCASUM_VERSION"));
        let report = UiDiagnoseReport {
            version: String::from(env!("OCASUM_VERSION")),
            ui_exe: std::env::current_exe()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            daemon_exe: ipc::locate_daemon_exe().map(|p| p.to_string_lossy().to_string()),
            config_path: config_path().to_string_lossy().to_string(),
            config_exists: config_path().exists(),
            status_path: status_path().to_string_lossy().to_string(),
            logs_dir: logs_dir().to_string_lossy().to_string(),
            crashes_dir: crashes_dir().to_string_lossy().to_string(),
            daemon_running: ipc::is_daemon_running(),
            daemon_pid: ipc::daemon_pid(),
            daemon_status_version: st.version,
            paused: cfg.paused,
            logging_enabled: cfg.logging_enabled,
            recent_log_files: list_dir_names(&logs_dir()),
            crash_files: list_dir_names(&crashes_dir()),
        };
        if cli.json {
            print_stdout(&serde_json::to_string_pretty(&report).unwrap_or_else(|_| String::from("{}")));
        } else {
            print_stdout(&format!(
                "Ocasum UI v{}\nUI Exe: {}\nDaemon Exe: {}\nConfig: {} (exists={})\nLogs: {}\nCrashes: {}\nDaemon Running: {} (pid={:?}, status_version={})\nPaused: {}\nLogging Enabled: {}\nLog files: {:?}\nCrash files: {:?}",
                report.version,
                report.ui_exe,
                report.daemon_exe.as_deref().unwrap_or("not found"),
                report.config_path,
                report.config_exists,
                report.logs_dir,
                report.crashes_dir,
                report.daemon_running,
                report.daemon_pid,
                report.daemon_status_version,
                report.paused,
                report.logging_enabled,
                report.recent_log_files,
                report.crash_files
            ));
        }
        return true;
    }
    false
}

fn run_app() -> anyhow::Result<()> {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    let started_at = Instant::now();
    if std::env::args_os().len() > 1 {
        // SAFETY: attaches stdout/stderr to parent console when invoked with CLI flags.
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    let cli = UiCli::try_parse()?;
    let cfg = load_config();
    if handle_ui_cli_actions(&cli, &cfg) {
        return Ok(());
    }

    let _instance_guard = match acquire_single_instance() {
        Some(g) => g,
        None => return Ok(()),
    };
    let resolved_level = cli.resolved_log_level(cfg.logging_enabled);
    logger::init(LogSettings {
        enabled: resolved_level.is_some(),
        level: resolved_level.unwrap_or(LevelFilter::OFF),
        json: cli.log_json,
        stdout: cli.log_stdout,
        file_stem: "ocasum-ui",
    });
    logger::install_crash_hook("ui", env!("OCASUM_VERSION"), started_at);
    let mem_log_enabled = !cli.no_mem_log;
    let mem_interval_secs = cli.mem_interval.map(|s| s.max(5)).unwrap_or(60);
    tracing::info!(
        version = env!("OCASUM_VERSION"),
        logging_enabled = cfg.logging_enabled,
        mem_log_enabled,
        mem_interval_secs,
        "ocasum-ui started"
    );

    application()
        .with_assets(OcasumAssets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            hot_bridge::init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(
                None,
                size(px(layout::WINDOW_WIDTH), px(layout::WINDOW_HEIGHT)),
                cx,
            );
            let options = WindowOptions {
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(SharedString::from(brand::APP_NAME)),
                    ..TitleBar::title_bar_options()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(
                    px(layout::WINDOW_MIN_WIDTH),
                    px(layout::WINDOW_MIN_HEIGHT),
                )),
                ..TitleBar::window_options()
            };
            cx.open_window(options, move |window, cx| {
                let view = cx.new(|cx| {
                    let app = OcasumApp::new(
                        started_at,
                        mem_log_enabled,
                        mem_interval_secs,
                        window,
                        cx,
                    );
                    app.start_live_ticker(cx);
                    app
                });
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    Ok(())
}

fn main() {
    #[cfg(feature = "dhat-heap")]
    let _dhat_profiler = dhat::Profiler::new_heap();
    if let Err(err) = run_app() {
        if let Some(clap_err) = err.downcast_ref::<clap::Error>() {
            let code = clap_err.exit_code();
            let _ = clap_err.print();
            std::process::exit(code);
        }
        eprintln!("ocasum-ui fatal error: {err:?}");
        std::process::exit(1);
    }
}
