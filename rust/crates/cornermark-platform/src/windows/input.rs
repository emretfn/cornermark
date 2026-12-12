//! Low-level mouse and keyboard hooks on a thread of their own with its own message loop. They only
//! observe: every event is passed on unchanged. Windows has no permission for them and no
//! secure-input flag, and reports no key repeats, so a key still held down counts as a repeat.

use std::collections::HashSet;
use std::sync::Mutex;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, MSG,
    MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::input::{InputHandler, RawInput, RawKey, WatchError};

/// The one watch's handler and the keys held down.
struct Sink {
    deliver: InputHandler,
    down: HashSet<u32>,
}

static SINK: Mutex<Option<Sink>> = Mutex::new(None);

pub struct Watch {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: posts a plain message to the hook thread, which ends its loop on it.
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        *SINK.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

pub fn request_access() -> bool {
    true
}

pub fn watch(clicks: bool, keys: bool, deliver: InputHandler) -> Result<Watch, WatchError> {
    *SINK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Sink { deliver, down: HashSet::new() });
    let (tx, rx) = std::sync::mpsc::channel::<Result<u32, String>>();
    let join = std::thread::spawn(move || {
        // SAFETY: the hook procedures are plain functions for the life of the process; the hooks
        // run on this thread's message loop and are removed on it before it ends.
        unsafe {
            let module = match GetModuleHandleW(None) {
                Ok(m) => m,
                Err(e) => return drop(tx.send(Err(e.to_string()))),
            };
            let mut hooks: Vec<HHOOK> = Vec::new();
            if clicks {
                match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), Some(module.into()), 0) {
                    Ok(h) => hooks.push(h),
                    Err(e) => return drop(tx.send(Err(e.to_string()))),
                }
            }
            if keys {
                match SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), Some(module.into()), 0) {
                    Ok(h) => hooks.push(h),
                    Err(e) => {
                        hooks.iter().for_each(|h| drop(UnhookWindowsHookEx(*h)));
                        return drop(tx.send(Err(e.to_string())));
                    }
                }
            }
            let _ = tx.send(Ok(GetCurrentThreadId()));
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            for h in hooks {
                let _ = UnhookWindowsHookEx(h);
            }
        }
    });
    match rx.recv() {
        Ok(Ok(thread)) => Ok(Watch { thread, join: Some(join) }),
        Ok(Err(e)) => {
            let _ = join.join();
            *SINK.lock().unwrap_or_else(|e| e.into_inner()) = None;
            Err(WatchError::Failed(e))
        }
        Err(_) => Err(WatchError::Failed("hook thread ended".into())),
    }
}

fn deliver(input: RawInput) {
    let deliver = SINK.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| s.deliver.clone());
    if let Some(deliver) = deliver {
        deliver(input);
    }
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let message = wparam.0 as u32;
    if code == HC_ACTION as i32 && (message == WM_LBUTTONDOWN || message == WM_RBUTTONDOWN) {
        // SAFETY: for HC_ACTION, `lparam` points at the press's MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if let Some((x, y)) = super::screen::layout().point((info.pt.x, info.pt.y)) {
            deliver(RawInput::Press { x, y });
        }
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn held(vk: u16) -> bool {
    // SAFETY: a plain status read.
    (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000) != 0
}

/// What `vk` types with `state` (a 256-byte keyboard state) in the foreground window's layout,
/// without touching the keyboard's dead-key state.
fn translate(vk: u32, scan: u32, state: &[u8; 256]) -> String {
    let mut buffer = [0u16; 8];
    // SAFETY: plain reads of the foreground window's thread and its layout; ToUnicodeEx writes at
    // most `buffer.len()` units. Flag 4 leaves the keyboard state alone (Windows 10 1607+).
    let written = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let layout = GetKeyboardLayout(thread);
        ToUnicodeEx(vk, scan, state, &mut buffer, 4, Some(layout))
    };
    if written <= 0 { String::new() } else { String::from_utf16_lossy(&buffer[..written as usize]) }
}

unsafe extern "system" fn key_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let message = wparam.0 as u32;
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, `lparam` points at the key's KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let vk = info.vkCode;
        if message == WM_KEYUP || message == WM_SYSKEYUP {
            if let Some(s) = SINK.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                s.down.remove(&vk);
            }
        } else if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
            let repeat = SINK.lock().unwrap_or_else(|e| e.into_inner()).as_mut().is_some_and(|s| !s.down.insert(vk));
            let control = held(VK_CONTROL.0);
            let option = held(VK_MENU.0);
            let shift = held(VK_SHIFT.0);
            let command = held(VK_LWIN.0) || held(VK_RWIN.0);
            let mut key = RawKey { code: vk, control, option, shift, command, repeat, ..RawKey::default() };
            if !repeat {
                let mut state = [0u8; 256];
                key.base = translate(vk, info.scanCode, &state);
                for (vk, down) in [
                    (VK_SHIFT, shift),
                    (VK_CONTROL, control),
                    (VK_MENU, option),
                    (VK_LSHIFT, held(VK_LSHIFT.0)),
                    (VK_RSHIFT, held(VK_RSHIFT.0)),
                    (VK_LCONTROL, held(VK_LCONTROL.0)),
                    (VK_RCONTROL, held(VK_RCONTROL.0)),
                    (VK_LMENU, held(VK_LMENU.0)),
                    (VK_RMENU, held(VK_RMENU.0)),
                ] {
                    if down {
                        state[usize::from(vk.0)] = 0x80;
                    }
                }
                // SAFETY: a plain status read.
                if unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 1 != 0 {
                    state[usize::from(VK_CAPITAL.0)] = 1;
                }
                key.typed = translate(vk, info.scanCode, &state);
            }
            deliver(RawInput::Key(key));
        }
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
