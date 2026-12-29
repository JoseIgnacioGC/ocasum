use crate::config::HotkeyBinding;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PostThreadMessageW, TranslateMessage, MSG, WM_KEYDOWN,
    WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

const WH_KEYBOARD_LL: i32 = 13;
const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_SHIFT: u32 = 0x0004;
const MOD_WIN: u32 = 0x0008;

const VK_BACK: u32 = 0x08;
const VK_ESCAPE: u32 = 0x1B;
const VK_DELETE: u32 = 0x2E;
const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;
const VK_LSHIFT: u32 = 0xA0;
const VK_RSHIFT: u32 = 0xA1;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;

#[repr(C)]
struct KbdLlHookStruct {
    vk_code: u32,
    scan_code: u32,
    flags: u32,
    time: u32,
    dw_extra_info: usize,
}

type HookProc = unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT;

unsafe extern "system" {
    fn SetWindowsHookExW(
        id_hook: i32,
        lpfn: HookProc,
        hmod: *mut c_void,
        dw_thread_id: u32,
    ) -> *mut c_void;
    fn UnhookWindowsHookEx(hhk: *mut c_void) -> i32;
    fn CallNextHookEx(hhk: *mut c_void, n_code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
    fn GetCurrentThreadId() -> u32;
}

#[derive(Debug, Clone, Copy)]
pub enum RecorderEvent {
    Preview(u32),
    Captured(HotkeyBinding),
    Clear,
    Cancel,
}

struct HookState {
    tx: Sender<RecorderEvent>,
    modifiers: u32,
}

static HOOK_STATE: Mutex<Option<HookState>> = Mutex::new(None);

fn modifier_bit(vk: u32) -> Option<u32> {
    match vk {
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => Some(MOD_CONTROL),
        VK_MENU | VK_LMENU | VK_RMENU => Some(MOD_ALT),
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => Some(MOD_SHIFT),
        VK_LWIN | VK_RWIN => Some(MOD_WIN),
        _ => None,
    }
}

unsafe extern "system" fn ll_keyboard_proc(n_code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    if n_code >= 0 {
        let info = unsafe { &*(l_param as *const KbdLlHookStruct) };
        let vk = info.vk_code;
        let msg = w_param as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        if let Ok(mut guard) = HOOK_STATE.lock() {
            if let Some(state) = guard.as_mut() {
                if let Some(bit) = modifier_bit(vk) {
                    if is_down {
                        state.modifiers |= bit;
                    } else if is_up {
                        state.modifiers &= !bit;
                    }
                    let _ = state.tx.send(RecorderEvent::Preview(state.modifiers));
                    return 1;
                }
                if is_down {
                    if vk == VK_ESCAPE && state.modifiers == 0 {
                        let _ = state.tx.send(RecorderEvent::Cancel);
                    } else if (vk == VK_BACK || vk == VK_DELETE) && state.modifiers == 0 {
                        let _ = state.tx.send(RecorderEvent::Clear);
                    } else {
                        let _ = state.tx.send(RecorderEvent::Captured(HotkeyBinding {
                            modifiers: state.modifiers,
                            vk,
                        }));
                    }
                    return 1;
                }
                if is_up {
                    return 1;
                }
            }
        }
    }
    unsafe { CallNextHookEx(null_mut(), n_code, w_param, l_param) }
}

pub struct HotkeyRecorder {
    pub rx: Receiver<RecorderEvent>,
    thread_id: u32,
    handle: Option<JoinHandle<()>>,
}

impl HotkeyRecorder {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        let (tid_tx, tid_rx) = mpsc::channel();

        if let Ok(mut guard) = HOOK_STATE.lock() {
            *guard = Some(HookState { tx, modifiers: 0 });
        }

        let handle = thread::spawn(move || {
            let tid = unsafe { GetCurrentThreadId() };
            let _ = tid_tx.send(tid);
            let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, ll_keyboard_proc, null_mut(), 0) };
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if !hook.is_null() {
                unsafe {
                    UnhookWindowsHookEx(hook);
                }
            }
            if let Ok(mut guard) = HOOK_STATE.lock() {
                *guard = None;
            }
        });

        let thread_id = tid_rx.recv().unwrap_or(0);
        Self {
            rx,
            thread_id,
            handle: Some(handle),
        }
    }
}

impl Drop for HotkeyRecorder {
    fn drop(&mut self) {
        if self.thread_id != 0 {
            unsafe {
                PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
            }
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        if let Ok(mut guard) = HOOK_STATE.lock() {
            *guard = None;
        }
    }
}
