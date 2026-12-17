//! Universal low-level global mouse trigger hook (`WH_MOUSE_LL`).
//!
//! Runs on its own dedicated, zero-work message-pump thread (`litewall-mouse-hook`)
//! ONLY when the configured Radial App Launcher trigger is a mouse button (e.g.
//! `MouseMiddle`, `Mouse4`, `Mouse5`, `Alt+MouseRight`). Because this thread only
//! services `GetMessageW` and forwards `PostMessageW`, heavy controller work
//! (D3D11 init, Media Foundation, TAP attach) can NEVER block system-wide mouse input.

use litewall_core::radial::{MouseTriggerButton, TriggerBinding, TriggerKind};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PeekMessageW, PostMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, MSLLHOOKSTRUCT, MSG, PM_NOREMOVE,
    WH_MOUSE_LL, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_XBUTTONDOWN,
};

pub const WM_RADIAL_MOUSE_TRIGGER: u32 = 0x8000 + 0x41; // WM_APP + 0x41

const MOD_CTRL_BIT: u8 = 1 << 0;
const MOD_ALT_BIT: u8 = 1 << 1;
const MOD_SHIFT_BIT: u8 = 1 << 2;
const MOD_WIN_BIT: u8 = 1 << 3;

const LLMHF_INJECTED: u32 = 0x0000_0001;

static HOOK_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_BUTTON: AtomicU8 = AtomicU8::new(0);
static HOOK_MODS: AtomicU8 = AtomicU8::new(0);
static HOOK_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn mouse_button_code(btn: MouseTriggerButton) -> u8 {
    match btn {
        MouseTriggerButton::Left => 1,
        MouseTriggerButton::Right => 2,
        MouseTriggerButton::Middle => 3,
        MouseTriggerButton::X1 => 4,
        MouseTriggerButton::X2 => 5,
    }
}

pub fn mods_bitmask(ctrl: bool, alt: bool, shift: bool, win: bool) -> u8 {
    let mut m = 0u8;
    if ctrl {
        m |= MOD_CTRL_BIT;
    }
    if alt {
        m |= MOD_ALT_BIT;
    }
    if shift {
        m |= MOD_SHIFT_BIT;
    }
    if win {
        m |= MOD_WIN_BIT;
    }
    m
}

pub fn match_mouse_event(msg: u32, mouse_data: u32, target_btn: u8) -> bool {
    match msg {
        WM_LBUTTONDOWN => target_btn == 1,
        WM_RBUTTONDOWN => target_btn == 2,
        WM_MBUTTONDOWN => target_btn == 3,
        WM_XBUTTONDOWN => {
            let xbtn = (mouse_data >> 16) & 0xFFFF;
            (target_btn == 4 && xbtn == 1) || (target_btn == 5 && xbtn == 2)
        }
        _ => false,
    }
}

fn current_mods_mask() -> u8 {
    unsafe {
        let down = |vk: i32| GetAsyncKeyState(vk) < 0;
        mods_bitmask(
            down(i32::from(VK_CONTROL.0)),
            down(i32::from(VK_MENU.0)),
            down(i32::from(VK_SHIFT.0)),
            down(i32::from(VK_LWIN.0)) || down(i32::from(VK_RWIN.0)),
        )
    }
}

