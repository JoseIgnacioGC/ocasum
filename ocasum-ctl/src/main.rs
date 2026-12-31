#[cfg(feature = "dev-control")]
mod dev_os;
#[cfg(feature = "dev-control")]
mod dev_perf;
#[cfg(feature = "dev-control")]
mod dev_uia;
mod manifest;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use ocasum_core::config::{
    config_json_schema, load_config, save_config, validate_config_json_patch,
};
use ocasum_core::control::{ControlOp, daemon_pipe_name, send_request, ui_pipe_name};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "ocasum-ctl",
    version = env!("CARGO_PKG_VERSION"),
    about = "Ocasum control CLI (agents: run 'ocasum-ctl agent-manifest' first)"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    AgentManifest {
        #[arg(long)]
        no_schema: bool,
    },
    Skill,
    InstallSkill {
        #[arg(long)]
        path: Option<PathBuf>,
    },
    Automation {
        #[command(subcommand)]
        sub: AutomationCmd,
    },
    Status,
    Config {
        #[command(subcommand)]
        sub: ConfigCmd,
    },
    Action {
        name: String,
        #[arg(long)]
        minutes: Option<u32>,
    },
    Schedule,
    Monitors,
    Cursors,
    #[cfg(feature = "dev-control")]
    Dev {
        #[command(subcommand)]
        sub: DevCmd,
    },
}

#[derive(Debug, Subcommand)]
enum AutomationCmd {
    Enable,
    Disable,
    Status,
}

#[derive(Debug, Subcommand)]
enum ConfigCmd {
    Get,
    Schema,
    WriteSchema { path: PathBuf },
    Validate { patch: String },
    Patch { patch: String },
}

#[cfg(feature = "dev-control")]
#[derive(Debug, Subcommand)]
enum DevCmd {
    DaemonSnapshot,
    UiSnapshot,
    UiNav {
        page: String,
    },
    UiAction {
        action: String,
        #[arg(long)]
        value: Option<String>,
    },
    Simulate {
        event: String,
        #[arg(long)]
        value: Option<String>,
    },
    OsState,
    Diff,
    Backup {
        path: PathBuf,
    },
    Restore {
        path: PathBuf,
    },
    PerfFlush,
    PerfReport {
        #[arg(long)]
        file: Option<PathBuf>,
    },
    PerfDiff {
        #[arg(long)]
        baseline: PathBuf,
        #[arg(long)]
        current: PathBuf,
    },
    DhatReport {
        path: PathBuf,
    },
    Uia {
        #[arg(long, default_value = "Ocasum")]
        window: String,
        #[arg(long, default_value_t = 120)]
        max_nodes: usize,
    },
}

fn print_json(v: &Value) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(v)?);
    Ok(())
}

fn notify_daemon_reload() {
    use ocasum_core::config::WINDOW_CLASS;
    use ocasum_core::win32::to_wide;
    use std::ptr::null;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, PostMessageW, RegisterWindowMessageW,
    };
    let cls = to_wide(WINDOW_CLASS);
    // SAFETY: FindWindowW reads a NUL-terminated UTF-16 class name; PostMessageW posts a registered message if non-null.
    unsafe {
        let hwnd = FindWindowW(cls.as_ptr(), null());
        if !hwnd.is_null() {
            let msg = RegisterWindowMessageW(to_wide("OCASUM_RELOAD_CONFIG").as_ptr());
            PostMessageW(hwnd, msg, 0, 0);
        }
    }
}

