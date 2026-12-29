#![windows_subsystem = "windows"]

mod conditions;
mod config;
mod logger;
mod theme;

use config::{
    Config, ForceMode, HotkeyBinding, ScheduleMode, SwitchSource, ThemeMode, load_config,
    load_status, save_config, sync_autostart, sync_watchdog_task, to_wide, update_status,
};
use std::cell::RefCell;
use std::env;
use std::io::{self, Write};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::thread;
use tauri_winrt_notification::{Duration as ToastDuration, Toast};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    EnumWindows, FindWindowW, GetCursorPos, GetMessageW, GetWindowThreadProcessId,
    IDI_APPLICATION, KillTimer, LoadIconW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, SetTimer,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE,
    WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_POWERBROADCAST, WM_RBUTTONUP, WM_TIMER,
    WNDCLASSW,
};

const WINDOW_CLASS: &str = "OcasumDaemonWindowClass";
const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;
const HOTKEY_TOGGLE_BASE: i32 = 100;
const HOTKEY_LIGHT_BASE: i32 = 200;
const HOTKEY_DARK_BASE: i32 = 300;
const HOTKEY_RESET_AUTO_BASE: i32 = 400;
const HOTKEY_POSTPONE_BASE: i32 = 500;
const HOTKEY_PAUSE_TOGGLE_BASE: i32 = 600;
const MAX_HOTKEYS_PER_ACTION: usize = 16;
const TIMER_SCHEDULE_ID: usize = 1;
const TIMER_CONDITION_ID: usize = 2;
const TIMER_TASKBAR_ID: usize = 3;
const TIMER_AC_RESUME_ID: usize = 4;
const WM_TRAY_ICON: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1001;
const MENU_OPEN_UI: usize = 2002;
const MENU_QUIT: usize = 2005;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
const PBT_APMPOWERSTATUSCHANGE: usize = 0x000A;
const ALS_DEBOUNCE_SAMPLES: u8 = 2;

struct DaemonState {
    cfg: Config,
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
}

thread_local! {
    static STATE: RefCell<Option<DaemonState>> = const { RefCell::new(None) };
}

fn find_daemon_window() -> HWND {
    let cls = to_wide(WINDOW_CLASS);
    unsafe { FindWindowW(cls.as_ptr(), null()) }
}

fn launch_ui() {
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("ocasum-ui.exe");
            if sibling.exists() {
                let _ = Command::new(sibling).spawn();
                return;
            }
            if let Some(root) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
                let alt = root
                    .join("ocasum-ui")
                    .join("target")
                    .join("release")
                    .join("ocasum-ui.exe");
                if alt.exists() {
                    let _ = Command::new(alt).spawn();
                }
            }
        }
    }
}

fn refresh_detected_monitors() {
    let monitors = theme::enumerate_monitors();
    update_status(|st| {
        st.detected_monitors = monitors;
    });
}

fn show_pre_switch_toast(grace_min: u32) {
    let body = format!("Switching theme in {} min", grace_min);
    thread::spawn(move || {
        let _ = Toast::new(Toast::POWERSHELL_APP_ID)
            .title("Ocasum")
            .text1(&body)
            .duration(ToastDuration::Short)
            .show();
    });
}

fn is_polling_schedule(mode: ScheduleMode) -> bool {
    matches!(mode, ScheduleMode::NightLight | ScheduleMode::AmbientSensor)
}

fn make_notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY_ICON;
    let hinst = unsafe { GetModuleHandleW(null()) };
    let custom = unsafe { LoadIconW(hinst, 1 as *const u16) };
    nid.hIcon = if !custom.is_null() {
        custom
    } else {
        unsafe { LoadIconW(null_mut(), IDI_APPLICATION) }
    };
    let tip = "Ocasum";
    for (dst, ch) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
        *dst = ch;
    }
    nid
}

fn update_tray(hwnd: HWND, state: &mut DaemonState) {
    if state.cfg.show_tray_icon && !state.tray_visible {
        let nid = make_notify_data(hwnd);
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &nid);
        }
        state.tray_visible = true;
    } else if !state.cfg.show_tray_icon && state.tray_visible {
        let nid = make_notify_data(hwnd);
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        state.tray_visible = false;
    }
}

