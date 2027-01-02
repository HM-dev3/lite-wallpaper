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
const START_TAP_SHARED_VERSION: u32 = 35;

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
    _reserved_slot: AtomicU32,
    power_buttons: AtomicU32,
    card_left_dip_x10: AtomicI32,
    card_top_dip_x10: AtomicI32,
    card_right_dip_x10: AtomicI32,
    card_bottom_dip_x10: AtomicI32,
    card_rect_valid: AtomicU32,
    _reserved: [u32; 1],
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
    power_buttons: bool,
}

impl StartTapConfigParams {
    fn from_settings(
        s: &StartMenuSettings,
        adaptive_tint_rgb: u32,
        wallpaper_is_light: bool,
    ) -> Self {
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
            power_buttons: s.power_buttons,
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
                s._reserved_slot.store(0, Ordering::Release);
                s.power_buttons
                    .store(u32::from(cfg.power_buttons), Ordering::Release);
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
    power_buttons_enabled: bool,
    zero_surf_since: Option<Instant>,
    last_watchdog_rewalk: Option<Instant>,
    last_watchdog_tick: Option<Instant>,
    last_visible: bool,
    unattached_since: Option<Instant>,
    last_retry_reset: Option<Instant>,
    power_pill: StartPowerPill,
}

impl Default for StartMenuController {
    fn default() -> Self {
        Self::new()
    }
}

// ---------- #109.4 Start Menu Quick Power Buttons (Lock, Sleep, 2-tap Restart & Shut Down) ----------

const POWER_PILL_CLASS: &str = "LiteWallpaper.StartPowerPill";
const POWER_PILL_W: i32 = 252;
const POWER_PILL_H: i32 = 34;

#[derive(Default)]
struct StartPowerPill {
    hwnd: isize,
    registered: bool,
    confirm_action: u8, // 0=none, 1=restart, 2=shutdown
    confirm_until: Option<Instant>,
    shown: bool,
    last_pos: (i32, i32),
}

fn invoke_sleep_dynamic() {
    unsafe {
        let dll = windows::Win32::System::LibraryLoader::LoadLibraryW(windows::core::w!("powrprof.dll"));
        if let Ok(h) = dll {
            if let Some(p) = windows::Win32::System::LibraryLoader::GetProcAddress(
                h,
                windows::core::PCSTR(c"SetSuspendState".as_ptr().cast()),
            ) {
                let f: unsafe extern "system" fn(i32, i32, i32) -> i32 = std::mem::transmute(p);
                let _ = f(0, 0, 0);
            }
        }
    }
}

fn invoke_lock_workstation_dynamic() {
    unsafe {
        let dll = windows::Win32::System::LibraryLoader::GetModuleHandleW(windows::core::w!("user32.dll"));
        if let Ok(h) = dll {
            if let Some(p) = windows::Win32::System::LibraryLoader::GetProcAddress(
                h,
                windows::core::PCSTR(c"LockWorkStation".as_ptr().cast()),
            ) {
                let f: unsafe extern "system" fn() -> i32 = std::mem::transmute(p);
                let _ = f();
            }
        }
    }
}

fn invoke_shutdown_cmd(reboot: bool) {
    let args = if reboot { "/r /t 0" } else { "/s /t 0" };
    let exe = to_wide("shutdown.exe");
    let a = to_wide(args);
    unsafe {
        let _ = windows::Win32::UI::Shell::ShellExecuteW(
            None,
            windows::core::w!("open"),
            PCWSTR(exe.as_ptr()),
            PCWSTR(a.as_ptr()),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
        );
    }
}

fn find_visible_start_window() -> Option<(windows::Win32::Foundation::HWND, windows::Win32::Foundation::RECT)> {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindowVisible};
    let cls = to_wide("Windows.UI.Core.CoreWindow");
    let title = to_wide("Start");
    let hwnd = unsafe { FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR(title.as_ptr())) }.ok()?;
    if hwnd.0.is_null() || !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return None;
    }
    let mut cloaked: u32 = 0;
    let _ = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            4,
        )
    };
    if cloaked != 0 {
        return None;
    }
    let mut rc = windows::Win32::Foundation::RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rc) }.ok()?;
    if rc.right - rc.left >= 200 && rc.bottom - rc.top >= 200 {
        Some((hwnd, rc))
    } else {
        None
    }
}

fn find_visible_start_window_rect() -> Option<windows::Win32::Foundation::RECT> {
    find_visible_start_window().map(|(_, r)| r)
}

