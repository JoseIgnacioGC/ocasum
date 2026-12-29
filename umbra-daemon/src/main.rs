#![windows_subsystem = "windows"]

mod conditions;
mod config;
mod theme;

use config::{load_config, save_config, sync_autostart, to_wide, Config, ThemeMode};
use std::cell::RefCell;
use std::env;
use std::process::Command;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    FindWindowW, GetCursorPos, GetMessageW, IDI_APPLICATION, KillTimer, LoadIconW, MF_SEPARATOR,
    MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, SetTimer, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK,
    WM_POWERBROADCAST, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};

const WINDOW_CLASS: &str = "UmbraDaemonWindowClass";
const HOTKEY_TOGGLE_BASE: i32 = 100;
const HOTKEY_LIGHT_BASE: i32 = 200;
const HOTKEY_DARK_BASE: i32 = 300;
const MAX_HOTKEYS_PER_ACTION: usize = 16;
const TIMER_SCHEDULE_ID: usize = 1;
const TIMER_CONDITION_ID: usize = 2;
const WM_TRAY_ICON: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1001;
const MENU_TOGGLE: usize = 2001;
const MENU_OPEN_UI: usize = 2002;
const MENU_POSTPONE: usize = 2003;
const MENU_QUIT: usize = 2004;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
const PBT_APMPOWERSTATUSCHANGE: usize = 0x000A;

struct DaemonState {
    cfg: Config,
    tray_visible: bool,
    pending_auto_target: Option<ThemeMode>,
    msg_reload: u32,
    msg_toggle: u32,
    msg_light: u32,
    msg_dark: u32,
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
            let sibling = dir.join("umbra-ui.exe");
            if sibling.exists() {
                let _ = Command::new(sibling).spawn();
                return;
            }
            if let Some(root) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
                let alt = root.join("umbra-ui").join("target").join("release").join("umbra-ui.exe");
                if alt.exists() {
                    let _ = Command::new(alt).spawn();
                }
            }
        }
    }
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
    let tip = "Umbra";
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
        }
    }
}

fn update_hotkeys(hwnd: HWND, cfg: &Config) {
    unregister_all_hotkeys(hwnd);
    if !cfg.hotkey_enabled {
        return;
    }
    for (i, hk) in cfg.toggle_hotkeys.iter().take(MAX_HOTKEYS_PER_ACTION).enumerate() {
        if hk.vk != 0 {
            unsafe {
                RegisterHotKey(
                    hwnd,
                    HOTKEY_TOGGLE_BASE + i as i32,
                    hk.modifiers | MOD_NOREPEAT,
                    hk.vk,
                );
            }
        }
    }
    for (i, hk) in cfg.force_light_hotkeys.iter().take(MAX_HOTKEYS_PER_ACTION).enumerate() {
        if hk.vk != 0 {
            unsafe {
                RegisterHotKey(
                    hwnd,
                    HOTKEY_LIGHT_BASE + i as i32,
                    hk.modifiers | MOD_NOREPEAT,
                    hk.vk,
                );
            }
        }
    }
    for (i, hk) in cfg.force_dark_hotkeys.iter().take(MAX_HOTKEYS_PER_ACTION).enumerate() {
        if hk.vk != 0 {
            unsafe {
                RegisterHotKey(
                    hwnd,
                    HOTKEY_DARK_BASE + i as i32,
                    hk.modifiers | MOD_NOREPEAT,
                    hk.vk,
                );
            }
        }
    }
}

fn arm_schedule_timer(hwnd: HWND, cfg: &Config) {
    unsafe {
        KillTimer(hwnd, TIMER_SCHEDULE_ID);
    }
    if cfg.schedule_enabled && !cfg.paused {
        let ms = theme::ms_until_next_transition(cfg);
        unsafe {
            SetTimer(hwnd, TIMER_SCHEDULE_ID, ms, None);
        }
    }
}

fn try_auto_apply(hwnd: HWND, state: &mut DaemonState, target: ThemeMode) {
    if conditions::should_block_auto_switch(&state.cfg) {
        state.pending_auto_target = Some(target);
        unsafe {
            SetTimer(hwnd, TIMER_CONDITION_ID, 30_000, None);
        }
        return;
    }
    state.pending_auto_target = None;
    unsafe {
        KillTimer(hwnd, TIMER_CONDITION_ID);
    }
    if theme::current_mode() != target {
        theme::apply_mode(target, &state.cfg);
    }
}

fn evaluate_power_and_schedule(hwnd: HWND, state: &mut DaemonState) {
    if state.cfg.paused {
        return;
    }
    if conditions::power_forces_dark(&state.cfg) {
        try_auto_apply(hwnd, state, ThemeMode::Dark);
        return;
    }
    if state.cfg.schedule_enabled {
        let target = theme::scheduled_mode(&state.cfg);
        try_auto_apply(hwnd, state, target);
        arm_schedule_timer(hwnd, &state.cfg);
    }
}

