//! Windows File Explorer Deep Customizer controller (`"explorer|..."` inside `explorer.exe`).
//! Uses WinUI 3 `InitializeXamlDiagnosticsEx` + reversible PE IAT hooks inside `explorer.exe`
//! on Windows 11, plus a clean immediate DWM backdrop fallback on Windows 10/11.

use crate::explorer_blur::{CustomAppGlassController, ExplorerBlurController};
use crate::session::windows_build;
use crate::strings::to_wide;
use crate::taskbar::{
    invoke_initialize_xaml_diagnostics_winui_wait_from, is_live_other_runtime, is_policy_block_hr,
    next_tap_seq, resolve_tap_dll_path, TapStatus, MAX_TAP_RETRIES,
};
use litewall_core::explorer::{
    explorer_drive_shape_code, explorer_icon_style_code, explorer_style_code, ExplorerSettings,
};
use litewall_core::Json;
use std::collections::{BTreeMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE};
use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, OpenEventW, SetEvent, EVENT_MODIFY_STATE,
    SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
    PostMessageW,
};

const EXPLORER_TAP_SHARED_MAGIC: u32 = 0x4C57_4558; // 'LWEX'
const EXPLORER_TAP_SHARED_VERSION: u32 = 9;

#[repr(C)]
struct ExplorerTapSharedState {
    magic: u32,
    version: AtomicU32,
    seq: AtomicU32,
    enabled: AtomicU32,
    style: AtomicU32,
    opacity: AtomicU32,
    corner_radius: AtomicU32,
    drive_shape: AtomicU32,
    blur_amount: AtomicU32,
    icon_style: AtomicU32,
    clean_scrollbars: AtomicU32,
    hide_command_dividers: AtomicU32,
    compact_tabs: AtomicU32,
    shutdown: AtomicU32,
    tap_attached: AtomicU32,
    winui_attached: AtomicU32,
    styled_windows: AtomicU32,
    styled_surfaces: AtomicU32,
    applied_seq: AtomicU32,
    last_hr: AtomicI32,
    runtime_pid: AtomicU32,
    vtc_calls: AtomicU32,
    vtc_apply_ok: AtomicU32,
    diag_advise_hr: AtomicI32,
    adaptive_tint_rgb: AtomicU32,
    wallpaper_is_light: AtomicU32,
    reassert_seq: AtomicU32,
    _reserved: [u32; 5],
}
const _: () = assert!(std::mem::size_of::<ExplorerTapSharedState>() == 128);

#[derive(Clone, PartialEq, Eq)]
struct ExplorerCfgParams {
    enabled: bool,
    style: u32,
    opacity: u32,
    corner_radius: u32,
    drive_shape: u32,
    blur_amount: u32,
    icon_style: u32,
    clean_scrollbars: bool,
    hide_command_dividers: bool,
    compact_tabs: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
}

impl ExplorerCfgParams {
    fn from_settings(s: &ExplorerSettings, adaptive_tint_rgb: u32, wallpaper_is_light: bool) -> Self {
        Self {
            enabled: s.enabled,
            style: explorer_style_code(&s.style),
            opacity: u32::from(s.opacity.min(100)),
            corner_radius: u32::from(s.corner_radius.min(20)),
            drive_shape: explorer_drive_shape_code(&s.drive_shape),
            blur_amount: u32::from(s.blur_amount.min(40)),
            icon_style: explorer_icon_style_code(&s.icon_style),
            clean_scrollbars: s.clean_scrollbars,
            hide_command_dividers: s.hide_command_dividers,
            compact_tabs: s.compact_tabs,
            adaptive_tint_rgb: adaptive_tint_rgb & 0x00FF_FFFF,
            wallpaper_is_light,
        }
    }
}

fn signal_legacy_explorer_tap_shutdown(host_pid: u32) {
    for legacy_ver in 1u32..EXPLORER_TAP_SHARED_VERSION {
        let map_name = format!(r"Local\LiteWallExplorerTap-v{legacy_ver}-{host_pid}");
        let evt_name = format!(r"Local\LiteWallExplorerTapEvt-v{legacy_ver}-{host_pid}");
        let mw = to_wide(&map_name);
        let ew = to_wide(&evt_name);
        let Ok(handle) =
            (unsafe { OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(mw.as_ptr())) })
        else {
            continue;
        };
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, 128) };
        if !view.Value.is_null() {
            unsafe {
                let magic = *(view.Value as *const u32);
                let ver = (*((view.Value as *const u8).add(4) as *const AtomicU32))
                    .load(Ordering::Acquire);
                if magic == EXPLORER_TAP_SHARED_MAGIC && ver == legacy_ver {
                    // ExplorerTapSharedState::shutdown sits at exact byte offset 52 in v1..v3.
                    let shutdown =
                        &*((view.Value as *const u8).add(52) as *const AtomicU32);
                    let seq = &*((view.Value as *const u8).add(8) as *const AtomicU32);
                    shutdown.store(1, Ordering::Release);
                    seq.fetch_add(1, Ordering::AcqRel);
                }
                let _ = UnmapViewOfFile(view);
            }
        }
        unsafe {
            let _ = CloseHandle(handle);
            if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(ew.as_ptr())) {
                let _ = SetEvent(ev);
                let _ = CloseHandle(ev);
            }
        }
    }
}

fn find_open_cabinet_windows() -> Vec<HWND> {
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows::core::BOOL {
        let out = &mut *(lp.0 as *mut Vec<HWND>);
        if IsWindowVisible(hwnd).as_bool() {
            let mut buf = [0u16; 64];
            let n = GetClassNameW(hwnd, &mut buf);
            if n > 0 && String::from_utf16_lossy(&buf[..n as usize]).eq_ignore_ascii_case("CabinetWClass")
            {
                out.push(hwnd);
            }
        }
        true.into()
    }
    let mut out = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM((&mut out as *mut Vec<HWND>) as isize));
    }
    out
}