unsafe extern "system" fn power_pill_wnd_proc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wp: windows::Win32::Foundation::WPARAM,
    lp: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GetWindowLongPtrW, GetWindowRect, GWLP_USERDATA, WM_LBUTTONDOWN,
    };
    if msg == WM_LBUTTONDOWN {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const std::sync::atomic::AtomicU8;
        let mut rc = windows::Win32::Foundation::RECT::default();
        let _ = GetWindowRect(hwnd, &mut rc);
        let pill_w = (rc.right - rc.left).max(POWER_PILL_W);
        let pill_h = (rc.bottom - rc.top).max(POWER_PILL_H);
        let x = (lp.0 as i32 as i16) as i32;
        let btn = (x / (pill_w / 4).max(1)).clamp(0, 3) as u8;
        let mut changed_armed = false;
        match btn {
            0 => invoke_lock_workstation_dynamic(),
            1 => invoke_sleep_dynamic(),
            2 => {
                if !ptr.is_null() {
                    let state = &*ptr;
                    if state.load(Ordering::Acquire) == 1 {
                        state.store(0, Ordering::Release);
                        changed_armed = true;
                        invoke_shutdown_cmd(true);
                    } else {
                        state.store(1, Ordering::Release);
                        changed_armed = true;
                    }
                }
            }
            _ => {
                if !ptr.is_null() {
                    let state = &*ptr;
                    if state.load(Ordering::Acquire) == 2 {
                        state.store(0, Ordering::Release);
                        changed_armed = true;
                        invoke_shutdown_cmd(false);
                    } else {
                        state.store(2, Ordering::Release);
                        changed_armed = true;
                    }
                }
            }
        }
        if changed_armed {
            let scale = (pill_h as f32 / POWER_PILL_H as f32).max(1.0);
            paint_power_pill(hwnd, pill_w, pill_h, scale);
        }
        return windows::Win32::Foundation::LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn paint_power_pill(hwnd: windows::Win32::Foundation::HWND, w: i32, h: i32, scale: f32) {
    use crate::widget_render::WidgetDib;
    use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
    use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
    use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        DWRITE_TEXT_ALIGNMENT_CENTER,
    };
    use windows::Win32::Graphics::Gdi::BLENDFUNCTION;
    use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};
    let Some(dib) = WidgetDib::new(w, h) else {
        return;
    };
    let Some((_fac, dwrite, rt, brush, _gen)) = crate::d2d_shared::acquire() else {
        return;
    };
    if !crate::d2d_shared::prepare_dc_target(&rt, dib.dc, &dib.bounds_rect(), 1.0) {
        return;
    }
    let armed = POWER_PILL_ARMED.load(Ordering::Acquire);
    let labels = [
        "Lock",
        "Sleep",
        if armed == 1 { "Confirm?" } else { "Restart" },
        if armed == 2 { "Confirm?" } else { "Shut Down" },
    ];
    let rad = (h as f32 * 0.5).max(8.0);
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        brush.SetColor(&D2D1_COLOR_F { r: 0.08, g: 0.08, b: 0.10, a: 0.88 });
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: 0.5, top: 0.5, right: w as f32 - 0.5, bottom: h as f32 - 0.5 },
                radiusX: rad,
                radiusY: rad,
            },
            &brush,
        );
        brush.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.16 });
        rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: 0.5, top: 0.5, right: w as f32 - 0.5, bottom: h as f32 - 0.5 },
                radiusX: rad,
                radiusY: rad,
            },
            &brush,
            1.0,
            None,
        );
        if let Ok(fmt) = dwrite.CreateTextFormat(
            windows::core::w!("Segoe UI Variable Text"),
            None,
            windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_SEMI_BOLD,
            windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STYLE_NORMAL,
            windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STRETCH_NORMAL,
            10.5 * scale,
            windows::core::w!(""),
        ) {
            let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let bw = w as f32 / 4.0;
            for (i, lbl) in labels.iter().enumerate() {
                let is_warn = (i == 2 && armed == 1) || (i == 3 && armed == 2);
                brush.SetColor(&if is_warn {
                    D2D1_COLOR_F { r: 1.0, g: 0.35, b: 0.38, a: 0.98 }
                } else {
                    D2D1_COLOR_F { r: 0.96, g: 0.96, b: 0.98, a: 0.94 }
                });
                let ws: Vec<u16> = lbl.encode_utf16().collect();
                rt.DrawText(
                    &ws,
                    &fmt,
                    &D2D_RECT_F { left: i as f32 * bw, top: 0.0, right: (i as f32 + 1.0) * bw, bottom: h as f32 },
                    &brush,
                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
        let _ = rt.EndDraw(None, None);
        let pt_src = POINT { x: 0, y: 0 };
        let sz = SIZE { cx: w, cy: h };
        let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
        let _ = UpdateLayeredWindow(hwnd, None, None, Some(&sz), Some(dib.dc), Some(&pt_src), COLORREF(0), Some(&bf), ULW_ALPHA);
    }
}

static POWER_PILL_ARMED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

impl StartPowerPill {
    fn ensure_window(&mut self) -> Option<windows::Win32::Foundation::HWND> {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, RegisterClassExW, SetWindowLongPtrW, GWLP_USERDATA, WNDCLASSEXW,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        };
        if self.hwnd != 0 {
            return Some(windows::Win32::Foundation::HWND(self.hwnd as *mut std::ffi::c_void));
        }
        let hinst = unsafe { GetModuleHandleW(None) }.ok()?;
        let cls = to_wide(POWER_PILL_CLASS);
        if !self.registered {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(power_pill_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            unsafe { let _ = RegisterClassExW(&wc); }
            self.registered = true;
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                PCWSTR(cls.as_ptr()),
                windows::core::w!("LiteWallpaper Power"),
                WS_POPUP,
                0,
                0,
                POWER_PILL_W,
                POWER_PILL_H,
                None,
                None,
                Some(hinst.into()),
                None,
            )
        }
        .ok()?;
        unsafe {
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&POWER_PILL_ARMED as *const std::sync::atomic::AtomicU8) as isize,
            );
        }
        self.hwnd = hwnd.0 as isize;
        self.paint(hwnd, 1.0);
        Some(hwnd)
    }

    fn paint(&self, hwnd: windows::Win32::Foundation::HWND, scale: f32) {
        let w = (POWER_PILL_W as f32 * scale).round() as i32;
        let h = (POWER_PILL_H as f32 * scale).round() as i32;
        paint_power_pill(hwnd, w, h, scale);
    }

    fn sync(
        &mut self,
        enabled: bool,
        size: &str,
        card_rect_dip: Option<(f32, f32, f32, f32)>,
    ) {
        use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SW_SHOWNOACTIVATE};
        let armed = POWER_PILL_ARMED.load(Ordering::Acquire);
        let cur_scale = find_visible_start_window()
            .map(|(sh, _)| crate::taskbar::dpi_for_window(sh).max(96) as f32 / 96.0)
            .unwrap_or(1.0);
        if armed != self.confirm_action {
            self.confirm_action = armed;
            self.confirm_until = (armed != 0).then(|| Instant::now() + Duration::from_secs(4));
            if self.hwnd != 0 {
                self.paint(
                    windows::Win32::Foundation::HWND(self.hwnd as *mut std::ffi::c_void),
                    cur_scale,
                );
            }
        }
        if self.confirm_until.is_some_and(|t| Instant::now() >= t) {
            POWER_PILL_ARMED.store(0, Ordering::Release);
            self.confirm_action = 0;
            self.confirm_until = None;
            if self.hwnd != 0 {
                self.paint(
                    windows::Win32::Foundation::HWND(self.hwnd as *mut std::ffi::c_void),
                    cur_scale,
                );
            }
        }
        if !enabled {
            self.hide();
            return;
        }
        let Some((start_hwnd, rc)) = find_visible_start_window() else {
            self.hide();
            return;
        };
        let Some(hwnd) = self.ensure_window() else {
            return;
        };
        let scale = crate::taskbar::dpi_for_window(start_hwnd).max(96) as f32 / 96.0;
        let pill_w = (POWER_PILL_W as f32 * scale).round() as i32;
        let pill_h = (POWER_PILL_H as f32 * scale).round() as i32;
        let mut work = rc;
        let mon = unsafe { MonitorFromWindow(start_hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
            work = mi.rcWork;
        }
        let (nx, ny) = if let Some((cl, ct, cr, cb)) = card_rect_dip {
            let card_l = rc.left + (cl * scale).round() as i32;
            let card_t = rc.top + (ct * scale).round() as i32;
            let card_r = rc.left + (cr * scale).round() as i32;
            let card_b = rc.top + (cb * scale).round() as i32;
            let x = card_l + ((card_r - card_l) - pill_w) / 2;
            let below_y = card_b + (8.0 * scale).round() as i32;
            let above_y = card_t - pill_h - (8.0 * scale).round() as i32;
            let y = if below_y + pill_h <= work.bottom - 4 {
                below_y
            } else if above_y >= work.top + 4 {
                above_y
            } else {
                (card_b - pill_h - 6).clamp(work.top + 4, (work.bottom - pill_h - 4).max(work.top + 4))
            };
            (x, y)
        } else {
            let _ = size;
            (
                rc.left + ((rc.right - rc.left) - pill_w) / 2,
                (rc.bottom - pill_h - 6).min(work.bottom - pill_h - 6),
            )
        };
        let nx = nx.clamp(work.left + 8, (work.right - pill_w - 8).max(work.left + 8));
        let ny = ny.clamp(work.top + 8, (work.bottom - pill_h - 6).max(work.top + 8));
        if (nx, ny) != self.last_pos || !self.shown {
            self.last_pos = (nx, ny);
            self.shown = true;
            unsafe {
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), nx, ny, pill_w, pill_h, SWP_NOACTIVATE);
                self.paint(hwnd, scale);
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    fn hide(&mut self) {
        if self.hwnd != 0 && self.shown {
            self.shown = false;
            POWER_PILL_ARMED.store(0, Ordering::Release);
            self.confirm_action = 0;
            self.confirm_until = None;
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                    windows::Win32::Foundation::HWND(self.hwnd as *mut std::ffi::c_void),
                    windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
                );
            }
        }
    }

    fn destroy(&mut self) {
        if self.hwnd != 0 {
            let h = windows::Win32::Foundation::HWND(self.hwnd as *mut std::ffi::c_void);
            self.hwnd = 0;
            self.shown = false;
            POWER_PILL_ARMED.store(0, Ordering::Release);
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(h);
            }
        }
    }
}

