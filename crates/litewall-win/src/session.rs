use crate::error::hr;
use crate::strings::{basename_ignore_case, to_wide, to_wide_unterminated};
use litewall_core::session_gate::SessionObservation;
use litewall_core::startup_trace::startup_trace;
use windows::core::PWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::RemoteDesktop::{
    WTSActive, WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW,
    WTS_CURRENT_SESSION, WTS_SESSIONSTATE_UNLOCK,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, OpenInputDesktop, DESKTOP_SWITCHDESKTOP,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

pub fn windows_build() -> u32 {
    use std::sync::OnceLock;
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(|| {
        #[allow(non_camel_case_types)]
        type RtlGetVersionFn = unsafe extern "system" fn(
            *mut windows::Win32::System::SystemInformation::OSVERSIONINFOW,
        ) -> i32;
        unsafe {
            let Ok(module) = windows::Win32::System::LibraryLoader::GetModuleHandleW(
                windows::core::w!("ntdll.dll"),
            ) else {
                return 0;
            };
            let Some(proc) = windows::Win32::System::LibraryLoader::GetProcAddress(
                module,
                windows::core::s!("RtlGetVersion"),
            ) else {
                return 0;
            };
            let function: RtlGetVersionFn = std::mem::transmute(proc);
            let mut info = windows::Win32::System::SystemInformation::OSVERSIONINFOW {
                dwOSVersionInfoSize: std::mem::size_of::<
                    windows::Win32::System::SystemInformation::OSVERSIONINFOW,
                >() as u32,
                ..Default::default()
            };
            if function(&mut info) == 0 {
                info.dwBuildNumber
            } else {
                0
            }
        }
    })
}

/// Returns true when Windows Personalize registry specifies light mode.
pub fn system_uses_light_theme() -> bool {
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
    };
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
        let value_name = to_wide(name);
        let mut data: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                windows::core::PCWSTR(subkey.as_ptr()),
                windows::core::PCWSTR(value_name.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut data as *mut u32 as *mut core::ffi::c_void),
                Some(&mut size),
            )
        };
        if status.0 == 0 {
            return data != 0;
        }
    }
    true
}

/// Returns current local `(hour, minute, second)`.
pub fn local_hour_minute() -> (u8, u8, u8) {
    let time = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (
        (time.wHour % 24) as u8,
        (time.wMinute % 60) as u8,
        (time.wSecond % 60) as u8,
    )
}

pub fn now_filetime() -> u64 {
    let time =
        unsafe { windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime() };
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

pub fn read_session() -> SessionObservation {
    let mut observation = SessionObservation::default();
    let mut buffer = PWSTR::null();
    let mut bytes = 0u32;
    let query = unsafe {
        WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut bytes,
        )
    };
    if query.is_ok() && !buffer.0.is_null() {
        if bytes as usize >= std::mem::size_of::<WTSINFOEXW>() {
            let data = unsafe { (buffer.0 as *const WTSINFOEXW).read_unaligned() };
            if data.Level == 1 {
                let level = unsafe { data.Data.WTSInfoExLevel1 };
                observation.info_valid = true;
                observation.active = level.SessionState == WTSActive;
                observation.flags_unlock = level.SessionFlags == WTS_SESSIONSTATE_UNLOCK as i32;
                if level.LogonTime > 0 {
                    startup_trace().logon_time(level.LogonTime as u64);
                }
            }
        }
        unsafe {
            WTSFreeMemory(buffer.0 as *mut core::ffi::c_void);
        }
    }
    // The WTS flag can still say "locked" while the shell is already running at
    // logon. The input desktop is only openable when the user's desktop owns input.
    if let Ok(desktop) = unsafe {
        OpenInputDesktop(
            windows::Win32::System::StationsAndDesktops::DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_SWITCHDESKTOP,
        )
    } {
        observation.desktop_accessible = true;
        let _ = unsafe { CloseDesktop(desktop) };
    }
    // Observed on Windows 11: while locked the desktop stays reachable and
    // LockApp.exe is foreground.
    let foreground = unsafe { GetForegroundWindow() };
    if !foreground.0.is_null() {
        let mut pid = 0u32;
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                foreground,
                Some(&mut pid),
            );
        }
        if let Ok(process) = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
            let mut stack_buf = [0u16; 512];
            let mut chars = stack_buf.len() as u32;
            if unsafe {
                QueryFullProcessImageNameW(
                    process,
                    PROCESS_NAME_WIN32,
                    PWSTR(stack_buf.as_mut_ptr()),
                    &mut chars,
                )
            }
            .is_ok()
            {
                let name = String::from_utf16_lossy(&stack_buf[..chars as usize]);
                observation.lock_screen_foreground = basename_ignore_case(&name, "LockApp.exe");
            }
            unsafe {
                let _ = CloseHandle(process);
            }
        }
    }
    observation
}

