#![windows_subsystem = "windows"]

#[cfg(feature = "dhat-heap")]
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

#[cfg(not(feature = "dhat-heap"))]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod cli;
mod conditions;
mod control_server;
mod display;
mod hotkeys;
mod scripts;
mod sensors;
mod theme;
mod tray;
mod wallpaper;

use anyhow::{Context, Result};
use clap::Parser;
use cli::DaemonCli;
use ocasum_core::config::{
    Config, ForceMode, ScheduleMode, SwitchSource, ThemeMode, WINDOW_CLASS, config_path,
    load_config, load_daemon_status, logs_dir, save_config, status_path, update_daemon_status,
};
use ocasum_core::logger::{self, LogSettings};
use ocasum_core::solar;
use ocasum_core::telemetry;
use ocasum_core::win32::{has_hkcu_run_entry, sync_daemon_autostart, to_wide};
use serde::Serialize;
use std::cell::RefCell;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::ptr::{null, null_mut};
use std::thread;
use std::time::Instant;
use tauri_winrt_notification::{Duration as ToastDuration, Toast};
use tracing_subscriber::filter::LevelFilter;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
    HPOWERNOTIFY, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
};
use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DispatchMessageW, FindWindowW,
    GetMessageW, GetWindowThreadProcessId, KillTimer, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SetTimer, TranslateMessage, WM_COMMAND, WM_DESTROY,
    WM_HOTKEY, WM_LBUTTONUP, WM_POWERBROADCAST, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};

const TIMER_SCHEDULE_ID: usize = 1;
const TIMER_CONDITION_ID: usize = 2;
const TIMER_TASKBAR_ID: usize = 3;
const TIMER_AC_RESUME_ID: usize = 4;
const TIMER_TELEMETRY_ID: usize = 5;
const TIMER_DISPLAY_ID: usize = 6;
const DEFAULT_MEM_PASSIVE_SECS: u64 = 1800;
const DEFAULT_MEM_VERBOSE_SECS: u64 = 60;
const WM_TIMECHANGE: u32 = 0x001E;
const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
const WTS_SESSION_UNLOCK: usize = 0x8;
const PBT_APMRESUMESUSPEND: usize = 0x0007;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
const PBT_APMPOWERSTATUSCHANGE: usize = 0x000A;
const PBT_POWERSETTINGCHANGE: usize = 0x8013;
const ALS_DEBOUNCE_SAMPLES: u8 = 2;

const GUID_CONSOLE_DISPLAY_STATE: windows_sys::core::GUID = windows_sys::core::GUID {
    data1: 0x6FE6_9556,
    data2: 0x704A,
    data3: 0x47A0,
    data4: [0x8F, 0x24, 0xC2, 0x8D, 0x93, 0x6F, 0xDA, 0x47],
};

fn guid_eq(a: &windows_sys::core::GUID, b: &windows_sys::core::GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

#[repr(C)]
struct PowerBroadcastSetting {
    power_setting: windows_sys::core::GUID,
    data_length: u32,
    data: [u8; 1],
}

fn delete_legacy_watchdog_tasks_com() {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler};
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::BSTR;

    let _com = wallpaper::ComApartmentGuard::enter();
    // SAFETY: TaskScheduler is a standard in-proc Windows COM class initialized on this apartment.
    let service: ITaskService = match unsafe {
        CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
    } {
        Ok(s) => s,
        Err(_) => return,
    };
    let empty = VARIANT::default();
    // SAFETY: empty VARIANT connects to the local Task Scheduler service as current user.
    if unsafe { service.Connect(&empty, &empty, &empty, &empty) }.is_err() {
        return;
    }
    // SAFETY: deletes legacy watchdog task names if present; ignores not-found errors.
    if let Ok(root) = unsafe { service.GetFolder(&BSTR::from("\\")) } {
        let _ = unsafe { root.DeleteTask(&BSTR::from("OcasumDaemon"), 0) };
    }
    // SAFETY: removes legacy \Ocasum\OcasumDaemon task if present.
    if let Ok(folder) = unsafe { service.GetFolder(&BSTR::from("\\Ocasum")) } {
        let _ = unsafe { folder.DeleteTask(&BSTR::from("OcasumDaemon"), 0) };
    }
}

struct DaemonState {
    cfg: Config,
    started_at: Instant,
    mem_log_enabled: bool,
    tray_visible: bool,
    last_on_ac: bool,
    pending_auto_target: Option<ThemeMode>,
    pending_auto_source: SwitchSource,
    pending_taskbar_mode: Option<ThemeMode>,
    notify_deferred_target: Option<ThemeMode>,
    notify_deferred_source: SwitchSource,
    notify_due_epoch: u64,
    als_candidate_mode: Option<ThemeMode>,
    als_candidate_count: u8,
    msg_reload: u32,
    msg_toggle: u32,
    msg_light: u32,
    msg_dark: u32,
    msg_reset_auto: u32,
    msg_postpone: u32,
    msg_quit: u32,
    msg_control: u32,
    power_notify_handle: usize,
    control_handle: Option<control_server::DaemonControlHandle>,
    control_hub: Option<ocasum_core::control::EventHub>,
}

thread_local! {
    static STATE: RefCell<Option<DaemonState>> = const { RefCell::new(None) };
}

