//! Windows 10 (1507–22H2) and Windows 11 (21H2–26300+) Taskbar Customizer:
//! - Multi-monitor `Shell_TrayWnd` + `Shell_SecondaryTrayWnd` enumeration
//! - Clear, Pill, Islands, Shelf, and Prism taskbar themes with configurable tint opacity
//! - Edge-aware, DPI-scaled floating / rounded shape + top border toggle + solid-when-maximized
//! - Fullscreen-aware suspension & clean exit recovery
//! - Windows 11 XAML Diagnostics TAP bridge (`LiteWallpaper.TaskbarTap.dll` v5) with
//!   clean v3/v4 upgrade handoff, fast boot-retry attach, `SlotBusy` detection, and auto-restore.

use crate::session::windows_build;
use crate::strings::to_wide;
use litewall_core::shell_panels::{shell_panel_style_code, ShellPanelsSettings};
use litewall_core::taskbar::{accent_abgr, effective_style, taskbar_tint_argb, TaskbarSettings};
use litewall_core::Json;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{GUID, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, COLORREF, ERROR_SUCCESS, HANDLE, HLOCAL, HWND, INVALID_HANDLE_VALUE,
    LPARAM, RECT,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, DeleteObject, GetDC, GetDeviceCaps, GetMonitorInfoW, MonitorFromWindow,
    RedrawWindow, ReleaseDC, SetWindowRgn, HGDIOBJ, HMONITOR, LOGPIXELSX, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSidToSidW, GetNamedSecurityInfoW, SetEntriesInAclW, SetNamedSecurityInfoW,
    EXPLICIT_ACCESS_W, GRANT_ACCESS, MULTIPLE_TRUSTEE_OPERATION, SE_FILE_OBJECT, TRUSTEE_IS_SID,
    TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows::Win32::Security::{
    EqualSid, GetAce, GetAclInformation, AclSizeInformation, ACCESS_ALLOWED_ACE, ACE_FLAGS,
    ACE_HEADER, ACL, ACL_SIZE_INFORMATION, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION,
    INHERIT_ONLY_ACE, NO_INHERITANCE, OBJECT_INHERIT_ACE, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
    MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, GetExitCodeProcess, OpenEventW, OpenProcess, SetEvent,
    EVENT_MODIFY_STATE, PROCESS_QUERY_LIMITED_INFORMATION, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetForegroundWindow, GetLayeredWindowAttributes,
    GetTopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, GW_HWNDNEXT,
    GW_HWNDPREV, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_THICKFRAME,
};

use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
const TAP_SHARED_MAGIC: u32 = 0x4C57_5450;
const TAP_SHARED_VERSION: u32 = 53;
const TAP_SHARED_SIZE: usize = 544;
const TAP_BAR_SLOTS: usize = 8;
pub(crate) const MAX_TAP_RETRIES: u32 = 6;
const TAP_OK_TIMEOUT_MS: u64 = 2000;
const CLSID_LITEWALL_TASKBAR_TAP: GUID =
    GUID::from_u128(0x8D4599C6_018A_460B_A125_747AE3AE65CB);

#[repr(C)]
struct LegacyTapSharedState {
    magic: u32,
    version: AtomicU32,
    seq: AtomicU32,
    enabled: AtomicU32,
    mode: AtomicU32,
    tint_argb: AtomicU32,
    blur_amount_x10: AtomicU32,
    floating: AtomicU32,
    corner_radius: AtomicU32,
    hide_border: AtomicU32,
    shutdown: AtomicU32,
    tap_attached: AtomicU32,
    _rest: [u32; 20],
}
const _: () = assert!(std::mem::size_of::<LegacyTapSharedState>() == 128);

#[repr(C)]
struct TapBarMetricsSlot {
    valid: AtomicU32,
    bar_w_dip_x10: AtomicU32,
    content_left_dip_x10: AtomicU32,
    content_right_dip_x10: AtomicU32,
    left_widget_right_dip_x10: AtomicU32,
    tray_left_dip_x10: AtomicU32,
    hwnd_lo: AtomicU32,
    hwnd_hi: AtomicU32,
    bg_key_lo: AtomicU32,
    bg_key_hi: AtomicU32,
    tray_right_dip_x10: AtomicU32,
    _pad: [u32; 1],
}
const _: () = assert!(std::mem::size_of::<TapBarMetricsSlot>() == 48);

#[repr(C)]
struct TapSharedState {
    magic: u32,
    version: AtomicU32,
    seq: AtomicU32,
    enabled: AtomicU32,
    mode: AtomicU32,
    tint_argb: AtomicU32,
    blur_amount_x10: AtomicU32,
    floating: AtomicU32,
    corner_radius: AtomicU32,
    hide_border: AtomicU32,
    shutdown: AtomicU32,
    tap_attached: AtomicU32,
    styled_bars: AtomicU32,
    brush_mode_used: AtomicU32,
    last_hr: AtomicI32,
    runtime_pid: AtomicU32,
    margin_x: AtomicU32,
    margin_y: AtomicU32,
    applied_seq: AtomicU32,
    vtc_calls: AtomicU32,
    vtc_frames: AtomicU32,
    vtc_bg_names: AtomicU32,
    vtc_apply_ok: AtomicU32,
    diag_advise_hr: AtomicI32,
    paused_for_fullscreen: AtomicU32,
    metrics_seq: AtomicU32,
    bar_count: AtomicU32,
    rim_intensity: AtomicU32,
    adaptive_frost: AtomicU32,
    compact_height: AtomicU32,
    adaptive_tint_rgb: AtomicU32,
    wallpaper_is_light: AtomicU32,
    bars: [TapBarMetricsSlot; TAP_BAR_SLOTS],
    smooth_hud_left_w_x10: AtomicU32,
    smooth_hud_right_w_x10: AtomicU32,
    flyout_glass_packed: AtomicU32,
    tweaks_packed: AtomicU32,
    tweaks_extra: AtomicU32,
    _tweaks_pad: [u32; 3],
}
const _: () = assert!(std::mem::size_of::<TapSharedState>() == TAP_SHARED_SIZE);

pub fn pack_tap_tweaks(s: &TaskbarSettings) -> (u32, u32) {
    let h = if s.height_px == 0 {
        0u32
    } else {
        u32::from(s.height_px.clamp(36, 68))
    };
    let cols = if s.overflow_grid_cols == 0 {
        0u32
    } else {
        u32::from(s.overflow_grid_cols.clamp(3, 8))
    };
    // Bits 0..2 reserved (always 0 = native bottom taskbar).
    let packed = (u32::from(s.dock_animation) << 2)
        | ((u32::from(s.dock_max_scale_pct.clamp(110, 155)) & 0xFF) << 3)
        | ((h & 0xFF) << 11)
        | ((u32::from(s.icon_scale_pct.clamp(75, 140)) & 0xFF) << 19)
        | ((s.tray_hide_flags() & 0x1F) << 27);
    let extra = (u32::from(s.tray_icon_spacing.min(16)) & 0xFF) | ((cols & 0xFF) << 8);
    (packed, extra)
}

pub fn pack_flyout_glass(s: &ShellPanelsSettings) -> u32 {
    let en = u32::from(s.enabled);
    let op = u32::from(s.opacity.min(100)) & 0x7F;
    let bl = u32::from(s.blur_amount.min(40)) & 0x3F;
    let cr = u32::from(s.corner_radius.min(28)) & 0x1F;
    let st = shell_panel_style_code(&s.style) & 0x07;
    en | (op << 1) | (bl << 8) | (cr << 14) | (st << 19)
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskbarLiveBounds {
    pub hwnd: isize,
    pub bar_width_dip: f32,
    pub content_left_dip: f32,
    pub content_right_dip: f32,
    pub left_widget_right_dip: f32,
    pub tray_left_dip: f32,
    pub tray_right_dip: f32,
}

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_GRADIENT: u32 = 1;
const ACCENT_ENABLE_TRANSPARENTGRADIENT: u32 = 2;
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

type SwcaFn = unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;
type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;
type InitXamlDiagExFn = unsafe extern "system" fn(
    PCWSTR,
    u32,
    PCWSTR,
    PCWSTR,
    *const GUID,
    PCWSTR,
) -> HRESULT;

fn swca_fn() -> Option<SwcaFn> {
    static FN: OnceLock<Option<usize>> = OnceLock::new();
    let addr = *FN.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(windows::core::w!("user32.dll"))
            .or_else(|_| LoadLibraryW(windows::core::w!("user32.dll")))
            .ok()?;
        let proc = GetProcAddress(user32, PCSTR(c"SetWindowCompositionAttribute".as_ptr().cast()))?;
        Some(proc as usize)
    });
    addr.map(|p| unsafe { std::mem::transmute::<usize, SwcaFn>(p) })
}

pub(crate) fn dpi_for_window(hwnd: HWND) -> u32 {
    static FN: OnceLock<Option<usize>> = OnceLock::new();
    let addr = *FN.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(windows::core::w!("user32.dll")).ok()?;
        let proc = GetProcAddress(user32, PCSTR(c"GetDpiForWindow".as_ptr().cast()))?;
        Some(proc as usize)
    });
    if let Some(p) = addr {
        let f: GetDpiForWindowFn = unsafe { std::mem::transmute(p) };
        let dpi = unsafe { f(hwnd) };
        if dpi >= 96 {
            return dpi;
        }
    }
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

pub fn read_system_uses_light_theme() -> bool {
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value = to_wide("SystemUsesLightTheme");
    let mut dword = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut dword as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status.0 == 0 && dword == 1
}

/// Returns whether Windows Personalize "Transparency effects" (`EnableTransparency`) is enabled.
/// Defaults to `true` when the registry value is absent so fresh setups attempt native glass/acrylic.
pub(crate) fn read_system_transparency_enabled() -> bool {
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value = to_wide("EnableTransparency");
    let mut dword = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut dword as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    !(status.0 == 0 && dword == 0)
}

fn hwnd_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 96];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

#[derive(Clone, Copy)]
pub struct TaskbarWindow {
    pub hwnd: HWND,
    pub monitor: HMONITOR,
    pub rect: RECT,
    pub is_primary: bool,
}

pub fn enum_taskbars(all_monitors: bool) -> Vec<TaskbarWindow> {
    struct Ctx {
        all_monitors: bool,
        found: Vec<TaskbarWindow>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let class = hwnd_class(hwnd);
        let is_primary = class == "Shell_TrayWnd";
        let match_class = is_primary || (ctx.all_monitors && class == "Shell_SecondaryTrayWnd");
        if match_class {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok() {
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                if !ctx.found.iter().any(|t| t.hwnd == hwnd) {
                    ctx.found.push(TaskbarWindow {
                        hwnd,
                        monitor: mon,
                        rect,
                        is_primary,
                    });
                }
            }
        }
        windows::core::BOOL(1)
    }

    let mut ctx = Ctx {
        all_monitors,
        found: Vec::new(),
    };
    let primary_cls = to_wide("Shell_TrayWnd");
    if let Ok(primary) = unsafe { FindWindowW(PCWSTR(primary_cls.as_ptr()), None) } {
        if !primary.0.is_null() {
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(primary, &mut rect) }.is_ok() {
                let mon = unsafe { MonitorFromWindow(primary, MONITOR_DEFAULTTONEAREST) };
                ctx.found.push(TaskbarWindow {
                    hwnd: primary,
                    monitor: mon,
                    rect,
                    is_primary: true,
                });
            }
        }
    }
    if all_monitors {
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
        }
    }
    ctx.found
}

unsafe fn window_taskbar_target(
    hwnd: HWND,
    own_pid: u32,
    allow_toolwindow: bool,
) -> Option<(HMONITOR, RECT)> {
    if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return None;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == own_pid || crate::desktop::is_desktop_shell_overlay(hwnd) {
        return None;
    }
    let mut cloaked = 0u32;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
    {
        return None;
    }
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if (!allow_toolwindow && (ex_style & WS_EX_TOOLWINDOW.0) != 0)
        || (ex_style & WS_EX_NOACTIVATE.0) != 0
        || (ex_style & WS_EX_TRANSPARENT.0) != 0
    {
        return None;
    }
    if (ex_style & WS_EX_LAYERED.0) != 0 {
        let mut alpha = 255u8;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)).is_ok()
            && (flags.0 & LWA_ALPHA.0) != 0
            && alpha == 0
        {
            return None;
        }
    }
    let class = hwnd_class(hwnd);
    if matches!(
        class.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "ForegroundStaging"
            | "ApplicationManager_DesktopShellWindow"
            | "MultitaskingViewFrame"
            | "Shell_InputSwitchTopLevelWindow"
            | "ImmersiveLauncher"
            | "EdgeUiInputTopWndClass"
            | "EdgeUiInputWndClass"
            | "DummyDWMListenerWindow"
            | "Windows.UI.Input.InputSite.WindowClass"
            | "Windows.UI.Composition.DesktopWindowContentBridge"
            | "Shell_InputSwitchDismissOverlay"
            | "Shell_LightDismissOverlay"
            | "Shell_Dim"
            | "LockScreenBackstopFrame"
            | "Windows.Internal.Shell.TabProxyWindow"
            | "TaskListThumbnailWnd"
            | "NotifyIconOverflowWindow"
            | "Xaml_WindowedPopupClass"
    ) {
        return None;
    }
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err()
        || rect.right <= rect.left
        || rect.bottom <= rect.top
    {
        return None;
    }
    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    Some((mon, rect))
}

fn monitor_has_maximized(target_mon: HMONITOR, own_pid: u32) -> bool {
    struct Ctx {
        target_mon: HMONITOR,
        own_pid: u32,
        found: bool,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        if !IsZoomed(hwnd).as_bool() {
            return windows::core::BOOL(1);
        }
        let Some((mon, rect)) = window_taskbar_target(hwnd, ctx.own_pid, false) else {
            return windows::core::BOOL(1);
        };
        if mon != ctx.target_mon {
            return windows::core::BOOL(1);
        }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let work_w = (mi.rcWork.right - mi.rcWork.left).max(1);
            let work_h = (mi.rcWork.bottom - mi.rcWork.top).max(1);
            let win_w = rect.right - rect.left;
            let win_h = rect.bottom - rect.top;
            if win_w * 4 < work_w * 3 || win_h * 4 < work_h * 3 {
                return windows::core::BOOL(1);
            }
        }
        ctx.found = true;
        windows::core::BOOL(0)
    }
    let mut ctx = Ctx {
        target_mon,
        own_pid,
        found: false,
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.found
}

pub(crate) fn is_fullscreen_rect_and_style(
    rect: RECT,
    win_rect: RECT,
    mon_rect: RECT,
    work_rect: RECT,
    zoomed: bool,
    style: u32,
) -> bool {
    let covers_monitor = rect.left <= mon_rect.left + 2
        && rect.top <= mon_rect.top + 2
        && rect.right >= mon_rect.right - 2
        && rect.bottom >= mon_rect.bottom - 2;
    if !covers_monitor {
        return false;
    }
    let work_differs = work_rect.left != mon_rect.left
        || work_rect.top != mon_rect.top
        || work_rect.right != mon_rect.right
        || work_rect.bottom != mon_rect.bottom;
    let borderless_or_no_chrome =
        (style & WS_CAPTION.0) != WS_CAPTION.0 || (style & WS_THICKFRAME.0) == 0;
    // Chromium/Edge/Electron F11 and HTML5 fullscreen often keep WS_MAXIMIZE | WS_CAPTION |
    // WS_THICKFRAME, yet drop the -7..-8px invisible resize border overhang so win_rect sits
    // flush with mon_rect (distinguishable from a normal maximized window even with auto-hide taskbar).
    let exact_monitor_fit = win_rect.left >= mon_rect.left - 2
        && win_rect.top >= mon_rect.top - 2
        && win_rect.right <= mon_rect.right + 2
        && win_rect.bottom <= mon_rect.bottom + 2;
    work_differs || !zoomed || borderless_or_no_chrome || exact_monitor_fit
}

unsafe fn hwnd_is_fullscreen_on_monitor(
    hwnd: HWND,
    target_mon: HMONITOR,
    own_pid: u32,
) -> bool {
    let Some((mon, fallback_rect)) = window_taskbar_target(hwnd, own_pid, false) else {
        return false;
    };
    if mon != target_mon {
        return false;
    }
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(mon, &mut mi).as_bool() {
        return false;
    }
    let mut frame = RECT::default();
    let rect = if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut frame as *mut RECT as *mut c_void,
        std::mem::size_of::<RECT>() as u32,
    )
    .is_ok()
        && frame.right > frame.left
        && frame.bottom > frame.top
    {
        frame
    } else {
        fallback_rect
    };
    let zoomed = IsZoomed(hwnd).as_bool();
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    is_fullscreen_rect_and_style(rect, fallback_rect, mi.rcMonitor, mi.rcWork, zoomed, style)
}

pub fn monitor_has_fullscreen(bar_hwnd: HWND, target_mon: HMONITOR, own_pid: u32) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if crate::desktop::fullscreen_notification_state_active()
            && (fg.0.is_null() || MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == target_mon)
        {
            if crate::desktop::exclusive_d3d_fullscreen_active() {
                return true;
            }
            if !fg.0.is_null() {
                if let Some((mon, rect)) = window_taskbar_target(fg, own_pid, false) {
                    if mon == target_mon {
                        let mut mi = MONITORINFO {
                            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                            ..Default::default()
                        };
                        if GetMonitorInfoW(mon, &mut mi).as_bool()
                            && rect.left <= mi.rcMonitor.left + 2
                            && rect.top <= mi.rcMonitor.top + 2
                            && rect.right >= mi.rcMonitor.right - 2
                            && rect.bottom >= mi.rcMonitor.bottom - 2
                        {
                            return true;
                        }
                    }
                }
            }
        }
        if !fg.0.is_null() && hwnd_is_fullscreen_on_monitor(fg, target_mon, own_pid) {
            return true;
        }
        if let Ok(top) = GetTopWindow(None) {
            let mut cur = Some(top);
            let mut seen_visible = 0u32;
            while let Some(w) = cur.filter(|h| !h.0.is_null()) {
                if seen_visible >= 64 {
                    break;
                }
                if IsWindowVisible(w).as_bool() {
                    let cls = hwnd_class(w);
                    if cls == "Progman" || cls == "WorkerW" {
                        break;
                    }
                    seen_visible += 1;
                    if hwnd_is_fullscreen_on_monitor(w, target_mon, own_pid) {
                        return true;
                    }
                }
                cur = GetWindow(w, GW_HWNDNEXT).ok();
            }
            return false;
        }
        let mut cur = GetWindow(bar_hwnd, GW_HWNDPREV).ok();
        for _ in 0..64 {
            let Some(w) = cur.filter(|h| !h.0.is_null()) else {
                break;
            };
            if hwnd_is_fullscreen_on_monitor(w, target_mon, own_pid) {
                return true;
            }
            cur = GetWindow(w, GW_HWNDPREV).ok();
        }
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapStatus {
    NotNeeded,
    Disabled,
    Pending,
    Attached,
    SlotBusy,
    PolicyBlocked,
    DllMissing,
    Failed(i32),
}

