use crate::conditions;
use crate::display;
use crate::sensors;
use crate::theme;
use crate::wallpaper;
use crate::{
    DaemonState, apply_forced, disable_all_active_schedules_and_tasks, evaluate_power_and_schedule,
    postpone_next, reset_to_auto, toggle_paused,
};
use ocasum_core::config::{
    ForceMode, SwitchSource, ThemeMode, config_json_schema, load_daemon_status, save_config,
    validate_config_json_patch,
};
use ocasum_core::control::{
    ControlOp, ControlRequest, ControlResponse, EventHub, daemon_pipe_name, spawn_pipe_server,
};
use ocasum_core::solar;
use ocasum_core::telemetry;
use ocasum_core::win32::{list_cursor_schemes, sync_daemon_autostart};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

pub struct PendingControl {
    pub req: ControlRequest,
    pub reply: SyncSender<ControlResponse>,
}

#[derive(Clone)]
pub struct DaemonControlHandle {
    queue: Arc<Mutex<VecDeque<PendingControl>>>,
    pub hub: EventHub,
}

impl DaemonControlHandle {
    pub fn start(hwnd: HWND, msg_wake: u32) -> Option<Self> {
        let queue: Arc<Mutex<VecDeque<PendingControl>>> = Arc::new(Mutex::new(VecDeque::new()));
        let hub = EventHub::new();
        let queue_c = queue.clone();
        let hwnd_raw = hwnd as isize;
        let pipe = daemon_pipe_name();
        let res = spawn_pipe_server(pipe.clone(), hub.clone(), move |req| {
            let (tx, rx) = sync_channel(1);
            {
                let Ok(mut q) = queue_c.lock() else {
                    return ControlResponse::err(req.id, "control queue poisoned");
                };
                q.push_back(PendingControl { req, reply: tx });
            }
            // SAFETY: hwnd is the daemon's hidden top-level window alive for the entire process loop.
            unsafe {
                PostMessageW(hwnd_raw as HWND, msg_wake, 0, 0);
            }
            match rx.recv_timeout(Duration::from_secs(15)) {
                Ok(resp) => resp,
                Err(_) => ControlResponse::err(0, "daemon control request timed out"),
            }
        });
        match res {
            Ok(()) => {
                tracing::info!(pipe = %pipe, "daemon control pipe started");
                Some(Self { queue, hub })
            }
            Err(err) => {
                tracing::warn!(pipe = %pipe, %err, "daemon control pipe failed to start");
                None
            }
        }
    }

    pub fn drain(&self) -> Vec<PendingControl> {
        let Ok(mut q) = self.queue.lock() else {
            return Vec::new();
        };
        q.drain(..).collect()
    }
}

pub fn build_manifest(automation_enabled: bool) -> Value {
    #[cfg(feature = "dev-control")]
    let caps = vec!["read", "user_control", "dev_full"];
    #[cfg(not(feature = "dev-control"))]
    let caps = vec!["read", "user_control"];
    json!({
        "component": "ocasum-daemon",
        "version": env!("OCASUM_VERSION"),
        "schema_version": ocasum_core::config::CURRENT_SCHEMA_VERSION,
        "automation_api": automation_enabled,
        "pipe": daemon_pipe_name(),
        "capabilities": caps,
        "config_schema": config_json_schema(),
        "ops": {
            "user": ["ping", "agent_manifest", "status", "config_get", "config_schema", "config_validate", "config_patch", "action", "schedule_next", "monitors_list", "cursors_list"],
            "actions": ["toggle", "light", "dark", "reset_auto", "postpone", "pause", "resume", "reload", "quit"]
        }
    })
}

