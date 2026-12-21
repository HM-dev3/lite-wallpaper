//! Real-time, low-overhead data providers & OS action handlers for all 31 Desktop Widgets:
//! - Hardware specs, Uptime, Fixed Drives, Display resolution/Hz (`#31`, `#33`, `#35`)
//! - Sparkline rolling 60s history rings (`#29`, `#30`, `#32`)
//! - System Power / AC-DC / Battery Rate W + Bluetooth connected devices & battery (`#15`, `#34`, `#21`)
//! - CoreAudio Master Volume / Render Mute / Mic Mute / Endpoint Name + DXVA2/LCD Brightness + Screenshot / Sleep / Desktop Icons (`#14`, `#21`)
//! - On-demand WinHTTP background worker for Open-Meteo Weather & Stock/Crypto Tickers (`#10`, `#13`, `#19`)
//! - On-demand dynamic ICMP ping worker (`#32`)
//! - On-demand WASAPI loopback 512-FFT 32-band audio spectrum worker with strict 0% CPU silence gate (`#25`, `#26`)
//! - On-demand GSMTC Now Playing media session worker + Play/Pause/Prev/Next actions (`#27`)
//! - Start Menu `.lnk` indexer + math/URL/app Spotlight launcher (`#20`)
//! - WIC downscaled Polaroid photo frame cache (`#18`)

use crate::handles::OwnedHandle;
use crate::imaging;
use crate::imaging::Still;
use crate::paths;
use crate::session::windows_build;
use crate::shell_icons::{default_browser_exe, launch_radial_item, shell_open, terminal_exe_path};
use crate::strings::to_wide;
use crate::telemetry::SystemTelemetry;
use litewall_core::radial::RadialItem;
use litewall_core::taskbar_hud::TelemetrySample;
use litewall_core::widgets::{
    eval_spotlight_math, format_math_result, is_known_crypto_symbol, parse_ticker_symbols,
    wmo_weather_info, WeatherGlyphKind,
};
use litewall_core::{Error, Json, Result};
use std::collections::{HashMap, HashSet, VecDeque};
use std::f32::consts::PI;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{GUID, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, PROPERTYKEY, WPARAM};
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, GetDC, MonitorFromPoint, ReleaseDC, DEVMODEW, ENUM_CURRENT_SETTINGS, HDC,
    HMONITOR, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW,
    GetVolumeInformationW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, SYSTEM_BATTERY_STATE, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformation, GetSystemInfo, GetTickCount64, GlobalMemoryStatusEx,
    RelationProcessorCore, MEMORYSTATUSEX, SYSTEM_INFO, SYSTEM_LOGICAL_PROCESSOR_INFORMATION,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_SNAPSHOT,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindow, IsWindowVisible, PostMessageW, SendMessageTimeoutW,
    GW_CHILD, HWND_BROADCAST, SC_MONITORPOWER, SMTO_ABORTIFHUNG, WM_COMMAND, WM_SYSCOMMAND,
};

const SYSTEM_BATTERY_STATE_LEVEL: i32 = 5;
const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;

const GUID_POWER_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
const GUID_BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

// ---------------- Sparkline rolling 60s history (`#30`) ----------------

#[derive(Clone, Debug, Default)]
pub struct SparklineHistory {
    pub cpu: VecDeque<f32>,
    pub gpu: VecDeque<f32>,
    pub ram: VecDeque<f32>,
    pub net_mbps: VecDeque<f32>,
    last_push: Option<Instant>,
}

impl SparklineHistory {
    pub fn push(&mut self, s: &TelemetrySample) {
        if self
            .last_push
            .is_some_and(|t| t.elapsed() < Duration::from_millis(850))
        {
            return;
        }
        self.last_push = Some(Instant::now());
        Self::append(&mut self.cpu, s.cpu_pct.clamp(0.0, 100.0));
        Self::append(&mut self.gpu, s.gpu_pct.clamp(0.0, 100.0));
        Self::append(&mut self.ram, s.ram_pct.clamp(0.0, 100.0));
        let mbps = ((s.net_down_bps + s.net_up_bps) * 8.0 / 1_000_000.0) as f32;
        Self::append(&mut self.net_mbps, mbps.max(0.0));
    }

    fn append(q: &mut VecDeque<f32>, v: f32) {
        if q.len() >= 60 {
            q.pop_front();
        }
        q.push_back(v);
    }

    pub fn series(&self, metric: &str) -> (&'static str, String, Vec<f32>) {
        match metric.to_ascii_lowercase().as_str() {
            "gpu" => {
                let last = self.gpu.back().copied().unwrap_or(0.0);
                ("GPU HISTORY", format!("{last:.0}%"), self.gpu.iter().copied().collect())
            }
            "ram" => {
                let last = self.ram.back().copied().unwrap_or(0.0);
                ("RAM HISTORY", format!("{last:.0}%"), self.ram.iter().copied().collect())
            }
            "net" => {
                let last = self.net_mbps.back().copied().unwrap_or(0.0);
                ("NET HISTORY", format!("{last:.1}M"), self.net_mbps.iter().copied().collect())
            }
            _ => {
                let last = self.cpu.back().copied().unwrap_or(0.0);
                ("CPU HISTORY", format!("{last:.0}%"), self.cpu.iter().copied().collect())
            }
        }
    }
}

// ---------------- Cached Hardware Spec (`#33`) ----------------

#[derive(Clone, Debug, Default)]
pub struct HardwareSpecs {
    pub cpu_name: String,
    pub cores: u32,
    pub threads: u32,
    pub gpu_name: String,
    pub gpu_vram_gb: f32,
    pub ram_total_gb: f32,
    pub os_label: String,
}

pub fn read_hardware_specs(telemetry: &mut SystemTelemetry) -> HardwareSpecs {
    static CPU_CACHED: OnceLock<(String, u32, u32, f32, String)> = OnceLock::new();
    let (cpu_name, cores, threads, ram_total_gb, os_label) = CPU_CACHED
        .get_or_init(|| {
            let cpu_name = read_cpu_brand_name();
            let (cores, threads) = read_core_thread_counts();
            let mut mem = MEMORYSTATUSEX {
                dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            let ram_gb = if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() {
                (mem.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0)) as f32
            } else {
                0.0
            };
            let b = windows_build();
            let os = if b >= 22000 {
                format!("Win 11 Build {b}")
            } else {
                format!("Win 10 Build {b}")
            };
            (cpu_name, cores, threads, ram_gb, os)
        })
        .clone();

    let gpu = telemetry.gpu_hardware_info();
    HardwareSpecs {
        cpu_name,
        cores,
        threads,
        gpu_name: compact_gpu_name(&gpu.name),
        gpu_vram_gb: gpu.vram_gb,
        ram_total_gb,
        os_label,
    }
}

fn read_cpu_brand_name() -> String {
    let key_w = to_wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let val_w = to_wide("ProcessorNameString");
    let mut buf = vec![0u16; 256];
    let mut size = (buf.len() * 2) as u32;
    let st = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(key_w.as_ptr()),
            PCWSTR(val_w.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast::<c_void>()),
            Some(&mut size),
        )
    };
    if st.0 != 0 || size < 2 {
        return "CPU".into();
    }
    let units = (size as usize / 2).min(buf.len());
    let raw = String::from_utf16_lossy(&buf[..units]);
    let clean = raw
        .trim_end_matches('\0')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let clean = clean
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("with Radeon Graphics", "")
        .replace("12-Core Processor", "")
        .replace("8-Core Processor", "")
        .replace("16-Core Processor", "")
        .replace("6-Core Processor", "")
        .replace("4-Core Processor", "");
    let trimmed = clean
        .split('@')
        .next()
        .unwrap_or(&clean)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if trimmed.is_empty() {
        "Processor".into()
    } else {
        trimmed
    }
}

fn compact_gpu_name(raw: &str) -> String {
    if raw.trim().is_empty() {
        return "Integrated GPU".into();
    }
    raw.replace("NVIDIA GeForce ", "")
        .replace("AMD Radeon(TM) ", "Radeon ")
        .replace("Laptop GPU", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn read_core_thread_counts() -> (u32, u32) {
    let mut sys = SYSTEM_INFO::default();
    unsafe { GetSystemInfo(&mut sys) };
    let threads = sys.dwNumberOfProcessors.max(1);
    let mut len = 0u32;
    let _ = unsafe { GetLogicalProcessorInformation(None, &mut len) };
    if len == 0 {
        return (threads, threads);
    }
    let elem = std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
    let count = (len as usize) / elem.max(1);
    let mut buf = vec![SYSTEM_LOGICAL_PROCESSOR_INFORMATION::default(); count + 1];
    let mut bytes = (buf.len() * elem) as u32;
    if unsafe { GetLogicalProcessorInformation(Some(buf.as_mut_ptr()), &mut bytes) }.is_err() {
        return (threads, threads);
    }
    let actual = (bytes as usize) / elem;
    let cores = buf[..actual]
        .iter()
        .filter(|info| info.Relationship == RelationProcessorCore)
        .count() as u32;
    (cores.max(1), threads)
}

pub fn system_uptime_secs() -> u64 {
    unsafe { GetTickCount64() / 1000 }
}

pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86400;
    let hrs = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("{days}d {hrs:02}h")
    } else {
        format!("{hrs:02}h {mins:02}m")
    }
}

// ---------------- Fixed Drives (`#31`) ----------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DriveUsage {
    pub letter: String,
    pub label: String,
    pub root: String,
    pub used_gb: u32,
    pub total_gb: u32,
    pub used_pct: u8,
}

pub fn scan_fixed_drives(filter_param: &str) -> Vec<DriveUsage> {
    let filter: Vec<String> = filter_param
        .split(',')
        .map(|s| s.trim().trim_end_matches([':', '\\']).to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut buf = [0u16; 512];
    let n = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    if n == 0 || n > buf.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < n {
        let Some(rel_end) = buf[start..n].iter().position(|&c| c == 0) else {
            break;
        };
        let end = start + rel_end;
        if end == start {
            break;
        }
        let root_slice = &buf[start..end];
        let root = String::from_utf16_lossy(root_slice);
        start = end + 1;

        let root_w = to_wide(&root);
        // DRIVE_FIXED == 3
        if unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) } != 3 {
            continue;
        }
        let letter = root.trim_end_matches(['\\', ':']).to_ascii_uppercase();
        if !filter.is_empty() && !filter.iter().any(|f| f == &letter) {
            continue;
        }

        let mut vol_name = [0u16; 64];
        let _ = unsafe {
            GetVolumeInformationW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut vol_name),
                None,
                None,
                None,
                None,
            )
        };
        let vol_end = vol_name.iter().position(|&c| c == 0).unwrap_or(0);
        let vol = String::from_utf16_lossy(&vol_name[..vol_end]).trim().to_string();
        let label = if vol.is_empty() {
            format!("Drive {letter}:")
        } else {
            vol
        };

        let mut avail = 0u64;
        let mut total = 0u64;
        let mut free = 0u64;
        if unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut avail),
                Some(&mut total),
                Some(&mut free),
            )
        }
        .is_ok()
            && total > 0
        {
            let used = total.saturating_sub(free);
            let total_gb = (total as f64 / (1024.0 * 1024.0 * 1024.0)).round() as u32;
            let used_gb = (used as f64 / (1024.0 * 1024.0 * 1024.0)).round() as u32;
            let pct = ((used as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8;
            out.push(DriveUsage {
                letter: format!("{letter}:"),
                label,
                root,
                used_gb,
                total_gb: total_gb.max(1),
                used_pct: pct,
            });
            if out.len() >= 4 {
                break;
            }
        }
    }
    out
}