pub fn is_remote_session() -> bool {
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_REMOTESESSION,
        ) != 0
    }
}

/// Returns (saver_active, ac_dc_source: 0=AC, 1=battery, 255=unknown).
pub fn power_snapshot() -> (bool, u8) {
    let mut status = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
    if unsafe { windows::Win32::System::Power::GetSystemPowerStatus(&mut status) }.is_ok() {
        let saver = status.SystemStatusFlag != 0;
        let source = match status.ACLineStatus {
            1 => 0,
            0 => 1,
            _ => 255,
        };
        (saver, source)
    } else {
        (false, 255)
    }
}

pub fn is_locked() -> bool {
    litewall_core::session_gate::session_locked(&read_session())
}

pub fn wide_literal(value: &str) -> Vec<u16> {
    to_wide(value)
}

pub fn wide_unterminated(value: &str) -> Vec<u16> {
    to_wide_unterminated(value)
}

#[allow(dead_code)]
pub fn open_process(pid: u32, access: u32) -> litewall_core::Result<crate::handles::OwnedHandle> {
    let handle = hr(
        unsafe {
            OpenProcess(
                windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS(access),
                false,
                pid,
            )
        },
        "open process",
    )?;
    crate::handles::OwnedHandle::new(handle)
        .ok_or_else(|| litewall_core::Error::new("open process handle"))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryPressure {
    pub query_ok: bool,
    pub kernel_low: bool,
    pub status_ok: bool,
    pub memory_load_pct: u32,
    pub avail_phys_bytes: u64,
    pub avail_commit_bytes: u64,
}

impl MemoryPressure {
    pub const CRITICAL_AVAIL_PHYS_BYTES: u64 = 256 * 1024 * 1024;
    pub const CRITICAL_AVAIL_COMMIT_BYTES: u64 = 512 * 1024 * 1024;
    pub const CRITICAL_MEMORY_LOAD_PCT: u32 = 97;

    /// True only when Windows kernel low-memory is active AND physical/commit headroom is genuinely tight.
    pub fn is_critical(&self) -> bool {
        if !self.query_ok || !self.kernel_low {
            return false;
        }
        if !self.status_ok {
            return true;
        }
        self.avail_phys_bytes < Self::CRITICAL_AVAIL_PHYS_BYTES
            || self.avail_commit_bytes < Self::CRITICAL_AVAIL_COMMIT_BYTES
            || self.memory_load_pct >= Self::CRITICAL_MEMORY_LOAD_PCT
    }
}

pub fn read_memory_pressure(low_handle: windows::Win32::Foundation::HANDLE) -> MemoryPressure {
    let mut low = windows::core::BOOL(0);
    let query_ok = unsafe {
        windows::Win32::System::Memory::QueryMemoryResourceNotification(low_handle, &mut low)
    }
    .is_ok();
    let mut status = windows::Win32::System::SystemInformation::MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<
            windows::Win32::System::SystemInformation::MEMORYSTATUSEX,
        >() as u32,
        ..Default::default()
    };
    let status_ok =
        unsafe { windows::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut status) }
            .is_ok();
    MemoryPressure {
        query_ok,
        kernel_low: low.as_bool(),
        status_ok,
        memory_load_pct: status.dwMemoryLoad,
        avail_phys_bytes: status.ullAvailPhys,
        avail_commit_bytes: status.ullAvailPageFile,
    }
}

