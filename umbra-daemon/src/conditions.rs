use crate::config::Config;
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn is_postponed(cfg: &Config) -> bool {
    cfg.postponed_until_epoch > now_unix_secs()
}

pub fn is_remote_session() -> bool {
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

pub fn is_fullscreen_or_game() -> bool {
    let mut state: i32 = 0;
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    hr == 0 && (state == QUNS_BUSY || state == QUNS_RUNNING_D3D_FULL_SCREEN)
}

pub fn is_blocked_process_running(list: &[String]) -> bool {
    if list.is_empty() {
        return false;
    }
    let lowered: Vec<String> = list
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if lowered.is_empty() {
        return false;
    }
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return false;
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut found = false;
    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
            let stem = name.trim_end_matches(".exe");
            if lowered.iter().any(|b| {
                let b_stem = b.trim_end_matches(".exe");
                b == &name || b_stem == stem
            }) {
                found = true;
                break;
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe {
        CloseHandle(snap);
    }
    found
}

pub fn idle_minutes() -> u32 {
    let mut lii = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut lii) } == 0 {
        return 0;
    }
    let now = unsafe { GetTickCount() };
    now.wrapping_sub(lii.dwTime) / 60_000
}

pub fn power_forces_dark(cfg: &Config) -> bool {
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return false;
    }
    if cfg.dark_on_energy_saver && status.SystemStatusFlag == 1 {
        return true;
    }
    if cfg.dark_on_battery && status.ACLineStatus == 0 {
        return true;
    }
    false
}

pub fn should_block_auto_switch(cfg: &Config) -> bool {
    if cfg.paused || is_postponed(cfg) {
        return true;
    }
    if cfg.pause_on_rdp && is_remote_session() {
        return true;
    }
    if cfg.skip_on_games && is_fullscreen_or_game() {
        return true;
    }
    if cfg.skip_on_processes && is_blocked_process_running(&cfg.process_block_list) {
        return true;
    }
    if cfg.require_idle && idle_minutes() < cfg.idle_threshold_min {
        return true;
    }
    false
}
