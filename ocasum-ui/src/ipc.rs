use crate::tokens::brand;
use ocasum_core::config::{CustomScript, config_path};
use ocasum_core::win32::to_wide;
use std::env;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, PostMessageW, RegisterWindowMessageW,
};

const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[repr(C)]
struct ProcessMemoryCountersEx {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
}

unsafe extern "system" {
    fn GetWindowThreadProcessId(hwnd: HWND, lpdw_process_id: *mut u32) -> u32;
    fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> *mut c_void;
    fn CloseHandle(h_object: *mut c_void) -> i32;
    fn K32GetProcessMemoryInfo(
        process: *mut c_void,
        ppsmem_counters: *mut ProcessMemoryCountersEx,
        cb: u32,
    ) -> i32;
}

fn daemon_hwnd() -> HWND {
    let cls = to_wide(brand::WINDOW_CLASS);
    unsafe { FindWindowW(cls.as_ptr(), null()) }
}

pub fn is_daemon_running() -> bool {
    !daemon_hwnd().is_null()
}

pub fn daemon_pid() -> Option<u32> {
    let hwnd = daemon_hwnd();
    if hwnd.is_null() {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid != 0 { Some(pid) } else { None }
}

pub fn daemon_ram_mb() -> Option<f64> {
    let pid = daemon_pid()?;
    let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc_handle.is_null() {
        return None;
    }
    let mut counters: ProcessMemoryCountersEx = unsafe { std::mem::zeroed() };
    counters.cb = std::mem::size_of::<ProcessMemoryCountersEx>() as u32;
    let ok = unsafe { K32GetProcessMemoryInfo(proc_handle, &mut counters, counters.cb) };
    unsafe {
        CloseHandle(proc_handle);
    }
    if ok != 0 {
        let bytes = if counters.private_usage > 0 {
            counters.private_usage
        } else {
            counters.working_set_size
        };
        Some(bytes as f64 / (1024.0 * 1024.0))
    } else {
        None
    }
}

pub fn locate_daemon_exe() -> Option<PathBuf> {
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(brand::DAEMON_EXE);
        if sibling.exists() {
            return Some(sibling);
        }
        if let Some(target_dir) = dir.parent() {
            for profile in ["release", "debug"] {
                let ws_candidate = target_dir.join(profile).join(brand::DAEMON_EXE);
                if ws_candidate.exists() {
                    return Some(ws_candidate);
                }
            }
        }
        if let Some(root) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
            for profile in ["release", "debug"] {
                let rel = root
                    .join("ocasum-daemon")
                    .join("target")
                    .join(profile)
                    .join(brand::DAEMON_EXE);
                if rel.exists() {
                    return Some(rel);
                }
            }
        }
    }
    let installed = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| {
            p.join("Programs")
                .join(brand::DATA_DIR_NAME)
                .join(brand::DAEMON_EXE)
        });
    if let Some(p) = installed
        && p.exists()
    {
        return Some(p);
    }
    None
}

pub fn start_daemon() -> bool {
    if is_daemon_running() {
        return true;
    }
    if let Some(exe) = locate_daemon_exe() {
        return Command::new(exe)
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn()
            .is_ok();
    }
    false
}

pub fn send_ipc(msg_name: &str) -> bool {
    let hwnd = daemon_hwnd();
    if hwnd.is_null() {
        return false;
    }
    let msg = unsafe { RegisterWindowMessageW(to_wide(msg_name).as_ptr()) };
    if msg == 0 {
        return false;
    }
    unsafe { PostMessageW(hwnd, msg, 0, 0) != 0 }
}

pub fn reload_daemon_if_running() -> bool {
    send_ipc("OCASUM_RELOAD_CONFIG")
}

pub fn trigger_mode(light: bool) {
    let msg = if light {
        "OCASUM_APPLY_LIGHT"
    } else {
        "OCASUM_APPLY_DARK"
    };
    if !send_ipc(msg)
        && let Some(exe) = locate_daemon_exe()
    {
        let arg = if light { "--light" } else { "--dark" };
        if let Err(err) = Command::new(&exe)
            .arg(arg)
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn()
        {
            tracing::warn!(target: "ocasum::ui::ipc", path = %exe.display(), %err, "failed to launch daemon for one-shot switch");
        }
    }
}

pub fn open_config_folder() {
    if let Some(dir) = config_path().parent() {
        if let Err(err) = std::fs::create_dir_all(dir) {
            tracing::warn!(target: "ocasum::ui::ipc", path = %dir.display(), %err, "failed to create config directory");
        }
        if let Err(err) = Command::new("explorer.exe").arg(dir).spawn() {
            tracing::warn!(target: "ocasum::ui::ipc", path = %dir.display(), %err, "failed to open config directory");
        }
    }
}

pub fn open_file_location(path: &Path) {
    if path.exists() {
        let arg = format!("/select,{}", path.to_string_lossy());
        if let Err(err) = Command::new("explorer.exe").arg(arg).spawn() {
            tracing::warn!(target: "ocasum::ui::ipc", path = %path.display(), %err, "failed to reveal file in explorer");
        }
    } else if let Some(dir) = path.parent() {
        if let Err(err) = std::fs::create_dir_all(dir) {
            tracing::warn!(target: "ocasum::ui::ipc", path = %dir.display(), %err, "failed to create parent directory");
        }
        if let Err(err) = Command::new("explorer.exe").arg(dir).spawn() {
            tracing::warn!(target: "ocasum::ui::ipc", path = %dir.display(), %err, "failed to open parent directory");
        }
    }
}

pub fn run_script_test(script: &CustomScript, is_light: bool) {
    let cmd_str = script.command.trim().to_string();
    if cmd_str.is_empty() {
        return;
    }
    let args = if is_light {
        script.args_light.clone()
    } else {
        script.args_dark.clone()
    };
    let cwd = script.working_directory.trim().to_string();
    std::thread::spawn(move || {
        let mut cmd = Command::new(&cmd_str);
        cmd.args(&args).creation_flags(CREATE_NO_WINDOW);
        if !cwd.is_empty() && Path::new(&cwd).exists() {
            cmd.current_dir(cwd);
        }
        if let Err(err) = cmd.spawn() {
            tracing::warn!(target: "ocasum::ui::ipc", command = %cmd_str, %err, "failed to spawn test script");
        }
    });
}

pub fn locate_uninstaller() -> Option<PathBuf> {
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("unins000.exe");
        if sibling.exists() {
            return Some(sibling);
        }
    }
    let installed = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| {
            p.join("Programs")
                .join(brand::DATA_DIR_NAME)
                .join("unins000.exe")
        });
    installed.filter(|p| p.exists())
}

pub fn start_uninstall() -> bool {
    if is_daemon_running() {
        send_ipc("OCASUM_QUIT");
        for _ in 0..15 {
            if !is_daemon_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
    }
    if let Some(unins) = locate_uninstaller() {
        return Command::new(unins).spawn().is_ok();
    }
    false
}
