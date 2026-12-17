//! Dynamic Win10 1607+ HiDPI API loader with safe Win10 1507 (Build 10240) fallbacks.
//!
//! Avoids static import-table references to `user32.dll!GetDpiForWindow`,
//! `SetThreadDpiAwarenessContext`, `GetWindowDpiAwarenessContext`, `AdjustWindowRectExForDpi`,
//! `PhysicalToLogicalPointForPerMonitorDPI`, and `shcore.dll!GetDpiForMonitor` so binaries
//! start cleanly on every Windows 10/11 build from 1507 onward.

use std::sync::OnceLock;
use windows::core::{BOOL, HRESULT, PCSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetDC, GetDeviceCaps, MonitorFromWindow, ReleaseDC, HMONITOR, LOGPIXELSX,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT, MDT_EFFECTIVE_DPI, MONITOR_DPI_TYPE};
use windows::Win32::UI::WindowsAndMessaging::{AdjustWindowRectEx, WINDOW_EX_STYLE, WINDOW_STYLE};

fn user32_proc(name: PCSTR) -> usize {
    unsafe {
        let Ok(user32) = GetModuleHandleW(windows::core::w!("user32.dll")) else {
            return 0;
        };
        GetProcAddress(user32, name).map(|f| f as usize).unwrap_or(0)
    }
}

fn shcore_proc(name: PCSTR) -> usize {
    static SHCORE_ADDR: OnceLock<usize> = OnceLock::new();
    let module_addr = *SHCORE_ADDR.get_or_init(|| unsafe {
        LoadLibraryW(windows::core::w!("shcore.dll"))
            .map(|h| h.0 as usize)
            .unwrap_or(0)
    });
    if module_addr == 0 {
        return 0;
    }
    let module = windows::Win32::Foundation::HMODULE(module_addr as *mut core::ffi::c_void);
    unsafe { GetProcAddress(module, name).map(|f| f as usize).unwrap_or(0) }
}