pub fn handle_request(hwnd: HWND, state: &mut DaemonState, req: ControlRequest) -> ControlResponse {
    let id = req.id;
    let _span = tracing::info_span!(
        target: "ocasum::daemon::control",
        "ipc_request",
        op = req.op.name()
    )
    .entered();

    if !state.cfg.automation_api && !matches!(req.op, ControlOp::Ping | ControlOp::AgentManifest) {
        #[cfg(not(feature = "dev-control"))]
        return ControlResponse::err(
            id,
            "automation_api is disabled; run 'ocasum-ctl automation enable' or enable it in Settings",
        );
    }

    match req.op {
        ControlOp::Ping => ControlResponse::ok(
            id,
            json!({
                "component": "ocasum-daemon",
                "version": env!("OCASUM_VERSION"),
                "pid": std::process::id(),
                "automation_api": state.cfg.automation_api,
                "dev_control": cfg!(feature = "dev-control"),
                "paused": state.cfg.paused
            }),
        ),
        ControlOp::AgentManifest => {
            ControlResponse::ok(id, build_manifest(state.cfg.automation_api))
        }
        ControlOp::Status => {
            let st = load_daemon_status(env!("OCASUM_VERSION"));
            let metrics = telemetry::sample_current_process(
                "daemon",
                env!("OCASUM_VERSION"),
                if state.cfg.paused { "paused" } else { "active" },
                state.started_at,
            );
            ControlResponse::ok(
                id,
                json!({
                    "version": env!("OCASUM_VERSION"),
                    "pid": std::process::id(),
                    "uptime_secs": state.started_at.elapsed().as_secs(),
                    "paused": state.cfg.paused,
                    "force_mode": state.cfg.force_mode,
                    "current_mode": theme::current_mode().as_str(),
                    "postponed": conditions::is_postponed(&state.cfg),
                    "postponed_until_epoch": state.cfg.postponed_until_epoch,
                    "daemon_status": st,
                    "metrics": metrics
                }),
            )
        }
        ControlOp::ConfigGet => match serde_json::to_value(&state.cfg) {
            Ok(v) => ControlResponse::ok(id, v),
            Err(e) => ControlResponse::err(id, e.to_string()),
        },
        ControlOp::ConfigSchema => ControlResponse::ok(id, config_json_schema()),
        ControlOp::ConfigValidate { patch } => {
            match validate_config_json_patch(&state.cfg, &patch) {
                Ok(next) => match serde_json::to_value(&next) {
                    Ok(v) => ControlResponse::ok(id, json!({ "valid": true, "config": v })),
                    Err(e) => ControlResponse::err(id, e.to_string()),
                },
                Err(e) => ControlResponse::err(id, e.to_string()),
            }
        }
        ControlOp::ConfigPatch { patch } => {
            let next = match validate_config_json_patch(&state.cfg, &patch) {
                Ok(c) => c,
                Err(e) => return ControlResponse::err(id, e.to_string()),
            };
            if let Err(e) = save_config(&next) {
                return ControlResponse::err(id, format!("failed to save config: {e}"));
            }
            let prev_cfg = state.cfg.clone();
            state.cfg = next;
            ocasum_core::logger::set_enabled("ocasum-daemon", state.cfg.logging_enabled);
            crate::refresh_detected_monitors();
            sensors::refresh_geolocation_if_needed(&state.cfg);
            crate::tray::sync_tray(
                hwnd,
                state.cfg.show_tray_icon && !state.cfg.paused,
                &mut state.tray_visible,
            );
            if state.cfg.paused {
                disable_all_active_schedules_and_tasks(hwnd, state, true);
            } else {
                let _ = sync_daemon_autostart(state.cfg.autostart, None);
                conditions::ensure_gpu_sampler(
                    state.cfg.skip_on_games && state.cfg.gpu_gaming_enabled,
                    state.cfg.gpu_sample_secs,
                );
                crate::hotkeys::update_hotkeys(hwnd, &state.cfg);
                if state.cfg.force_mode == ForceMode::NoForce {
                    let before_mode = theme::current_mode();
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                    if theme::current_mode() == before_mode {
                        let _ = theme::apply_visual_diff(before_mode, &prev_cfg, &state.cfg);
                    }
                } else {
                    let active_mode = match state.cfg.force_mode {
                        ForceMode::Light => ThemeMode::Light,
                        ForceMode::Dark => ThemeMode::Dark,
                        ForceMode::NoForce => theme::current_mode(),
                    };
                    let _ = theme::apply_visual_diff(active_mode, &prev_cfg, &state.cfg);
                    if state.cfg.manual_override_until_epoch > 0 {
                        crate::arm_override_timer(hwnd, &state.cfg);
                    }
                }
                crate::sync_display(hwnd, state, false);
                display::refresh_hardware_status();
            }
            if let Some(hub) = state.control_hub.as_ref() {
                hub.publish("daemon", "config_changed", json!({ "patch": patch }));
            }
            match serde_json::to_value(&state.cfg) {
                Ok(v) => ControlResponse::ok(id, v),
                Err(e) => ControlResponse::err(id, e.to_string()),
            }
        }
        ControlOp::Action { name, minutes } => match name.as_str() {
            "toggle" => {
                let next = theme::current_mode().toggled();
                apply_forced(hwnd, state, next, SwitchSource::Manual);
                ControlResponse::ok(id, json!({ "action": "toggle", "mode": next.as_str() }))
            }
            "light" => {
                apply_forced(hwnd, state, ThemeMode::Light, SwitchSource::Manual);
                ControlResponse::ok(id, json!({ "action": "light", "mode": "light" }))
            }
            "dark" => {
                apply_forced(hwnd, state, ThemeMode::Dark, SwitchSource::Manual);
                ControlResponse::ok(id, json!({ "action": "dark", "mode": "dark" }))
            }
            "reset_auto" => {
                reset_to_auto(hwnd, state);
                ControlResponse::ok(id, json!({ "action": "reset_auto" }))
            }
            "postpone" => {
                if let Some(mins) = minutes {
                    let secs = (mins.max(1) as u64).saturating_mul(60);
                    state.cfg.postponed_until_epoch =
                        conditions::now_unix_secs().saturating_add(secs);
                    let _ = save_config(&state.cfg);
                    crate::arm_schedule_timer(hwnd, &state.cfg);
                } else {
                    postpone_next(hwnd, state);
                }
                ControlResponse::ok(
                    id,
                    json!({
                        "action": "postpone",
                        "postponed_until_epoch": state.cfg.postponed_until_epoch
                    }),
                )
            }
            "pause" => {
                if !state.cfg.paused {
                    toggle_paused(hwnd, state);
                }
                ControlResponse::ok(id, json!({ "action": "pause", "paused": state.cfg.paused }))
            }
            "resume" => {
                if state.cfg.paused {
                    toggle_paused(hwnd, state);
                }
                ControlResponse::ok(id, json!({ "action": "resume", "paused": state.cfg.paused }))
            }
            "reload" => {
                let prev_cfg = state.cfg.clone();
                state.cfg = ocasum_core::config::load_config();
                crate::tray::sync_tray(
                    hwnd,
                    state.cfg.show_tray_icon && !state.cfg.paused,
                    &mut state.tray_visible,
                );
                if state.cfg.paused {
                    disable_all_active_schedules_and_tasks(hwnd, state, true);
                } else {
                    crate::hotkeys::update_hotkeys(hwnd, &state.cfg);
                    if state.cfg.force_mode == ForceMode::NoForce {
                        let before_mode = theme::current_mode();
                        evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                        if theme::current_mode() == before_mode {
                            let _ = theme::apply_visual_diff(before_mode, &prev_cfg, &state.cfg);
                        }
                    } else {
                        let active_mode = match state.cfg.force_mode {
                            ForceMode::Light => ThemeMode::Light,
                            ForceMode::Dark => ThemeMode::Dark,
                            ForceMode::NoForce => theme::current_mode(),
                        };
                        let _ = theme::apply_visual_diff(active_mode, &prev_cfg, &state.cfg);
                        if state.cfg.manual_override_until_epoch > 0 {
                            crate::arm_override_timer(hwnd, &state.cfg);
                        }
                    }
                    crate::sync_display(hwnd, state, false);
                    display::refresh_hardware_status();
                }
                ControlResponse::ok(id, json!({ "action": "reload" }))
            }
            "quit" => {
                // SAFETY: hwnd is the daemon's own top-level message window.
                unsafe {
                    PostMessageW(hwnd, state.msg_quit, 0, 0);
                }
                ControlResponse::ok(id, json!({ "action": "quit" }))
            }
            other => ControlResponse::err(id, format!("unknown daemon action '{other}'")),
        },
        ControlOp::ScheduleNext => {
            let (rise_s, set_s) =
                solar::active_schedule_seconds(&state.cfg, sensors::cached_geo_coords());
            let now_s = solar::now_seconds_of_day();
            let ms = solar::ms_until_next_transition(
                &state.cfg,
                sensors::cached_geo_coords(),
                conditions::now_unix_secs(),
            );
            ControlResponse::ok(
                id,
                json!({
                    "schedule_mode": state.cfg.schedule_mode,
                    "sunrise_secs": rise_s,
                    "sunset_secs": set_s,
                    "now_secs": now_s,
                    "ms_until_next_transition": ms,
                    "postponed": conditions::is_postponed(&state.cfg)
                }),
            )
        }
        ControlOp::MonitorsList => {
            let mons = wallpaper::enumerate_monitors();
            ControlResponse::ok(id, json!({ "monitors": mons }))
        }
        ControlOp::CursorsList => {
            let schemes = list_cursor_schemes();
            ControlResponse::ok(id, json!({ "schemes": schemes }))
        }
        #[cfg(feature = "dev-control")]
        ControlOp::DevSnapshot => {
            let st = load_daemon_status(env!("OCASUM_VERSION"));
            let metrics = telemetry::sample_current_process(
                "daemon",
                env!("OCASUM_VERSION"),
                if state.cfg.paused { "paused" } else { "active" },
                state.started_at,
            );
            ControlResponse::ok(
                id,
                json!({
                    "pid": std::process::id(),
                    "uptime_secs": state.started_at.elapsed().as_secs(),
                    "current_mode": theme::current_mode().as_str(),
                    "cfg": state.cfg,
                    "daemon_status": st,
                    "tray_visible": state.tray_visible,
                    "last_on_ac": state.last_on_ac,
                    "pending_auto_target": state.pending_auto_target.map(|m| m.as_str()),
                    "pending_taskbar_mode": state.pending_taskbar_mode.map(|m| m.as_str()),
                    "notify_deferred_target": state.notify_deferred_target.map(|m| m.as_str()),
                    "notify_due_epoch": state.notify_due_epoch,
                    "als_candidate_mode": state.als_candidate_mode.map(|m| m.as_str()),
                    "als_candidate_count": state.als_candidate_count,
                    "conditions": {
                        "on_ac": conditions::is_on_ac_power(),
                        "power_forces_dark": conditions::power_forces_dark(&state.cfg),
                        "rdp": conditions::is_remote_session(),
                        "fullscreen": conditions::is_fullscreen_or_game(),
                        "gpu_percent": conditions::gpu_utilization_percent(),
                        "idle_minutes": conditions::idle_minutes(),
                        "blocked": conditions::should_block_for_runtime_conditions(&state.cfg),
                        "simulated": conditions::simulated_snapshot()
                    },
                    "metrics": metrics
                }),
            )
        }
        #[cfg(feature = "dev-control")]
        ControlOp::DevSimulateEvent { event, value } => {
            let mut msg = String::from("ok");
            match event.as_str() {
                "battery" => {
                    conditions::set_simulated_on_ac(Some(false));
                    state.last_on_ac = false;
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Battery, false);
                }
                "ac" => {
                    conditions::set_simulated_on_ac(Some(true));
                    state.last_on_ac = true;
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Battery, false);
                }
                "energy_saver" => {
                    let on = value.as_ref().and_then(|v| v.as_bool()).unwrap_or(true);
                    conditions::set_simulated_energy_saver(Some(on));
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Battery, false);
                }
                "rdp" => {
                    let on = value.as_ref().and_then(|v| v.as_bool()).unwrap_or(true);
                    conditions::set_simulated_rdp(Some(on));
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                }
                "fullscreen" => {
                    let on = value.as_ref().and_then(|v| v.as_bool()).unwrap_or(true);
                    conditions::set_simulated_fullscreen(Some(on));
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                }
                "gpu_load" => {
                    let pct = value.as_ref().and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    conditions::set_simulated_gpu_percent(Some(pct));
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                }
                "idle_min" => {
                    let mins = value.as_ref().and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    conditions::set_simulated_idle_minutes(Some(mins));
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                }
                "als_lux" => {
                    let lux = value.as_ref().and_then(|v| v.as_f64()).map(|x| x as f32);
                    conditions::set_simulated_als_lux(lux);
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                }
                "time_tick" => {
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                }
                "display_tick" => {
                    crate::sync_display(hwnd, state, false);
                    display::refresh_hardware_status();
                }
                "resume" | "resume_suspend" | "display_on" | "session_unlock" | "time_change" => {
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Resume, true);
                }
                "reconcile" => {
                    let cur = match state.cfg.force_mode {
                        ForceMode::Light => ThemeMode::Light,
                        ForceMode::Dark => ThemeMode::Dark,
                        ForceMode::NoForce => theme::current_mode(),
                    };
                    let (changed, _) = theme::reconcile_state(cur, &state.cfg);
                    msg = format!("reconciled={changed}");
                }
                "clear" => {
                    conditions::clear_simulated();
                    msg = String::from("cleared");
                }
                other => {
                    return ControlResponse::err(
                        id,
                        format!("unknown simulated event '{other}'"),
                    );
                }
            }
            if let Some(hub) = state.control_hub.as_ref() {
                hub.publish(
                    "daemon",
                    "simulated_event",
                    json!({ "event": event, "value": value }),
                );
            }
            ControlResponse::ok(id, json!({ "status": msg, "simulated": conditions::simulated_snapshot() }))
        }
        #[cfg(feature = "dev-control")]
        ControlOp::DevPerfFlush => {
            ocasum_core::perf_log::flush_perf_log();
            ControlResponse::ok(
                id,
                json!({ "perf_log_path": ocasum_core::perf_log::perf_log_path() }),
            )
        }
        #[cfg(feature = "dev-control")]
        ControlOp::DevUiNav { .. } | ControlOp::DevUiAction { .. } | ControlOp::DevSubscribe => {
            ControlResponse::err(id, "operation not supported on ocasum-daemon")
        }
    }
}
