use ocasum_core::config::HotkeyBinding;
use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE,
    VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
    VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, MSG, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN,
    WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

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
    match vk as u16 {
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => Some(MOD_CONTROL),
        VK_MENU | VK_LMENU | VK_RMENU => Some(MOD_ALT),
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => Some(MOD_SHIFT),
        VK_LWIN | VK_RWIN => Some(MOD_WIN),
        _ => None,
    }
}

unsafe extern "system" fn ll_keyboard_proc(n_code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    if n_code >= 0 {
        // SAFETY: l_param points to a valid KBDLLHOOKSTRUCT for WH_KEYBOARD_LL when n_code >= 0.
        let info = unsafe { &*(l_param as *const KBDLLHOOKSTRUCT) };
        let vk = info.vkCode;
        let msg = w_param as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        if let Ok(mut guard) = HOOK_STATE.lock()
            && let Some(state) = guard.as_mut()
        {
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
                    if vk == VK_ESCAPE as u32 && state.modifiers == 0 {
                        let _ = state.tx.send(RecorderEvent::Cancel);
                    } else if (vk == VK_BACK as u32 || vk == VK_DELETE as u32) && state.modifiers == 0 {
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
    // SAFETY: forwards unhandled hook events down the chain.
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
            let hook =
                unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), null_mut(), 0) };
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
