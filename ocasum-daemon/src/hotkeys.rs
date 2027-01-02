use ocasum_core::config::{Config, HotkeyBinding, update_daemon_status};
use smallvec::SmallVec;
use windows_sys::Win32::Foundation::{GetLastError, HWND};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};

const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;

pub const HOTKEY_TOGGLE_BASE: i32 = 100;
pub const HOTKEY_LIGHT_BASE: i32 = 200;
pub const HOTKEY_DARK_BASE: i32 = 300;
pub const HOTKEY_RESET_AUTO_BASE: i32 = 400;
pub const HOTKEY_POSTPONE_BASE: i32 = 500;
pub const HOTKEY_PAUSE_TOGGLE_BASE: i32 = 600;
pub const MAX_HOTKEYS_PER_ACTION: usize = 16;

pub fn unregister_all_hotkeys(hwnd: HWND) {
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
    conflicts: &mut SmallVec<String, 4>,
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
                format!("{} (error {err})", hk.format())
            };
            tracing::warn!(hotkey = %msg, "hotkey conflict");
            conflicts.push(msg);
        }
    }
}

pub fn update_hotkeys(hwnd: HWND, cfg: &Config) {
    unregister_all_hotkeys(hwnd);
    let mut conflicts: SmallVec<String, 4> = SmallVec::new();
    if cfg.hotkey_enabled {
        if !cfg.paused {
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
        }
        register_hotkey_group(
            hwnd,
            HOTKEY_PAUSE_TOGGLE_BASE,
            &cfg.pause_toggle_hotkeys,
            &mut conflicts,
        );
    }
    let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| {
        st.hotkey_conflicts = conflicts.into_vec();
    });
}