fn shell_explorer_pid() -> u32 {
    let mut pid = 0u32;
    unsafe {
        if let Ok(tray) = FindWindowW(windows::core::w!("Shell_TrayWnd"), None) {
            if !tray.0.is_null() {
                GetWindowThreadProcessId(tray, Some(&mut pid));
            }
        }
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

fn should_retire_bridge(
    pid: u32,
    shell_pid: u32,
    has_cabinet: bool,
    empty_elapsed_ms: u64,
) -> bool {
    pid != 0 && pid != shell_pid && !has_cabinet && empty_elapsed_ms >= 2000
}

fn find_open_cabinet_pids() -> Vec<u32> {
    let mut pids = Vec::new();
    for hwnd in find_open_cabinet_windows() {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid != 0 && !pids.contains(&pid) {
            pids.push(pid);
        }
    }
    pids
}

fn aggregate_bridge_statuses(
    statuses: &[(TapStatus, u32, u32, bool, i32)],
    fallback_windows: u32,
) -> (TapStatus, u32, u32, bool, i32) {
    if statuses.is_empty() {
        return (TapStatus::Disabled, fallback_windows, 0, false, 0);
    }
    let mut any_attached = false;
    let mut any_pending = false;
    let mut any_policy = false;
    let mut any_missing = false;
    let mut first_fail: Option<i32> = None;
    let mut total_wnds = 0u32;
    let mut total_surfs = 0u32;
    let mut any_winui = false;
    let mut first_hr = 0i32;
    for &(st, w, s, winui, hr) in statuses {
        match st {
            TapStatus::Attached => any_attached = true,
            TapStatus::Pending => any_pending = true,
            TapStatus::PolicyBlocked => any_policy = true,
            TapStatus::DllMissing => any_missing = true,
            TapStatus::Failed(code) if first_fail.is_none() => {
                first_fail = Some(code);
            }
            _ => {}
        }
        total_wnds = total_wnds.saturating_add(w);
        total_surfs = total_surfs.saturating_add(s);
        any_winui |= winui;
        if first_hr == 0 && hr != 0 {
            first_hr = hr;
        }
    }
    let st = if any_attached {
        TapStatus::Attached
    } else if any_pending {
        TapStatus::Pending
    } else if any_missing {
        TapStatus::DllMissing
    } else if any_policy {
        TapStatus::PolicyBlocked
    } else if let Some(code) = first_fail {
        TapStatus::Failed(code)
    } else {
        TapStatus::Disabled
    };
    (st, total_wnds.max(fallback_windows), total_surfs, any_winui, first_hr)
}

pub(crate) fn explorer_attach_retry_delay_ms(retry_count: u32) -> u64 {
    if retry_count <= 3 {
        150
    } else {
        500
    }
}

pub(crate) fn explorer_external_dwm_dark_mode(wallpaper_is_light: bool, opacity: u8) -> i32 {
    i32::from(!(wallpaper_is_light && opacity < 70))
}

pub(crate) fn next_winui_endpoint(current: u32, max_endpoints: u32) -> u32 {
    (current % max_endpoints.max(1)) + 1
}

fn apply_external_dwm_fallback_for_list(
    wnds: &[HWND],
    s: &ExplorerSettings,
    restore: bool,
    win10_blur_fallback: bool,
    wallpaper_is_light: bool,
) -> u32 {
    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        color: u32,
        anim: u32,
    }
    #[repr(C)]
    struct WcaData {
        attr: u32,
        ptr: *mut c_void,
        len: usize,
    }
    #[repr(C)]
    struct DwmBlurBehind {
        dw_flags: u32,
        f_enable: i32,
        h_rgn_blur: isize,
        f_transition_on_maximized: i32,
    }
    type Swca = unsafe extern "system" fn(HWND, *mut WcaData) -> i32;
    type DwmBlurFn = unsafe extern "system" fn(HWND, *const DwmBlurBehind) -> HRESULT;

    let swca_fn: Option<Swca> = unsafe {
        GetModuleHandleW(windows::core::w!("user32.dll"))
            .ok()
            .and_then(|m| GetProcAddress(m, PCSTR(c"SetWindowCompositionAttribute".as_ptr().cast())))
            .map(|p| std::mem::transmute(p))
    };
    let blur_fn: Option<DwmBlurFn> = unsafe {
        GetModuleHandleW(windows::core::w!("dwmapi.dll"))
            .ok()
            .and_then(|m| GetProcAddress(m, PCSTR(c"DwmEnableBlurBehindWindow".as_ptr().cast())))
            .map(|p| std::mem::transmute(p))
    };

    let mut count = 0u32;
    for &hwnd in wnds {
        unsafe {
            if let Some(swca) = swca_fn {
                let mut pol = AccentPolicy {
                    state: 0,
                    flags: 0,
                    color: 0,
                    anim: 0,
                };
                let mut data = WcaData {
                    attr: 19,
                    ptr: (&mut pol as *mut AccentPolicy).cast(),
                    len: std::mem::size_of::<AccentPolicy>(),
                };
                let _ = swca(hwnd, &mut data);
            }
            if restore || !s.enabled {
                if let Some(f) = blur_fn {
                    let bb = DwmBlurBehind {
                        dw_flags: 1,
                        f_enable: 0,
                        h_rgn_blur: 0,
                        f_transition_on_maximized: 0,
                    };
                    let _ = f(hwnd, &bb);
                }
                let zero = MARGINS {
                    cxLeftWidth: 0,
                    cxRightWidth: 0,
                    cyTopHeight: 0,
                    cyBottomHeight: 0,
                };
                let _ = DwmExtendFrameIntoClientArea(hwnd, &zero);
                let bt: i32 = 0; // DWMSBT_AUTO
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(38),
                    (&bt as *const i32).cast(),
                    4,
                );
                let def_border: u32 = 0xFFFF_FFFF; // DWMWA_COLOR_DEFAULT
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(34),
                    (&def_border as *const u32).cast(),
                    4,
                );
                let sys_dark: i32 = i32::from(!crate::taskbar::read_system_uses_light_theme());
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(20),
                    (&sys_dark as *const i32).cast(),
                    4,
                );
            } else {
                let full = MARGINS {
                    cxLeftWidth: -1,
                    cxRightWidth: -1,
                    cyTopHeight: -1,
                    cyBottomHeight: -1,
                };
                let _ = DwmExtendFrameIntoClientArea(hwnd, &full);
                let cp: i32 = if s.corner_radius <= 3 { 1 } else { 2 };
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(33),
                    (&cp as *const i32).cast(),
                    4,
                );
                let dark_mode: i32 = explorer_external_dwm_dark_mode(wallpaper_is_light, s.opacity);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(20),
                    (&dark_mode as *const i32).cast(),
                    4,
                );
                let border_abgr: u32 = if dark_mode == 0 {
                    0x00C4_C0BC
                } else {
                    0x004A_4642
                };
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(34),
                    (&border_abgr as *const u32).cast(),
                    4,
                );
                if win10_blur_fallback && s.blur_amount > 0 {
                    if let Some(f) = blur_fn {
                        let bb = DwmBlurBehind {
                            dw_flags: 1,
                            f_enable: 0,
                            h_rgn_blur: 0,
                            f_transition_on_maximized: 0,
                        };
                        let _ = f(hwnd, &bb);
                    }
                    let bt: i32 = 3; // DWMSBT_TRANSIENTWINDOW fallback when HostBackdrop is unavailable.
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWINDOWATTRIBUTE(38),
                        (&bt as *const i32).cast(),
                        4,
                    );
                } else {
                    let bt: i32 = 1; // DWMSBT_NONE + DwmEnableBlurBehindWindow for pure Crystal transparency.
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWINDOWATTRIBUTE(38),
                        (&bt as *const i32).cast(),
                        4,
                    );
                    if let Some(f) = blur_fn {
                        let bb = DwmBlurBehind {
                            dw_flags: 1,
                            f_enable: 1,
                            h_rgn_blur: 0,
                            f_transition_on_maximized: 0,
                        };
                        let _ = f(hwnd, &bb);
                    }
                }
                let _ = windows_build();
            }
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
            );
            count += 1;
        }
    }
    count
}