impl TapStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotNeeded => "not-needed",
            Self::Disabled => "disabled",
            Self::Pending => "pending",
            Self::Attached => "attached",
            Self::SlotBusy => "slot-busy",
            Self::PolicyBlocked => "policy-blocked",
            Self::DllMissing => "dll-missing",
            Self::Failed(_) => "failed",
        }
    }
}

pub(crate) fn policy_block_hr_from_win32(code: u32) -> Option<HRESULT> {
    match code {
        1260 => Some(HRESULT(0x8007_04ECu32 as i32)), // ERROR_ACCESS_DISABLED_BY_POLICY
        4551 => Some(HRESULT(0x8007_11C7u32 as i32)), // ERROR_SYSTEM_INTEGRITY_POLICY_VIOLATION (Smart App Control)
        577 => Some(HRESULT(0x8007_0241u32 as i32)),  // ERROR_INVALID_IMAGE_HASH
        0xC000_0428 => Some(HRESULT(0xC000_0428u32 as i32)), // STATUS_INVALID_IMAGE_HASH
        _ => None,
    }
}

pub(crate) fn is_policy_block_hr(hr: HRESULT) -> bool {
    matches!(
        hr.0 as u32,
        0x8007_04EC | 0x8007_11C7 | 0x8007_0241 | 0x800B_0100 | 0x8007_0005 | 0xC000_0428
    )
}

#[derive(Clone, PartialEq, Eq)]
struct TapConfigParams {
    enabled: bool,
    mode: u32,
    tint_argb: u32,
    blur_amount_x10: u32,
    floating: bool,
    corner_radius: u32,
    hide_border: bool,
    margin_x: u32,
    margin_y: u32,
    rim_intensity: u32,
    adaptive_frost: bool,
    compact_height: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    paused_for_fullscreen: bool,
    smooth_hud_left_w_x10: u32,
    smooth_hud_right_w_x10: u32,
    flyout_glass_packed: u32,
    tweaks_packed: u32,
    tweaks_extra: u32,
}

#[derive(Clone, Debug)]
struct TapTelemetry {
    status: TapStatus,
    bg_fill_count: u32,
    brush_mode_used: u32,
    last_hr: i32,
    vtc_calls: u32,
    vtc_frames: u32,
    vtc_bg_names: u32,
    vtc_apply_ok: u32,
    diag_advise_hr: i32,
}

struct TapBridge {
    map_handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    config_event: HANDLE,
    map_name: String,
    event_name: String,
    explorer_pid: u32,
    legacy_cleaned_pid: u32,
    init_result: Arc<Mutex<Option<(HRESULT, Instant)>>>,
    init_in_flight: bool,
    init_active: Arc<AtomicBool>,
    dll_missing: bool,
    retry_count: u32,
    next_retry_at: Option<Instant>,
    last_retry_at: Option<Instant>,
    conflicting_styler: Option<&'static str>,
    conflict_checked: bool,
    seq: u32,
    last_pushed: Option<TapConfigParams>,
}

pub(crate) fn classify_conflicting_process_name(name: &str) -> Option<&'static str> {
    if name.eq_ignore_ascii_case("translucenttb.exe") {
        Some("TranslucentTB")
    } else if name.eq_ignore_ascii_case("roundedtb.exe") {
        Some("RoundedTB")
    } else if name.eq_ignore_ascii_case("taskbarx.exe") {
        Some("TaskbarX")
    } else {
        None
    }
}

pub(crate) fn classify_conflicting_module_name(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("wh-taskbar")
        || (lower.starts_with("wh-") && lower.contains("taskbar"))
        || (lower.contains("windhawk") && lower.contains("taskbar"))
    {
        Some("Windhawk")
    } else if lower.starts_with("startallback") {
        Some("StartAllBack")
    } else if lower.starts_with("ep_taskbar") || lower.starts_with("explorerpatcher") {
        Some("ExplorerPatcher")
    } else if lower == "translucenttb.dll" || lower == "explorerhooks.dll" {
        Some("TranslucentTB")
    } else {
        None
    }
}

fn wide_z_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn detect_conflicting_taskbar_styler(shell_pid: u32) -> Option<&'static str> {
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut pe = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut pe).is_ok() {
                loop {
                    let exe = wide_z_to_string(&pe.szExeFile);
                    if let Some(found) = classify_conflicting_process_name(&exe) {
                        let _ = CloseHandle(snap);
                        return Some(found);
                    }
                    if Process32NextW(snap, &mut pe).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        if shell_pid != 0 {
            if let Ok(snap) =
                CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, shell_pid)
            {
                let mut me = MODULEENTRY32W {
                    dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
                    ..Default::default()
                };
                if Module32FirstW(snap, &mut me).is_ok() {
                    loop {
                        let module = wide_z_to_string(&me.szModule);
                        if let Some(found) = classify_conflicting_module_name(&module) {
                            let _ = CloseHandle(snap);
                            return Some(found);
                        }
                        if Module32NextW(snap, &mut me).is_err() {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
        }
    }
    None
}

pub(crate) fn classify_tap_terminal_status(
    hr: HRESULT,
    timed_out_ok: bool,
    conflicting_styler: Option<&'static str>,
) -> TapStatus {
    if is_policy_block_hr(hr) {
        TapStatus::PolicyBlocked
    } else if conflicting_styler.is_some() {
        TapStatus::SlotBusy
    } else if hr.is_err() {
        TapStatus::Failed(hr.0)
    } else if timed_out_ok {
        TapStatus::Failed(-2147467259)
    } else {
        TapStatus::Pending
    }
}

pub fn is_taskbar_auto_hide_enabled() -> bool {
    if TapBridge::current_shell_pid() == 0 {
        return false;
    }
    let mut abd = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) };
    (state & (ABS_AUTOHIDE as usize)) != 0
}

pub(crate) fn effective_floating_for_auto_hide(floating: bool, auto_hide: bool) -> bool {
    floating && !auto_hide
}

/// Returns `true` when at least 24px of a taskbar's shorter axis lies inside its monitor rect.
/// Tucked auto-hide taskbars overlap the monitor by only 1–2px.
pub(crate) fn is_taskbar_rect_revealed_on_monitor(bar_rect: RECT, mon_rect: RECT) -> bool {
    let bw = (bar_rect.right - bar_rect.left).max(0);
    let bh = (bar_rect.bottom - bar_rect.top).max(0);
    if bw == 0 || bh == 0 {
        return false;
    }
    let inter_w = (bar_rect.right.min(mon_rect.right) - bar_rect.left.max(mon_rect.left)).max(0);
    let inter_h = (bar_rect.bottom.min(mon_rect.bottom) - bar_rect.top.max(mon_rect.top)).max(0);
    if bw >= bh {
        inter_w >= 48 && inter_h >= 24
    } else {
        inter_h >= 48 && inter_w >= 24
    }
}

fn is_any_taskbar_revealed(bars: &[TaskbarWindow]) -> bool {
    bars.iter().any(|bar| {
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(bar.monitor, &mut mi) }.as_bool() {
            is_taskbar_rect_revealed_on_monitor(bar.rect, mi.rcMonitor)
        } else {
            true
        }
    })
}

pub(crate) fn is_transient_xaml_attach_result_for(
    hr: HRESULT,
    completed_at: Instant,
    retry_count: u32,
    auto_hide: bool,
    vtc_calls: u32,
) -> bool {
    let code = hr.0;
    if code == -2147023728 || code == -2147467259 {
        return retry_count < MAX_TAP_RETRIES;
    }
    // Issue #68: when Windows taskbar auto-hide is enabled, Explorer may return E_UNEXPECTED
    // (0x8000FFFF) before delivering any VTC callbacks while the bar is tucked off-screen.
    if code == -2147418113 && auto_hide && vtc_calls == 0 {
        return retry_count < MAX_TAP_RETRIES;
    }
    hr.is_ok() && retry_count < 2 && completed_at.elapsed() >= Duration::from_millis(1500)
}

pub(crate) fn is_transient_xaml_attach_result(
    hr: HRESULT,
    completed_at: Instant,
    retry_count: u32,
) -> bool {
    is_transient_xaml_attach_result_for(hr, completed_at, retry_count, false, 0)
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01B3);
    }
    hash
}

unsafe fn dacl_already_grants_rx(dacl: *const ACL, sids: &[PSID; 2], rx_mask: u32) -> bool {
    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
    if dacl.is_null() {
        return false;
    }
    let mut size_info = ACL_SIZE_INFORMATION::default();
    if GetAclInformation(
        dacl,
        (&mut size_info as *mut ACL_SIZE_INFORMATION).cast(),
        std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
        AclSizeInformation,
    )
    .is_err()
    {
        return false;
    }
    let mut matched = [false; 2];
    for i in 0..size_info.AceCount {
        let mut ace_ptr: *mut c_void = std::ptr::null_mut();
        if GetAce(dacl, i, &mut ace_ptr).is_err() || ace_ptr.is_null() {
            continue;
        }
        let header = &*(ace_ptr as *const ACE_HEADER);
        if header.AceType != ACCESS_ALLOWED_ACE_TYPE
            || (header.AceFlags & (INHERIT_ONLY_ACE.0 as u8)) != 0
        {
            continue;
        }
        let ace = &*(ace_ptr as *const ACCESS_ALLOWED_ACE);
        if (ace.Mask & rx_mask) != rx_mask {
            continue;
        }
        let ace_sid = PSID((&ace.SidStart as *const u32).cast_mut().cast());
        for (idx, req_sid) in sids.iter().enumerate() {
            if !matched[idx] && EqualSid(ace_sid, *req_sid).is_ok() {
                matched[idx] = true;
            }
        }
        if matched[0] && matched[1] {
            return true;
        }
    }
    false
}

fn ensure_appcontainer_rx_acl_with_inherit(path: &Path, inherit_children: bool) -> bool {
    // FILE_GENERIC_READ (0x00120089) | FILE_GENERIC_EXECUTE (0x001200A0) = 0x001200A9
    const RX_ACCESS: u32 = 0x0012_00A9;
    let wide_path = to_wide(&path.to_string_lossy());
    let sids_w = [to_wide("S-1-15-2-1"), to_wide("S-1-5-32-545")];
    let mut sid_ptrs = [PSID::default(); 2];
    unsafe {
        for (i, sid_w) in sids_w.iter().enumerate() {
            if ConvertStringSidToSidW(PCWSTR(sid_w.as_ptr()), &mut sid_ptrs[i]).is_err()
                || sid_ptrs[i].0.is_null()
            {
                for s in sid_ptrs {
                    if !s.0.is_null() {
                        let _ = LocalFree(Some(HLOCAL(s.0)));
                    }
                }
                return false;
            }
        }

        let mut old_dacl: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let err = GetNamedSecurityInfoW(
            PCWSTR(wide_path.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut old_dacl),
            None,
            &mut sd,
        );
        if err != ERROR_SUCCESS {
            for s in sid_ptrs {
                if !s.0.is_null() {
                    let _ = LocalFree(Some(HLOCAL(s.0)));
                }
            }
            return false;
        }

        if dacl_already_grants_rx(old_dacl as *const ACL, &sid_ptrs, RX_ACCESS) {
            if !sd.0.is_null() {
                let _ = LocalFree(Some(HLOCAL(sd.0)));
            }
            for s in sid_ptrs {
                if !s.0.is_null() {
                    let _ = LocalFree(Some(HLOCAL(s.0)));
                }
            }
            return true;
        }

        let inheritance: ACE_FLAGS = if inherit_children && path.is_dir() {
            CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE
        } else {
            NO_INHERITANCE
        };
        let entries: [EXPLICIT_ACCESS_W; 2] = sid_ptrs.map(|sid| EXPLICIT_ACCESS_W {
            grfAccessPermissions: RX_ACCESS,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: inheritance,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: std::ptr::null_mut(),
                MultipleTrusteeOperation: MULTIPLE_TRUSTEE_OPERATION(0),
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstrName: windows::core::PWSTR(sid.0.cast()),
            },
        });

        let mut new_dacl: *mut ACL = std::ptr::null_mut();
        let acl_err = SetEntriesInAclW(Some(&entries), Some(old_dacl as *const ACL), &mut new_dacl);
        let ok = if acl_err == ERROR_SUCCESS && !new_dacl.is_null() {
            let mut mutable_path = wide_path;
            let set_err = SetNamedSecurityInfoW(
                PCWSTR(mutable_path.as_mut_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(new_dacl as *const ACL),
                None,
            );
            let _ = LocalFree(Some(HLOCAL(new_dacl.cast())));
            set_err == ERROR_SUCCESS
        } else {
            false
        };

        if !sd.0.is_null() {
            let _ = LocalFree(Some(HLOCAL(sd.0)));
        }
        for s in sid_ptrs {
            if !s.0.is_null() {
                let _ = LocalFree(Some(HLOCAL(s.0)));
            }
        }
        ok
    }
}

fn ensure_appcontainer_rx_acl(path: &Path) -> bool {
    ensure_appcontainer_rx_acl_with_inherit(path, false)
}

fn find_canonical_tap_dll() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    for name in ["LiteWallpaper.TaskbarTap.dll", "litewall_taskbar_tap.dll"] {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub(crate) fn has_canonical_tap_dll() -> bool {
    find_canonical_tap_dll().is_some()
}

fn strip_zone_identifier(path: &Path) {
    let ads = format!("{}:Zone.Identifier", path.display());
    let _ = std::fs::remove_file(ads);
}

fn stage_versioned_tap_dll(canonical: &Path) -> Option<PathBuf> {
    strip_zone_identifier(canonical);
    let canon_meta = std::fs::metadata(canonical).ok()?;
    let canon_len = canon_meta.len();
    let canon_mtime_ns = canon_meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let data_dir = crate::paths::data_directory().ok()?;
    let cache_dir = data_dir.join("TapCache");
    let stamp_path = cache_dir.join(format!(".stamp-v{TAP_SHARED_VERSION}"));
    let expected_prefix = format!("{canon_len}:{canon_mtime_ns}:");
    let dll_prefix = format!("LiteWallpaper.TaskbarTap.v{TAP_SHARED_VERSION}-");
    if let Ok(stamp) = std::fs::read_to_string(&stamp_path) {
        if let Some(target_name) = stamp.trim().strip_prefix(&expected_prefix) {
            if !target_name.is_empty()
                && !target_name.contains(['/', '\\'])
                && target_name.starts_with(&dll_prefix)
                && target_name.ends_with(".dll")
            {
                let staged = cache_dir.join(target_name);
                if std::fs::metadata(&staged).is_ok_and(|m| m.len() == canon_len) {
                    strip_zone_identifier(&staged);
                    let _ = ensure_appcontainer_rx_acl_with_inherit(&staged, false);
                    return Some(staged);
                }
            }
        }
    }

    let bytes = std::fs::read(canonical).ok()?;
    let hash = fnv1a64(&bytes);
    // Grant RX on data_dir WITHOUT inheriting onto WebView2Data/cursor-cache (898+ files).
    let _ = ensure_appcontainer_rx_acl_with_inherit(&data_dir, false);
    std::fs::create_dir_all(&cache_dir).ok()?;
    let _ = ensure_appcontainer_rx_acl_with_inherit(&cache_dir, true);

    let target_name = format!("LiteWallpaper.TaskbarTap.v{TAP_SHARED_VERSION}-{hash:016x}.dll");
    let staged = cache_dir.join(&target_name);
    let need_write = match std::fs::metadata(&staged) {
        Ok(meta) => meta.len() != bytes.len() as u64,
        Err(_) => true,
    };
    if need_write {
        let pid = unsafe { GetCurrentProcessId() };
        let tmp = cache_dir.join(format!(".stage-{pid}-{hash:016x}.tmp"));
        std::fs::write(&tmp, &bytes).ok()?;
        let _ = ensure_appcontainer_rx_acl_with_inherit(&tmp, false);
        if std::fs::rename(&tmp, &staged).is_err() {
            let _ = std::fs::remove_file(&tmp);
            if !staged.is_file() {
                return None;
            }
        }
    }
    let _ = ensure_appcontainer_rx_acl_with_inherit(&staged, false);
    strip_zone_identifier(&staged);

    if let Ok(entries) = std::fs::read_dir(&cache_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.starts_with("LiteWallpaper.TaskbarTap.") && n.ends_with(".dll") && n != target_name
            }) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    let _ = std::fs::write(
        &stamp_path,
        format!("{canon_len}:{canon_mtime_ns}:{target_name}"),
    );
    Some(staged)
}

pub(crate) fn resolve_tap_dll_path() -> Option<PathBuf> {
    static RESOLVED_TAP_PATH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    let cache = RESOLVED_TAP_PATH.get_or_init(|| Mutex::new(None));
    let mut guard = cache.lock().unwrap();
    if let Some(ref existing) = *guard {
        if existing.is_file() {
            return Some(existing.clone());
        }
    }
    let canonical = find_canonical_tap_dll()?;
    let resolved = if let Some(staged) = stage_versioned_tap_dll(&canonical) {
        staged
    } else {
        let _ = ensure_appcontainer_rx_acl(&canonical);
        canonical
    };
    *guard = Some(resolved.clone());
    Some(resolved)
}

pub(crate) fn next_tap_seq(cur_shm_seq: u32, local_seq: u32) -> u32 {
    cur_shm_seq.max(local_seq).wrapping_add(1).max(1)
}

pub(crate) fn is_live_other_runtime(pid: u32) -> bool {
    if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
        return false;
    }
    unsafe {
        let Ok(proc_h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut exit_code = 0u32;
        let alive = GetExitCodeProcess(proc_h, &mut exit_code).is_ok() && exit_code == 259;
        let _ = CloseHandle(proc_h);
        alive
    }
}

impl TapBridge {
    fn new() -> Self {
        Self {
            map_handle: HANDLE::default(),
            view: MEMORY_MAPPED_VIEW_ADDRESS::default(),
            config_event: HANDLE::default(),
            map_name: String::new(),
            event_name: String::new(),
            explorer_pid: 0,
            legacy_cleaned_pid: 0,
            init_result: Arc::new(Mutex::new(None)),
            init_in_flight: false,
            init_active: Arc::new(AtomicBool::new(false)),
            dll_missing: false,
            retry_count: 0,
            next_retry_at: None,
            last_retry_at: None,
            conflicting_styler: None,
            conflict_checked: false,
            seq: 1,
            last_pushed: None,
        }
    }