#[cold]
#[inline(never)]
fn enable_eco_qos_and_low_priority() {
    // SAFETY: GetCurrentProcess returns a pseudo-handle valid for the lifetime of this process.
    let proc = unsafe { GetCurrentProcess() };
    // SAFETY: proc is the current process pseudo-handle.
    unsafe {
        SetPriorityClass(proc, BELOW_NORMAL_PRIORITY_CLASS);
    }
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    };
    // SAFETY: state matches PROCESS_POWER_THROTTLING_STATE layout and size for ProcessPowerThrottling.
    unsafe {
        let _ = SetProcessInformation(
            proc,
            ProcessPowerThrottling,
            &state as *const PROCESS_POWER_THROTTLING_STATE as *const std::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

fn trim_working_set() {
    // SAFETY: GetCurrentProcess returns a valid pseudo-handle for K32EmptyWorkingSet.
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

fn find_daemon_window() -> HWND {
    let cls = to_wide(WINDOW_CLASS);
    unsafe { FindWindowW(cls.as_ptr(), null()) }
}

fn find_daemon_pid() -> Option<u32> {
    let hwnd = find_daemon_window();
    if hwnd.is_null() {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid != 0 { Some(pid) } else { None }
}

fn refresh_detected_monitors() {
    let monitors = wallpaper::enumerate_monitors();
    if let Err(e) = update_daemon_status(env!("OCASUM_VERSION"), |st| {
        st.detected_monitors = monitors;
    }) {
        tracing::warn!(error = %e, "failed to record detected monitors");
    }
}

const OCASUM_APP_ID: &str = "JoseIgnacioGC.Ocasum";

fn ensure_toast_app_id_registered() {
    let subkey = format!(r"Software\Classes\AppUserModelId\{OCASUM_APP_ID}");
    if let Err(e) = ocasum_core::win32::set_reg_sz(&subkey, Some("DisplayName"), "Ocasum") {
        tracing::warn!(error = %e, "failed to register toast display name");
    }
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let mut candidates = vec![
            dir.join("ocasum.ico"),
            dir.join("assets").join("ocasum.ico"),
        ];
        if let Some(root) = dir.parent().and_then(|p| p.parent()) {
            candidates.push(root.join("assets").join("ocasum.ico"));
        }
        if let Some(ico) = candidates.into_iter().find(|p| p.exists()) {
            let uri = ico.to_string_lossy();
            if let Err(e) = ocasum_core::win32::set_reg_sz(&subkey, Some("IconUri"), &uri) {
                tracing::warn!(error = %e, "failed to register toast icon uri");
            }
        }
    }
}

fn show_pre_switch_toast(grace_min: u32) {
    let body = format!("Switching theme in {grace_min} min");
    thread::spawn(move || {
        ensure_toast_app_id_registered();
        if let Err(e) = Toast::new(OCASUM_APP_ID)
            .title("Ocasum")
            .text1(&body)
            .duration(ToastDuration::Short)
            .show()
        {
            tracing::warn!(error = %e, "failed to display pre-switch toast");
        }
    });
}

fn is_polling_schedule(mode: ScheduleMode) -> bool {
    matches!(mode, ScheduleMode::NightLight | ScheduleMode::AmbientSensor)
}

fn disable_all_active_schedules_and_tasks(
    hwnd: HWND,
    state: &mut DaemonState,
    keep_pause_hotkey: bool,
) {
    unsafe {
        KillTimer(hwnd, TIMER_SCHEDULE_ID);
        KillTimer(hwnd, TIMER_CONDITION_ID);
        KillTimer(hwnd, TIMER_TASKBAR_ID);
        KillTimer(hwnd, TIMER_AC_RESUME_ID);
        KillTimer(hwnd, TIMER_DISPLAY_ID);
    }
    state.pending_auto_target = None;
    state.pending_taskbar_mode = None;
    state.notify_deferred_target = None;
    state.als_candidate_mode = None;
    state.als_candidate_count = 0;
    conditions::ensure_gpu_sampler(false, state.cfg.gpu_sample_secs);
    if keep_pause_hotkey {
        hotkeys::update_hotkeys(hwnd, &state.cfg);
    } else {
        hotkeys::unregister_all_hotkeys(hwnd);
    }
    if let Err(e) = sync_daemon_autostart(state.cfg.autostart && !state.cfg.paused, None) {
        tracing::warn!(error = %e, "failed to sync autostart state");
    }
    tray::remove_tray(hwnd, &mut state.tray_visible);
    thread::spawn(|| {
        delete_legacy_watchdog_tasks_com();
    });
    tracing::info!(
        paused = state.cfg.paused,
        keep_pause_hotkey,
        "disabled active schedules, timers, GPU sampler, and external tasks"
    );
}

fn current_state_tag(cfg: &Config) -> &'static str {
    if cfg.paused {
        "paused"
    } else {
        match cfg.force_mode {
            ForceMode::NoForce => "active",
            ForceMode::Light => "forced_light",
            ForceMode::Dark => "forced_dark",
        }
    }
}

fn record_telemetry_sample(state: &DaemonState, reason: &str) {
    if !state.mem_log_enabled {
        return;
    }
    let tag = current_state_tag(&state.cfg);
    if let Some(snap) =
        telemetry::sample_current_process("daemon", env!("OCASUM_VERSION"), tag, state.started_at)
    {
        tracing::debug!(
            reason,
            state = tag,
            working_set_kb = snap.working_set_kb,
            peak_working_set_kb = snap.peak_working_set_kb,
            private_bytes_kb = snap.private_bytes_kb,
            handles = snap.handles,
            gdi = snap.gdi_objects,
            user = snap.user_objects,
            uptime_secs = snap.uptime_secs,
            "telemetry snapshot"
        );
        if let Err(e) = telemetry::append_memory_sample(&snap) {
            tracing::warn!(error = %e, "failed to append memory telemetry sample");
        }
    }
}

pub(crate) fn arm_display_timer(hwnd: HWND, next_ms: Option<u32>) {
    // SAFETY: hwnd is the daemon's own top-level message window.
    unsafe {
        KillTimer(hwnd, TIMER_DISPLAY_ID);
    }
    if let Some(ms) = next_ms {
        // SAFETY: ms is bounded and TIMER_DISPLAY_ID is a constant timer ID.
        unsafe {
            SetTimer(hwnd, TIMER_DISPLAY_ID, ms.max(1000), None);
        }
    }
}

pub(crate) fn sync_display(hwnd: HWND, state: &DaemonState, force: bool) {
    if state.cfg.paused {
        arm_display_timer(hwnd, None);
        return;
    }
    let active_mode = match state.cfg.force_mode {
        ForceMode::Light => ThemeMode::Light,
        ForceMode::Dark => ThemeMode::Dark,
        ForceMode::NoForce => theme::current_mode(),
    };
    let next_ms = display::apply_display_for_state(active_mode, &state.cfg, force, state.started_at);
    arm_display_timer(hwnd, next_ms);
}

fn apply_with_taskbar_timer(
    hwnd: HWND,
    state: &mut DaemonState,
    mode: ThemeMode,
    source: SwitchSource,
) {
    unsafe {
        KillTimer(hwnd, TIMER_TASKBAR_ID);
    }
    state.pending_taskbar_mode = None;
    let defer = {
        let _span = tracing::info_span!(
            target: "ocasum::daemon::theme",
            "switch_theme",
            mode = mode.as_str(),
            source = source.as_str()
        )
        .entered();
        theme::apply_mode(mode, &state.cfg, source)
    };
    sync_display(hwnd, state, false);
    if let Some(hub) = state.control_hub.as_ref() {
        hub.publish(
            "daemon",
            "switch_finished",
            serde_json::json!({
                "mode": mode.as_str(),
                "source": source.as_str(),
                "deferred_taskbar": defer
            }),
        );
    }
    if defer {
        state.pending_taskbar_mode = Some(mode);
        unsafe {
            SetTimer(
                hwnd,
                TIMER_TASKBAR_ID,
                state.cfg.taskbar_switch_delay_ms,
                None,
            );
        }
    }
}

fn save_notify_state(target: Option<ThemeMode>, due_epoch: u64) {
    let target_str = target.map(|m| String::from(m.as_str())).unwrap_or_default();
    let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| {
        st.notify_deferred_target = target_str;
        st.notify_due_epoch = if target.is_some() { due_epoch } else { 0 };
    });
}

fn unregister_system_notifications(hwnd: HWND, state: &mut DaemonState) {
    if state.power_notify_handle != 0 {
        let h = state.power_notify_handle as HPOWERNOTIFY;
        state.power_notify_handle = 0;
        // SAFETY: handle was returned by RegisterPowerSettingNotification and cleared once.
        unsafe {
            UnregisterPowerSettingNotification(h);
        }
    }
    // SAFETY: hwnd is the daemon's own top-level window registered via WTSRegisterSessionNotification.
    unsafe {
        WTSUnRegisterSessionNotification(hwnd);
    }
}

fn schedule_taskbar_if_deferred(hwnd: HWND, state: &mut DaemonState, mode: ThemeMode, defer: bool) {
    if defer {
        state.pending_taskbar_mode = Some(mode);
        // SAFETY: hwnd is valid and TIMER_TASKBAR_ID is a constant timer ID.
        unsafe {
            SetTimer(
                hwnd,
                TIMER_TASKBAR_ID,
                state.cfg.taskbar_switch_delay_ms,
                None,
            );
        }
    }
}

fn arm_override_timer(hwnd: HWND, cfg: &Config) {
    unsafe {
        KillTimer(hwnd, TIMER_SCHEDULE_ID);
    }
    if cfg.paused || cfg.manual_override_until_epoch == 0 {
        return;
    }
    let now = conditions::now_unix_secs();
    let rem_secs = cfg.manual_override_until_epoch.saturating_sub(now).max(1);
    let ms = (rem_secs.min(86_400) as u32)
        .saturating_mul(1000)
        .saturating_add(500);
    unsafe {
        SetTimer(hwnd, TIMER_SCHEDULE_ID, ms, None);
    }
}

fn apply_forced(hwnd: HWND, state: &mut DaemonState, mode: ThemeMode, source: SwitchSource) {
    state.cfg.force_mode = match mode {
        ThemeMode::Light => ForceMode::Light,
        ThemeMode::Dark => ForceMode::Dark,
    };
    if state.cfg.schedule_enabled
        && matches!(source, SwitchSource::Manual | SwitchSource::Hotkey)
    {
        let now = conditions::now_unix_secs();
        let ms = solar::ms_until_next_transition(
            &state.cfg,
            sensors::cached_geo_coords(),
            now,
        );
        let delta_secs = ((ms as u64).div_ceil(1000)).max(1);
        state.cfg.manual_override_until_epoch = now.saturating_add(delta_secs);
    } else {
        state.cfg.manual_override_until_epoch = 0;
    }
    if let Err(e) = save_config(&state.cfg) {
        let msg = e.to_string();
        tracing::error!(error = %msg, "save_config failed in apply_forced");
        let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| st.last_error = msg);
    }
    state.pending_auto_target = None;
    state.notify_deferred_target = None;
    state.notify_due_epoch = 0;
    save_notify_state(None, 0);
    state.als_candidate_mode = None;
    state.als_candidate_count = 0;
    unsafe {
        KillTimer(hwnd, TIMER_SCHEDULE_ID);
        KillTimer(hwnd, TIMER_CONDITION_ID);
        KillTimer(hwnd, TIMER_AC_RESUME_ID);
    }
    apply_with_taskbar_timer(hwnd, state, mode, source);
    if state.cfg.manual_override_until_epoch > 0 {
        arm_override_timer(hwnd, &state.cfg);
    }
}