// ---------------- Display Resolution & Hz (`#35`) ----------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisplayInfo {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
}

pub fn read_primary_display_mode() -> DisplayInfo {
    let mut dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    if unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool() {
        DisplayInfo {
            width: dm.dmPelsWidth,
            height: dm.dmPelsHeight,
            hz: dm.dmDisplayFrequency.max(60),
        }
    } else {
        DisplayInfo {
            width: 1920,
            height: 1080,
            hz: 60,
        }
    }
}

// ---------------- Power, Battery Rate & Bluetooth (`#15`, `#34`, `#21`) ----------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerAndBtSnapshot {
    pub ac_online: bool,
    pub has_battery: bool,
    pub charging: bool,
    pub battery_pct: u8,
    pub rate_watts: Option<f32>,
    pub power_saver: bool,
    pub bt_name: String,
    pub bt_battery: Option<u8>,
}

fn call_nt_power_info_fn() -> Option<unsafe extern "system" fn(i32, *const c_void, u32, *mut c_void, u32) -> i32> {
    static FN: OnceLock<Option<usize>> = OnceLock::new();
    let addr = *FN.get_or_init(|| unsafe {
        let m = GetModuleHandleW(windows::core::w!("powrprof.dll"))
            .or_else(|_| LoadLibraryW(windows::core::w!("powrprof.dll")))
            .ok()?;
        let p = GetProcAddress(m, PCSTR(c"CallNtPowerInformation".as_ptr().cast()))?;
        Some(p as usize)
    });
    addr.map(|p| unsafe { std::mem::transmute(p) })
}

type PowerGetSchemeFn = unsafe extern "system" fn(*const c_void, *mut *mut GUID) -> u32;
type PowerSetSchemeFn = unsafe extern "system" fn(*const c_void, *const GUID) -> u32;
type LocalFreeFn = unsafe extern "system" fn(*mut c_void) -> *mut c_void;

fn power_scheme_fns() -> Option<(PowerGetSchemeFn, PowerSetSchemeFn, LocalFreeFn)> {
    static FNS: OnceLock<Option<(usize, usize, usize)>> = OnceLock::new();
    let triple = *FNS.get_or_init(|| unsafe {
        let powr = GetModuleHandleW(windows::core::w!("powrprof.dll"))
            .or_else(|_| LoadLibraryW(windows::core::w!("powrprof.dll")))
            .ok()?;
        let get = GetProcAddress(powr, PCSTR(c"PowerGetActiveScheme".as_ptr().cast()))? as usize;
        let set = GetProcAddress(powr, PCSTR(c"PowerSetActiveScheme".as_ptr().cast()))? as usize;
        let k32 = GetModuleHandleW(windows::core::w!("kernel32.dll")).ok()?;
        let lf = GetProcAddress(k32, PCSTR(c"LocalFree".as_ptr().cast()))? as usize;
        Some((get, set, lf))
    });
    triple.map(|(g, s, l)| unsafe {
        (
            std::mem::transmute::<usize, PowerGetSchemeFn>(g),
            std::mem::transmute::<usize, PowerSetSchemeFn>(s),
            std::mem::transmute::<usize, LocalFreeFn>(l),
        )
    })
}

pub fn is_power_saver_scheme() -> bool {
    let Some((get_fn, _, local_free)) = power_scheme_fns() else {
        return false;
    };
    let mut ptr: *mut GUID = std::ptr::null_mut();
    if unsafe { get_fn(std::ptr::null(), &mut ptr) } != 0 || ptr.is_null() {
        return false;
    }
    let active = unsafe { *ptr };
    unsafe {
        let _ = local_free(ptr.cast());
    }
    active == GUID_POWER_SAVER
}

pub fn toggle_power_saver_scheme() -> bool {
    let Some((get_fn, set_fn, local_free)) = power_scheme_fns() else {
        return false;
    };
    let mut ptr: *mut GUID = std::ptr::null_mut();
    if unsafe { get_fn(std::ptr::null(), &mut ptr) } != 0 || ptr.is_null() {
        return false;
    }
    let active = unsafe { *ptr };
    unsafe {
        let _ = local_free(ptr.cast());
    }
    let target = if active == GUID_POWER_SAVER {
        GUID_BALANCED
    } else {
        GUID_POWER_SAVER
    };
    unsafe { set_fn(std::ptr::null(), &target) == 0 }
}

pub fn read_power_snapshot(include_bt: bool) -> PowerAndBtSnapshot {
    let mut out = PowerAndBtSnapshot::default();
    let mut sps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut sps) }.is_ok() {
        out.ac_online = sps.ACLineStatus == 1;
        out.has_battery = (sps.BatteryFlag & 128) == 0 && sps.BatteryLifePercent <= 100;
        out.charging = (sps.BatteryFlag & 8) != 0;
        out.battery_pct = if sps.BatteryLifePercent <= 100 {
            sps.BatteryLifePercent
        } else {
            100
        };
    }

    if let Some(call) = call_nt_power_info_fn() {
        let mut bs = SYSTEM_BATTERY_STATE::default();
        let st = unsafe {
            call(
                SYSTEM_BATTERY_STATE_LEVEL,
                std::ptr::null(),
                0,
                (&mut bs as *mut SYSTEM_BATTERY_STATE).cast(),
                std::mem::size_of::<SYSTEM_BATTERY_STATE>() as u32,
            )
        };
        if st == 0 && bs.BatteryPresent {
            out.has_battery = true;
            let rate_signed = bs.Rate as i32;
            if rate_signed != 0 && rate_signed != i32::MIN {
                out.rate_watts = Some((rate_signed as f32) / 1000.0);
            }
            if bs.Charging {
                out.charging = true;
            }
        }
    }

    out.power_saver = is_power_saver_scheme();

    if include_bt {
        let (name, pct) = read_connected_bluetooth_device();
        out.bt_name = name;
        out.bt_battery = pct;
    }
    out
}

#[repr(C)]
struct BtDeviceSearchParams {
    dw_size: u32,
    f_return_authenticated: i32,
    f_return_remembered: i32,
    f_return_unknown: i32,
    f_return_connected: i32,
    f_issue_inquiry: i32,
    c_timeout_multiplier: u8,
    _pad: [u8; 3],
    h_radio: *mut c_void,
}

#[repr(C)]
struct BtSystemTime {
    w_year: u16,
    w_month: u16,
    w_day_of_week: u16,
    w_day: u16,
    w_hour: u16,
    w_minute: u16,
    w_second: u16,
    w_milliseconds: u16,
}

#[repr(C)]
struct BtDeviceInfo {
    dw_size: u32,
    address: u64,
    ul_class_of_device: u32,
    f_connected: i32,
    f_remembered: i32,
    f_authenticated: i32,
    st_last_seen: BtSystemTime,
    st_last_used: BtSystemTime,
    sz_name: [u16; 248],
}

fn read_connected_bluetooth_device() -> (String, Option<u8>) {
    static BTH_FNS: OnceLock<Option<(usize, usize, usize)>> = OnceLock::new();
    let fns = *BTH_FNS.get_or_init(|| unsafe {
        let m = LoadLibraryW(windows::core::w!("bthprops.cpl")).ok()?;
        let first = GetProcAddress(m, PCSTR(c"BluetoothFindFirstDevice".as_ptr().cast()))? as usize;
        let next = GetProcAddress(m, PCSTR(c"BluetoothFindNextDevice".as_ptr().cast()))? as usize;
        let close = GetProcAddress(m, PCSTR(c"BluetoothFindDeviceClose".as_ptr().cast()))? as usize;
        Some((first, next, close))
    });
    let Some((first_addr, next_addr, close_addr)) = fns else {
        return (String::new(), None);
    };
    type FirstFn = unsafe extern "system" fn(*const BtDeviceSearchParams, *mut BtDeviceInfo) -> *mut c_void;
    type NextFn = unsafe extern "system" fn(*mut c_void, *mut BtDeviceInfo) -> i32;
    type CloseFn = unsafe extern "system" fn(*mut c_void) -> i32;
    let first_fn: FirstFn = unsafe { std::mem::transmute(first_addr) };
    let next_fn: NextFn = unsafe { std::mem::transmute(next_addr) };
    let close_fn: CloseFn = unsafe { std::mem::transmute(close_addr) };

    let params = BtDeviceSearchParams {
        dw_size: std::mem::size_of::<BtDeviceSearchParams>() as u32,
        f_return_authenticated: 0,
        f_return_remembered: 0,
        f_return_unknown: 0,
        f_return_connected: 1,
        f_issue_inquiry: 0,
        c_timeout_multiplier: 0,
        _pad: [0; 3],
        h_radio: std::ptr::null_mut(),
    };
    let mut info: BtDeviceInfo = unsafe { std::mem::zeroed() };
    info.dw_size = std::mem::size_of::<BtDeviceInfo>() as u32;

    let h = unsafe { first_fn(&params, &mut info) };
    if h.is_null() {
        return (String::new(), read_any_bt_battery_pct());
    }

    let mut chosen = String::new();
    loop {
        if info.f_connected != 0 {
            let end = info.sz_name.iter().position(|&c| c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&info.sz_name[..end]).trim().to_string();
            if !name.is_empty() {
                // Prefer audio major device class (0x0400) if present.
                let is_audio = (info.ul_class_of_device & 0x1F00) == 0x0400;
                if chosen.is_empty() || is_audio {
                    chosen = name;
                    if is_audio {
                        break;
                    }
                }
            }
        }
        info.dw_size = std::mem::size_of::<BtDeviceInfo>() as u32;
        if unsafe { next_fn(h, &mut info) } == 0 {
            break;
        }
    }
    unsafe {
        let _ = close_fn(h);
    }
    (chosen, read_any_bt_battery_pct())
}

#[repr(C)]
struct DevPropKey {
    fmtid: GUID,
    pid: u32,
}