fn apply_external_dwm_fallback(
    s: &ExplorerSettings,
    restore: bool,
    win10_blur_fallback: bool,
    wallpaper_is_light: bool,
) -> u32 {
    let wnds = find_open_cabinet_windows();
    apply_external_dwm_fallback_for_list(
        &wnds,
        s,
        restore,
        win10_blur_fallback,
        wallpaper_is_light,
    )
}

struct ExplorerPidBridge {
    map_handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    config_event: HANDLE,
    map_name: String,
    event_name: String,
    host_pid: u32,
    init_result: Arc<Mutex<Option<(HRESULT, Instant)>>>,
    init_in_flight: bool,
    init_active: Arc<AtomicBool>,
    dll_missing: bool,
    retry_count: u32,
    next_retry_at: Option<Instant>,
    last_retry_at: Option<Instant>,
    empty_since: Option<Instant>,
    attached_at: Option<Instant>,
    reprobe_count: u32,
    start_endpoint: u32,
    has_open_cabinet: bool,
    last_zero_surf_endpoint: u32,
    seq: u32,
    last_pushed: Option<ExplorerCfgParams>,
}

impl ExplorerPidBridge {
    fn new(host_pid: u32) -> Self {
        Self {
            map_handle: HANDLE::default(),
            view: MEMORY_MAPPED_VIEW_ADDRESS::default(),
            config_event: HANDLE::default(),
            map_name: String::new(),
            event_name: String::new(),
            host_pid,
            init_result: Arc::new(Mutex::new(None)),
            init_in_flight: false,
            init_active: Arc::new(AtomicBool::new(false)),
            dll_missing: false,
            retry_count: 0,
            next_retry_at: None,
            last_retry_at: None,
            empty_since: None,
            attached_at: None,
            reprobe_count: 0,
            start_endpoint: 1,
            has_open_cabinet: false,
            last_zero_surf_endpoint: 0,
            seq: 1,
            last_pushed: None,
        }
    }

    fn reset_retries(&mut self) {
        self.retry_count = 0;
        self.next_retry_at = None;
        self.last_retry_at = None;
        self.attached_at = None;
        self.reprobe_count = 0;
        self.start_endpoint = 1;
        self.last_zero_surf_endpoint = 0;
        if !self.init_active.load(Ordering::Acquire) {
            self.init_in_flight = false;
            *self.init_result.lock().unwrap() = None;
        }
    }

    fn shared(&self) -> Option<&ExplorerTapSharedState> {
        if self.view.Value.is_null() {
            return None;
        }
        let s = unsafe { &*(self.view.Value as *const ExplorerTapSharedState) };
        if s.magic == EXPLORER_TAP_SHARED_MAGIC
            && s.version.load(Ordering::Acquire) == EXPLORER_TAP_SHARED_VERSION
        {
            Some(s)
        } else {
            None
        }
    }