pub fn system_cpu_and_ram() -> (u32, u64) {
    let mut info = windows::Win32::System::SystemInformation::SYSTEM_INFO::default();
    unsafe { windows::Win32::System::SystemInformation::GetSystemInfo(&mut info) };
    let logical_cpus = info.dwNumberOfProcessors.max(1);
    let mut mem = windows::Win32::System::SystemInformation::MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<
            windows::Win32::System::SystemInformation::MEMORYSTATUSEX,
        >() as u32,
        ..Default::default()
    };
    let total_ram_mb = if unsafe {
        windows::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut mem)
    }
    .is_ok()
    {
        mem.ullTotalPhys / (1024 * 1024)
    } else {
        0
    };
    (logical_cpus, total_ram_mb)
}

#[cfg(test)]
mod tests {
    use super::MemoryPressure;

    #[test]
    fn soft_kernel_low_memory_pulse_is_not_critical_when_headroom_exists() {
        let p = MemoryPressure {
            query_ok: true,
            kernel_low: true,
            status_ok: true,
            memory_load_pct: 88,
            avail_phys_bytes: 1536 * 1024 * 1024,
            avail_commit_bytes: 6700 * 1024 * 1024,
        };
        assert!(!p.is_critical());
    }

    #[test]
    fn critical_low_memory_triggers_on_low_phys_commit_or_extreme_load() {
        let base = MemoryPressure {
            query_ok: true,
            kernel_low: true,
            status_ok: true,
            memory_load_pct: 85,
            avail_phys_bytes: 2 * 1024 * 1024 * 1024,
            avail_commit_bytes: 4 * 1024 * 1024 * 1024,
        };
        assert!(!base.is_critical());

        let low_phys = MemoryPressure {
            avail_phys_bytes: MemoryPressure::CRITICAL_AVAIL_PHYS_BYTES - 1,
            ..base
        };
        assert!(low_phys.is_critical());

        let low_commit = MemoryPressure {
            avail_commit_bytes: MemoryPressure::CRITICAL_AVAIL_COMMIT_BYTES - 1,
            ..base
        };
        assert!(low_commit.is_critical());

        let high_load = MemoryPressure {
            memory_load_pct: MemoryPressure::CRITICAL_MEMORY_LOAD_PCT,
            ..base
        };
        assert!(high_load.is_critical());
    }

    #[test]
    fn non_low_kernel_signal_never_reports_critical_even_at_high_load() {
        let p = MemoryPressure {
            query_ok: true,
            kernel_low: false,
            status_ok: true,
            memory_load_pct: 99,
            avail_phys_bytes: 64 * 1024 * 1024,
            avail_commit_bytes: 128 * 1024 * 1024,
        };
        assert!(!p.is_critical());
    }

    #[test]
    fn missing_memory_status_falls_back_to_kernel_signal() {
        let low = MemoryPressure {
            query_ok: true,
            kernel_low: true,
            status_ok: false,
            ..Default::default()
        };
        assert!(low.is_critical());

        let ok = MemoryPressure {
            query_ok: true,
            kernel_low: false,
            status_ok: false,
            ..Default::default()
        };
        assert!(!ok.is_critical());

        let failed_query = MemoryPressure {
            query_ok: false,
            kernel_low: true,
            status_ok: false,
            ..Default::default()
        };
        assert!(!failed_query.is_critical());
    }

    #[test]
    fn theme_and_local_time_queries_succeed() {
        let _ = super::system_uses_light_theme();
        let (h, m, s) = super::local_hour_minute();
        assert!(h < 24 && m < 60 && s < 60);
    }
}