fn read_any_bt_battery_pct() -> Option<u8> {
    // Dynamic cfgmgr32 lookup for DEVPKEY_Bluetooth_Battery {104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid 2
    type ListSizeFn = unsafe extern "system" fn(*mut u32, *const u16, u32) -> u32;
    type ListFn = unsafe extern "system" fn(*const u16, *mut u16, u32, u32) -> u32;
    type LocateFn = unsafe extern "system" fn(*mut u32, *const u16, u32) -> u32;
    type GetPropFn =
        unsafe extern "system" fn(u32, *const DevPropKey, *mut u32, *mut u8, *mut u32, u32) -> u32;

    static CFG: OnceLock<Option<(usize, usize, usize, usize)>> = OnceLock::new();
    let fns = CFG
        .get_or_init(|| unsafe {
            let m = LoadLibraryW(windows::core::w!("cfgmgr32.dll")).ok()?;
            let sz = GetProcAddress(m, PCSTR(c"CM_Get_Device_ID_List_SizeW".as_ptr().cast()))? as usize;
            let ls = GetProcAddress(m, PCSTR(c"CM_Get_Device_ID_ListW".as_ptr().cast()))? as usize;
            let loc = GetProcAddress(m, PCSTR(c"CM_Locate_DevNodeW".as_ptr().cast()))? as usize;
            let gp = GetProcAddress(m, PCSTR(c"CM_Get_DevNode_PropertyW".as_ptr().cast()))? as usize;
            Some((sz, ls, loc, gp))
        })
        .as_ref()
        .copied()?;
    let list_size: ListSizeFn = unsafe { std::mem::transmute(fns.0) };
    let list_fn: ListFn = unsafe { std::mem::transmute(fns.1) };
    let locate_fn: LocateFn = unsafe { std::mem::transmute(fns.2) };
    let get_prop: GetPropFn = unsafe { std::mem::transmute(fns.3) };

    let filter = to_wide("BTHENUM");
    let mut len = 0u32;
    // CM_GETIDLIST_FILTER_ENUMERATOR = 1 | CM_GETIDLIST_FILTER_PRESENT = 0x100
    let flags = 0x101u32;
    if unsafe { list_size(&mut len, filter.as_ptr(), flags) } != 0 || len == 0 || len > 32768 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    if unsafe { list_fn(filter.as_ptr(), buf.as_mut_ptr(), len, flags) } != 0 {
        return None;
    }
    let pkey = DevPropKey {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };

    let mut pos = 0usize;
    while pos < buf.len() && buf[pos] != 0 {
        let rel_end = buf[pos..].iter().position(|&c| c == 0)?;
        let dev_id_ptr = buf[pos..].as_ptr();
        pos += rel_end + 1;

        let mut devinst = 0u32;
        if unsafe { locate_fn(&mut devinst, dev_id_ptr, 0) } != 0 {
            continue;
        }
        let mut ptype = 0u32;
        let mut val = [0u8; 4];
        let mut vsize = 4u32;
        if unsafe { get_prop(devinst, &pkey, &mut ptype, val.as_mut_ptr(), &mut vsize, 0) } == 0
            && vsize >= 1
            && val[0] <= 100
        {
            return Some(val[0]);
        }
    }
    None
}

// ---------------- CoreAudio & Quick Actions (`#14`, `#21`) ----------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioState {
    pub volume_pct: u8,
    pub muted: bool,
    pub mic_muted: bool,
    pub output_name: String,
    pub brightness_pct: u8,
    pub desktop_icons_visible: bool,
}

fn default_endpoint_volume(flow: windows::Win32::Media::Audio::EDataFlow) -> Option<(IAudioEndpointVolume, String)> {
    let enum_obj: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
    let device = unsafe { enum_obj.GetDefaultAudioEndpoint(flow, eConsole) }.ok()?;
    let mut friendly = String::new();
    if let Ok(store) = unsafe { device.OpenPropertyStore(STGM_READ) } {
        let store: IPropertyStore = store;
        if let Ok(mut prop) = unsafe { store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) } {
            unsafe {
                let inner = &prop.Anonymous.Anonymous;
                if inner.vt == VT_LPWSTR && !inner.Anonymous.pwszVal.is_null() {
                    if let Ok(s) = inner.Anonymous.pwszVal.to_string() {
                        friendly = s;
                    }
                }
                let _ = PropVariantClear(&mut prop);
            }
        }
    }
    let vol: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None) }.ok()?;
    Some((vol, friendly))
}

pub fn read_audio_and_quick_state(brightness_tracker: &BrightnessController) -> AudioState {
    let mut out = AudioState {
        volume_pct: 50,
        muted: false,
        mic_muted: false,
        output_name: "Speakers".into(),
        brightness_pct: brightness_tracker.current_pct(),
        desktop_icons_visible: are_desktop_icons_visible(),
    };
    if let Some((vol, name)) = default_endpoint_volume(eRender) {
        if let Ok(scalar) = unsafe { vol.GetMasterVolumeLevelScalar() } {
            out.volume_pct = (scalar * 100.0).round().clamp(0.0, 100.0) as u8;
        }
        if let Ok(m) = unsafe { vol.GetMute() } {
            out.muted = m.as_bool();
        }
        if !name.is_empty() {
            out.output_name = compact_audio_name(&name);
        }
    }
    if let Some((mic, _)) = default_endpoint_volume(eCapture) {
        if let Ok(m) = unsafe { mic.GetMute() } {
            out.mic_muted = m.as_bool();
        }
    }
    out
}

fn compact_audio_name(raw: &str) -> String {
    let s = raw.split('(').next().unwrap_or(raw).trim();
    if s.is_empty() {
        raw.trim().to_string()
    } else {
        s.to_string()
    }
}

pub fn set_master_volume_pct(pct: u8) -> bool {
    if let Some((vol, _)) = default_endpoint_volume(eRender) {
        let level = f32::from(pct.min(100)) / 100.0;
        if unsafe { vol.SetMasterVolumeLevelScalar(level, std::ptr::null()) }.is_ok() {
            if pct > 0 {
                let _ = unsafe { vol.SetMute(false, std::ptr::null()) };
            }
            return true;
        }
    }
    false
}

pub fn toggle_master_mute() -> Option<bool> {
    let (vol, _) = default_endpoint_volume(eRender)?;
    let cur = unsafe { vol.GetMute() }.ok()?.as_bool();
    let next = !cur;
    unsafe { vol.SetMute(next, std::ptr::null()) }.ok()?;
    Some(next)
}

pub fn toggle_mic_mute() -> Option<bool> {
    let (mic, _) = default_endpoint_volume(eCapture)?;
    let cur = unsafe { mic.GetMute() }.ok()?.as_bool();
    let next = !cur;
    unsafe { mic.SetMute(next, std::ptr::null()) }.ok()?;
    Some(next)
}

pub fn are_desktop_icons_visible() -> bool {
    if let Some(list) = find_desktop_listview() {
        return unsafe { IsWindowVisible(list) }.as_bool();
    }
    true
}

pub fn toggle_desktop_icons() -> bool {
    if let Some(defview) = find_desktop_defview() {
        // 0x7402 = Explorer "Show desktop icons" command
        let _ = unsafe {
            SendMessageTimeoutW(
                defview,
                WM_COMMAND,
                WPARAM(0x7402),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                120,
                None,
            )
        };
        return true;
    }
    false
}

fn find_desktop_defview() -> Option<HWND> {
    let prog_w = to_wide("Progman");
    if let Ok(prog) = unsafe { FindWindowW(PCWSTR(prog_w.as_ptr()), None) } {
        if !prog.0.is_null() {
            let dv_w = to_wide("SHELLDLL_DefView");
            if let Ok(dv) = unsafe { FindWindowExW(Some(prog), None, PCWSTR(dv_w.as_ptr()), None) }
            {
                if !dv.0.is_null() {
                    return Some(dv);
                }
            }
        }
    }
    let ww_w = to_wide("WorkerW");
    let dv_w = to_wide("SHELLDLL_DefView");
    let mut cur: Option<HWND> = None;
    loop {
        let Ok(w) = (unsafe { FindWindowExW(None, cur, PCWSTR(ww_w.as_ptr()), None) }) else {
            break;
        };
        if w.0.is_null() {
            break;
        }
        if let Ok(dv) = unsafe { FindWindowExW(Some(w), None, PCWSTR(dv_w.as_ptr()), None) } {
            if !dv.0.is_null() {
                return Some(dv);
            }
        }
        cur = Some(w);
    }
    None
}

fn find_desktop_listview() -> Option<HWND> {
    let dv = find_desktop_defview()?;
    let lv = unsafe { GetWindow(dv, GW_CHILD) }.ok()?;
    (!lv.0.is_null()).then_some(lv)
}

pub fn trigger_screenshot() {
    if shell_open(HWND::default(), "open", "ms-screenclip:", "").is_err() {
        send_vk_tap(VK_SNAPSHOT);
    }
}

pub fn trigger_sleep_display() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(420));
        unsafe {
            let _ = PostMessageW(
                Some(HWND_BROADCAST),
                WM_SYSCOMMAND,
                WPARAM(SC_MONITORPOWER as usize),
                LPARAM(2),
            );
        }
    });
}

pub fn send_vk_tap(vk: VIRTUAL_KEY) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

// ---------------- Display Brightness (LCD IOCTL + DXVA2 + Gamma fallback) ----------------

#[repr(C)]
struct DisplayBrightness {
    uc_display_policy: u8,
    uc_ac_brightness: u8,
    uc_dc_brightness: u8,
}

#[repr(C)]
struct PhysicalMonitor {
    h_monitor: HANDLE,
    sz_desc: [u16; 128],
}

pub struct BrightnessController {
    cached_pct: u8,
    last_probe: Option<Instant>,
    gamma_applied: bool,
}

impl Default for BrightnessController {
    fn default() -> Self {
        Self::new()
    }
}

impl BrightnessController {
    pub fn new() -> Self {
        let mut s = Self {
            cached_pct: 80,
            last_probe: None,
            gamma_applied: false,
        };
        s.refresh();
        s
    }

    pub fn current_pct(&self) -> u8 {
        self.cached_pct
    }

    pub fn refresh(&mut self) {
        if self
            .last_probe
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        self.last_probe = Some(Instant::now());
        if let Some(pct) = query_lcd_brightness().or_else(query_dxva2_brightness) {
            self.cached_pct = pct;
        }
    }

    pub fn set_pct(&mut self, pct: u8) {
        let clamped = pct.clamp(10, 100);
        self.cached_pct = clamped;
        if set_lcd_brightness(clamped) || set_dxva2_brightness(clamped) {
            self.gamma_applied = false;
            return;
        }
        // Safe desktop panel brightness scale fallback via display gamma ramp
        if set_display_gamma_pct(clamped) {
            self.gamma_applied = clamped < 100;
        }
    }
}

impl Drop for BrightnessController {
    fn drop(&mut self) {
        if self.gamma_applied {
            let _ = set_display_gamma_pct(100);
        }
    }
}

fn open_lcd_handle() -> Option<OwnedHandle> {
    let w = to_wide(r"\\.\LCD");
    let h = unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            0xC000_0000, // GENERIC_READ | GENERIC_WRITE
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .ok()?;
    OwnedHandle::new(HANDLE(h.0))
}

fn query_lcd_brightness() -> Option<u8> {
    let h = open_lcd_handle()?;
    let mut db = DisplayBrightness {
        uc_display_policy: 0,
        uc_ac_brightness: 0,
        uc_dc_brightness: 0,
    };
    let mut ret = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h.get(),
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
            None,
            0,
            Some((&mut db as *mut DisplayBrightness).cast()),
            std::mem::size_of::<DisplayBrightness>() as u32,
            Some(&mut ret),
            None,
        )
    }
    .is_ok();
    if ok {
        let mut sps = SYSTEM_POWER_STATUS::default();
        let ac = unsafe { GetSystemPowerStatus(&mut sps) }.is_ok() && sps.ACLineStatus == 1;
        Some((if ac { db.uc_ac_brightness } else { db.uc_dc_brightness }).min(100))
    } else {
        None
    }
}

fn set_lcd_brightness(pct: u8) -> bool {
    let Some(h) = open_lcd_handle() else {
        return false;
    };
    let db = DisplayBrightness {
        uc_display_policy: 3, // AC + DC
        uc_ac_brightness: pct.min(100),
        uc_dc_brightness: pct.min(100),
    };
    let mut ret = 0u32;
    unsafe {
        DeviceIoControl(
            h.get(),
            IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
            Some((&db as *const DisplayBrightness).cast()),
            std::mem::size_of::<DisplayBrightness>() as u32,
            None,
            0,
            Some(&mut ret),
            None,
        )
    }
    .is_ok()
}