pub fn dpi_for_monitor(monitor: HMONITOR) -> Option<u32> {
    if monitor.0.is_null() {
        return None;
    }
    type GetDpiForMonitorFn =
        unsafe extern "system" fn(HMONITOR, MONITOR_DPI_TYPE, *mut u32, *mut u32) -> HRESULT;
    static FN_ADDR: OnceLock<usize> = OnceLock::new();
    let addr = *FN_ADDR.get_or_init(|| shcore_proc(PCSTR(c"GetDpiForMonitor".as_ptr().cast())));
    if addr == 0 {
        return None;
    }
    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    let f: GetDpiForMonitorFn = unsafe { std::mem::transmute(addr) };
    let hr = unsafe { f(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    if hr.is_ok() && dpi_x >= 96 {
        Some(dpi_x)
    } else {
        None
    }
}

pub fn system_dpi() -> u32 {
    unsafe {
        let dc = GetDC(None);
        if !dc.0.is_null() {
            let dpi = GetDeviceCaps(Some(dc), LOGPIXELSX);
            let _ = ReleaseDC(None, dc);
            if dpi >= 96 {
                return dpi as u32;
            }
        }
    }
    96
}

pub fn dpi_for_window(hwnd: HWND) -> u32 {
    type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;
    static FN_ADDR: OnceLock<usize> = OnceLock::new();
    if !hwnd.0.is_null() {
        let addr = *FN_ADDR.get_or_init(|| user32_proc(PCSTR(c"GetDpiForWindow".as_ptr().cast())));
        if addr != 0 {
            let f: GetDpiForWindowFn = unsafe { std::mem::transmute(addr) };
            let dpi = unsafe { f(hwnd) };
            if dpi >= 96 {
                return dpi;
            }
        }
        let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        if let Some(dpi) = dpi_for_monitor(mon) {
            return dpi;
        }
    }
    system_dpi()
}

pub fn set_thread_dpi_awareness_context(ctx: DPI_AWARENESS_CONTEXT) -> DPI_AWARENESS_CONTEXT {
    if ctx.0.is_null() {
        return DPI_AWARENESS_CONTEXT(core::ptr::null_mut());
    }
    type SetThreadDpiCtxFn =
        unsafe extern "system" fn(DPI_AWARENESS_CONTEXT) -> DPI_AWARENESS_CONTEXT;
    static FN_ADDR: OnceLock<usize> = OnceLock::new();
    let addr = *FN_ADDR.get_or_init(|| {
        user32_proc(PCSTR(c"SetThreadDpiAwarenessContext".as_ptr().cast()))
    });
    if addr == 0 {
        return DPI_AWARENESS_CONTEXT(core::ptr::null_mut());
    }
    let f: SetThreadDpiCtxFn = unsafe { std::mem::transmute(addr) };
    unsafe { f(ctx) }
}

pub fn window_dpi_awareness_context(hwnd: HWND) -> DPI_AWARENESS_CONTEXT {
    if hwnd.0.is_null() {
        return DPI_AWARENESS_CONTEXT(core::ptr::null_mut());
    }
    type GetWindowDpiCtxFn = unsafe extern "system" fn(HWND) -> DPI_AWARENESS_CONTEXT;
    static FN_ADDR: OnceLock<usize> = OnceLock::new();
    let addr = *FN_ADDR.get_or_init(|| {
        user32_proc(PCSTR(c"GetWindowDpiAwarenessContext".as_ptr().cast()))
    });
    if addr == 0 {
        return DPI_AWARENESS_CONTEXT(core::ptr::null_mut());
    }
    let f: GetWindowDpiCtxFn = unsafe { std::mem::transmute(addr) };
    unsafe { f(hwnd) }
}

pub fn adjust_window_rect_ex_for_dpi(
    rect: &mut RECT,
    style: WINDOW_STYLE,
    menu: bool,
    ex_style: WINDOW_EX_STYLE,
    dpi: u32,
) -> bool {
    type AdjustRectForDpiFn =
        unsafe extern "system" fn(*mut RECT, u32, BOOL, u32, u32) -> BOOL;
    static FN_ADDR: OnceLock<usize> = OnceLock::new();
    let addr = *FN_ADDR
        .get_or_init(|| user32_proc(PCSTR(c"AdjustWindowRectExForDpi".as_ptr().cast())));
    if addr != 0 && dpi >= 96 {
        let f: AdjustRectForDpiFn = unsafe { std::mem::transmute(addr) };
        if unsafe { f(rect as *mut RECT, style.0, BOOL::from(menu), ex_style.0, dpi) }.as_bool() {
            return true;
        }
    }
    unsafe { AdjustWindowRectEx(rect, style, menu, ex_style) }.is_ok()
}

pub fn physical_to_logical_point_for_per_monitor_dpi(
    hwnd: Option<HWND>,
    point: &mut POINT,
) -> bool {
    let target = hwnd.unwrap_or_default();
    type PhysToLogFn = unsafe extern "system" fn(HWND, *mut POINT) -> BOOL;
    static FN_ADDR: OnceLock<usize> = OnceLock::new();
    let addr = *FN_ADDR.get_or_init(|| {
        user32_proc(PCSTR(
            c"PhysicalToLogicalPointForPerMonitorDPI".as_ptr().cast(),
        ))
    });
    if addr == 0 {
        return false;
    }
    let f: PhysToLogFn = unsafe { std::mem::transmute(addr) };
    unsafe { f(target, point as *mut POINT) }.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::WS_OVERLAPPEDWINDOW;

    #[test]
    fn dynamic_dpi_wrappers_fall_back_safely() {
        assert!(dpi_for_window(HWND::default()) >= 96);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 800,
            bottom: 600,
        };
        assert!(adjust_window_rect_ex_for_dpi(
            &mut rect,
            WS_OVERLAPPEDWINDOW,
            false,
            WINDOW_EX_STYLE(0),
            96,
        ));
        assert!(rect.right - rect.left >= 800);
        assert!(rect.bottom - rect.top >= 600);
    }
}