    fn reset_retries(&mut self) {
        self.retry_count = 0;
        self.next_retry_at = None;
        self.last_retry_at = None;
        self.conflicting_styler = None;
        self.conflict_checked = false;
        if !self.init_active.load(Ordering::Acquire) {
            self.init_in_flight = false;
            *self.init_result.lock().unwrap() = None;
        }
    }

    #[cfg(test)]
    fn is_transient_attach_result(hr: HRESULT, completed_at: Instant, retry_count: u32) -> bool {
        is_transient_xaml_attach_result(hr, completed_at, retry_count)
    }

    fn resolve_tap_dll() -> Option<PathBuf> {
        resolve_tap_dll_path()
    }

    fn resolve_canonical_tap_dll() -> Option<PathBuf> {
        let canonical = find_canonical_tap_dll()?;
        strip_zone_identifier(&canonical);
        let _ = ensure_appcontainer_rx_acl(&canonical);
        Some(canonical)
    }

    fn current_shell_pid() -> u32 {
        let cls = to_wide("Shell_TrayWnd");
        let hwnd = unsafe { FindWindowW(PCWSTR(cls.as_ptr()), None) }.unwrap_or_default();
        if hwnd.0.is_null() {
            return 0;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid != 0
            && crate::desktop::process_basename(pid)
                .is_some_and(|name| crate::wallpaper::is_explorer_exe_path(&name))
        {
            pid
        } else {
            0
        }
    }

    fn shared(&self) -> Option<&TapSharedState> {
        if self.view.Value.is_null() {
            None
        } else {
            let s = unsafe { &*(self.view.Value as *const TapSharedState) };
            if s.magic == TAP_SHARED_MAGIC
                && s.version.load(Ordering::Acquire) == TAP_SHARED_VERSION
            {
                Some(s)
            } else {
                None
            }
        }
    }

    fn ensure_mapping(&mut self, shell_pid: u32) -> Option<(String, String, u32)> {
        let pid = unsafe { GetCurrentProcessId() };
        if !self.view.Value.is_null()
            && !self.config_event.0.is_null()
            && !self.map_name.is_empty()
            && !self.event_name.is_empty()
            && self.explorer_pid == shell_pid
        {
            return Some((self.map_name.clone(), self.event_name.clone(), pid));
        }
        self.cleanup_ipc();
        let sddl_wide = crate::ipc::local_identity().ok().map(|id| id.sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let mut sa = SECURITY_ATTRIBUTES::default();
        let sa_ptr = if let Some(ref sddl) = sddl_wide {
            if unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    PCWSTR(sddl.as_ptr()),
                    1,
                    &mut sd,
                    None,
                )
            }
            .is_ok()
            {
                sa.nLength = std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32;
                sa.lpSecurityDescriptor = sd.0;
                Some(&sa as *const SECURITY_ATTRIBUTES)
            } else {
                None
            }
        } else {
            None
        };

        let map_name = format!("Local\\LiteWallTap-v{TAP_SHARED_VERSION}-{shell_pid}");
        let event_name = format!("Local\\LiteWallTapEvt-v{TAP_SHARED_VERSION}-{shell_pid}");
        let map_w = to_wide(&map_name);
        let ev_w = to_wide(&event_name);

        let mapped = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                sa_ptr,
                PAGE_READWRITE,
                0,
                TAP_SHARED_SIZE as u32,
                PCWSTR(map_w.as_ptr()),
            )
        };
        let already_exists =
            unsafe { windows::Win32::Foundation::GetLastError() }.0 == 183;
        let Ok(map_handle) = mapped else {
            if !sd.0.is_null() {
                unsafe {
                    windows::Win32::Foundation::LocalFree(Some(
                        windows::Win32::Foundation::HLOCAL(sd.0),
                    ));
                }
            }
            return None;
        };
        let view =
            unsafe { MapViewOfFile(map_handle, FILE_MAP_ALL_ACCESS, 0, 0, TAP_SHARED_SIZE) };
        if view.Value.is_null() {
            unsafe {
                let _ = CloseHandle(map_handle);
            }
            if !sd.0.is_null() {
                unsafe {
                    windows::Win32::Foundation::LocalFree(Some(
                        windows::Win32::Foundation::HLOCAL(sd.0),
                    ));
                }
            }
            return None;
        }
        unsafe {
            let st = &*(view.Value as *const TapSharedState);
            let valid_existing = already_exists
                && st.magic == TAP_SHARED_MAGIC
                && st.version.load(Ordering::Acquire) == TAP_SHARED_VERSION;
            if valid_existing {
                self.seq = st.seq.load(Ordering::Acquire).max(1);
            } else {
                std::ptr::write_bytes(view.Value as *mut u8, 0, TAP_SHARED_SIZE);
                std::ptr::write(view.Value as *mut u32, TAP_SHARED_MAGIC);
                st.version.store(TAP_SHARED_VERSION, Ordering::Release);
                self.seq = 1;
            }
        }

        let created_ev =
            unsafe { CreateEventW(sa_ptr, false, false, PCWSTR(ev_w.as_ptr())) };
        // Free security descriptor only AFTER both CreateFileMappingW and CreateEventW complete.
        if !sd.0.is_null() {
            unsafe {
                windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(
                    sd.0,
                )));
            }
        }
        let Ok(config_event) = created_ev else {
            unsafe {
                let _ = UnmapViewOfFile(view);
                let _ = CloseHandle(map_handle);
            }
            return None;
        };
        self.map_handle = map_handle;
        self.view = view;
        self.config_event = config_event;
        self.map_name = map_name.clone();
        self.event_name = event_name.clone();
        self.explorer_pid = shell_pid;
        Some((map_name, event_name, pid))
    }

    fn sync(&mut self, enable_tap: bool, cfg: &TapConfigParams, force: bool) -> bool {
        if windows_build() < 22000 {
            return false;
        }
        if !enable_tap {
            self.restore_only(0);
            return false;
        }
        let shell_pid = Self::current_shell_pid();
        if shell_pid == 0 {
            return false;
        }
        let mut pushed = false;
        if has_canonical_tap_dll() {
            self.dll_missing = false;
            if self.explorer_pid != shell_pid {
                self.explorer_pid = shell_pid;
                self.reset_retries();
                self.cleanup_ipc();
            }
            let Some((map_name, event_name, rt_pid)) = self.ensure_mapping(shell_pid) else {
                return false;
            };
            let already_attached = self
                .shared()
                .is_some_and(|s| s.tap_attached.load(Ordering::Acquire) != 0);
            let shm_drifted = self.shared().is_some_and(|s| {
                s.enabled.load(Ordering::Acquire) != u32::from(cfg.enabled)
                    || s.runtime_pid.load(Ordering::Acquire) != rt_pid
                    || s.mode.load(Ordering::Acquire) != cfg.mode
                    || s.paused_for_fullscreen.load(Ordering::Acquire)
                        != u32::from(cfg.paused_for_fullscreen)
                    || s.flyout_glass_packed.load(Ordering::Acquire) != cfg.flyout_glass_packed
                    || s.tweaks_packed.load(Ordering::Acquire) != cfg.tweaks_packed
                    || s.tweaks_extra.load(Ordering::Acquire) != cfg.tweaks_extra
            });
            if force || shm_drifted || self.last_pushed.as_ref() != Some(cfg) || !already_attached {
                if let Some(cur_seq) = self.shared().map(|s| s.seq.load(Ordering::Acquire)) {
                    let next_seq = next_tap_seq(cur_seq, self.seq);
                    self.seq = next_seq;
                    if let Some(s) = self.shared() {
                        s.shutdown.store(0, Ordering::Release);
                        s.runtime_pid.store(rt_pid, Ordering::Release);
                        s.enabled.store(u32::from(cfg.enabled), Ordering::Release);
                        s.mode.store(cfg.mode, Ordering::Release);
                        s.tint_argb.store(cfg.tint_argb, Ordering::Release);
                        s.blur_amount_x10
                            .store(cfg.blur_amount_x10, Ordering::Release);
                        s.floating.store(u32::from(cfg.floating), Ordering::Release);
                        s.corner_radius.store(cfg.corner_radius, Ordering::Release);
                        s.hide_border
                            .store(u32::from(cfg.hide_border), Ordering::Release);
                        s.margin_x.store(cfg.margin_x, Ordering::Release);
                        s.margin_y.store(cfg.margin_y, Ordering::Release);
                        s.rim_intensity.store(cfg.rim_intensity, Ordering::Release);
                        s.adaptive_frost
                            .store(u32::from(cfg.adaptive_frost), Ordering::Release);
                        s.compact_height
                            .store(u32::from(cfg.compact_height), Ordering::Release);
                        s.adaptive_tint_rgb
                            .store(cfg.adaptive_tint_rgb & 0x00FF_FFFF, Ordering::Release);
                        s.wallpaper_is_light
                            .store(u32::from(cfg.wallpaper_is_light), Ordering::Release);
                        s.paused_for_fullscreen
                            .store(u32::from(cfg.paused_for_fullscreen), Ordering::Release);
                        s.smooth_hud_left_w_x10
                            .store(cfg.smooth_hud_left_w_x10, Ordering::Release);
                        s.smooth_hud_right_w_x10
                            .store(cfg.smooth_hud_right_w_x10, Ordering::Release);
                        s.flyout_glass_packed
                            .store(cfg.flyout_glass_packed, Ordering::Release);
                        s.tweaks_packed
                            .store(cfg.tweaks_packed, Ordering::Release);
                        s.tweaks_extra
                            .store(cfg.tweaks_extra, Ordering::Release);
                        s.seq.store(next_seq, Ordering::Release);
                        if !self.config_event.0.is_null() {
                            unsafe {
                                let _ = SetEvent(self.config_event);
                            }
                        }
                        self.last_pushed = Some(cfg.clone());
                        pushed = true;
                    }
                }
            }
            if already_attached {
                self.init_in_flight = false;
                self.retry_count = 0;
                self.next_retry_at = None;
                return pushed;
            }
            let vtc_calls = self
                .shared()
                .map_or(0, |s| s.vtc_calls.load(Ordering::Acquire));
            let diag_advise_hr = self
                .shared()
                .map_or(0, |s| s.diag_advise_hr.load(Ordering::Acquire));
            let completed = *self.init_result.lock().unwrap();
            if self.init_in_flight {
                if let Some((hr, completed_at)) = completed {
                    self.init_in_flight = false;
                    let vtc_in_progress = is_vtc_handshake_in_progress(
                        vtc_calls,
                        diag_advise_hr,
                        completed_at.elapsed(),
                    );
                    let effective_hr = if hr.is_ok() && diag_advise_hr < 0 {
                        HRESULT(diag_advise_hr)
                    } else {
                        hr
                    };
                    if !(hr.is_ok() && vtc_in_progress)
                        && !is_policy_block_hr(effective_hr)
                        && is_transient_xaml_attach_result_for(
                            effective_hr,
                            completed_at,
                            self.retry_count,
                            is_taskbar_auto_hide_enabled(),
                            vtc_calls,
                        )
                        && self.retry_count < MAX_TAP_RETRIES
                    {
                        let backoff = Duration::from_millis(if self.retry_count < 4 {
                            150
                        } else {
                            350
                        });
                        self.next_retry_at = Some(completed_at + backoff);
                    } else {
                        self.next_retry_at = None;
                    }
                } else {
                    return pushed;
                }
            }
            let pending_retry = *self.init_result.lock().unwrap();
            if let Some((hr, completed_at)) = pending_retry {
                let vtc_in_progress = is_vtc_handshake_in_progress(
                    vtc_calls,
                    diag_advise_hr,
                    completed_at.elapsed(),
                );
                let effective_hr = if hr.is_ok() && diag_advise_hr < 0 {
                    HRESULT(diag_advise_hr)
                } else {
                    hr
                };
                if hr.is_ok() && vtc_in_progress {
                    self.next_retry_at = None;
                    return pushed;
                }
                if !is_policy_block_hr(effective_hr)
                    && is_transient_xaml_attach_result_for(
                        effective_hr,
                        completed_at,
                        self.retry_count,
                        is_taskbar_auto_hide_enabled(),
                        vtc_calls,
                    )
                    && self.retry_count < MAX_TAP_RETRIES
                {
                    let backoff = Duration::from_millis(if self.retry_count < 4 {
                        150
                    } else {
                        350
                    });
                    if completed_at.elapsed() >= backoff {
                        self.retry_count += 1;
                        *self.init_result.lock().unwrap() = None;
                        self.next_retry_at = None;
                    } else {
                        self.next_retry_at = Some(completed_at + backoff);
                    }
                }
            }
            if !self.init_in_flight && !self.init_active.load(Ordering::Acquire) {
                if let Some((hr, completed_at)) = *self.init_result.lock().unwrap() {
                    let vtc_in_progress = is_vtc_handshake_in_progress(
                        vtc_calls,
                        diag_advise_hr,
                        completed_at.elapsed(),
                    );
                    let effective_hr = if hr.is_ok() && diag_advise_hr < 0 {
                        HRESULT(diag_advise_hr)
                    } else {
                        hr
                    };
                    let timed_out_ok = effective_hr.is_ok()
                        && !vtc_in_progress
                        && completed_at.elapsed() >= Duration::from_millis(TAP_OK_TIMEOUT_MS);
                    let terminal_err = effective_hr.is_err()
                        && !is_policy_block_hr(effective_hr)
                        && (!is_transient_xaml_attach_result_for(
                            effective_hr,
                            completed_at,
                            self.retry_count,
                            is_taskbar_auto_hide_enabled(),
                            vtc_calls,
                        ) || self.retry_count >= MAX_TAP_RETRIES);
                    if (terminal_err || timed_out_ok) && !self.conflict_checked {
                        self.conflicting_styler = detect_conflicting_taskbar_styler(shell_pid);
                        self.conflict_checked = true;
                    }
                    if !is_policy_block_hr(effective_hr)
                        && self.retry_count >= MAX_TAP_RETRIES
                        && (effective_hr.is_err() || timed_out_ok)
                        && self
                            .last_retry_at
                            .is_some_and(|t| t.elapsed() >= Duration::from_secs(10))
                    {
                        self.retry_count = MAX_TAP_RETRIES.saturating_sub(1);
                        *self.init_result.lock().unwrap() = None;
                        self.next_retry_at = None;
                    }
                }
            }
            if !self.init_in_flight
                && !self.init_active.load(Ordering::Acquire)
                && self.init_result.lock().unwrap().is_none()
            {
                self.init_in_flight = true;
                self.next_retry_at = None;
                self.last_retry_at = Some(Instant::now());
                let (max_endpoints, wait_ms) = if self.retry_count == 0 {
                    (64, 1200)
                } else if self.retry_count == 1 {
                    (256, 0)
                } else {
                    (512, 0)
                };
                let use_canonical_fallback = self.retry_count == 4;
                let need_legacy_clean = self.legacy_cleaned_pid != shell_pid;
                if need_legacy_clean {
                    self.legacy_cleaned_pid = shell_pid;
                }
                let init_data = format!("{map_name}|{event_name}");
                let slot = Arc::clone(&self.init_result);
                let active_flag = Arc::clone(&self.init_active);
                active_flag.store(true, Ordering::Release);
                if std::thread::Builder::new()
                    .name("litewall-tap-attach".into())
                    .spawn(move || {
                        struct ClearOnDrop(Arc<AtomicBool>);
                        impl Drop for ClearOnDrop {
                            fn drop(&mut self) {
                                self.0.store(false, Ordering::Release);
                            }
                        }
                        let _clear_active = ClearOnDrop(active_flag);
                        if need_legacy_clean && !shutdown_legacy_taps(shell_pid) {
                            *slot.lock().unwrap() =
                                Some((HRESULT(-2147023728), Instant::now()));
                            return;
                        }
                        let dll_opt = if use_canonical_fallback {
                            TapBridge::resolve_canonical_tap_dll().or_else(TapBridge::resolve_tap_dll)
                        } else {
                            TapBridge::resolve_tap_dll()
                        };
                        let Some(dll_path) = dll_opt else {
                            *slot.lock().unwrap() =
                                Some((HRESULT(-2147024894), Instant::now()));
                            return;
                        };
                        let hr = invoke_initialize_xaml_diagnostics_wait(
                            shell_pid,
                            &dll_path,
                            &init_data,
                            max_endpoints,
                            wait_ms,
                        );
                        *slot.lock().unwrap() = Some((hr, Instant::now()));
                    })
                    .is_err()
                {
                    self.init_active.store(false, Ordering::Release);
                    self.init_in_flight = false;
                }
            }
        } else {
            self.dll_missing = true;
        }
        pushed
    }

    /// Restores the taskbar to default Windows appearance while keeping the resident TAP worker
    /// alive inside `explorer.exe` so re-enabling works immediately without an Explorer restart.
    fn restore_only(&mut self, wait_ms: u64) {
        self.last_pushed = None;
        if let Some(cur_seq) = self.shared().map(|s| s.seq.load(Ordering::Acquire)) {
            let next_seq = next_tap_seq(cur_seq, self.seq);
            self.seq = next_seq;
            if let Some(s) = self.shared() {
                s.enabled.store(0, Ordering::Release);
                s.floating.store(0, Ordering::Release);
                s.paused_for_fullscreen.store(0, Ordering::Release);
                s.seq.store(next_seq, Ordering::Release);
                if !self.config_event.0.is_null() {
                    unsafe {
                        let _ = SetEvent(self.config_event);
                    }
                }
                if wait_ms > 0 && s.tap_attached.load(Ordering::Acquire) != 0 {
                    let deadline = Instant::now() + Duration::from_millis(wait_ms);
                    while s.applied_seq.load(Ordering::Acquire) < next_seq
                        && s.tap_attached.load(Ordering::Acquire) != 0
                        && Instant::now() < deadline
                    {
                        std::thread::sleep(Duration::from_millis(8));
                    }
                }
            }
            return;
        }
        // Probe any existing resident TAP left behind by an earlier killed/restarted runtime.
        let shell_pid = Self::current_shell_pid();
        if shell_pid == 0 {
            return;
        }
        let map_w = to_wide(&format!("Local\\LiteWallTap-v{TAP_SHARED_VERSION}-{shell_pid}"));
        let evt_w = to_wide(&format!("Local\\LiteWallTapEvt-v{TAP_SHARED_VERSION}-{shell_pid}"));
        let mut owned_by_live_other = false;
        unsafe {
            if let Ok(map) = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(map_w.as_ptr())) {
                let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, TAP_SHARED_SIZE);
                if !view.Value.is_null() {
                    let s = &*(view.Value as *const TapSharedState);
                    if s.magic == TAP_SHARED_MAGIC
                        && s.version.load(Ordering::Acquire) == TAP_SHARED_VERSION
                    {
                        let owner_pid = s.runtime_pid.load(Ordering::Acquire);
                        if is_live_other_runtime(owner_pid) {
                            owned_by_live_other = true;
                        } else {
                            let seq = next_tap_seq(s.seq.load(Ordering::Acquire), self.seq);
                            self.seq = seq;
                            s.enabled.store(0, Ordering::Release);
                            s.floating.store(0, Ordering::Release);
                            s.paused_for_fullscreen.store(0, Ordering::Release);
                            s.seq.store(seq, Ordering::Release);
                            if let Ok(ev) = OpenEventW(
                                EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                                false,
                                PCWSTR(evt_w.as_ptr()),
                            ) {
                                let _ = SetEvent(ev);
                                let _ = CloseHandle(ev);
                            }
                            if wait_ms > 0 && s.tap_attached.load(Ordering::Acquire) != 0 {
                                let deadline = Instant::now() + Duration::from_millis(wait_ms);
                                while s.applied_seq.load(Ordering::Acquire) < seq
                                    && s.tap_attached.load(Ordering::Acquire) != 0
                                    && Instant::now() < deadline
                                {
                                    std::thread::sleep(Duration::from_millis(8));
                                }
                            }
                        }
                    }
                    let _ = UnmapViewOfFile(view);
                }
                let _ = CloseHandle(map);
            }
        }
        if !owned_by_live_other {
            shutdown_legacy_taps(shell_pid);
        }
    }

    fn cleanup_ipc(&mut self) {
        self.last_pushed = None;
        if !self.config_event.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.config_event);
            }
            self.config_event = HANDLE::default();
        }
        if !self.view.Value.is_null() {
            unsafe {
                let _ = UnmapViewOfFile(self.view);
            }
            self.view = MEMORY_MAPPED_VIEW_ADDRESS::default();
        }
        if !self.map_handle.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.map_handle);
            }
            self.map_handle = HANDLE::default();
        }
        self.map_name.clear();
        self.event_name.clear();
    }

    fn telemetry(&self, enable_tap: bool) -> TapTelemetry {
        let mut out = TapTelemetry {
            status: TapStatus::Disabled,
            bg_fill_count: 0,
            brush_mode_used: 0,
            last_hr: 0,
            vtc_calls: 0,
            vtc_frames: 0,
            vtc_bg_names: 0,
            vtc_apply_ok: 0,
            diag_advise_hr: 0,
        };
        if windows_build() < 22000 {
            out.status = TapStatus::NotNeeded;
            return out;
        }
        if let Some(s) = self.shared() {
            out.bg_fill_count = s.styled_bars.load(Ordering::Acquire);
            out.brush_mode_used = s.brush_mode_used.load(Ordering::Acquire);
            out.last_hr = s.last_hr.load(Ordering::Acquire);
            out.vtc_calls = s.vtc_calls.load(Ordering::Acquire);
            out.vtc_frames = s.vtc_frames.load(Ordering::Acquire);
            out.vtc_bg_names = s.vtc_bg_names.load(Ordering::Acquire);
            out.vtc_apply_ok = s.vtc_apply_ok.load(Ordering::Acquire);
            out.diag_advise_hr = s.diag_advise_hr.load(Ordering::Acquire);
            if !enable_tap {
                out.status = TapStatus::Disabled;
                return out;
            }
            if s.tap_attached.load(Ordering::Acquire) != 0 {
                out.status = TapStatus::Attached;
                return out;
            }
        } else if !enable_tap {
            out.status = TapStatus::Disabled;
            return out;
        }
        if self.dll_missing {
            out.status = TapStatus::DllMissing;
            return out;
        }
        let init_res = *self.init_result.lock().unwrap();
        if let Some((hr, completed_at)) = init_res {
            let vtc_in_progress = is_vtc_handshake_in_progress(
                out.vtc_calls,
                out.diag_advise_hr,
                completed_at.elapsed(),
            );
            let effective_hr = if hr.is_ok() && out.diag_advise_hr < 0 {
                HRESULT(out.diag_advise_hr)
            } else {
                hr
            };
            if is_policy_block_hr(effective_hr) {
                out.status = TapStatus::PolicyBlocked;
                return out;
            }
            if (hr.is_ok() && vtc_in_progress)
                || (is_transient_xaml_attach_result_for(
                    effective_hr,
                    completed_at,
                    self.retry_count,
                    is_taskbar_auto_hide_enabled(),
                    out.vtc_calls,
                ) && self.retry_count < MAX_TAP_RETRIES)
            {
                out.status = TapStatus::Pending;
                return out;
            }
            let timed_out_ok = effective_hr.is_ok()
                && !vtc_in_progress
                && completed_at.elapsed() >= Duration::from_millis(TAP_OK_TIMEOUT_MS);
            if effective_hr.is_err() || timed_out_ok {
                out.status =
                    classify_tap_terminal_status(effective_hr, timed_out_ok, self.conflicting_styler);
                return out;
            }
        }
        out.status = if self.init_in_flight || self.next_retry_at.is_some() || enable_tap {
            TapStatus::Pending
        } else {
            TapStatus::Disabled
        };
        out
    }
}

