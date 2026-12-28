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
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{implement, GUID, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, PROPERTYKEY, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateDCW, DeleteDC, EnumDisplayMonitors, EnumDisplaySettingsW, GetDC, GetMonitorInfoW,
    MonitorFromPoint, ReleaseDC, DEVMODEW, ENUM_CURRENT_SETTINGS, HDC, HMONITOR, MONITORINFO,
    MONITORINFOEXW, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
    IAudioMeterInformation,
};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, AUDCLNT_BUFFERFLAGS_SILENT,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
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
    GetLogicalProcessorInformation, GetSystemInfo, GetSystemTimeAsFileTime, GetTickCount64,
    GlobalMemoryStatusEx,
    RelationProcessorCore, MEMORYSTATUSEX, SYSTEM_INFO, SYSTEM_LOGICAL_PROCESSOR_INFORMATION,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
    VK_SNAPSHOT,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindow, IsWindowVisible, PostMessageW, SendMessageTimeoutW,
    GW_CHILD, HWND_BROADCAST, SC_MONITORPOWER, SMTO_ABORTIFHUNG, WM_COMMAND, WM_SYSCOMMAND,
};

const SYSTEM_BATTERY_STATE_LEVEL: i32 = 5;
/// Windows Display power-setting subgroup (`SUB_VIDEO`).
pub const GUID_VIDEO_SUBGROUP: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
/// Windows Display brightness power setting (`VIDEONORMALLEVEL`).
pub const GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS: GUID =
    GUID::from_u128(0xaded5e82_b909_4619_9949_f5d71dac0bcb);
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

fn default_endpoint_volume(flow: windows::Win32::Media::Audio::EDataFlow, read_name: bool) -> Option<(IAudioEndpointVolume, String)> {
    let enum_obj: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
    let device = unsafe { enum_obj.GetDefaultAudioEndpoint(flow, eConsole) }.ok()?;
    let mut friendly = String::new();
    if read_name {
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
    }
    let vol: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None) }.ok()?;
    Some((vol, friendly))
}

pub fn read_master_volume_only() -> (u8, bool) {
    let mut pct = 50u8;
    let mut muted = false;
    if let Some((vol, _)) = default_endpoint_volume(eRender, false) {
        if let Ok(scalar) = unsafe { vol.GetMasterVolumeLevelScalar() } {
            pct = (scalar * 100.0).round().clamp(0.0, 100.0) as u8;
        }
        if let Ok(m) = unsafe { vol.GetMute() } {
            muted = m.as_bool();
        }
    }
    (pct, muted)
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
    if let Some((vol, name)) = default_endpoint_volume(eRender, true) {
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
    if let Some((mic, _)) = default_endpoint_volume(eCapture, false) {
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
    if let Some((vol, _)) = default_endpoint_volume(eRender, false) {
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
    let (vol, _) = default_endpoint_volume(eRender, false)?;
    let cur = unsafe { vol.GetMute() }.ok()?.as_bool();
    let next = !cur;
    unsafe { vol.SetMute(next, std::ptr::null()) }.ok()?;
    Some(next)
}

pub fn toggle_mic_mute() -> Option<bool> {
    let (mic, _) = default_endpoint_volume(eCapture, false)?;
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
    let ext = matches!(
        vk,
        VK_MEDIA_NEXT_TRACK | VK_MEDIA_PREV_TRACK | VK_MEDIA_PLAY_PAUSE
    );
    let base_flags = if ext {
        KEYEVENTF_EXTENDEDKEY
    } else {
        Default::default()
    };
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: base_flags,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: base_flags | KEYEVENTF_KEYUP,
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

struct BrightnessWorkerState {
    pending_target: Option<(Option<isize>, bool, u8)>,
    refresh_requested: bool,
    stop: bool,
    gamma_monitors: HashSet<isize>,
}

pub struct BrightnessController {
    cached_pct: Arc<AtomicU8>,
    seq: Arc<AtomicU64>,
    wake_hwnd: Arc<AtomicIsize>,
    wake_msg: Arc<AtomicU32>,
    last_probe: Option<Instant>,
    worker_state: Arc<(Mutex<BrightnessWorkerState>, Condvar)>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Default for BrightnessController {
    fn default() -> Self {
        Self::new()
    }
}

fn notify_brightness_wake(wake_hwnd: &AtomicIsize, wake_msg: &AtomicU32) {
    let h = wake_hwnd.load(Ordering::Acquire);
    let msg = wake_msg.load(Ordering::Acquire);
    if h != 0 && msg != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut c_void)), msg, WPARAM(0), LPARAM(0));
        }
    }
}

impl BrightnessController {
    pub fn new() -> Self {
        Self {
            cached_pct: Arc::new(AtomicU8::new(80)),
            seq: Arc::new(AtomicU64::new(0)),
            wake_hwnd: Arc::new(AtomicIsize::new(0)),
            wake_msg: Arc::new(AtomicU32::new(0)),
            last_probe: None,
            worker_state: Arc::new((
                Mutex::new(BrightnessWorkerState {
                    pending_target: None,
                    refresh_requested: false,
                    stop: false,
                    gamma_monitors: HashSet::new(),
                }),
                Condvar::new(),
            )),
            worker: None,
        }
    }

    pub fn set_wake_target(&self, hwnd: HWND, msg: u32) {
        self.wake_hwnd.store(hwnd.0 as isize, Ordering::Release);
        self.wake_msg.store(msg, Ordering::Release);
    }

    pub fn current_pct(&self) -> u8 {
        self.cached_pct.load(Ordering::Relaxed)
    }

    /// Records an OS-reported brightness value without queuing a hardware write.
    pub fn sync_observed_pct(&self, pct: u8) {
        self.cached_pct.store(pct.min(100), Ordering::Release);
    }

    /// Returns `Some(pct)` once whenever the background probe observes a new brightness value.
    pub fn poll_change(&self, last_seq: &mut u64) -> Option<u8> {
        let cur_seq = self.seq.load(Ordering::Acquire);
        if cur_seq != *last_seq {
            *last_seq = cur_seq;
            Some(self.cached_pct.load(Ordering::Acquire))
        } else {
            None
        }
    }

    fn ensure_worker(&mut self) {
        if let Some(ref handle) = self.worker {
            if handle.is_finished() {
                self.worker = None;
            }
        }
        if self.worker.is_some() {
            return;
        }
        let shared = Arc::clone(&self.worker_state);
        let cached = Arc::clone(&self.cached_pct);
        let seq = Arc::clone(&self.seq);
        let wake_hwnd = Arc::clone(&self.wake_hwnd);
        let wake_msg = Arc::clone(&self.wake_msg);
        self.worker = std::thread::Builder::new()
            .name("litewall-brightness".into())
            .spawn(move || {
                let mut dxva2_fail_streaks: HashMap<isize, u8> = HashMap::new();
                loop {
                    let (mut next_req, do_refresh) = {
                        let (lock, cvar) = &*shared;
                        let mut st = lock.lock().unwrap();
                        while st.pending_target.is_none() && !st.refresh_requested && !st.stop {
                            let (guard, timeout_res) =
                                cvar.wait_timeout(st, Duration::from_secs(45)).unwrap();
                            st = guard;
                            if timeout_res.timed_out()
                                && st.pending_target.is_none()
                                && !st.refresh_requested
                            {
                                return;
                            }
                        }
                        if st.stop {
                            return;
                        }
                        let p = st.pending_target.take();
                        let r = std::mem::take(&mut st.refresh_requested);
                        (p, r)
                    };
                    if next_req.is_some() {
                        // Coalesce rapid slider drags so DDC/CI external monitors never queue I2C stalls.
                        let (lock, cvar) = &*shared;
                        let mut st = lock.lock().unwrap();
                        let deadline = Instant::now() + Duration::from_millis(28);
                        while !st.stop {
                            let rem = deadline.saturating_duration_since(Instant::now());
                            if rem.is_zero() {
                                break;
                            }
                            let (guard, timeout_res) = cvar.wait_timeout(st, rem).unwrap();
                            st = guard;
                            if let Some(newer) = st.pending_target.take() {
                                next_req = Some(newer);
                            }
                            if timeout_res.timed_out() {
                                break;
                            }
                        }
                        if st.stop {
                            return;
                        }
                    }
                    if let Some((target_hmon, all_monitors_mode, target_pct)) = next_req {
                        apply_brightness_request(
                            target_hmon,
                            all_monitors_mode,
                            target_pct,
                            &mut dxva2_fail_streaks,
                            &shared.0,
                        );
                    } else if do_refresh {
                        let primary = unsafe {
                            MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY)
                        };
                        let p_key = primary.0 as isize;
                        let got = if has_lcd_panel() {
                            query_lcd_brightness().or_else(query_power_policy_brightness)
                        } else if dxva2_fail_streaks.get(&p_key).copied().unwrap_or(0) >= 3 {
                            None
                        } else {
                            let v = query_dxva2_brightness_for_hmon(primary);
                            if v.is_some() {
                                dxva2_fail_streaks.remove(&p_key);
                            } else {
                                let streak = dxva2_fail_streaks.entry(p_key).or_insert(0);
                                *streak = streak.saturating_add(1);
                            }
                            v
                        };
                        if let Some(pct) = got {
                            let prev = cached.swap(pct, Ordering::AcqRel);
                            if prev != pct || seq.load(Ordering::Acquire) == 0 {
                                seq.fetch_add(1, Ordering::AcqRel);
                                notify_brightness_wake(&wake_hwnd, &wake_msg);
                            }
                        }
                    }
                }
            })
            .ok();
    }

    pub fn refresh(&mut self) {
        self.refresh_if_stale(Duration::from_secs(5));
    }

    pub fn refresh_if_stale(&mut self, max_age: Duration) {
        if self
            .last_probe
            .is_some_and(|t| t.elapsed() < max_age)
        {
            return;
        }
        self.last_probe = Some(Instant::now());
        self.ensure_worker();
        if self.worker.is_some() {
            let (lock, cvar) = &*self.worker_state;
            let mut st = lock.lock().unwrap();
            st.refresh_requested = true;
            cvar.notify_one();
        }
    }

    pub fn set_pct(&mut self, pct: u8) {
        self.set_pct_for_monitor(None, false, pct);
    }

    pub fn set_pct_for_monitor(
        &mut self,
        target_hmon: Option<isize>,
        all_monitors_mode: bool,
        pct: u8,
    ) {
        let clamped = pct.min(100);
        self.cached_pct.store(clamped, Ordering::Release);
        self.ensure_worker();
        if self.worker.is_some() {
            let (lock, cvar) = &*self.worker_state;
            let mut st = lock.lock().unwrap();
            st.pending_target = Some((target_hmon, all_monitors_mode, clamped));
            cvar.notify_one();
        } else {
            let mut streaks = HashMap::new();
            apply_brightness_request(
                target_hmon,
                all_monitors_mode,
                clamped,
                &mut streaks,
                &self.worker_state.0,
            );
        }
    }
}

impl Drop for BrightnessController {
    fn drop(&mut self) {
        let gamma_monitors: Vec<isize> = {
            let (lock, cvar) = &*self.worker_state;
            let mut st = lock.lock().unwrap();
            st.stop = true;
            let mons = st.gamma_monitors.drain().collect();
            cvar.notify_all();
            mons
        };
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        for raw in gamma_monitors {
            let hmon = HMONITOR(raw as *mut c_void);
            let _ = set_display_gamma_for_hmon(Some(hmon), 100);
        }
    }
}

type PowerReadValueIndexFn =
    unsafe extern "system" fn(*const c_void, *const GUID, *const GUID, *const GUID, *mut u32) -> u32;
type PowerWriteValueIndexFn =
    unsafe extern "system" fn(*const c_void, *const GUID, *const GUID, *const GUID, u32) -> u32;

struct PowerBrightnessFns {
    get_scheme: PowerGetSchemeFn,
    set_scheme: PowerSetSchemeFn,
    read_ac: PowerReadValueIndexFn,
    read_dc: PowerReadValueIndexFn,
    write_ac: PowerWriteValueIndexFn,
    write_dc: PowerWriteValueIndexFn,
    local_free: LocalFreeFn,
}

