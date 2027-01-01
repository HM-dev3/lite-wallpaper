//! Windows 11 Start Menu & Search Host Customizer via in-process XAML Diagnostics TAP
//! (`LiteWallpaper.TaskbarTap.dll` started with `"start|<map>|<event>"` or `"search|<map>|<event>"`).
//! Gracefully reports unsupported on Windows 10 (`< 22000`) with zero errors.

use crate::session::windows_build;
use crate::strings::to_wide;
use crate::taskbar::{
    invoke_initialize_xaml_diagnostics_wait, is_live_other_runtime, is_policy_block_hr,
    is_transient_xaml_attach_result, is_vtc_handshake_in_progress, next_tap_seq,
    resolve_tap_dll_path, TapStatus, MAX_TAP_RETRIES,
};
use litewall_core::start_menu::{start_menu_size_code, start_menu_style_code, StartMenuSettings};
use litewall_core::Json;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HRESULT, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, GetProcessTimes, OpenEventW, OpenProcess, SetEvent,
    TerminateProcess, EVENT_MODIFY_STATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

const START_TAP_SHARED_MAGIC: u32 = 0x4C57_534D; // 'LWSM'
const START_TAP_SHARED_VERSION: u32 = 33;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TapHostTarget {
    StartMenu,
    SearchHost,
}

impl TapHostTarget {
    fn exe_name(self) -> &'static str {
        match self {
            Self::StartMenu => "StartMenuExperienceHost.exe",
            Self::SearchHost => "SearchHost.exe",
        }
    }
    fn core_window_title(self) -> &'static str {
        match self {
            Self::StartMenu => "Start",
            Self::SearchHost => "Search",
        }
    }
    fn init_prefix(self) -> &'static str {
        match self {
            Self::StartMenu => "start",
            Self::SearchHost => "search",
        }
    }
    fn ipc_prefix(self) -> &'static str {
        match self {
            Self::StartMenu => "LiteWallStartTap",
            Self::SearchHost => "LiteWallSearchTap",
        }
    }
    fn thread_name(self) -> &'static str {
        match self {
            Self::StartMenu => "litewall-start-tap-attach",
            Self::SearchHost => "litewall-search-tap-attach",
        }
    }
}

#[repr(C)]
struct StartTapSharedState {
    magic: u32,
    version: AtomicU32,
    seq: AtomicU32,
    enabled: AtomicU32,
    style: AtomicU32,
    opacity: AtomicU32,
    corner_radius: AtomicU32,
    size: AtomicU32,
    hide_recommended: AtomicU32,
    hide_all_apps: AtomicU32,
    hide_search: AtomicU32,
    hide_footer: AtomicU32,
    shutdown: AtomicU32,
    tap_attached: AtomicU32,
    styled_surfaces: AtomicU32,
    applied_seq: AtomicU32,
    last_hr: AtomicI32,
    runtime_pid: AtomicU32,
    vtc_calls: AtomicU32,
    vtc_apply_ok: AtomicU32,
    diag_advise_hr: AtomicI32,
    float_gap: AtomicU32,
    adaptive_tint_rgb: AtomicU32,
    wallpaper_is_light: AtomicU32,
    _reserved: [u32; 8],
}
const _: () = assert!(std::mem::size_of::<StartTapSharedState>() == 128);

#[derive(Clone, PartialEq, Eq)]
struct StartTapConfigParams {
    enabled: bool,
    style: u32,
    opacity: u32,
    corner_radius: u32,
    size: u32,
    hide_recommended: bool,
    hide_all_apps: bool,
    hide_search: bool,
    hide_footer: bool,
    float_gap: u32,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
}

impl StartTapConfigParams {
    fn from_settings(s: &StartMenuSettings, adaptive_tint_rgb: u32, wallpaper_is_light: bool) -> Self {
        Self {
            enabled: s.enabled,
            style: start_menu_style_code(&s.style),
            opacity: u32::from(s.opacity.min(100)),
            corner_radius: u32::from(s.corner_radius.min(28)),
            size: start_menu_size_code(&s.size),
            hide_recommended: s.hide_recommended,
            hide_all_apps: s.hide_all_apps,
            hide_search: s.hide_search,
            hide_footer: s.hide_footer,
            float_gap: u32::from(s.float_gap.min(24)),
            adaptive_tint_rgb: adaptive_tint_rgb & 0x00FF_FFFF,
            wallpaper_is_light,
        }
    }
}

#[derive(Clone, Debug)]
struct StartTapTelemetry {
    status: TapStatus,
    styled_surfaces: u32,
    last_hr: i32,
    vtc_calls: u32,
    vtc_apply_ok: u32,
    diag_advise_hr: i32,
}