impl Drop for TapBridge {
    fn drop(&mut self) {
        if !self.view.Value.is_null() {
            self.restore_only(200);
        }
        self.cleanup_ipc();
    }
}

fn shutdown_legacy_taps(shell_pid: u32) -> bool {
    let mut shut_any = false;
    let mut still_attached = false;
    for legacy_ver in 3u32..TAP_SHARED_VERSION {
        let map_w = to_wide(&format!("Local\\LiteWallTap-v{legacy_ver}-{shell_pid}"));
        let evt_w = to_wide(&format!("Local\\LiteWallTapEvt-v{legacy_ver}-{shell_pid}"));
        unsafe {
            let Ok(map) = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(map_w.as_ptr()))
            else {
                continue;
            };
            let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 128);
            if view.Value.is_null() {
                let _ = CloseHandle(map);
                continue;
            }
            let st = &*(view.Value as *const LegacyTapSharedState);
            if st.magic == TAP_SHARED_MAGIC && st.version.load(Ordering::Acquire) == legacy_ver {
                shut_any = true;
                st.enabled.store(0, Ordering::Release);
                st.floating.store(0, Ordering::Release);
                st.shutdown.store(1, Ordering::Release);
                st.seq.fetch_add(1, Ordering::AcqRel);
                if let Ok(ev) = OpenEventW(
                    EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                    false,
                    PCWSTR(evt_w.as_ptr()),
                ) {
                    let _ = SetEvent(ev);
                    let _ = CloseHandle(ev);
                }
                let deadline = Instant::now() + Duration::from_millis(2500);
                while st.tap_attached.load(Ordering::Acquire) != 0 && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(12));
                }
                if st.tap_attached.load(Ordering::Acquire) != 0 {
                    still_attached = true;
                }
            }
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(map);
        }
    }
    if shut_any {
        std::thread::sleep(Duration::from_millis(400));
    }
    !still_attached
}

pub fn invoke_initialize_xaml_diagnostics_inproc(
    shell_pid: u32,
    dll_path: &std::path::Path,
    init_data: &str,
    max_endpoints: u32,
) -> HRESULT {
    invoke_initialize_xaml_diagnostics_inproc_wait(shell_pid, dll_path, init_data, max_endpoints, 0)
}

pub fn invoke_initialize_xaml_diagnostics_inproc_wait(
    shell_pid: u32,
    dll_path: &std::path::Path,
    init_data: &str,
    max_endpoints: u32,
    wait_ms: u64,
) -> HRESULT {
    const STILL_ACTIVE_CODE: u32 = 259;
    unsafe {
        let Ok(module) = LoadLibraryW(windows::core::w!("Windows.UI.Xaml.dll")) else {
            return HRESULT(-1);
        };
        let Some(proc) = GetProcAddress(
            module,
            PCSTR(c"InitializeXamlDiagnosticsEx".as_ptr().cast()),
        ) else {
            return HRESULT(-1);
        };
        let init_fn: InitXamlDiagExFn = std::mem::transmute(proc);
        let empty = to_wide("");
        let tap_w = to_wide(&dll_path.to_string_lossy());
        let data_w = to_wide(init_data);
        let endpoints: Vec<Vec<u16>> = (1..=max_endpoints.max(1))
            .map(|idx| to_wide(&format!("VisualDiagConnection{idx}")))
            .collect();
        let deadline = Instant::now() + Duration::from_millis(wait_ms);
        let mut hr;
        loop {
            let mut best_hr = HRESULT(-2147023728);
            let mut stop_now = false;
            for endpoint in &endpoints {
                let cur_hr = init_fn(
                    PCWSTR(endpoint.as_ptr()),
                    shell_pid,
                    PCWSTR(empty.as_ptr()),
                    PCWSTR(tap_w.as_ptr()),
                    &CLSID_LITEWALL_TASKBAR_TAP,
                    PCWSTR(data_w.as_ptr()),
                );
                if cur_hr.is_ok() || is_policy_block_hr(cur_hr) {
                    best_hr = cur_hr;
                    stop_now = true;
                    break;
                }
                if cur_hr.0 != -2147023728 && best_hr.0 == -2147023728 {
                    best_hr = cur_hr;
                }
            }
            hr = best_hr;
            if stop_now
                || (hr.0 != -2147023728 && hr.0 != -2147467259)
                || wait_ms == 0
                || Instant::now() >= deadline
            {
                break;
            }
            let alive = if let Ok(hproc) =
                OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, shell_pid)
            {
                let mut exit_code = 0u32;
                let ok = GetExitCodeProcess(hproc, &mut exit_code).is_ok()
                    && exit_code == STILL_ACTIVE_CODE;
                let _ = CloseHandle(hproc);
                ok
            } else {
                false
            };
            if !alive {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        hr
    }
}

/// Runs `InitializeXamlDiagnosticsEx` in a short-lived `--tap-inject` child of
/// `LiteWallpaper.Runtime.exe` so `Windows.UI.Xaml.dll` and WinUI runtime state
/// are never pinned inside the long-lived background process.
#[allow(dead_code)]
pub(crate) fn invoke_initialize_xaml_diagnostics(
    shell_pid: u32,
    dll_path: &std::path::Path,
    init_data: &str,
    max_endpoints: u32,
) -> HRESULT {
    invoke_initialize_xaml_diagnostics_wait(shell_pid, dll_path, init_data, max_endpoints, 0)
}

pub(crate) fn invoke_initialize_xaml_diagnostics_wait(
    shell_pid: u32,
    dll_path: &std::path::Path,
    init_data: &str,
    max_endpoints: u32,
    wait_ms: u64,
) -> HRESULT {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const E_FAIL_HR: i32 = -2147467259;

    let Ok(exe) = std::env::current_exe() else {
        return invoke_initialize_xaml_diagnostics_inproc_wait(
            shell_pid,
            dll_path,
            init_data,
            max_endpoints,
            wait_ms,
        );
    };
    let is_runtime_exe = exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| {
            n.eq_ignore_ascii_case("litewallpaper.runtime.exe")
                || n.eq_ignore_ascii_case("litewallpaperruntime.exe")
        });
    if !is_runtime_exe {
        return invoke_initialize_xaml_diagnostics_inproc_wait(
            shell_pid,
            dll_path,
            init_data,
            max_endpoints,
            wait_ms,
        );
    }

    let mut cmd = Command::new(&exe);
    cmd.args([
        "--tap-inject",
        &shell_pid.to_string(),
        &dll_path.to_string_lossy(),
        init_data,
        &max_endpoints.to_string(),
    ]);
    if wait_ms > 0 {
        cmd.arg(wait_ms.to_string());
    }
    let mut child = match cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | 0x0000_0080)
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            if let Some(code) = err.raw_os_error() {
                if let Some(policy_hr) = policy_block_hr_from_win32(code as u32) {
                    return policy_hr;
                }
            }
            return invoke_initialize_xaml_diagnostics_inproc_wait(
                shell_pid,
                dll_path,
                init_data,
                max_endpoints,
                wait_ms,
            );
        }
    };

    let deadline = Instant::now() + Duration::from_millis(8_000u64.saturating_add(wait_ms));
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return HRESULT(E_FAIL_HR);
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return HRESULT(E_FAIL_HR);
            }
        }
    };

    if let Some(code) = exit_status.code() {
        if let Some(policy_hr) = policy_block_hr_from_win32(code as u32) {
            return policy_hr;
        }
    }

    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    for line in out.lines() {
        if let Some(rest) = line.trim().strip_prefix("HR=") {
            if let Ok(code) = rest.trim().parse::<i32>() {
                return HRESULT(code);
            }
        }
    }
    HRESULT(E_FAIL_HR)
}

fn find_framework_udk_dll() -> Option<PathBuf> {
    let sys_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let sys_apps = sys_root.join("SystemApps");
    let entries = std::fs::read_dir(&sys_apps).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("microsoft.windowsappruntime") {
                let p = e.path().join("Microsoft.Internal.FrameworkUdk.dll");
                p.is_file().then_some(p)
            } else {
                None
            }
        })
        .collect();
    // Prefer CBS.2 / newer sorted names first.
    matches.sort();
    matches.reverse();
    matches.into_iter().next()
}

/// Returns the rotated WinUI 3 diagnostics endpoint sequence (`1..=max_endpoints`),
/// optionally omitting `skip_endpoint` when more than one endpoint exists so a
/// reprobe waiting for a real Explorer XAML island does not immediately re-bind
/// to an endpoint that already reported zero surfaces.
pub(crate) fn winui_endpoint_sequence(
    start_endpoint: u32,
    max_endpoints: u32,
    skip_endpoint: u32,
) -> Vec<u32> {
    let max_ep = max_endpoints.max(1);
    let start = start_endpoint.clamp(1, max_ep);
    let mut seq = Vec::with_capacity(max_ep as usize);
    for offset in 0..max_ep {
        let idx = ((start - 1 + offset) % max_ep) + 1;
        if skip_endpoint != 0 && max_ep > 1 && idx == skip_endpoint {
            continue;
        }
        seq.push(idx);
    }
    if seq.is_empty() {
        seq.push(start);
    }
    seq
}

/// Invokes WinUI 3 `Microsoft.Internal.FrameworkUdk.dll::InitializeXamlDiagnosticsEx`
/// on `WinUIVisualDiagConnection1..N` (used for Windows 11 File Explorer XAML).
pub fn invoke_initialize_xaml_diagnostics_winui_inproc_wait(
    shell_pid: u32,
    dll_path: &std::path::Path,
    init_data: &str,
    max_endpoints: u32,
    wait_ms: u64,
) -> HRESULT {
    invoke_initialize_xaml_diagnostics_winui_inproc_wait_from(
        shell_pid,
        dll_path,
        init_data,
        1,
        max_endpoints,
        wait_ms,
        0,
    )
}

pub fn invoke_initialize_xaml_diagnostics_winui_inproc_wait_from(
    shell_pid: u32,
    dll_path: &std::path::Path,
    init_data: &str,
    start_endpoint: u32,
    max_endpoints: u32,
    wait_ms: u64,
    skip_endpoint: u32,
) -> HRESULT {
    const STILL_ACTIVE_CODE: u32 = 259;
    unsafe {
        let loaded = GetModuleHandleW(windows::core::w!("Microsoft.Internal.FrameworkUdk.dll"))
            .or_else(|_| {
                let p = find_framework_udk_dll()
                    .ok_or_else(|| windows::core::Error::from(HRESULT(-1)))?;
                let wp = to_wide(&p.to_string_lossy());
                LoadLibraryW(PCWSTR(wp.as_ptr()))
            });
        let Ok(module) = loaded else {
            return HRESULT(-1);
        };
        let Some(proc) = GetProcAddress(
            module,
            PCSTR(c"InitializeXamlDiagnosticsEx".as_ptr().cast()),
        ) else {
            return HRESULT(-1);
        };
        let init_fn: InitXamlDiagExFn = std::mem::transmute(proc);
        let empty = to_wide("");
        let tap_w = to_wide(&dll_path.to_string_lossy());
        let data_w = to_wide(init_data);
        let endpoints: Vec<Vec<u16>> =
            winui_endpoint_sequence(start_endpoint, max_endpoints, skip_endpoint)
                .into_iter()
                .map(|idx| to_wide(&format!("WinUIVisualDiagConnection{idx}")))
                .collect();
        let deadline = Instant::now() + Duration::from_millis(wait_ms);
        loop {
            let mut best_hr = HRESULT(-2147023728);
            let mut stop_now = false;
            for endpoint in &endpoints {
                let cur_hr = init_fn(
                    PCWSTR(endpoint.as_ptr()),
                    shell_pid,
                    PCWSTR(empty.as_ptr()),
                    PCWSTR(tap_w.as_ptr()),
                    &CLSID_LITEWALL_TASKBAR_TAP,
                    PCWSTR(data_w.as_ptr()),
                );
                if cur_hr.is_ok() || is_policy_block_hr(cur_hr) {
                    best_hr = cur_hr;
                    stop_now = true;
                    break;
                }
                if cur_hr.0 != -2147023728 && best_hr.0 == -2147023728 {
                    best_hr = cur_hr;
                }
            }
            if stop_now || wait_ms == 0 || Instant::now() >= deadline {
                return best_hr;
            }
            let alive = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, shell_pid)
                .ok()
                .is_some_and(|h| {
                    let mut code = 0u32;
                    let ok = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE_CODE;
                    let _ = CloseHandle(h);
                    ok
                });
            if !alive {
                return best_hr;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

#[allow(dead_code)]
pub(crate) fn invoke_initialize_xaml_diagnostics_winui_wait(
    shell_pid: u32,
    dll_path: &std::path::Path,
    init_data: &str,
    max_endpoints: u32,
    wait_ms: u64,
) -> HRESULT {
    invoke_initialize_xaml_diagnostics_winui_wait_from(
        shell_pid,
        dll_path,
        init_data,
        1,
        max_endpoints,
        wait_ms,
        0,
    )
}

pub(crate) fn invoke_initialize_xaml_diagnostics_winui_wait_from(
    shell_pid: u32,
    dll_path: &std::path::Path,
    init_data: &str,
    start_endpoint: u32,
    max_endpoints: u32,
    wait_ms: u64,
    skip_endpoint: u32,
) -> HRESULT {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const E_FAIL_HR: i32 = -2147467259;

    let Ok(exe) = std::env::current_exe() else {
        return invoke_initialize_xaml_diagnostics_winui_inproc_wait_from(
            shell_pid,
            dll_path,
            init_data,
            start_endpoint,
            max_endpoints,
            wait_ms,
            skip_endpoint,
        );
    };
    let is_runtime_exe = exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| {
            n.eq_ignore_ascii_case("litewallpaper.runtime.exe")
                || n.eq_ignore_ascii_case("litewallpaperruntime.exe")
        });
    if !is_runtime_exe {
        return invoke_initialize_xaml_diagnostics_winui_inproc_wait_from(
            shell_pid,
            dll_path,
            init_data,
            start_endpoint,
            max_endpoints,
            wait_ms,
            skip_endpoint,
        );
    }
    let mut cmd = Command::new(&exe);
    cmd.args([
        "--tap-inject-winui",
        &shell_pid.to_string(),
        &dll_path.to_string_lossy(),
        init_data,
        &max_endpoints.to_string(),
        &wait_ms.to_string(),
        &start_endpoint.clamp(1, max_endpoints.max(1)).to_string(),
        &skip_endpoint.to_string(),
    ]);
    let mut child = match cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | 0x0000_0080)
        .spawn()
    {
        Ok(child) => child,
        Err(_) => {
            return invoke_initialize_xaml_diagnostics_winui_inproc_wait_from(
                shell_pid,
                dll_path,
                init_data,
                start_endpoint,
                max_endpoints,
                wait_ms,
                skip_endpoint,
            );
        }
    };
    let deadline = Instant::now() + Duration::from_millis(8_000u64.saturating_add(wait_ms));
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return HRESULT(E_FAIL_HR);
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return HRESULT(E_FAIL_HR);
            }
        }
    };
    if let Some(code) = exit_status.code() {
        if let Some(policy_hr) = policy_block_hr_from_win32(code as u32) {
            return policy_hr;
        }
    }
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    for line in out.lines() {
        if let Some(rest) = line.trim().strip_prefix("HR=") {
            if let Ok(code) = rest.trim().parse::<i32>() {
                return HRESULT(code);
            }
        }
    }
    HRESULT(E_FAIL_HR)
}