fn show_tray_menu(hwnd: HWND) {
    let hmenu = unsafe { CreatePopupMenu() };
    if hmenu.is_null() {
        return;
    }
    let label_toggle = to_wide("Toggle Light / Dark");
    let label_postpone = to_wide("Postpone Next Switch");
    let label_ui = to_wide("Open Umbra");
    let label_quit = to_wide("Exit Umbra Daemon");
    unsafe {
        AppendMenuW(hmenu, MF_STRING, MENU_TOGGLE, label_toggle.as_ptr());
        AppendMenuW(hmenu, MF_STRING, MENU_POSTPONE, label_postpone.as_ptr());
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
            sync_autostart(state.cfg.autostart);
            update_hotkeys(hwnd, &state.cfg);
            update_tray(hwnd, state);
            arm_schedule_timer(hwnd, &state.cfg);
            return true;
        }
        if msg == state.msg_toggle {
            let next = theme::current_mode().toggled();
            theme::apply_mode(next, &state.cfg);
            return true;
        }
        if msg == state.msg_light {
            theme::apply_mode(ThemeMode::Light, &state.cfg);
            return true;
        }
        if msg == state.msg_dark {
            theme::apply_mode(ThemeMode::Dark, &state.cfg);
            return true;
        }
        if msg == state.msg_quit {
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
                if (HOTKEY_TOGGLE_BASE..HOTKEY_TOGGLE_BASE + MAX_HOTKEYS_PER_ACTION as i32).contains(&id) {
                    let next = theme::current_mode().toggled();
                    theme::apply_mode(next, &state.cfg);
                    true
                } else if (HOTKEY_LIGHT_BASE..HOTKEY_LIGHT_BASE + MAX_HOTKEYS_PER_ACTION as i32).contains(&id) {
                    theme::apply_mode(ThemeMode::Light, &state.cfg);
                    true
                } else if (HOTKEY_DARK_BASE..HOTKEY_DARK_BASE + MAX_HOTKEYS_PER_ACTION as i32).contains(&id) {
                    theme::apply_mode(ThemeMode::Dark, &state.cfg);
                    true
                } else {
                    false
                }
            }
            WM_TIMER if wparam == TIMER_SCHEDULE_ID => {
                evaluate_power_and_schedule(hwnd, state);
                true
            }
            WM_TIMER if wparam == TIMER_CONDITION_ID => {
                if let Some(target) = state.pending_auto_target {
                    try_auto_apply(hwnd, state, target);
                } else {
                    unsafe {
                        KillTimer(hwnd, TIMER_CONDITION_ID);
                    }
                }
                true
            }
            WM_POWERBROADCAST
                if wparam == PBT_APMRESUMEAUTOMATIC || wparam == PBT_APMPOWERSTATUSCHANGE =>
            {
                evaluate_power_and_schedule(hwnd, state);
                true
            }
            WM_TRAY_ICON => {
                let ev = (lparam & 0xFFFF) as u32;
                if ev == WM_RBUTTONUP {
                    show_tray_menu(hwnd);
                } else if ev == WM_LBUTTONDBLCLK {
                    launch_ui();
                }
                true
            }
            WM_COMMAND => {
                let id = wparam & 0xFFFF;
                match id {
                    MENU_TOGGLE => {
                        let next = theme::current_mode().toggled();
                        theme::apply_mode(next, &state.cfg);
                    }
                    MENU_POSTPONE => {
                        let until = conditions::now_unix_secs()
                            .saturating_add((state.cfg.postpone_minutes as u64) * 60);
                        state.cfg.postponed_until_epoch = until;
                        let _ = save_config(&state.cfg);
                    }
                    MENU_OPEN_UI => launch_ui(),
                    MENU_QUIT => {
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
    let cfg = load_config();
    match arg {
        "--toggle" => {
            if !hwnd.is_null() {
                let m = unsafe { RegisterWindowMessageW(to_wide("UMBRA_TOGGLE_NOW").as_ptr()) };
                unsafe { PostMessageW(hwnd, m, 0, 0) };
            } else {
                theme::apply_mode(theme::current_mode().toggled(), &cfg);
            }
            true
        }
        "--light" => {
            if !hwnd.is_null() {
                let m = unsafe { RegisterWindowMessageW(to_wide("UMBRA_APPLY_LIGHT").as_ptr()) };
                unsafe { PostMessageW(hwnd, m, 0, 0) };
            } else {
                theme::apply_mode(ThemeMode::Light, &cfg);
            }
            true
        }
        "--dark" => {
            if !hwnd.is_null() {
                let m = unsafe { RegisterWindowMessageW(to_wide("UMBRA_APPLY_DARK").as_ptr()) };
                unsafe { PostMessageW(hwnd, m, 0, 0) };
            } else {
                theme::apply_mode(ThemeMode::Dark, &cfg);
            }
            true
        }
        "--reload" => {
            if !hwnd.is_null() {
                let m = unsafe { RegisterWindowMessageW(to_wide("UMBRA_RELOAD_CONFIG").as_ptr()) };
                unsafe { PostMessageW(hwnd, m, 0, 0) };
            }
            true
        }
        "--quit" => {
            if !hwnd.is_null() {
                let m = unsafe { RegisterWindowMessageW(to_wide("UMBRA_QUIT").as_ptr()) };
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
    sync_autostart(cfg.autostart);

    let msg_reload = unsafe { RegisterWindowMessageW(to_wide("UMBRA_RELOAD_CONFIG").as_ptr()) };
    let msg_toggle = unsafe { RegisterWindowMessageW(to_wide("UMBRA_TOGGLE_NOW").as_ptr()) };
    let msg_light = unsafe { RegisterWindowMessageW(to_wide("UMBRA_APPLY_LIGHT").as_ptr()) };
    let msg_dark = unsafe { RegisterWindowMessageW(to_wide("UMBRA_APPLY_DARK").as_ptr()) };
    let msg_quit = unsafe { RegisterWindowMessageW(to_wide("UMBRA_QUIT").as_ptr()) };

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

    let title_w = to_wide("Umbra Daemon");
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
            pending_auto_target: None,
            msg_reload,
            msg_toggle,
            msg_light,
            msg_dark,
            msg_quit,
        };
        update_hotkeys(hwnd, &st.cfg);
        update_tray(hwnd, &mut st);
        evaluate_power_and_schedule(hwnd, &mut st);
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
