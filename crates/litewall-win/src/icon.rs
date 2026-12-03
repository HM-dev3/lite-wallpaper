//! Embedded Win32 application icon loader for crisp large and small icon frames.

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, LoadIconW, LoadImageW, SendMessageW, HICON, ICON_BIG, ICON_SMALL,
    IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    WM_SETICON,
};

fn load_icon_metric(instance: HINSTANCE, cx: i32, cy: i32) -> Option<HICON> {
    if cx <= 0 || cy <= 0 {
        return None;
    }
    let handle = unsafe {
        LoadImageW(
            Some(instance),
            PCWSTR(std::ptr::without_provenance::<u16>(1)),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR | LR_SHARED,
        )
    }
    .ok()?;
    if handle.0.is_null() {
        None
    } else {
        Some(HICON(handle.0))
    }
}

/// Loads `(big, small)` icon handles from resource ID `1`, preferring exact
/// `SM_CXICON`/`SM_CXSMICON` sizes with `LoadIconW` fallback.
pub fn load_app_icons(instance: HINSTANCE) -> (HICON, HICON) {
    let big_w = unsafe { GetSystemMetrics(SM_CXICON) }.max(32);
    let big_h = unsafe { GetSystemMetrics(SM_CYICON) }.max(32);
    let small_w = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let small_h = unsafe { GetSystemMetrics(SM_CYSMICON) }.max(16);

    let fallback = unsafe {
        LoadIconW(
            Some(instance),
            PCWSTR(std::ptr::without_provenance::<u16>(1)),
        )
    }
    .unwrap_or_default();

    let big = load_icon_metric(instance, big_w, big_h).unwrap_or(fallback);
    let small = load_icon_metric(instance, small_w, small_h).unwrap_or(big);
    (big, small)
}

/// Applies large and small icons to a window via `WM_SETICON`.
pub fn apply_window_icons(window: HWND, big: HICON, small: HICON) {
    if window.0.is_null() {
        return;
    }
    if !big.0.is_null() {
        unsafe {
            let _ = SendMessageW(
                window,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(big.0 as isize)),
            );
        }
    }
    if !small.0.is_null() {
        unsafe {
            let _ = SendMessageW(
                window,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(small.0 as isize)),
            );
        }
    }
}
