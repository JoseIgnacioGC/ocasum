use crate::app::{NavPage, OcasumApp, apply_locale};
#[cfg(feature = "dev-control")]
use crate::ipc;
#[cfg(feature = "dev-control")]
use crate::palettes::sync_gpui_component_theme;
use gpui::{Context, Window};
#[cfg(feature = "dev-control")]
use ocasum_core::config::{
    AreaBehavior, Config, CustomScript, ForceMode, ScheduleMode, save_config,
};
use ocasum_core::config::{ThemeMode, load_daemon_status, validate_config_json_patch};
use ocasum_core::control::{
    ControlOp, ControlRequest, ControlResponse, EventHub, spawn_pipe_server, ui_pipe_name,
};
#[cfg(feature = "dev-control")]
use ocasum_core::telemetry;
use ocasum_core::win32::list_cursor_schemes;
use serde_json::{Value, json};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::Duration;

pub struct UiPendingControl {
    pub req: ControlRequest,
    pub reply: SyncSender<ControlResponse>,
}

pub struct UiControlHandle {
    pub rx: Receiver<UiPendingControl>,
    pub hub: EventHub,
}

impl UiControlHandle {
    pub fn start() -> Option<Self> {
        let (tx, rx) = mpsc::channel::<UiPendingControl>();
        let hub = EventHub::new();
        let pipe = ui_pipe_name();
        let res = spawn_pipe_server(pipe.clone(), hub.clone(), move |req| {
            let (rtx, rrx) = sync_channel(1);
            if tx.send(UiPendingControl { req, reply: rtx }).is_err() {
                return ControlResponse::err(0, "UI control channel closed");
            }
            match rrx.recv_timeout(Duration::from_secs(15)) {
                Ok(resp) => resp,
                Err(_) => ControlResponse::err(0, "UI control request timed out"),
            }
        });
        match res {
            Ok(()) => {
                tracing::info!(pipe = %pipe, "UI control pipe started");
                Some(Self { rx, hub })
            }
            Err(err) => {
                tracing::warn!(pipe = %pipe, %err, "UI control pipe failed to start");
                None
            }
        }
    }
}

pub fn build_ui_manifest(automation_enabled: bool) -> Value {
    #[cfg(feature = "dev-control")]
    let caps = vec!["read", "user_control", "dev_full"];
    #[cfg(not(feature = "dev-control"))]
    let caps = vec!["read", "user_control"];
    json!({
        "component": "ocasum-ui",
        "version": env!("OCASUM_VERSION"),
        "schema_version": ocasum_core::config::CURRENT_SCHEMA_VERSION,
        "automation_api": automation_enabled,
        "pipe": ui_pipe_name(),
        "capabilities": caps,
        "config_schema_provider": "ocasum-ctl config schema",
        "ops": {
            "user": ["ping", "agent_manifest", "status", "config_get", "config_schema", "config_validate", "config_patch", "action"],
            "actions": ["toggle_theme", "light", "dark", "reload", "quit"]
        }
    })
}

fn page_name(page: NavPage) -> &'static str {
    match page {
        NavPage::Personalization => "personalization",
        NavPage::Conditions => "conditions",
        NavPage::Schedule => "schedule",
        NavPage::Hotkeys => "hotkeys",
        NavPage::Scripts => "scripts",
        NavPage::About => "about",
        NavPage::Settings => "settings",
    }
}

#[cfg(feature = "dev-control")]
fn parse_page(raw: &str) -> Option<NavPage> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "personalization" | "pers" => Some(NavPage::Personalization),
        "conditions" | "cond" => Some(NavPage::Conditions),
        "schedule" | "sched" => Some(NavPage::Schedule),
        "hotkeys" | "hk" => Some(NavPage::Hotkeys),
        "scripts" => Some(NavPage::Scripts),
        "about" => Some(NavPage::About),
        "settings" | "set" => Some(NavPage::Settings),
        _ => None,
    }
}

#[cfg(feature = "dev-control")]
fn parse_bool(val: Option<&Value>, current: bool) -> bool {
    val.and_then(Value::as_bool).unwrap_or(!current)
}

