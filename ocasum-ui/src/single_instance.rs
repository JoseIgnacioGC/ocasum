use crate::tokens::brand;
use ocasum_core::win32::to_wide;

pub struct SingleInstanceGuard(*mut std::ffi::c_void);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe extern "system" {
                fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
            }
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub fn focus_existing_ui_window() {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SW_RESTORE, SetForegroundWindow,
        ShowWindow,
    };

    unsafe extern "system" {
        fn GetCurrentProcessId() -> u32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn QueryFullProcessImageNameW(
            process: *mut c_void,
            flags: u32,
            exe_name: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        let current_pid = lparam as u32;
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if pid == 0 || pid == current_pid {
            return 1;
        }
        let proc_h = unsafe { OpenProcess(0x1000, 0, pid) };
        if proc_h.is_null() {
            return 1;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(proc_h, 0, buf.as_mut_ptr(), &mut len) };
        unsafe {
            CloseHandle(proc_h);
        }
        if ok != 0 {
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            if path.to_ascii_lowercase().ends_with(brand::UI_EXE) {
                unsafe {
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                }
                return 0;
            }
        }
        1
    }

    let current_pid = unsafe { GetCurrentProcessId() };
    unsafe {
        EnumWindows(Some(enum_proc), current_pid as LPARAM);
    }
}

pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    const ERROR_ALREADY_EXISTS: u32 = 183;
    unsafe extern "system" {
        fn CreateMutexW(
            attrs: *const std::ffi::c_void,
            initial_owner: i32,
            name: *const u16,
        ) -> *mut std::ffi::c_void;
        fn GetLastError() -> u32;
    }
    let name = to_wide("Local\\OcasumUIInstanceMutex");
    let handle = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if !handle.is_null() {
            unsafe extern "system" {
                fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
            }
            unsafe {
                CloseHandle(handle);
            }
        }
        focus_existing_ui_window();
        return None;
    }
    Some(SingleInstanceGuard(handle))
}
