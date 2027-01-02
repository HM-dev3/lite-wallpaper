//! Real hardware/OS quick-control helpers for the ColorOS 17 / iOS 27 Dynamic Island
//! Control Center: Wi-Fi toggle, Bluetooth toggle, Windows Dark/Light theme toggle,
//! WASAPI microphone mute/unmute, speaker mute, Snip/Task Manager/Settings launchers.
//! Uses zero forbidden static PE imports (all optional DLLs/COM resolved safely at runtime).

use crate::strings::to_wide;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use windows::core::{GUID, PCWSTR};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::Registry::{
    RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, SW_SHOWNORMAL,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuickControlState {
    pub wifi_on: bool,
    pub wifi_available: bool,
    pub bt_on: bool,
    pub bt_available: bool,
    pub dark_mode: bool,
    pub mic_muted: bool,
    pub mic_available: bool,
}

// ---------- WASAPI Capture Endpoint Mute (Real Mic Mute for Discord/WhatsApp/Teams/Zoom) ----------

const CLSID_MM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
const IID_IMM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xA95664D2_9614_4F35_A746_DE8DB63617E6);
const IID_IAUDIO_ENDPOINT_VOLUME: GUID = GUID::from_u128(0x5CDF2C82_841E_4546_9722_0CF74078229A);
const E_CAPTURE: i32 = 1;
const E_COMMUNICATIONS: i32 = 2;
const E_CONSOLE: i32 = 0;

unsafe fn vtbl_fn<T: Copy>(obj: *mut c_void, slot: usize) -> T {
    let vtbl = *(obj as *const *const usize);
    std::mem::transmute_copy(&*vtbl.add(slot))
}

unsafe fn com_rel(obj: *mut c_void) {
    if !obj.is_null() {
        let rel: unsafe extern "system" fn(*mut c_void) -> u32 = vtbl_fn(obj, 2);
        let _ = rel(obj);
    }
}

unsafe fn with_mic_endpoint_volume<R>(f: impl FnOnce(*mut c_void) -> Option<R>) -> Option<R> {
    let com_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
    let res = (|| -> Option<R> {
        let enumerator: windows::core::IUnknown =
            CoCreateInstance(&CLSID_MM_DEVICE_ENUMERATOR, None, CLSCTX_ALL).ok()?;
        use windows::core::Interface;
        let qi: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> windows::core::HRESULT =
            vtbl_fn(enumerator.as_raw(), 0);
        let mut enum_ptr = std::ptr::null_mut();
        if qi(enumerator.as_raw(), &IID_IMM_DEVICE_ENUMERATOR, &mut enum_ptr).is_err()
            || enum_ptr.is_null()
        {
            return None;
        }
        // IMMDeviceEnumerator::GetDefaultAudioEndpoint is slot 4.
        let get_default: unsafe extern "system" fn(
            *mut c_void,
            i32,
            i32,
            *mut *mut c_void,
        ) -> windows::core::HRESULT = vtbl_fn(enum_ptr, 4);
        let mut dev_ptr = std::ptr::null_mut();
        let mut hr = get_default(enum_ptr, E_CAPTURE, E_COMMUNICATIONS, &mut dev_ptr);
        if hr.is_err() || dev_ptr.is_null() {
            hr = get_default(enum_ptr, E_CAPTURE, E_CONSOLE, &mut dev_ptr);
        }
        com_rel(enum_ptr);
        if hr.is_err() || dev_ptr.is_null() {
            return None;
        }
        // IMMDevice::Activate is slot 3.
        let activate: unsafe extern "system" fn(
            *mut c_void,
            *const GUID,
            u32,
            *mut c_void,
            *mut *mut c_void,
        ) -> windows::core::HRESULT = vtbl_fn(dev_ptr, 3);
        let mut epv_ptr = std::ptr::null_mut();
        let a_hr = activate(
            dev_ptr,
            &IID_IAUDIO_ENDPOINT_VOLUME,
            CLSCTX_ALL.0,
            std::ptr::null_mut(),
            &mut epv_ptr,
        );
        com_rel(dev_ptr);
        if a_hr.is_err() || epv_ptr.is_null() {
            return None;
        }
        let out = f(epv_ptr);
        com_rel(epv_ptr);
        out
    })();
    if com_ok {
        CoUninitialize();
    }
    res
}

pub fn read_mic_muted() -> Option<bool> {
    unsafe {
        with_mic_endpoint_volume(|epv| {
            // IAudioEndpointVolume::GetMute is slot 15.
            let get_mute: unsafe extern "system" fn(*mut c_void, *mut i32) -> windows::core::HRESULT =
                vtbl_fn(epv, 15);
            let mut muted = 0i32;
            get_mute(epv, &mut muted).is_ok().then_some(muted != 0)
        })
    }
}

pub fn set_mic_muted(muted: bool) -> Option<bool> {
    unsafe {
        with_mic_endpoint_volume(|epv| {
            // IAudioEndpointVolume::SetMute is slot 14.
            let set_mute: unsafe extern "system" fn(
                *mut c_void,
                i32,
                *const GUID,
            ) -> windows::core::HRESULT = vtbl_fn(epv, 14);
            set_mute(epv, i32::from(muted), std::ptr::null())
                .is_ok()
                .then_some(muted)
        })
    }
}

pub fn toggle_mic_mute() -> Option<bool> {
    let cur = read_mic_muted()?;
    set_mic_muted(!cur)
}

// ---------- Windows Dark / Light Theme Toggle ----------