fn postpone_next(hwnd: HWND, state: &mut DaemonState) {
    let duration_secs = state.cfg.postpone_duration_secs();
    let now = conditions::now_unix_secs();
    let until = now.saturating_add(duration_secs);
    state.cfg.postponed_until_epoch = until;
    state.notify_deferred_target = None;
    if let Err(e) = save_config(&state.cfg) {
        let msg = e.to_string();
        tracing::error!(error = %msg, "save_config failed in postpone_next");
        let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| st.last_error = msg);
    }
    tracing::info!(
        hours = state.cfg.postpone_hours,
        minutes = state.cfg.postpone_minutes,
        duration_secs,
        "postponed switches"
    );
    arm_schedule_timer(hwnd, &state.cfg);
}

fn arm_schedule_timer(hwnd: HWND, cfg: &Config) {
    unsafe {
        KillTimer(hwnd, TIMER_SCHEDULE_ID);
    }
    if cfg.schedule_enabled && !cfg.paused && cfg.force_mode == ForceMode::NoForce {
        if is_polling_schedule(cfg.schedule_mode) {
            unsafe {
                SetTimer(hwnd, TIMER_CONDITION_ID, 30_000, None);
            }
        } else {
            let ms = solar::ms_until_next_transition(
                cfg,
                sensors::cached_geo_coords(),
                conditions::now_unix_secs(),
            );
            unsafe {
                SetTimer(hwnd, TIMER_SCHEDULE_ID, ms, None);
            }
        }
    }
}

fn try_auto_apply(
    hwnd: HWND,
    state: &mut DaemonState,
    target: ThemeMode,
    source: SwitchSource,
    catch_up_ignore_idle: bool,
) {
    if state.cfg.paused || state.cfg.force_mode != ForceMode::NoForce {
        return;
    }
    if conditions::is_postponed(&state.cfg) {
        state.pending_auto_target = Some(target);
        state.pending_auto_source = source;
        unsafe {
            KillTimer(hwnd, TIMER_CONDITION_ID);
        }
        arm_schedule_timer(hwnd, &state.cfg);
        return;
    }
    let blocked = if catch_up_ignore_idle && state.cfg.require_idle {
        let mut tmp = state.cfg.clone();
        tmp.require_idle = false;
        conditions::should_block_for_runtime_conditions(&tmp)
    } else {
        conditions::should_block_for_runtime_conditions(&state.cfg)
    };
    if blocked {
        state.pending_auto_target = Some(target);
        state.pending_auto_source = source;
        unsafe {
            SetTimer(hwnd, TIMER_CONDITION_ID, 30_000, None);
        }
        return;
    }
    state.pending_auto_target = None;
    if theme::current_mode() == target {
        if state.notify_deferred_target.is_some() {
            state.notify_deferred_target = None;
            state.notify_due_epoch = 0;
            save_notify_state(None, 0);
        }
        if !(state.cfg.schedule_enabled
            && !state.cfg.paused
            && is_polling_schedule(state.cfg.schedule_mode))
        {
            unsafe {
                KillTimer(hwnd, TIMER_CONDITION_ID);
            }
        }
        let (_, defer) = theme::reconcile_state(target, &state.cfg);
        schedule_taskbar_if_deferred(hwnd, state, target, defer);
        return;
    }
    if state.cfg.notify_before_switch && state.cfg.notify_grace_min > 0 {
        let now = conditions::now_unix_secs();
        if state.notify_deferred_target == Some(target) {
            if now < state.notify_due_epoch {
                unsafe {
                    SetTimer(hwnd, TIMER_CONDITION_ID, 15_000, None);
                }
                return;
            }
            state.notify_deferred_target = None;
            state.notify_due_epoch = 0;
            save_notify_state(None, 0);
        } else {
            let due = now.saturating_add((state.cfg.notify_grace_min as u64).saturating_mul(60));
            state.notify_deferred_target = Some(target);
            state.notify_deferred_source = source;
            state.notify_due_epoch = due;
            save_notify_state(Some(target), due);
            show_pre_switch_toast(state.cfg.notify_grace_min);
            tracing::info!(
                target = target.as_str(),
                grace_min = state.cfg.notify_grace_min,
                "pre-switch toast shown"
            );
            unsafe {
                SetTimer(hwnd, TIMER_CONDITION_ID, 15_000, None);
            }
            return;
        }
    } else if state.notify_deferred_target.is_some() {
        state.notify_deferred_target = None;
        state.notify_due_epoch = 0;
        save_notify_state(None, 0);
    }
    if !(state.cfg.schedule_enabled
        && !state.cfg.paused
        && is_polling_schedule(state.cfg.schedule_mode))
    {
        unsafe {
            KillTimer(hwnd, TIMER_CONDITION_ID);
        }
    }
    apply_with_taskbar_timer(hwnd, state, target, source);
}