unsafe extern "system" fn low_level_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code < 0 || !HOOK_ACTIVE.load(Ordering::Acquire) {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let msg = wparam.0 as u32;
    if msg != WM_LBUTTONDOWN
        && msg != WM_RBUTTONDOWN
        && msg != WM_MBUTTONDOWN
        && msg != WM_XBUTTONDOWN
    {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    if lparam.0 == 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let msll = &*(lparam.0 as *const MSLLHOOKSTRUCT);
    if (msll.flags & LLMHF_INJECTED) != 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let btn = HOOK_BUTTON.load(Ordering::Acquire);
    if !match_mouse_event(msg, msll.mouseData, btn) {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    if current_mods_mask() != HOOK_MODS.load(Ordering::Acquire) {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let raw_hwnd = HOOK_TARGET_HWND.load(Ordering::Acquire);
    if raw_hwnd != 0 {
        let _ = PostMessageW(
            Some(HWND(raw_hwnd as *mut c_void)),
            WM_RADIAL_MOUSE_TRIGGER,
            WPARAM(0),
            LPARAM(0),
        );
        return LRESULT(1);
    }
    CallNextHookEx(None, code, wparam, lparam)
}

pub struct GlobalMouseTrigger {
    thread_id: u32,
    thread: Option<std::thread::JoinHandle<()>>,
    installed: bool,
}

impl Default for GlobalMouseTrigger {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalMouseTrigger {
    pub fn new() -> Self {
        Self {
            thread_id: 0,
            thread: None,
            installed: false,
        }
    }

    pub fn sync(&mut self, hwnd: HWND, binding: Option<&TriggerBinding>) {
        let Some(b) = binding else {
            self.unregister();
            return;
        };
        let TriggerKind::Mouse(btn) = b.kind else {
            self.unregister();
            return;
        };
        if hwnd.0.is_null() {
            self.unregister();
            return;
        }
        HOOK_TARGET_HWND.store(hwnd.0 as isize, Ordering::Release);
        HOOK_BUTTON.store(mouse_button_code(btn), Ordering::Release);
        HOOK_MODS.store(
            mods_bitmask(b.ctrl, b.alt, b.shift, b.win),
            Ordering::Release,
        );
        HOOK_ACTIVE.store(true, Ordering::Release);

        if self.installed && self.thread.as_ref().is_some_and(|h| !h.is_finished()) {
            return;
        }
        if self.installed || self.thread.is_some() {
            self.stop_hook_thread();
            HOOK_TARGET_HWND.store(hwnd.0 as isize, Ordering::Release);
            HOOK_BUTTON.store(mouse_button_code(btn), Ordering::Release);
            HOOK_MODS.store(
                mods_bitmask(b.ctrl, b.alt, b.shift, b.win),
                Ordering::Release,
            );
            HOOK_ACTIVE.store(true, Ordering::Release);
        }

        let (tx, rx) = std::sync::mpsc::sync_channel::<Option<u32>>(1);
        let Ok(handle) = std::thread::Builder::new()
            .name("litewall-mouse-hook".into())
            .spawn(move || unsafe {
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                let module = GetModuleHandleW(None).ok();
                let Ok(hhook) = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(low_level_mouse_proc),
                    module.map(Into::into),
                    0,
                ) else {
                    let _ = tx.send(None);
                    return;
                };
                let tid = GetCurrentThreadId();
                if tx.send(Some(tid)).is_err() {
                    let _ = UnhookWindowsHookEx(hhook);
                    return;
                }
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = UnhookWindowsHookEx(hhook);
            })
        else {
            HOOK_ACTIVE.store(false, Ordering::Release);
            return;
        };

        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Some(tid)) => {
                self.thread_id = tid;
                self.thread = Some(handle);
                self.installed = true;
            }
            _ => {
                HOOK_ACTIVE.store(false, Ordering::Release);
                if handle.is_finished() {
                    let _ = handle.join();
                } else {
                    drop(handle);
                }
            }
        }
    }

    pub fn is_active(&self) -> bool {
        self.installed && HOOK_ACTIVE.load(Ordering::Acquire)
    }

    fn stop_hook_thread(&mut self) {
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        self.thread_id = 0;
        self.installed = false;
    }

    pub fn unregister(&mut self) {
        if !self.installed && self.thread.is_none() {
            return;
        }
        HOOK_ACTIVE.store(false, Ordering::Release);
        HOOK_TARGET_HWND.store(0, Ordering::Release);
        HOOK_BUTTON.store(0, Ordering::Release);
        HOOK_MODS.store(0, Ordering::Release);
        self.stop_hook_thread();
    }
}

impl Drop for GlobalMouseTrigger {
    fn drop(&mut self) {
        self.unregister();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use litewall_core::radial::parse_trigger_binding;

    #[test]
    fn mouse_event_and_modifier_matching_works() {
        let b_mid = parse_trigger_binding("MouseMiddle").unwrap();
        assert_eq!(b_mid.kind, TriggerKind::Mouse(MouseTriggerButton::Middle));
        assert_eq!(mods_bitmask(b_mid.ctrl, b_mid.alt, b_mid.shift, b_mid.win), 0);

        assert!(match_mouse_event(WM_MBUTTONDOWN, 0, mouse_button_code(MouseTriggerButton::Middle)));
        assert!(!match_mouse_event(WM_LBUTTONDOWN, 0, mouse_button_code(MouseTriggerButton::Middle)));

        assert!(match_mouse_event(WM_XBUTTONDOWN, 1 << 16, mouse_button_code(MouseTriggerButton::X1)));
        assert!(!match_mouse_event(WM_XBUTTONDOWN, 2 << 16, mouse_button_code(MouseTriggerButton::X1)));
        assert!(match_mouse_event(WM_XBUTTONDOWN, 2 << 16, mouse_button_code(MouseTriggerButton::X2)));

        let b_alt_r = parse_trigger_binding("Alt+MouseRight").unwrap();
        assert_eq!(
            mods_bitmask(b_alt_r.ctrl, b_alt_r.alt, b_alt_r.shift, b_alt_r.win),
            MOD_ALT_BIT
        );
        assert!(match_mouse_event(WM_RBUTTONDOWN, 0, mouse_button_code(MouseTriggerButton::Right)));

        let mut trig = GlobalMouseTrigger::new();
        assert!(!trig.is_active());
        trig.unregister();
        assert!(!trig.is_active());

        // Verify dedicated hook thread lifecycle cleanly.
        let fake_hwnd = HWND(std::ptr::dangling_mut::<c_void>());
        trig.sync(fake_hwnd, Some(&b_mid));
        assert!(trig.is_active());
        let hook_tid = trig.thread_id;
        assert_ne!(hook_tid, 0);
        assert_ne!(hook_tid, unsafe { GetCurrentThreadId() });

        let b_x1 = parse_trigger_binding("Mouse4").unwrap();
        trig.sync(fake_hwnd, Some(&b_x1));
        assert!(trig.is_active());
        assert_eq!(trig.thread_id, hook_tid);

        trig.unregister();
        assert!(!trig.is_active());
        assert_eq!(trig.thread_id, 0);
        assert!(trig.thread.is_none());
    }
}