#[cfg(feature = "dev-control")]
fn parse_optional_json(raw: Option<String>) -> Result<Option<Value>> {
    match raw {
        Some(s) => Ok(Some(serde_json::from_str(&s).context("invalid JSON value")?)),
        None => Ok(None),
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::AgentManifest { no_schema } => {
            let cfg = load_config();
            print_json(&manifest::build_manifest(cfg.automation_api, !no_schema))?;
        }
        Cmd::Skill => {
            print!("{}", manifest::render_skill_markdown());
        }
        Cmd::InstallSkill { path } => {
            let dir = path.unwrap_or_else(manifest::default_skill_dir);
            let out = manifest::install_skill(&dir)?;
            print_json(&json!({ "installed": out }))?;
        }
        Cmd::Automation { sub } => {
            let mut cfg = load_config();
            match sub {
                AutomationCmd::Status => {
                    let daemon_ping = send_request(&daemon_pipe_name(), ControlOp::Ping).ok();
                    let ui_ping = send_request(&ui_pipe_name(), ControlOp::Ping).ok();
                    print_json(&json!({
                        "automation_api": cfg.automation_api,
                        "daemon_pipe_reachable": daemon_ping.is_some(),
                        "ui_pipe_reachable": ui_ping.is_some()
                    }))?;
                }
                AutomationCmd::Enable | AutomationCmd::Disable => {
                    let enable = matches!(sub, AutomationCmd::Enable);
                    cfg.automation_api = enable;
                    save_config(&cfg)?;
                    notify_daemon_reload();
                    let _ = send_request(
                        &daemon_pipe_name(),
                        ControlOp::Action {
                            name: String::from("reload"),
                            minutes: None,
                        },
                    );
                    let _ = send_request(
                        &ui_pipe_name(),
                        ControlOp::Action {
                            name: String::from("reload"),
                            minutes: None,
                        },
                    );
                    print_json(&json!({ "automation_api": enable }))?;
                }
            }
        }
        Cmd::Status => {
            let resp = send_request(&daemon_pipe_name(), ControlOp::Status)?;
            print_json(&serde_json::to_value(resp)?)?;
        }
        Cmd::Config { sub } => match sub {
            ConfigCmd::Get => match send_request(&daemon_pipe_name(), ControlOp::ConfigGet) {
                Ok(resp) => print_json(&serde_json::to_value(resp)?)?,
                Err(_) => print_json(&serde_json::to_value(load_config())?)?,
            },
            ConfigCmd::Schema => {
                print_json(&config_json_schema())?;
            }
            ConfigCmd::WriteSchema { path } => {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let text = serde_json::to_string_pretty(&config_json_schema())?;
                fs::write(&path, text)?;
                print_json(&json!({ "written": path }))?;
            }
            ConfigCmd::Validate { patch } => {
                let patch_val: Value =
                    serde_json::from_str(&patch).context("invalid JSON patch")?;
                match send_request(
                    &daemon_pipe_name(),
                    ControlOp::ConfigValidate {
                        patch: patch_val.clone(),
                    },
                ) {
                    Ok(resp) => print_json(&serde_json::to_value(resp)?)?,
                    Err(_) => {
                        let next = validate_config_json_patch(&load_config(), &patch_val)?;
                        print_json(&json!({ "valid": true, "config": next }))?;
                    }
                }
            }
            ConfigCmd::Patch { patch } => {
                let patch_val: Value =
                    serde_json::from_str(&patch).context("invalid JSON patch")?;
                match send_request(
                    &daemon_pipe_name(),
                    ControlOp::ConfigPatch {
                        patch: patch_val.clone(),
                    },
                ) {
                    Ok(resp) => print_json(&serde_json::to_value(resp)?)?,
                    Err(_) => {
                        let next = validate_config_json_patch(&load_config(), &patch_val)?;
                        save_config(&next)?;
                        print_json(&json!({ "ok": true, "offline": true, "config": next }))?;
                    }
                }
            }
        },
        Cmd::Action { name, minutes } => {
            let resp = send_request(&daemon_pipe_name(), ControlOp::Action { name, minutes })?;
            print_json(&serde_json::to_value(resp)?)?;
        }
        Cmd::Schedule => {
            let resp = send_request(&daemon_pipe_name(), ControlOp::ScheduleNext)?;
            print_json(&serde_json::to_value(resp)?)?;
        }
        Cmd::Monitors => {
            let resp = send_request(&daemon_pipe_name(), ControlOp::MonitorsList)?;
            print_json(&serde_json::to_value(resp)?)?;
        }
        Cmd::Cursors => {
            let resp = send_request(&daemon_pipe_name(), ControlOp::CursorsList)?;
            print_json(&serde_json::to_value(resp)?)?;
        }
        #[cfg(feature = "dev-control")]
        Cmd::Dev { sub } => match sub {
            DevCmd::DaemonSnapshot => {
                let resp = send_request(&daemon_pipe_name(), ControlOp::DevSnapshot)?;
                print_json(&serde_json::to_value(resp)?)?;
            }
            DevCmd::UiSnapshot => {
                let resp = send_request(&ui_pipe_name(), ControlOp::DevSnapshot)?;
                print_json(&serde_json::to_value(resp)?)?;
            }
            DevCmd::UiNav { page } => {
                let resp = send_request(&ui_pipe_name(), ControlOp::DevUiNav { page })?;
                print_json(&serde_json::to_value(resp)?)?;
            }
            DevCmd::UiAction { action, value } => {
                let val = parse_optional_json(value)?;
                let resp = send_request(
                    &ui_pipe_name(),
                    ControlOp::DevUiAction { action, value: val },
                )?;
                print_json(&serde_json::to_value(resp)?)?;
            }
            DevCmd::Simulate { event, value } => {
                let val = parse_optional_json(value)?;
                let resp = send_request(
                    &daemon_pipe_name(),
                    ControlOp::DevSimulateEvent { event, value: val },
                )?;
                print_json(&serde_json::to_value(resp)?)?;
            }
            DevCmd::OsState => {
                print_json(&serde_json::to_value(dev_os::read_os_state())?)?;
            }
            DevCmd::Diff => {
                print_json(&dev_os::build_four_way_diff())?;
            }
            DevCmd::Backup { path } => {
                print_json(&dev_os::backup_to_file(&path)?)?;
            }
            DevCmd::Restore { path } => {
                print_json(&dev_os::restore_from_file(&path)?)?;
            }
            DevCmd::PerfFlush => {
                let d = send_request(&daemon_pipe_name(), ControlOp::DevPerfFlush).ok();
                let u = send_request(&ui_pipe_name(), ControlOp::DevPerfFlush).ok();
                print_json(&json!({ "daemon": d, "ui": u }))?;
            }
            DevCmd::PerfReport { file } => {
                let report = dev_perf::build_perf_report(file.as_deref())?;
                print_json(&serde_json::to_value(report)?)?;
            }
            DevCmd::PerfDiff { baseline, current } => {
                print_json(&dev_perf::diff_perf_reports(&baseline, &current)?)?;
            }
            DevCmd::DhatReport { path } => {
                print_json(&dev_perf::summarize_dhat_json(&path)?)?;
            }
            DevCmd::Uia { window, max_nodes } => {
                print_json(&dev_uia::inspect_window(&window, max_nodes)?)?;
            }
        },
    }
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!(
            "{}",
            serde_json::json!({ "ok": false, "error": err.to_string() })
        );
        std::process::exit(1);
    }
}