fn pack_abgr(rgb: u32, alpha: u8) -> u32 {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    (u32::from(alpha) << 24) | (b << 16) | (g << 8) | r
}

fn lerp_u8(low: u8, high: u8, pct: u8) -> u8 {
    let p = u32::from(pct.min(100));
    ((u32::from(low) * (100 - p) + u32::from(high) * p + 50) / 100) as u8
}

/// Computes `(accent_state, accent_flags, gradient_abgr)` for Win32 `WCA_ACCENT_POLICY`
/// on Windows 10 and Windows 11 fallback mode. All tint colors remain strictly monochrome
/// (`R == G == B`), and `ACCENT_ENABLE_ACRYLICBLURBEHIND` always keeps alpha >= 1.
#[cfg(test)]
pub(crate) fn win32_accent_policy(
    style: &str,
    opacity: u8,
    light_theme: bool,
    build: u32,
) -> (u32, u32, u32) {
    win32_accent_policy_with_transparency(style, opacity, light_theme, build, true)
}

/// Variant of `win32_accent_policy` that accounts for Windows 10's global
/// `EnableTransparency` toggle and avoids `0x0000_0000` gradient resets on Windows 10.
pub(crate) fn win32_accent_policy_with_transparency(
    style: &str,
    opacity: u8,
    light_theme: bool,
    build: u32,
    transparency_enabled: bool,
) -> (u32, u32, u32) {
    let acrylic_supported = build >= 17134;
    let is_win10 = build < 22000;
    let translucent_fallback = is_win10 && !transparency_enabled;
    let pct = opacity.min(100);
    let glass_policy = |rgb: u32, alpha: u8| -> (u32, u32, u32) {
        if translucent_fallback {
            (ACCENT_ENABLE_TRANSPARENTGRADIENT, 2, pack_abgr(rgb, alpha.max(1)))
        } else if acrylic_supported {
            (ACCENT_ENABLE_ACRYLICBLURBEHIND, 2, pack_abgr(rgb, alpha.max(1)))
        } else {
            (ACCENT_ENABLE_BLURBEHIND, 0, 0)
        }
    };
    match style {
        "normal" => (ACCENT_DISABLED, 0, 0),
        "opaque" => {
            let rgb = if light_theme { 0x00F3_F3F3 } else { 0x001C_1C1C };
            (ACCENT_ENABLE_GRADIENT, 2, pack_abgr(rgb, 0xFF))
        }
        "clear" | "tinted" => {
            let mut abgr = accent_abgr(0x0000_0000, pct, "clear");
            // Windows 10 udwm.dll can ignore alpha=0 and fall back to the opaque accent color.
            if is_win10 && abgr == 0 {
                abgr = 0x0100_0000;
            }
            (ACCENT_ENABLE_TRANSPARENTGRADIENT, 2, abgr)
        }
        "blur" => {
            if translucent_fallback {
                let rgb = if light_theme { 0x00E8_E8E8 } else { 0x0014_1414 };
                let alpha = lerp_u8(0x50, 0xD8, pct).max(1);
                (ACCENT_ENABLE_TRANSPARENTGRADIENT, 2, pack_abgr(rgb, alpha))
            } else {
                (ACCENT_ENABLE_BLURBEHIND, 0, 0)
            }
        }
        "shelf" => {
            let rgb = if light_theme { 0x00E8_E8E8 } else { 0x0014_1414 };
            glass_policy(rgb, lerp_u8(0x44, 0xE6, pct))
        }
        "rail" | "prism" | "tiles" => {
            let rgb = if light_theme { 0x00E4_E4E4 } else { 0x000A_0A0A };
            glass_policy(rgb, lerp_u8(0x28, 0xD0, pct))
        }
        "frame" | "nothing" => {
            let rgb = if light_theme { 0x00EC_ECEC } else { 0x000C_0C0C };
            glass_policy(rgb, lerp_u8(0x1E, 0xCC, pct))
        }
        "dock" => {
            let rgb = if light_theme { 0x00F2_F2F2 } else { 0x002E_2E2E };
            glass_policy(rgb, lerp_u8(0x64, 0xEA, pct))
        }
        "notch" => {
            let rgb = if light_theme { 0x00EC_ECEC } else { 0x0008_0808 };
            glass_policy(rgb, lerp_u8(0xCC, 0xF5, pct))
        }
        "pill" => {
            let rgb = if light_theme { 0x00DF_DFDF } else { 0x0010_1010 };
            glass_policy(rgb, lerp_u8(0x5C, 0xEB, pct))
        }
        "islands" => {
            let rgb = if light_theme { 0x00D4_D4D4 } else { 0x000C_0C0C };
            glass_policy(rgb, lerp_u8(0x72, 0xF2, pct))
        }
        "acrylic" => {
            let rgb = if light_theme { 0x00E6_E6E6 } else { 0x0014_1414 };
            glass_policy(rgb, lerp_u8(0x40, 0xE6, pct))
        }
        // Safe fallback: never pass ACCENT_DISABLED for an active taskbar style.
        _ => (
            ACCENT_ENABLE_TRANSPARENTGRADIENT,
            2,
            if is_win10 { 0x0100_0000 } else { 0 },
        ),
    }
}

/// Computes `(floating, margin_x, margin_y, corner_radius)` for Win32 `SetWindowRgn`.
/// On Windows 10 (`build < 22000`), `margin_x` is clamped to `<= 4` DIPs so the
/// flush-left Windows 10 Start button is never clipped.
pub(crate) fn win32_floating_params(
    style: &str,
    settings: &TaskbarSettings,
    build: u32,
) -> (bool, u16, u16, u16) {
    // Issue #97: Windows 10 udwm.dll disables ACCENT_ENABLE_ACRYLICBLURBEHIND whenever a
    // non-null SetWindowRgn clips Shell_TrayWnd. Only enable floating regions on Win10 when
    // the user explicitly toggles `settings.floating`.
    if build < 22000 {
        if !settings.floating || matches!(style, "normal" | "opaque") {
            return (false, 0, 0, 0);
        }
        let radius = if settings.corner_radius > 0 {
            settings.corner_radius
        } else {
            match style {
                "dock" | "pill" => 16,
                "islands" | "notch" => 14,
                "frame" | "nothing" => 4,
                "clear" => 12,
                _ => 10,
            }
        };
        return (
            true,
            settings.margin_x.min(4),
            settings.margin_y.clamp(1, 5),
            radius,
        );
    }
    let clamp_mx = |mx: u16| mx;
    match style {
        "normal" | "opaque" => (false, 0, 0, 0),
        "clear" => {
            if settings.floating {
                (
                    true,
                    clamp_mx(settings.margin_x),
                    settings.margin_y,
                    settings.corner_radius.max(12),
                )
            } else {
                (false, 0, 0, 0)
            }
        }
        "shelf" => {
            if settings.floating || settings.corner_radius > 0 {
                (
                    true,
                    clamp_mx(settings.margin_x),
                    settings.margin_y.clamp(1, 4),
                    if settings.corner_radius > 0 {
                        settings.corner_radius
                    } else {
                        10
                    },
                )
            } else {
                (false, 0, 0, 0)
            }
        }
        "dock" => (
            true,
            clamp_mx(settings.margin_x.max(4)),
            settings.margin_y.clamp(2, 5),
            if settings.corner_radius > 0 {
                settings.corner_radius
            } else {
                16
            },
        ),
        "rail" => (false, 0, 0, 0),
        "frame" | "nothing" => (
            true,
            clamp_mx(settings.margin_x.max(4)),
            settings.margin_y.clamp(2, 5),
            if settings.corner_radius > 0 {
                settings.corner_radius.min(8)
            } else {
                4
            },
        ),
        "notch" => (
            true,
            clamp_mx(settings.margin_x.max(4)),
            settings.margin_y.clamp(1, 3),
            if settings.corner_radius > 0 {
                settings.corner_radius
            } else {
                14
            },
        ),
        "pill" => (
            true,
            clamp_mx(settings.margin_x.max(4)),
            settings.margin_y.clamp(2, 4),
            if settings.corner_radius > 0 {
                settings.corner_radius
            } else {
                16
            },
        ),
        "islands" => (
            true,
            clamp_mx(settings.margin_x.max(4)),
            settings.margin_y.clamp(3, 5),
            if settings.corner_radius > 0 {
                settings.corner_radius
            } else {
                14
            },
        ),
        "prism" | "tiles" => (
            true,
            clamp_mx(if settings.floating {
                settings.margin_x
            } else {
                3
            }),
            settings.margin_y.clamp(2, 4),
            if settings.corner_radius > 0 {
                settings.corner_radius
            } else {
                10
            },
        ),
        _ => (false, 0, 0, 0),
    }
}

fn win11_swca_style(fallback_win32: bool, tap_attached: bool, primary_style: &str) -> &str {
    if fallback_win32 {
        primary_style
    } else if tap_attached && primary_style != "normal" {
        // On Windows 11, Shell_TrayWnd paints an opaque black Win32 backing behind
        // DesktopWindowXamlSource unless WCA_ACCENT_POLICY uses ACCENT_ENABLE_TRANSPARENTGRADIENT.
        "clear"
    } else {
        "normal"
    }
}

#[derive(Clone, PartialEq, Eq)]
struct AppliedTaskbarState {
    accent_state: u32,
    accent_flags: u32,
    abgr: u32,
    rgn_sig: (bool, u16, u16, u16, i32, i32, u32),
    border_suppressed: bool,
}

pub struct TaskbarController {
    applied: HashMap<isize, AppliedTaskbarState>,
    tap: TapBridge,
    last_effective: String,
    last_opacity: u8,
    monitor_count: u32,
    active: bool,
    tap_wanted: bool,
    force_reapply: bool,
    checked_resident_restore: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    smooth_hud_left_w_x10: u32,
    smooth_hud_right_w_x10: u32,
    flyout_glass_packed: u32,
    last_swca_ok: bool,
    last_swca_err: u32,
    swca_missing: bool,
    last_transparency_enabled: bool,
    auto_hide_was_tucked: bool,
    saved_work_areas: HashMap<isize, RECT>,
    last_work_area_apply: Option<std::time::Instant>,
    saved_glom: Option<(Option<u32>, Option<u32>)>,
    last_height_px: u8,
    last_combine_mode: String,
}

impl Default for TaskbarController {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskbarController {
    pub fn new() -> Self {
        Self {
            applied: HashMap::new(),
            tap: TapBridge::new(),
            last_effective: "normal".into(),
            last_opacity: 0,
            monitor_count: 0,
            active: false,
            tap_wanted: false,
            force_reapply: false,
            checked_resident_restore: false,
            adaptive_tint_rgb: 0,
            wallpaper_is_light: false,
            smooth_hud_left_w_x10: 0,
            smooth_hud_right_w_x10: 0,
            flyout_glass_packed: 0,
            last_swca_ok: true,
            last_swca_err: 0,
            swca_missing: false,
            last_transparency_enabled: true,
            auto_hide_was_tucked: false,
            saved_work_areas: HashMap::new(),
            last_work_area_apply: None,
            saved_glom: None,
            last_height_px: 0,
            last_combine_mode: "always".into(),
        }
    }

    pub fn set_adaptive_tint(&mut self, rgb: u32, is_light: bool) {
        let masked = rgb & 0x00FF_FFFF;
        if self.adaptive_tint_rgb != masked || self.wallpaper_is_light != is_light {
            self.adaptive_tint_rgb = masked;
            self.wallpaper_is_light = is_light;
            self.force_reapply = true;
        }
    }

    pub fn set_flyout_glass(&mut self, s: &ShellPanelsSettings) {
        let packed = pack_flyout_glass(s);
        if self.flyout_glass_packed != packed {
            self.flyout_glass_packed = packed;
            self.force_reapply = true;
            // Push immediately into an already-attached TAP even when taskbar styling is off.
            if let Some(cur_seq) = self.tap.shared().map(|sh| sh.seq.load(Ordering::Acquire)) {
                let next_seq = next_tap_seq(cur_seq, self.tap.seq);
                self.tap.seq = next_seq;
                if let Some(sh) = self.tap.shared() {
                    sh.flyout_glass_packed.store(packed, Ordering::Release);
                    sh.seq.store(next_seq, Ordering::Release);
                    if !self.tap.config_event.0.is_null() {
                        unsafe {
                            let _ = SetEvent(self.tap.config_event);
                        }
                    }
                }
            }
        }
    }

    pub fn set_smooth_hud_widths(&mut self, left_w_dip: f32, right_w_dip: f32) {
        let lw = if left_w_dip.is_finite() && left_w_dip > 0.0 {
            (left_w_dip * 10.0).round().clamp(0.0, 20000.0) as u32
        } else {
            0
        };
        let rw = if right_w_dip.is_finite() && right_w_dip > 0.0 {
            (right_w_dip * 10.0).round().clamp(0.0, 20000.0) as u32
        } else {
            0
        };
        if self.smooth_hud_left_w_x10.abs_diff(lw) >= 10
            || self.smooth_hud_right_w_x10.abs_diff(rw) >= 10
            || (lw == 0 && self.smooth_hud_left_w_x10 != 0)
            || (rw == 0 && self.smooth_hud_right_w_x10 != 0)
        {
            self.smooth_hud_left_w_x10 = lw;
            self.smooth_hud_right_w_x10 = rw;
            self.force_reapply = true;
        }
    }

    pub fn mark_force_reapply(&mut self) {
        self.force_reapply = true;
    }

    pub fn reset_tap_retries(&mut self) {
        self.tap.reset_retries();
    }

    pub fn is_tap_attached(&self) -> bool {
        self.tap.telemetry(self.tap_wanted).status == TapStatus::Attached
    }

    pub fn has_explorer_shell(&self) -> bool {
        TapBridge::current_shell_pid() != 0
    }

    /// Returns `(needs_poll, fast_autohide_poll)` so Windows 11 retries failed XAML TAP attaches
    /// — especially when an auto-hidden taskbar slides back onto the screen (issue #68).
    pub fn needs_recovery_poll(&self) -> (bool, bool) {
        if !self.active || !self.tap_wanted || windows_build() < 22000 {
            return (false, false);
        }
        let telem = self.tap.telemetry(self.tap_wanted);
        let recoverable = matches!(telem.status, TapStatus::Failed(_))
            || (matches!(telem.status, TapStatus::SlotBusy)
                && self.tap.conflicting_styler.is_none());
        if !recoverable {
            return (false, false);
        }
        (true, is_taskbar_auto_hide_enabled())
    }

    pub fn effective_style(&self) -> &str {
        &self.last_effective
    }

    pub fn apply(&mut self, settings: &TaskbarSettings) {
        let build = windows_build();
        if !settings.enabled {
            if self.active || !self.applied.is_empty() || !self.checked_resident_restore {
                self.checked_resident_restore = true;
                self.restore_live();
            }
            self.active = false;
            self.last_effective = "normal".into();
            self.last_opacity = 0;
            self.tap_wanted = false;
            self.force_reapply = false;
            return;
        }
        self.checked_resident_restore = false;
        self.active = true;
        self.last_opacity = settings.opacity;
        let force = std::mem::take(&mut self.force_reapply);
        let own_pid = unsafe { GetCurrentProcessId() };
        let bars = enum_taskbars(settings.all_monitors);
        self.monitor_count = bars.len() as u32;

        // Clean up tracked handles that disappeared or belong to secondary monitors when disabled.
        let stale: Vec<isize> = self
            .applied
            .keys()
            .copied()
            .filter(|&raw| {
                !bars.iter().any(|b| b.hwnd.0 as isize == raw)
            })
            .collect();
        for raw in stale {
            let hwnd = HWND(raw as *mut c_void);
            if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                Self::reset_window(hwnd, build);
            }
            self.applied.remove(&raw);
        }