fn resolve_als_debounced(state: &mut DaemonState) -> (bool, Option<ThemeMode>) {
    let Some(reading) = sensors::read_als_mode(&state.cfg) else {
        state.als_candidate_mode = None;
        state.als_candidate_count = 0;
        return (false, None);
    };
    if state.als_candidate_mode == Some(reading) {
        state.als_candidate_count = state.als_candidate_count.saturating_add(1);
    } else {
        state.als_candidate_mode = Some(reading);
        state.als_candidate_count = 1;
    }
    if state.als_candidate_count >= ALS_DEBOUNCE_SAMPLES {
        (true, Some(reading))
    } else {
        (true, None)
    }
}

fn evaluate_power_and_schedule(
    hwnd: HWND,
    state: &mut DaemonState,
    source: SwitchSource,
    catch_up_ignore_idle: bool,
) {
    if state.cfg.paused {
        return;
    }
    if state.cfg.force_mode != ForceMode::NoForce {
        let now = conditions::now_unix_secs();
        if state.cfg.manual_override_until_epoch > 0 && now >= state.cfg.manual_override_until_epoch
        {
            tracing::info!("manual override expired; resuming schedule");
            state.cfg.force_mode = ForceMode::NoForce;
            state.cfg.manual_override_until_epoch = 0;
            let _ = save_config(&state.cfg);
        } else {
            let forced_mode = match state.cfg.force_mode {
                ForceMode::Light => ThemeMode::Light,
                ForceMode::Dark => ThemeMode::Dark,
                ForceMode::NoForce => theme::current_mode(),
            };
            let (_, defer) = theme::reconcile_state(forced_mode, &state.cfg);
            schedule_taskbar_if_deferred(hwnd, state, forced_mode, defer);
            if state.cfg.manual_override_until_epoch > 0 {
                arm_override_timer(hwnd, &state.cfg);
            }
            return;
        }
    }
    sensors::refresh_geolocation_if_needed(&state.cfg);
    if conditions::power_forces_dark(&state.cfg) {
        let eff_source = match source {
            SwitchSource::Resume => SwitchSource::Resume,
            _ => SwitchSource::Battery,
        };
        try_auto_apply(hwnd, state, ThemeMode::Dark, eff_source, catch_up_ignore_idle);
        arm_schedule_timer(hwnd, &state.cfg);
        return;
    }
    if state.cfg.schedule_enabled {
        let target = if state.cfg.schedule_mode == ScheduleMode::AmbientSensor {
            match resolve_als_debounced(state) {
                (_, Some(m)) => m,
                (true, None) => {
                    arm_schedule_timer(hwnd, &state.cfg);
                    return;
                }
                (false, None) => {
                    solar::scheduled_mode_fallback(&state.cfg, sensors::cached_geo_coords(), None)
                }
            }
        } else {
            state.als_candidate_mode = None;
            state.als_candidate_count = 0;
            solar::scheduled_mode_fallback(&state.cfg, sensors::cached_geo_coords(), None)
        };
        try_auto_apply(hwnd, state, target, source, catch_up_ignore_idle);
        arm_schedule_timer(hwnd, &state.cfg);
    } else {
        let cur = theme::current_mode();
        let (_, defer) = theme::reconcile_state(cur, &state.cfg);
        schedule_taskbar_if_deferred(hwnd, state, cur, defer);
    }
}

fn reset_to_auto(hwnd: HWND, state: &mut DaemonState) {
    state.cfg.force_mode = ForceMode::NoForce;
    state.cfg.manual_override_until_epoch = 0;
    state.notify_deferred_target = None;
    state.notify_due_epoch = 0;
    save_notify_state(None, 0);
    if let Err(e) = save_config(&state.cfg) {
        let msg = e.to_string();
        tracing::error!(error = %msg, "save_config failed in reset_to_auto");
        let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| st.last_error = msg);
    }
    tracing::info!("reset force_mode to auto");
    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
}