fn power_brightness_fns() -> Option<PowerBrightnessFns> {
    static FNS: OnceLock<Option<[usize; 7]>> = OnceLock::new();
    let addrs = *FNS.get_or_init(|| unsafe {
        let powr = GetModuleHandleW(windows::core::w!("powrprof.dll"))
            .or_else(|_| LoadLibraryW(windows::core::w!("powrprof.dll")))
            .ok()?;
        let get = GetProcAddress(powr, PCSTR(c"PowerGetActiveScheme".as_ptr().cast()))? as usize;
        let set = GetProcAddress(powr, PCSTR(c"PowerSetActiveScheme".as_ptr().cast()))? as usize;
        let rac = GetProcAddress(powr, PCSTR(c"PowerReadACValueIndex".as_ptr().cast()))? as usize;
        let rdc = GetProcAddress(powr, PCSTR(c"PowerReadDCValueIndex".as_ptr().cast()))? as usize;
        let wac = GetProcAddress(powr, PCSTR(c"PowerWriteACValueIndex".as_ptr().cast()))? as usize;
        let wdc = GetProcAddress(powr, PCSTR(c"PowerWriteDCValueIndex".as_ptr().cast()))? as usize;
        let k32 = GetModuleHandleW(windows::core::w!("kernel32.dll")).ok()?;
        let lf = GetProcAddress(k32, PCSTR(c"LocalFree".as_ptr().cast()))? as usize;
        Some([get, set, rac, rdc, wac, wdc, lf])
    });
    addrs.map(|a| unsafe {
        PowerBrightnessFns {
            get_scheme: std::mem::transmute::<usize, PowerGetSchemeFn>(a[0]),
            set_scheme: std::mem::transmute::<usize, PowerSetSchemeFn>(a[1]),
            read_ac: std::mem::transmute::<usize, PowerReadValueIndexFn>(a[2]),
            read_dc: std::mem::transmute::<usize, PowerReadValueIndexFn>(a[3]),
            write_ac: std::mem::transmute::<usize, PowerWriteValueIndexFn>(a[4]),
            write_dc: std::mem::transmute::<usize, PowerWriteValueIndexFn>(a[5]),
            local_free: std::mem::transmute::<usize, LocalFreeFn>(a[6]),
        }
    })
}

fn is_ac_power() -> bool {
    let mut sps = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut sps) }.is_ok() && sps.ACLineStatus == 1
}

fn query_power_policy_brightness() -> Option<u8> {
    let fns = power_brightness_fns()?;
    let mut ptr: *mut GUID = std::ptr::null_mut();
    if unsafe { (fns.get_scheme)(std::ptr::null(), &mut ptr) } != 0 || ptr.is_null() {
        return None;
    }
    let active = unsafe { *ptr };
    unsafe {
        let _ = (fns.local_free)(ptr.cast());
    }
    let mut val = 0u32;
    let read_fn = if is_ac_power() {
        fns.read_ac
    } else {
        fns.read_dc
    };
    let status = unsafe {
        read_fn(
            std::ptr::null(),
            &active,
            &GUID_VIDEO_SUBGROUP,
            &GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS,
            &mut val,
        )
    };
    (status == 0).then_some(val.min(100) as u8)
}

fn set_power_policy_brightness(pct: u8) -> bool {
    let Some(fns) = power_brightness_fns() else {
        return false;
    };
    let mut ptr: *mut GUID = std::ptr::null_mut();
    if unsafe { (fns.get_scheme)(std::ptr::null(), &mut ptr) } != 0 || ptr.is_null() {
        return false;
    }
    let active = unsafe { *ptr };
    unsafe {
        let _ = (fns.local_free)(ptr.cast());
    }
    let write_fn = if is_ac_power() {
        fns.write_ac
    } else {
        fns.write_dc
    };
    let written = unsafe {
        write_fn(
            std::ptr::null(),
            &active,
            &GUID_VIDEO_SUBGROUP,
            &GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS,
            u32::from(pct.min(100)),
        )
    };
    if written != 0 {
        return false;
    }
    unsafe { (fns.set_scheme)(std::ptr::null(), &active) == 0 }
}

fn has_lcd_panel() -> bool {
    open_lcd_handle().is_some()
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
        let pct = match db.uc_display_policy {
            1 => db.uc_ac_brightness,
            2 => db.uc_dc_brightness,
            _ => {
                if is_ac_power() {
                    db.uc_ac_brightness
                } else {
                    db.uc_dc_brightness
                }
            }
        };
        Some(pct.min(100))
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

fn enumerate_all_hmonitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn cb(
        hmon: HMONITOR,
        _dc: HDC,
        _rc: *mut RECT,
        lp: LPARAM,
    ) -> windows::core::BOOL {
        let out = &mut *(lp.0 as *mut Vec<HMONITOR>);
        if !hmon.0.is_null() {
            out.push(hmon);
        }
        true.into()
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut list as *mut Vec<HMONITOR> as isize));
    }
    if list.is_empty() {
        let primary = unsafe { MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY) };
        if !primary.0.is_null() {
            list.push(primary);
        }
    }
    list
}

fn is_monitor_internal_lcd(target: HMONITOR) -> Option<bool> {
    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
        QDC_ONLY_ACTIVE_PATHS,
    };
    type GetBufSizesFn = unsafe extern "system" fn(u32, *mut u32, *mut u32) -> i32;
    type QueryCfgFn = unsafe extern "system" fn(
        u32,
        *mut u32,
        *mut DISPLAYCONFIG_PATH_INFO,
        *mut u32,
        *mut DISPLAYCONFIG_MODE_INFO,
        *mut c_void,
    ) -> i32;
    type GetDevInfoFn = unsafe extern "system" fn(*mut DISPLAYCONFIG_DEVICE_INFO_HEADER) -> i32;
    static DC_FNS: OnceLock<Option<(usize, usize, usize)>> = OnceLock::new();
    let (get_sizes_addr, query_addr, dev_info_addr) = (*DC_FNS.get_or_init(|| unsafe {
        let u32m = GetModuleHandleW(windows::core::w!("user32.dll")).ok()?;
        let gs = GetProcAddress(
            u32m,
            PCSTR(c"GetDisplayConfigBufferSizes".as_ptr().cast()),
        )? as usize;
        let qc = GetProcAddress(u32m, PCSTR(c"QueryDisplayConfig".as_ptr().cast()))? as usize;
        let di = GetProcAddress(
            u32m,
            PCSTR(c"DisplayConfigGetDeviceInfo".as_ptr().cast()),
        )? as usize;
        Some((gs, qc, di))
    }))?;

    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(target, (&mut info as *mut MONITORINFOEXW).cast()) }.as_bool() {
        return None;
    }
    let dev_len = info
        .szDevice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szDevice.len());
    let target_name = &info.szDevice[..dev_len];

    let get_sizes: GetBufSizesFn = unsafe { std::mem::transmute(get_sizes_addr) };
    let query_cfg: QueryCfgFn = unsafe { std::mem::transmute(query_addr) };
    let get_dev_info: GetDevInfoFn = unsafe { std::mem::transmute(dev_info_addr) };
    let mut num_paths = 0u32;
    let mut num_modes = 0u32;
    if unsafe { get_sizes(QDC_ONLY_ACTIVE_PATHS.0, &mut num_paths, &mut num_modes) } != 0
        || num_paths == 0
    {
        return None;
    }
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes.max(1) as usize];
    if unsafe {
        query_cfg(
            QDC_ONLY_ACTIVE_PATHS.0,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            std::ptr::null_mut(),
        )
    } != 0
    {
        return None;
    }
    for path in paths.iter().take(num_paths as usize) {
        let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        if unsafe { get_dev_info((&mut src as *mut DISPLAYCONFIG_SOURCE_DEVICE_NAME).cast()) } != 0
        {
            continue;
        }
        let s_len = src
            .viewGdiDeviceName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(src.viewGdiDeviceName.len());
        if &src.viewGdiDeviceName[..s_len] != target_name {
            continue;
        }
        let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            ..Default::default()
        };
        if unsafe { get_dev_info((&mut tgt as *mut DISPLAYCONFIG_TARGET_DEVICE_NAME).cast()) } != 0
        {
            continue;
        }
        let tech = tgt.outputTechnology;
        return Some(
            tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
        );
    }
    None
}

fn query_dxva2_brightness_for_hmon(hmon: HMONITOR) -> Option<u8> {
    let (cnt_fn, phys_fn, dest_fn, get_fn, _) = dxva2_fns()?;
    if hmon.0.is_null() {
        return None;
    }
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
    let mut out = None;
    for pm in &vec {
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        if unsafe { get_fn(pm.h_monitor, &mut min_b, &mut cur_b, &mut max_b) } != 0 && max_b > min_b
        {
            out = Some((((cur_b - min_b) as f32 / (max_b - min_b) as f32) * 100.0).round() as u8);
            break;
        }
    }
    unsafe {
        let _ = dest_fn(n, vec.as_ptr());
    }
    out
}

fn set_dxva2_brightness_for_hmon(hmon: HMONITOR, pct: u8) -> bool {
    let Some((cnt_fn, phys_fn, dest_fn, get_fn, set_fn)) = dxva2_fns() else {
        return false;
    };
    if hmon.0.is_null() {
        return false;
    }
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
    let mut any_applied = false;
    for pm in &vec {
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        if unsafe { get_fn(pm.h_monitor, &mut min_b, &mut cur_b, &mut max_b) } != 0 && max_b > min_b
        {
            let val =
                min_b + ((f32::from(pct.min(100)) / 100.0) * (max_b - min_b) as f32).round() as u32;
            if unsafe { set_fn(pm.h_monitor, val.clamp(min_b, max_b)) } != 0 {
                any_applied = true;
            }
        }
    }
    unsafe {
        let _ = dest_fn(n, vec.as_ptr());
    }
    any_applied
}

fn set_display_gamma_for_hmon(target: Option<HMONITOR>, pct: u8) -> bool {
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
    if let Some(hmon) = target.filter(|h| !h.0.is_null()) {
        let mut info = MONITORINFOEXW {
            monitorInfo: MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(hmon, (&mut info as *mut MONITORINFOEXW).cast()) }.as_bool() {
            let dc = unsafe {
                CreateDCW(
                    windows::core::w!("DISPLAY"),
                    PCWSTR(info.szDevice.as_ptr()),
                    None,
                    None,
                )
            };
            if !dc.0.is_null() {
                let ok = unsafe { set_gamma(dc, ramp.as_ptr().cast()) } != 0;
                unsafe {
                    let _ = DeleteDC(dc);
                }
                return ok;
            }
        }
        let primary = unsafe { MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY) };
        if hmon != primary {
            return false;
        }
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

fn apply_brightness_request(
    target_hmon: Option<isize>,
    all_monitors_mode: bool,
    pct: u8,
    dxva2_fail_streaks: &mut HashMap<isize, u8>,
    state_lock: &Mutex<BrightnessWorkerState>,
) {
    let target = pct.min(100);
    let primary = unsafe { MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY) };
    let lcd_present = has_lcd_panel();

    let mut apply_external = |hmon: HMONITOR| {
        let key = hmon.0 as isize;
        let streak = dxva2_fail_streaks.get(&key).copied().unwrap_or(0);
        let ddc_ok = if streak < 3 {
            let ok = set_dxva2_brightness_for_hmon(hmon, target);
            if ok {
                dxva2_fail_streaks.remove(&key);
            } else {
                *dxva2_fail_streaks.entry(key).or_insert(0) = streak.saturating_add(1);
            }
            ok
        } else {
            false
        };
        if ddc_ok {
            let was_gamma = state_lock.lock().unwrap().gamma_monitors.remove(&key);
            if was_gamma {
                let _ = set_display_gamma_for_hmon(Some(hmon), 100);
            }
        } else if set_display_gamma_for_hmon(Some(hmon), target) {
            let mut st = state_lock.lock().unwrap();
            if target < 100 {
                st.gamma_monitors.insert(key);
            } else {
                st.gamma_monitors.remove(&key);
            }
        }
    };

    if all_monitors_mode {
        if let Some(raw) = target_hmon.filter(|&r| r != 0) {
            let hmon = HMONITOR(raw as *mut c_void);
            let is_lcd = is_monitor_internal_lcd(hmon);
            let lcd_target = lcd_present
                && (is_lcd == Some(true) || (is_lcd.is_none() && hmon == primary));
            if lcd_target {
                let ok = set_power_policy_brightness(target) || set_lcd_brightness(target);
                if ok {
                    let was_gamma = state_lock.lock().unwrap().gamma_monitors.remove(&raw);
                    if was_gamma {
                        let _ = set_display_gamma_for_hmon(Some(hmon), 100);
                    }
                    return;
                }
            }
            apply_external(hmon);
            return;
        }
    }

    // Unified mode (default single island): adjust laptop LCD panel AND every external monitor (issue #75).
    let lcd_ok = if lcd_present {
        set_power_policy_brightness(target) || set_lcd_brightness(target)
    } else {
        false
    };
    let monitors = enumerate_all_hmonitors();
    for hmon in monitors {
        if lcd_ok {
            let is_lcd = is_monitor_internal_lcd(hmon);
            if is_lcd == Some(true) || (is_lcd.is_none() && hmon == primary) {
                let key = hmon.0 as isize;
                let was_gamma = state_lock.lock().unwrap().gamma_monitors.remove(&key);
                if was_gamma {
                    let _ = set_display_gamma_for_hmon(Some(hmon), 100);
                }
                continue;
            }
        }
        apply_external(hmon);
    }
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
    pub lat: Option<f64>,
    pub lon: Option<f64>,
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
            lat: None,
            lon: None,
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

// ---------------- Shared Worker Consumer Slots ----------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorkerConsumer {
    TopBar = 0,
    Widgets = 1,
    LockScreen = 2,
}