    fn ensure_mapping(&mut self) -> Option<(String, String, u32)> {
        let host_pid = self.host_pid;
        let rt_pid = unsafe { GetCurrentProcessId() };
        if !self.view.Value.is_null() && !self.config_event.0.is_null() {
            return Some((self.map_name.clone(), self.event_name.clone(), rt_pid));
        }
        self.cleanup_ipc();
        signal_legacy_explorer_tap_shutdown(host_pid);
        let sddl_wide = crate::ipc::local_identity().ok().map(|id| id.sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let sa_ok = sddl_wide.as_ref().is_some_and(|sddl| unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                1,
                &mut sd,
                None,
            )
            .is_ok()
        });
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        };
        let sa_ptr = if sa_ok { Some(&sa as *const _) } else { None };
        let map_name =
            format!(r"Local\LiteWallExplorerTap-v{EXPLORER_TAP_SHARED_VERSION}-{host_pid}");
        let event_name =
            format!(r"Local\LiteWallExplorerTapEvt-v{EXPLORER_TAP_SHARED_VERSION}-{host_pid}");
        let mw = to_wide(&map_name);
        let ew = to_wide(&event_name);
        let existing =
            unsafe { OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(mw.as_ptr())).ok() };
        let handle = if let Some(h) = existing {
            h
        } else {
            unsafe {
                match CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    sa_ptr,
                    PAGE_READWRITE,
                    0,
                    128,
                    PCWSTR(mw.as_ptr()),
                ) {
                    Ok(h) => h,
                    Err(_) => {
                        if !sd.0.is_null() {
                            let _ = windows::Win32::Foundation::LocalFree(Some(
                                windows::Win32::Foundation::HLOCAL(sd.0),
                            ));
                        }
                        return None;
                    }
                }
            }
        };
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, 128) };
        if view.Value.is_null() {
            unsafe {
                let _ = CloseHandle(handle);
                if !sd.0.is_null() {
                    let _ = windows::Win32::Foundation::LocalFree(Some(
                        windows::Win32::Foundation::HLOCAL(sd.0),
                    ));
                }
            }
            return None;
        }
        let s = unsafe { &mut *(view.Value as *mut ExplorerTapSharedState) };
        let other_pid = s.runtime_pid.load(Ordering::Acquire);
        if s.magic != EXPLORER_TAP_SHARED_MAGIC
            || s.version.load(Ordering::Acquire) != EXPLORER_TAP_SHARED_VERSION
        {
            unsafe {
                std::ptr::write_bytes(view.Value as *mut u8, 0, 128);
            }
            s.magic = EXPLORER_TAP_SHARED_MAGIC;
            s.version
                .store(EXPLORER_TAP_SHARED_VERSION, Ordering::Release);
            s.runtime_pid.store(rt_pid, Ordering::Release);
        } else if other_pid == 0 || other_pid == rt_pid || !is_live_other_runtime(other_pid) {
            s.runtime_pid.store(rt_pid, Ordering::Release);
        }
        let ev = unsafe {
            OpenEventW(
                EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                false,
                PCWSTR(ew.as_ptr()),
            )
            .ok()
            .or_else(|| CreateEventW(sa_ptr, false, false, PCWSTR(ew.as_ptr())).ok())
        };
        if !sd.0.is_null() {
            unsafe {
                let _ = windows::Win32::Foundation::LocalFree(Some(
                    windows::Win32::Foundation::HLOCAL(sd.0),
                ));
            }
        }
        let Some(ev) = ev else {
            unsafe {
                let _ = UnmapViewOfFile(view);
                let _ = CloseHandle(handle);
            }
            return None;
        };
        self.seq = self.seq.max(s.seq.load(Ordering::Acquire));
        self.map_handle = handle;
        self.view = view;
        self.config_event = ev;
        self.map_name = map_name.clone();
        self.event_name = event_name.clone();
        Some((map_name, event_name, rt_pid))
    }

    fn write_cfg(&mut self, cfg: &ExplorerCfgParams, rt_pid: u32, force: bool) {
        let prev_seq = self.seq;
        let Some(s) = self.shared() else {
            return;
        };
        if !force
            && self.last_pushed.as_ref() == Some(cfg)
            && s.enabled.load(Ordering::Acquire) == u32::from(cfg.enabled)
        {
            return;
        }
        let next_seq = next_tap_seq(prev_seq, s.seq.load(Ordering::Acquire));
        s.runtime_pid.store(rt_pid, Ordering::Release);
        s.enabled.store(u32::from(cfg.enabled), Ordering::Release);
        s.style.store(cfg.style, Ordering::Release);
        s.opacity.store(cfg.opacity, Ordering::Release);
        s.corner_radius.store(cfg.corner_radius, Ordering::Release);
        s.drive_shape.store(cfg.drive_shape, Ordering::Release);
        s.blur_amount.store(cfg.blur_amount, Ordering::Release);
        s.icon_style.store(cfg.icon_style, Ordering::Release);
        s.clean_scrollbars
            .store(u32::from(cfg.clean_scrollbars), Ordering::Release);
        s.hide_command_dividers
            .store(u32::from(cfg.hide_command_dividers), Ordering::Release);
        s.compact_tabs
            .store(u32::from(cfg.compact_tabs), Ordering::Release);
        s.adaptive_tint_rgb
            .store(cfg.adaptive_tint_rgb, Ordering::Release);
        s.wallpaper_is_light
            .store(u32::from(cfg.wallpaper_is_light), Ordering::Release);
        s.shutdown.store(0, Ordering::Release);
        s.seq.store(next_seq, Ordering::Release);
        self.seq = next_seq;
        if !self.config_event.0.is_null() {
            unsafe {
                let _ = SetEvent(self.config_event);
            }
        }
        self.last_pushed = Some(cfg.clone());
    }

    fn pulse_reassert(&mut self) {
        let Some(s) = self.shared() else {
            return;
        };
        if s.tap_attached.load(Ordering::Acquire) == 0 {
            return;
        }
        s.reassert_seq.fetch_add(1, Ordering::AcqRel);
        if !self.config_event.0.is_null() {
            unsafe {
                let _ = SetEvent(self.config_event);
            }
        }
    }

    fn apply_cfg(&mut self, cfg: &ExplorerCfgParams, force_write: bool, notify: (isize, u32)) {
        let Some((map_name, event_name, rt_pid)) = self.ensure_mapping() else {
            return;
        };
        self.write_cfg(cfg, rt_pid, force_write);
        let attached = self
            .shared()
            .is_some_and(|st| st.tap_attached.load(Ordering::Acquire) != 0);
        if attached {
            let surfs = self
                .shared()
                .map_or(0, |st| st.styled_surfaces.load(Ordering::Acquire));
            if surfs > 0 {
                self.last_zero_surf_endpoint = 0;
                self.attached_at = None;
                self.reprobe_count = 0;
                self.init_in_flight = false;
                self.retry_count = 0;
                self.next_retry_at = None;
                return;
            }
            if !self.has_open_cabinet {
                return;
            }
            if force_write {
                self.reprobe_count = 0;
                self.attached_at = None;
            }
            if self.reprobe_count >= 6 || self.init_active.load(Ordering::Acquire) {
                return;
            }
            let first_att = *self.attached_at.get_or_insert_with(Instant::now);
            if first_att.elapsed() < Duration::from_millis(350) {
                return;
            }
            let Some(dll_path) = resolve_tap_dll_path() else {
                self.dll_missing = true;
                return;
            };
            self.dll_missing = false;
            self.last_zero_surf_endpoint = self.start_endpoint;
            self.start_endpoint = next_winui_endpoint(self.start_endpoint, 8);
            self.reprobe_count += 1;
            self.attached_at = None;
            self.init_active.store(true, Ordering::Release);
            *self.init_result.lock().unwrap() = None;
            let res_slot = Arc::clone(&self.init_result);
            let active_flag = Arc::clone(&self.init_active);
            let host_pid = self.host_pid;
            let start_ep = self.start_endpoint;
            let skip_ep = self.last_zero_surf_endpoint;
            let init_data = format!("explorer|{map_name}|{event_name}");
            let _ = std::thread::Builder::new()
                .name("litewall-explorer-tap-reprobe".into())
                .spawn(move || {
                    let hr = invoke_initialize_xaml_diagnostics_winui_wait_from(
                        host_pid,
                        &dll_path,
                        &init_data,
                        start_ep,
                        8,
                        800,
                        skip_ep,
                    );
                    *res_slot.lock().unwrap() = Some((hr, Instant::now()));
                    active_flag.store(false, Ordering::Release);
                    if notify.0 != 0 && notify.1 != 0 {
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(notify.0 as *mut c_void)),
                                notify.1,
                                WPARAM(1),
                                LPARAM(0),
                            );
                        }
                    }
                });
            return;
        }
        self.attached_at = None;
        if self.init_in_flight {
            if let Some((hr, done_at)) = *self.init_result.lock().unwrap() {
                self.init_in_flight = false;
                if !is_policy_block_hr(hr) && hr.is_err() && self.retry_count < MAX_TAP_RETRIES {
                    self.next_retry_at =
                        Some(done_at + Duration::from_millis(explorer_attach_retry_delay_ms(self.retry_count)));
                } else {
                    self.next_retry_at = None;
                }
            } else {
                return;
            }
        }
        if self.next_retry_at.is_some_and(|t| Instant::now() < t) {
            return;
        }
        if self.retry_count >= MAX_TAP_RETRIES {
            if self
                .last_retry_at
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(10))
                && !self.init_active.load(Ordering::Acquire)
            {
                self.retry_count = MAX_TAP_RETRIES.saturating_sub(1);
            } else {
                return;
            }
        }
        if self.init_active.load(Ordering::Acquire) {
            return;
        }
        let Some(dll_path) = resolve_tap_dll_path() else {
            self.dll_missing = true;
            return;
        };
        self.dll_missing = false;
        self.retry_count += 1;
        self.last_retry_at = Some(Instant::now());
        self.init_in_flight = true;
        self.init_active.store(true, Ordering::Release);
        *self.init_result.lock().unwrap() = None;
        let res_slot = Arc::clone(&self.init_result);
        let active_flag = Arc::clone(&self.init_active);
        let host_pid = self.host_pid;
        let init_data = format!("explorer|{map_name}|{event_name}");
        let start_ep = self.start_endpoint;
        let _ = std::thread::Builder::new()
            .name("litewall-explorer-tap".into())
            .spawn(move || {
                let hr = invoke_initialize_xaml_diagnostics_winui_wait_from(
                    host_pid,
                    &dll_path,
                    &init_data,
                    start_ep,
                    8,
                    1_500,
                    0,
                );
                *res_slot.lock().unwrap() = Some((hr, Instant::now()));
                active_flag.store(false, Ordering::Release);
                if notify.0 != 0 && notify.1 != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(notify.0 as *mut c_void)),
                            notify.1,
                            WPARAM(1),
                            LPARAM(0),
                        );
                    }
                }
            });
    }

    fn signal_shutdown(&mut self) {
        let prev_seq = self.seq;
        let Some(s) = self.shared() else {
            return;
        };
        let next_seq = next_tap_seq(prev_seq, s.seq.load(Ordering::Acquire));
        s.enabled.store(0, Ordering::Release);
        s.shutdown.store(1, Ordering::Release);
        s.seq.store(next_seq, Ordering::Release);
        self.seq = next_seq;
        if !self.config_event.0.is_null() {
            unsafe {
                let _ = SetEvent(self.config_event);
            }
        }
    }

    fn restore(&mut self) {
        if !self.view.Value.is_null() {
            let rt_pid = unsafe { GetCurrentProcessId() };
            let off = ExplorerCfgParams {
                enabled: false,
                style: 0,
                opacity: 0,
                corner_radius: 0,
                drive_shape: 0,
                blur_amount: 0,
                icon_style: 0,
                clean_scrollbars: false,
                hide_command_dividers: false,
                compact_tabs: false,
                adaptive_tint_rgb: 0,
                wallpaper_is_light: false,
            };
            self.write_cfg(&off, rt_pid, true);
        }
    }

    fn cleanup_ipc(&mut self) {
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
        if !self.config_event.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.config_event);
            }
            self.config_event = HANDLE::default();
        }
        self.last_pushed = None;
    }

    fn status(&self) -> (TapStatus, u32, u32, bool, i32) {
        if self.dll_missing {
            return (TapStatus::DllMissing, 0, 0, false, 0);
        }
        let Some(s) = self.shared() else {
            return (TapStatus::Disabled, 0, 0, false, 0);
        };
        let attached = s.tap_attached.load(Ordering::Acquire) != 0;
        let winui = s.winui_attached.load(Ordering::Acquire) != 0;
        let wnds = s.styled_windows.load(Ordering::Acquire);
        let surfs = s.styled_surfaces.load(Ordering::Acquire);
        let mut last_hr = s.last_hr.load(Ordering::Acquire);
        let init_res = *self.init_result.lock().unwrap();
        if !attached && last_hr == 0 {
            if let Some((hr, _)) = init_res {
                if hr.is_err() {
                    last_hr = hr.0;
                }
            }
        }
        let st = if attached {
            TapStatus::Attached
        } else if let Some((hr, _)) = init_res {
            if is_policy_block_hr(hr) {
                TapStatus::PolicyBlocked
            } else if hr.is_err() {
                TapStatus::Failed(hr.0)
            } else {
                TapStatus::Pending
            }
        } else {
            TapStatus::Pending
        };
        (st, wnds, surfs, winui, last_hr)
    }
}