pub fn handle_ui_request(
    app: &mut OcasumApp,
    req: ControlRequest,
    cx: &mut Context<OcasumApp>,
) -> ControlResponse {
    let id = req.id;
    let _span = tracing::info_span!(
        target: "ocasum::ui::control",
        "ui_ipc_request",
        op = req.op.name()
    )
    .entered();

    if !app.cfg.automation_api && !matches!(req.op, ControlOp::Ping | ControlOp::AgentManifest) {
        #[cfg(not(feature = "dev-control"))]
        return ControlResponse::err(
            id,
            "automation_api is disabled; enable it in Settings or run 'ocasum-ctl automation enable'",
        );
    }

    match req.op {
        ControlOp::Ping => ControlResponse::ok(
            id,
            json!({
                "component": "ocasum-ui",
                "version": env!("OCASUM_VERSION"),
                "pid": std::process::id(),
                "automation_api": app.cfg.automation_api,
                "dev_control": cfg!(feature = "dev-control"),
                "page": page_name(app.page),
                "mode": app.mode.as_str()
            }),
        ),
        ControlOp::AgentManifest => {
            ControlResponse::ok(id, build_ui_manifest(app.cfg.automation_api))
        }
        ControlOp::Status => ControlResponse::ok(
            id,
            json!({
                "version": env!("OCASUM_VERSION"),
                "pid": std::process::id(),
                "page": page_name(app.page),
                "mode": app.mode.as_str(),
                "service_state": format!("{:?}", app.service_state),
                "service_ram_mb": app.service_ram_mb,
                "daemon_status": app.daemon_status,
                "paused": app.cfg.paused
            }),
        ),
        ControlOp::ConfigGet => match serde_json::to_value(&app.cfg) {
            Ok(v) => ControlResponse::ok(id, v),
            Err(e) => ControlResponse::err(id, e.to_string()),
        },
        ControlOp::ConfigSchema => ControlResponse::ok(
            id,
            json!({ "note": "Run 'ocasum-ctl config schema' for the full JSON Schema." }),
        ),
        ControlOp::ConfigValidate { patch } => {
            match validate_config_json_patch(&app.cfg, &patch) {
                Ok(next) => match serde_json::to_value(&next) {
                    Ok(v) => ControlResponse::ok(id, json!({ "valid": true, "config": v })),
                    Err(e) => ControlResponse::err(id, e.to_string()),
                },
                Err(e) => ControlResponse::err(id, e.to_string()),
            }
        }
        ControlOp::ConfigPatch { patch } => {
            let next = match validate_config_json_patch(&app.cfg, &patch) {
                Ok(c) => c,
                Err(e) => return ControlResponse::err(id, e.to_string()),
            };
            app.cfg = next;
            apply_locale(&app.cfg.language);
            app.pending_input_sync = true;
            app.persist_and_sync();
            cx.notify();
            if let Some(hub) = app.control_hub.as_ref() {
                hub.publish("ui", "config_changed", json!({ "patch": patch }));
            }
            match serde_json::to_value(&app.cfg) {
                Ok(v) => ControlResponse::ok(id, v),
                Err(e) => ControlResponse::err(id, e.to_string()),
            }
        }
        ControlOp::Action { name, .. } => match name.as_str() {
            "toggle_theme" => {
                app.switch_theme_mode(app.mode.toggled(), cx);
                ControlResponse::ok(id, json!({ "mode": app.mode.as_str() }))
            }
            "light" => {
                app.switch_theme_mode(ThemeMode::Light, cx);
                ControlResponse::ok(id, json!({ "mode": "light" }))
            }
            "dark" => {
                app.switch_theme_mode(ThemeMode::Dark, cx);
                ControlResponse::ok(id, json!({ "mode": "dark" }))
            }
            "reload" => {
                app.cfg = ocasum_core::config::load_config();
                apply_locale(&app.cfg.language);
                app.daemon_status = load_daemon_status(env!("OCASUM_VERSION"));
                app.pending_input_sync = true;
                cx.notify();
                ControlResponse::ok(id, json!({ "reloaded": true }))
            }
            "quit" => {
                cx.quit();
                ControlResponse::ok(id, json!({ "quitting": true }))
            }
            other => ControlResponse::err(id, format!("unknown UI action '{other}'")),
        },
        ControlOp::CursorsList => ControlResponse::ok(id, json!({ "schemes": list_cursor_schemes() })),
        ControlOp::MonitorsList => {
            ControlResponse::ok(id, json!({ "monitors": app.daemon_status.detected_monitors }))
        }
        ControlOp::ScheduleNext => ControlResponse::err(id, "schedule_next is served by ocasum-daemon"),
        #[cfg(feature = "dev-control")]
        ControlOp::DevSnapshot => {
            let metrics = telemetry::sample_current_process(
                "ui",
                env!("OCASUM_VERSION"),
                "open",
                app.started_at,
            );
            ControlResponse::ok(
                id,
                json!({
                    "pid": std::process::id(),
                    "page": page_name(app.page),
                    "mode": app.mode.as_str(),
                    "cfg": app.cfg,
                    "service_state": format!("{:?}", app.service_state),
                    "service_ram_mb": app.service_ram_mb,
                    "daemon_status": app.daemon_status,
                    "editing_field": app.editing_field.map(|f| format!("{f:?}")),
                    "pending_input_sync": app.pending_input_sync,
                    "show_uninstall_modal": app.show_uninstall_modal,
                    "onboarding_completed": app.cfg.onboarding_completed,
                    "adm_detected": app.adm.detection.is_detected(),
                    "adm_config_file": app.adm.detection.config_file,
                    "adm_notice": app.adm.notice,
                    "diag_notice": app.diag_notice,
                    "metrics": metrics
                }),
            )
        }
        #[cfg(feature = "dev-control")]
        ControlOp::DevUiNav { page } => match parse_page(&page) {
            Some(p) => {
                app.stop_recording();
                app.page = p;
                app.daemon_status = load_daemon_status(env!("OCASUM_VERSION"));
                if p == NavPage::About {
                    app.refresh_service_status();
                } else if p == NavPage::Settings && !app.adm.detected_once {
                    app.refresh_adm_detection_async(cx);
                }
                cx.notify();
                if let Some(hub) = app.control_hub.as_ref() {
                    hub.publish("ui", "nav_changed", json!({ "page": page_name(p) }));
                }
                ControlResponse::ok(id, json!({ "page": page_name(p) }))
            }
            None => ControlResponse::err(id, format!("unknown page '{page}'")),
        },
        #[cfg(feature = "dev-control")]
        ControlOp::DevUiAction { action, value } => handle_dev_ui_action(app, id, &action, value, cx),
        #[cfg(feature = "dev-control")]
        ControlOp::DevPerfFlush => {
            ocasum_core::perf_log::flush_perf_log();
            ControlResponse::ok(
                id,
                json!({ "perf_log_path": ocasum_core::perf_log::perf_log_path() }),
            )
        }
        #[cfg(feature = "dev-control")]
        ControlOp::DevSimulateEvent { .. } | ControlOp::DevSubscribe => {
            ControlResponse::err(id, "operation not supported on ocasum-ui")
        }
    }
}