impl WorkerConsumer {
    const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }

    const fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Debug, Default)]
struct NetConsumerReq {
    weather_cities: Vec<String>,
    need_ticker: bool,
    ticker_syms: String,
}

#[derive(Default)]
struct NetFeedShared {
    consumers: [NetConsumerReq; 3],
    weather: HashMap<String, WeatherData>,
    tickers: HashMap<String, (u64, Vec<TickerQuote>)>,
    force_weather: bool,
    force_ticker: bool,
    thread_running: bool,
    stop: bool,
    generation: u64,
}

impl NetFeedShared {
    fn weather_targets(&self) -> Vec<String> {
        let mut out = Vec::new();
        for c in &self.consumers {
            for city in &c.weather_cities {
                let q = if city.trim().is_empty() {
                    "auto".to_string()
                } else {
                    city.trim().to_string()
                };
                if !out.iter().any(|existing: &String| existing.eq_ignore_ascii_case(&q)) {
                    out.push(q);
                }
            }
        }
        out
    }

    fn ticker_targets(&self) -> Vec<String> {
        let mut out = Vec::new();
        for c in &self.consumers {
            if c.need_ticker {
                let q = if c.ticker_syms.trim().is_empty() {
                    "BTC,NVDA".to_string()
                } else {
                    c.ticker_syms.trim().to_string()
                };
                let norm = normalize_ticker_key(&q);
                if !out.iter().any(|existing: &String| normalize_ticker_key(existing) == norm) {
                    out.push(q);
                }
            }
        }
        out
    }

    fn any_needed(&self) -> bool {
        self.consumers
            .iter()
            .any(|c| !c.weather_cities.is_empty() || c.need_ticker)
    }
}

struct NetFeedCore {
    shared: Arc<(Mutex<NetFeedShared>, Condvar)>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    gen: Arc<AtomicU64>,
}

impl Drop for NetFeedCore {
    fn drop(&mut self) {
        {
            let mut s = self.shared.0.lock().unwrap();
            s.stop = true;
            self.shared.1.notify_all();
        }
        if let Some(h) = self.thread.lock().unwrap().take() {
            let _ = h.join();
        }
    }
}

#[derive(Clone)]
pub struct NetFeedWorker {
    core: Arc<NetFeedCore>,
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
            core: Arc::new(NetFeedCore {
                shared,
                thread: Mutex::new(None),
                gen: Arc::new(AtomicU64::new(1)),
            }),
        }
    }

    pub fn generation(&self) -> u64 {
        self.core.gen.load(Ordering::Acquire)
    }

    pub fn configure(
        &mut self,
        need_weather: bool,
        weather_city: &str,
        need_ticker: bool,
        ticker_syms: &str,
    ) {
        self.configure_for(
            WorkerConsumer::Widgets,
            need_weather,
            weather_city,
            need_ticker,
            ticker_syms,
        );
    }

    pub fn configure_for(
        &self,
        consumer: WorkerConsumer,
        need_weather: bool,
        weather_city: &str,
        need_ticker: bool,
        ticker_syms: &str,
    ) {
        let cities: Vec<String> = if need_weather {
            vec![if weather_city.trim().is_empty() {
                "auto".to_string()
            } else {
                weather_city.trim().to_string()
            }]
        } else {
            Vec::new()
        };
        self.configure_for_cities(consumer, &cities, need_ticker, ticker_syms);
    }

    pub fn configure_for_cities(
        &self,
        consumer: WorkerConsumer,
        weather_cities: &[String],
        need_ticker: bool,
        ticker_syms: &str,
    ) {
        let mut norm_cities = Vec::new();
        for city in weather_cities {
            let q = if city.trim().is_empty() {
                "auto".to_string()
            } else {
                city.trim().to_string()
            };
            if !norm_cities
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&q))
            {
                norm_cities.push(q);
            }
        }
        let q_tick = if ticker_syms.trim().is_empty() {
            "BTC,NVDA".to_string()
        } else {
            ticker_syms.trim().to_string()
        };
        let should_spawn = {
            let mut s = self.core.shared.0.lock().unwrap();
            let slot = &mut s.consumers[consumer.idx()];
            let changed = slot.weather_cities != norm_cities
                || slot.need_ticker != need_ticker
                || (need_ticker && slot.ticker_syms != q_tick);
            slot.weather_cities = norm_cities;
            slot.need_ticker = need_ticker;
            slot.ticker_syms = if need_ticker { q_tick } else { String::new() };
            if changed {
                self.core.shared.1.notify_one();
            }
            let any = s.any_needed();
            if any && !s.thread_running && !s.stop {
                s.thread_running = true;
                true
            } else {
                false
            }
        };
        if should_spawn {
            let mut handle_slot = self.core.thread.lock().unwrap();
            if let Some(prev) = handle_slot.take() {
                let _ = prev.join();
            }
            let shared_bg = self.core.shared.clone();
            let gen_bg = self.core.gen.clone();
            *handle_slot = Some(
                std::thread::Builder::new()
                    .name("litewall-wgt-net".into())
                    .spawn(move || net_feed_loop(shared_bg, gen_bg))
                    .expect("spawn net feed worker"),
            );
        }
    }

    pub fn refresh_weather(&self) {
        let mut s = self.core.shared.0.lock().unwrap();
        s.force_weather = true;
        self.core.shared.1.notify_one();
    }

    pub fn refresh_ticker(&self) {
        let mut s = self.core.shared.0.lock().unwrap();
        s.force_ticker = true;
        self.core.shared.1.notify_one();
    }

    pub fn weather(&self, city: &str) -> Option<WeatherData> {
        let key = if city.trim().is_empty() {
            "auto".to_string()
        } else {
            city.trim().to_ascii_lowercase()
        };
        let s = self.core.shared.0.lock().unwrap();
        s.weather.get(&key).cloned()
    }

    pub fn tickers(&self, param: &str) -> Vec<TickerQuote> {
        let key = normalize_ticker_key(param);
        let s = self.core.shared.0.lock().unwrap();
        s.tickers
            .get(&key)
            .map(|(_, q)| q.clone())
            .unwrap_or_default()
    }

    #[cfg(test)]
    fn is_consumer_active(&self, consumer: WorkerConsumer) -> bool {
        let s = self.core.shared.0.lock().unwrap();
        let slot = &s.consumers[consumer.idx()];
        !slot.weather_cities.is_empty() || slot.need_ticker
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

fn net_cache_to_json(state: &NetFeedShared) -> Json {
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
        if let Some(lat) = w.lat {
            o.set("lat", lat);
        }
        if let Some(lon) = w.lon {
            o.set("lon", lon);
        }
        w_map.set(k.clone(), o);
    }
    root.set("weather", w_map);

    let mut t_map = Json::object();
    for (k, (epoch, quotes)) in &state.tickers {
        let mut arr = Vec::with_capacity(quotes.len());
        for q in quotes {
            let mut qo = Json::object();
            qo.set("symbol", q.symbol.clone())
                .set("price", q.price)
                .set("change_pct", q.change_pct)
                .set("ok", q.ok);
            arr.push(qo);
        }
        let mut entry = Json::object();
        entry.set("epoch", *epoch as f64).set("quotes", arr);
        t_map.set(k.clone(), entry);
    }
    root.set("tickers", t_map);
    root
}

fn net_cache_from_json(doc: &Json, state: &mut NetFeedShared) {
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
                lat: v.num_field("lat"),
                lon: v.num_field("lon"),
                fetched_epoch_s: v.num_field("epoch").unwrap_or(0.0) as u64,
            };
            state.weather.insert(k.clone(), data);
        }
    }
    if let Some(t_obj) = doc.get("tickers").and_then(Json::as_object) {
        for (k, v) in t_obj {
            let epoch = v.num_field("epoch").unwrap_or(0.0) as u64;
            let mut quotes = Vec::new();
            if let Some(arr) = v.get("quotes").and_then(Json::as_array) {
                for qv in arr {
                    let sym = qv.str_field("symbol").unwrap_or("").to_string();
                    if !sym.is_empty() {
                        quotes.push(TickerQuote {
                            symbol: sym,
                            price: qv.num_field("price").unwrap_or(0.0),
                            change_pct: qv.num_field("change_pct").unwrap_or(0.0),
                            ok: qv.bool_field("ok").unwrap_or(false),
                        });
                    }
                }
            }
            if !quotes.is_empty() {
                state.tickers.insert(k.clone(), (epoch, quotes));
            }
        }
    }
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
    net_cache_from_json(&doc, state);
}

fn save_net_cache(state: &NetFeedShared) {
    let Ok(dir) = paths::data_directory() else {
        return;
    };
    let root = net_cache_to_json(state);
    let _ = crate::fileio::write_json(&dir.join("widget-cache.json"), &root);
}