fn toggle_paused(hwnd: HWND, state: &mut DaemonState) {
    state.cfg.paused = !state.cfg.paused;
    if let Err(e) = save_config(&state.cfg) {
        let msg = e.to_string();
        tracing::error!(error = %msg, "save_config failed in toggle_paused");
        let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| st.last_error = msg);
    }
    if state.cfg.paused {
        disable_all_active_schedules_and_tasks(hwnd, state, true);
    } else {
        let _ = sync_daemon_autostart(state.cfg.autostart, None);
        conditions::ensure_gpu_sampler(
            state.cfg.skip_on_games && state.cfg.gpu_gaming_enabled,
            state.cfg.gpu_sample_secs,
        );
        hotkeys::update_hotkeys(hwnd, &state.cfg);
        tray::sync_tray(hwnd, state.cfg.show_tray_icon, &mut state.tray_visible);
        tracing::info!("daemon resumed");
        evaluate_power_and_schedule(hwnd, state, SwitchSource::Resume, true);
        sync_display(hwnd, state, false);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_SETTINGCHANGE: u32 = 0x001A;
    if msg == WM_SETTINGCHANGE {
        // SAFETY: forward broadcast messages immediately without borrowing thread-local STATE to prevent re-entrant RefCell panics.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let handled = STATE.with(|cell| {
        let Ok(mut borrow) = cell.try_borrow_mut() else {
            tracing::warn!(msg, "skipped re-entrant wnd_proc message while STATE is borrowed");
            return false;
        };
        let Some(state) = borrow.as_mut() else {
            return false;
        };

        if msg == state.msg_reload {
            let prev_cfg = state.cfg.clone();
            state.cfg = load_config();
            logger::set_enabled("ocasum-daemon", state.cfg.logging_enabled);
            tracing::info!("config reloaded");
            refresh_detected_monitors();
            display::refresh_hardware_status();
            sensors::refresh_geolocation_if_needed(&state.cfg);
            tray::sync_tray(
                hwnd,
                state.cfg.show_tray_icon && !state.cfg.paused,
                &mut state.tray_visible,
            );
            state.als_candidate_mode = None;
            state.als_candidate_count = 0;
            if state.cfg.paused {
                disable_all_active_schedules_and_tasks(hwnd, state, true);
                #[cfg(not(feature = "dev-control"))]
                if state.cfg.pause_toggle_hotkeys.is_empty() {
                    tracing::info!("paused without pause hotkey; exiting background service");
                    unsafe {
                        PostMessageW(hwnd, state.msg_quit, 0, 0);
                    }
                }
            } else {
                let _ = sync_daemon_autostart(state.cfg.autostart, None);
                conditions::ensure_gpu_sampler(
                    state.cfg.skip_on_games && state.cfg.gpu_gaming_enabled,
                    state.cfg.gpu_sample_secs,
                );
                hotkeys::update_hotkeys(hwnd, &state.cfg);
                if state.cfg.force_mode != ForceMode::NoForce {
                    state.notify_deferred_target = None;
                    unsafe {
                        KillTimer(hwnd, TIMER_SCHEDULE_ID);
                        KillTimer(hwnd, TIMER_CONDITION_ID);
                        KillTimer(hwnd, TIMER_AC_RESUME_ID);
                    }
                    let active_mode = match state.cfg.force_mode {
                        ForceMode::Light => ThemeMode::Light,
                        ForceMode::Dark => ThemeMode::Dark,
                        ForceMode::NoForce => theme::current_mode(),
                    };
                    let defer = theme::apply_visual_diff(active_mode, &prev_cfg, &state.cfg);
                    if defer {
                        state.pending_taskbar_mode = Some(active_mode);
                        unsafe {
                            SetTimer(
                                hwnd,
                                TIMER_TASKBAR_ID,
                                state.cfg.taskbar_switch_delay_ms,
                                None,
                            );
                        }
                    }
                } else {
                    let prev_mode = theme::current_mode();
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                    if theme::current_mode() == prev_mode {
                        let defer = theme::apply_visual_diff(prev_mode, &prev_cfg, &state.cfg);
                        schedule_taskbar_if_deferred(hwnd, state, prev_mode, defer);
                    }
                }
                sync_display(hwnd, state, false);
            }
            return true;
        }
        if msg == state.msg_toggle {
            let next = theme::current_mode().toggled();
            apply_forced(hwnd, state, next, SwitchSource::Manual);
            return true;
        }
        if msg == state.msg_light {
            apply_forced(hwnd, state, ThemeMode::Light, SwitchSource::Manual);
            return true;
        }
        if msg == state.msg_dark {
            apply_forced(hwnd, state, ThemeMode::Dark, SwitchSource::Manual);
            return true;
        }
        if msg == state.msg_reset_auto {
            reset_to_auto(hwnd, state);
            return true;
        }
        if msg == state.msg_postpone {
            postpone_next(hwnd, state);
            return true;
        }
        if msg == state.msg_control {
            let pending = match state.control_handle.as_ref() {
                Some(h) => h.drain(),
                None => Vec::new(),
            };
            for item in pending {
                let resp = control_server::handle_request(hwnd, state, item.req);
                let _ = item.reply.send(resp);
            }
            return true;
        }
        if msg == state.msg_quit {
            tracing::info!("daemon exiting");
            record_telemetry_sample(state, "shutdown");
            theme::shutdown_grayscale_filter();
            disable_all_active_schedules_and_tasks(hwnd, state, false);
            unsafe {
                KillTimer(hwnd, TIMER_TELEMETRY_ID);
            }
            unregister_system_notifications(hwnd, state);
            tray::remove_tray(hwnd, &mut state.tray_visible);
            unsafe {
                PostQuitMessage(0);
            }
            return true;
        }

        match msg {
            WM_HOTKEY => {
                let id = wparam as i32;
                let max = hotkeys::MAX_HOTKEYS_PER_ACTION as i32;
                if (hotkeys::HOTKEY_TOGGLE_BASE..hotkeys::HOTKEY_TOGGLE_BASE + max).contains(&id) {
                    let next = theme::current_mode().toggled();
                    apply_forced(hwnd, state, next, SwitchSource::Hotkey);
                    true
                } else if (hotkeys::HOTKEY_LIGHT_BASE..hotkeys::HOTKEY_LIGHT_BASE + max)
                    .contains(&id)
                {
                    apply_forced(hwnd, state, ThemeMode::Light, SwitchSource::Hotkey);
                    true
                } else if (hotkeys::HOTKEY_DARK_BASE..hotkeys::HOTKEY_DARK_BASE + max).contains(&id)
                {
                    apply_forced(hwnd, state, ThemeMode::Dark, SwitchSource::Hotkey);
                    true
                } else if (hotkeys::HOTKEY_RESET_AUTO_BASE..hotkeys::HOTKEY_RESET_AUTO_BASE + max)
                    .contains(&id)
                {
                    reset_to_auto(hwnd, state);
                    true
                } else if (hotkeys::HOTKEY_POSTPONE_BASE..hotkeys::HOTKEY_POSTPONE_BASE + max)
                    .contains(&id)
                {
                    postpone_next(hwnd, state);
                    true
                } else if (hotkeys::HOTKEY_PAUSE_TOGGLE_BASE
                    ..hotkeys::HOTKEY_PAUSE_TOGGLE_BASE + max)
                    .contains(&id)
                {
                    toggle_paused(hwnd, state);
                    true
                } else {
                    false
                }
            }
            WM_TIMER if wparam == TIMER_SCHEDULE_ID => {
                evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                true
            }
            WM_TIMER if wparam == TIMER_CONDITION_ID => {
                if let Some(target) = state.notify_deferred_target {
                    let source = state.notify_deferred_source;
                    try_auto_apply(hwnd, state, target, source, false);
                } else if let Some(target) = state.pending_auto_target {
                    let source = state.pending_auto_source;
                    try_auto_apply(hwnd, state, target, source, false);
                } else if state.cfg.schedule_enabled
                    && !state.cfg.paused
                    && state.cfg.force_mode == ForceMode::NoForce
                    && is_polling_schedule(state.cfg.schedule_mode)
                {
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, false);
                } else {
                    unsafe {
                        KillTimer(hwnd, TIMER_CONDITION_ID);
                    }
                }
                true
            }
            WM_TIMER if wparam == TIMER_TASKBAR_ID => {
                unsafe {
                    KillTimer(hwnd, TIMER_TASKBAR_ID);
                }
                if let Some(mode) = state.pending_taskbar_mode.take() {
                    theme::apply_taskbar_accent(mode, &state.cfg);
                }
                true
            }
            WM_TIMER if wparam == TIMER_AC_RESUME_ID => {
                unsafe {
                    KillTimer(hwnd, TIMER_AC_RESUME_ID);
                }
                evaluate_power_and_schedule(hwnd, state, SwitchSource::Battery, false);
                true
            }
            WM_TIMER if wparam == TIMER_DISPLAY_ID => {
                sync_display(hwnd, state, false);
                true
            }
            WM_TIMER if wparam == TIMER_TELEMETRY_ID => {
                record_telemetry_sample(state, "periodic");
                true
            }
            WM_TIMECHANGE => {
                tracing::info!("system clock or timezone changed; re-evaluating schedule");
                if !state.cfg.paused {
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule, true);
                    sync_display(hwnd, state, false);
                }
                true
            }
            WM_WTSSESSION_CHANGE if wparam == WTS_SESSION_UNLOCK => {
                tracing::info!("session unlocked; reconciling schedule and Windows theme");
                if !state.cfg.paused {
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Resume, true);
                    sync_display(hwnd, state, false);
                }
                true
            }
            WM_POWERBROADCAST
                if wparam == PBT_APMRESUMEAUTOMATIC || wparam == PBT_APMRESUMESUSPEND =>
            {
                state.last_on_ac = conditions::is_on_ac_power();
                if !state.cfg.paused {
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Resume, true);
                    sync_display(hwnd, state, false);
                }
                true
            }
            WM_POWERBROADCAST if wparam == PBT_POWERSETTINGCHANGE && lparam != 0 => {
                // SAFETY: lparam points to a PowerBroadcastSetting valid for the duration of WM_POWERBROADCAST.
                let setting = unsafe { &*(lparam as *const PowerBroadcastSetting) };
                if guid_eq(&setting.power_setting, &GUID_CONSOLE_DISPLAY_STATE)
                    && setting.data_length >= 1
                    && setting.data[0] != 0
                {
                    tracing::info!("console display turned on; reconciling schedule and theme");
                    if !state.cfg.paused {
                        evaluate_power_and_schedule(hwnd, state, SwitchSource::Resume, true);
                        sync_display(hwnd, state, false);
                    }
                }
                true
            }
            WM_POWERBROADCAST if wparam == PBT_APMPOWERSTATUSCHANGE => {
                let now_on_ac = conditions::is_on_ac_power();
                let plugged_in = !state.last_on_ac && now_on_ac;
                state.last_on_ac = now_on_ac;
                if state.cfg.paused || state.cfg.force_mode != ForceMode::NoForce {
                    return true;
                }
                if plugged_in && state.cfg.ac_resume_delay_secs > 0 {
                    unsafe {
                        KillTimer(hwnd, TIMER_AC_RESUME_ID);
                        SetTimer(
                            hwnd,
                            TIMER_AC_RESUME_ID,
                            state.cfg.ac_resume_delay_secs.saturating_mul(1000),
                            None,
                        );
                    }
                    tracing::info!(
                        delay_secs = state.cfg.ac_resume_delay_secs,
                        "AC power restored; delaying re-evaluation"
                    );
                } else {
                    unsafe {
                        KillTimer(hwnd, TIMER_AC_RESUME_ID);
                    }
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Battery, false);
                }
                true
            }
            tray::WM_TRAY_ICON => {
                let ev = (lparam & 0xFFFF) as u32;
                if ev == WM_RBUTTONUP {
                    tray::show_tray_menu(hwnd);
                } else if ev == WM_LBUTTONUP {
                    tray::launch_ui();
                }
                true
            }
            WM_COMMAND => {
                let id = wparam & 0xFFFF;
                match id {
                    tray::MENU_OPEN_UI => tray::launch_ui(),
                    tray::MENU_QUIT => {
                        tracing::info!("daemon exiting from tray");
                        record_telemetry_sample(state, "tray_quit");
                        theme::shutdown_grayscale_filter();
                        tray::close_open_ui();
                        disable_all_active_schedules_and_tasks(hwnd, state, false);
                        unsafe {
                            KillTimer(hwnd, TIMER_TELEMETRY_ID);
                        }
                        unregister_system_notifications(hwnd, state);
                        tray::remove_tray(hwnd, &mut state.tray_visible);
                        unsafe {
                            PostQuitMessage(0);
                        }
                    }
                    _ => {}
                }
                true
            }
            WM_DESTROY => {
                theme::shutdown_grayscale_filter();
                disable_all_active_schedules_and_tasks(hwnd, state, false);
                unsafe {
                    KillTimer(hwnd, TIMER_TELEMETRY_ID);
                }
                unregister_system_notifications(hwnd, state);
                tray::remove_tray(hwnd, &mut state.tray_visible);
                unsafe {
                    PostQuitMessage(0);
                }
                true
            }
            _ => false,
        }
    });

    if handled {
        0
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[derive(Serialize)]
struct DiagnoseReport {
    version: String,
    daemon_exe: String,
    config_path: String,
    config_exists: bool,
    status_path: String,
    logs_dir: String,
    crashes_dir: String,
    paused: bool,
    autostart_configured: bool,
    autostart_registry_present: bool,
    schedule_enabled: bool,
    schedule_mode: String,
    force_mode: String,
    logging_enabled: bool,
    daemon_pid: Option<u32>,
    ui_pids: Vec<u32>,
    recent_log_files: Vec<String>,
    crash_files: Vec<String>,
    last_error: String,
    hotkey_conflicts: Vec<String>,
    detected_monitors: Vec<(String, String)>,
}

fn list_dir_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

fn build_diagnose_report(cfg: &Config) -> DiagnoseReport {
    let st = load_daemon_status(env!("OCASUM_VERSION"));
    let daemon_exe = env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let cfg_p = config_path();
    let st_p = status_path();
    let logs_p = logs_dir();
    let crash_p = ocasum_core::config::crashes_dir();
    DiagnoseReport {
        version: String::from(env!("OCASUM_VERSION")),
        daemon_exe,
        config_path: cfg_p.to_string_lossy().to_string(),
        config_exists: cfg_p.exists(),
        status_path: st_p.to_string_lossy().to_string(),
        logs_dir: logs_p.to_string_lossy().to_string(),
        crashes_dir: crash_p.to_string_lossy().to_string(),
        paused: cfg.paused,
        autostart_configured: cfg.autostart,
        autostart_registry_present: has_hkcu_run_entry("OcasumDaemon"),
        schedule_enabled: cfg.schedule_enabled,
        schedule_mode: format!("{:?}", cfg.schedule_mode),
        force_mode: format!("{:?}", cfg.force_mode),
        logging_enabled: cfg.logging_enabled,
        daemon_pid: find_daemon_pid(),
        ui_pids: tray::collect_ui_pids(),
        recent_log_files: list_dir_names(&logs_p),
        crash_files: list_dir_names(&crash_p),
        last_error: st.last_error,
        hotkey_conflicts: st.hotkey_conflicts,
        detected_monitors: st.detected_monitors,
    }
}

fn print_stdout(text: &str) {
    let _ = io::stdout().write_all(text.as_bytes());
    if !text.ends_with('\n') {
        let _ = io::stdout().write_all(b"\n");
    }
    let _ = io::stdout().flush();
}

fn handle_cli_actions(cli: &DaemonCli) -> bool {
    let hwnd = find_daemon_window();
    let mut cfg = load_config();

    if cli.agent_manifest {
        let manifest = control_server::build_manifest(cfg.automation_api);
        print_stdout(
            &serde_json::to_string_pretty(&manifest).unwrap_or_else(|_| String::from("{}")),
        );
        return true;
    }

    if cli.reset_stats {
        match telemetry::reset_memory_stats() {
            Ok(()) => print_stdout("Cleared recorded memory telemetry history."),
            Err(e) => print_stdout(&format!("Failed to clear telemetry history: {e}")),
        }
        return true;
    }

    if cli.stats {
        let live_daemon = find_daemon_pid().and_then(|pid| {
            telemetry::sample_pid(pid, "daemon", env!("OCASUM_VERSION"), "running")
        });
        let live_ui = tray::collect_ui_pids().into_iter().next().and_then(|pid| {
            telemetry::sample_pid(pid, "ui", env!("OCASUM_VERSION"), "running")
        });
        let report = telemetry::build_stats_report(cli.days, live_daemon, live_ui);
        print_stdout(&telemetry::format_stats_report(&report, cli.json));
        return true;
    }

    if cli.diagnose {
        let report = build_diagnose_report(&cfg);
        if cli.json {
            print_stdout(&serde_json::to_string_pretty(&report).unwrap_or_else(|_| String::from("{}")));
        } else {
            let text =
                toml::to_string_pretty(&load_daemon_status(env!("OCASUM_VERSION"))).unwrap_or_default();
            print_stdout(&format!(
                "Ocasum Daemon v{}\nExecutable: {}\nConfig: {} (exists={})\nLogs: {}\nCrashes: {}\nPaused: {}\nAutostart: cfg={} reg={}\nSchedule: enabled={} mode={} force={}\nDaemon PID: {:?}\nUI PIDs: {:?}\nLog files: {:?}\nCrash files: {:?}\n\n[status.toml]\n{}",
                report.version,
                report.daemon_exe,
                report.config_path,
                report.config_exists,
                report.logs_dir,
                report.crashes_dir,
                report.paused,
                report.autostart_configured,
                report.autostart_registry_present,
                report.schedule_enabled,
                report.schedule_mode,
                report.force_mode,
                report.daemon_pid,
                report.ui_pids,
                report.recent_log_files,
                report.crash_files,
                text
            ));
        }
        return true;
    }

    if cli.toggle {
        if !hwnd.is_null() {
            let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_TOGGLE_NOW").as_ptr()) };
            unsafe { PostMessageW(hwnd, m, 0, 0) };
        } else {
            let next = theme::current_mode().toggled();
            cfg.force_mode = match next {
                ThemeMode::Light => ForceMode::Light,
                ThemeMode::Dark => ForceMode::Dark,
            };
            let _ = save_config(&cfg);
            if theme::apply_mode(next, &cfg, SwitchSource::Manual) {
                theme::apply_taskbar_accent(next, &cfg);
            }
        }
        return true;
    }
    if cli.light {
        if !hwnd.is_null() {
            let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_APPLY_LIGHT").as_ptr()) };
            unsafe { PostMessageW(hwnd, m, 0, 0) };
        } else {
            cfg.force_mode = ForceMode::Light;
            let _ = save_config(&cfg);
            if theme::apply_mode(ThemeMode::Light, &cfg, SwitchSource::Manual) {
                theme::apply_taskbar_accent(ThemeMode::Light, &cfg);
            }
        }
        return true;
    }
    if cli.dark {
        if !hwnd.is_null() {
            let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_APPLY_DARK").as_ptr()) };
            unsafe { PostMessageW(hwnd, m, 0, 0) };
        } else {
            cfg.force_mode = ForceMode::Dark;
            let _ = save_config(&cfg);
            if theme::apply_mode(ThemeMode::Dark, &cfg, SwitchSource::Manual) {
                theme::apply_taskbar_accent(ThemeMode::Dark, &cfg);
            }
        }
        return true;
    }
    if cli.reset_auto {
        if !hwnd.is_null() {
            let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_RESET_AUTO").as_ptr()) };
            unsafe { PostMessageW(hwnd, m, 0, 0) };
        } else {
            cfg.force_mode = ForceMode::NoForce;
            let _ = save_config(&cfg);
            if !cfg.paused && cfg.schedule_enabled {
                let target = if conditions::power_forces_dark(&cfg) {
                    ThemeMode::Dark
                } else {
                    solar::scheduled_mode_fallback(&cfg, sensors::cached_geo_coords(), None)
                };
                if theme::apply_mode(target, &cfg, SwitchSource::Schedule) {
                    theme::apply_taskbar_accent(target, &cfg);
                }
            }
        }
        return true;
    }
    if cli.postpone {
        if !hwnd.is_null() {
            let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_POSTPONE").as_ptr()) };
            unsafe { PostMessageW(hwnd, m, 0, 0) };
        } else {
            let until = conditions::now_unix_secs().saturating_add(cfg.postpone_duration_secs());
            cfg.postponed_until_epoch = until;
            let _ = save_config(&cfg);
        }
        return true;
    }
    if cli.pause {
        cfg.paused = true;
        let _ = save_config(&cfg);
        let _ = sync_daemon_autostart(false, None);
        delete_legacy_watchdog_tasks_com();
        if !hwnd.is_null() {
            let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_RELOAD_CONFIG").as_ptr()) };
            unsafe { PostMessageW(hwnd, m, 0, 0) };
        }
        return true;
    }
    if cli.resume {
        cfg.paused = false;
        let _ = save_config(&cfg);
        let _ = sync_daemon_autostart(cfg.autostart, None);
        if !hwnd.is_null() {
            let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_RELOAD_CONFIG").as_ptr()) };
            unsafe { PostMessageW(hwnd, m, 0, 0) };
        }
        return true;
    }
    if cli.status {
        let st = load_daemon_status(env!("OCASUM_VERSION"));
        let text = if cli.json {
            serde_json::to_string_pretty(&st).unwrap_or_else(|_| String::from("{}"))
        } else {
            toml::to_string_pretty(&st).unwrap_or_default()
        };
        print_stdout(&text);
        return true;
    }
    if cli.reload {
        if !hwnd.is_null() {
            let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_RELOAD_CONFIG").as_ptr()) };
            unsafe { PostMessageW(hwnd, m, 0, 0) };
        }
        return true;
    }
    if cli.quit {
        if !hwnd.is_null() {
            let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_QUIT").as_ptr()) };
            unsafe { PostMessageW(hwnd, m, 0, 0) };
        }
        delete_legacy_watchdog_tasks_com();
        return true;
    }
    false
}

fn run_daemon(cli: DaemonCli, started_at: Instant) -> Result<()> {
    if handle_cli_actions(&cli) {
        return Ok(());
    }
    if !find_daemon_window().is_null() {
        return Ok(());
    }

    let _root_com = wallpaper::ComApartmentGuard::enter();
    enable_eco_qos_and_low_priority();

    let cfg = load_config();
    let resolved_level = cli.resolved_log_level(cfg.logging_enabled);
    logger::init(LogSettings {
        enabled: resolved_level.is_some(),
        level: resolved_level.unwrap_or(LevelFilter::OFF),
        json: cli.log_json,
        stdout: cli.log_stdout,
        file_stem: "ocasum-daemon",
    });
    logger::install_crash_hook("daemon", env!("OCASUM_VERSION"), started_at);
    tracing::info!(
        version = env!("OCASUM_VERSION"),
        paused = cfg.paused,
        schedule_mode = ?cfg.schedule_mode,
        logging_enabled = cfg.logging_enabled,
        "daemon started"
    );

    let mem_log_enabled = !cli.no_mem_log;
    let mem_interval_secs = cli.mem_interval.map(|s| s.max(5)).unwrap_or_else(|| {
        if cli.log_mem || cli.trace || cli.verbose > 0 || cfg.logging_enabled {
            DEFAULT_MEM_VERBOSE_SECS
        } else {
            DEFAULT_MEM_PASSIVE_SECS
        }
    });

    if cfg.paused {
        let _ = sync_daemon_autostart(false, None);
        delete_legacy_watchdog_tasks_com();
        conditions::ensure_gpu_sampler(false, cfg.gpu_sample_secs);
    } else {
        let _ = sync_daemon_autostart(cfg.autostart, None);
        delete_legacy_watchdog_tasks_com();
        conditions::ensure_gpu_sampler(
            cfg.skip_on_games && cfg.gpu_gaming_enabled,
            cfg.gpu_sample_secs,
        );
    }
    ensure_toast_app_id_registered();
    refresh_detected_monitors();
    display::refresh_hardware_status();
    sensors::refresh_geolocation_if_needed(&cfg);

    let msg_reload = unsafe { RegisterWindowMessageW(to_wide("OCASUM_RELOAD_CONFIG").as_ptr()) };
    let msg_toggle = unsafe { RegisterWindowMessageW(to_wide("OCASUM_TOGGLE_NOW").as_ptr()) };
    let msg_light = unsafe { RegisterWindowMessageW(to_wide("OCASUM_APPLY_LIGHT").as_ptr()) };
    let msg_dark = unsafe { RegisterWindowMessageW(to_wide("OCASUM_APPLY_DARK").as_ptr()) };
    let msg_reset_auto = unsafe { RegisterWindowMessageW(to_wide("OCASUM_RESET_AUTO").as_ptr()) };
    let msg_postpone = unsafe { RegisterWindowMessageW(to_wide("OCASUM_POSTPONE").as_ptr()) };
    let msg_quit = unsafe { RegisterWindowMessageW(to_wide("OCASUM_QUIT").as_ptr()) };
    let msg_control = unsafe { RegisterWindowMessageW(to_wide("OCASUM_CONTROL_WAKE").as_ptr()) };

    let hinstance = unsafe { GetModuleHandleW(null()) };
    let cls_w = to_wide(WINDOW_CLASS);
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: cls_w.as_ptr(),
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let title_w = to_wide("Ocasum Background Service");
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            cls_w.as_ptr(),
            title_w.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        )
    };
    anyhow::ensure!(!hwnd.is_null(), "failed to create hidden daemon window");

    let control_handle = control_server::DaemonControlHandle::start(hwnd, msg_control);
    let control_hub = control_handle.as_ref().map(|h| h.hub.clone());
    // SAFETY: hwnd is a valid top-level window alive until WM_DESTROY; GUID is static.
    let power_notify_handle = unsafe {
        RegisterPowerSettingNotification(
            hwnd,
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        )
    } as usize;
    // SAFETY: hwnd is valid for the current session.
    unsafe {
        WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
    }
    let saved_status = load_daemon_status(env!("OCASUM_VERSION"));
    let restored_notify_target = match saved_status.notify_deferred_target.as_str() {
        "light" => Some(ThemeMode::Light),
        "dark" => Some(ThemeMode::Dark),
        _ => None,
    };
    let restored_notify_due = if restored_notify_target.is_some() {
        saved_status.notify_due_epoch
    } else {
        0
    };

    STATE.with(|cell| {
        let mut st = DaemonState {
            cfg,
            started_at,
            mem_log_enabled,
            tray_visible: false,
            last_on_ac: conditions::is_on_ac_power(),
            pending_auto_target: None,
            pending_auto_source: SwitchSource::Schedule,
            pending_taskbar_mode: None,
            notify_deferred_target: restored_notify_target,
            notify_deferred_source: SwitchSource::Schedule,
            notify_due_epoch: restored_notify_due,
            als_candidate_mode: None,
            als_candidate_count: 0,
            msg_reload,
            msg_toggle,
            msg_light,
            msg_dark,
            msg_reset_auto,
            msg_postpone,
            msg_quit,
            msg_control,
            power_notify_handle,
            control_handle,
            control_hub,
        };
        hotkeys::update_hotkeys(hwnd, &st.cfg);
        tray::sync_tray(hwnd, st.cfg.show_tray_icon && !st.cfg.paused, &mut st.tray_visible);
        if !st.cfg.paused {
            evaluate_power_and_schedule(hwnd, &mut st, SwitchSource::Resume, true);
            sync_display(hwnd, &st, false);
        }
        record_telemetry_sample(&st, "startup");
        if st.mem_log_enabled {
            let interval_ms = mem_interval_secs
                .saturating_mul(1000)
                .min(u32::MAX as u64) as u32;
            unsafe {
                SetTimer(hwnd, TIMER_TELEMETRY_ID, interval_ms, None);
            }
        }
        *cell.borrow_mut() = Some(st);
    });
    trim_working_set();

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn main() {
    #[cfg(feature = "dhat-heap")]
    let _dhat_profiler = dhat::Profiler::new_heap();
    let started_at = Instant::now();
    if env::args_os().len() > 1 {
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    let cli = match DaemonCli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let code = e.exit_code();
            let _ = e.print();
            std::process::exit(code);
        }
    };
    if let Err(err) = run_daemon(cli, started_at).context("ocasum-daemon failed") {
        tracing::error!(error = ?err, "daemon terminated with error");
        std::process::exit(1);
    }
}
