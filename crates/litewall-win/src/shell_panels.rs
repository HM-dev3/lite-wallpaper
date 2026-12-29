//! Windows 11 Notification Center, Calendar, Toast & Quick Settings (Control Center)
//! controller using in-process XAML Diagnostics TAP (`"notif|..."` on
//! `ShellExperienceHost.exe` and `"control|..."` on `ShellHost.exe`).
//! On Windows 10 (`< 22000`), applies a clean reversible acrylic/blur backdrop fallback
//! to Action Center / Notification windows.

use crate::session::windows_build;
use crate::strings::to_wide;
use crate::taskbar::{
    invoke_initialize_xaml_diagnostics_wait, is_live_other_runtime, is_policy_block_hr,
    is_transient_xaml_attach_result, is_vtc_handshake_in_progress, next_tap_seq,
    resolve_tap_dll_path, TapStatus, MAX_TAP_RETRIES,
};
use litewall_core::shell_panels::{
    effective_control_center_style, shell_panel_style_code, tile_shape_code, ShellPanelsSettings,
};
use litewall_core::Json;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DEFAULT, DWMWCP_ROUND,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenAppContainerSid, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    TOKEN_APPCONTAINER_INFORMATION, TOKEN_QUERY,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, GetProcessTimes, OpenEventW, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
};

const PANELS_TAP_SHARED_MAGIC: u32 = 0x4C57_504E; // 'LWPN'
const PANELS_TAP_SHARED_VERSION: u32 = 8;

#[repr(C)]
struct ShellPanelsTapSharedState {
    magic: u32,
    version: AtomicU32,
    seq: AtomicU32,
    enabled: AtomicU32,
    style: AtomicU32,
    opacity: AtomicU32,
    blur_amount: AtomicU32,
    corner_radius: AtomicU32,
    tile_shape: AtomicU32,
    style_notifications: AtomicU32,
    style_control_center: AtomicU32,
    style_toasts: AtomicU32,
    hide_focus_section: AtomicU32,
    hide_scrollbars: AtomicU32,
    hide_pipspager: AtomicU32,
    shutdown: AtomicU32,
    tap_attached: AtomicU32,
    styled_surfaces: AtomicU32,
    applied_seq: AtomicU32,
    last_hr: AtomicI32,
    runtime_pid: AtomicU32,
    vtc_calls: AtomicU32,
    vtc_apply_ok: AtomicU32,
    diag_advise_hr: AtomicI32,
    adaptive_tint_rgb: AtomicU32,
    wallpaper_is_light: AtomicU32,
    _reserved: [u32; 6],
}
const _: () = assert!(std::mem::size_of::<ShellPanelsTapSharedState>() == 128);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelHost {
    NotificationCenter,
    ControlCenter,
}

impl PanelHost {
    fn exe_name(self) -> &'static str {
        match self {
            Self::NotificationCenter => "ShellExperienceHost.exe",
            Self::ControlCenter => "ShellHost.exe",
        }
    }
    fn init_prefix(self) -> &'static str {
        match self {
            Self::NotificationCenter => "notif",
            Self::ControlCenter => "control",
        }
    }
    fn ipc_prefix(self) -> &'static str {
        match self {
            Self::NotificationCenter => "LiteWallNotifTap",
            Self::ControlCenter => "LiteWallControlTap",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct PanelCfgParams {
    enabled: bool,
    style: u32,
    opacity: u32,
    blur_amount: u32,
    corner_radius: u32,
    tile_shape: u32,
    style_notifications: bool,
    style_control_center: bool,
    style_toasts: bool,
    hide_focus_section: bool,
    hide_scrollbars: bool,
    hide_pipspager: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
}

impl PanelCfgParams {
    fn for_host(
        s: &ShellPanelsSettings,
        host: PanelHost,
        adaptive_tint_rgb: u32,
        wallpaper_is_light: bool,
    ) -> Self {
        let style_str = match host {
            PanelHost::ControlCenter => effective_control_center_style(s),
            PanelHost::NotificationCenter => s.style.as_str(),
        };
        Self {
            enabled: s.enabled,
            style: shell_panel_style_code(style_str),
            opacity: u32::from(s.opacity.min(100)),
            blur_amount: u32::from(s.blur_amount.min(40)),
            corner_radius: u32::from(s.corner_radius.min(28)),
            tile_shape: tile_shape_code(&s.tile_shape),
            style_notifications: s.style_notifications,
            style_control_center: s.style_control_center,
            style_toasts: s.style_toasts,
            hide_focus_section: s.hide_focus_section,
            hide_scrollbars: s.hide_scrollbars,
            hide_pipspager: s.hide_pipspager,
            adaptive_tint_rgb: adaptive_tint_rgb & 0x00FF_FFFF,
            wallpaper_is_light,
        }
    }
}

pub(crate) fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return false;
        };
        let alive = WaitForSingleObject(h, 0) == windows::Win32::Foundation::WAIT_TIMEOUT;
        let _ = CloseHandle(h);
        alive
    }
}