fn net_feed_loop(shared: Arc<(Mutex<NetFeedShared>, Condvar)>, gen: Arc<AtomicU64>) {
    let mut idle_since: Option<Instant> = None;
    loop {
        let (weather_cities, force_w, ticker_lists, force_t) = {
            let mut s = shared.0.lock().unwrap();
            if s.stop {
                s.thread_running = false;
                return;
            }
            let weather_cities = s.weather_targets();
            let ticker_lists = s.ticker_targets();
            if weather_cities.is_empty() && ticker_lists.is_empty() {
                let wait = Duration::from_secs(30);
                let started = *idle_since.get_or_insert_with(Instant::now);
                let remaining = wait.saturating_sub(started.elapsed());
                if remaining.is_zero() {
                    s.thread_running = false;
                    return;
                }
                let (guard, timed_out) = shared.1.wait_timeout(s, remaining).unwrap();
                if guard.stop || (!guard.any_needed() && timed_out.timed_out()) {
                    let mut g = guard;
                    g.thread_running = false;
                    return;
                }
                continue;
            }
            idle_since = None;
            let now_s = unix_now_secs();
            let w_stale = !weather_cities.is_empty()
                && (s.force_weather
                    || weather_cities.iter().any(|city| {
                        let k = city.to_ascii_lowercase();
                        s.weather
                            .get(&k)
                            .is_none_or(|w| now_s.saturating_sub(w.fetched_epoch_s) >= 1800)
                    }));
            let t_stale = !ticker_lists.is_empty()
                && (s.force_ticker
                    || ticker_lists.iter().any(|syms| {
                        let k = normalize_ticker_key(syms);
                        s.tickers
                            .get(&k)
                            .is_none_or(|(ep, _)| now_s.saturating_sub(*ep) >= 300)
                    }));
            if !w_stale && !t_stale {
                let (guard, _) = shared.1.wait_timeout(s, Duration::from_secs(60)).unwrap();
                if guard.stop {
                    let mut g = guard;
                    g.thread_running = false;
                    return;
                }
                continue;
            }
            let fw = std::mem::take(&mut s.force_weather);
            let ft = std::mem::take(&mut s.force_ticker);
            (weather_cities, fw, ticker_lists, ft)
        };

        let mut updated = false;
        let now_s = unix_now_secs();
        for city in &weather_cities {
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
                if let Ok(data) = fetch_open_meteo_weather(city) {
                    let mut s = shared.0.lock().unwrap();
                    s.weather.insert(key, data);
                    save_net_cache(&s);
                    updated = true;
                }
            }
        }
        for syms in &ticker_lists {
            let key = normalize_ticker_key(syms);
            let should_fetch = force_t
                || shared
                    .0
                    .lock()
                    .unwrap()
                    .tickers
                    .get(&key)
                    .is_none_or(|(ep, _)| now_s.saturating_sub(*ep) >= 300);
            if should_fetch {
                let quotes = fetch_ticker_quotes(syms);
                if quotes.iter().any(|q| q.ok) {
                    let mut s = shared.0.lock().unwrap();
                    s.tickers.insert(key, (now_s, quotes));
                    save_net_cache(&s);
                    updated = true;
                }
            }
        }
        if updated {
            let mut s = shared.0.lock().unwrap();
            s.generation = s.generation.wrapping_add(1);
            gen.fetch_add(1, Ordering::Release);
        } else {
            let (guard, _) = shared
                .1
                .wait_timeout(shared.0.lock().unwrap(), Duration::from_secs(30))
                .unwrap();
            if guard.stop {
                let mut g = guard;
                g.thread_running = false;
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
        lat: Some(lat),
        lon: Some(lon),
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
        if let Some(ref th) = self.thread {
            if th.is_finished() {
                self.thread = None;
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
                let (guard, timeout_res) =
                    shared.1.wait_timeout(s, Duration::from_secs(45)).unwrap();
                s = guard;
                if s.stop || (timeout_res.timed_out() && !s.enabled) {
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

// ---------------- Event-Driven CoreAudio Master Volume Watcher ----------------

#[inline]
fn pack_vol(pct: u8, muted: bool) -> u32 {
    ((muted as u32) << 8) | u32::from(pct.min(100))
}

#[inline]
fn unpack_vol(v: u32) -> (u8, bool) {
    ((v & 0xFF).min(100) as u8, (v & 0x100) != 0)
}

struct VolumeCallbackState {
    vol_packed: AtomicU32,
    seq: AtomicU64,
    wake_hwnd: AtomicIsize,
    wake_msg: AtomicU32,
}

#[implement(IAudioEndpointVolumeCallback)]
struct EndpointVolCallback {
    shared: Arc<VolumeCallbackState>,
}

impl IAudioEndpointVolumeCallback_Impl for EndpointVolCallback_Impl {
    fn OnNotify(
        &self,
        pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA,
    ) -> windows::core::Result<()> {
        if !pnotify.is_null() {
            let data = unsafe { &*pnotify };
            let pct = (data.fMasterVolume * 100.0).round().clamp(0.0, 100.0) as u8;
            let muted = data.bMuted.as_bool();
            self.shared
                .vol_packed
                .store(pack_vol(pct, muted), Ordering::Release);
            self.shared.seq.fetch_add(1, Ordering::Release);
            let hwnd_raw = self.shared.wake_hwnd.load(Ordering::Acquire);
            let msg = self.shared.wake_msg.load(Ordering::Acquire);
            if hwnd_raw != 0 && msg != 0 {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        msg,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
        Ok(())
    }
}

pub struct MasterVolumeWatcher {
    enumerator: Option<IMMDeviceEnumerator>,
    vol: Option<IAudioEndpointVolume>,
    callback: Option<IAudioEndpointVolumeCallback>,
    endpoint_id: Option<String>,
    registered: bool,
    shared: Arc<VolumeCallbackState>,
    last_seq: u64,
    last_bind_attempt: Option<Instant>,
    last_endpoint_check: Option<Instant>,
}

impl Default for MasterVolumeWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl MasterVolumeWatcher {
    pub fn new() -> Self {
        Self {
            enumerator: None,
            vol: None,
            callback: None,
            endpoint_id: None,
            registered: false,
            shared: Arc::new(VolumeCallbackState {
                vol_packed: AtomicU32::new(pack_vol(50, false)),
                seq: AtomicU64::new(0),
                wake_hwnd: AtomicIsize::new(0),
                wake_msg: AtomicU32::new(0),
            }),
            last_seq: 0,
            last_bind_attempt: None,
            last_endpoint_check: None,
        }
    }

    pub fn set_wake_target(&self, hwnd: HWND, msg: u32) {
        self.shared.wake_hwnd.store(hwnd.0 as isize, Ordering::Release);
        self.shared.wake_msg.store(msg, Ordering::Release);
    }

    fn unbind(&mut self) {
        if self.registered {
            if let (Some(vol), Some(cb)) = (&self.vol, &self.callback) {
                let _ = unsafe { vol.UnregisterControlChangeNotify(cb) };
            }
        }
        self.vol = None;
        self.callback = None;
        self.endpoint_id = None;
        self.registered = false;
    }

    fn bind_default_endpoint(&mut self, now: Instant) -> Option<(u8, bool)> {
        self.unbind();
        self.last_bind_attempt = Some(now);
        if self.enumerator.is_none() {
            self.enumerator =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
        }
        let enum_obj = self.enumerator.as_ref()?;
        let device = unsafe { enum_obj.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()?;
        let id = read_endpoint_id(&device);
        let vol: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None) }.ok()?;
        let cb: IAudioEndpointVolumeCallback = EndpointVolCallback {
            shared: Arc::clone(&self.shared),
        }
        .into();
        let registered = unsafe { vol.RegisterControlChangeNotify(&cb) }.is_ok();
        let mut pct = 50u8;
        let mut muted = false;
        if let Ok(scalar) = unsafe { vol.GetMasterVolumeLevelScalar() } {
            pct = (scalar * 100.0).round().clamp(0.0, 100.0) as u8;
        }
        if let Ok(m) = unsafe { vol.GetMute() } {
            muted = m.as_bool();
        }
        self.shared
            .vol_packed
            .store(pack_vol(pct, muted), Ordering::Release);
        self.last_seq = self.shared.seq.load(Ordering::Acquire);
        self.vol = Some(vol);
        self.callback = Some(cb);
        self.endpoint_id = id;
        self.registered = registered;
        self.last_endpoint_check = Some(now);
        Some((pct, muted))
    }

    pub fn poll_change(&mut self, now: Instant, allow_slow_check: bool) -> Option<(u8, bool)> {
        let seq = self.shared.seq.load(Ordering::Acquire);
        if seq != self.last_seq {
            self.last_seq = seq;
            return Some(unpack_vol(self.shared.vol_packed.load(Ordering::Acquire)));
        }
        if self.vol.is_none() {
            if self
                .last_bind_attempt
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(1500))
            {
                return None;
            }
            return self.bind_default_endpoint(now);
        }
        if allow_slow_check
            && self
                .last_endpoint_check
                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(3500))
        {
            self.last_endpoint_check = Some(now);
            let changed = self
                .enumerator
                .as_ref()
                .and_then(|e| unsafe { e.GetDefaultAudioEndpoint(eRender, eConsole) }.ok())
                .is_some_and(|dev| read_endpoint_id(&dev) != self.endpoint_id);
            if changed {
                return self.bind_default_endpoint(now);
            }
            if !self.registered {
                if let Some(ref vol) = self.vol {
                    let cur = unpack_vol(self.shared.vol_packed.load(Ordering::Acquire));
                    let mut pct = cur.0;
                    let mut muted = cur.1;
                    if let Ok(scalar) = unsafe { vol.GetMasterVolumeLevelScalar() } {
                        pct = (scalar * 100.0).round().clamp(0.0, 100.0) as u8;
                    }
                    if let Ok(m) = unsafe { vol.GetMute() } {
                        muted = m.as_bool();
                    }
                    if (pct, muted) != cur {
                        self.shared
                            .vol_packed
                            .store(pack_vol(pct, muted), Ordering::Release);
                        return Some((pct, muted));
                    }
                }
            }
        }
        None
    }

    pub fn set_pct(&mut self, now: Instant, pct: u8) -> bool {
        let clamped = pct.min(100);
        if self.vol.is_none() && self.bind_default_endpoint(now).is_none() {
            return false;
        }
        let apply = |vol: &IAudioEndpointVolume| -> bool {
            let level = f32::from(clamped) / 100.0;
            if unsafe { vol.SetMasterVolumeLevelScalar(level, std::ptr::null()) }.is_ok() {
                if clamped > 0 {
                    let _ = unsafe { vol.SetMute(false, std::ptr::null()) };
                }
                true
            } else {
                false
            }
        };
        let ok = self.vol.as_ref().is_some_and(apply)
            || (self.bind_default_endpoint(now).is_some()
                && self.vol.as_ref().is_some_and(apply));
        if ok {
            let muted = if clamped > 0 {
                false
            } else {
                unpack_vol(self.shared.vol_packed.load(Ordering::Acquire)).1
            };
            self.shared
                .vol_packed
                .store(pack_vol(clamped, muted), Ordering::Release);
        }
        ok
    }

    pub fn toggle_mute(&mut self, now: Instant) -> Option<bool> {
        if self.vol.is_none() {
            self.bind_default_endpoint(now)?;
        }
        let toggle = |vol: &IAudioEndpointVolume| -> Option<bool> {
            let cur = unsafe { vol.GetMute() }.ok()?.as_bool();
            let next = !cur;
            unsafe { vol.SetMute(next, std::ptr::null()) }.ok()?;
            Some(next)
        };
        let res = self.vol.as_ref().and_then(toggle).or_else(|| {
            self.bind_default_endpoint(now)?;
            self.vol.as_ref().and_then(toggle)
        });
        if let Some(next_muted) = res {
            let pct = unpack_vol(self.shared.vol_packed.load(Ordering::Acquire)).0;
            self.shared
                .vol_packed
                .store(pack_vol(pct, next_muted), Ordering::Release);
        }
        res
    }
}

impl Drop for MasterVolumeWatcher {
    fn drop(&mut self) {
        self.unbind();
    }
}

// ---------------- Zero-Thread CoreAudio Peak Meter & Beat Envelope ----------------

#[inline]
pub fn phase_sin(t_sec: f64, speed_rad_s: f64, offset_rad: f64) -> f32 {
    ((t_sec * speed_rad_s + offset_rad).rem_euclid(std::f64::consts::TAU) as f32).sin()
}

#[inline]
pub fn phase_cos(t_sec: f64, speed_rad_s: f64, offset_rad: f64) -> f32 {
    ((t_sec * speed_rad_s + offset_rad).rem_euclid(std::f64::consts::TAU) as f32).cos()
}

pub struct MasterPeakMeter {
    enumerator: Option<IMMDeviceEnumerator>,
    meter: Option<IAudioMeterInformation>,
    endpoint_id: Option<String>,
    channel_count: u32,
    last_bind_attempt: Option<Instant>,
    last_endpoint_check: Option<Instant>,
}

impl Default for MasterPeakMeter {
    fn default() -> Self {
        Self::new()
    }
}

impl MasterPeakMeter {
    pub fn new() -> Self {
        Self {
            enumerator: None,
            meter: None,
            endpoint_id: None,
            channel_count: 1,
            last_bind_attempt: None,
            last_endpoint_check: None,
        }
    }

    pub fn release(&mut self) {
        self.meter = None;
        self.enumerator = None;
        self.endpoint_id = None;
        self.channel_count = 1;
        self.last_endpoint_check = None;
    }

    fn bind_default_endpoint(&mut self, now: Instant) {
        self.last_bind_attempt = Some(now);
        self.meter = None;
        self.endpoint_id = None;
        self.channel_count = 1;
        if self.enumerator.is_none() {
            self.enumerator =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
        }
        let Some(ref enum_obj) = self.enumerator else {
            return;
        };
        let Ok(device) = (unsafe { enum_obj.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
            return;
        };
        let id = read_endpoint_id(&device);
        let Ok(meter): std::result::Result<IAudioMeterInformation, _> =
            (unsafe { device.Activate(CLSCTX_ALL, None) })
        else {
            return;
        };
        let ch = unsafe { meter.GetMeteringChannelCount() }.unwrap_or(1);
        self.endpoint_id = id;
        self.channel_count = ch;
        self.meter = Some(meter);
        self.last_endpoint_check = Some(now);
    }

    pub fn sample(&mut self, now: Instant) -> Option<(f32, f32, f32)> {
        if self.meter.is_none() {
            if self
                .last_bind_attempt
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(1500))
            {
                return None;
            }
            self.bind_default_endpoint(now);
        } else if self
            .last_endpoint_check
            .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(3))
        {
            self.last_endpoint_check = Some(now);
            let changed = self
                .enumerator
                .as_ref()
                .and_then(|e| unsafe { e.GetDefaultAudioEndpoint(eRender, eConsole) }.ok())
                .is_some_and(|dev| read_endpoint_id(&dev) != self.endpoint_id);
            if changed {
                self.bind_default_endpoint(now);
            }
        }

        let meter = self.meter.as_ref()?;
        let Ok(raw_peak) = (unsafe { meter.GetPeakValue() }) else {
            self.meter = None;
            self.endpoint_id = None;
            self.channel_count = 1;
            self.last_bind_attempt = Some(now);
            return None;
        };
        let master = if raw_peak.is_finite() {
            raw_peak.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (left, right) = if (2..=8).contains(&self.channel_count) {
            let mut ch = [0.0f32; 8];
            let n = self.channel_count as usize;
            if unsafe { meter.GetChannelsPeakValues(&mut ch[..n]) }.is_ok() {
                let mut l = 0.0f32;
                let mut r = 0.0f32;
                for (idx, &v) in ch[..n].iter().enumerate() {
                    let cv = if v.is_finite() {
                        v.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    if idx % 2 == 0 {
                        l = l.max(cv);
                    } else {
                        r = r.max(cv);
                    }
                }
                (l, r)
            } else {
                (master, master)
            }
        } else {
            (master, master)
        };
        Some((master, left, right))
    }
}

pub struct AudioBeatEnvelope {
    agc_ceiling: f32,
    avg_energy: f32,
    level_smooth: f32,
    beat_punch: f32,
    silence_secs: f32,
    live_blend: f32,
    bars: [f32; 5],
    squiggle_scale: f32,
    seen_live_signal: bool,
}

impl Default for AudioBeatEnvelope {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioBeatEnvelope {
    const SPEEDS: [f64; 5] = [3.1, 4.3, 5.1, 4.7, 3.5];
    const OFFSETS: [f64; 5] = [0.0, 1.3, 2.6, 3.9, 5.2];
    const RELEASE_TAU: [f32; 5] = [0.18, 0.15, 0.13, 0.15, 0.18];

    pub fn new() -> Self {
        Self {
            agc_ceiling: 0.25,
            avg_energy: 0.0,
            level_smooth: 0.0,
            beat_punch: 0.0,
            silence_secs: 0.0,
            live_blend: 0.0,
            bars: [0.12; 5],
            squiggle_scale: 1.0,
            seen_live_signal: false,
        }
    }

    pub fn reset(&mut self) {
        self.agc_ceiling = 0.25;
        self.avg_energy = 0.0;
        self.level_smooth = 0.0;
        self.beat_punch = 0.0;
        self.silence_secs = 0.0;
        self.live_blend = 0.0;
        self.bars = [0.06; 5];
        self.squiggle_scale = 1.0;
        self.seen_live_signal = false;
    }

    pub fn bars(&self) -> [f32; 5] {
        self.bars
    }

    pub fn dot_bars(&self) -> [f32; 3] {
        [self.bars[0], self.bars[2], self.bars[4]]
    }

    pub fn beat_energy(&self) -> f32 {
        (self.level_smooth * 0.45 + self.beat_punch * 0.75).clamp(0.0, 1.0)
    }

    pub fn squiggle_scale(&self) -> f32 {
        self.squiggle_scale
    }

    pub fn using_live_audio(&self) -> bool {
        self.live_blend > 0.5 && self.seen_live_signal
    }

    #[inline]
    fn ema(cur: f32, target: f32, tau: f32, dt: f32) -> f32 {
        cur + (target - cur) * (1.0 - (-dt / tau).exp())
    }

    pub fn step(
        &mut self,
        dt_sec: f32,
        t_sec: f64,
        sample: Option<(f32, f32, f32)>,
        muted: bool,
    ) {
        let dt = dt_sec.clamp(0.005, 0.25);
        let mut fb = [0.0f32; 5];
        for i in 0..5 {
            let s = 0.5 + 0.5 * phase_sin(t_sec, Self::SPEEDS[i], Self::OFFSETS[i]);
            fb[i] = 0.18 + 0.64 * s;
        }

        if muted {
            self.live_blend = 1.0;
            let dec = (-dt / 0.12).exp();
            self.beat_punch *= dec;
            self.level_smooth *= dec;
            for bar in &mut self.bars {
                *bar = Self::ema(*bar, 0.05, 0.14, dt);
            }
            self.squiggle_scale = Self::ema(self.squiggle_scale, 0.35, 0.12, dt);
            return;
        }

        if let Some((raw_peak, raw_left, raw_right)) = sample {
            let peak = if raw_peak.is_finite() {
                raw_peak.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let left = if raw_left.is_finite() {
                raw_left.clamp(0.0, 1.0)
            } else {
                peak
            };
            let right = if raw_right.is_finite() {
                raw_right.clamp(0.0, 1.0)
            } else {
                peak
            };

            if peak >= 0.0015 {
                self.seen_live_signal = true;
                self.silence_secs = 0.0;
                self.live_blend = Self::ema(self.live_blend, 1.0, 0.10, dt);
            } else {
                self.silence_secs = (self.silence_secs + dt).min(10.0);
                if !self.seen_live_signal || self.silence_secs > 2.5 {
                    self.live_blend = Self::ema(self.live_blend, 0.0, 0.55, dt);
                }
            }

            if peak > self.agc_ceiling {
                self.agc_ceiling =
                    Self::ema(self.agc_ceiling, peak.max(0.14), 0.18, dt).clamp(0.12, 1.0);
            } else {
                self.agc_ceiling = Self::ema(self.agc_ceiling, 0.16, 3.2, dt).clamp(0.12, 1.0);
            }

            let norm = (peak / self.agc_ceiling).clamp(0.0, 1.0);
            let nl = (left / self.agc_ceiling).clamp(0.0, 1.0);
            let nr = (right / self.agc_ceiling).clamp(0.0, 1.0);

            self.avg_energy = Self::ema(self.avg_energy, norm, 0.45, dt);
            let onset = ((norm - self.avg_energy) * 2.7).clamp(0.0, 1.0);
            self.beat_punch = (self.beat_punch * (-dt / 0.15).exp()).max(onset);
            let lvl_tau = if norm > self.level_smooth { 0.045 } else { 0.16 };
            self.level_smooth = Self::ema(self.level_smooth, norm, lvl_tau, dt);

            let ripple = |i: usize| -> f32 {
                0.80 + 0.20 * (0.5 + 0.5 * phase_sin(t_sec, Self::SPEEDS[i], Self::OFFSETS[i]))
            };
            let live_t = [
                (nl * 0.65 + self.level_smooth * 0.30 + self.beat_punch * 0.22) * ripple(0),
                (nl * 0.42 + norm * 0.34 + self.level_smooth * 0.22 + self.beat_punch * 0.38)
                    * ripple(1),
                (norm * 0.40 + self.level_smooth * 0.20 + self.beat_punch * 0.62) * ripple(2),
                (nr * 0.42 + norm * 0.34 + self.level_smooth * 0.22 + self.beat_punch * 0.38)
                    * ripple(3),
                (nr * 0.65 + self.level_smooth * 0.30 + self.beat_punch * 0.22) * ripple(4),
            ];
            for i in 0..5 {
                let lt = live_t[i].clamp(0.04, 1.0);
                let tgt = lt * self.live_blend + fb[i] * (1.0 - self.live_blend);
                let tau = if tgt > self.bars[i] {
                    0.045
                } else {
                    Self::RELEASE_TAU[i]
                };
                self.bars[i] = Self::ema(self.bars[i], tgt, tau, dt).clamp(0.04, 1.0);
            }
            let live_sq = (0.50 + 0.55 * self.level_smooth + 0.35 * self.beat_punch)
                .clamp(0.45, 1.28);
            let sq_tgt = live_sq * self.live_blend + (1.0 - self.live_blend);
            self.squiggle_scale = Self::ema(self.squiggle_scale, sq_tgt, 0.12, dt);
        } else {
            self.seen_live_signal = false;
            self.live_blend = Self::ema(self.live_blend, 0.0, 0.35, dt);
            self.beat_punch = Self::ema(self.beat_punch, 0.0, 0.20, dt);
            self.level_smooth = Self::ema(self.level_smooth, 0.45, 0.35, dt);
            for i in 0..5 {
                let tau = if fb[i] > self.bars[i] {
                    0.08
                } else {
                    Self::RELEASE_TAU[i]
                };
                self.bars[i] = Self::ema(self.bars[i], fb[i], tau, dt).clamp(0.04, 1.0);
            }
            self.squiggle_scale = Self::ema(self.squiggle_scale, 1.0, 0.20, dt);
        }
    }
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

#[derive(Clone, Debug)]
pub struct AlbumArtThumb {
    pub width: u32,
    pub height: u32,
    pub pbgra: Vec<u8>,
    pub dominant_rgb: u32,
}

#[derive(Clone, Debug, Default)]
pub struct MediaSessionInfo {
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub progress: f32,
    pub elapsed_sec: u32,
    pub duration_sec: u32,
    pub anchor_pos_sec: f64,
    pub duration_exact_sec: f64,
    pub playback_rate: f32,
    pub anchor_at: Option<Instant>,
    pub album_art: Option<Arc<AlbumArtThumb>>,
}

impl MediaSessionInfo {
    pub fn resolved_timeline(&self, now: Instant) -> (f32, u32, u32) {
        if self.duration_exact_sec > 0.0 {
            let pos = if self.playing {
                if let Some(at) = self.anchor_at {
                    self.anchor_pos_sec
                        + now.saturating_duration_since(at).as_secs_f64()
                            * f64::from(self.playback_rate.max(0.0))
                } else {
                    self.anchor_pos_sec
                }
            } else {
                self.anchor_pos_sec
            }
            .clamp(0.0, self.duration_exact_sec);
            let progress = (pos / self.duration_exact_sec).clamp(0.0, 1.0) as f32;
            let duration_sec = self.duration_exact_sec.round().max(0.0) as u32;
            let elapsed_sec = (pos.floor().max(0.0) as u32).min(duration_sec);
            (progress, elapsed_sec, duration_sec)
        } else {
            (
                self.progress.clamp(0.0, 1.0),
                self.elapsed_sec,
                self.duration_sec,
            )
        }
    }

    pub fn with_live_timeline(&self, now: Instant) -> Self {
        let mut copy = self.clone();
        let (progress, elapsed_sec, duration_sec) = self.resolved_timeline(now);
        copy.progress = progress;
        copy.elapsed_sec = elapsed_sec;
        copy.duration_sec = duration_sec;
        copy
    }

    pub fn set_seek_ratio(&mut self, ratio: f32, resume_at: Option<Instant>) {
        let r = ratio.clamp(0.0, 1.0);
        let dur = if self.duration_exact_sec > 0.0 {
            self.duration_exact_sec
        } else {
            f64::from(self.duration_sec)
        };
        self.progress = r;
        self.anchor_pos_sec = dur * f64::from(r);
        self.elapsed_sec = if dur > 0.0 {
            let max_sec = self.duration_sec.max(dur.round().max(0.0) as u32);
            (self.anchor_pos_sec.round().max(0.0) as u32).min(max_sec)
        } else {
            0
        };
        self.anchor_at = resume_at;
    }
}

impl PartialEq for MediaSessionInfo {
    fn eq(&self, other: &Self) -> bool {
        let art_eq = match (&self.album_art, &other.album_art) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                Arc::ptr_eq(a, b)
                    || (a.width == b.width
                        && a.height == b.height
                        && a.dominant_rgb == b.dominant_rgb)
            }
            _ => false,
        };
        self.active == other.active
            && self.playing == other.playing
            && self.title == other.title
            && self.artist == other.artist
            && (self.progress - other.progress).abs() < 0.0005
            && self.elapsed_sec == other.elapsed_sec
            && self.duration_sec == other.duration_sec
            && (self.duration_exact_sec - other.duration_exact_sec).abs() < 0.05
            && (self.playback_rate - other.playback_rate).abs() < 0.005
            && art_eq
    }
}

const TICKS_PER_SEC: i64 = 10_000_000;
const MIN_VALID_FILETIME_TICKS: i64 = 125_911_584_000_000_000; // 2000-01-01 UTC
const MAX_FUTURE_SKEW_TICKS: i64 = 5 * TICKS_PER_SEC;
const MAX_PAST_AGE_TICKS: i64 = 86_400 * TICKS_PER_SEC; // 24 hours

#[derive(Clone, Debug, PartialEq, Eq)]
struct TimelineTrackKey {
    app_id: String,
    title: String,
    artist: String,
    start_ticks: i64,
    end_ticks: i64,
}

#[derive(Clone, Debug)]
struct TimelinePrev {
    key: TimelineTrackKey,
    raw_pos_ticks: i64,
    raw_lu_ticks: i64,
    playing: bool,
    rate: f64,
    anchor_rel_ticks: i64,
    anchor_instant: Instant,
    last_effective_rel_ticks: i64,
    lu_stale: bool,
}

#[derive(Clone, Debug)]
struct TimelineInput {
    app_id: String,
    title: String,
    artist: String,
    playing: bool,
    playback_rate: Option<f64>,
    start_ticks: i64,
    end_ticks: i64,
    pos_ticks: i64,
    last_updated_ft_ticks: i64,
    now_ft_ticks: i64,
    now_instant: Instant,
}

#[derive(Clone, Copy, Debug)]
struct TimelineResolved {
    progress: f32,
    elapsed_sec: u32,
    duration_sec: u32,
    anchor_pos_sec: f64,
    duration_exact_sec: f64,
    playback_rate: f32,
    anchor_at: Option<Instant>,
}

#[derive(Default)]
struct TimelineTracker {
    prev: Option<TimelinePrev>,
}

impl TimelineTracker {
    fn reset(&mut self) {
        self.prev = None;
    }

    fn resolve(&mut self, inp: &TimelineInput) -> TimelineResolved {
        if inp.end_ticks <= inp.start_ticks {
            self.reset();
            return TimelineResolved {
                progress: 0.0,
                elapsed_sec: 0,
                duration_sec: 0,
                anchor_pos_sec: 0.0,
                duration_exact_sec: 0.0,
                playback_rate: if inp.playing { 1.0 } else { 0.0 },
                anchor_at: None,
            };
        }

        let dur_ticks = inp.end_ticks - inp.start_ticks;
        let dur_sec = dur_ticks as f64 / TICKS_PER_SEC as f64;
        let raw_rel_ticks = (inp.pos_ticks - inp.start_ticks).clamp(0, dur_ticks);
        let eff_rate = if !inp.playing {
            0.0
        } else if let Some(r) = inp.playback_rate.filter(|r| r.is_finite() && *r > 0.01) {
            r.clamp(0.1, 8.0)
        } else {
            1.0
        };

        let key = TimelineTrackKey {
            app_id: inp.app_id.clone(),
            title: inp.title.clone(),
            artist: inp.artist.clone(),
            start_ticks: inp.start_ticks,
            end_ticks: inp.end_ticks,
        };

        let prev_same = self.prev.as_ref().filter(|p| p.key == key);
        let lu_stale = if let Some(p) = prev_same {
            if inp.last_updated_ft_ticks != p.raw_lu_ticks {
                false
            } else if inp.pos_ticks != p.raw_pos_ticks
                && inp.last_updated_ft_ticks >= MIN_VALID_FILETIME_TICKS
            {
                true
            } else {
                p.lu_stale
            }
        } else {
            false
        };

        let ft_delta = inp.now_ft_ticks.saturating_sub(inp.last_updated_ft_ticks);
        let lu_valid = !lu_stale
            && inp.last_updated_ft_ticks >= MIN_VALID_FILETIME_TICKS
            && (-MAX_FUTURE_SKEW_TICKS..=MAX_PAST_AGE_TICKS).contains(&ft_delta);

        let effective_rel_ticks = if inp.playing {
            if lu_valid {
                let delta_ticks = ft_delta.max(0);
                let extrap = (delta_ticks as f64 * eff_rate).round() as i64;
                raw_rel_ticks.saturating_add(extrap).clamp(0, dur_ticks)
            } else if let Some(p) = prev_same.filter(|p| p.playing && inp.pos_ticks == p.raw_pos_ticks)
            {
                let dt_ticks = (inp
                    .now_instant
                    .saturating_duration_since(p.anchor_instant)
                    .as_secs_f64()
                    * eff_rate
                    * TICKS_PER_SEC as f64)
                    .round() as i64;
                p.anchor_rel_ticks.saturating_add(dt_ticks).clamp(0, dur_ticks)
            } else {
                raw_rel_ticks
            }
        } else if let Some(p) =
            prev_same.filter(|p| !lu_valid && p.playing && inp.pos_ticks == p.raw_pos_ticks)
        {
            p.last_effective_rel_ticks.clamp(0, dur_ticks)
        } else {
            raw_rel_ticks
        };

        let keep_monotonic_anchor = !lu_valid
            && inp.playing
            && prev_same.is_some_and(|p| {
                p.playing
                    && inp.pos_ticks == p.raw_pos_ticks
                    && (eff_rate - p.rate).abs() <= 0.005
            });
        let (anchor_rel_ticks, anchor_instant) = if keep_monotonic_anchor {
            let p = prev_same.expect("checked Some");
            (p.anchor_rel_ticks, p.anchor_instant)
        } else {
            (effective_rel_ticks, inp.now_instant)
        };

        self.prev = Some(TimelinePrev {
            key,
            raw_pos_ticks: inp.pos_ticks,
            raw_lu_ticks: inp.last_updated_ft_ticks,
            playing: inp.playing,
            rate: eff_rate,
            anchor_rel_ticks,
            anchor_instant,
            last_effective_rel_ticks: effective_rel_ticks,
            lu_stale,
        });

        let anchor_pos_sec = effective_rel_ticks as f64 / TICKS_PER_SEC as f64;
        let progress = (anchor_pos_sec / dur_sec).clamp(0.0, 1.0) as f32;
        let duration_sec = dur_sec.round().max(0.0) as u32;
        let elapsed_sec = (anchor_pos_sec.floor().max(0.0) as u32).min(duration_sec);
        TimelineResolved {
            progress,
            elapsed_sec,
            duration_sec,
            anchor_pos_sec,
            duration_exact_sec: dur_sec,
            playback_rate: eff_rate as f32,
            anchor_at: inp.playing.then_some(inp.now_instant),
        }
    }
}

fn current_utc_filetime_ticks() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    (((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)) as i64
}

fn session_is_playing(
    session: &windows::Media::Control::GlobalSystemMediaTransportControlsSession,
) -> bool {
    session
        .GetPlaybackInfo()
        .and_then(|pb| pb.PlaybackStatus())
        .is_ok_and(|st| {
            st == windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
        })
}

fn session_has_valid_timeline(
    session: &windows::Media::Control::GlobalSystemMediaTransportControlsSession,
) -> bool {
    session.GetTimelineProperties().is_ok_and(|tl| {
        let start = tl.StartTime().map(|d| d.Duration).unwrap_or(0);
        let end = tl.EndTime().map(|d| d.Duration).unwrap_or(0);
        end > start
    })
}

fn pick_active_session(
    mgr: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
) -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    let current = mgr.GetCurrentSession().ok();
    if let Some(ref cur) = current {
        if session_is_playing(cur) && session_has_valid_timeline(cur) {
            return Some(cur.clone());
        }
    }

    let mut playing_valid = None;
    let mut playing_any = None;
    let mut first_valid = None;
    let mut first_any = None;

    if let Ok(sessions) = mgr.GetSessions() {
        let count = sessions.Size().unwrap_or(0);
        for idx in 0..count {
            let Ok(s) = sessions.GetAt(idx) else {
                continue;
            };
            let is_playing = session_is_playing(&s);
            let has_tl = session_has_valid_timeline(&s);
            if is_playing && has_tl {
                playing_valid = Some(s);
                break;
            }
            if is_playing && playing_any.is_none() {
                playing_any = Some(s.clone());
            }
            if has_tl && first_valid.is_none() {
                first_valid = Some(s.clone());
            }
            if first_any.is_none() {
                first_any = Some(s);
            }
        }
    }

    if let Some(s) = playing_valid {
        return Some(s);
    }
    if let Some(ref cur) = current {
        if session_is_playing(cur) {
            return Some(cur.clone());
        }
    }
    playing_any.or(current).or(first_valid).or(first_any)
}

#[derive(Clone, Copy, Debug)]
pub enum MediaAction {
    PlayPause,
    Next,
    Prev,
    Seek(f32),
}

#[derive(Default)]
struct MediaShared {
    enabled: bool,
    consumer_mask: u8,
    thread_running: bool,
    refresh_requested: bool,
    info: MediaSessionInfo,
    pending: VecDeque<MediaAction>,
    stop: bool,
}

struct MediaWorkerCore {
    shared: Arc<(Mutex<MediaShared>, Condvar)>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    gen: Arc<AtomicU64>,
}

impl Drop for MediaWorkerCore {
    fn drop(&mut self) {
        {
            let mut s = self.shared.0.lock().unwrap();
            s.stop = true;
            self.shared.1.notify_all();
        }
        if let Some(h) = self.thread.lock().unwrap().take() {
            let _ = h.join();
        }
    }
}

#[derive(Clone)]
pub struct MediaSessionWorker {
    core: Arc<MediaWorkerCore>,
}

impl Default for MediaSessionWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaSessionWorker {
    pub fn new() -> Self {
        Self {
            core: Arc::new(MediaWorkerCore {
                shared: Arc::new((Mutex::new(MediaShared::default()), Condvar::new())),
                thread: Mutex::new(None),
                gen: Arc::new(AtomicU64::new(1)),
            }),
        }
    }

    pub fn generation(&self) -> u64 {
        self.core.gen.load(Ordering::Acquire)
    }

    pub fn set_enabled(&mut self, enable: bool) {
        self.set_enabled_for(WorkerConsumer::Widgets, enable);
    }

    fn spawn_if_needed(&self) {
        let mut handle_slot = self.core.thread.lock().unwrap();
        if let Some(prev) = handle_slot.take() {
            let _ = prev.join();
        }
        let sb = self.core.shared.clone();
        let gb = self.core.gen.clone();
        *handle_slot = Some(
            std::thread::Builder::new()
                .name("litewall-gsmtc".into())
                .spawn(move || media_session_loop(sb, gb))
                .expect("spawn gsmtc worker"),
        );
    }

    pub fn set_enabled_for(&self, consumer: WorkerConsumer, enable: bool) {
        let should_spawn = {
            let mut s = self.core.shared.0.lock().unwrap();
            let bit = consumer.bit();
            let old_mask = s.consumer_mask;
            if enable {
                s.consumer_mask |= bit;
            } else {
                s.consumer_mask &= !bit;
            }
            let now_enabled = s.consumer_mask != 0;
            let changed = s.enabled != now_enabled || old_mask != s.consumer_mask;
            s.enabled = now_enabled;
            if changed {
                self.core.shared.1.notify_one();
            }
            if now_enabled && !s.thread_running && !s.stop {
                s.thread_running = true;
                true
            } else {
                false
            }
        };
        if should_spawn {
            self.spawn_if_needed();
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.core.shared.0.lock().unwrap().enabled
    }

    pub fn send_action(&self, action: MediaAction) {
        let (enabled, should_spawn) = {
            let mut s = self.core.shared.0.lock().unwrap();
            if !s.enabled {
                (false, false)
            } else {
                s.pending.push_back(action);
                let spawn = !s.thread_running && !s.stop;
                if spawn {
                    s.thread_running = true;
                }
                self.core.shared.1.notify_one();
                (true, spawn)
            }
        };
        if !enabled {
            match action {
                MediaAction::PlayPause => send_vk_tap(VK_MEDIA_PLAY_PAUSE),
                MediaAction::Next => send_vk_tap(VK_MEDIA_NEXT_TRACK),
                MediaAction::Prev => send_vk_tap(VK_MEDIA_PREV_TRACK),
                MediaAction::Seek(_) => {}
            }
            return;
        }
        if should_spawn {
            self.spawn_if_needed();
        }
    }

    pub fn request_refresh(&self) {
        let mut s = self.core.shared.0.lock().unwrap();
        if s.enabled {
            s.refresh_requested = true;
            self.core.shared.1.notify_one();
        }
    }

    pub fn info(&self) -> MediaSessionInfo {
        self.core
            .shared
            .0
            .lock()
            .unwrap()
            .info
            .with_live_timeline(Instant::now())
    }
}

fn fetch_session_album_art(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Arc<AlbumArtThumb>> {
    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = windows::Storage::Streams::DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()?;
    if loaded == 0 {
        return None;
    }
    let mut buf = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut buf).ok()?;
    let still = imaging::read_still_from_bytes(&buf, 96, 96).ok()?;
    let dominant_rgb = imaging::extract_dominant_rgb(&still);
    Some(Arc::new(AlbumArtThumb {
        width: still.width,
        height: still.height,
        pbgra: still.pixels,
        dominant_rgb,
    }))
}

fn smtc_action_succeeded(res: windows::core::Result<bool>) -> bool {
    matches!(res, Ok(true))
}

fn try_dispatch_smtc_action(
    session: &windows::Media::Control::GlobalSystemMediaTransportControlsSession,
    act: MediaAction,
) -> bool {
    let res = match act {
        MediaAction::PlayPause => session.TryTogglePlayPauseAsync().and_then(|o| o.join()),
        MediaAction::Next => session.TrySkipNextAsync().and_then(|o| o.join()),
        MediaAction::Prev => session.TrySkipPreviousAsync().and_then(|o| o.join()),
        MediaAction::Seek(ratio) => {
            let target = session.GetTimelineProperties().ok().and_then(|tl| {
                let start = tl.StartTime().map(|d| d.Duration).unwrap_or(0);
                let end = tl.EndTime().map(|d| d.Duration).unwrap_or(0);
                let min_seek = tl.MinSeekTime().map(|d| d.Duration).unwrap_or(start);
                let max_seek = tl.MaxSeekTime().map(|d| d.Duration).unwrap_or(end);
                let (lo, hi) = if max_seek > min_seek {
                    (min_seek, max_seek)
                } else {
                    (start, end)
                };
                (hi > lo).then(|| {
                    lo + ((hi - lo) as f64 * f64::from(ratio.clamp(0.0, 1.0))) as i64
                })
            });
            if let Some(pos_ticks) = target {
                session.TryChangePlaybackPositionAsync(pos_ticks).and_then(|o| o.join())
            } else {
                Ok(false)
            }
        }
    };
    smtc_action_succeeded(res)
}

fn media_session_loop(shared: Arc<(Mutex<MediaShared>, Condvar)>, gen: Arc<AtomicU64>) {
    let _com = MtaComGuard::enter();
    let mut manager: Option<windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager> = None;
    let mut last_art_key: (String, String) = (String::new(), String::new());
    let mut last_art: Option<Arc<AlbumArtThumb>> = None;
    let mut tracker = TimelineTracker::default();
    let mut idle_since: Option<Instant> = None;

    loop {
        let (enabled, action) = {
            let mut s = shared.0.lock().unwrap();
            if s.stop {
                s.thread_running = false;
                return;
            }
            if !s.enabled {
                // Immediately release WinRT SMTC session & album art RAM when idle.
                manager = None;
                last_art = None;
                last_art_key.0.clear();
                last_art_key.1.clear();
                tracker.reset();
                if s.info.active || s.info.album_art.is_some() {
                    s.info = MediaSessionInfo::default();
                    gen.fetch_add(1, Ordering::Release);
                }
                let wait = Duration::from_secs(30);
                let started = *idle_since.get_or_insert_with(Instant::now);
                let remaining = wait.saturating_sub(started.elapsed());
                if remaining.is_zero() {
                    s.thread_running = false;
                    return;
                }
                let (guard, timed_out) = shared.1.wait_timeout(s, remaining).unwrap();
                s = guard;
                if s.stop || (!s.enabled && timed_out.timed_out()) {
                    s.thread_running = false;
                    return;
                }
                continue;
            }
            idle_since = None;
            s.refresh_requested = false;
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
            let reset_tracker = matches!(
                act,
                MediaAction::Seek(_) | MediaAction::Next | MediaAction::Prev
            );
            if let Some(mgr) = &manager {
                let primary_id = if let Some(session) = pick_active_session(mgr) {
                    handled = try_dispatch_smtc_action(&session, act);
                    session.SourceAppUserModelId().map(|h| h.to_string_lossy()).ok()
                } else {
                    None
                };
                if !handled && !matches!(act, MediaAction::Seek(_)) {
                    if let Ok(sessions) = mgr.GetSessions() {
                        let count = sessions.Size().unwrap_or(0);
                        for idx in 0..count {
                            let Ok(s) = sessions.GetAt(idx) else {
                                continue;
                            };
                            let sid = s.SourceAppUserModelId().map(|h| h.to_string_lossy()).ok();
                            if primary_id.is_some() && sid == primary_id {
                                continue;
                            }
                            if try_dispatch_smtc_action(&s, act) {
                                handled = true;
                                break;
                            }
                        }
                    }
                }
            }
            if !handled {
                match act {
                    MediaAction::PlayPause => send_vk_tap(VK_MEDIA_PLAY_PAUSE),
                    MediaAction::Next => send_vk_tap(VK_MEDIA_NEXT_TRACK),
                    MediaAction::Prev => send_vk_tap(VK_MEDIA_PREV_TRACK),
                    MediaAction::Seek(_) => {}
                }
            }
            if reset_tracker {
                tracker.reset();
            }
            if handled {
                std::thread::sleep(Duration::from_millis(140));
            }
        }

        let mut next_info = MediaSessionInfo::default();
        if let Some(mgr) = &manager {
            if let Some(session) = pick_active_session(mgr) {
                next_info.active = true;
                let app_id = session
                    .SourceAppUserModelId()
                    .map(|h| h.to_string_lossy())
                    .unwrap_or_default();
                let mut playback_rate = None;
                if let Ok(pb) = session.GetPlaybackInfo() {
                    if let Ok(st) = pb.PlaybackStatus() {
                        next_info.playing =
                            st == windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
                    }
                    playback_rate = pb.PlaybackRate().and_then(|r| r.Value()).ok();
                }
                if let Ok(props_op) = session.TryGetMediaPropertiesAsync() {
                    if let Ok(props) = props_op.join() {
                        next_info.title = props.Title().map(|h| h.to_string_lossy()).unwrap_or_default();
                        next_info.artist = props.Artist().map(|h| h.to_string_lossy()).unwrap_or_default();
                        let art_key = (next_info.title.clone(), next_info.artist.clone());
                        if !art_key.0.is_empty() || !art_key.1.is_empty() {
                            if art_key != last_art_key {
                                last_art_key = art_key;
                                last_art = fetch_session_album_art(&props);
                            }
                            next_info.album_art = last_art.clone();
                        } else {
                            last_art_key.0.clear();
                            last_art_key.1.clear();
                            last_art = None;
                        }
                    }
                }
                if let Ok(tl) = session.GetTimelineProperties() {
                    let start = tl.StartTime().map(|d| d.Duration).unwrap_or(0);
                    let end = tl.EndTime().map(|d| d.Duration).unwrap_or(0);
                    let pos = tl.Position().map(|d| d.Duration).unwrap_or(0);
                    let lu_ticks = tl.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
                    let resolved = tracker.resolve(&TimelineInput {
                        app_id,
                        title: next_info.title.clone(),
                        artist: next_info.artist.clone(),
                        playing: next_info.playing,
                        playback_rate,
                        start_ticks: start,
                        end_ticks: end,
                        pos_ticks: pos,
                        last_updated_ft_ticks: lu_ticks,
                        now_ft_ticks: current_utc_filetime_ticks(),
                        now_instant: Instant::now(),
                    });
                    next_info.progress = resolved.progress;
                    next_info.elapsed_sec = resolved.elapsed_sec;
                    next_info.duration_sec = resolved.duration_sec;
                    next_info.anchor_pos_sec = resolved.anchor_pos_sec;
                    next_info.duration_exact_sec = resolved.duration_exact_sec;
                    next_info.playback_rate = resolved.playback_rate;
                    next_info.anchor_at = resolved.anchor_at;
                } else {
                    tracker.reset();
                }
            } else {
                tracker.reset();
            }
        } else {
            tracker.reset();
        }

        {
            let mut s = shared.0.lock().unwrap();
            if s.info != next_info {
                s.info = next_info;
                gen.fetch_add(1, Ordering::Release);
            }
            if !s.pending.is_empty() || s.refresh_requested {
                continue;
            }
            let wait = if s.info.playing {
                Duration::from_millis(1000)
            } else {
                Duration::from_millis(2500)
            };
            let (guard, _) = shared.1.wait_timeout(s, wait).unwrap();
            if guard.stop {
                let mut g = guard;
                g.thread_running = false;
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
    pub fn release_stills(&mut self) {
        for entry in self.entries.values_mut() {
            entry.still = None;
        }
    }

    pub fn get_photo(&mut self, param: &str, fallback_poster: &str, advance_step: bool) -> (String, Option<Arc<Still>>) {
        let source = if !param.trim().is_empty() {
            param.trim().to_string()
        } else if !fallback_poster.trim().is_empty() {
            fallback_poster.trim().to_string()
        } else {
            return ("Add Photo Path".into(), None);
        };

        if !self.entries.contains_key(&source) && self.entries.len() >= 2 {
            if let Some(evict) = self.entries.keys().next().cloned() {
                self.entries.remove(&evict);
            }
        }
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

    #[test]
    fn smtc_timeline_extrapolates_stale_position_using_last_updated_time() {
        let mut tracker = TimelineTracker::default();
        let now_ft = 134_427_084_740_000_000i64;
        let now_inst = Instant::now();
        let r = tracker.resolve(&TimelineInput {
            app_id: "Brave".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            playing: true,
            playback_rate: Some(1.0),
            start_ticks: 0,
            end_ticks: 120 * TICKS_PER_SEC,
            pos_ticks: 10 * TICKS_PER_SEC,
            last_updated_ft_ticks: now_ft - 50 * TICKS_PER_SEC,
            now_ft_ticks: now_ft,
            now_instant: now_inst,
        });
        assert_eq!(r.elapsed_sec, 60);
        assert_eq!(r.duration_sec, 120);
        assert!((r.progress - 0.5).abs() < 0.01);
        let info = MediaSessionInfo {
            active: true,
            playing: true,
            progress: r.progress,
            elapsed_sec: r.elapsed_sec,
            duration_sec: r.duration_sec,
            anchor_pos_sec: r.anchor_pos_sec,
            duration_exact_sec: r.duration_exact_sec,
            playback_rate: r.playback_rate,
            anchor_at: r.anchor_at,
            ..MediaSessionInfo::default()
        };
        let (p5, e5, d5) = info.resolved_timeline(now_inst + Duration::from_secs(5));
        assert_eq!(e5, 65);
        assert_eq!(d5, 120);
        assert!((p5 - (65.0 / 120.0)).abs() < 0.01);
    }

    #[test]
    fn smtc_timeline_respects_playback_rate_and_clamps_to_duration() {
        let mut tracker = TimelineTracker::default();
        let now_ft = 134_427_084_740_000_000i64;
        let now_inst = Instant::now();
        let r = tracker.resolve(&TimelineInput {
            app_id: "Chrome".into(),
            title: "Podcast".into(),
            artist: "Host".into(),
            playing: true,
            playback_rate: Some(1.5),
            start_ticks: 0,
            end_ticks: 120 * TICKS_PER_SEC,
            pos_ticks: 10 * TICKS_PER_SEC,
            last_updated_ft_ticks: now_ft - 20 * TICKS_PER_SEC,
            now_ft_ticks: now_ft,
            now_instant: now_inst,
        });
        assert_eq!(r.elapsed_sec, 40);
        assert!((r.playback_rate - 1.5).abs() < 0.001);

        let r_clamp = tracker.resolve(&TimelineInput {
            app_id: "Chrome".into(),
            title: "Podcast".into(),
            artist: "Host".into(),
            playing: true,
            playback_rate: Some(2.0),
            start_ticks: 0,
            end_ticks: 120 * TICKS_PER_SEC,
            pos_ticks: 100 * TICKS_PER_SEC,
            last_updated_ft_ticks: now_ft - 40 * TICKS_PER_SEC,
            now_ft_ticks: now_ft,
            now_instant: now_inst,
        });
        assert_eq!(r_clamp.elapsed_sec, 120);
        assert!((r_clamp.progress - 1.0).abs() < 0.0001);
    }

    #[test]
    fn smtc_timeline_freezes_when_paused() {
        let mut tracker = TimelineTracker::default();
        let now_ft = 134_427_084_740_000_000i64;
        let now_inst = Instant::now();
        let r = tracker.resolve(&TimelineInput {
            app_id: "Brave".into(),
            title: "Snap".into(),
            artist: "Rosa Linn".into(),
            playing: false,
            playback_rate: Some(0.0),
            start_ticks: 0,
            end_ticks: 195 * TICKS_PER_SEC,
            pos_ticks: 80 * TICKS_PER_SEC,
            last_updated_ft_ticks: now_ft - 146 * TICKS_PER_SEC,
            now_ft_ticks: now_ft,
            now_instant: now_inst,
        });
        assert_eq!(r.elapsed_sec, 80);
        assert!(r.anchor_at.is_none());
        let info = MediaSessionInfo {
            active: true,
            playing: false,
            progress: r.progress,
            elapsed_sec: r.elapsed_sec,
            duration_sec: r.duration_sec,
            anchor_pos_sec: r.anchor_pos_sec,
            duration_exact_sec: r.duration_exact_sec,
            playback_rate: r.playback_rate,
            anchor_at: r.anchor_at,
            ..MediaSessionInfo::default()
        };
        let (_, e30, _) = info.resolved_timeline(now_inst + Duration::from_secs(30));
        assert_eq!(e30, 80);
    }

    #[test]
    fn smtc_timeline_monotonic_fallback_when_last_updated_missing() {
        let mut tracker = TimelineTracker::default();
        let now_ft = 134_427_084_740_000_000i64;
        let t0 = Instant::now();
        let r0 = tracker.resolve(&TimelineInput {
            app_id: "Player".into(),
            title: "Track A".into(),
            artist: "Band".into(),
            playing: true,
            playback_rate: Some(1.0),
            start_ticks: 0,
            end_ticks: 180 * TICKS_PER_SEC,
            pos_ticks: 10 * TICKS_PER_SEC,
            last_updated_ft_ticks: 0,
            now_ft_ticks: now_ft,
            now_instant: t0,
        });
        assert_eq!(r0.elapsed_sec, 10);

        let r1 = tracker.resolve(&TimelineInput {
            app_id: "Player".into(),
            title: "Track A".into(),
            artist: "Band".into(),
            playing: true,
            playback_rate: Some(1.0),
            start_ticks: 0,
            end_ticks: 180 * TICKS_PER_SEC,
            pos_ticks: 10 * TICKS_PER_SEC,
            last_updated_ft_ticks: 0,
            now_ft_ticks: now_ft + 12 * TICKS_PER_SEC,
            now_instant: t0 + Duration::from_secs(12),
        });
        assert_eq!(r1.elapsed_sec, 22);

        let r_pause = tracker.resolve(&TimelineInput {
            app_id: "Player".into(),
            title: "Track A".into(),
            artist: "Band".into(),
            playing: false,
            playback_rate: Some(0.0),
            start_ticks: 0,
            end_ticks: 180 * TICKS_PER_SEC,
            pos_ticks: 10 * TICKS_PER_SEC,
            last_updated_ft_ticks: 0,
            now_ft_ticks: now_ft + 13 * TICKS_PER_SEC,
            now_instant: t0 + Duration::from_secs(13),
        });
        assert_eq!(r_pause.elapsed_sec, 22);

        let r_seek = tracker.resolve(&TimelineInput {
            app_id: "Player".into(),
            title: "Track A".into(),
            artist: "Band".into(),
            playing: true,
            playback_rate: Some(1.0),
            start_ticks: 0,
            end_ticks: 180 * TICKS_PER_SEC,
            pos_ticks: 95 * TICKS_PER_SEC,
            last_updated_ft_ticks: 0,
            now_ft_ticks: now_ft + 14 * TICKS_PER_SEC,
            now_instant: t0 + Duration::from_secs(14),
        });
        assert_eq!(r_seek.elapsed_sec, 95);

        let r_new_track = tracker.resolve(&TimelineInput {
            app_id: "Player".into(),
            title: "Track B".into(),
            artist: "Band".into(),
            playing: true,
            playback_rate: Some(1.0),
            start_ticks: 0,
            end_ticks: 180 * TICKS_PER_SEC,
            pos_ticks: 3 * TICKS_PER_SEC,
            last_updated_ft_ticks: 0,
            now_ft_ticks: now_ft + 15 * TICKS_PER_SEC,
            now_instant: t0 + Duration::from_secs(15),
        });
        assert_eq!(r_new_track.elapsed_sec, 3);
    }

    #[test]
    fn smtc_timeline_prevents_double_counting_when_pos_moves_with_static_last_updated() {
        let mut tracker = TimelineTracker::default();
        let t0_ft = 134_427_084_740_000_000i64;
        let t0 = Instant::now();
        let r0 = tracker.resolve(&TimelineInput {
            app_id: "WinApp".into(),
            title: "LivePos".into(),
            artist: "Dev".into(),
            playing: true,
            playback_rate: Some(1.0),
            start_ticks: 0,
            end_ticks: 200 * TICKS_PER_SEC,
            pos_ticks: 0,
            last_updated_ft_ticks: t0_ft,
            now_ft_ticks: t0_ft,
            now_instant: t0,
        });
        assert_eq!(r0.elapsed_sec, 0);

        let r1 = tracker.resolve(&TimelineInput {
            app_id: "WinApp".into(),
            title: "LivePos".into(),
            artist: "Dev".into(),
            playing: true,
            playback_rate: Some(1.0),
            start_ticks: 0,
            end_ticks: 200 * TICKS_PER_SEC,
            pos_ticks: 10 * TICKS_PER_SEC,
            last_updated_ft_ticks: t0_ft,
            now_ft_ticks: t0_ft + 10 * TICKS_PER_SEC,
            now_instant: t0 + Duration::from_secs(10),
        });
        assert_eq!(r1.elapsed_sec, 10);
    }

    #[test]
    fn smtc_timeline_handles_live_stream_zero_duration() {
        let mut tracker = TimelineTracker::default();
        let now_ft = 134_427_084_740_000_000i64;
        let r = tracker.resolve(&TimelineInput {
            app_id: "Browser".into(),
            title: "Live Radio".into(),
            artist: "Stream".into(),
            playing: true,
            playback_rate: Some(1.0),
            start_ticks: 0,
            end_ticks: 0,
            pos_ticks: 45 * TICKS_PER_SEC,
            last_updated_ft_ticks: now_ft,
            now_ft_ticks: now_ft,
            now_instant: Instant::now(),
        });
        assert_eq!(r.elapsed_sec, 0);
        assert_eq!(r.duration_sec, 0);
        assert_eq!(r.progress, 0.0);
        assert!(r.anchor_at.is_none());
    }

    #[test]
    fn phase_sin_and_cos_are_continuous_across_tau_boundaries() {
        let dt = 0.02f64;
        for &speed in &[1.3f64, 2.2, 2.4, 5.1, 8.4] {
            let max_step = (speed * dt) as f32 + 0.002;
            let mut prev_s = phase_sin(0.0, speed, 0.7);
            let mut prev_c = phase_cos(0.0, speed, 0.7);
            for step in 1..=600 {
                let t = step as f64 * dt;
                let s = phase_sin(t, speed, 0.7);
                let c = phase_cos(t, speed, 0.7);
                assert!(
                    (s - prev_s).abs() <= max_step,
                    "sin discontinuity at speed={speed} t={t}: {} -> {}",
                    prev_s,
                    s
                );
                assert!(
                    (c - prev_c).abs() <= max_step,
                    "cos discontinuity at speed={speed} t={t}: {} -> {}",
                    prev_c,
                    c
                );
                prev_s = s;
                prev_c = c;
            }
        }
    }

    #[test]
    fn beat_envelope_reacts_to_transients_and_normalizes_quiet_tracks() {
        let mut env = AudioBeatEnvelope::new();
        let dt = 0.085f32;
        let mut t = 0.0f64;

        // Quiet steady track (~0.12 peak): AGC adapts and settles.
        for _ in 0..35 {
            env.step(dt, t, Some((0.12, 0.12, 0.12)), false);
            t += f64::from(dt);
        }
        assert!(env.using_live_audio());
        let pre_energy = env.beat_energy();
        let pre_center = env.bars()[2];

        // Kick transient at 2x quiet level spikes beat_energy and center bar.
        env.step(dt, t, Some((0.24, 0.24, 0.24)), false);
        t += f64::from(dt);
        let hit_energy = env.beat_energy();
        let hit_center = env.bars()[2];
        assert!(
            hit_energy > pre_energy + 0.12,
            "expected transient boost: pre={pre_energy} hit={hit_energy}"
        );
        assert!(
            hit_center > pre_center + 0.10,
            "expected center bar punch: pre={pre_center} hit={hit_center}"
        );

        // Decays smoothly back down afterward.
        for _ in 0..10 {
            env.step(dt, t, Some((0.12, 0.12, 0.12)), false);
            t += f64::from(dt);
        }
        assert!(env.beat_energy() < hit_energy);

        // Stereo bias: left loud, right quiet.
        for _ in 0..8 {
            env.step(dt, t, Some((0.9, 0.9, 0.1)), false);
            t += f64::from(dt);
        }
        assert!(env.bars()[0] > env.bars()[4] + 0.12);

        // Mute settles bars low and drops beat energy.
        for _ in 0..16 {
            env.step(dt, t, Some((0.0, 0.0, 0.0)), true);
            t += f64::from(dt);
        }
        assert!(env.bars().iter().all(|&b| b < 0.10));
        assert!(env.beat_energy() < 0.08);

        // Unavailable audio device transitions to seamless bounded fallback.
        let mut fb_env = AudioBeatEnvelope::new();
        let mut prev_fb = [0.0f32; 5];
        for step in 0..120 {
            let tt = step as f64 * f64::from(dt);
            fb_env.step(dt, tt, None, false);
            assert!(!fb_env.using_live_audio());
            let bars = fb_env.bars();
            for i in 0..5 {
                assert!((0.04..=0.90).contains(&bars[i]));
                if step > 10 {
                    assert!(
                        (bars[i] - prev_fb[i]).abs() < 0.35,
                        "fallback jump on bar {i} step {step}: {} -> {}",
                        prev_fb[i],
                        bars[i]
                    );
                }
            }
            prev_fb = bars;
        }
    }

    #[test]
    fn shared_media_and_net_workers_refcount_consumers_and_roundtrip_cache() {
        let media = MediaSessionWorker::new();
        let media_clone = media.clone();
        media.set_enabled_for(WorkerConsumer::TopBar, true);
        assert!(media_clone.is_enabled());
        media_clone.set_enabled_for(WorkerConsumer::Widgets, true);
        media.set_enabled_for(WorkerConsumer::TopBar, false);
        assert!(
            media_clone.is_enabled(),
            "disabling TopBar must keep media worker enabled for Widgets"
        );
        media_clone.set_enabled_for(WorkerConsumer::Widgets, false);
        assert!(!media.is_enabled());

        let net = NetFeedWorker::new();
        let net_clone = net.clone();
        net.configure_for(WorkerConsumer::Widgets, true, "Tokyo", false, "");
        net_clone.configure_for(WorkerConsumer::LockScreen, true, "London", true, "BTC");
        assert!(net.is_consumer_active(WorkerConsumer::Widgets));
        assert!(net.is_consumer_active(WorkerConsumer::LockScreen));
        net.configure_for(WorkerConsumer::Widgets, false, "", false, "");
        assert!(!net.is_consumer_active(WorkerConsumer::Widgets));
        assert!(net_clone.is_consumer_active(WorkerConsumer::LockScreen));
        net_clone.configure_for(WorkerConsumer::LockScreen, false, "", false, "");
        assert!(!net.is_consumer_active(WorkerConsumer::LockScreen));

        // Verify disk cache JSON round-trips both weather and tickers.
        let mut s = NetFeedShared::default();
        s.weather.insert(
            "tokyo".into(),
            WeatherData {
                city: "Tokyo".into(),
                temp_c: 18.5,
                condition: "CLEAR".into(),
                glyph: WeatherGlyphKind::Sun,
                uv_index: 3.0,
                wind_kmh: 9.0,
                lat: Some(35.6762),
                lon: Some(139.6503),
                fetched_epoch_s: 123456,
            },
        );
        s.tickers.insert(
            "BTC,NVDA".into(),
            (
                123456,
                vec![TickerQuote {
                    symbol: "BTC".into(),
                    price: 95000.0,
                    change_pct: 2.5,
                    ok: true,
                }],
            ),
        );
        let doc = net_cache_to_json(&s);
        let mut restored = NetFeedShared::default();
        net_cache_from_json(&doc, &mut restored);
        assert_eq!(restored.weather.get("tokyo").unwrap().city, "Tokyo");
        assert_eq!(restored.weather.get("tokyo").unwrap().lat, Some(35.6762));
        assert_eq!(restored.weather.get("tokyo").unwrap().lon, Some(139.6503));
        let (ep, quotes) = restored.tickers.get("BTC,NVDA").unwrap();
        assert_eq!(*ep, 123456);
        assert_eq!(quotes.len(), 1);
        assert_eq!(quotes[0].symbol, "BTC");
        assert!(quotes[0].ok);
    }

    #[test]
    fn smtc_action_succeeded_rejects_ok_false_so_vk_fallback_fires() {
        assert!(smtc_action_succeeded(Ok(true)));
        assert!(!smtc_action_succeeded(Ok(false)));
        assert!(!smtc_action_succeeded(Err(windows::core::Error::from_hresult(
            windows::core::HRESULT(0x8000_4005u32 as i32),
        ))));
    }

    #[test]
    fn brightness_controller_sync_poll_and_clamp() {
        let ctl = BrightnessController::new();
        let mut last_seq = 0u64;
        assert_eq!(ctl.current_pct(), 80);
        assert_eq!(ctl.poll_change(&mut last_seq), None);

        // sync_observed_pct clamps to 100 and updates cached_pct without waking seq.
        ctl.sync_observed_pct(140);
        assert_eq!(ctl.current_pct(), 100);
        assert_eq!(ctl.poll_change(&mut last_seq), None);

        ctl.sync_observed_pct(42);
        assert_eq!(ctl.current_pct(), 42);

        // Simulated worker probe publish updates seq and returns once per sequence bump.
        ctl.cached_pct.store(67, Ordering::Release);
        ctl.seq.fetch_add(1, Ordering::AcqRel);
        assert_eq!(ctl.poll_change(&mut last_seq), Some(67));
        assert_eq!(ctl.poll_change(&mut last_seq), None);
        drop(ctl);
    }
}