impl Drop for ExplorerPidBridge {
    fn drop(&mut self) {
        self.restore();
        self.cleanup_ipc();
    }
}

pub struct ExplorerController {
    bridges: BTreeMap<u32, ExplorerPidBridge>,
    styled_cabinets: HashSet<isize>,
    last_reassert_at: Option<Instant>,
    last_blur_nudge_at: Option<Instant>,
    last_custom_glass_at: Option<Instant>,
    blur: ExplorerBlurController,
    custom_glass: CustomAppGlassController,
    notify_hwnd: AtomicIsize,
    notify_msg: AtomicU32,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    enabled: bool,
    blur_amount: u8,
    drive_shape: String,
    icon_style: String,
    fallback_windows: u32,
}

impl Default for ExplorerController {
    fn default() -> Self {
        Self::new()
    }
}

impl ExplorerController {
    pub fn new() -> Self {
        Self {
            bridges: BTreeMap::new(),
            styled_cabinets: HashSet::new(),
            last_reassert_at: None,
            last_blur_nudge_at: None,
            last_custom_glass_at: None,
            blur: ExplorerBlurController::new(),
            custom_glass: CustomAppGlassController::new(),
            notify_hwnd: AtomicIsize::new(0),
            notify_msg: AtomicU32::new(0),
            adaptive_tint_rgb: 0,
            wallpaper_is_light: false,
            enabled: false,
            blur_amount: 16,
            drive_shape: "segmented".into(),
            icon_style: "pill".into(),
            fallback_windows: 0,
        }
    }