        // Apply icon combine mode on both Windows 10 and Windows 11 (#97 / #109.3).
        self.apply_combine_mode_if_changed(&settings.combine_mode);
        let mut primary_style = "normal".to_string();
        if build >= 22000 {
            let any_maximized = if settings.maximized_style == "same" {
                false
            } else {
                bars.iter().any(|bar| monitor_has_maximized(bar.monitor, own_pid))
            };
            primary_style = effective_style(settings, any_maximized, false, build).to_string();

            let is_opaque = primary_style == "opaque";
            let tint_rgb = if is_opaque {
                if read_system_uses_light_theme() {
                    0x00F3_F3F3
                } else {
                    0x001C_1C1C
                }
            } else {
                0x0000_0000
            };
            let mode = match primary_style.as_str() {
                "islands" => 2,
                "opaque" => 3,
                "shelf" => 4,
                "tiles" | "frame" | "nothing" => 5,
                "dock" | "pill" | "rail" | "prism" => 6,
                "notch" => 9,
                _ => 0,
            };
            let tint_argb = taskbar_tint_argb(tint_rgb, settings.opacity, &primary_style);
            let auto_hide = is_taskbar_auto_hide_enabled();
            let tap_floating = effective_floating_for_auto_hide(
                settings.floating && primary_style == "clear" && !is_opaque,
                auto_hide,
            );
            let tap_hide_border = (settings.hide_border || primary_style != "clear") && !is_opaque;
            let (tweaks_packed, tweaks_extra) = pack_tap_tweaks(settings);
            let cfg = TapConfigParams {
                enabled: primary_style != "normal",
                mode,
                tint_argb,
                blur_amount_x10: 0,
                floating: tap_floating,
                corner_radius: u32::from(settings.corner_radius.min(24)),
                hide_border: tap_hide_border,
                margin_x: u32::from(settings.margin_x),
                margin_y: u32::from(settings.margin_y),
                rim_intensity: u32::from(settings.rim_intensity.min(100)),
                adaptive_frost: settings.adaptive_frost,
                compact_height: settings.compact_height,
                adaptive_tint_rgb: self.adaptive_tint_rgb,
                wallpaper_is_light: self.wallpaper_is_light,
                // Keep custom taskbar styling active in fullscreen (issue #56).
                paused_for_fullscreen: false,
                smooth_hud_left_w_x10: self.smooth_hud_left_w_x10,
                smooth_hud_right_w_x10: self.smooth_hud_right_w_x10,
                flyout_glass_packed: self.flyout_glass_packed,
                tweaks_packed,
                tweaks_extra,
            };
            self.tap_wanted = settings.win11_xaml_tap;
            let pre_status = self.tap.telemetry(settings.win11_xaml_tap).status;
            let skip_tucked_retry = if auto_hide
                && settings.win11_xaml_tap
                && !matches!(
                    pre_status,
                    TapStatus::Attached | TapStatus::PolicyBlocked | TapStatus::DllMissing
                )
            {
                let revealed = is_any_taskbar_revealed(&bars);
                if !revealed {
                    self.auto_hide_was_tucked = true;
                    self.tap.retry_count >= 1
                } else {
                    if self.auto_hide_was_tucked {
                        self.auto_hide_was_tucked = false;
                        if !self.tap.init_active.load(Ordering::Acquire) {
                            self.tap.reset_retries();
                        }
                    }
                    false
                }
            } else {
                self.auto_hide_was_tucked = false;
                false
            };
            let tap_pushed = if skip_tucked_retry {
                false
            } else {
                self.tap.sync(settings.win11_xaml_tap, &cfg, force)
            };
            let telem = self.tap.telemetry(settings.win11_xaml_tap);
            let tap_status = telem.status;
            let tap_attached = tap_status == TapStatus::Attached;
            self.apply_height_work_area(
                &bars,
                settings.height_px,
                tap_attached,
            );
            let force_win32 = force || tap_pushed;
            let fallback_win32 = matches!(
                tap_status,
                TapStatus::DllMissing | TapStatus::PolicyBlocked | TapStatus::Failed(_)
            ) || !settings.win11_xaml_tap;

            for bar in &bars {
                let key = bar.hwnd.0 as isize;
                let light_theme = read_system_uses_light_theme();
                let dpi = dpi_for_window(bar.hwnd);
                let w = bar.rect.right - bar.rect.left;
                let h = bar.rect.bottom - bar.rect.top;
                let desired_style =
                    win11_swca_style(fallback_win32, tap_attached, &primary_style);
                let (accent_state, accent_flags, abgr) = if fallback_win32 {
                    win32_accent_policy_with_transparency(
                        desired_style,
                        settings.opacity,
                        light_theme,
                        build,
                        true,
                    )
                } else {
                    win32_accent_policy_with_transparency(desired_style, 0, light_theme, build, true)
                };
                let (use_floating_rgn, rgn_mx, rgn_my, rgn_radius) = if fallback_win32 {
                    win32_floating_params(&primary_style, settings, build)
                } else {
                    (false, 0, 0, 0)
                };
                let rgn_sig = if use_floating_rgn {
                    (true, rgn_mx, rgn_my, rgn_radius, w, h, dpi)
                } else {
                    (false, 0, 0, 0, 0, 0, 0)
                };
                let want_border_suppressed =
                    (tap_attached || fallback_win32) && tap_hide_border;
                let desired = AppliedTaskbarState {
                    accent_state,
                    accent_flags,
                    abgr,
                    rgn_sig,
                    border_suppressed: want_border_suppressed,
                };
                let prev = self.applied.get(&key);
                if force_win32
                    || prev.is_none_or(|p| {
                        p.accent_state != desired.accent_state
                            || p.accent_flags != desired.accent_flags
                            || p.abgr != desired.abgr
                    })
                {
                    let _ = Self::apply_policy(
                        bar.hwnd,
                        desired.accent_state,
                        desired.accent_flags,
                        desired.abgr,
                    );
                }
                if force_win32 || prev.is_none_or(|p| p.rgn_sig != desired.rgn_sig) {
                    if use_floating_rgn {
                        Self::apply_region_floating(bar, true, rgn_mx, rgn_my, rgn_radius, dpi);
                    } else {
                        unsafe {
                            let _ = SetWindowRgn(bar.hwnd, None, true);
                        }
                    }
                }
                if force_win32
                    || prev.is_none_or(|p| p.border_suppressed != desired.border_suppressed)
                {
                    Self::apply_dwm_border(bar.hwnd, desired.border_suppressed);
                }
                self.applied.insert(key, desired);
            }
            self.last_effective = primary_style;
            return;
        }

        let light_theme = read_system_uses_light_theme();
        let transparency_enabled = read_system_transparency_enabled();
        self.last_transparency_enabled = transparency_enabled;
        let mut any_bar_updated = false;
        let mut swca_all_ok = true;
        let mut swca_err = 0u32;
        let mut swca_missing = false;
        for (index, bar) in bars.iter().enumerate() {
            let key = bar.hwnd.0 as isize;
            let maximized = if settings.maximized_style == "same" {
                false
            } else {
                monitor_has_maximized(bar.monitor, own_pid)
            };
            let style = effective_style(settings, maximized, false, build);
            if index == 0 {
                primary_style = style.to_string();
            }
            let dpi = dpi_for_window(bar.hwnd);
            let w = bar.rect.right - bar.rect.left;
            let h = bar.rect.bottom - bar.rect.top;
            let (bar_floating, rgn_mx, rgn_my, rgn_radius) =
                win32_floating_params(style, settings, build);
            // Windows 10 udwm.dll breaks acrylic blur when paired with SetWindowRgn, so
            // explicit floating mode on Win10 downgrades cleanly to TRANSPARENTGRADIENT.
            let (accent_state, accent_flags, abgr) = win32_accent_policy_with_transparency(
                style,
                settings.opacity,
                light_theme,
                build,
                transparency_enabled && !bar_floating,
            );
            let rgn_sig = if bar_floating {
                (true, rgn_mx, rgn_my, rgn_radius, w, h, dpi)
            } else {
                (false, 0, 0, 0, 0, 0, 0)
            };
            let desired = AppliedTaskbarState {
                accent_state,
                accent_flags,
                abgr,
                rgn_sig,
                border_suppressed: false,
            };
            let prev = self.applied.get(&key);
            let policy_changed = force
                || prev.is_none_or(|p| {
                    p.accent_state != desired.accent_state
                        || p.accent_flags != desired.accent_flags
                        || p.abgr != desired.abgr
                });
            // Re-apply composition on Windows 10 so Explorer hover/flyout resets don't linger.
            let (ok, err, missing) =
                Self::apply_policy(bar.hwnd, desired.accent_state, desired.accent_flags, desired.abgr);
            any_bar_updated = true;
            if missing {
                swca_missing = true;
                swca_all_ok = false;
            } else if !ok {
                swca_all_ok = false;
                swca_err = err;
            }
            if policy_changed {
                unsafe {
                    let _ = RedrawWindow(
                        Some(bar.hwnd),
                        None,
                        None,
                        RDW_INVALIDATE | RDW_FRAME,
                    );
                }
            }
            if force || prev.is_none_or(|p| p.rgn_sig != desired.rgn_sig) {
                Self::apply_region_floating(bar, bar_floating, rgn_mx, rgn_my, rgn_radius, dpi);
            }
            self.applied.insert(key, desired);
        }
        if any_bar_updated {
            self.last_swca_ok = swca_all_ok;
            self.last_swca_err = swca_err;
            self.swca_missing = swca_missing;
        }

        self.last_effective = primary_style;
        self.tap_wanted = false;
    }

    pub fn restore_live(&mut self) {
        self.restore_with_wait(250);
    }

    pub fn restore(&mut self) {
        self.restore_with_wait(250);
    }