type DxvaCntFn = unsafe extern "system" fn(HMONITOR, *mut u32) -> i32;
type DxvaPhysFn = unsafe extern "system" fn(HMONITOR, u32, *mut PhysicalMonitor) -> i32;
type DxvaDestFn = unsafe extern "system" fn(u32, *const PhysicalMonitor) -> i32;
type DxvaGetBFn = unsafe extern "system" fn(HANDLE, *mut u32, *mut u32, *mut u32) -> i32;
type DxvaSetBFn = unsafe extern "system" fn(HANDLE, u32) -> i32;
type DxvaAddrs = (usize, usize, usize, usize, usize);

fn dxva2_fns() -> Option<(DxvaCntFn, DxvaPhysFn, DxvaDestFn, DxvaGetBFn, DxvaSetBFn)> {
    static DXVA: OnceLock<Option<DxvaAddrs>> = OnceLock::new();
    let fns = DXVA
        .get_or_init(|| unsafe {
            let m = LoadLibraryW(windows::core::w!("dxva2.dll")).ok()?;
            let cnt = GetProcAddress(m, PCSTR(c"GetNumberOfPhysicalMonitorsFromHMONITOR".as_ptr().cast()))? as usize;
            let phys = GetProcAddress(m, PCSTR(c"GetPhysicalMonitorsFromHMONITOR".as_ptr().cast()))? as usize;
            let dest = GetProcAddress(m, PCSTR(c"DestroyPhysicalMonitors".as_ptr().cast()))? as usize;
            let getb = GetProcAddress(m, PCSTR(c"GetMonitorBrightness".as_ptr().cast()))? as usize;
            let setb = GetProcAddress(m, PCSTR(c"SetMonitorBrightness".as_ptr().cast()))? as usize;
            Some((cnt, phys, dest, getb, setb))
        })
        .as_ref()
        .copied()?;
    unsafe {
        Some((
            std::mem::transmute::<usize, DxvaCntFn>(fns.0),
            std::mem::transmute::<usize, DxvaPhysFn>(fns.1),
            std::mem::transmute::<usize, DxvaDestFn>(fns.2),
            std::mem::transmute::<usize, DxvaGetBFn>(fns.3),
            std::mem::transmute::<usize, DxvaSetBFn>(fns.4),
        ))
    }
}

fn query_dxva2_brightness() -> Option<u8> {
    let (cnt_fn, phys_fn, dest_fn, get_fn, _) = dxva2_fns()?;
    let hmon = unsafe { MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY) };
    let mut n = 0u32;
    if unsafe { cnt_fn(hmon, &mut n) } == 0 || n == 0 || n > 8 {
        return None;
    }
    let mut vec: Vec<PhysicalMonitor> = (0..n)
        .map(|_| PhysicalMonitor {
            h_monitor: HANDLE::default(),
            sz_desc: [0; 128],
        })
        .collect();
    if unsafe { phys_fn(hmon, n, vec.as_mut_ptr()) } == 0 {
        return None;
    }
    let mut min_b = 0u32;
    let mut cur_b = 0u32;
    let mut max_b = 0u32;
    let ok = unsafe { get_fn(vec[0].h_monitor, &mut min_b, &mut cur_b, &mut max_b) } != 0;
    unsafe {
        let _ = dest_fn(n, vec.as_ptr());
    }
    if ok && max_b > min_b {
        Some((((cur_b - min_b) as f32 / (max_b - min_b) as f32) * 100.0).round() as u8)
    } else {
        None
    }
}

fn set_dxva2_brightness(pct: u8) -> bool {
    let Some((cnt_fn, phys_fn, dest_fn, get_fn, set_fn)) = dxva2_fns() else {
        return false;
    };
    let hmon = unsafe { MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY) };
    let mut n = 0u32;
    if unsafe { cnt_fn(hmon, &mut n) } == 0 || n == 0 || n > 8 {
        return false;
    }
    let mut vec: Vec<PhysicalMonitor> = (0..n)
        .map(|_| PhysicalMonitor {
            h_monitor: HANDLE::default(),
            sz_desc: [0; 128],
        })
        .collect();
    if unsafe { phys_fn(hmon, n, vec.as_mut_ptr()) } == 0 {
        return false;
    }
    let mut min_b = 0u32;
    let mut cur_b = 0u32;
    let mut max_b = 0u32;
    let mut applied = false;
    if unsafe { get_fn(vec[0].h_monitor, &mut min_b, &mut cur_b, &mut max_b) } != 0 && max_b > min_b
    {
        let val = min_b + ((f32::from(pct.min(100)) / 100.0) * (max_b - min_b) as f32).round() as u32;
        applied = unsafe { set_fn(vec[0].h_monitor, val.clamp(min_b, max_b)) } != 0;
    }
    unsafe {
        let _ = dest_fn(n, vec.as_ptr());
    }
    applied
}

fn set_display_gamma_pct(pct: u8) -> bool {
    type SetGammaFn = unsafe extern "system" fn(HDC, *const c_void) -> i32;
    static GAMMA_FN: OnceLock<Option<usize>> = OnceLock::new();
    let Some(fn_addr) = GAMMA_FN
        .get_or_init(|| unsafe {
            let m = GetModuleHandleW(windows::core::w!("gdi32.dll")).ok()?;
            Some(GetProcAddress(m, PCSTR(c"SetDeviceGammaRamp".as_ptr().cast()))? as usize)
        })
        .as_ref()
        .copied()
    else {
        return false;
    };
    let set_gamma: SetGammaFn = unsafe { std::mem::transmute(fn_addr) };
    let scale = (f32::from(pct.clamp(25, 100))) / 100.0;
    let mut ramp = [[0u16; 256]; 3];
    for i in 0..256 {
        let v = ((i as f32 * 256.0) * scale).round().clamp(0.0, 65535.0) as u16;
        ramp[0][i] = v;
        ramp[1][i] = v;
        ramp[2][i] = v;
    }
    let dc = unsafe { GetDC(None) };
    if dc.0.is_null() {
        return false;
    }
    let ok = unsafe { set_gamma(dc, ramp.as_ptr().cast()) } != 0;
    unsafe {
        let _ = ReleaseDC(None, dc);
    }
    ok
}

// ---------------- On-Demand WinHTTP Background Worker (`#10`, `#13`, `#19`) ----------------

#[derive(Clone, Debug)]
pub struct WeatherData {
    pub city: String,
    pub temp_c: f32,
    pub condition: String,
    pub glyph: WeatherGlyphKind,
    pub uv_index: f32,
    pub wind_kmh: f32,
    pub fetched_epoch_s: u64,
}