#[cfg(feature = "dev-control")]
fn handle_dev_ui_action(
    app: &mut OcasumApp,
    id: u64,
    action: &str,
    value: Option<Value>,
    cx: &mut Context<OcasumApp>,
) -> ControlResponse {
    match action {
        "toggle_accent" => {
            app.cfg.switch_accent_color = parse_bool(value.as_ref(), app.cfg.switch_accent_color);
            app.persist_and_sync();
        }
        "set_light_accent" => {
            if let Some(hex) = value.as_ref().and_then(Value::as_str) {
                app.cfg.light_accent_hex = hex.to_string();
                app.cfg.light_auto_accent = false;
                app.persist_and_sync();
            } else {
                return ControlResponse::err(id, "expected string hex value");
            }
        }
        "set_dark_accent" => {
            if let Some(hex) = value.as_ref().and_then(Value::as_str) {
                app.cfg.dark_accent_hex = hex.to_string();
                app.cfg.dark_auto_accent = false;
                app.persist_and_sync();
            } else {
                return ControlResponse::err(id, "expected string hex value");
            }
        }
        "toggle_wallpaper" => {
            app.cfg.switch_wallpaper = parse_bool(value.as_ref(), app.cfg.switch_wallpaper);
            app.persist_and_sync();
        }
        "toggle_cursors" => {
            app.cfg.switch_cursors = parse_bool(value.as_ref(), app.cfg.switch_cursors);
            app.persist_and_sync();
        }
        "toggle_theme_mode" => {
            app.switch_theme_mode(app.mode.toggled(), cx);
            return ControlResponse::ok(id, json!({ "mode": app.mode.as_str() }));
        }
        "set_language" => {
            if let Some(lang) = value.as_ref().and_then(Value::as_str) {
                app.cfg.language = lang.to_string();
                apply_locale(lang);
                app.persist_and_sync();
            } else {
                return ControlResponse::err(id, "expected language code string");
            }
        }
        "toggle_automation_api" => {
            app.cfg.automation_api = parse_bool(value.as_ref(), app.cfg.automation_api);
            app.persist_and_sync();
        }
        "toggle_paused" => {
            app.cfg.paused = parse_bool(value.as_ref(), app.cfg.paused);
            app.persist_and_sync();
            if !app.cfg.paused {
                app.ensure_daemon_async(cx);
            }
        }
        "toggle_tray" => {
            app.cfg.show_tray_icon = parse_bool(value.as_ref(), app.cfg.show_tray_icon);
            app.persist_and_sync();
        }
        "toggle_autostart" => {
            app.cfg.autostart = parse_bool(value.as_ref(), app.cfg.autostart);
            app.persist_and_sync();
        }
        "toggle_logging" => {
            app.cfg.logging_enabled = parse_bool(value.as_ref(), app.cfg.logging_enabled);
            app.persist_and_sync();
        }
        "toggle_hotkeys_enabled" => {
            app.cfg.hotkey_enabled = parse_bool(value.as_ref(), app.cfg.hotkey_enabled);
            app.persist_and_sync();
        }
        "toggle_scripts_enabled" => {
            app.cfg.scripts_enabled = parse_bool(value.as_ref(), app.cfg.scripts_enabled);
            app.persist_and_sync();
        }
        "add_script" => {
            app.cfg.scripts.push(CustomScript::default());
            app.pending_input_sync = true;
            app.persist_and_sync();
        }
        "remove_script" => {
            let idx = value.as_ref().and_then(Value::as_u64).unwrap_or(0) as usize;
            if idx < app.cfg.scripts.len() {
                app.cfg.scripts.remove(idx);
                app.pending_input_sync = true;
                app.persist_and_sync();
            }
        }
        "set_schedule_mode" => {
            let raw = value.as_ref().and_then(Value::as_str).unwrap_or("");
            let parsed = serde_json::from_value::<ScheduleMode>(Value::String(raw.to_string()));
            match parsed {
                Ok(m) => {
                    app.cfg.schedule_mode = m;
                    app.persist_and_sync();
                }
                Err(e) => return ControlResponse::err(id, e.to_string()),
            }
        }
        "set_force_mode" => {
            let raw = value.as_ref().and_then(Value::as_str).unwrap_or("");
            let parsed = serde_json::from_value::<ForceMode>(Value::String(raw.to_string()));
            match parsed {
                Ok(m) => {
                    app.cfg.force_mode = m;
                    app.persist_and_sync();
                }
                Err(e) => return ControlResponse::err(id, e.to_string()),
            }
        }
        "set_windows_mode" => {
            let raw = value.as_ref().and_then(Value::as_str).unwrap_or("");
            let parsed = serde_json::from_value::<AreaBehavior>(Value::String(raw.to_string()));
            match parsed {
                Ok(m) => {
                    app.cfg.windows_mode = m;
                    app.persist_and_sync();
                }
                Err(e) => return ControlResponse::err(id, e.to_string()),
            }
        }
        "set_apps_mode" => {
            let raw = value.as_ref().and_then(Value::as_str).unwrap_or("");
            let parsed = serde_json::from_value::<AreaBehavior>(Value::String(raw.to_string()));
            match parsed {
                Ok(m) => {
                    app.cfg.apps_mode = m;
                    app.persist_and_sync();
                }
                Err(e) => return ControlResponse::err(id, e.to_string()),
            }
        }
        "open_uninstall_modal" => app.show_uninstall_modal = true,
        "close_uninstall_modal" => app.show_uninstall_modal = false,
        "finish_welcome" => app.finish_welcome_without_import(),
        "trigger_adm_detect" => app.refresh_adm_detection_async(cx),
        "reset_config" => {
            let onboarded = app.cfg.onboarding_completed;
            app.cfg = Config::default();
            app.cfg.onboarding_completed = onboarded;
            apply_locale(&app.cfg.language);
            app.pending_input_sync = true;
            app.persist_and_sync();
        }
        "sync_now" => {
            app.cfg = ocasum_core::config::load_config();
            app.mode = ocasum_core::config::current_windows_mode();
            sync_gpui_component_theme(app.mode, cx);
            app.daemon_status = load_daemon_status(env!("OCASUM_VERSION"));
            app.refresh_service_status();
            app.pending_input_sync = true;
        }
        "save_now" => {
            let _ = save_config(&app.cfg);
            let _ = ipc::reload_daemon_if_running();
        }
        other => return ControlResponse::err(id, format!("unknown dev UI action '{other}'")),
    }
    cx.notify();
    if let Some(hub) = app.control_hub.as_ref() {
        hub.publish("ui", "ui_action", json!({ "action": action }));
    }
    ControlResponse::ok(id, json!({ "action": action, "ok": true }))
}

pub fn poll_ui_control(
    app: &mut OcasumApp,
    window: Option<&mut Window>,
    cx: &mut Context<OcasumApp>,
) -> bool {
    let mut handled_any = false;
    loop {
        let next = match app.control_rx.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(item) => Some(item),
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
            },
            None => None,
        };
        let Some(item) = next else {
            break;
        };
        let resp = handle_ui_request(app, item.req, cx);
        let _ = item.reply.send(resp);
        handled_any = true;
    }
    let _ = window;
    handled_any
}