    fn nudge_maximized_user_windows(target_mon: isize) {
        struct Ctx {
            target_mon: isize,
            own_pid: u32,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lp: windows::Win32::Foundation::LPARAM) -> windows::core::BOOL {
            let ctx = &*(lp.0 as *const Ctx);
            if !IsWindowVisible(hwnd).as_bool() || !IsZoomed(hwnd).as_bool() {
                return true.into();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.own_pid {
                return true.into();
            }
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if mon.0 as isize != ctx.target_mon {
                return true.into();
            }
            let mut cls = [0u16; 64];
            let len = GetClassNameW(hwnd, &mut cls);
            if len > 0 {
                let name = String::from_utf16_lossy(&cls[..len as usize]);
                if matches!(
                    name.as_str(),
                    "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "Progman"
                        | "WorkerW"
                        | "TaskListThumbnailWnd"
                ) {
                    return true.into();
                }
            }
            let mut cloaked: u32 = 0;
            let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(14),
                (&mut cloaked as *mut u32).cast(),
                4,
            );
            if cloaked != 0 {
                return true.into();
            }
            let _ = windows::Win32::UI::WindowsAndMessaging::SendNotifyMessageW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::WM_SETTINGCHANGE,
                windows::Win32::Foundation::WPARAM(
                    windows::Win32::UI::WindowsAndMessaging::SPI_SETWORKAREA.0 as usize,
                ),
                windows::Win32::Foundation::LPARAM(0),
            );
            true.into()
        }
        let ctx = Ctx {
            target_mon,
            own_pid: unsafe { GetCurrentProcessId() },
        };
        unsafe {
            let _ = EnumWindows(Some(cb), windows::Win32::Foundation::LPARAM((&ctx as *const Ctx) as isize));
        }
    }

    fn restore_work_areas(&mut self) {
        if !self.saved_work_areas.is_empty() {
            let restored: Vec<(isize, RECT)> = self.saved_work_areas.drain().collect();
            for (_mon, rc) in &restored {
                let mut r = *rc;
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
                        windows::Win32::UI::WindowsAndMessaging::SPI_SETWORKAREA,
                        0,
                        Some((&mut r as *mut RECT).cast()),
                        windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                    );
                }
            }
            for (mon, _) in restored {
                Self::nudge_maximized_user_windows(mon);
            }
            if !self.is_tap_attached() {
                for bar in enum_taskbars(true) {
                    let mut mi = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    let mon = unsafe { MonitorFromWindow(bar.hwnd, MONITOR_DEFAULTTONEAREST) };
                    if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
                        let scale = dpi_for_window(bar.hwnd).max(96) as f32 / 96.0;
                        let base_h = if windows_build() >= 22000 { 48.0 } else { 40.0 };
                        let bh = (base_h * scale).round() as i32;
                        let m = mi.rcMonitor;
                        unsafe {
                            let _ = SetWindowPos(
                                bar.hwnd,
                                None,
                                m.left,
                                m.bottom - bh,
                                m.right - m.left,
                                bh,
                                SWP_NOZORDER
                                    | SWP_NOACTIVATE
                                    | SWP_FRAMECHANGED
                                    | windows::Win32::UI::WindowsAndMessaging::SWP_ASYNCWINDOWPOS,
                            );
                        }
                    }
                }
            }
        }
        self.last_height_px = 0;
        self.last_work_area_apply = None;
    }

    fn apply_height_work_area(
        &mut self,
        bars: &[TaskbarWindow],
        height_px: u8,
        tap_attached: bool,
    ) {
        if height_px == 0 || is_taskbar_auto_hide_enabled() {
            if !self.saved_work_areas.is_empty() {
                self.restore_work_areas();
            }
            return;
        }
        let height_changed = self.last_height_px != height_px;
        if !height_changed
            && self
                .last_work_area_apply
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(1500))
        {
            return;
        }
        if !bars.iter().any(|bar| {
            let mon = unsafe { MonitorFromWindow(bar.hwnd, MONITOR_DEFAULTTONEAREST) };
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
                return false;
            }
            let m = mi.rcMonitor;
            let scale = dpi_for_window(bar.hwnd).max(96) as f32 / 96.0;
            let bar_h = (height_px as f32 * scale).round().max(32.0) as i32;
            let expected_wa = RECT {
                left: m.left,
                top: m.top,
                right: m.right,
                bottom: m.bottom - bar_h,
            };
            let (bx, by, bw, bh) = (m.left, m.bottom - bar_h, m.right - m.left, bar_h);
            let rect_matches = bar.rect.left == bx
                && bar.rect.top == by
                && (bar.rect.right - bar.rect.left) == bw
                && (bar.rect.bottom - bar.rect.top) == bh;
            let wa_matches = mi.rcWork.left == expected_wa.left
                && mi.rcWork.top == expected_wa.top
                && mi.rcWork.right == expected_wa.right
                && mi.rcWork.bottom == expected_wa.bottom;
            !rect_matches || !wa_matches || height_changed || self.saved_work_areas.is_empty()
        }) {
            return;
        }
        for bar in bars {
            let mon = unsafe { MonitorFromWindow(bar.hwnd, MONITOR_DEFAULTTONEAREST) };
            let mon_key = mon.0 as isize;
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
                continue;
            }
            self.saved_work_areas.entry(mon_key).or_insert(mi.rcWork);
            let m = mi.rcMonitor;
            let scale = dpi_for_window(bar.hwnd).max(96) as f32 / 96.0;
            let bar_h = (height_px as f32 * scale).round().max(32.0) as i32;
            let mut wa = RECT {
                left: m.left,
                top: m.top,
                right: m.right,
                bottom: m.bottom - bar_h,
            };
            let (bx, by, bw, bh) = (m.left, m.bottom - bar_h, m.right - m.left, bar_h);
            let rect_matches = bar.rect.left == bx
                && bar.rect.top == by
                && (bar.rect.right - bar.rect.left) == bw
                && (bar.rect.bottom - bar.rect.top) == bh;
            let wa_matches = mi.rcWork.left == wa.left
                && mi.rcWork.top == wa.top
                && mi.rcWork.right == wa.right
                && mi.rcWork.bottom == wa.bottom;
            let should_move_win32 = !rect_matches && (!tap_attached || !height_changed);
            if should_move_win32 {
                unsafe {
                    let _ = SetWindowPos(
                        bar.hwnd,
                        None,
                        bx,
                        by,
                        bw,
                        bh,
                        SWP_NOZORDER
                            | SWP_NOACTIVATE
                            | SWP_FRAMECHANGED
                            | windows::Win32::UI::WindowsAndMessaging::SWP_ASYNCWINDOWPOS,
                    );
                }
            }
            if !wa_matches {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
                        windows::Win32::UI::WindowsAndMessaging::SPI_SETWORKAREA,
                        0,
                        Some((&mut wa as *mut RECT).cast()),
                        windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                    );
                }
            }
            if height_changed || !wa_matches {
                Self::nudge_maximized_user_windows(mon_key);
            }
        }
        self.last_height_px = height_px;
        self.last_work_area_apply = Some(std::time::Instant::now());
    }

    fn read_reg_dword(sub: &str, name: &str) -> Option<u32> {
        let sw = to_wide(sub);
        let nw = to_wide(name);
        let mut data = 0u32;
        let mut sz = 4u32;
        let st = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(sw.as_ptr()),
                PCWSTR(nw.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut data as *mut u32).cast()),
                Some(&mut sz),
            )
        };
        (st.0 == 0).then_some(data)
    }

    fn write_reg_dword(sub: &str, name: &str, val: Option<u32>) {
        let sw = to_wide(sub);
        let nw = to_wide(name);
        unsafe {
            match val {
                Some(v) => {
                    let _ = windows::Win32::System::Registry::RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        PCWSTR(sw.as_ptr()),
                        PCWSTR(nw.as_ptr()),
                        windows::Win32::System::Registry::REG_DWORD.0,
                        Some((&v as *const u32).cast()),
                        4,
                    );
                }
                None => {
                    let _ = windows::Win32::System::Registry::RegDeleteKeyValueW(
                        HKEY_CURRENT_USER,
                        PCWSTR(sw.as_ptr()),
                        PCWSTR(nw.as_ptr()),
                    );
                }
            }
        }
    }

    fn broadcast_tray_settings() {
        let param = to_wide("TraySettings");
        let mut _res = 0usize;
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SendMessageTimeoutW(
                windows::Win32::UI::WindowsAndMessaging::HWND_BROADCAST,
                0x001A,
                windows::Win32::Foundation::WPARAM(0),
                LPARAM(param.as_ptr() as isize),
                windows::Win32::UI::WindowsAndMessaging::SMTO_ABORTIFHUNG,
                400,
                Some(&mut _res),
            );
        }
    }

    fn apply_combine_mode_if_changed(&mut self, mode: &str) {
        if self.last_combine_mode == mode {
            return;
        }
        const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
        if mode == "always" {
            self.restore_combine_mode();
            self.last_combine_mode = mode.to_string();
            return;
        }
        if self.saved_glom.is_none() {
            self.saved_glom = Some((
                Self::read_reg_dword(ADV, "TaskbarGlomLevel"),
                Self::read_reg_dword(ADV, "MMTaskbarGlomLevel"),
            ));
        }
        let glom = litewall_core::taskbar::taskbar_combine_glom_level(mode);
        Self::write_reg_dword(ADV, "TaskbarGlomLevel", Some(glom));
        Self::write_reg_dword(ADV, "MMTaskbarGlomLevel", Some(glom));
        Self::broadcast_tray_settings();
        self.last_combine_mode = mode.to_string();
    }

    fn restore_combine_mode(&mut self) {
        if let Some((orig_main, orig_mm)) = self.saved_glom.take() {
            const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
            Self::write_reg_dword(ADV, "TaskbarGlomLevel", orig_main);
            Self::write_reg_dword(ADV, "MMTaskbarGlomLevel", orig_mm);
            Self::broadcast_tray_settings();
        }
        self.last_combine_mode = "always".into();
    }

    fn restore_with_wait(&mut self, wait_ms: u64) {
        let build = windows_build();
        self.restore_combine_mode();
        self.restore_work_areas();
        self.tap.restore_only(wait_ms);
        let mut hwnds: HashSet<isize> = self.applied.keys().copied().collect();
        for bar in enum_taskbars(true) {
            hwnds.insert(bar.hwnd.0 as isize);
        }
        for raw in hwnds {
            let hwnd = HWND(raw as *mut c_void);
            if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                Self::reset_window(hwnd, build);
            }
        }
        self.applied.clear();
        self.active = false;
        self.tap_wanted = false;
        self.force_reapply = false;
        self.last_effective = "normal".into();
        self.last_opacity = 0;
    }

    fn reset_window(hwnd: HWND, build: u32) {
        let _ = Self::apply_policy(hwnd, ACCENT_DISABLED, 0, 0);
        unsafe {
            let _ = SetWindowRgn(hwnd, None, true);
        }
        if build >= 22000 {
            Self::apply_dwm_border(hwnd, false);
        }
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME,
            );
        }
    }

    fn apply_policy(hwnd: HWND, accent_state: u32, accent_flags: u32, abgr: u32) -> (bool, u32, bool) {
        let Some(swca) = swca_fn() else {
            return (false, 0, true);
        };
        let mut policy = AccentPolicy {
            accent_state,
            accent_flags,
            gradient_color: abgr,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: WCA_ACCENT_POLICY,
            pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        let ok = unsafe { swca(hwnd, &mut data) != 0 };
        let err = if ok { 0 } else { crate::error::last_error() };
        (ok, err, false)
    }

    fn apply_dwm_border(hwnd: HWND, suppress: bool) {
        // DWMWA_BORDER_COLOR (34): DWMWA_COLOR_NONE = 0xFFFFFFFE, DWMWA_COLOR_DEFAULT = 0xFFFFFFFF
        let color = COLORREF(if suppress { 0xFFFF_FFFE } else { 0xFFFF_FFFF });
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(34),
                &color as *const COLORREF as *const c_void,
                std::mem::size_of::<COLORREF>() as u32,
            );
        }
    }

    fn apply_region_floating(
        bar: &TaskbarWindow,
        floating: bool,
        margin_x: u16,
        margin_y: u16,
        corner_radius: u16,
        dpi: u32,
    ) {
        // Issue #68: never clip the taskbar HWND region while Windows auto-hide is enabled,
        // otherwise the 2px bottom-edge hover trigger disappears.
        if !effective_floating_for_auto_hide(floating, is_taskbar_auto_hide_enabled()) {
            unsafe {
                let _ = SetWindowRgn(bar.hwnd, None, true);
            }
            return;
        }
        let w = bar.rect.right - bar.rect.left;
        let h = bar.rect.bottom - bar.rect.top;
        let scale = |v: u16| ((i32::from(v) * dpi as i32) + 48) / 96;
        let mx = scale(margin_x);
        let my = scale(margin_y);
        let diam = (scale(corner_radius) * 2).max(2);

        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = unsafe { GetMonitorInfoW(bar.monitor, &mut mi) };
        let horizontal = w >= h;
        let (l, t, r, b) = if horizontal {
            if w <= mx * 2 + 96 || h <= my * 2 + 24 {
                unsafe {
                    let _ = SetWindowRgn(bar.hwnd, None, true);
                }
                return;
            }
            let _top_edge =
                (bar.rect.top - mi.rcMonitor.top).abs() <= (mi.rcMonitor.bottom - bar.rect.bottom).abs();
            (mx, my, w - mx, h - my)
        } else {
            if h <= mx * 2 + 96 || w <= my * 2 + 24 {
                unsafe {
                    let _ = SetWindowRgn(bar.hwnd, None, true);
                }
                return;
            }
            (my, mx, w - my, h - mx)
        };
        let rgn = unsafe { CreateRoundRectRgn(l, t, r + 1, b + 1, diam, diam) };
        if !rgn.is_invalid() {
            let ok = unsafe { SetWindowRgn(bar.hwnd, Some(rgn), true) };
            // Windows takes ownership of HRGN when SetWindowRgn succeeds (non-zero);
            // only DeleteObject if SetWindowRgn failed.
            if ok == 0 {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(rgn.0));
                }
            }
        }
    }

    pub fn live_metrics_seq(&self) -> u32 {
        self.tap
            .shared()
            .map_or(0, |s| s.metrics_seq.load(Ordering::Acquire))
    }

    pub fn live_bar_bounds(&self) -> (u32, Vec<TaskbarLiveBounds>) {
        let Some(s) = self.tap.shared() else {
            return (0, Vec::new());
        };
        let seq = s.metrics_seq.load(Ordering::Acquire);
        let mut out = Vec::new();
        for slot in &s.bars {
            if slot.valid.load(Ordering::Acquire) == 0 {
                continue;
            }
            let bar_width_dip = slot.bar_w_dip_x10.load(Ordering::Relaxed) as f32 / 10.0;
            let content_left_dip = slot.content_left_dip_x10.load(Ordering::Relaxed) as f32 / 10.0;
            let content_right_dip =
                slot.content_right_dip_x10.load(Ordering::Relaxed) as f32 / 10.0;
            if bar_width_dip < 32.0 || content_right_dip <= content_left_dip {
                continue;
            }
            let left_widget_right_dip =
                slot.left_widget_right_dip_x10.load(Ordering::Relaxed) as f32 / 10.0;
            let tray_left_dip = slot.tray_left_dip_x10.load(Ordering::Relaxed) as f32 / 10.0;
            let tray_right_dip = slot.tray_right_dip_x10.load(Ordering::Relaxed) as f32 / 10.0;
            let hwnd = ((slot.hwnd_hi.load(Ordering::Relaxed) as u64) << 32)
                | (slot.hwnd_lo.load(Ordering::Relaxed) as u64);
            out.push(TaskbarLiveBounds {
                hwnd: hwnd as isize,
                bar_width_dip,
                content_left_dip,
                content_right_dip,
                left_widget_right_dip,
                tray_left_dip,
                tray_right_dip,
            });
        }
        (seq, out)
    }

    /// Returns a zero-allocation summary signature for the runtime polling loop.
    pub fn status_signature(&self) -> (bool, TapStatus, u32, u8) {
        let telem = self.tap.telemetry(self.tap_wanted);
        let mut style_tag = match self.last_effective.as_str() {
            "clear" => 1,
            "islands" => 3,
            "shelf" => 4,
            "opaque" => 6,
            "dock" | "pill" | "rail" | "prism" => 7,
            "tiles" | "frame" | "nothing" => 8,
            "notch" => 10,
            _ => 0,
        };
        if self.swca_missing {
            style_tag |= 0x10;
        }
        if !self.last_swca_ok {
            style_tag |= 0x40;
        }
        if !self.last_transparency_enabled {
            style_tag |= 0x80;
        }
        (self.active, telem.status, telem.bg_fill_count, style_tag)
    }

    pub fn status_json(&self) -> Json {
        let telem = self.tap.telemetry(self.tap_wanted);
        let tap_status = telem.status;
        let fill_count = telem.bg_fill_count;
        let style_label = match self.last_effective.as_str() {
            "clear" => {
                if self.last_opacity == 0 {
                    "Clear".to_string()
                } else {
                    format!("Clear ({}% tint)", self.last_opacity)
                }
            }
            "islands" => format!("Smooth ({}%)", self.last_opacity),
            "shelf" => format!("Shelf ({}%)", self.last_opacity),
            "dock" | "pill" | "rail" | "prism" => format!("Unified ({}%)", self.last_opacity),
            "tiles" | "frame" | "nothing" => format!("Tiles ({}%)", self.last_opacity),
            "notch" => format!("Notch ({}%)", self.last_opacity),
            "opaque" => "Solid (Maximized)".to_string(),
            _ => "Default".to_string(),
        };
        let note = if !self.active {
            "Default Windows taskbar".to_string()
        } else if windows_build() < 22000 {
            if self.monitor_count == 0 {
                "Waiting for Windows taskbar...".to_string()
            } else if self.swca_missing {
                "Taskbar composition API unavailable (Windows 10)".to_string()
            } else if !self.last_swca_ok {
                format!(
                    "Taskbar update blocked (Win32 err {}) · check elevated Explorer / conflicting styler",
                    self.last_swca_err
                )
            } else if !self.last_transparency_enabled {
                format!(
                    "Active · {style_label} (Windows 10 Win32 Clear · enable Transparency effects in Settings for Acrylic blur)"
                )
            } else {
                format!("Active · {style_label} (Windows 10 Win32 Acrylic/Clear)")
            }
        } else {
            match tap_status {
                TapStatus::Attached => {
                    if fill_count > 0 {
                        format!("Active · {style_label} (Windows 11)")
                    } else {
                        "Waiting for Windows 11 taskbar surface...".to_string()
                    }
                }
                TapStatus::SlotBusy => {
                    if let Some(name) = self.tap.conflicting_styler {
                        format!(
                            "Paused — {name} is active (disable its taskbar mod or close it, then click Apply)"
                        )
                    } else {
                        "Paused — another taskbar styler is active".to_string()
                    }
                }
                TapStatus::PolicyBlocked => {
                    "Blocked by Smart App Control · using Windows fallback".to_string()
                }
                TapStatus::DllMissing => {
                    "LiteWallpaper.TaskbarTap.dll missing · fallback active".to_string()
                }
                TapStatus::Pending => "Attaching to Windows 11 taskbar...".to_string(),
                TapStatus::Failed(hr) => {
                    format!("Win32 fallback active · {style_label} (XAML TAP unavailable: 0x{:08X})", hr as u32)
                }
                TapStatus::Disabled => format!("Fallback active · {style_label}"),
                TapStatus::NotNeeded => style_label.to_string(),
            }
        };
        let mut obj = Json::object();
        obj.set("enabled", self.active)
            .set("effective_style", self.last_effective.clone())
            .set("monitor_count", f64::from(self.monitor_count))
            .set("tap_status", tap_status.as_str())
            .set("bg_fill_count", f64::from(fill_count))
            .set("brush_mode_used", f64::from(telem.brush_mode_used))
            .set("tap_last_hr", f64::from(telem.last_hr))
            .set("vtc_calls", f64::from(telem.vtc_calls))
            .set("vtc_frames", f64::from(telem.vtc_frames))
            .set("vtc_bg_names", f64::from(telem.vtc_bg_names))
            .set("vtc_apply_ok", f64::from(telem.vtc_apply_ok))
            .set("diag_advise_hr", f64::from(telem.diag_advise_hr))
            .set("status_note", note)
            .set("windows_build", f64::from(windows_build()))
            .set("fullscreen_paused", false)
            .set("transparency_enabled", self.last_transparency_enabled)
            .set("swca_ok", self.last_swca_ok)
            .set("swca_error", f64::from(self.last_swca_err))
            .set("conflicting_styler", self.tap.conflicting_styler.unwrap_or(""));
        obj
    }
}

impl Drop for TaskbarController {
    fn drop(&mut self) {
        if self.active || !self.applied.is_empty() {
            self.restore();
        }
    }
}