    pub fn set_cabinet_notify(&self, hwnd: HWND, msg: u32) {
        self.notify_hwnd.store(hwnd.0 as isize, Ordering::Release);
        self.notify_msg.store(msg, Ordering::Release);
        self.blur.set_cabinet_notify(hwnd, msg);
    }

    pub fn has_pending_attach(&self) -> bool {
        self.enabled
            && self.bridges.values().any(|b| {
                !b.dll_missing
                    && ((b.status().0 != TapStatus::Attached
                        && (b.init_in_flight || b.next_retry_at.is_some()))
                        || (b.status().0 == TapStatus::Attached
                            && b.status().2 == 0
                            && b.has_open_cabinet
                            && b.reprobe_count < 6))
            })
    }

    pub fn has_unattached_or_new_cabinets(&self) -> bool {
        if !self.enabled {
            return false;
        }
        let open_wnds = find_open_cabinet_windows();
        let mut open_pids: HashSet<u32> = HashSet::new();
        for hwnd in open_wnds {
            if !self.styled_cabinets.contains(&(hwnd.0 as isize)) {
                return true;
            }
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
            }
            if pid == 0 {
                continue;
            }
            open_pids.insert(pid);
            let attached = self
                .bridges
                .get(&pid)
                .is_some_and(|b| b.status().0 == TapStatus::Attached);
            if !attached {
                return true;
            }
        }
        let shell_pid = shell_explorer_pid();
        self.bridges
            .keys()
            .any(|&pid| pid != shell_pid && !open_pids.contains(&pid))
    }

    pub fn pulse_reassert(&mut self) {
        if !self.enabled {
            return;
        }
        if self
            .last_reassert_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(80))
        {
            return;
        }
        self.last_reassert_at = Some(Instant::now());
        for bridge in self.bridges.values_mut() {
            bridge.pulse_reassert();
        }
    }

    pub fn set_adaptive_tint(&mut self, rgb: u32, is_light: bool) {
        self.adaptive_tint_rgb = rgb & 0x00FF_FFFF;
        self.wallpaper_is_light = is_light;
    }

    pub fn reset_retries(&mut self) {
        for bridge in self.bridges.values_mut() {
            bridge.reset_retries();
        }
    }

    pub fn tick_custom_glass(&mut self, rules: &[litewall_core::explorer::CustomGlassAppRule]) {
        self.last_custom_glass_at = Some(Instant::now());
        self.custom_glass.sync(rules, self.wallpaper_is_light);
    }

    pub fn tick_custom_glass_throttled(
        &mut self,
        rules: &[litewall_core::explorer::CustomGlassAppRule],
        force: bool,
    ) -> Option<Instant> {
        if rules.is_empty() {
            return None;
        }
        const IV: Duration = Duration::from_millis(8000);
        let now = Instant::now();
        let due = force
            || self
                .last_custom_glass_at
                .is_none_or(|t| now.saturating_duration_since(t) >= IV);
        if due {
            self.last_custom_glass_at = Some(now);
            self.custom_glass.sync(rules, self.wallpaper_is_light);
        }
        Some(self.last_custom_glass_at.unwrap_or(now) + IV)
    }

    pub fn apply(&mut self, s: &ExplorerSettings) {
        self.enabled = s.enabled;
        self.blur_amount = s.blur_amount.min(40);
        self.drive_shape = s.drive_shape.clone();
        self.icon_style = s.icon_style.clone();
        // Per-app glass rules (#95) work independently of File Explorer Crystal glass.
        self.custom_glass
            .sync(&s.custom_glass_apps, self.wallpaper_is_light);
        if !s.enabled {
            self.restore_explorer_only();
            return;
        }
        // Sync GPU GaussianBlur + caption-button contrast pill behind each visible CabinetWClass.
        self.blur.sync(
            s.enabled,
            s.blur_amount,
            s.corner_radius,
            self.wallpaper_is_light,
            s.opacity,
        );
        let win10_blur_fallback = s.blur_amount > 0 && self.blur.is_host_backdrop_unsupported();

        // Drop bridges for exited Explorer processes without writing to dead handles.
        let dead_pids: Vec<u32> = self
            .bridges
            .keys()
            .copied()
            .filter(|&pid| !crate::shell_panels::is_pid_alive(pid))
            .collect();
        for pid in dead_pids {
            if let Some(mut old) = self.bridges.remove(&pid) {
                old.cleanup_ipc();
            }
        }
        let open_wnds = find_open_cabinet_windows();
        let need_blur_nudge = s.blur_amount > 0
            && !open_wnds.is_empty()
            && self.blur.active_backdrops() < open_wnds.len() as u32
            && self
                .last_blur_nudge_at
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(200));
        if need_blur_nudge {
            self.last_blur_nudge_at = Some(Instant::now());
            self.blur.nudge_sync();
        }
        self.styled_cabinets
            .retain(|&raw| raw != 0 && unsafe { IsWindow(Some(HWND(raw as *mut c_void))).as_bool() });
        let new_wnds: Vec<HWND> = open_wnds
            .iter()
            .copied()
            .filter(|h| !self.styled_cabinets.contains(&(h.0 as isize)))
            .collect();
        let mut pids_with_new_wnd: HashSet<u32> = HashSet::new();
        for &h in &new_wnds {
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(h, Some(&mut pid));
            }
            if pid != 0 {
                pids_with_new_wnd.insert(pid);
            }
        }
        if windows_build() < 22000 || !s.win11_xaml_tap {
            self.fallback_windows = apply_external_dwm_fallback_for_list(
                &open_wnds,
                s,
                false,
                win10_blur_fallback,
                self.wallpaper_is_light,
            );
            for h in open_wnds {
                self.styled_cabinets.insert(h.0 as isize);
            }
            return;
        }
        let cfg =
            ExplorerCfgParams::from_settings(s, self.adaptive_tint_rgb, self.wallpaper_is_light);
        // Apply immediate Crystal DWM backdrop while WinUI 3 TAP attaches to every CabinetWClass PID.
        let targets_for_dwm = if new_wnds.is_empty() && !open_wnds.is_empty() {
            open_wnds.as_slice()
        } else {
            new_wnds.as_slice()
        };
        let _ = apply_external_dwm_fallback_for_list(
            targets_for_dwm,
            s,
            false,
            win10_blur_fallback,
            self.wallpaper_is_light,
        );
        self.fallback_windows = open_wnds.len() as u32;
        let open_pids = find_open_cabinet_pids();
        let shell_pid = shell_explorer_pid();
        let now = Instant::now();
        let mut stale_pids = Vec::new();
        for (&pid, bridge) in self.bridges.iter_mut() {
            let has_cabinet = open_pids.contains(&pid);
            if has_cabinet || pid == shell_pid {
                bridge.empty_since = None;
            } else {
                let empty_at = *bridge.empty_since.get_or_insert(now);
                let elapsed_ms = now.saturating_duration_since(empty_at).as_millis() as u64;
                if should_retire_bridge(pid, shell_pid, false, elapsed_ms) {
                    stale_pids.push(pid);
                }
            }
        }
        for pid in stale_pids {
            if let Some(mut old) = self.bridges.remove(&pid) {
                old.signal_shutdown();
                old.cleanup_ipc();
            }
        }
        for pid in &open_pids {
            self.bridges
                .entry(*pid)
                .or_insert_with(|| ExplorerPidBridge::new(*pid));
        }
        let notify = (
            self.notify_hwnd.load(Ordering::Acquire),
            self.notify_msg.load(Ordering::Acquire),
        );
        for (&pid, bridge) in self.bridges.iter_mut() {
            bridge.has_open_cabinet = open_pids.contains(&pid);
            let force_write = pids_with_new_wnd.contains(&pid);
            bridge.apply_cfg(&cfg, force_write, notify);
        }
        for h in open_wnds {
            self.styled_cabinets.insert(h.0 as isize);
        }
    }

    fn restore_explorer_only(&mut self) {
        self.enabled = false;
        self.styled_cabinets.clear();
        self.blur.restore();
        for bridge in self.bridges.values_mut() {
            bridge.restore();
        }
        let _ = apply_external_dwm_fallback(
            &ExplorerSettings::default(),
            true,
            false,
            self.wallpaper_is_light,
        );
        self.fallback_windows = 0;
    }

    pub fn restore(&mut self) {
        self.custom_glass.restore();
        self.restore_explorer_only();
    }

    pub fn status(&self) -> (TapStatus, u32, u32, bool, i32) {
        if windows_build() < 22000 {
            return (TapStatus::NotNeeded, self.fallback_windows, 0, false, 0);
        }
        let open_count = find_open_cabinet_windows().len() as u32;
        let statuses: Vec<_> = self
            .bridges
            .iter()
            .filter(|(&pid, _)| crate::shell_panels::is_pid_alive(pid))
            .map(|(_, b)| b.status())
            .collect();
        let (st, wnds, surfs, winui, hr) =
            aggregate_bridge_statuses(&statuses, open_count);
        (st, wnds.min(open_count), surfs, winui, hr)
    }

    pub fn status_signature(&self) -> (bool, TapStatus, u32, u32) {
        let (st, w, s, _, _) = self.status();
        (self.enabled, st, w, s)
    }

    pub fn status_json(&self) -> Json {
        let (st, wnds, surfs, winui, last_hr) = self.status();
        let blur_backdrops = self.blur.active_backdrops();
        let mut obj = Json::object();
        obj.set("enabled", self.enabled)
            .set("style", "clear")
            .set("blur_amount", f64::from(self.blur_amount))
            .set("blur_backdrops", f64::from(blur_backdrops))
            .set("drive_shape", self.drive_shape.clone())
            .set("icon_style", self.icon_style.clone())
            .set("tap_status", st.as_str())
            .set("winui_attached", winui)
            .set("styled_windows", f64::from(wnds))
            .set("styled_surfaces", f64::from(surfs))
            .set("bridge_count", f64::from(self.bridges.len() as u32))
            .set("last_hr", f64::from(last_hr));
        let note = if !self.enabled {
            "Off".to_string()
        } else if st == TapStatus::Attached {
            if self.blur_amount == 0 {
                format!("Active · Crystal · Clear ({blur_backdrops}) · {wnds} win · {surfs} XAML")
            } else {
                format!(
                    "Active · Crystal · Blur {}px ({blur_backdrops}) · {wnds} win · {surfs} XAML",
                    self.blur_amount
                )
            }
        } else if st == TapStatus::Disabled {
            "Ready (open File Explorer to attach Crystal glass + blur)".to_string()
        } else {
            format!("{} · {wnds} win", st.as_str())
        };
        obj.set("status_note", note);
        obj
    }
}