pub(crate) fn find_process_pid_in_session(exe_name: &str) -> u32 {
    unsafe {
        let mut own_session = 0u32;
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut own_session);
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return 0;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = 0u32;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                if name.eq_ignore_ascii_case(exe_name) {
                    let mut sess = u32::MAX;
                    if ProcessIdToSessionId(entry.th32ProcessID, &mut sess).is_ok()
                        && sess == own_session
                    {
                        found = entry.th32ProcessID;
                        break;
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

pub(crate) fn app_container_info(host_pid: u32) -> Option<(String, String)> {
    unsafe {
        let proc_h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, host_pid).ok()?;
        let mut tok = HANDLE::default();
        let tok_ok = OpenProcessToken(proc_h, TOKEN_QUERY, &mut tok).is_ok();
        let _ = CloseHandle(proc_h);
        if !tok_ok || tok.0.is_null() {
            return None;
        }
        let mut buf = [0u8; 256];
        let mut ret_len = 0u32;
        let got = GetTokenInformation(
            tok,
            TokenAppContainerSid,
            Some(buf.as_mut_ptr().cast()),
            buf.len() as u32,
            &mut ret_len,
        )
        .is_ok();
        if !got {
            let _ = CloseHandle(tok);
            return None;
        }
        let info = &*(buf.as_ptr() as *const TOKEN_APPCONTAINER_INFORMATION);
        if info.TokenAppContainer.0.is_null() {
            let _ = CloseHandle(tok);
            return None;
        }
        let mut sid_pwstr = windows::core::PWSTR::null();
        let sid_str = if ConvertSidToStringSidW(info.TokenAppContainer, &mut sid_pwstr).is_ok()
            && !sid_pwstr.0.is_null()
        {
            let mut n = 0usize;
            while *sid_pwstr.0.add(n) != 0 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(sid_pwstr.0, n));
            let _ = windows::Win32::Foundation::LocalFree(Some(
                windows::Win32::Foundation::HLOCAL(sid_pwstr.0.cast()),
            ));
            s
        } else {
            let _ = CloseHandle(tok);
            return None;
        };
        type GetAcPathFn =
            unsafe extern "system" fn(HANDLE, PSID, u32, *mut u16, *mut u32) -> windows::core::BOOL;
        let ac_path = GetModuleHandleW(windows::core::w!("kernelbase.dll"))
            .or_else(|_| GetModuleHandleW(windows::core::w!("kernel32.dll")))
            .ok()
            .and_then(|m| {
                GetProcAddress(m, PCSTR(c"GetAppContainerNamedObjectPath".as_ptr().cast()))
            })
            .and_then(|p| {
                let f: GetAcPathFn = std::mem::transmute(p);
                let mut path_buf = [0u16; 512];
                let mut out_len = 0u32;
                if f(
                    tok,
                    PSID::default(),
                    path_buf.len() as u32,
                    path_buf.as_mut_ptr(),
                    &mut out_len,
                )
                .as_bool()
                    && out_len > 1
                {
                    let len = (out_len as usize).min(path_buf.len());
                    let nul = path_buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
                    Some(String::from_utf16_lossy(&path_buf[..nul]))
                } else {
                    None
                }
            });
        let _ = CloseHandle(tok);
        ac_path.map(|p| (sid_str, p))
    }
}

fn process_cpu_time_100ns(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(h, &mut created, &mut exited, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        let k = (u64::from(kernel.dwHighDateTime) << 32) | u64::from(kernel.dwLowDateTime);
        let u = (u64::from(user.dwHighDateTime) << 32) | u64::from(user.dwLowDateTime);
        Some(k.saturating_add(u))
    }
}

fn should_skip_dormant_uwp_retry(saved_cpu: Option<u64>, current_cpu: Option<u64>) -> bool {
    matches!((saved_cpu, current_cpu), (Some(prev), Some(cur)) if prev == cur)
}

struct PanelBridge {
    host: PanelHost,
    map_handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    config_event: HANDLE,
    map_name: String,
    event_name: String,
    host_pid: u32,
    host_proc_handle: Option<crate::handles::OwnedHandle>,
    init_result: Arc<Mutex<Option<(HRESULT, Instant)>>>,
    init_in_flight: bool,
    init_active: Arc<AtomicBool>,
    dll_missing: bool,
    retry_count: u32,
    next_retry_at: Option<Instant>,
    last_retry_at: Option<Instant>,
    dormant_cpu_100ns: Option<u64>,
    dormant_backoff_secs: u64,
    last_snapshot_at: Option<Instant>,
    miss_streak: u32,
    seq: u32,
    last_pushed: Option<PanelCfgParams>,
}

impl PanelBridge {
    fn new(host: PanelHost) -> Self {
        Self {
            host,
            map_handle: HANDLE::default(),
            view: MEMORY_MAPPED_VIEW_ADDRESS::default(),
            config_event: HANDLE::default(),
            map_name: String::new(),
            event_name: String::new(),
            host_pid: 0,
            host_proc_handle: None,
            init_result: Arc::new(Mutex::new(None)),
            init_in_flight: false,
            init_active: Arc::new(AtomicBool::new(false)),
            dll_missing: false,
            retry_count: 0,
            next_retry_at: None,
            last_retry_at: None,
            dormant_cpu_100ns: None,
            dormant_backoff_secs: 15,
            last_snapshot_at: None,
            miss_streak: 0,
            seq: 1,
            last_pushed: None,
        }
    }

    fn reset_retries(&mut self) {
        self.retry_count = 0;
        self.next_retry_at = None;
        self.last_retry_at = None;
        self.dormant_cpu_100ns = None;
        self.dormant_backoff_secs = 15;
        self.miss_streak = 0;
        if !self.init_active.load(Ordering::Acquire) {
            self.init_in_flight = false;
            *self.init_result.lock().unwrap() = None;
        }
    }

    fn cached_host_alive(&mut self) -> Option<u32> {
        let h = self.host_proc_handle.as_ref()?;
        let alive = unsafe { WaitForSingleObject(h.get(), 0) }
            == windows::Win32::Foundation::WAIT_TIMEOUT;
        if alive && self.host_pid != 0 {
            Some(self.host_pid)
        } else {
            self.host_proc_handle = None;
            None
        }
    }

    fn current_host_pid(&mut self) -> u32 {
        if let Some(pid) = self.cached_host_alive() {
            return pid;
        }
        let backoff = match self.miss_streak {
            0 => Duration::from_secs(0),
            1 => Duration::from_secs(2),
            2 => Duration::from_secs(5),
            3 => Duration::from_secs(10),
            _ => Duration::from_secs(30),
        };
        if self.last_snapshot_at.is_some_and(|t| t.elapsed() < backoff) {
            return 0;
        }
        self.last_snapshot_at = Some(Instant::now());
        let pid = find_process_pid_in_session(self.host.exe_name());
        if pid != 0 {
            self.miss_streak = 0;
            self.host_proc_handle = unsafe {
                OpenProcess(PROCESS_SYNCHRONIZE, false, pid)
                    .ok()
                    .and_then(crate::handles::OwnedHandle::new)
            };
        } else {
            self.miss_streak = self.miss_streak.saturating_add(1);
        }
        pid
    }

    fn shared(&self) -> Option<&ShellPanelsTapSharedState> {
        if self.view.Value.is_null() {
            return None;
        }
        let s = unsafe { &*(self.view.Value as *const ShellPanelsTapSharedState) };
        if s.magic == PANELS_TAP_SHARED_MAGIC
            && s.version.load(Ordering::Acquire) == PANELS_TAP_SHARED_VERSION
        {
            Some(s)
        } else {
            None
        }
    }

fn signal_legacy_panels_tap_shutdown(host: PanelHost, host_pid: u32, ac_path: Option<&str>) {
    let prefix = host.ipc_prefix();
    let cpu_before = process_cpu_time_100ns(host_pid);
    let mut shut_any = false;
    let mut host_dormant = false;
    for legacy_ver in 1u32..PANELS_TAP_SHARED_VERSION {
        let base_map = format!("{prefix}-v{legacy_ver}-{host_pid}");
        let base_evt = format!("{prefix}Evt-v{legacy_ver}-{host_pid}");
        let (map_name, evt_name) = if let Some(ac) = ac_path {
            (format!(r"{ac}\{base_map}"), format!(r"{ac}\{base_evt}"))
        } else {
            (format!(r"Local\{base_map}"), format!(r"Local\{base_evt}"))
        };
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
                let st = &*(view.Value as *const ShellPanelsTapSharedState);
                if st.magic == PANELS_TAP_SHARED_MAGIC
                    && st.version.load(Ordering::Acquire) == legacy_ver
                {
                    shut_any = true;
                    st.enabled.store(0, Ordering::Release);
                    st.shutdown.store(1, Ordering::Release);
                    st.seq.fetch_add(1, Ordering::AcqRel);
                    if let Ok(ev) = OpenEventW(
                        EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                        false,
                        PCWSTR(ew.as_ptr()),
                    ) {
                        let _ = SetEvent(ev);
                        let _ = CloseHandle(ev);
                    }
                    let wait_start = Instant::now();
                    let deadline = wait_start + Duration::from_millis(400);
                    while st.tap_attached.load(Ordering::Acquire) != 0 && Instant::now() < deadline
                    {
                        if wait_start.elapsed() >= Duration::from_millis(48)
                            && should_skip_dormant_uwp_retry(
                                cpu_before,
                                process_cpu_time_100ns(host_pid),
                            )
                        {
                            host_dormant = true;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(12));
                    }
                }
                let _ = UnmapViewOfFile(view);
            }
        }
        unsafe {
            let _ = CloseHandle(handle);
        }
    }
    if shut_any && !host_dormant {
        std::thread::sleep(Duration::from_millis(200));
    }
}

    fn ensure_mapping(&mut self, host_pid: u32) -> Option<(String, String, u32)> {
        let rt_pid = unsafe { GetCurrentProcessId() };
        if !self.view.Value.is_null()
            && !self.config_event.0.is_null()
            && self.host_pid == host_pid
        {
            return Some((self.map_name.clone(), self.event_name.clone(), rt_pid));
        }
        self.cleanup_ipc();
        let ac_info = app_container_info(host_pid);
        Self::signal_legacy_panels_tap_shutdown(
            self.host,
            host_pid,
            ac_info.as_ref().map(|(_, p)| p.as_str()),
        );
        let sddl_wide = if let Some((ref ac_sid, _)) = ac_info {
            crate::ipc::task_user_sid().ok().map(|user_sid| {
                to_wide(&format!(
                    "D:P(A;;GA;;;{user_sid})(A;;GA;;;SY)(A;;GA;;;{ac_sid})S:(ML;;NW;;;LW)"
                ))
            })
        } else {
            crate::ipc::local_identity().ok().map(|id| id.sddl)
        };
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
        let prefix = self.host.ipc_prefix();
        let base_map = format!("{prefix}-v{PANELS_TAP_SHARED_VERSION}-{host_pid}");
        let base_evt = format!("{prefix}Evt-v{PANELS_TAP_SHARED_VERSION}-{host_pid}");
        // AppContainer processes resolve `Local\<name>` inside their own AppContainerNamedObjects
        // directory, so create the backing objects there and pass `Local\<name>` in init_data.
        let (create_map_name, create_event_name) = if let Some((_, ref ac_path)) = ac_info {
            (
                format!(r"{ac_path}\{base_map}"),
                format!(r"{ac_path}\{base_evt}"),
            )
        } else {
            (format!(r"Local\{base_map}"), format!(r"Local\{base_evt}"))
        };
        let map_name = format!(r"Local\{base_map}");
        let event_name = format!(r"Local\{base_evt}");
        let mw = to_wide(&create_map_name);
        let ew = to_wide(&create_event_name);
        let existing = unsafe {
            OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(mw.as_ptr())).ok()
        };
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
        let s = unsafe { &mut *(view.Value as *mut ShellPanelsTapSharedState) };
        let existing_magic = s.magic;
        let existing_ver = s.version.load(Ordering::Acquire);
        let other_pid = s.runtime_pid.load(Ordering::Acquire);
        if existing_magic != PANELS_TAP_SHARED_MAGIC || existing_ver != PANELS_TAP_SHARED_VERSION {
            unsafe {
                std::ptr::write_bytes(view.Value as *mut u8, 0, 128);
            }
            s.magic = PANELS_TAP_SHARED_MAGIC;
            s.version.store(PANELS_TAP_SHARED_VERSION, Ordering::Release);
            s.runtime_pid.store(rt_pid, Ordering::Release);
        } else if other_pid == 0 || other_pid == rt_pid || !is_live_other_runtime(other_pid)
        {
            s.runtime_pid.store(rt_pid, Ordering::Release);
        }
        let existing_ev = unsafe {
            OpenEventW(
                EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                false,
                PCWSTR(ew.as_ptr()),
            )
            .ok()
        };
        let ev = if let Some(h) = existing_ev {
            h
        } else {
            unsafe { CreateEventW(sa_ptr, false, false, PCWSTR(ew.as_ptr())).unwrap_or_default() }
        };
        if !sd.0.is_null() {
            unsafe {
                let _ = windows::Win32::Foundation::LocalFree(Some(
                    windows::Win32::Foundation::HLOCAL(sd.0),
                ));
            }
        }
        if ev.0.is_null() {
            unsafe {
                let _ = UnmapViewOfFile(view);
                let _ = CloseHandle(handle);
            }
            return None;
        }
        let cur_seq = s.seq.load(Ordering::Acquire);
        self.seq = self.seq.max(cur_seq);
        self.map_handle = handle;
        self.view = view;
        self.config_event = ev;
        self.map_name = map_name.clone();
        self.event_name = event_name.clone();
        self.host_pid = host_pid;
        Some((map_name, event_name, rt_pid))
    }

    fn write_cfg(&mut self, cfg: &PanelCfgParams, rt_pid: u32, force: bool) {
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
        s.blur_amount.store(cfg.blur_amount, Ordering::Release);
        s.corner_radius.store(cfg.corner_radius, Ordering::Release);
        s.tile_shape.store(cfg.tile_shape, Ordering::Release);
        s.style_notifications
            .store(u32::from(cfg.style_notifications), Ordering::Release);
        s.style_control_center
            .store(u32::from(cfg.style_control_center), Ordering::Release);
        s.style_toasts
            .store(u32::from(cfg.style_toasts), Ordering::Release);
        s.hide_focus_section
            .store(u32::from(cfg.hide_focus_section), Ordering::Release);
        s.hide_scrollbars
            .store(u32::from(cfg.hide_scrollbars), Ordering::Release);
        s.hide_pipspager
            .store(u32::from(cfg.hide_pipspager), Ordering::Release);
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

    fn apply(&mut self, cfg: &PanelCfgParams) {
        if windows_build() < 22000 {
            return;
        }
        let host_pid = self.current_host_pid();
        if host_pid == 0 {
            return;
        }
        if self.host_pid != 0 && self.host_pid != host_pid {
            self.reset_retries();
            self.cleanup_ipc();
        }
        if !cfg.enabled {
            if !self.view.Value.is_null() {
                let rt_pid = unsafe { GetCurrentProcessId() };
                self.write_cfg(cfg, rt_pid, true);
            }
            return;
        }
        let Some((map_name, event_name, rt_pid)) = self.ensure_mapping(host_pid) else {
            return;
        };
        let attached = self
            .shared()
            .is_some_and(|s| s.tap_attached.load(Ordering::Acquire) != 0);
        self.write_cfg(cfg, rt_pid, false);
        if attached {
            self.init_in_flight = false;
            self.retry_count = 0;
            self.next_retry_at = None;
            self.dormant_cpu_100ns = None;
            self.dormant_backoff_secs = 15;
            return;
        }
        let vtc_calls = self
            .shared()
            .map_or(0, |s| s.vtc_calls.load(Ordering::Acquire));
        let advise_hr = self
            .shared()
            .map_or(0, |s| s.diag_advise_hr.load(Ordering::Acquire));
        if self.init_in_flight {
            if let Some((hr, done_at)) = *self.init_result.lock().unwrap() {
                self.init_in_flight = false;
                let in_prog = is_vtc_handshake_in_progress(vtc_calls, advise_hr, done_at.elapsed());
                let eff_hr = if hr.is_ok() && advise_hr < 0 {
                    HRESULT(advise_hr)
                } else {
                    hr
                };
                if !(hr.is_ok() && in_prog)
                    && !is_policy_block_hr(eff_hr)
                    && is_transient_xaml_attach_result(eff_hr, done_at, self.retry_count)
                    && self.retry_count < MAX_TAP_RETRIES
                {
                    self.next_retry_at = Some(done_at + Duration::from_millis(250));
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
            if self.dormant_cpu_100ns.is_some() {
                let cur_cpu = process_cpu_time_100ns(host_pid);
                if should_skip_dormant_uwp_retry(self.dormant_cpu_100ns, cur_cpu) {
                    return;
                }
                self.dormant_cpu_100ns = None;
                self.retry_count = 0;
                self.dormant_backoff_secs = 15;
            } else if self.host == PanelHost::NotificationCenter
                && self
                    .init_result
                    .lock()
                    .unwrap()
                    .is_some_and(|(hr, _)| hr.0 == -2147023728)
            {
                self.dormant_cpu_100ns = process_cpu_time_100ns(host_pid);
                if self.dormant_cpu_100ns.is_some() {
                    return;
                }
            } else if self
                .last_retry_at
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(self.dormant_backoff_secs))
                && !self.init_active.load(Ordering::Acquire)
            {
                self.dormant_backoff_secs = (self.dormant_backoff_secs * 2).min(300);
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
        let init_data = format!("{}|{map_name}|{event_name}", self.host.init_prefix());
        let _ = std::thread::Builder::new()
            .name("litewall-panel-tap".into())
            .spawn(move || {
                let hr = invoke_initialize_xaml_diagnostics_wait(host_pid, &dll_path, &init_data, 8, 0);
                *res_slot.lock().unwrap() = Some((hr, Instant::now()));
                active_flag.store(false, Ordering::Release);
            });
    }

    fn status(&self) -> (TapStatus, u32, i32, u32) {
        if windows_build() < 22000 {
            return (TapStatus::NotNeeded, 0, 0, 0);
        }
        if self.dll_missing {
            return (TapStatus::DllMissing, 0, 0, 0);
        }
        let host_alive = if self.host_pid == 0 {
            false
        } else if let Some(ref h) = self.host_proc_handle {
            unsafe { WaitForSingleObject(h.get(), 0) == windows::Win32::Foundation::WAIT_TIMEOUT }
        } else {
            is_pid_alive(self.host_pid)
        };
        if self.host_pid != 0 && !host_alive {
            return (TapStatus::Pending, 0, 0, 0);
        }
        let Some(s) = self.shared() else {
            return (
                if self.host_pid == 0 {
                    TapStatus::Disabled
                } else {
                    TapStatus::Pending
                },
                0,
                0,
                0,
            );
        };
        let attached = s.tap_attached.load(Ordering::Acquire) != 0;
        let styled = s.styled_surfaces.load(Ordering::Acquire);
        let mut last_hr = s.last_hr.load(Ordering::Acquire);
        let vtc = s.vtc_calls.load(Ordering::Acquire);
        let advise_hr = s.diag_advise_hr.load(Ordering::Acquire);
        let init_res = *self.init_result.lock().unwrap();
        if last_hr == 0 {
            if let Some((hr, _)) = init_res {
                if hr.is_err() {
                    last_hr = hr.0;
                }
            }
        }
        let st = if attached {
            TapStatus::Attached
        } else if self.dormant_cpu_100ns.is_some() {
            return (TapStatus::Pending, 0, 0, vtc);
        } else if let Some((hr, at)) = init_res {
            if is_policy_block_hr(hr) {
                TapStatus::PolicyBlocked
            } else if hr.is_ok() && is_vtc_handshake_in_progress(vtc, advise_hr, at.elapsed()) {
                TapStatus::Pending
            } else if hr.is_err() || advise_hr < 0 {
                TapStatus::Failed(if hr.is_err() { hr.0 } else { advise_hr })
            } else {
                TapStatus::Pending
            }
        } else {
            TapStatus::Pending
        };
        (st, styled, last_hr, vtc)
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
        self.host_pid = 0;
        self.last_pushed = None;
    }

    fn restore(&mut self) {
        if !self.view.Value.is_null() {
            let rt_pid = unsafe { GetCurrentProcessId() };
            let off = PanelCfgParams {
                enabled: false,
                style: 0,
                opacity: 0,
                blur_amount: 0,
                corner_radius: 0,
                tile_shape: 0,
                style_notifications: false,
                style_control_center: false,
                style_toasts: false,
                hide_focus_section: false,
                hide_scrollbars: false,
                hide_pipspager: false,
                adaptive_tint_rgb: 0,
                wallpaper_is_light: false,
            };
            self.write_cfg(&off, rt_pid, true);
        }
    }
}

impl Drop for PanelBridge {
    fn drop(&mut self) {
        self.restore();
        self.cleanup_ipc();
    }
}

pub struct ShellPanelsController {
    notif_bridge: PanelBridge,
    control_bridge: PanelBridge,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    enabled: bool,
    style: String,
    win10_applied: bool,
    styled_aux_hwnds: Vec<HWND>,
}

impl Drop for ShellPanelsController {
    fn drop(&mut self) {
        self.restore_aux_flyouts();
    }
}

impl Default for ShellPanelsController {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellPanelsController {
    pub fn new() -> Self {
        Self {
            notif_bridge: PanelBridge::new(PanelHost::NotificationCenter),
            control_bridge: PanelBridge::new(PanelHost::ControlCenter),
            adaptive_tint_rgb: 0,
            wallpaper_is_light: false,
            enabled: false,
            style: "glass".into(),
            win10_applied: false,
            styled_aux_hwnds: Vec::new(),
        }
    }

    pub fn set_adaptive_tint(&mut self, rgb: u32, is_light: bool) {
        self.adaptive_tint_rgb = rgb & 0x00FF_FFFF;
        self.wallpaper_is_light = is_light;
    }

    pub fn has_dormant_host(&self) -> bool {
        self.notif_bridge.dormant_cpu_100ns.is_some()
            || self.control_bridge.dormant_cpu_100ns.is_some()
    }

    pub fn reset_retries(&mut self) {
        self.notif_bridge.reset_retries();
        self.control_bridge.reset_retries();
    }

    pub fn apply(&mut self, s: &ShellPanelsSettings) {
        self.enabled = s.enabled;
        self.style = s.style.clone();
        if windows_build() < 22000 {
            self.apply_win10_fallback(s);
            if s.enabled {
                self.poll_aux_flyouts(s);
            } else {
                self.restore_aux_flyouts();
            }
            return;
        }
        if s.enabled && s.win11_xaml_tap {
            let ncfg = PanelCfgParams::for_host(
                s,
                PanelHost::NotificationCenter,
                self.adaptive_tint_rgb,
                self.wallpaper_is_light,
            );
            let ccfg = PanelCfgParams::for_host(
                s,
                PanelHost::ControlCenter,
                self.adaptive_tint_rgb,
                self.wallpaper_is_light,
            );
            self.notif_bridge.apply(&ncfg);
            self.control_bridge.apply(&ccfg);
            self.poll_aux_flyouts(s);
        } else if s.enabled {
            self.notif_bridge.restore();
            self.control_bridge.restore();
            self.poll_aux_flyouts(s);
        } else {
            self.notif_bridge.restore();
            self.control_bridge.restore();
            self.restore_aux_flyouts();
        }
    }

    pub fn poll_aux_flyouts(&mut self, s: &ShellPanelsSettings) {
        if !s.enabled {
            self.restore_aux_flyouts();
            return;
        }
        sync_overflow_xaml_island_dwm(true);
        self.styled_aux_hwnds
            .retain(|&h| !h.0.is_null() && unsafe { IsWindow(Some(h)).as_bool() });
        let found = find_aux_shell_flyout_hwnds();
        if found.is_empty() {
            return;
        }
        let (state, abgr, dark_mode) =
            aux_flyout_accent_policy(&s.style, s.opacity, self.wallpaper_is_light);
        for hwnd in found {
            unsafe {
                let dark: i32 = i32::from(dark_mode);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    (&dark as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                );
                let corner = DWMWCP_ROUND.0 as u32;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    (&corner as *const u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                );
                set_window_accent_policy(hwnd, state, abgr);
            }
            if !self.styled_aux_hwnds.contains(&hwnd) {
                self.styled_aux_hwnds.push(hwnd);
            }
        }
    }

    pub fn restore_aux_flyouts(&mut self) {
        sync_overflow_xaml_island_dwm(false);
        for hwnd in self.styled_aux_hwnds.drain(..) {
            if hwnd.0.is_null() || !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                continue;
            }
            unsafe {
                set_window_accent_policy(hwnd, 0, 0);
                let corner = DWMWCP_DEFAULT.0 as u32;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    (&corner as *const u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }
    }

    fn apply_win10_fallback(&mut self, s: &ShellPanelsSettings) {
        #[repr(C)]
        struct AccentPolicy {
            state: u32,
            flags: u32,
            color: u32,
            anim: u32,
        }
        #[repr(C)]
        struct Data {
            attr: u32,
            ptr: *mut c_void,
            len: usize,
        }
        type Swca = unsafe extern "system" fn(HWND, *mut Data) -> i32;
        unsafe {
            let Ok(u32m) = GetModuleHandleW(windows::core::w!("user32.dll")) else {
                return;
            };
            let Some(p) = GetProcAddress(u32m, PCSTR(c"SetWindowCompositionAttribute".as_ptr().cast()))
            else {
                return;
            };
            let swca: Swca = std::mem::transmute(p);
            let cls = to_wide("Windows.UI.Core.CoreWindow");
            for title in ["Action center", "New notifications"] {
                let tw = to_wide(title);
                if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR(tw.as_ptr())) {
                    if !hwnd.0.is_null() {
                        let alpha = if s.enabled {
                            ((u32::from(s.opacity) * 180) / 100).clamp(18, 200)
                        } else {
                            0
                        };
                        let mut pol = AccentPolicy {
                            state: if s.enabled { 4 } else { 0 },
                            flags: 0,
                            color: (alpha << 24) | 0x0010_1214,
                            anim: 0,
                        };
                        let mut data = Data {
                            attr: 19,
                            ptr: (&mut pol as *mut AccentPolicy).cast(),
                            len: std::mem::size_of::<AccentPolicy>(),
                        };
                        let _ = swca(hwnd, &mut data);
                        self.win10_applied = s.enabled;
                    }
                }
            }
        }
    }

    pub fn restore(&mut self) {
        self.enabled = false;
        self.restore_aux_flyouts();
        if windows_build() < 22000 {
            if self.win10_applied {
                let off = ShellPanelsSettings {
                    enabled: false,
                    ..ShellPanelsSettings::default()
                };
                self.apply_win10_fallback(&off);
            }
            return;
        }
        self.notif_bridge.restore();
        self.control_bridge.restore();
    }

    pub fn status_signature(&self) -> (bool, TapStatus, TapStatus, u32) {
        let (ns, ncnt, _, _) = self.notif_bridge.status();
        let (cs, ccnt, _, _) = self.control_bridge.status();
        (self.enabled, ns, cs, ncnt + ccnt)
    }

    pub fn status_json(&self) -> Json {
        let (ns, ncnt, nhr, nvtc) = self.notif_bridge.status();
        let (cs, ccnt, chr, cvtc) = self.control_bridge.status();
        let mut obj = Json::object();
        obj.set("enabled", self.enabled)
            .set("style", self.style.clone())
            .set("notif_tap_status", ns.as_str())
            .set("notif_styled", f64::from(ncnt))
            .set("notif_last_hr", f64::from(nhr))
            .set("notif_vtc_calls", f64::from(nvtc))
            .set("control_tap_status", cs.as_str())
            .set("control_styled", f64::from(ccnt))
            .set("control_last_hr", f64::from(chr))
            .set("control_vtc_calls", f64::from(cvtc));
        let note = if !self.enabled {
            "Off".to_string()
        } else if windows_build() < 22000 {
            "Windows 10 acrylic backdrop fallback active".to_string()
        } else if self.notif_bridge.dormant_cpu_100ns.is_some() {
            format!("Notif: standby · Control: {} ({ccnt})", cs.as_str())
        } else {
            format!("Notif: {} ({ncnt}) · Control: {} ({ccnt})", ns.as_str(), cs.as_str())
        };
        obj.set("status_note", note);
        obj
    }
}

fn aux_flyout_accent_policy(_style: &str, opacity_pct: u8, _wallpaper_is_light: bool) -> (u32, u32, bool) {
    let op = u32::from(opacity_pct.min(100));
    let alpha = (36 + (op * 156) / 100).clamp(36, 192);
    (4, (alpha << 24) | 0x0012_1316, true)
}

fn is_swca_aux_flyout_class(class_name: &str) -> bool {
    class_name == "NotifyIconOverflowWindow" || class_name == "Shell_InputSwitchTopLevelWindow"
}

fn find_overflow_xaml_island_hwnds() -> Vec<HWND> {
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows::core::BOOL {
        let mut cls = [0u16; 128];
        let n = GetClassNameW(hwnd, &mut cls);
        if n > 0
            && String::from_utf16_lossy(&cls[..n as usize]) == "TopLevelWindowForOverflowXamlIsland"
        {
            let out = &mut *(lp.0 as *mut Vec<HWND>);
            out.push(hwnd);
        }
        true.into()
    }
    let mut out = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM((&mut out as *mut Vec<HWND>) as isize));
    }
    out
}

fn sync_overflow_xaml_island_dwm(enable: bool) {
    let dark: i32 = if enable {
        1
    } else {
        i32::from(!crate::taskbar::read_system_uses_light_theme())
    };
    let corner: u32 = if enable {
        DWMWCP_ROUND.0 as u32
    } else {
        DWMWCP_DEFAULT.0 as u32
    };
    // DWMWA_SYSTEMBACKDROP_TYPE (38): DWMSBT_TRANSIENTWINDOW (3 = Acrylic) when enabled on
    // Win11 22H2+ (build >= 22621), or DWMSBT_AUTO (0) on restore. Zero SWCA white box & zero
    // cross-tree XAML mutation inside Explorer.EXE.
    let backdrop: u32 = if enable && windows_build() >= 22621 { 3 } else { 0 };
    for hwnd in find_overflow_xaml_island_hwnds() {
        if hwnd.0.is_null() || !unsafe { IsWindow(Some(hwnd)).as_bool() } {
            continue;
        }
        unsafe {
            set_window_accent_policy(hwnd, 0, 0);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&corner as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            if windows_build() >= 22621 {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(38),
                    (&backdrop as *const u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }
    }
}

unsafe fn set_window_accent_policy(hwnd: HWND, state: u32, abgr_color: u32) {
    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        color: u32,
        anim: u32,
    }
    #[repr(C)]
    struct Data {
        attr: u32,
        ptr: *mut c_void,
        len: usize,
    }
    type Swca = unsafe extern "system" fn(HWND, *mut Data) -> i32;
    let Ok(u32m) = GetModuleHandleW(windows::core::w!("user32.dll")) else {
        return;
    };
    let Some(p) = GetProcAddress(u32m, PCSTR(c"SetWindowCompositionAttribute".as_ptr().cast()))
    else {
        return;
    };
    let swca: Swca = std::mem::transmute(p);
    let mut pol = AccentPolicy {
        state,
        flags: if state == 0 { 0 } else { 2 },
        color: abgr_color,
        anim: 0,
    };
    let mut data = Data {
        attr: 19,
        ptr: (&mut pol as *mut AccentPolicy).cast(),
        len: std::mem::size_of::<AccentPolicy>(),
    };
    let _ = swca(hwnd, &mut data);
}

fn process_basename_for_hwnd(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return None;
    }
    let proc_h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(proc_h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len)
    };
    unsafe {
        let _ = CloseHandle(proc_h);
    }
    ok.ok()?;
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    full.rsplit(['\\', '/']).next().map(str::to_string)
}

fn find_aux_shell_flyout_hwnds() -> Vec<HWND> {
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows::core::BOOL {
        if !IsWindowVisible(hwnd).as_bool() {
            return true.into();
        }
        let mut cls = [0u16; 128];
        let n = GetClassNameW(hwnd, &mut cls);
        if n <= 0 {
            return true.into();
        }
        let class_name = String::from_utf16_lossy(&cls[..n as usize]);
        let matched = if is_swca_aux_flyout_class(class_name.as_str()) {
            true
        } else if class_name == "Windows.UI.Core.CoreWindow" {
            process_basename_for_hwnd(hwnd).is_some_and(|exe| {
                exe.eq_ignore_ascii_case("TextInputHost.exe")
                    || exe.eq_ignore_ascii_case("InputApp.exe")
                    || exe.eq_ignore_ascii_case("Widgets.exe")
            })
        } else {
            false
        };
        if matched {
            let out = &mut *(lp.0 as *mut Vec<HWND>);
            out.push(hwnd);
        }
        true.into()
    }
    let mut out = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM((&mut out as *mut Vec<HWND>) as isize));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_shared_state_matches_tap_dll() {
        assert_eq!(std::mem::size_of::<ShellPanelsTapSharedState>(), 128);
        assert_eq!(std::mem::offset_of!(ShellPanelsTapSharedState, shutdown), 60);
        assert_eq!(PANELS_TAP_SHARED_VERSION, 8);
        let s = ShellPanelsSettings::default();
        let n = PanelCfgParams::for_host(&s, PanelHost::NotificationCenter, 0x112233, false);
        let c = PanelCfgParams::for_host(&s, PanelHost::ControlCenter, 0x112233, false);
        assert_eq!(n.style, c.style);
        assert_eq!(n.style, 1);
    }

    #[test]
    fn aux_flyout_accent_policy_scales_by_opacity() {
        assert!(!is_swca_aux_flyout_class("TopLevelWindowForOverflowXamlIsland"));
        assert!(is_swca_aux_flyout_class("NotifyIconOverflowWindow"));
        assert!(is_swca_aux_flyout_class("Shell_InputSwitchTopLevelWindow"));

        let (low_state, low_abgr, low_dark) = aux_flyout_accent_policy("glass", 10, true);
        assert_eq!(low_state, 4);
        assert!((low_abgr >> 24) < 70);
        assert_ne!(low_abgr & 0x00FF_FFFF, 0x00F2_F4F7);
        assert!(low_dark);

        let (mid_state, mid_abgr, mid_dark) = aux_flyout_accent_policy("glass", 50, true);
        assert_eq!(mid_state, 4);
        assert!((mid_abgr >> 24) > (low_abgr >> 24));
        assert!(mid_dark);

        let (high_state, high_abgr, high_dark) = aux_flyout_accent_policy("obsidian", 100, false);
        assert_eq!(high_state, 4);
        assert_eq!(high_abgr >> 24, 192);
        assert!(high_dark);
    }

    #[test]
    fn dormant_uwp_retry_skips_while_frozen_and_wakes_on_cpu_advance() {
        assert!(should_skip_dormant_uwp_retry(Some(123_456), Some(123_456)));
        assert!(!should_skip_dormant_uwp_retry(Some(123_456), Some(123_500)));
        assert!(!should_skip_dormant_uwp_retry(None, Some(123_456)));
        assert!(!should_skip_dormant_uwp_retry(Some(123_456), None));
    }
}