pub(crate) fn is_vtc_handshake_in_progress(
    vtc_calls: u32,
    diag_advise_hr: i32,
    elapsed: Duration,
) -> bool {
    vtc_calls > 0 && diag_advise_hr >= 0 && elapsed < Duration::from_millis(TAP_OK_TIMEOUT_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vtc_handshake_never_hangs_pending_on_advise_error_or_timeout() {
        assert!(!is_vtc_handshake_in_progress(
            382,
            -2147418113,
            Duration::from_millis(100)
        ));
        assert!(is_vtc_handshake_in_progress(
            382,
            0,
            Duration::from_millis(100)
        ));
        assert!(!is_vtc_handshake_in_progress(
            382,
            0,
            Duration::from_millis(2500)
        ));
        assert!(!is_vtc_handshake_in_progress(
            0,
            0,
            Duration::from_millis(100)
        ));
    }

    #[test]
    fn shared_state_matches_tap_dll_contract() {
        assert_eq!(TAP_SHARED_VERSION, 53);
        assert_eq!(std::mem::size_of::<LegacyTapSharedState>(), 128);
        assert_eq!(std::mem::size_of::<TapBarMetricsSlot>(), 48);
        assert_eq!(std::mem::size_of::<TapSharedState>(), TAP_SHARED_SIZE);
        assert_eq!(std::mem::offset_of!(TapSharedState, shutdown), 40);
        assert_eq!(std::mem::offset_of!(TapSharedState, smooth_hud_left_w_x10), 512);
        assert_eq!(std::mem::offset_of!(TapSharedState, smooth_hud_right_w_x10), 516);
        assert_eq!(std::mem::offset_of!(TapSharedState, flyout_glass_packed), 520);
        assert_eq!(std::mem::offset_of!(TapSharedState, tweaks_packed), 524);
        assert_eq!(std::mem::offset_of!(TapSharedState, tweaks_extra), 528);
        assert_eq!(std::mem::offset_of!(TapSharedState, tap_attached), 44);
        assert_eq!(std::mem::offset_of!(TapSharedState, styled_bars), 48);
        assert_eq!(std::mem::offset_of!(TapSharedState, runtime_pid), 60);
        assert_eq!(std::mem::offset_of!(TapSharedState, margin_x), 64);
        assert_eq!(std::mem::offset_of!(TapSharedState, margin_y), 68);
        assert_eq!(std::mem::offset_of!(TapSharedState, applied_seq), 72);
        assert_eq!(std::mem::offset_of!(TapSharedState, vtc_calls), 76);
        assert_eq!(std::mem::offset_of!(TapSharedState, vtc_frames), 80);
        assert_eq!(std::mem::offset_of!(TapSharedState, vtc_bg_names), 84);
        assert_eq!(std::mem::offset_of!(TapSharedState, vtc_apply_ok), 88);
        assert_eq!(std::mem::offset_of!(TapSharedState, diag_advise_hr), 92);
        assert_eq!(std::mem::offset_of!(TapSharedState, paused_for_fullscreen), 96);
        assert_eq!(std::mem::offset_of!(TapSharedState, metrics_seq), 100);
        assert_eq!(std::mem::offset_of!(TapSharedState, bar_count), 104);
        assert_eq!(std::mem::offset_of!(TapSharedState, bars), 128);
    }

    #[test]
    fn policy_block_detection_maps_smart_app_control_codes() {
        assert_eq!(TapStatus::PolicyBlocked.as_str(), "policy-blocked");
        assert_eq!(
            policy_block_hr_from_win32(4551),
            Some(HRESULT(0x8007_11C7u32 as i32))
        );
        assert_eq!(
            policy_block_hr_from_win32(1260),
            Some(HRESULT(0x8007_04ECu32 as i32))
        );
        assert_eq!(
            policy_block_hr_from_win32(577),
            Some(HRESULT(0x8007_0241u32 as i32))
        );
        assert_eq!(
            policy_block_hr_from_win32(0xC000_0428),
            Some(HRESULT(0xC000_0428u32 as i32))
        );
        assert_eq!(policy_block_hr_from_win32(0), None);
        assert_eq!(policy_block_hr_from_win32(1), None);

        for code in [
            0x8007_04ECu32,
            0x8007_11C7u32,
            0x8007_0241u32,
            0x800B_0100u32,
            0x8007_0005u32,
            0xC000_0428u32,
        ] {
            assert!(is_policy_block_hr(HRESULT(code as i32)), "0x{code:08X}");
        }
        assert!(!is_policy_block_hr(HRESULT(-2147023728))); // ERROR_NOT_FOUND
        assert!(!is_policy_block_hr(HRESULT(-2147467259))); // E_FAIL
    }

    #[test]
    fn dpi_lookup_and_enum_taskbars_succeed() {
        let bars = enum_taskbars(true);
        if let Some(first) = bars.first() {
            assert!(dpi_for_window(first.hwnd) >= 96);
        }
    }

    #[test]
    fn win11_swca_style_enables_transparent_backdrop_when_tap_active() {
        assert_eq!(win11_swca_style(false, true, "clear"), "clear");
        assert_eq!(win11_swca_style(false, true, "opaque"), "clear");
        assert_eq!(win11_swca_style(false, true, "normal"), "normal");
        assert_eq!(win11_swca_style(false, false, "clear"), "normal");
        assert_eq!(win11_swca_style(true, false, "opaque"), "opaque");
    }

    #[test]
    fn win32_accent_policy_supports_all_styles_monochrome_and_nonzero_acrylic_alpha() {
        let is_mono = |abgr: u32| {
            let r = abgr & 0xFF;
            let g = (abgr >> 8) & 0xFF;
            let b = (abgr >> 16) & 0xFF;
            r == g && g == b
        };

        assert_eq!(win32_accent_policy("normal", 0, false, 19045), (ACCENT_DISABLED, 0, 0));
        let (op_state, op_flags, op_abgr) = win32_accent_policy("opaque", 0, false, 19045);
        assert_eq!((op_state, op_flags, op_abgr >> 24), (ACCENT_ENABLE_GRADIENT, 2, 0xFF));
        assert!(is_mono(op_abgr));

        for build in [19045u32, 16299u32, 26100u32] {
            for light in [false, true] {
                for style in [
                    "clear",
                    "pill",
                    "islands",
                    "shelf",
                    "notch",
                    "dock",
                    "frame",
                    "rail",
                    "unknown-future",
                ] {
                    let (st0, _f0, c0) = win32_accent_policy(style, 0, light, build);
                    assert_ne!(
                        st0, ACCENT_DISABLED,
                        "style {style} on build {build} fell back to ACCENT_DISABLED"
                    );
                    assert!(is_mono(c0), "non-monochrome tint for {style} build {build}: 0x{c0:08X}");
                    if st0 == ACCENT_ENABLE_ACRYLICBLURBEHIND {
                        assert!((c0 >> 24) >= 1, "zero acrylic alpha for {style}");
                        let (st50, _, c50) = win32_accent_policy(style, 50, light, build);
                        let (st100, _, c100) = win32_accent_policy(style, 100, light, build);
                        assert_eq!(st50, ACCENT_ENABLE_ACRYLICBLURBEHIND);
                        assert_eq!(st100, ACCENT_ENABLE_ACRYLICBLURBEHIND);
                        assert!((c0 >> 24) < (c50 >> 24) && (c50 >> 24) < (c100 >> 24));
                        assert!(is_mono(c50) && is_mono(c100));
                    }
                    if build < 17134
                        && matches!(
                            style,
                            "pill" | "islands" | "shelf" | "notch" | "dock" | "frame" | "rail"
                        )
                    {
                        assert_eq!(st0, ACCENT_ENABLE_BLURBEHIND);
                    }
                }
            }
        }
    }

    #[test]
    fn win32_floating_params_avoids_win10_setwindowrgn_acrylic_conflict() {
        let mut s = TaskbarSettings::default();
        s.margin_x = 12;
        s.margin_y = 4;
        s.corner_radius = 0;
        s.floating = false;

        // On Windows 10, default non-floating styles must NOT attach SetWindowRgn so
        // ACCENT_ENABLE_ACRYLICBLURBEHIND works cleanly (issue #97).
        for st in [
            "normal", "opaque", "clear", "shelf", "pill", "islands", "prism", "tiles", "dock",
            "rail", "frame", "notch",
        ] {
            assert_eq!(
                win32_floating_params(st, &s, 19045),
                (false, 0, 0, 0),
                "Win10 default style '{st}' must not force SetWindowRgn"
            );
        }
        let (state, _, _) =
            win32_accent_policy_with_transparency("tiles", 25, false, 19045, true);
        assert_eq!(state, ACCENT_ENABLE_ACRYLICBLURBEHIND);

        // On Windows 11 fallback, larger horizontal margin & floating styles remain preserved.
        let (pf11, pmx11, _, _) = win32_floating_params("pill", &s, 26100);
        assert!(pf11);
        assert_eq!(pmx11, 12);

        // When a Windows 10 user explicitly enables floating mode, clamp margin_x <= 4 and
        // downgrade acrylic to TRANSPARENTGRADIENT to avoid udwm.dll clipping failure.
        s.floating = true;
        assert_eq!(win32_floating_params("clear", &s, 19045), (true, 4, 4, 12));
        assert_eq!(win32_floating_params("tiles", &s, 19045), (true, 4, 4, 10));
        assert_eq!(win32_floating_params("normal", &s, 19045), (false, 0, 0, 0));
        let (flt_state, _, _) =
            win32_accent_policy_with_transparency("tiles", 25, false, 19045, false);
        assert_eq!(flt_state, ACCENT_ENABLE_TRANSPARENTGRADIENT);
    }

    #[test]
    fn fnv1a64_and_appcontainer_acl_grant_succeed_on_temp_file() {
        assert_eq!(fnv1a64(b"hello"), fnv1a64(b"hello"));
        assert_ne!(fnv1a64(b"hello"), fnv1a64(b"world"));

        let tmp = std::env::temp_dir().join(format!(
            "litewall-acl-test-{}.tmp",
            unsafe { GetCurrentProcessId() }
        ));
        std::fs::write(&tmp, b"tap-acl-check").unwrap();
        let granted = ensure_appcontainer_rx_acl(&tmp);
        assert!(granted);
        // Verify second pass sees the granted RX ACEs in-place (zero rewrite needed).
        let already = unsafe {
            let wide_path = to_wide(&tmp.to_string_lossy());
            let sids_w = [to_wide("S-1-15-2-1"), to_wide("S-1-5-32-545")];
            let mut sids = [PSID::default(); 2];
            assert!(ConvertStringSidToSidW(PCWSTR(sids_w[0].as_ptr()), &mut sids[0]).is_ok());
            assert!(ConvertStringSidToSidW(PCWSTR(sids_w[1].as_ptr()), &mut sids[1]).is_ok());
            let mut dacl: *mut ACL = std::ptr::null_mut();
            let mut sd = PSECURITY_DESCRIPTOR::default();
            let err = GetNamedSecurityInfoW(
                PCWSTR(wide_path.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut dacl),
                None,
                &mut sd,
            );
            let ok = err == ERROR_SUCCESS
                && dacl_already_grants_rx(dacl as *const ACL, &sids, 0x0012_00A9);
            if !sd.0.is_null() {
                let _ = LocalFree(Some(HLOCAL(sd.0)));
            }
            for s in sids {
                if !s.0.is_null() {
                    let _ = LocalFree(Some(HLOCAL(s.0)));
                }
            }
            ok
        };
        let _ = std::fs::remove_file(&tmp);
        assert!(already);

        // Non-inheriting directory grant must succeed without propagating onto child files.
        let dir = std::env::temp_dir().join(format!(
            "litewall-acl-dir-test-{}",
            unsafe { GetCurrentProcessId() }
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let child = dir.join("child.txt");
        std::fs::write(&child, b"no-inherit").unwrap();
        assert!(ensure_appcontainer_rx_acl_with_inherit(&dir, false));
        let child_has_all_apps = unsafe {
            let wide_path = to_wide(&child.to_string_lossy());
            let sid_w = to_wide("S-1-15-2-1");
            let mut sid = PSID::default();
            assert!(ConvertStringSidToSidW(PCWSTR(sid_w.as_ptr()), &mut sid).is_ok());
            let mut dacl: *mut ACL = std::ptr::null_mut();
            let mut sd = PSECURITY_DESCRIPTOR::default();
            let err = GetNamedSecurityInfoW(
                PCWSTR(wide_path.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut dacl),
                None,
                &mut sd,
            );
            let mut found = false;
            if err == ERROR_SUCCESS && !dacl.is_null() {
                let mut info = ACL_SIZE_INFORMATION::default();
                if GetAclInformation(
                    dacl as *const ACL,
                    (&mut info as *mut ACL_SIZE_INFORMATION).cast(),
                    std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                    AclSizeInformation,
                )
                .is_ok()
                {
                    for i in 0..info.AceCount {
                        let mut ace_ptr: *mut c_void = std::ptr::null_mut();
                        if GetAce(dacl as *const ACL, i, &mut ace_ptr).is_ok() && !ace_ptr.is_null()
                        {
                            let hdr = &*(ace_ptr as *const ACE_HEADER);
                            if hdr.AceType == 0 && (hdr.AceFlags & (INHERIT_ONLY_ACE.0 as u8)) == 0
                            {
                                let ace = &*(ace_ptr as *const ACCESS_ALLOWED_ACE);
                                let ace_sid =
                                    PSID((&ace.SidStart as *const u32).cast_mut().cast());
                                if EqualSid(ace_sid, sid).is_ok() {
                                    found = true;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            if !sd.0.is_null() {
                let _ = LocalFree(Some(HLOCAL(sd.0)));
            }
            if !sid.0.is_null() {
                let _ = LocalFree(Some(HLOCAL(sid.0)));
            }
            found
        };
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!child_has_all_apps);
    }

    #[test]
    fn retry_backoff_clears_init_result_without_deadlock() {
        let bridge = TapBridge::new();
        *bridge.init_result.lock().unwrap() = Some((
            HRESULT(-2147023728),
            Instant::now() - Duration::from_secs(1),
        ));
        let pending_retry = *bridge.init_result.lock().unwrap();
        if let Some((hr, completed_at)) = pending_retry {
            if TapBridge::is_transient_attach_result(hr, completed_at, bridge.retry_count) {
                *bridge.init_result.lock().unwrap() = None;
            }
        }
        assert!(bridge.init_result.lock().unwrap().is_none());
    }

    #[test]
    fn reset_retries_preserves_inflight_while_attach_thread_active() {
        let mut bridge = TapBridge::new();
        bridge.init_in_flight = true;
        bridge.retry_count = 7;
        bridge.next_retry_at = Some(Instant::now() + Duration::from_secs(1));
        bridge.init_active.store(true, Ordering::Release);
        bridge.reset_retries();
        assert!(bridge.init_in_flight);
        assert_eq!(bridge.retry_count, 0);
        assert!(bridge.next_retry_at.is_none());

        bridge.init_active.store(false, Ordering::Release);
        bridge.reset_retries();
        assert!(!bridge.init_in_flight);
    }

    #[test]
    fn fullscreen_predicate_catches_zoomed_borderless_with_autohide_taskbar() {
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let win_maximized = RECT { left: -8, top: -8, right: 1928, bottom: 1088 };
        let work_normal = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        // Auto-hide taskbar makes rcWork == rcMonitor.
        let work_autohide = mon;
        let normal_chrome = WS_CAPTION.0 | WS_THICKFRAME.0;
        let borderless = 0x9000_0000u32; // WS_POPUP | WS_VISIBLE

        // Normal maximized window with visible taskbar is NOT fullscreen.
        assert!(!is_fullscreen_rect_and_style(work_normal, win_maximized, mon, work_normal, true, normal_chrome));
        // Maximized window with chrome + invisible -8px resize borders + auto-hide taskbar is NOT fullscreen.
        assert!(!is_fullscreen_rect_and_style(mon, win_maximized, mon, work_autohide, true, normal_chrome));
        // Chromium/Edge/YouTube F11 fullscreen keeps WS_MAXIMIZE|WS_CAPTION|WS_THICKFRAME with flush win_rect -> IS fullscreen!
        assert!(is_fullscreen_rect_and_style(mon, mon, mon, work_autohide, true, normal_chrome));
        // Zoomed borderless/F11/YouTube fullscreen WITH auto-hide taskbar IS fullscreen.
        assert!(is_fullscreen_rect_and_style(mon, mon, mon, work_autohide, true, borderless));
        // Non-zoomed borderless window covering monitor IS fullscreen.
        assert!(is_fullscreen_rect_and_style(mon, mon, mon, work_normal, false, borderless));
        // Maximized window covering full monitor when taskbar is visible IS fullscreen.
        assert!(is_fullscreen_rect_and_style(mon, win_maximized, mon, work_normal, true, normal_chrome));
    }

    #[test]
    fn win10_clear_alpha_and_transparency_off_fallback_stay_monochrome() {
        let is_mono = |abgr: u32| {
            let r = abgr & 0xFF;
            let g = (abgr >> 8) & 0xFF;
            let b = (abgr >> 16) & 0xFF;
            r == g && g == b
        };

        // On Windows 10, Clear opacity 0 uses alpha=1 (0x0100_0000) so udwm.dll never resets to accent.
        let (st10, fl10, c10) = win32_accent_policy_with_transparency("clear", 0, false, 19045, true);
        assert_eq!((st10, fl10, c10), (ACCENT_ENABLE_TRANSPARENTGRADIENT, 2, 0x0100_0000));
        assert!(is_mono(c10));

        // On Windows 11, Clear opacity 0 stays 0x0000_0000.
        let (st11, fl11, c11) = win32_accent_policy_with_transparency("clear", 0, false, 26100, true);
        assert_eq!((st11, fl11, c11), (ACCENT_ENABLE_TRANSPARENTGRADIENT, 2, 0));

        // When Windows 10 Transparency effects are disabled, blur/acrylic styles fall back cleanly.
        for light in [false, true] {
            for style in ["dock", "tiles", "islands", "shelf", "notch", "blur"] {
                let (st, fl, abgr) =
                    win32_accent_policy_with_transparency(style, 0, light, 19045, false);
                assert_eq!(st, ACCENT_ENABLE_TRANSPARENTGRADIENT, "style {style}");
                assert_eq!(fl, 2, "style {style}");
                assert!((abgr >> 24) >= 1, "zero alpha for {style}");
                assert!(is_mono(abgr), "non-monochrome tint for {style}: 0x{abgr:08X}");
            }
        }
    }

    #[test]
    fn conflicting_styler_classifier_matches_known_tools_and_ignores_windows_modules() {
        // Running windhawk.exe or bare windhawk.dll alone does NOT prove a taskbar conflict (issue #85).
        assert_eq!(classify_conflicting_process_name("Windhawk.exe"), None);
        assert_eq!(classify_conflicting_process_name("translucenttb.exe"), Some("TranslucentTB"));
        assert_eq!(classify_conflicting_process_name("RoundedTB.exe"), Some("RoundedTB"));
        assert_eq!(classify_conflicting_process_name("taskbarx.exe"), Some("TaskbarX"));
        assert_eq!(classify_conflicting_process_name("explorer.exe"), None);
        assert_eq!(classify_conflicting_process_name("LiteWallpaper.Runtime.exe"), None);

        assert_eq!(classify_conflicting_module_name("windhawk.dll"), None);
        assert_eq!(classify_conflicting_module_name("wh-clock-customization.dll"), None);
        assert_eq!(classify_conflicting_module_name("wh-taskbar-styler.dll"), Some("Windhawk"));
        assert_eq!(classify_conflicting_module_name("wh-windows-11-taskbar-styler.dll"), Some("Windhawk"));
        assert_eq!(classify_conflicting_module_name("StartAllBackX64.dll"), Some("StartAllBack"));
        assert_eq!(classify_conflicting_module_name("ep_taskbar.5.dll"), Some("ExplorerPatcher"));
        assert_eq!(classify_conflicting_module_name("ExplorerPatcher.IA.dll"), Some("ExplorerPatcher"));
        assert_eq!(classify_conflicting_module_name("TranslucentTB.dll"), Some("TranslucentTB"));
        assert_eq!(classify_conflicting_module_name("ExplorerHooks.dll"), Some("TranslucentTB"));
        assert_eq!(classify_conflicting_module_name("Taskbar.View.dll"), None);
        assert_eq!(classify_conflicting_module_name("LiteWallpaper.TaskbarTap.dll"), None);
    }

    #[test]
    fn tap_terminal_status_uses_fallback_unless_real_styler_detected() {
        let e_fail = HRESULT(-2147467259);
        let not_found = HRESULT(-2147023728);
        let policy = HRESULT(0x8007_11C7u32 as i32);

        assert_eq!(classify_tap_terminal_status(policy, false, Some("Windhawk")), TapStatus::PolicyBlocked);
        assert_eq!(classify_tap_terminal_status(e_fail, false, Some("Windhawk")), TapStatus::SlotBusy);
        assert_eq!(classify_tap_terminal_status(e_fail, false, None), TapStatus::Failed(e_fail.0));
        assert_eq!(classify_tap_terminal_status(not_found, false, None), TapStatus::Failed(not_found.0));
        assert_eq!(classify_tap_terminal_status(HRESULT(0), true, None), TapStatus::Failed(e_fail.0));
        assert_eq!(classify_tap_terminal_status(HRESULT(0), true, Some("TranslucentTB")), TapStatus::SlotBusy);
        assert_eq!(classify_tap_terminal_status(HRESULT(0), false, None), TapStatus::Pending);
    }

    #[test]
    fn next_tap_seq_advances_past_external_bump_and_wraps_nonzero() {
        assert_eq!(next_tap_seq(0, 0), 1);
        assert_eq!(next_tap_seq(7, 3), 8);
        assert_eq!(next_tap_seq(3, 9), 10);
        assert_eq!(next_tap_seq(u32::MAX, 5), 1);
        assert_eq!(next_tap_seq(5, u32::MAX), 1);
    }

    #[test]
    fn is_live_other_runtime_ignores_zero_and_self() {
        assert!(!is_live_other_runtime(0));
        let me = unsafe { GetCurrentProcessId() };
        assert!(!is_live_other_runtime(me));
    }

    #[test]
    fn tap_attach_retries_are_bounded_and_timeout_triggers_fallback() {
        let old = Instant::now() - Duration::from_secs(3);
        let e_fail = HRESULT(-2147467259);
        assert!(is_transient_xaml_attach_result(e_fail, old, 0));
        assert!(is_transient_xaml_attach_result(e_fail, old, MAX_TAP_RETRIES - 1));
        assert!(!is_transient_xaml_attach_result(e_fail, old, MAX_TAP_RETRIES));

        // S_OK with no VTC callback only retries twice before timed_out_ok triggers fallback.
        assert!(is_transient_xaml_attach_result(HRESULT(0), old, 0));
        assert!(is_transient_xaml_attach_result(HRESULT(0), old, 1));
        assert!(!is_transient_xaml_attach_result(HRESULT(0), old, 2));

        let mut bridge = TapBridge::new();
        bridge.retry_count = MAX_TAP_RETRIES;
        *bridge.init_result.lock().unwrap() = Some((HRESULT(0), old));
        let telem = bridge.telemetry(true);
        if windows_build() >= 22000 {
            assert_eq!(telem.status, TapStatus::Failed(e_fail.0));
        }
    }

    #[test]
    fn auto_hide_suppresses_window_rgn_and_retries_e_unexpected() {
        assert!(!effective_floating_for_auto_hide(true, true));
        assert!(effective_floating_for_auto_hide(true, false));
        assert!(!effective_floating_for_auto_hide(false, false));

        let now = Instant::now();
        let e_unexpected = HRESULT(-2147418113); // 0x8000FFFF
        assert!(is_transient_xaml_attach_result_for(e_unexpected, now, 0, true, 0));
        assert!(!is_transient_xaml_attach_result_for(e_unexpected, now, 0, false, 0));
        assert!(!is_transient_xaml_attach_result_for(e_unexpected, now, 0, true, 12));
    }

    #[test]
    fn taskbar_revealed_detection_distinguishes_tucked_and_visible_edges() {
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        // Bottom auto-hide tucked (2px visible) vs revealed (48px visible)
        assert!(!is_taskbar_rect_revealed_on_monitor(
            RECT { left: 0, top: 1078, right: 1920, bottom: 1126 },
            mon
        ));
        assert!(is_taskbar_rect_revealed_on_monitor(
            RECT { left: 0, top: 1032, right: 1920, bottom: 1080 },
            mon
        ));
        // Top auto-hide tucked vs revealed
        assert!(!is_taskbar_rect_revealed_on_monitor(
            RECT { left: 0, top: -46, right: 1920, bottom: 2 },
            mon
        ));
        assert!(is_taskbar_rect_revealed_on_monitor(
            RECT { left: 0, top: 0, right: 1920, bottom: 48 },
            mon
        ));
        // Left / right vertical tucked vs revealed
        assert!(!is_taskbar_rect_revealed_on_monitor(
            RECT { left: -60, top: 0, right: 2, bottom: 1080 },
            mon
        ));
        assert!(is_taskbar_rect_revealed_on_monitor(
            RECT { left: 1858, top: 0, right: 1920, bottom: 1080 },
            mon
        ));
    }

    #[test]
    fn winui_endpoint_sequence_rotates_and_skips_zero_surface_endpoint() {
        assert_eq!(winui_endpoint_sequence(1, 8, 0), vec![1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(winui_endpoint_sequence(2, 8, 1), vec![2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(winui_endpoint_sequence(3, 8, 2), vec![3, 4, 5, 6, 7, 8, 1]);
        assert_eq!(winui_endpoint_sequence(1, 1, 1), vec![1]);
    }
}