fn unregister_all_hotkeys(hwnd: HWND) {
    unsafe {
        for i in 0..MAX_HOTKEYS_PER_ACTION as i32 {
            UnregisterHotKey(hwnd, HOTKEY_TOGGLE_BASE + i);
            UnregisterHotKey(hwnd, HOTKEY_LIGHT_BASE + i);
            UnregisterHotKey(hwnd, HOTKEY_DARK_BASE + i);
            UnregisterHotKey(hwnd, HOTKEY_RESET_AUTO_BASE + i);
            UnregisterHotKey(hwnd, HOTKEY_POSTPONE_BASE + i);
            UnregisterHotKey(hwnd, HOTKEY_PAUSE_TOGGLE_BASE + i);
        }
    }
}

fn register_hotkey_group(
    hwnd: HWND,
    base: i32,
    bindings: &[HotkeyBinding],
    conflicts: &mut Vec<String>,
) {
    for (i, hk) in bindings.iter().take(MAX_HOTKEYS_PER_ACTION).enumerate() {
        if hk.vk == 0 {
            continue;
        }
        let ok = unsafe { RegisterHotKey(hwnd, base + i as i32, hk.modifiers | MOD_NOREPEAT, hk.vk) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            let msg = if err == ERROR_HOTKEY_ALREADY_REGISTERED {
                format!("{} (already in use)", hk.format())
            } else {
                format!("{} (error {})", hk.format(), err)
            };
            logger::log(&format!("hotkey conflict: {}", msg));
            conflicts.push(msg);
        }
    }
}

fn update_hotkeys(hwnd: HWND, cfg: &Config) {
    unregister_all_hotkeys(hwnd);
    let mut conflicts: Vec<String> = Vec::new();
    if cfg.hotkey_enabled {
        register_hotkey_group(hwnd, HOTKEY_TOGGLE_BASE, &cfg.toggle_hotkeys, &mut conflicts);
        register_hotkey_group(
            hwnd,
            HOTKEY_LIGHT_BASE,
            &cfg.force_light_hotkeys,
            &mut conflicts,
        );
        register_hotkey_group(
            hwnd,
            HOTKEY_DARK_BASE,
            &cfg.force_dark_hotkeys,
            &mut conflicts,
        );
        register_hotkey_group(
            hwnd,
            HOTKEY_RESET_AUTO_BASE,
            &cfg.reset_auto_hotkeys,
            &mut conflicts,
        );
        register_hotkey_group(
            hwnd,
            HOTKEY_POSTPONE_BASE,
            &cfg.postpone_hotkeys,
            &mut conflicts,
        );
        register_hotkey_group(
            hwnd,
            HOTKEY_PAUSE_TOGGLE_BASE,
            &cfg.pause_toggle_hotkeys,
            &mut conflicts,
        );
    }
    update_status(|st| {
        st.hotkey_conflicts = conflicts;
    });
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
    let defer = theme::apply_mode(mode, &state.cfg, source);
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

fn apply_forced(hwnd: HWND, state: &mut DaemonState, mode: ThemeMode, source: SwitchSource) {
    state.cfg.force_mode = match mode {
        ThemeMode::Light => ForceMode::Light,
        ThemeMode::Dark => ForceMode::Dark,
    };
    if let Err(e) = save_config(&state.cfg) {
        logger::log(&format!("save_config failed: {}", e));
        update_status(|st| st.last_error = e);
    }
    state.pending_auto_target = None;
    state.notify_deferred_target = None;
    state.als_candidate_mode = None;
    state.als_candidate_count = 0;
    unsafe {
        KillTimer(hwnd, TIMER_SCHEDULE_ID);
        KillTimer(hwnd, TIMER_CONDITION_ID);
        KillTimer(hwnd, TIMER_AC_RESUME_ID);
    }
    apply_with_taskbar_timer(hwnd, state, mode, source);
}

fn postpone_next(state: &mut DaemonState) {
    let duration_secs = state.cfg.postpone_duration_secs();
    let until = conditions::now_unix_secs().saturating_add(duration_secs);
    state.cfg.postponed_until_epoch = until;
    state.notify_deferred_target = None;
    if let Err(e) = save_config(&state.cfg) {
        logger::log(&format!("save_config failed: {}", e));
        update_status(|st| st.last_error = e);
    }
    logger::log(&format!(
        "postponed switches for {}h {}m ({}s)",
        state.cfg.postpone_hours, state.cfg.postpone_minutes, duration_secs
    ));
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
            let ms = theme::ms_until_next_transition(cfg);
            unsafe {
                SetTimer(hwnd, TIMER_SCHEDULE_ID, ms, None);
            }
        }
    }
}