pub(crate) fn should_trigger_start_watchdog(
    visible: bool,
    tap_attached: bool,
    styled_surfaces: u32,
    zero_since: &mut Option<Instant>,
    last_rewalk: Option<Instant>,
    now: Instant,
) -> bool {
    if !visible || !tap_attached || styled_surfaces > 0 {
        *zero_since = None;
        return false;
    }
    let since = *zero_since.get_or_insert(now);
    let cooled_down = last_rewalk.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(2));
    if cooled_down && now.saturating_duration_since(since) >= Duration::from_millis(120) {
        *zero_since = Some(now);
        true
    } else {
        false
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
            power_buttons_enabled: false,
            zero_surf_since: None,
            last_watchdog_rewalk: None,
            last_watchdog_tick: None,
            last_visible: false,
            unattached_since: None,
            last_retry_reset: None,
            power_pill: StartPowerPill::default(),
        }
    }

    fn published_card_rect_dip(&self) -> Option<(f32, f32, f32, f32)> {
        let s = self.tap.shared()?;
        if s.card_rect_valid.load(Ordering::Acquire) == 0 {
            return None;
        }
        let l = s.card_left_dip_x10.load(Ordering::Relaxed) as f32 / 10.0;
        let t = s.card_top_dip_x10.load(Ordering::Relaxed) as f32 / 10.0;
        let r = s.card_right_dip_x10.load(Ordering::Relaxed) as f32 / 10.0;
        let b = s.card_bottom_dip_x10.load(Ordering::Relaxed) as f32 / 10.0;
        if r - l >= 240.0 && b - t >= 180.0 {
            Some((l, t, r, b))
        } else {
            None
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        if !self.active || windows_build() < 22000 {
            return None;
        }
        let iv = if self.power_pill.shown || self.zero_surf_since.is_some() || self.last_visible || self.unattached_since.is_some() {
            Duration::from_millis(200)
        } else {
            Duration::from_millis(1500)
        };
        Some(self.last_watchdog_tick.map_or_else(Instant::now, |t| t + iv))
    }

    /// #116 Reliability Watchdog + #109.4 Quick Power Pill sync.
    /// Returns `true` when the controller should schedule a Start Menu TAP re-sync.
    pub fn tick_watchdog(&mut self, force: bool) -> bool {
        let now = Instant::now();
        let iv = if self.power_pill.shown || self.zero_surf_since.is_some() || self.last_visible || self.unattached_since.is_some() {
            Duration::from_millis(200)
        } else {
            Duration::from_millis(1500)
        };
        if !force
            && self
                .last_watchdog_tick
                .is_some_and(|t| now.saturating_duration_since(t) < iv)
        {
            return false;
        }
        self.last_watchdog_tick = Some(now);
        let card_rect = self.published_card_rect_dip();
        self.power_pill
            .sync(self.active && self.power_buttons_enabled, &self.last_size, card_rect);
        if !self.active || windows_build() < 22000 {
            self.zero_surf_since = None;
            self.unattached_since = None;
            self.last_visible = false;
            return false;
        }
        let visible = find_visible_start_window_rect().is_some();
        self.last_visible = visible;
        let telem = self.tap.telemetry(self.tap_wanted);
        let attached = telem.status == TapStatus::Attached;
        let terminal = matches!(
            telem.status,
            TapStatus::PolicyBlocked | TapStatus::DllMissing | TapStatus::NotNeeded
        );
        if visible && !attached && !terminal {
            let since = *self.unattached_since.get_or_insert(now);
            let cooled = self
                .last_retry_reset
                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(10));
            if cooled && now.saturating_duration_since(since) >= Duration::from_millis(2500) {
                self.last_retry_reset = Some(now);
                self.unattached_since = Some(now);
                self.tap.reset_retries();
                self.force_reapply = true;
                return true;
            }
        } else {
            self.unattached_since = None;
        }
        if should_trigger_start_watchdog(
            visible,
            attached,
            telem.styled_surfaces,
            &mut self.zero_surf_since,
            self.last_watchdog_rewalk,
            now,
        ) {
            self.last_watchdog_rewalk = Some(now);
            if let Some(cur_seq) = self.tap.shared().map(|s| s.seq.load(Ordering::Acquire)) {
                let next_seq = next_tap_seq(cur_seq, self.tap.seq);
                self.tap.seq = next_seq;
                if let Some(s) = self.tap.shared() {
                    s.seq.store(next_seq, Ordering::Release);
                    if !self.tap.config_event.0.is_null() {
                        unsafe {
                            let _ = SetEvent(self.tap.config_event);
                        }
                    }
                }
            }
        }
        false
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
        self.power_buttons_enabled = settings.power_buttons;
        let force = std::mem::take(&mut self.force_reapply);
        let params = StartTapConfigParams::from_settings(
            settings,
            self.adaptive_tint_rgb,
            self.wallpaper_is_light,
        );
        self.tap.sync(true, &params, force);
        self.search_tap.sync(true, &params, force);
        let card_rect = self.published_card_rect_dip();
        self.power_pill
            .sync(self.power_buttons_enabled, &self.last_size, card_rect);
    }

    pub fn restore_live(&mut self) {
        self.restore_with_wait(250);
    }

    pub fn restore(&mut self) {
        self.restore_with_wait(250);
    }

    fn restore_with_wait(&mut self, wait_ms: u64) {
        self.power_pill.destroy();
        self.power_buttons_enabled = false;
        self.zero_surf_since = None;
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
        assert_eq!(START_TAP_SHARED_VERSION, 35);
        assert_eq!(std::mem::size_of::<StartTapSharedState>(), 128);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, shutdown), 48);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, tap_attached), 52);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, styled_surfaces), 56);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, applied_seq), 60);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, runtime_pid), 68);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, diag_advise_hr), 80);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, _reserved_slot), 96);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, power_buttons), 100);
    }

    #[test]
    fn watchdog_triggers_reapply_after_120ms_zero_surfaces() {
        let mut since = None;
        let t0 = Instant::now();
        assert!(!should_trigger_start_watchdog(true, true, 0, &mut since, None, t0));
        assert!(!should_trigger_start_watchdog(
            true,
            true,
            0,
            &mut since,
            None,
            t0 + Duration::from_millis(80)
        ));
        assert!(should_trigger_start_watchdog(
            true,
            true,
            0,
            &mut since,
            None,
            t0 + Duration::from_millis(130)
        ));
        // Cooldown prevents storming re-walks.
        assert!(!should_trigger_start_watchdog(
            true,
            true,
            0,
            &mut since,
            Some(t0 + Duration::from_millis(130)),
            t0 + Duration::from_millis(300)
        ));
        // Once surfaces appear or Start closes, watchdog resets.
        assert!(!should_trigger_start_watchdog(
            true,
            true,
            4,
            &mut since,
            None,
            t0 + Duration::from_secs(3)
        ));
        assert!(since.is_none());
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