impl Default for WeatherData {
    fn default() -> Self {
        Self {
            city: String::new(),
            temp_c: 0.0,
            condition: "SYNCING".into(),
            glyph: WeatherGlyphKind::Sun,
            uv_index: 0.0,
            wind_kmh: 0.0,
            fetched_epoch_s: 0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TickerQuote {
    pub symbol: String,
    pub price: f64,
    pub change_pct: f64,
    pub ok: bool,
}

#[derive(Default)]
struct NetFeedShared {
    weather_query: String,
    weather_needed: bool,
    weather: HashMap<String, WeatherData>,
    ticker_query: String,
    ticker_needed: bool,
    tickers: HashMap<String, (u64, Vec<TickerQuote>)>,
    force_weather: bool,
    force_ticker: bool,
    stop: bool,
    generation: u64,
}

pub struct NetFeedWorker {
    shared: Arc<(Mutex<NetFeedShared>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
    gen: Arc<AtomicU64>,
}

impl Default for NetFeedWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl NetFeedWorker {
    pub fn new() -> Self {
        let shared = Arc::new((Mutex::new(NetFeedShared::default()), Condvar::new()));
        // Hydrate cached feeds from disk immediately (zero blocking HTTP on startup)
        if let Ok(mut guard) = shared.0.lock() {
            load_net_cache(&mut guard);
        }
        Self {
            shared,
            thread: None,
            gen: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn generation(&self) -> u64 {
        self.gen.load(Ordering::Acquire)
    }

    pub fn configure(&mut self, need_weather: bool, weather_city: &str, need_ticker: bool, ticker_syms: &str) {
        let any_needed = need_weather || need_ticker;
        {
            let mut s = self.shared.0.lock().unwrap();
            let q_city = if weather_city.trim().is_empty() {
                "auto".to_string()
            } else {
                weather_city.trim().to_string()
            };
            let q_tick = if ticker_syms.trim().is_empty() {
                "BTC,NVDA".to_string()
            } else {
                ticker_syms.trim().to_string()
            };
            let changed = s.weather_needed != need_weather
                || s.ticker_needed != need_ticker
                || (need_weather && s.weather_query != q_city)
                || (need_ticker && s.ticker_query != q_tick);
            s.weather_needed = need_weather;
            s.ticker_needed = need_ticker;
            if need_weather {
                s.weather_query = q_city;
            }
            if need_ticker {
                s.ticker_query = q_tick;
            }
            if changed {
                self.shared.1.notify_one();
            }
        }
        if any_needed && self.thread.is_none() {
            let shared_bg = self.shared.clone();
            let gen_bg = self.gen.clone();
            self.thread = Some(
                std::thread::Builder::new()
                    .name("litewall-wgt-net".into())
                    .spawn(move || net_feed_loop(shared_bg, gen_bg))
                    .expect("spawn net feed worker"),
            );
        }
    }

    pub fn refresh_weather(&self) {
        let mut s = self.shared.0.lock().unwrap();
        s.force_weather = true;
        self.shared.1.notify_one();
    }

    pub fn refresh_ticker(&self) {
        let mut s = self.shared.0.lock().unwrap();
        s.force_ticker = true;
        self.shared.1.notify_one();
    }

    pub fn weather(&self, city: &str) -> Option<WeatherData> {
        let key = if city.trim().is_empty() {
            "auto".to_string()
        } else {
            city.trim().to_ascii_lowercase()
        };
        let s = self.shared.0.lock().unwrap();
        s.weather.get(&key).cloned()
    }

    pub fn tickers(&self, param: &str) -> Vec<TickerQuote> {
        let key = normalize_ticker_key(param);
        let s = self.shared.0.lock().unwrap();
        s.tickers
            .get(&key)
            .map(|(_, q)| q.clone())
            .unwrap_or_default()
    }
}

impl Drop for NetFeedWorker {
    fn drop(&mut self) {
        {
            let mut s = self.shared.0.lock().unwrap();
            s.stop = true;
            self.shared.1.notify_all();
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

fn normalize_ticker_key(param: &str) -> String {
    parse_ticker_symbols(param).join(",")
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_net_cache(state: &mut NetFeedShared) {
    let Ok(dir) = paths::data_directory() else {
        return;
    };
    let p = dir.join("widget-cache.json");
    if !p.is_file() {
        return;
    }
    let Ok(doc) = crate::fileio::read_json(&p, crate::fileio::MESSAGE_LIMIT) else {
        return;
    };
    if let Some(w_obj) = doc.get("weather").and_then(Json::as_object) {
        for (k, v) in w_obj {
            let cond = v.str_field("condition").unwrap_or("CLEAR").to_string();
            let glyph = match cond.as_str() {
                "PARTLY" => WeatherGlyphKind::PartlyCloudy,
                "CLOUDY" => WeatherGlyphKind::Cloud,
                "FOGGY" => WeatherGlyphKind::Fog,
                "RAIN" => WeatherGlyphKind::Rain,
                "SNOW" => WeatherGlyphKind::Snow,
                "STORM" => WeatherGlyphKind::Storm,
                _ => WeatherGlyphKind::Sun,
            };
            let data = WeatherData {
                city: v.str_field("city").unwrap_or("Local").to_string(),
                temp_c: v.num_field("temp_c").unwrap_or(0.0) as f32,
                condition: cond,
                glyph,
                uv_index: v.num_field("uv").unwrap_or(0.0) as f32,
                wind_kmh: v.num_field("wind").unwrap_or(0.0) as f32,
                fetched_epoch_s: v.num_field("epoch").unwrap_or(0.0) as u64,
            };
            state.weather.insert(k.clone(), data);
        }
    }
}

fn save_net_cache(state: &NetFeedShared) {
    let Ok(dir) = paths::data_directory() else {
        return;
    };
    let mut root = Json::object();
    let mut w_map = Json::object();
    for (k, w) in &state.weather {
        let mut o = Json::object();
        o.set("city", w.city.clone())
            .set("temp_c", f64::from(w.temp_c))
            .set("condition", w.condition.clone())
            .set("uv", f64::from(w.uv_index))
            .set("wind", f64::from(w.wind_kmh))
            .set("epoch", w.fetched_epoch_s as f64);
        w_map.set(k.clone(), o);
    }
    root.set("weather", w_map);
    let _ = crate::fileio::write_json(&dir.join("widget-cache.json"), &root);
}

fn net_feed_loop(shared: Arc<(Mutex<NetFeedShared>, Condvar)>, gen: Arc<AtomicU64>) {
    loop {
        let (need_w, city, force_w, need_t, syms, force_t) = {
            let mut s = shared.0.lock().unwrap();
            if s.stop {
                return;
            }
            let w_stale = s.weather_needed && {
                let k = s.weather_query.to_ascii_lowercase();
                s.force_weather
                    || s.weather
                        .get(&k)
                        .is_none_or(|w| unix_now_secs().saturating_sub(w.fetched_epoch_s) >= 1800)
            };
            let t_stale = s.ticker_needed && {
                let k = normalize_ticker_key(&s.ticker_query);
                s.force_ticker
                    || s.tickers
                        .get(&k)
                        .is_none_or(|(ep, _)| unix_now_secs().saturating_sub(*ep) >= 300)
            };
            if !w_stale && !t_stale {
                let wait = if s.weather_needed || s.ticker_needed {
                    Duration::from_secs(60)
                } else {
                    Duration::from_secs(300)
                };
                let (guard, _) = shared.1.wait_timeout(s, wait).unwrap();
                s = guard;
                if s.stop {
                    return;
                }
            }
            let fw = std::mem::take(&mut s.force_weather);
            let ft = std::mem::take(&mut s.force_ticker);
            (
                s.weather_needed,
                s.weather_query.clone(),
                fw,
                s.ticker_needed,
                s.ticker_query.clone(),
                ft,
            )
        };

        let mut updated = false;
        let now_s = unix_now_secs();
        if need_w {
            let key = city.to_ascii_lowercase();
            let should_fetch = force_w
                || shared
                    .0
                    .lock()
                    .unwrap()
                    .weather
                    .get(&key)
                    .is_none_or(|w| now_s.saturating_sub(w.fetched_epoch_s) >= 1800);
            if should_fetch {
                if let Ok(data) = fetch_open_meteo_weather(&city) {
                    let mut s = shared.0.lock().unwrap();
                    s.weather.insert(key, data);
                    save_net_cache(&s);
                    updated = true;
                }
            }
        }
        if need_t {
            let key = normalize_ticker_key(&syms);
            let should_fetch = force_t
                || shared
                    .0
                    .lock()
                    .unwrap()
                    .tickers
                    .get(&key)
                    .is_none_or(|(ep, _)| now_s.saturating_sub(*ep) >= 300);
            if should_fetch {
                let quotes = fetch_ticker_quotes(&syms);
                if quotes.iter().any(|q| q.ok) {
                    let mut s = shared.0.lock().unwrap();
                    s.tickers.insert(key, (now_s, quotes));
                    updated = true;
                }
            }
        }
        if updated {
            let mut s = shared.0.lock().unwrap();
            s.generation = s.generation.wrapping_add(1);
            gen.fetch_add(1, Ordering::Release);
        } else {
            // Brief backoff before rechecking stale schedule
            let (guard, _) = shared
                .1
                .wait_timeout(shared.0.lock().unwrap(), Duration::from_secs(30))
                .unwrap();
            if guard.stop {
                return;
            }
        }
    }
}

struct WinHttpGuard(*mut c_void);
impl Drop for WinHttpGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn http_get_json(host: &str, path: &str) -> Result<Json> {
    let ua_w = to_wide("LiteWallpaper-Widgets/2.1");
    let verb_w = to_wide("GET");
    let host_w = to_wide(host);
    let path_w = to_wide(path);
    let headers_w = to_wide("Accept: application/json\r\n");

    let session_raw =
        unsafe { WinHttpOpen(PCWSTR(ua_w.as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0) };
    if session_raw.is_null() {
        return Err(Error::new("WinHttpOpen"));
    }
    let session = WinHttpGuard(session_raw);
    unsafe {
        let _ = WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 5000);
    }
    let conn_raw = unsafe { WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), 443, 0) };
    if conn_raw.is_null() {
        return Err(Error::new("WinHttpConnect"));
    }
    let conn = WinHttpGuard(conn_raw);
    let req_raw = unsafe {
        WinHttpOpenRequest(
            conn.0,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if req_raw.is_null() {
        return Err(Error::new("WinHttpOpenRequest"));
    }
    let req = WinHttpGuard(req_raw);
    unsafe {
        WinHttpSendRequest(req.0, Some(&headers_w[..headers_w.len() - 1]), None, 0, 0, 0)
            .map_err(|_| Error::new("WinHttpSendRequest"))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut())
            .map_err(|_| Error::new("WinHttpReceiveResponse"))?;
    }
    let mut code = 0u32;
    let mut code_len = 4u32;
    let mut idx = 0u32;
    unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut code as *mut u32).cast()),
            &mut code_len,
            &mut idx,
        )
        .map_err(|_| Error::new("WinHttpQueryHeaders"))?;
    }
    if code != 200 {
        return Err(Error::new(format!("HTTP {code}")));
    }
    let mut body = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        unsafe {
            WinHttpReadData(req.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read)
                .map_err(|_| Error::new("WinHttpReadData"))?;
        }
        if read == 0 {
            break;
        }
        let take = (read as usize).min(65536usize.saturating_sub(body.len()));
        body.extend_from_slice(&chunk[..take]);
        if body.len() >= 65536 {
            break;
        }
    }
    let txt = String::from_utf8(body).map_err(|_| Error::new("invalid utf8"))?;
    Json::parse(&txt).map_err(Error::new)
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn fetch_open_meteo_weather(city_param: &str) -> Result<WeatherData> {
    let (lat, lon, resolved_city) = if city_param.trim().eq_ignore_ascii_case("auto") || city_param.trim().is_empty() {
        if let Ok(geo) = http_get_json("get.geojs.io", "/v1/ip/geo.json") {
            let lat = geo.str_field("latitude").and_then(|s| s.parse::<f64>().ok()).or_else(|| geo.num_field("latitude"));
            let lon = geo.str_field("longitude").and_then(|s| s.parse::<f64>().ok()).or_else(|| geo.num_field("longitude"));
            let city = geo.str_field("city").unwrap_or("Local").to_string();
            match (lat, lon) {
                (Some(la), Some(lo)) => (la, lo, city),
                _ => return Err(Error::new("geo coordinates missing")),
            }
        } else {
            let geo = http_get_json("ipwho.is", "/")?;
            let lat = geo.num_field("latitude").ok_or_else(|| Error::new("lat missing"))?;
            let lon = geo.num_field("longitude").ok_or_else(|| Error::new("lon missing"))?;
            let city = geo.str_field("city").unwrap_or("Local").to_string();
            (lat, lon, city)
        }
    } else {
        let q = percent_encode_query(city_param.trim());
        let doc = http_get_json(
            "geocoding-api.open-meteo.com",
            &format!("/v1/search?name={q}&count=1&language=en&format=json"),
        )?;
        let first = doc
            .array_field("results")
            .and_then(|a| a.first())
            .ok_or_else(|| Error::new("city not found"))?;
        let lat = first.num_field("latitude").ok_or_else(|| Error::new("lat missing"))?;
        let lon = first.num_field("longitude").ok_or_else(|| Error::new("lon missing"))?;
        let name = first.str_field("name").unwrap_or(city_param.trim()).to_string();
        (lat, lon, name)
    };

    let forecast_path = format!(
        "/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code,wind_speed_10m&daily=uv_index_max&timezone=auto&forecast_days=1"
    );
    let doc = http_get_json("api.open-meteo.com", &forecast_path)?;
    let cur = doc.get("current").ok_or_else(|| Error::new("current weather missing"))?;
    let temp = cur.num_field("temperature_2m").unwrap_or(0.0) as f32;
    let code = cur.num_field("weather_code").unwrap_or(0.0) as i32;
    let wind = cur.num_field("wind_speed_10m").unwrap_or(0.0) as f32;
    let uv = doc
        .get("daily")
        .and_then(|d| d.array_field("uv_index_max"))
        .and_then(|a| a.first())
        .and_then(Json::as_f64)
        .unwrap_or(0.0) as f32;
    let (cond, glyph) = wmo_weather_info(code);
    Ok(WeatherData {
        city: resolved_city,
        temp_c: temp,
        condition: cond.to_string(),
        glyph,
        uv_index: uv,
        wind_kmh: wind,
        fetched_epoch_s: unix_now_secs(),
    })
}

fn fetch_ticker_quotes(param: &str) -> Vec<TickerQuote> {
    let syms = parse_ticker_symbols(param);
    let mut out = Vec::new();
    for sym in syms {
        let q = if let Some(cg_id) = is_known_crypto_symbol(&sym) {
            fetch_binance_crypto(&sym)
                .or_else(|_| fetch_coingecko_crypto(&sym, cg_id))
                .unwrap_or_else(|_| TickerQuote {
                    symbol: sym.clone(),
                    ..Default::default()
                })
        } else {
            fetch_yahoo_stock(&sym).unwrap_or_else(|_| TickerQuote {
                symbol: sym.clone(),
                ..Default::default()
            })
        };
        out.push(q);
    }
    out
}

fn fetch_binance_crypto(sym: &str) -> Result<TickerQuote> {
    let path = format!("/api/v3/ticker/24hr?symbol={}USDT", percent_encode_query(sym));
    let doc = http_get_json("api.binance.com", &path)?;
    let price = doc
        .str_field("lastPrice")
        .and_then(|s| s.parse::<f64>().ok())
        .ok_or_else(|| Error::new("binance price"))?;
    let chg = doc
        .str_field("priceChangePercent")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    Ok(TickerQuote {
        symbol: sym.to_string(),
        price,
        change_pct: chg,
        ok: true,
    })
}

fn fetch_coingecko_crypto(sym: &str, cg_id: &str) -> Result<TickerQuote> {
    let path = format!("/api/v3/simple/price?ids={cg_id}&vs_currencies=usd&include_24hr_change=true");
    let doc = http_get_json("api.coingecko.com", &path)?;
    let inner = doc.get(cg_id).ok_or_else(|| Error::new("cg entry"))?;
    let price = inner.num_field("usd").ok_or_else(|| Error::new("cg price"))?;
    let chg = inner.num_field("usd_24h_change").unwrap_or(0.0);
    Ok(TickerQuote {
        symbol: sym.to_string(),
        price,
        change_pct: chg,
        ok: true,
    })
}

fn fetch_yahoo_stock(sym: &str) -> Result<TickerQuote> {
    let path = format!("/v8/finance/chart/{}?interval=1d&range=2d", percent_encode_query(sym));
    let doc = http_get_json("query1.finance.yahoo.com", &path)?;
    let meta = doc
        .get("chart")
        .and_then(|c| c.array_field("result"))
        .and_then(|a| a.first())
        .and_then(|r| r.get("meta"))
        .ok_or_else(|| Error::new("yahoo meta"))?;
    let price = meta.num_field("regularMarketPrice").ok_or_else(|| Error::new("yahoo price"))?;
    let prev = meta.num_field("chartPreviousClose").unwrap_or(price);
    let chg = if prev > 0.0 {
        ((price - prev) / prev) * 100.0
    } else {
        0.0
    };
    Ok(TickerQuote {
        symbol: sym.to_string(),
        price,
        change_pct: chg,
        ok: true,
    })
}

// ---------------- On-Demand ICMP Ping Worker (`#32`) ----------------

#[derive(Default)]
struct PingShared {
    enabled: bool,
    host: String,
    ping_ms: Option<u32>,
    force: bool,
    stop: bool,
}

pub struct PingWorker {
    shared: Arc<(Mutex<PingShared>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
    gen: Arc<AtomicU64>,
}

impl Default for PingWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl PingWorker {
    pub fn new() -> Self {
        Self {
            shared: Arc::new((Mutex::new(PingShared::default()), Condvar::new())),
            thread: None,
            gen: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn generation(&self) -> u64 {
        self.gen.load(Ordering::Acquire)
    }

    pub fn configure(&mut self, enabled: bool, host: &str) {
        let host_clean = if host.trim().is_empty() {
            "1.1.1.1".to_string()
        } else {
            host.trim().to_string()
        };
        {
            let mut s = self.shared.0.lock().unwrap();
            let changed = s.enabled != enabled || (enabled && s.host != host_clean);
            s.enabled = enabled;
            if enabled {
                s.host = host_clean;
            }
            if changed {
                self.shared.1.notify_one();
            }
        }
        if enabled && self.thread.is_none() {
            let shared_bg = self.shared.clone();
            let gen_bg = self.gen.clone();
            self.thread = Some(
                std::thread::Builder::new()
                    .name("litewall-wgt-ping".into())
                    .spawn(move || ping_loop(shared_bg, gen_bg))
                    .expect("spawn ping worker"),
            );
        }
    }

    pub fn trigger_now(&self) {
        let mut s = self.shared.0.lock().unwrap();
        s.force = true;
        self.shared.1.notify_one();
    }

    pub fn last_ms(&self) -> Option<u32> {
        self.shared.0.lock().unwrap().ping_ms
    }
}

impl Drop for PingWorker {
    fn drop(&mut self) {
        {
            let mut s = self.shared.0.lock().unwrap();
            s.stop = true;
            self.shared.1.notify_all();
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

type IcmpCreateFn = unsafe extern "system" fn() -> HANDLE;
type IcmpCloseFn = unsafe extern "system" fn(HANDLE) -> i32;
type IcmpSendFn =
    unsafe extern "system" fn(HANDLE, u32, *const c_void, u16, *const c_void, *mut c_void, u32, u32) -> u32;

fn icmp_fns() -> Option<(IcmpCreateFn, IcmpCloseFn, IcmpSendFn)> {
    static ICMP: OnceLock<Option<(usize, usize, usize)>> = OnceLock::new();
    let fns = ICMP
        .get_or_init(|| unsafe {
            let m = GetModuleHandleW(windows::core::w!("iphlpapi.dll"))
                .or_else(|_| LoadLibraryW(windows::core::w!("iphlpapi.dll")))
                .ok()?;
            let create = GetProcAddress(m, PCSTR(c"IcmpCreateFile".as_ptr().cast()))? as usize;
            let close = GetProcAddress(m, PCSTR(c"IcmpCloseHandle".as_ptr().cast()))? as usize;
            let send = GetProcAddress(m, PCSTR(c"IcmpSendEcho".as_ptr().cast()))? as usize;
            Some((create, close, send))
        })
        .as_ref()
        .copied()?;
    unsafe {
        Some((
            std::mem::transmute::<usize, IcmpCreateFn>(fns.0),
            std::mem::transmute::<usize, IcmpCloseFn>(fns.1),
            std::mem::transmute::<usize, IcmpSendFn>(fns.2),
        ))
    }
}

fn parse_ipv4_nbo(s: &str) -> u32 {
    let parts: Vec<u8> = s
        .trim()
        .split('.')
        .filter_map(|p| p.parse::<u8>().ok())
        .collect();
    if parts.len() == 4 {
        u32::from_le_bytes([parts[0], parts[1], parts[2], parts[3]])
    } else {
        u32::from_le_bytes([1, 1, 1, 1])
    }
}

fn ping_loop(shared: Arc<(Mutex<PingShared>, Condvar)>, gen: Arc<AtomicU64>) {
    loop {
        let (enabled, host) = {
            let mut s = shared.0.lock().unwrap();
            if s.stop {
                return;
            }
            if !s.enabled {
                let (guard, _) = shared.1.wait_timeout(s, Duration::from_secs(60)).unwrap();
                s = guard;
                if s.stop {
                    return;
                }
            }
            s.force = false;
            (s.enabled, s.host.clone())
        };
        if enabled {
            let ms = send_icmp_echo_once(&host);
            let mut s = shared.0.lock().unwrap();
            s.ping_ms = ms;
            gen.fetch_add(1, Ordering::Release);
            let wait = if s.force {
                Duration::from_millis(50)
            } else {
                Duration::from_secs(5)
            };
            let (guard, _) = shared.1.wait_timeout(s, wait).unwrap();
            if guard.stop {
                return;
            }
        }
    }
}

fn send_icmp_echo_once(host: &str) -> Option<u32> {
    let (create_fn, close_fn, send_fn) = icmp_fns()?;
    let handle = unsafe { create_fn() };
    if handle.is_invalid() || handle.0.is_null() {
        return None;
    }
    let addr = parse_ipv4_nbo(host);
    let payload = [0x4Cu8; 16];
    let mut reply = [0u8; 128];
    let count = unsafe {
        send_fn(
            handle,
            addr,
            payload.as_ptr().cast(),
            payload.len() as u16,
            std::ptr::null(),
            reply.as_mut_ptr().cast(),
            reply.len() as u32,
            1200,
        )
    };
    unsafe {
        let _ = close_fn(handle);
    }
    if count > 0 {
        let status = u32::from_le_bytes([reply[4], reply[5], reply[6], reply[7]]);
        let rtt = u32::from_le_bytes([reply[8], reply[9], reply[10], reply[11]]);
        if status == 0 {
            return Some(rtt);
        }
    }
    None
}

// ---------------- WASAPI Loopback Audio Spectrum (`#25`, `#26`) ----------------

pub const SPECTRUM_BANDS: usize = 32;

pub struct AudioSpectrumWorker {
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    bands: Arc<Mutex<[f32; SPECTRUM_BANDS]>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Default for AudioSpectrumWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioSpectrumWorker {
    pub fn new() -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(false)),
            stop: Arc::new(AtomicBool::new(false)),
            active: Arc::new(AtomicBool::new(false)),
            bands: Arc::new(Mutex::new([0.0; SPECTRUM_BANDS])),
            thread: None,
        }
    }

    pub fn set_enabled(&mut self, enable: bool) {
        self.enabled.store(enable, Ordering::Release);
        if enable && self.thread.is_none() {
            self.stop.store(false, Ordering::Release);
            let en = self.enabled.clone();
            let st = self.stop.clone();
            let act = self.active.clone();
            let bnd = self.bands.clone();
            self.thread = Some(
                std::thread::Builder::new()
                    .name("litewall-wasapi-fft".into())
                    .spawn(move || wasapi_loop(en, st, act, bnd))
                    .expect("spawn wasapi spectrum"),
            );
        } else if !enable && self.thread.is_some() {
            self.stop.store(true, Ordering::Release);
            if let Some(h) = self.thread.take() {
                let _ = h.join();
            }
            self.active.store(false, Ordering::Release);
            *self.bands.lock().unwrap() = [0.0; SPECTRUM_BANDS];
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    pub fn bands(&self) -> [f32; SPECTRUM_BANDS] {
        *self.bands.lock().unwrap()
    }
}

impl Drop for AudioSpectrumWorker {
    fn drop(&mut self) {
        self.set_enabled(false);
    }
}

struct MtaComGuard(bool);
impl MtaComGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}
impl Drop for MtaComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn wasapi_loop(
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    bands_out: Arc<Mutex<[f32; SPECTRUM_BANDS]>>,
) {
    let _com = MtaComGuard::enter();
    let mut ring = [0.0f32; 512];
    let mut ring_pos = 0usize;
    let mut smoothed = [0.0f32; SPECTRUM_BANDS];

    while !stop.load(Ordering::Acquire) {
        if !enabled.load(Ordering::Acquire) {
            active.store(false, Ordering::Release);
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        let session_res = run_wasapi_capture_session(
            &enabled,
            &stop,
            &active,
            &bands_out,
            &mut ring,
            &mut ring_pos,
            &mut smoothed,
        );
        active.store(false, Ordering::Release);
        if stop.load(Ordering::Acquire) {
            break;
        }
        if session_res.is_err() {
            std::thread::sleep(Duration::from_millis(600));
        } else {
            std::thread::sleep(Duration::from_millis(120));
        }
    }
}

fn read_endpoint_id(device: &windows::Win32::Media::Audio::IMMDevice) -> Option<String> {
    let pwstr = unsafe { device.GetId() }.ok()?;
    let id = unsafe { pwstr.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(pwstr.0.cast())) };
    id
}

fn run_wasapi_capture_session(
    enabled: &AtomicBool,
    stop: &AtomicBool,
    active: &AtomicBool,
    bands_out: &Mutex<[f32; SPECTRUM_BANDS]>,
    ring: &mut [f32; 512],
    ring_pos: &mut usize,
    smoothed: &mut [f32; SPECTRUM_BANDS],
) -> Result<()> {
    let enum_obj: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|_| Error::new("MMDeviceEnumerator"))?;
    let device = unsafe { enum_obj.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|_| Error::new("GetDefaultAudioEndpoint"))?;
    let endpoint_id = read_endpoint_id(&device);
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|_| Error::new("Activate IAudioClient"))?;

    let fmt_ptr = unsafe { client.GetMixFormat() }.map_err(|_| Error::new("GetMixFormat"))?;
    struct MixFmtGuard(*mut WAVEFORMATEX);
    impl Drop for MixFmtGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CoTaskMemFree(Some(self.0.cast())) };
            }
        }
    }
    let _fmt_guard = MixFmtGuard(fmt_ptr);
    let wf = unsafe { *fmt_ptr };
    let channels = wf.nChannels.max(1) as usize;
    let bits = wf.wBitsPerSample;
    let is_float = if wf.wFormatTag == 3 {
        true
    } else if wf.wFormatTag == 0xFFFE && wf.cbSize >= 22 {
        let ext = unsafe { *(fmt_ptr as *const WAVEFORMATEXTENSIBLE) };
        // KSDATAFORMAT_SUBTYPE_IEEE_FLOAT = {00000003-0000-0010-8000-00aa00389b71}
        ext.SubFormat.data1 == 3
    } else {
        false
    };

    unsafe {
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                400_000, // 40ms
                0,
                fmt_ptr,
                None,
            )
            .map_err(|_| Error::new("IAudioClient::Initialize"))?;
    }
    let capture: IAudioCaptureClient =
        unsafe { client.GetService() }.map_err(|_| Error::new("GetService IAudioCaptureClient"))?;
    unsafe { client.Start() }.map_err(|_| Error::new("IAudioClient::Start"))?;

    let mut last_sound: Option<Instant> = None;
    let mut last_fft = Instant::now();
    let mut last_endpoint_check = Instant::now();

    while !stop.load(Ordering::Acquire) && enabled.load(Ordering::Acquire) {
        let mut pkt_frames = unsafe { capture.GetNextPacketSize() }
            .map_err(|_| Error::new("GetNextPacketSize failed"))?;
        let mut had_signal = false;

        while pkt_frames > 0 {
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut num_frames = 0u32;
            let mut flags = 0u32;
            let hr = unsafe {
                capture.GetBuffer(&mut data, &mut num_frames, &mut flags, None, None)
            };
            if hr.is_err() {
                return Err(Error::new("GetBuffer failed"));
            }
            let silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data.is_null();
            if !silent && num_frames > 0 {
                let mut peak = 0.0f32;
                let n = num_frames as usize;
                if is_float && bits == 32 {
                    let samples =
                        unsafe { std::slice::from_raw_parts(data as *const f32, n * channels) };
                    for frame in samples.chunks_exact(channels) {
                        let mono: f32 = frame.iter().copied().sum::<f32>() / (channels as f32);
                        peak = peak.max(mono.abs());
                        ring[*ring_pos] = mono;
                        *ring_pos = (*ring_pos + 1) & 511;
                    }
                } else if !is_float && bits == 32 {
                    let samples =
                        unsafe { std::slice::from_raw_parts(data as *const i32, n * channels) };
                    for frame in samples.chunks_exact(channels) {
                        let mono: f32 = frame
                            .iter()
                            .map(|&s| (s as f32) / 2_147_483_648.0)
                            .sum::<f32>()
                            / (channels as f32);
                        peak = peak.max(mono.abs());
                        ring[*ring_pos] = mono;
                        *ring_pos = (*ring_pos + 1) & 511;
                    }
                } else if !is_float && bits == 24 {
                    let bytes =
                        unsafe { std::slice::from_raw_parts(data, n * channels * 3) };
                    for frame in bytes.chunks_exact(channels * 3) {
                        let mut sum = 0.0f32;
                        for s in frame.chunks_exact(3) {
                            let v = ((i32::from(s[0]))
                                | (i32::from(s[1]) << 8)
                                | (i32::from(s[2] as i8) << 16))
                                as f32;
                            sum += v / 8_388_608.0;
                        }
                        let mono = sum / (channels as f32);
                        peak = peak.max(mono.abs());
                        ring[*ring_pos] = mono;
                        *ring_pos = (*ring_pos + 1) & 511;
                    }
                } else if bits == 16 {
                    let samples =
                        unsafe { std::slice::from_raw_parts(data as *const i16, n * channels) };
                    for frame in samples.chunks_exact(channels) {
                        let mono: f32 = frame
                            .iter()
                            .map(|&s| f32::from(s) / 32768.0)
                            .sum::<f32>()
                            / (channels as f32);
                        peak = peak.max(mono.abs());
                        ring[*ring_pos] = mono;
                        *ring_pos = (*ring_pos + 1) & 511;
                    }
                }
                if peak >= 0.0012 {
                    had_signal = true;
                }
            }
            unsafe { capture.ReleaseBuffer(num_frames) }
                .map_err(|_| Error::new("ReleaseBuffer failed"))?;
            pkt_frames = unsafe { capture.GetNextPacketSize() }
                .map_err(|_| Error::new("GetNextPacketSize failed"))?;
        }

        if had_signal {
            last_sound = Some(Instant::now());
            active.store(true, Ordering::Release);
        }

        let is_now_active =
            last_sound.is_some_and(|t| t.elapsed() < Duration::from_millis(1200));
        if is_now_active {
            if last_fft.elapsed() >= Duration::from_millis(28) {
                last_fft = Instant::now();
                compute_32_bands(ring, *ring_pos, smoothed);
                *bands_out.lock().unwrap() = *smoothed;
            }
            std::thread::sleep(Duration::from_millis(22));
        } else {
            if active.load(Ordering::Acquire) {
                active.store(false, Ordering::Release);
                *smoothed = [0.0; SPECTRUM_BANDS];
                *bands_out.lock().unwrap() = [0.0; SPECTRUM_BANDS];
            }
            if last_endpoint_check.elapsed() >= Duration::from_millis(1500) {
                last_endpoint_check = Instant::now();
                if let Ok(cur_dev) = unsafe { enum_obj.GetDefaultAudioEndpoint(eRender, eConsole) }
                {
                    let cur_id = read_endpoint_id(&cur_dev);
                    if cur_id != endpoint_id {
                        let _ = unsafe { client.Stop() };
                        return Ok(());
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(65));
        }
    }
    let _ = unsafe { client.Stop() };
    Ok(())
}

fn compute_32_bands(ring: &[f32; 512], pos: usize, smoothed: &mut [f32; SPECTRUM_BANDS]) {
    const N: usize = 512;
    let mut re = [0.0f32; N];
    let mut im = [0.0f32; N];
    for i in 0..N {
        let sample = ring[(pos + i) & (N - 1)];
        // Hann window
        let win = 0.5 * (1.0 - (2.0 * PI * (i as f32) / ((N - 1) as f32)).cos());
        re[i] = sample * win;
    }

    // In-place radix-2 Cooley-Tukey FFT
    let mut j = 0usize;
    for i in 1..N {
        let mut bit = N >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= N {
        let half = len >> 1;
        let ang = -2.0 * PI / (len as f32);
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        let mut i = 0usize;
        while i < N {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let t_re = re[i + k + half] * w_re - im[i + k + half] * w_im;
                let t_im = re[i + k + half] * w_im + im[i + k + half] * w_re;
                re[i + k] = u_re + t_re;
                im[i + k] = u_im + t_im;
                re[i + k + half] = u_re - t_re;
                im[i + k + half] = u_im - t_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            i += len;
        }
        len <<= 1;
    }

    // Group 256 bins into 32 log-spaced bands
    for b in 0..SPECTRUM_BANDS {
        let f0 = ((b as f32) / (SPECTRUM_BANDS as f32)).powf(1.85) * 180.0;
        let f1 = (((b + 1) as f32) / (SPECTRUM_BANDS as f32)).powf(1.85) * 180.0;
        let lo = (f0 as usize).clamp(1, 250);
        let hi = ((f1.ceil() as usize).max(lo + 1)).min(255);
        let mut sum = 0.0f32;
        for bin in lo..hi {
            sum += (re[bin] * re[bin] + im[bin] * im[bin]).sqrt();
        }
        let mag = sum / ((hi - lo) as f32);
        let db = (20.0 * (mag / 32.0 + 1e-5).log10() + 44.0) / 36.0;
        let norm = db.clamp(0.0, 1.0);
        let target = if norm > smoothed[b] {
            smoothed[b] * 0.35 + norm * 0.65
        } else {
            smoothed[b] * 0.78 + norm * 0.22
        };
        smoothed[b] = target;
    }
}

// ---------------- Windows GSMTC Media Session Worker (`#27`) ----------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaSessionInfo {
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub progress: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum MediaAction {
    PlayPause,
    Next,
    Prev,
}

#[derive(Default)]
struct MediaShared {
    enabled: bool,
    info: MediaSessionInfo,
    pending: VecDeque<MediaAction>,
    stop: bool,
}

pub struct MediaSessionWorker {
    shared: Arc<(Mutex<MediaShared>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
    gen: Arc<AtomicU64>,
}

impl Default for MediaSessionWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaSessionWorker {
    pub fn new() -> Self {
        Self {
            shared: Arc::new((Mutex::new(MediaShared::default()), Condvar::new())),
            thread: None,
            gen: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn generation(&self) -> u64 {
        self.gen.load(Ordering::Acquire)
    }

    pub fn set_enabled(&mut self, enable: bool) {
        {
            let mut s = self.shared.0.lock().unwrap();
            let changed = s.enabled != enable;
            s.enabled = enable;
            if changed {
                self.shared.1.notify_one();
            }
        }
        if enable && self.thread.is_none() {
            let sb = self.shared.clone();
            let gb = self.gen.clone();
            self.thread = Some(
                std::thread::Builder::new()
                    .name("litewall-gsmtc".into())
                    .spawn(move || media_session_loop(sb, gb))
                    .expect("spawn gsmtc worker"),
            );
        }
    }

    pub fn send_action(&self, action: MediaAction) {
        let mut s = self.shared.0.lock().unwrap();
        s.pending.push_back(action);
        self.shared.1.notify_one();
    }

    pub fn info(&self) -> MediaSessionInfo {
        self.shared.0.lock().unwrap().info.clone()
    }
}

impl Drop for MediaSessionWorker {
    fn drop(&mut self) {
        {
            let mut s = self.shared.0.lock().unwrap();
            s.stop = true;
            self.shared.1.notify_all();
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

fn media_session_loop(shared: Arc<(Mutex<MediaShared>, Condvar)>, gen: Arc<AtomicU64>) {
    let _com = MtaComGuard::enter();
    let mut manager: Option<windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager> = None;

    loop {
        let (enabled, action) = {
            let mut s = shared.0.lock().unwrap();
            if s.stop {
                return;
            }
            if !s.enabled {
                let (guard, _) = shared.1.wait_timeout(s, Duration::from_secs(60)).unwrap();
                s = guard;
                if s.stop {
                    return;
                }
            }
            let act = s.pending.pop_front();
            (s.enabled, act)
        };

        if !enabled {
            continue;
        }

        if manager.is_none() {
            if let Ok(op) = windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
                manager = op.join().ok();
            }
        }

        if let Some(act) = action {
            let mut handled = false;
            if let Some(mgr) = &manager {
                if let Ok(session) = mgr.GetCurrentSession() {
                    let res = match act {
                        MediaAction::PlayPause => session.TryTogglePlayPauseAsync().and_then(|o| o.join()),
                        MediaAction::Next => session.TrySkipNextAsync().and_then(|o| o.join()),
                        MediaAction::Prev => session.TrySkipPreviousAsync().and_then(|o| o.join()),
                    };
                    handled = res.is_ok();
                }
            }
            if !handled {
                match act {
                    MediaAction::PlayPause => send_vk_tap(VK_MEDIA_PLAY_PAUSE),
                    MediaAction::Next => send_vk_tap(VK_MEDIA_NEXT_TRACK),
                    MediaAction::Prev => send_vk_tap(VK_MEDIA_PREV_TRACK),
                }
            }
        }

        let mut next_info = MediaSessionInfo::default();
        if let Some(mgr) = &manager {
            if let Ok(session) = mgr.GetCurrentSession() {
                next_info.active = true;
                if let Ok(pb) = session.GetPlaybackInfo() {
                    if let Ok(st) = pb.PlaybackStatus() {
                        next_info.playing =
                            st == windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
                    }
                }
                if let Ok(props_op) = session.TryGetMediaPropertiesAsync() {
                    if let Ok(props) = props_op.join() {
                        next_info.title = props.Title().map(|h| h.to_string_lossy()).unwrap_or_default();
                        next_info.artist = props.Artist().map(|h| h.to_string_lossy()).unwrap_or_default();
                    }
                }
                if let Ok(tl) = session.GetTimelineProperties() {
                    let start = tl.StartTime().map(|d| d.Duration).unwrap_or(0);
                    let end = tl.EndTime().map(|d| d.Duration).unwrap_or(0);
                    let pos = tl.Position().map(|d| d.Duration).unwrap_or(0);
                    if end > start {
                        next_info.progress = ((pos - start) as f32 / (end - start) as f32).clamp(0.0, 1.0);
                    }
                }
            }
        }

        {
            let mut s = shared.0.lock().unwrap();
            if s.info != next_info {
                s.info = next_info;
                gen.fetch_add(1, Ordering::Release);
            }
            if !s.pending.is_empty() {
                continue;
            }
            let (guard, _) = shared.1.wait_timeout(s, Duration::from_millis(900)).unwrap();
            if guard.stop {
                return;
            }
        }
    }
}

// ---------------- Spotlight Search & App Indexer (`#20`) ----------------

#[derive(Clone, Debug)]
pub struct SpotlightResult {
    pub title: String,
    pub subtitle: String,
    pub target: String,
    pub is_math: bool,
}

#[derive(Default)]
pub struct SpotlightProvider {
    apps: Vec<(String, String)>,
    indexed: bool,
}

impl SpotlightProvider {
    pub fn ensure_indexed(&mut self) {
        if self.indexed {
            return;
        }
        self.indexed = true;
        let mut seen = HashSet::new();
        for env_key in ["ProgramData", "APPDATA"] {
            if let Ok(base) = std::env::var(env_key) {
                let root = PathBuf::from(base)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs");
                collect_shortcuts_recursive(&root, 0, &mut self.apps, &mut seen);
            }
        }
        // Built-in core tools
        for (name, target) in [
            ("File Explorer", "explorer.exe"),
            ("Windows Terminal", "wt.exe"),
            ("Task Manager", "taskmgr.exe"),
            ("Windows Settings", "ms-settings:"),
            ("Notepad", "notepad.exe"),
            ("Calculator", "calc.exe"),
            ("Control Panel", "control.exe"),
        ] {
            let key = name.to_ascii_lowercase();
            if seen.insert(key) {
                self.apps.push((name.into(), target.into()));
            }
        }
        self.apps.sort_by(|a, b| a.0.cmp(&b.0));
    }

    pub fn query(&mut self, raw: &str) -> Vec<SpotlightResult> {
        let q = raw.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();

        if let Some(val) = eval_spotlight_math(q) {
            let formatted = format_math_result(val);
            results.push(SpotlightResult {
                title: format!("= {formatted}"),
                subtitle: "Calculator result".into(),
                target: format!("math:{formatted}"),
                is_math: true,
            });
        }

        let ql = q.to_ascii_lowercase();
        if ql.starts_with("http://") || ql.starts_with("https://") || Path::new(q).exists() {
            results.push(SpotlightResult {
                title: q.to_string(),
                subtitle: if Path::new(q).exists() {
                    "Open local path"
                } else {
                    "Open URL in browser"
                }
                .into(),
                target: q.to_string(),
                is_math: false,
            });
        }

        self.ensure_indexed();
        let mut prefix_matches = Vec::new();
        let mut contains_matches = Vec::new();
        for (name, path) in &self.apps {
            let nl = name.to_ascii_lowercase();
            if nl.starts_with(&ql) {
                prefix_matches.push((name, path));
            } else if nl.contains(&ql) {
                contains_matches.push((name, path));
            }
        }
        for (name, path) in prefix_matches.into_iter().chain(contains_matches) {
            if results.len() >= 4 {
                break;
            }
            results.push(SpotlightResult {
                title: name.clone(),
                subtitle: "Application".into(),
                target: path.clone(),
                is_math: false,
            });
        }

        if results.len() < 5 {
            results.push(SpotlightResult {
                title: format!("Search Web: {q}"),
                subtitle: "Open in default browser".into(),
                target: format!("https://www.google.com/search?q={}", percent_encode_query(q)),
                is_math: false,
            });
        }
        results
    }

    pub fn execute(owner: HWND, res: &SpotlightResult) {
        if res.is_math {
            return;
        }
        let t = res.target.trim();
        if t == "wt.exe" {
            let exe = terminal_exe_path();
            let _ = shell_open(owner, "open", &exe, "");
            return;
        }
        if t.starts_with("http://") || t.starts_with("https://") {
            if let Some(browser) = default_browser_exe() {
                if shell_open(owner, "open", &browser, t).is_ok() {
                    return;
                }
            }
        }
        let _ = shell_open(owner, "open", t, "");
    }
}

fn collect_shortcuts_recursive(
    dir: &Path,
    depth: u8,
    out: &mut Vec<(String, String)>,
    seen: &mut HashSet<String>,
) {
    if depth > 4 || out.len() >= 400 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_shortcuts_recursive(&p, depth + 1, out, seen);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("exe"))
        {
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let lower = stem.to_ascii_lowercase();
            if lower.contains("uninstall") || lower.contains("readme") || lower.contains("help") {
                continue;
            }
            if seen.insert(lower) {
                out.push((stem.to_string(), p.to_string_lossy().to_string()));
            }
        }
    }
}

// ---------------- Polaroid Photo Frame Cache (`#18`) ----------------

struct PhotoEntry {
    paths: Vec<PathBuf>,
    idx: usize,
    still: Option<Arc<Still>>,
}

#[derive(Default)]
pub struct PhotoFrameCache {
    entries: HashMap<String, PhotoEntry>,
}

impl PhotoFrameCache {
    pub fn get_photo(&mut self, param: &str, fallback_poster: &str, advance_step: bool) -> (String, Option<Arc<Still>>) {
        let source = if !param.trim().is_empty() {
            param.trim().to_string()
        } else if !fallback_poster.trim().is_empty() {
            fallback_poster.trim().to_string()
        } else {
            return ("Add Photo Path".into(), None);
        };

        let entry = self.entries.entry(source.clone()).or_insert_with(|| PhotoEntry {
            paths: collect_photo_paths(Path::new(&source)),
            idx: 0,
            still: None,
        });
        if entry.paths.is_empty() {
            entry.paths = collect_photo_paths(Path::new(&source));
            entry.idx = 0;
            entry.still = None;
        }
        if entry.paths.is_empty() {
            return ("No Photo Found".into(), None);
        }
        if advance_step && entry.paths.len() > 1 {
            entry.idx = (entry.idx + 1) % entry.paths.len();
            entry.still = None;
        }
        if entry.still.is_none() {
            let path = &entry.paths[entry.idx];
            if let Ok(mut still) = imaging::read_still(path, 320, 240) {
                premultiply_still_inplace(&mut still);
                entry.still = Some(Arc::new(still));
            }
        }
        let is_fallback = param.trim().is_empty();
        let raw_stem = entry.paths[entry.idx]
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Memories");
        let caption = clean_photo_caption(raw_stem, is_fallback);
        (caption, entry.still.clone())
    }
}

fn clean_photo_caption(stem: &str, is_fallback: bool) -> String {
    let trimmed = stem.trim();
    if is_fallback
        || trimmed.starts_with("poster-")
        || trimmed.starts_with("thumb-")
        || (trimmed.contains('{') && trimmed.contains('}'))
    {
        return "Active Wallpaper".into();
    }
    let normalized = trimmed
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if normalized.is_empty() {
        return "Memories".into();
    }
    let mut out = String::new();
    for ch in normalized.chars().take(28) {
        out.push(ch);
    }
    out
}

fn collect_photo_paths(p: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if p.is_file() {
        out.push(p.to_path_buf());
    } else if p.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                let fp = e.path();
                if fp.is_file()
                    && fp.extension().and_then(|x| x.to_str()).is_some_and(|ext| {
                        matches!(
                            ext.to_ascii_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "bmp" | "webp"
                        )
                    })
                {
                    out.push(fp);
                    if out.len() >= 64 {
                        break;
                    }
                }
            }
        }
        out.sort();
    }
    out
}

fn premultiply_still_inplace(still: &mut Still) {
    if still.premultiplied {
        return;
    }
    for px in still.pixels.chunks_exact_mut(4) {
        let a = u16::from(px[3]);
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            px[0] = ((u16::from(px[0]) * a + 127) / 255) as u8;
            px[1] = ((u16::from(px[1]) * a + 127) / 255) as u8;
            px[2] = ((u16::from(px[2]) * a + 127) / 255) as u8;
        }
    }
    still.premultiplied = true;
}

// ---------------- App Dock Adapter (`#22`) ----------------

pub fn dock_entry_to_radial(idx: usize, label: &str, target: &str) -> RadialItem {
    let t = target.trim();
    let lower = t.to_ascii_lowercase();
    let (kind, normalized_target) = if lower == "explorer.exe" || lower == "explorer" {
        ("action", "action:explorer".to_string())
    } else if lower == "wt.exe" || lower == "terminal" {
        ("action", "action:terminal".to_string())
    } else if lower == "notepad.exe" || lower == "notepad" {
        ("action", "action:notepad".to_string())
    } else if lower == "calc.exe" || lower == "calc" {
        ("action", "action:calc".to_string())
    } else if lower == "ms-settings:" || lower == "settings" {
        ("action", "action:settings".to_string())
    } else if lower == "taskmgr.exe" || lower == "taskmgr" {
        ("action", "action:taskmgr".to_string())
    } else if lower.starts_with("https://") {
        ("url", t.to_string())
    } else if Path::new(t).is_dir() {
        ("folder", t.to_string())
    } else {
        ("app", t.to_string())
    };
    RadialItem::new(&format!("dock_{idx}"), label, &normalized_target, "", kind)
}

pub fn launch_dock_target(label: &str, target: &str, owner: HWND) {
    let item = dock_entry_to_radial(0, label, target);
    if launch_radial_item(&item, owner).is_err() {
        let _ = shell_open(owner, "open", target.trim(), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_display_specs_and_power_read_live_hardware() {
        let drives = scan_fixed_drives("");
        assert!(!drives.is_empty(), "Expected at least C: fixed drive");
        assert!(drives.iter().any(|d| d.letter == "C:" && d.total_gb > 0));

        let disp = read_primary_display_mode();
        assert!(disp.width >= 640 && disp.height >= 480 && disp.hz >= 30);

        let mut tel = SystemTelemetry::new();
        let specs = read_hardware_specs(&mut tel);
        assert!(!specs.cpu_name.is_empty());
        assert!(specs.cores >= 1 && specs.threads >= specs.cores);
        assert!(specs.ram_total_gb > 1.0);
        assert!(system_uptime_secs() > 0);

        let pwr = read_power_snapshot(false);
        assert!(pwr.battery_pct <= 100);
    }

    #[test]
    fn spotlight_indexes_and_evaluates_math() {
        let mut sp = SpotlightProvider::default();
        let res = sp.query("=24*365");
        assert!(!res.is_empty());
        assert_eq!(res[0].title, "= 8760");
        assert!(res[0].is_math);

        let apps = sp.query("notepad");
        assert!(apps.iter().any(|r| r.title.to_ascii_lowercase().contains("notepad")));
    }

    #[test]
    fn fft_32_bands_produces_bounded_output() {
        let mut ring = [0.0f32; 512];
        for (i, s) in ring.iter_mut().enumerate() {
            *s = (2.0 * PI * 16.0 * (i as f32) / 512.0).sin() * 0.5;
        }
        let mut smoothed = [0.0f32; SPECTRUM_BANDS];
        compute_32_bands(&ring, 0, &mut smoothed);
        assert!(smoothed.iter().all(|v| (0.0..=1.0).contains(v)));
        assert!(smoothed.iter().any(|&v| v > 0.25));
    }
}