fn try_auto_apply(hwnd: HWND, state: &mut DaemonState, target: ThemeMode, source: SwitchSource) {
    if state.cfg.force_mode != ForceMode::NoForce {
        return;
    }
    if conditions::should_block_auto_switch(&state.cfg) {
        state.pending_auto_target = Some(target);
        state.pending_auto_source = source;
        unsafe {
            SetTimer(hwnd, TIMER_CONDITION_ID, 30_000, None);
        }
        return;
    }
    state.pending_auto_target = None;
    if theme::current_mode() == target {
        state.notify_deferred_target = None;
        if !(state.cfg.schedule_enabled
            && !state.cfg.paused
            && is_polling_schedule(state.cfg.schedule_mode))
        {
            unsafe {
                KillTimer(hwnd, TIMER_CONDITION_ID);
            }
        }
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
        } else {
            state.notify_deferred_target = Some(target);
            state.notify_deferred_source = source;
            state.notify_due_epoch =
                now.saturating_add((state.cfg.notify_grace_min as u64).saturating_mul(60));
            show_pre_switch_toast(state.cfg.notify_grace_min);
            logger::log(&format!(
                "pre-switch toast shown; deferring {} switch by {} min",
                target.as_str(),
                state.cfg.notify_grace_min
            ));
            unsafe {
                SetTimer(hwnd, TIMER_CONDITION_ID, 15_000, None);
            }
            return;
        }
    } else {
        state.notify_deferred_target = None;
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

fn resolve_als_debounced(state: &mut DaemonState) -> Option<ThemeMode> {
    let reading = theme::read_als_mode(&state.cfg)?;
    if state.als_candidate_mode == Some(reading) {
        state.als_candidate_count = state.als_candidate_count.saturating_add(1);
    } else {
        state.als_candidate_mode = Some(reading);
        state.als_candidate_count = 1;
    }
    if state.als_candidate_count >= ALS_DEBOUNCE_SAMPLES {
        Some(reading)
    } else {
        None
    }
}

fn evaluate_power_and_schedule(hwnd: HWND, state: &mut DaemonState, source: SwitchSource) {
    if state.cfg.paused || state.cfg.force_mode != ForceMode::NoForce {
        return;
    }
    theme::refresh_geolocation_if_needed(&state.cfg);
    if conditions::power_forces_dark(&state.cfg) {
        let eff_source = match source {
            SwitchSource::Resume => SwitchSource::Resume,
            _ => SwitchSource::Battery,
        };
        try_auto_apply(hwnd, state, ThemeMode::Dark, eff_source);
        arm_schedule_timer(hwnd, &state.cfg);
        return;
    }
    if state.cfg.schedule_enabled {
        let target = if state.cfg.schedule_mode == ScheduleMode::AmbientSensor {
            match resolve_als_debounced(state) {
                Some(m) => m,
                None => {
                    if theme::read_als_mode(&state.cfg).is_some() {
                        arm_schedule_timer(hwnd, &state.cfg);
                        return;
                    }
                    theme::scheduled_mode(&state.cfg)
                }
            }
        } else {
            state.als_candidate_mode = None;
            state.als_candidate_count = 0;
            theme::scheduled_mode(&state.cfg)
        };
        try_auto_apply(hwnd, state, target, source);
        arm_schedule_timer(hwnd, &state.cfg);
    }
}

fn reset_to_auto(hwnd: HWND, state: &mut DaemonState) {
    state.cfg.force_mode = ForceMode::NoForce;
    state.notify_deferred_target = None;
    if let Err(e) = save_config(&state.cfg) {
        logger::log(&format!("save_config failed: {}", e));
        update_status(|st| st.last_error = e);
    }
    logger::log("reset force_mode to auto");
    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule);
}

