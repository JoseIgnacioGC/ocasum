use ocasum_core::config::UI_EXE;
use ocasum_core::win32::to_wide;
use std::env;
use std::process::Command;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, EnumWindows, GetCursorPos, GetWindowThreadProcessId,
    IDI_APPLICATION, LoadIconW, MF_SEPARATOR, MF_STRING, PostMessageW, SetForegroundWindow,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu, WM_APP, WM_CLOSE,
};

pub const WM_TRAY_ICON: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1001;
pub const MENU_OPEN_UI: usize = 2002;
pub const MENU_QUIT: usize = 2005;

fn make_notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY_ICON;
    let hinst = unsafe { GetModuleHandleW(null()) };
    let custom = unsafe { LoadIconW(hinst, std::ptr::without_provenance::<u16>(1)) };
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

pub fn sync_tray(hwnd: HWND, show_tray_icon: bool, tray_visible: &mut bool) {
    if show_tray_icon && !*tray_visible {
        let nid = make_notify_data(hwnd);
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &nid);
        }
        *tray_visible = true;
    } else if !show_tray_icon && *tray_visible {
        remove_tray(hwnd, tray_visible);
    }
}

pub fn remove_tray(hwnd: HWND, tray_visible: &mut bool) {
    if *tray_visible {
        let nid = make_notify_data(hwnd);
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        *tray_visible = false;
    }
}

pub fn launch_ui() {
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(UI_EXE);
        if sibling.exists() {
            let _ = Command::new(sibling).spawn();
            return;
        }
        if let Some(root) = dir.parent().and_then(|p| p.parent()) {
            let ws_rel = root.join("release").join(UI_EXE);
            if ws_rel.exists() {
                let _ = Command::new(ws_rel).spawn();
                return;
            }
            if let Some(repo_root) = root.parent() {
                let alt = repo_root
                    .join("ocasum-ui")
                    .join("target")
                    .join("release")
                    .join(UI_EXE);
                if alt.exists() {
                    let _ = Command::new(alt).spawn();
                }
            }
        }
    }
}

pub fn collect_process_pids(exe_name: &str) -> Vec<u32> {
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
            if name.eq_ignore_ascii_case(exe_name) {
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

pub fn collect_ui_pids() -> Vec<u32> {
    collect_process_pids(UI_EXE)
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

pub fn close_open_ui() {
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

pub fn show_tray_menu(hwnd: HWND) {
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
