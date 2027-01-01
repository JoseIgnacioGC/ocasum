use crate::tokens::brand;
use ocasum_core::win32::to_wide;
use std::ptr::null;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SW_RESTORE, SetForegroundWindow,
    ShowWindow,
};

pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: handle was created by CreateMutexW in acquire_single_instance.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub fn focus_existing_ui_window() {
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        let current_pid = lparam as u32;
        // SAFETY: hwnd is enumerated by EnumWindows.
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let mut pid: u32 = 0;
        // SAFETY: pid is a valid stack output pointer.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if pid == 0 || pid == current_pid {
            return 1;
        }
        // SAFETY: requests limited query access to inspect the executable image path.
        let proc_h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if proc_h.is_null() {
            return 1;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        // SAFETY: buf has space for len UTF-16 code units.
        let ok = unsafe {
            QueryFullProcessImageNameW(proc_h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
        };
        // SAFETY: balances OpenProcess above.
        unsafe {
            CloseHandle(proc_h);
        }
        if ok != 0 {
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            if path.to_ascii_lowercase().ends_with(brand::UI_EXE) {
                // SAFETY: hwnd belongs to the existing Ocasum UI window.
                unsafe {
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                }
                return 0;
            }
        }
        1
    }

    // SAFETY: GetCurrentProcessId has no preconditions.
    let current_pid = unsafe { GetCurrentProcessId() };
    // SAFETY: enum_proc only reads window handles and compares PID/image path.
    unsafe {
        EnumWindows(Some(enum_proc), current_pid as LPARAM);
    }
}

pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    let name = to_wide("Local\\OcasumUIInstanceMutex");
    // SAFETY: name is NUL-terminated UTF-16.
    let handle = unsafe { CreateMutexW(null(), 1, name.as_ptr()) };
    // SAFETY: checks last error immediately after CreateMutexW.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if !handle.is_null() {
            // SAFETY: balances CreateMutexW above.
            unsafe {
                CloseHandle(handle);
            }
        }
        focus_existing_ui_window();
        return None;
    }
    Some(SingleInstanceGuard(handle))
}