struct StartMenuTapBridge {
    target: TapHostTarget,
    map_handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    config_event: HANDLE,
    map_name: String,
    event_name: String,
    host_pid: u32,
    host_proc_handle: Option<crate::handles::OwnedHandle>,
    legacy_cleaned_pid: u32,
    init_result: Arc<Mutex<Option<(HRESULT, Instant)>>>,
    init_in_flight: bool,
    init_active: Arc<AtomicBool>,
    dll_missing: bool,
    retry_count: u32,
    next_retry_at: Option<Instant>,
    last_retry_at: Option<Instant>,
    last_snapshot_at: Option<Instant>,
    miss_streak: u32,
    seq: u32,
    last_pushed: Option<StartTapConfigParams>,
    dormant_cpu_100ns: Option<u64>,
}

pub(crate) fn should_skip_dormant_start_retry(prev_cpu: Option<u64>, cur_cpu: Option<u64>) -> bool {
    prev_cpu.is_some() && cur_cpu == prev_cpu
}

fn process_cpu_time_100ns(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut create = windows::Win32::Foundation::FILETIME::default();
        let mut exit = windows::Win32::Foundation::FILETIME::default();
        let mut kernel = windows::Win32::Foundation::FILETIME::default();
        let mut user = windows::Win32::Foundation::FILETIME::default();
        let ok = GetProcessTimes(h, &mut create, &mut exit, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        let k = (u64::from(kernel.dwHighDateTime) << 32) | u64::from(kernel.dwLowDateTime);
        let u = (u64::from(user.dwHighDateTime) << 32) | u64::from(user.dwLowDateTime);
        Some(k.saturating_add(u))
    }
}

impl StartMenuTapBridge {
    fn new(target: TapHostTarget) -> Self {
        Self {
            target,
            map_handle: HANDLE::default(),
            view: MEMORY_MAPPED_VIEW_ADDRESS::default(),
            config_event: HANDLE::default(),
            map_name: String::new(),
            event_name: String::new(),
            host_pid: 0,
            host_proc_handle: None,
            legacy_cleaned_pid: 0,
            init_result: Arc::new(Mutex::new(None)),
            init_in_flight: false,
            init_active: Arc::new(AtomicBool::new(false)),
            dll_missing: false,
            retry_count: 0,
            next_retry_at: None,
            last_retry_at: None,
            last_snapshot_at: None,
            miss_streak: 0,
            seq: 1,
            last_pushed: None,
            dormant_cpu_100ns: None,
        }
    }

    fn reset_retries(&mut self) {
        self.retry_count = 0;
        self.next_retry_at = None;
        self.last_retry_at = None;
        self.miss_streak = 0;
        self.dormant_cpu_100ns = None;
        if !self.init_active.load(Ordering::Acquire) {
            self.init_in_flight = false;
            *self.init_result.lock().unwrap() = None;
        }
    }