fn toggle_paused(hwnd: HWND, state: &mut DaemonState) {
    state.cfg.paused = !state.cfg.paused;
    if let Err(e) = save_config(&state.cfg) {
        logger::log(&format!("save_config failed: {}", e));
        update_status(|st| st.last_error = e);
    }
    if state.cfg.paused {
        state.pending_auto_target = None;
        state.notify_deferred_target = None;
        unsafe {
            KillTimer(hwnd, TIMER_SCHEDULE_ID);
            KillTimer(hwnd, TIMER_CONDITION_ID);
            KillTimer(hwnd, TIMER_AC_RESUME_ID);
        }
        logger::log("daemon paused");
    } else {
        logger::log("daemon resumed");
        evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule);
    }
}

fn collect_ui_pids() -> Vec<u32> {
    let mut pids = Vec::new();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap.is_null() || snap as isize == -1 {
        return pids;
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if name.eq_ignore_ascii_case("ocasum-ui.exe") {
                pids.push(entry.th32ProcessID);
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe {
        CloseHandle(snap);
    }
    pids
}

unsafe extern "system" fn close_matching_pid_window(hwnd: HWND, lparam: LPARAM) -> i32 {
    let pids = unsafe { &*(lparam as *const Vec<u32>) };
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid != 0 && pids.contains(&pid) {
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
    1
}

fn close_open_ui() {
    let pids = collect_ui_pids();
    if !pids.is_empty() {
        unsafe {
            EnumWindows(
                Some(close_matching_pid_window),
                &pids as *const Vec<u32> as LPARAM,
            );
        }
    }
}

fn show_tray_menu(hwnd: HWND) {
    let hmenu = unsafe { CreatePopupMenu() };
    if hmenu.is_null() {
        return;
    }
    let label_ui = to_wide("Open");
    let label_quit = to_wide("Exit");
    unsafe {
        AppendMenuW(hmenu, MF_STRING, MENU_OPEN_UI, label_ui.as_ptr());
        AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
        AppendMenuW(hmenu, MF_STRING, MENU_QUIT, label_quit.as_ptr());
        let mut pt: POINT = std::mem::zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(hmenu);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = STATE.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(state) = borrow.as_mut() else {
            return false;
        };

        if msg == state.msg_reload {
            state.cfg = load_config();
            logger::set_enabled(state.cfg.logging_enabled);
            logger::log("config reloaded");
            sync_autostart(state.cfg.autostart);
            sync_watchdog_task(state.cfg.autostart);
            conditions::ensure_gpu_sampler(
                state.cfg.skip_on_games && state.cfg.gpu_gaming_enabled,
                state.cfg.gpu_sample_secs,
            );
            refresh_detected_monitors();
            theme::refresh_geolocation_if_needed(&state.cfg);
            update_hotkeys(hwnd, &state.cfg);
            update_tray(hwnd, state);
            state.als_candidate_mode = None;
            state.als_candidate_count = 0;
            if state.cfg.paused || state.cfg.force_mode != ForceMode::NoForce {
                state.notify_deferred_target = None;
                unsafe {
                    KillTimer(hwnd, TIMER_SCHEDULE_ID);
                    KillTimer(hwnd, TIMER_CONDITION_ID);
                    KillTimer(hwnd, TIMER_AC_RESUME_ID);
                }
            } else {
                arm_schedule_timer(hwnd, &state.cfg);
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
            postpone_next(state);
            return true;
        }
        if msg == state.msg_quit {
            logger::log("daemon exiting");
            if state.tray_visible {
                let nid = make_notify_data(hwnd);
                unsafe {
                    Shell_NotifyIconW(NIM_DELETE, &nid);
                }
                state.tray_visible = false;
            }
            unsafe {
                PostQuitMessage(0);
            }
            return true;
        }

        match msg {
            WM_HOTKEY => {
                let id = wparam as i32;
                let max = MAX_HOTKEYS_PER_ACTION as i32;
                if (HOTKEY_TOGGLE_BASE..HOTKEY_TOGGLE_BASE + max).contains(&id) {
                    let next = theme::current_mode().toggled();
                    apply_forced(hwnd, state, next, SwitchSource::Hotkey);
                    true
                } else if (HOTKEY_LIGHT_BASE..HOTKEY_LIGHT_BASE + max).contains(&id) {
                    apply_forced(hwnd, state, ThemeMode::Light, SwitchSource::Hotkey);
                    true
                } else if (HOTKEY_DARK_BASE..HOTKEY_DARK_BASE + max).contains(&id) {
                    apply_forced(hwnd, state, ThemeMode::Dark, SwitchSource::Hotkey);
                    true
                } else if (HOTKEY_RESET_AUTO_BASE..HOTKEY_RESET_AUTO_BASE + max).contains(&id) {
                    reset_to_auto(hwnd, state);
                    true
                } else if (HOTKEY_POSTPONE_BASE..HOTKEY_POSTPONE_BASE + max).contains(&id) {
                    postpone_next(state);
                    true
                } else if (HOTKEY_PAUSE_TOGGLE_BASE..HOTKEY_PAUSE_TOGGLE_BASE + max).contains(&id) {
                    toggle_paused(hwnd, state);
                    true
                } else {
                    false
                }
            }
            WM_TIMER if wparam == TIMER_SCHEDULE_ID => {
                evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule);
                true
            }
            WM_TIMER if wparam == TIMER_CONDITION_ID => {
                if let Some(target) = state.notify_deferred_target {
                    let source = state.notify_deferred_source;
                    try_auto_apply(hwnd, state, target, source);
                } else if let Some(target) = state.pending_auto_target {
                    let source = state.pending_auto_source;
                    try_auto_apply(hwnd, state, target, source);
                } else if state.cfg.schedule_enabled
                    && !state.cfg.paused
                    && state.cfg.force_mode == ForceMode::NoForce
                    && is_polling_schedule(state.cfg.schedule_mode)
                {
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Schedule);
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
                evaluate_power_and_schedule(hwnd, state, SwitchSource::Battery);
                true
            }
            WM_POWERBROADCAST if wparam == PBT_APMRESUMEAUTOMATIC => {
                state.last_on_ac = conditions::is_on_ac_power();
                evaluate_power_and_schedule(hwnd, state, SwitchSource::Resume);
                true
            }
            WM_POWERBROADCAST if wparam == PBT_APMPOWERSTATUSCHANGE => {
                let now_on_ac = conditions::is_on_ac_power();
                let plugged_in = !state.last_on_ac && now_on_ac;
                state.last_on_ac = now_on_ac;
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
                    logger::log(&format!(
                        "AC power restored; delaying re-evaluation by {}s",
                        state.cfg.ac_resume_delay_secs
                    ));
                } else {
                    unsafe {
                        KillTimer(hwnd, TIMER_AC_RESUME_ID);
                    }
                    evaluate_power_and_schedule(hwnd, state, SwitchSource::Battery);
                }
                true
            }
            WM_TRAY_ICON => {
                let ev = (lparam & 0xFFFF) as u32;
                if ev == WM_RBUTTONUP {
                    show_tray_menu(hwnd);
                } else if ev == WM_LBUTTONUP {
                    launch_ui();
                }
                true
            }
            WM_COMMAND => {
                let id = wparam & 0xFFFF;
                match id {
                    MENU_OPEN_UI => launch_ui(),
                    MENU_QUIT => {
                        logger::log("daemon exiting from tray");
                        close_open_ui();
                        if state.tray_visible {
                            let nid = make_notify_data(hwnd);
                            unsafe {
                                Shell_NotifyIconW(NIM_DELETE, &nid);
                            }
                            state.tray_visible = false;
                        }
                        unsafe {
                            PostQuitMessage(0);
                        }
                    }
                    _ => {}
                }
                true
            }
            WM_DESTROY => {
                unregister_all_hotkeys(hwnd);
                unsafe {
                    KillTimer(hwnd, TIMER_SCHEDULE_ID);
                    KillTimer(hwnd, TIMER_CONDITION_ID);
                    KillTimer(hwnd, TIMER_TASKBAR_ID);
                    KillTimer(hwnd, TIMER_AC_RESUME_ID);
                }
                if state.tray_visible {
                    let nid = make_notify_data(hwnd);
                    unsafe {
                        Shell_NotifyIconW(NIM_DELETE, &nid);
                    }
                    state.tray_visible = false;
                }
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

fn handle_cli_command(arg: &str) -> bool {
    let hwnd = find_daemon_window();
    let mut cfg = load_config();
    match arg {
        "--toggle" => {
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
            true
        }
        "--light" => {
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
            true
        }
        "--dark" => {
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
            true
        }
        "--reset-auto" => {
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
                        theme::scheduled_mode(&cfg)
                    };
                    if theme::apply_mode(target, &cfg, SwitchSource::Schedule) {
                        theme::apply_taskbar_accent(target, &cfg);
                    }
                }
            }
            true
        }
        "--postpone" => {
            if !hwnd.is_null() {
                let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_POSTPONE").as_ptr()) };
                unsafe { PostMessageW(hwnd, m, 0, 0) };
            } else {
                let until = conditions::now_unix_secs().saturating_add(cfg.postpone_duration_secs());
                cfg.postponed_until_epoch = until;
                let _ = save_config(&cfg);
            }
            true
        }
        "--status" => {
            let st = load_status();
            if let Ok(text) = toml::to_string_pretty(&st) {
                let _ = io::stdout().write_all(text.as_bytes());
                let _ = io::stdout().flush();
            }
            true
        }
        "--reload" => {
            if !hwnd.is_null() {
                let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_RELOAD_CONFIG").as_ptr()) };
                unsafe { PostMessageW(hwnd, m, 0, 0) };
            }
            true
        }
        "--quit" => {
            if !hwnd.is_null() {
                let m = unsafe { RegisterWindowMessageW(to_wide("OCASUM_QUIT").as_ptr()) };
                unsafe { PostMessageW(hwnd, m, 0, 0) };
            }
            true
        }
        _ => false,
    }
}

fn main() {
    if let Some(arg) = env::args().nth(1) {
        if handle_cli_command(&arg) {
            return;
        }
    }

    if !find_daemon_window().is_null() {
        return;
    }

    let cfg = load_config();
    logger::set_enabled(cfg.logging_enabled);
    logger::log(&format!("daemon started v{}", env!("CARGO_PKG_VERSION")));
    sync_autostart(cfg.autostart);
    sync_watchdog_task(cfg.autostart);
    conditions::ensure_gpu_sampler(cfg.skip_on_games && cfg.gpu_gaming_enabled, cfg.gpu_sample_secs);
    refresh_detected_monitors();
    theme::refresh_geolocation_if_needed(&cfg);

    let msg_reload = unsafe { RegisterWindowMessageW(to_wide("OCASUM_RELOAD_CONFIG").as_ptr()) };
    let msg_toggle = unsafe { RegisterWindowMessageW(to_wide("OCASUM_TOGGLE_NOW").as_ptr()) };
    let msg_light = unsafe { RegisterWindowMessageW(to_wide("OCASUM_APPLY_LIGHT").as_ptr()) };
    let msg_dark = unsafe { RegisterWindowMessageW(to_wide("OCASUM_APPLY_DARK").as_ptr()) };
    let msg_reset_auto = unsafe { RegisterWindowMessageW(to_wide("OCASUM_RESET_AUTO").as_ptr()) };
    let msg_postpone = unsafe { RegisterWindowMessageW(to_wide("OCASUM_POSTPONE").as_ptr()) };
    let msg_quit = unsafe { RegisterWindowMessageW(to_wide("OCASUM_QUIT").as_ptr()) };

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
    if hwnd.is_null() {
        return;
    }

    STATE.with(|cell| {
        let mut st = DaemonState {
            cfg,
            tray_visible: false,
            last_on_ac: conditions::is_on_ac_power(),
            pending_auto_target: None,
            pending_auto_source: SwitchSource::Schedule,
            pending_taskbar_mode: None,
            notify_deferred_target: None,
            notify_deferred_source: SwitchSource::Schedule,
            notify_due_epoch: 0,
            als_candidate_mode: None,
            als_candidate_count: 0,
            msg_reload,
            msg_toggle,
            msg_light,
            msg_dark,
            msg_reset_auto,
            msg_postpone,
            msg_quit,
        };
        update_hotkeys(hwnd, &st.cfg);
        update_tray(hwnd, &mut st);
        evaluate_power_and_schedule(hwnd, &mut st, SwitchSource::Schedule);
        *cell.borrow_mut() = Some(st);
    });

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