pub fn read_apps_dark_mode() -> bool {
    let sub = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let val = to_wide("AppsUseLightTheme");
    let mut data = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let st = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            PCWSTR(val.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast()),
            Some(&mut size),
        )
    };
    if st.0 != 0 {
        true
    } else {
        data == 0
    }
}

pub fn set_system_dark_mode(dark: bool) -> bool {
    let sub = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let val_apps = to_wide("AppsUseLightTheme");
    let val_sys = to_wide("SystemUsesLightTheme");
    let light_val: u32 = if dark { 0 } else { 1 };
    let ok1 = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            PCWSTR(val_apps.as_ptr()),
            REG_DWORD.0,
            Some((&light_val as *const u32).cast()),
            4,
        )
        .0 == 0
    };
    let ok2 = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            PCWSTR(val_sys.as_ptr()),
            REG_DWORD.0,
            Some((&light_val as *const u32).cast()),
            4,
        )
        .0 == 0
    };
    if ok1 || ok2 {
        let param = to_wide("ImmersiveColorSet");
        let mut _res = 0usize;
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                0x001A, // WM_SETTINGCHANGE
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(param.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                400,
                Some(&mut _res),
            );
        }
        true
    } else {
        false
    }
}

// ---------- WinRT Radio Controls (Wi-Fi & Bluetooth) ----------

fn query_radios() -> (bool, bool, bool, bool) {
    let mut wifi_avail = false;
    let mut wifi_on = false;
    let mut bt_avail = false;
    let mut bt_on = false;
    if let Ok(op) = Radio::GetRadiosAsync() {
        if let Ok(radios) = op.join() {
            if let Ok(size) = radios.Size() {
                for i in 0..size {
                    if let Ok(r) = radios.GetAt(i) {
                        let Ok(kind) = r.Kind() else { continue };
                        let Ok(st) = r.State() else { continue };
                        let is_on = st == RadioState::On;
                        if kind == RadioKind::WiFi {
                            wifi_avail = true;
                            wifi_on |= is_on;
                        } else if kind == RadioKind::Bluetooth {
                            bt_avail = true;
                            bt_on |= is_on;
                        }
                    }
                }
            }
        }
    }
    (wifi_avail, wifi_on, bt_avail, bt_on)
}

fn set_radio_kind_async(target_kind: RadioKind, turn_on: bool) {
    static BUSY: OnceLock<Arc<AtomicBool>> = OnceLock::new();
    let busy = BUSY.get_or_init(|| Arc::new(AtomicBool::new(false)));
    if busy.swap(true, Ordering::AcqRel) {
        return;
    }
    let busy_c = Arc::clone(busy);
    let _ = std::thread::Builder::new()
        .name("lw-radio-set".into())
        .spawn(move || {
            let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
            let target_state = if turn_on { RadioState::On } else { RadioState::Off };
            let mut toggled = false;
            if let Ok(op) = Radio::GetRadiosAsync() {
                if let Ok(radios) = op.join() {
                    if let Ok(size) = radios.Size() {
                        for i in 0..size {
                            if let Ok(r) = radios.GetAt(i) {
                                if r.Kind().ok() == Some(target_kind) {
                                    if let Ok(sop) = r.SetStateAsync(target_state) {
                                        let _ = sop.join();
                                        toggled = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !toggled {
                // Fallback: open relevant Windows Settings page if hardware denies toggle.
                let uri = if target_kind == RadioKind::WiFi {
                    "ms-settings:network-wifi"
                } else {
                    "ms-settings:bluetooth"
                };
                open_uri_or_exe(uri);
            }
            if com_ok {
                unsafe { CoUninitialize(); }
            }
            busy_c.store(false, Ordering::Release);
        });
}

pub fn toggle_wifi_async(turn_on: bool) {
    set_radio_kind_async(RadioKind::WiFi, turn_on);
}

pub fn toggle_bluetooth_async(turn_on: bool) {
    set_radio_kind_async(RadioKind::Bluetooth, turn_on);
}

pub fn poll_quick_control_state() -> QuickControlState {
    let (wifi_available, wifi_on, bt_available, bt_on) = query_radios();
    let mic_opt = read_mic_muted();
    QuickControlState {
        wifi_on,
        wifi_available,
        bt_on,
        bt_available,
        dark_mode: read_apps_dark_mode(),
        mic_muted: mic_opt.unwrap_or(false),
        mic_available: mic_opt.is_some(),
    }
}

/// Refreshes Wi-Fi, Bluetooth, Dark Mode, and WASAPI microphone state on a background
/// worker thread so `Radio::GetRadiosAsync().join()` never stalls the 120 Hz Island UI loop.
pub fn refresh_quick_control_state_async(slot: Arc<std::sync::Mutex<QuickControlState>>) {
    static BUSY: OnceLock<Arc<AtomicBool>> = OnceLock::new();
    let busy = BUSY.get_or_init(|| Arc::new(AtomicBool::new(false)));
    if busy.swap(true, Ordering::AcqRel) {
        return;
    }
    let busy_c = Arc::clone(busy);
    let _ = std::thread::Builder::new()
        .name("lw-quick-ctrl".into())
        .spawn(move || {
            let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
            let next = poll_quick_control_state();
            if let Ok(mut g) = slot.lock() {
                *g = next;
            }
            if com_ok {
                unsafe { CoUninitialize(); }
            }
            busy_c.store(false, Ordering::Release);
        });
}

pub fn open_uri_or_exe(target: &str) {
    let w = to_wide(target);
    unsafe {
        let _ = ShellExecuteW(
            None,
            windows::core::w!("open"),
            PCWSTR(w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}