    fn current_host_pid(&mut self) -> u32 {
        if let Some(ref h) = self.host_proc_handle {
            let alive = unsafe {
                windows::Win32::System::Threading::WaitForSingleObject(h.get(), 0)
                    == windows::Win32::Foundation::WAIT_TIMEOUT
            };
            if alive && self.host_pid != 0 {
                return self.host_pid;
            }
            self.host_proc_handle = None;
        }
        let cls = to_wide("Windows.UI.Core.CoreWindow");
        let title = to_wide(self.target.core_window_title());
        let hwnd =
            unsafe { FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR(title.as_ptr())) }.unwrap_or_default();
        if !hwnd.0.is_null() {
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
            }
            if pid != 0 {
                self.miss_streak = 0;
                self.host_proc_handle = unsafe {
                    windows::Win32::System::Threading::OpenProcess(
                        windows::Win32::System::Threading::PROCESS_SYNCHRONIZE,
                        false,
                        pid,
                    )
                    .ok()
                    .and_then(crate::handles::OwnedHandle::new)
                };
                return pid;
            }
        }
        let backoff = match self.miss_streak {
            0 => Duration::from_secs(0),
            1 => Duration::from_secs(2),
            2 => Duration::from_secs(5),
            3 => Duration::from_secs(10),
            _ => Duration::from_secs(30),
        };
        if self.last_snapshot_at.is_some_and(|t| t.elapsed() < backoff) {
            return self.host_pid;
        }
        self.last_snapshot_at = Some(Instant::now());
        let target_exe = self.target.exe_name();
        let found = unsafe {
            let mut own_session = 0u32;
            let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut own_session);
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return 0;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut f = 0u32;
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    let nul = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                    if name.eq_ignore_ascii_case(target_exe) {
                        let mut sess = u32::MAX;
                        if ProcessIdToSessionId(entry.th32ProcessID, &mut sess).is_ok()
                            && sess == own_session
                        {
                            f = entry.th32ProcessID;
                            break;
                        }
                    }
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
            f
        };
        if found != 0 {
            self.miss_streak = 0;
            self.host_proc_handle = unsafe {
                windows::Win32::System::Threading::OpenProcess(
                    windows::Win32::System::Threading::PROCESS_SYNCHRONIZE,
                    false,
                    found,
                )
                .ok()
                .and_then(crate::handles::OwnedHandle::new)
            };
        } else {
            self.miss_streak = self.miss_streak.saturating_add(1);
        }
        found
    }

    fn shared(&self) -> Option<&StartTapSharedState> {
        if self.view.Value.is_null() {
            None
        } else {
            let s = unsafe { &*(self.view.Value as *const StartTapSharedState) };
            if s.magic == START_TAP_SHARED_MAGIC
                && s.version.load(Ordering::Acquire) == START_TAP_SHARED_VERSION
            {
                Some(s)
            } else {
                None
            }
        }
    }

    pub(crate) fn current_app_container_info(host_pid: u32) -> Option<(String, String)> {
        use windows::Win32::Security::{
            GetTokenInformation, TokenAppContainerSid, TOKEN_APPCONTAINER_INFORMATION, TOKEN_QUERY,
        };
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        use windows::Win32::System::Threading::{
            OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
        };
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
            let sid_str = if windows::Win32::Security::Authorization::ConvertSidToStringSidW(
                info.TokenAppContainer,
                &mut sid_pwstr,
            )
            .is_ok()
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
            type GetAcPathFn = unsafe extern "system" fn(
                HANDLE,
                windows::Win32::Security::PSID,
                u32,
                *mut u16,
                *mut u32,
            ) -> windows::core::BOOL;
            let ac_path = GetModuleHandleW(windows::core::w!("kernelbase.dll"))
                .or_else(|_| GetModuleHandleW(windows::core::w!("kernel32.dll")))
                .ok()
                .and_then(|m| {
                    GetProcAddress(
                        m,
                        windows::core::PCSTR(c"GetAppContainerNamedObjectPath".as_ptr().cast()),
                    )
                })
                .and_then(|p| {
                    let f: GetAcPathFn = std::mem::transmute(p);
                    let mut path_buf = [0u16; 512];
                    let mut out_len = 0u32;
                    if f(
                        tok,
                        windows::Win32::Security::PSID::default(),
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

    fn ensure_mapping(&mut self, host_pid: u32) -> Option<(String, String, u32)> {
        let rt_pid = unsafe { GetCurrentProcessId() };
        if !self.view.Value.is_null()
            && !self.config_event.0.is_null()
            && !self.map_name.is_empty()
            && !self.event_name.is_empty()
            && self.host_pid == host_pid
        {
            return Some((self.map_name.clone(), self.event_name.clone(), rt_pid));
        }
        self.cleanup_ipc();
        // Both SearchHost and (on 22H2/23H2) StartMenuExperienceHost run as AppContainers;
        // `current_app_container_info` returns `None` for non-AppContainer hosts.
        let ac_info = Self::current_app_container_info(host_pid);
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

        let prefix = self.target.ipc_prefix();
        let base_map = format!("{prefix}-v{START_TAP_SHARED_VERSION}-{host_pid}");
        let base_evt = format!("{prefix}Evt-v{START_TAP_SHARED_VERSION}-{host_pid}");
        // AppContainer processes resolve `Local\<name>` inside their own AppContainerNamedObjects
        // directory, so create the backing objects there and pass `Local\<name>` in init_data.
        let (create_map_name, create_event_name) = if let Some((_, ref ac_path)) = ac_info {
            (format!("{ac_path}\\{base_map}"), format!("{ac_path}\\{base_evt}"))
        } else {
            (format!("Local\\{base_map}"), format!("Local\\{base_evt}"))
        };
        let map_name = format!("Local\\{base_map}");
        let event_name = format!("Local\\{base_evt}");
        let map_w = to_wide(&create_map_name);
        let ev_w = to_wide(&create_event_name);

        let mapped = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                sa_ptr,
                PAGE_READWRITE,
                0,
                128,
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
        let view = unsafe { MapViewOfFile(map_handle, FILE_MAP_ALL_ACCESS, 0, 0, 128) };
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
            let st = &*(view.Value as *const StartTapSharedState);
            let valid_existing = already_exists
                && st.magic == START_TAP_SHARED_MAGIC
                && st.version.load(Ordering::Acquire) == START_TAP_SHARED_VERSION;
            if valid_existing {
                self.seq = st.seq.load(Ordering::Acquire).max(1);
            } else {
                std::ptr::write_bytes(view.Value as *mut u8, 0, 128);
                std::ptr::write(view.Value as *mut u32, START_TAP_SHARED_MAGIC);
                st.version.store(START_TAP_SHARED_VERSION, Ordering::Release);
                self.seq = 1;
            }
        }

        let created_ev = unsafe { CreateEventW(sa_ptr, false, false, PCWSTR(ev_w.as_ptr())) };
        if !sd.0.is_null() {
            unsafe {
                windows::Win32::Foundation::LocalFree(Some(
                    windows::Win32::Foundation::HLOCAL(sd.0),
                ));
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
        self.host_pid = host_pid;
        Some((map_name, event_name, rt_pid))
    }

    fn sync(&mut self, enable_tap: bool, cfg: &StartTapConfigParams, force: bool) {
        if windows_build() < 22000 {
            return;
        }
        if !enable_tap {
            self.restore_only(0);
            return;
        }
        let host_pid = self.current_host_pid();
        if host_pid == 0 {
            self.host_pid = 0;
            return;
        }
        if !crate::taskbar::has_canonical_tap_dll() {
            self.dll_missing = true;
            return;
        }
        self.dll_missing = false;
        if self.host_pid != host_pid {
            self.host_pid = host_pid;
            self.reset_retries();
            self.cleanup_ipc();
        }
        let Some((map_name, event_name, rt_pid)) = self.ensure_mapping(host_pid) else {
            return;
        };
        let already_attached = self
            .shared()
            .is_some_and(|s| s.tap_attached.load(Ordering::Acquire) != 0);
        let shm_drifted = self.shared().is_some_and(|s| {
            s.enabled.load(Ordering::Acquire) != u32::from(cfg.enabled)
                || s.runtime_pid.load(Ordering::Acquire) != rt_pid
                || s.style.load(Ordering::Acquire) != cfg.style
        });
        if force || shm_drifted || self.last_pushed.as_ref() != Some(cfg) || !already_attached {
            if let Some(cur_seq) = self.shared().map(|s| s.seq.load(Ordering::Acquire)) {
                let next_seq = next_tap_seq(cur_seq, self.seq);
                self.seq = next_seq;
                if let Some(s) = self.shared() {
                    s.shutdown.store(0, Ordering::Release);
                s.runtime_pid.store(rt_pid, Ordering::Release);
                s.enabled.store(u32::from(cfg.enabled), Ordering::Release);
                s.style.store(cfg.style, Ordering::Release);
                s.opacity.store(cfg.opacity, Ordering::Release);
                s.corner_radius.store(cfg.corner_radius, Ordering::Release);
                s.size.store(cfg.size, Ordering::Release);
                s.hide_recommended
                    .store(u32::from(cfg.hide_recommended), Ordering::Release);
                s.hide_all_apps
                    .store(u32::from(cfg.hide_all_apps), Ordering::Release);
                s.hide_search
                    .store(u32::from(cfg.hide_search), Ordering::Release);
                s.hide_footer
                    .store(u32::from(cfg.hide_footer), Ordering::Release);
                s.float_gap.store(cfg.float_gap, Ordering::Release);
                s.adaptive_tint_rgb
                    .store(cfg.adaptive_tint_rgb & 0x00FF_FFFF, Ordering::Release);
                s.wallpaper_is_light
                    .store(u32::from(cfg.wallpaper_is_light), Ordering::Release);
                s.seq.store(next_seq, Ordering::Release);
                if !self.config_event.0.is_null() {
                    unsafe {
                        let _ = SetEvent(self.config_event);
                    }
                }
                self.last_pushed = Some(cfg.clone());
                }
            }
        }
        if already_attached {
            self.init_in_flight = false;
            self.retry_count = 0;
            self.next_retry_at = None;
            self.dormant_cpu_100ns = None;
            return;
        }
        if force {
            // Explicit Apply from Studio always clears dormancy so attach re-attempts immediately.
            self.dormant_cpu_100ns = None;
            if !self.init_active.load(Ordering::Acquire) {
                self.retry_count = 0;
                self.next_retry_at = None;
                self.init_in_flight = false;
                *self.init_result.lock().unwrap() = None;
            }
        }
        if self.dormant_cpu_100ns.is_some() {
            let cur_cpu = process_cpu_time_100ns(host_pid);
            if should_skip_dormant_start_retry(self.dormant_cpu_100ns, cur_cpu) {
                return;
            }
            // Host woke up (Start Menu / Search opened): clear dormancy and attach immediately.
            self.dormant_cpu_100ns = None;
            self.retry_count = 0;
            self.next_retry_at = None;
            if !self.init_active.load(Ordering::Acquire) {
                self.init_in_flight = false;
                *self.init_result.lock().unwrap() = None;
            }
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
                    && is_transient_xaml_attach_result(effective_hr, completed_at, self.retry_count)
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
                return;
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
                return;
            }
            if !is_policy_block_hr(effective_hr)
                && self.retry_count >= MAX_TAP_RETRIES
                && completed_at.elapsed() >= Duration::from_secs(10)
                && self
                    .last_retry_at
                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(10))
                && !self.init_active.load(Ordering::Acquire)
            {
                self.retry_count = MAX_TAP_RETRIES.saturating_sub(1);
                *self.init_result.lock().unwrap() = None;
                self.next_retry_at = None;
            }
            if !is_policy_block_hr(effective_hr)
                && hr.is_ok()
                && vtc_calls == 0
                && diag_advise_hr == 0
                && self.retry_count >= 2
                && completed_at.elapsed() >= Duration::from_millis(2000)
                && !self.init_active.load(Ordering::Acquire)
            {
                // On Win11 22H2/23H2, a PLM-suspended StartMenuExperienceHost/SearchHost
                // returns S_OK with zero VTC callbacks. Stop spawning attach threads until
                // its CPU time advances (issue #63).
                if let Some(cpu) = process_cpu_time_100ns(host_pid) {
                    self.dormant_cpu_100ns = Some(cpu);
                    self.next_retry_at = None;
                    return;
                }
            }
            if !is_policy_block_hr(effective_hr)
                && is_transient_xaml_attach_result(effective_hr, completed_at, self.retry_count)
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
        if !self.init_in_flight
            && !self.init_active.load(Ordering::Acquire)
            && self.init_result.lock().unwrap().is_none()
        {
            self.init_in_flight = true;
            self.next_retry_at = None;
            self.last_retry_at = Some(Instant::now());
            let (max_endpoints, wait_ms) = if self.retry_count == 0 {
                (64, 1000)
            } else if self.retry_count == 1 {
                (256, 0)
            } else {
                (512, 0)
            };
            let need_legacy_clean = self.legacy_cleaned_pid != host_pid;
            if need_legacy_clean {
                self.legacy_cleaned_pid = host_pid;
            }
            let target = self.target;
            let init_data = format!("{}|{map_name}|{event_name}", target.init_prefix());
            let slot = Arc::clone(&self.init_result);
            let active_flag = Arc::clone(&self.init_active);
            active_flag.store(true, Ordering::Release);
            if std::thread::Builder::new()
                .name(target.thread_name().into())
                .spawn(move || {
                    struct ClearOnDrop(Arc<AtomicBool>);
                    impl Drop for ClearOnDrop {
                        fn drop(&mut self) {
                            self.0.store(false, Ordering::Release);
                        }
                    }
                    let _clear_active = ClearOnDrop(active_flag);
                    if need_legacy_clean && !shutdown_legacy_taps_for(target, host_pid) {
                        *slot.lock().unwrap() = Some((HRESULT(-2147023728), Instant::now()));
                        return;
                    }
                    let Some(dll_path) = resolve_tap_dll_path() else {
                        *slot.lock().unwrap() = Some((HRESULT(-2147024894), Instant::now()));
                        return;
                    };
                    let hr = invoke_initialize_xaml_diagnostics_wait(
                        host_pid,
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
    }

    fn restore_only(&mut self, wait_ms: u64) {
        self.last_pushed = None;
        if let Some(cur_seq) = self.shared().map(|s| s.seq.load(Ordering::Acquire)) {
            let next_seq = next_tap_seq(cur_seq, self.seq);
            self.seq = next_seq;
            if let Some(s) = self.shared() {
                s.enabled.store(0, Ordering::Release);
                s.hide_recommended.store(0, Ordering::Release);
                s.hide_all_apps.store(0, Ordering::Release);
                s.hide_search.store(0, Ordering::Release);
                s.hide_footer.store(0, Ordering::Release);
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
        let host_pid = self.current_host_pid();
        if host_pid == 0 {
            return;
        }
        let prefix = self.target.ipc_prefix();
        let base_map = format!("{prefix}-v{START_TAP_SHARED_VERSION}-{host_pid}");
        let base_evt = format!("{prefix}Evt-v{START_TAP_SHARED_VERSION}-{host_pid}");
        let ac_path = Self::current_app_container_info(host_pid).map(|(_, p)| p);
        let (map_name, evt_name) = if let Some(ref p) = ac_path {
            (format!("{p}\\{base_map}"), format!("{p}\\{base_evt}"))
        } else {
            (format!("Local\\{base_map}"), format!("Local\\{base_evt}"))
        };
        let map_w = to_wide(&map_name);
        let evt_w = to_wide(&evt_name);
        let mut owned_by_live_other = false;
        unsafe {
            if let Ok(map) = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(map_w.as_ptr())) {
                let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 128);
                if !view.Value.is_null() {
                    let s = &*(view.Value as *const StartTapSharedState);
                    if s.magic == START_TAP_SHARED_MAGIC
                        && s.version.load(Ordering::Acquire) == START_TAP_SHARED_VERSION
                    {
                        let owner_pid = s.runtime_pid.load(Ordering::Acquire);
                        if is_live_other_runtime(owner_pid) {
                            owned_by_live_other = true;
                        } else {
                            let seq = next_tap_seq(s.seq.load(Ordering::Acquire), self.seq);
                            self.seq = seq;
                            s.enabled.store(0, Ordering::Release);
                            s.hide_recommended.store(0, Ordering::Release);
                            s.hide_all_apps.store(0, Ordering::Release);
                            s.hide_search.store(0, Ordering::Release);
                            s.hide_footer.store(0, Ordering::Release);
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
            shutdown_legacy_taps_for(self.target, host_pid);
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

    fn telemetry(&self, enable_tap: bool) -> StartTapTelemetry {
        let mut out = StartTapTelemetry {
            status: TapStatus::Disabled,
            styled_surfaces: 0,
            last_hr: 0,
            vtc_calls: 0,
            vtc_apply_ok: 0,
            diag_advise_hr: 0,
        };
        if windows_build() < 22000 {
            out.status = TapStatus::NotNeeded;
            return out;
        }
        if let Some(s) = self.shared() {
            out.styled_surfaces = s.styled_surfaces.load(Ordering::Acquire);
            out.last_hr = s.last_hr.load(Ordering::Acquire);
            out.vtc_calls = s.vtc_calls.load(Ordering::Acquire);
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
                || (is_transient_xaml_attach_result(effective_hr, completed_at, self.retry_count)
                    && self.retry_count < MAX_TAP_RETRIES)
            {
                out.status = TapStatus::Pending;
                return out;
            }
            if effective_hr.is_err() {
                let code = effective_hr.0;
                if code == -2147467259
                    || code == -2147023728
                    || code == -2147024713
                    || code == -2147024809
                {
                    out.status = TapStatus::SlotBusy;
                } else {
                    out.status = TapStatus::Failed(code);
                }
                return out;
            }
            if completed_at.elapsed() >= Duration::from_millis(2000) {
                out.status = TapStatus::SlotBusy;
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

impl Drop for StartMenuTapBridge {
    fn drop(&mut self) {
        if !self.view.Value.is_null() {
            self.restore_only(200);
        }
        self.cleanup_ipc();
    }
}

fn shutdown_legacy_taps_for(target: TapHostTarget, host_pid: u32) -> bool {
    let prefix = target.ipc_prefix();
    let ac_path = StartMenuTapBridge::current_app_container_info(host_pid).map(|(_, p)| p);
    let mut shut_any = false;
    let mut still_attached = false;
    let mut owned_by_other = false;
    for legacy_ver in 1u32..START_TAP_SHARED_VERSION {
        let base_map = format!("{prefix}-v{legacy_ver}-{host_pid}");
        let base_evt = format!("{prefix}Evt-v{legacy_ver}-{host_pid}");
        let (map_name, evt_name) = if let Some(ref p) = ac_path {
            (format!("{p}\\{base_map}"), format!("{p}\\{base_evt}"))
        } else {
            (format!("Local\\{base_map}"), format!("Local\\{base_evt}"))
        };
        let map_w = to_wide(&map_name);
        let evt_w = to_wide(&evt_name);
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
            let st = &*(view.Value as *const StartTapSharedState);
            if st.magic == START_TAP_SHARED_MAGIC
                && st.version.load(Ordering::Acquire) == legacy_ver
            {
                let owner_pid = st.runtime_pid.load(Ordering::Acquire);
                if is_live_other_runtime(owner_pid) {
                    owned_by_other = true;
                    still_attached = true;
                } else {
                    shut_any = true;
                    st.enabled.store(0, Ordering::Release);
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
                    let deadline = Instant::now() + Duration::from_millis(1500);
                    while st.tap_attached.load(Ordering::Acquire) != 0 && Instant::now() < deadline
                    {
                        std::thread::sleep(Duration::from_millis(12));
                    }
                    if st.tap_attached.load(Ordering::Acquire) != 0 {
                        still_attached = true;
                    }
                }
            }
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(map);
        }
    }
    if still_attached && !owned_by_other && host_pid != 0 {
        // StartMenuExperienceHost.exe and SearchHost.exe are stateless XAML hosts that Windows
        // respawns cleanly; recycling a stuck legacy host avoids dual-DLL TAP contention.
        unsafe {
            if host_pid != GetCurrentProcessId() {
                if let Ok(proc_h) = OpenProcess(PROCESS_TERMINATE, false, host_pid) {
                    let _ = TerminateProcess(proc_h, 0);
                    let _ = CloseHandle(proc_h);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(150));
        return false;
    }
    if shut_any {
        std::thread::sleep(Duration::from_millis(100));
    }
    !still_attached
}

pub struct StartMenuController {
    tap: StartMenuTapBridge,
    search_tap: StartMenuTapBridge,
    active: bool,
    tap_wanted: bool,
    last_style: String,
    last_size: String,
    last_opacity: u8,
    force_reapply: bool,
    checked_resident_restore: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
}

impl Default for StartMenuController {
    fn default() -> Self {
        Self::new()
    }
}

impl StartMenuController {
    pub fn new() -> Self {
        Self {
            tap: StartMenuTapBridge::new(TapHostTarget::StartMenu),
            search_tap: StartMenuTapBridge::new(TapHostTarget::SearchHost),
            active: false,
            tap_wanted: false,
            last_style: "clear".into(),
            last_size: "compact".into(),
            last_opacity: 0,
            force_reapply: false,
            checked_resident_restore: false,
            adaptive_tint_rgb: 0,
            wallpaper_is_light: false,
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

    pub fn mark_force_reapply(&mut self) {
        self.force_reapply = true;
    }

    pub fn reset_tap_retries(&mut self) {
        self.tap.reset_retries();
        self.search_tap.reset_retries();
    }

    pub fn apply(&mut self, settings: &StartMenuSettings) {
        if !settings.enabled || !settings.win11_xaml_tap || windows_build() < 22000 {
            if self.active || self.tap_wanted || (!self.checked_resident_restore && windows_build() >= 22000) {
                self.checked_resident_restore = true;
                self.restore_live();
            }
            self.active = false;
            self.tap_wanted = false;
            self.last_style = settings.style.clone();
            self.last_size = settings.size.clone();
            self.last_opacity = settings.opacity;
            self.force_reapply = false;
            return;
        }
        self.checked_resident_restore = false;
        self.active = true;
        self.tap_wanted = true;
        self.last_style = settings.style.clone();
        self.last_size = settings.size.clone();
        self.last_opacity = settings.opacity;
        let force = std::mem::take(&mut self.force_reapply);
        let params = StartTapConfigParams::from_settings(
            settings,
            self.adaptive_tint_rgb,
            self.wallpaper_is_light,
        );
        self.tap.sync(true, &params, force);
        self.search_tap.sync(true, &params, force);
    }

    pub fn restore_live(&mut self) {
        self.restore_with_wait(250);
    }

    pub fn restore(&mut self) {
        self.restore_with_wait(250);
    }

    fn restore_with_wait(&mut self, wait_ms: u64) {
        self.tap.restore_only(wait_ms);
        self.search_tap.restore_only(wait_ms);
        self.active = false;
        self.tap_wanted = false;
        self.force_reapply = false;
        self.last_opacity = 0;
    }

    pub fn has_live_host(&self) -> bool {
        self.tap.host_pid != 0
    }

    pub fn has_dormant_host(&self) -> bool {
        self.active
            && windows_build() >= 22000
            && (self.tap.dormant_cpu_100ns.is_some() || self.search_tap.dormant_cpu_100ns.is_some())
    }

    pub fn needs_wakeup_poll(&self) -> bool {
        if !self.active || windows_build() < 22000 {
            return false;
        }
        if self.has_dormant_host() {
            return true;
        }
        let tap = self.tap.telemetry(self.tap_wanted).status;
        let search = self.search_tap.telemetry(self.tap_wanted).status;
        matches!(tap, TapStatus::SlotBusy) || matches!(search, TapStatus::SlotBusy)
    }

    /// Returns a zero-allocation summary signature for the runtime polling loop.
    pub fn status_signature(&self) -> (bool, TapStatus, u32, u8) {
        let build = windows_build();
        let telem = self.tap.telemetry(self.tap_wanted);
        let style_tag = litewall_core::start_menu::start_menu_style_code(&self.last_style) as u8;
        (
            self.active && build >= 22000,
            telem.status,
            telem.styled_surfaces,
            style_tag,
        )
    }

    pub fn status_json(&self) -> Json {
        let build = windows_build();
        let telem = self.tap.telemetry(self.tap_wanted);
        let search_telem = self.search_tap.telemetry(self.tap_wanted);
        let tap_status = telem.status;
        let surfaces = telem.styled_surfaces;
        let style_name = match self.last_style.as_str() {
            "glass" | "frosted" => "Frosted",
            "docked" => "Docked",
            "bento" | "floating" | "prism" => "Bento",
            "frame" | "nothing" => "Wireframe",
            "obsidian" => "Obsidian",
            _ => "Crystal",
        };
        let style_label = if self.last_opacity == 0 {
            style_name.to_string()
        } else {
            format!("{style_name} ({}%)", self.last_opacity)
        };
        let size_label = match self.last_size.as_str() {
            "standard" => "Standard",
            "wide" => "Wide",
            _ => "Compact",
        };
        let note = if build < 22000 {
            "Windows 11 required · Native Windows 10 Start Menu is kept".to_string()
        } else if !self.active {
            "Default Windows Start Menu".to_string()
        } else {
            match tap_status {
                TapStatus::Attached => {
                    if surfaces > 0 {
                        format!("Active · {style_label} · {size_label}")
                    } else {
                        "Open Start once to apply layout".to_string()
                    }
                }
                TapStatus::SlotBusy => {
                    if telem.vtc_calls == 0 && telem.last_hr == 0 && telem.diag_advise_hr == 0 {
                        "Ready — opens when Start Menu appears".to_string()
                    } else {
                        "Paused — another Start Menu styler is active".to_string()
                    }
                }
                TapStatus::PolicyBlocked => {
                    "Paused — blocked by Smart App Control (unsigned helper)".to_string()
                }
                TapStatus::DllMissing => "LiteWallpaper.TaskbarTap.dll missing".to_string(),
                TapStatus::Pending => "Waiting for Windows 11 Start Menu...".to_string(),
                TapStatus::Failed(hr) => format!("Attach failed (HRESULT=0x{:08X})", hr as u32),
                TapStatus::Disabled | TapStatus::NotNeeded => {
                    "Default Windows Start Menu".to_string()
                }
            }
        };
        let mut obj = Json::object();
        obj.set("enabled", self.active && build >= 22000)
            .set("style", self.last_style.clone())
            .set("size", self.last_size.clone())
            .set("tap_status", tap_status.as_str())
            .set("styled_surfaces", f64::from(surfaces))
            .set("search_tap_status", search_telem.status.as_str())
            .set("search_styled_surfaces", f64::from(search_telem.styled_surfaces))
            .set("search_host_pid", f64::from(self.search_tap.host_pid))
            .set("search_last_hr", f64::from(search_telem.last_hr))
            .set("search_vtc_calls", f64::from(search_telem.vtc_calls))
            .set("tap_last_hr", f64::from(telem.last_hr))
            .set("vtc_calls", f64::from(telem.vtc_calls))
            .set("vtc_apply_ok", f64::from(telem.vtc_apply_ok))
            .set("diag_advise_hr", f64::from(telem.diag_advise_hr))
            .set("host_pid", f64::from(self.tap.host_pid))
            .set("status_note", note)
            .set("windows_build", f64::from(build));
        obj
    }
}

impl Drop for StartMenuController {
    fn drop(&mut self) {
        if self.active || self.tap_wanted {
            self.restore();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_shared_state_matches_tap_dll_contract() {
        assert_eq!(START_TAP_SHARED_VERSION, 33);
        assert_eq!(std::mem::size_of::<StartTapSharedState>(), 128);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, shutdown), 48);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, tap_attached), 52);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, styled_surfaces), 56);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, applied_seq), 60);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, runtime_pid), 68);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, diag_advise_hr), 80);
    }

    #[test]
    fn start_menu_controller_status_shape_is_valid() {
        let ctrl = StartMenuController::new();
        let st = ctrl.status_json();
        assert_eq!(st.bool_field("enabled"), Some(false));
        assert!(st.str_field("status_note").is_some());
        assert!(st.str_field("tap_status").is_some());
        assert_eq!(st.num_field("styled_surfaces"), Some(0.0));
    }

    #[test]
    fn start_menu_retry_backoff_clears_init_result_without_deadlock() {
        let mut bridge = StartMenuTapBridge::new(TapHostTarget::StartMenu);
        *bridge.init_result.lock().unwrap() = Some((
            HRESULT(-2147023728),
            Instant::now() - Duration::from_secs(1),
        ));
        let pending_retry = *bridge.init_result.lock().unwrap();
        if let Some((hr, completed_at)) = pending_retry {
            if is_transient_xaml_attach_result(hr, completed_at, bridge.retry_count) {
                *bridge.init_result.lock().unwrap() = None;
                bridge.retry_count += 1;
            }
        }
        assert!(bridge.init_result.lock().unwrap().is_none());
        assert_eq!(bridge.retry_count, 1);
    }

    #[test]
    fn start_reset_retries_preserves_inflight_while_attach_thread_active() {
        let mut bridge = StartMenuTapBridge::new(TapHostTarget::StartMenu);
        bridge.init_in_flight = true;
        bridge.retry_count = 4;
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
    fn start_bridge_unattached_drop_is_noop_and_seq_advances() {
        let bridge = StartMenuTapBridge::new(TapHostTarget::StartMenu);
        assert!(bridge.view.Value.is_null());
        drop(bridge);
        assert_eq!(next_tap_seq(7, 2), 8);
        assert_eq!(next_tap_seq(u32::MAX, 0), 1);
    }

    #[test]
    fn dormant_start_retry_skips_while_suspended_and_wakes_on_cpu_advance() {
        assert!(should_skip_dormant_start_retry(Some(50_000), Some(50_000)));
        assert!(!should_skip_dormant_start_retry(Some(50_000), Some(50_010)));
        assert!(!should_skip_dormant_start_retry(None, Some(50_000)));
        assert!(!should_skip_dormant_start_retry(Some(50_000), None));

        let mut bridge = StartMenuTapBridge::new(TapHostTarget::StartMenu);
        bridge.dormant_cpu_100ns = Some(50_000);
        bridge.retry_count = 3;
        bridge.reset_retries();
        assert!(bridge.dormant_cpu_100ns.is_none());
        assert_eq!(bridge.retry_count, 0);
    }
}