impl Drop for ExplorerController {
    fn drop(&mut self) {
        self.restore();
        for bridge in self.bridges.values_mut() {
            bridge.cleanup_ipc();
        }
        self.bridges.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_host_shared_state_layout() {
        assert_eq!(std::mem::size_of::<ExplorerTapSharedState>(), 128);
        assert_eq!(
            std::mem::offset_of!(ExplorerTapSharedState, shutdown),
            52
        );
        assert_eq!(
            std::mem::offset_of!(ExplorerTapSharedState, reassert_seq),
            104
        );
        assert_eq!(EXPLORER_TAP_SHARED_VERSION, 9);
        let s = ExplorerSettings::default();
        let p = ExplorerCfgParams::from_settings(&s, 0x223344, false);
        assert_eq!(p.style, 0);
        assert_eq!(p.blur_amount, 16);
        assert_eq!(p.drive_shape, 2);
        assert_eq!(p.icon_style, 1);
    }

    #[test]
    fn retires_only_empty_non_shell_explorer_bridges_after_grace() {
        assert!(!should_retire_bridge(100, 100, false, 10_000));
        assert!(!should_retire_bridge(200, 100, true, 10_000));
        assert!(!should_retire_bridge(200, 100, false, 1_999));
        assert!(should_retire_bridge(200, 100, false, 2_000));
        assert!(!should_retire_bridge(0, 100, false, 10_000));
    }

    #[test]
    fn aggregate_bridge_statuses_combines_multi_pid_explorer_windows() {
        let agg = aggregate_bridge_statuses(
            &[
                (TapStatus::Pending, 1, 0, false, 0),
                (TapStatus::Attached, 1, 12, true, 0),
            ],
            2,
        );
        assert_eq!(agg, (TapStatus::Attached, 2, 12, true, 0));

        let failed = aggregate_bridge_statuses(
            &[
                (TapStatus::Failed(-2147023728), 0, 0, false, -2147023728),
                (TapStatus::Pending, 1, 0, false, 0),
            ],
            1,
        );
        assert_eq!(failed.0, TapStatus::Pending);
        assert_eq!(failed.4, -2147023728);

        let empty = aggregate_bridge_statuses(&[], 0);
        assert_eq!(empty.0, TapStatus::Disabled);
    }

    #[test]
    fn explorer_retry_delay_and_dwm_dark_mode_helpers() {
        assert_eq!(explorer_attach_retry_delay_ms(1), 150);
        assert_eq!(explorer_attach_retry_delay_ms(3), 150);
        assert_eq!(explorer_attach_retry_delay_ms(4), 500);
        assert_eq!(explorer_external_dwm_dark_mode(true, 14), 0);
        assert_eq!(explorer_external_dwm_dark_mode(true, 70), 1);
        assert_eq!(explorer_external_dwm_dark_mode(false, 14), 1);
        assert_eq!(next_winui_endpoint(1, 8), 2);
        assert_eq!(next_winui_endpoint(7, 8), 8);
        assert_eq!(next_winui_endpoint(8, 8), 1);
    }
}
