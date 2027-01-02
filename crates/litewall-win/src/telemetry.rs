//! Zero-overhead, pure Win32 / kernel hardware telemetry sampler:
//! - CPU: `GetSystemTimes` + optional dynamic `CallNtPowerInformation(ProcessorInformation)`
//! - RAM: `GlobalMemoryStatusEx`
//! - GPU: cached DXGI physical adapter LUIDs + dynamic `D3DKMTQueryStatistics` (zero D3D device creation)
//! - Network: dynamic `GetIfTable2` / `GetIfEntry2` / `FreeMibTable` 64-bit interface counters
//! - SSD / Disk: cached `PhysicalDriveN` (fallback logical fixed drives) `IOCTL_DISK_PERFORMANCE`
//!
//! Zero PDH, zero WMI, zero admin rights, zero static imports from `iphlpapi.dll` or `powrprof.dll`.

use crate::handles::OwnedHandle;
use crate::strings::to_wide;
use litewall_core::taskbar_hud::{DriveSpaceSample, TaskbarHudSettings, TelemetrySample};
use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::Instant;
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{FILETIME, HANDLE, LUID};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::NetworkManagement::IpHelper::{MIB_IF_ROW2, MIB_IF_TABLE2};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, FILE_ATTRIBUTE_NORMAL,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::{
    GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
};
use windows::Win32::System::Threading::GetSystemTimes;

const IOCTL_DISK_PERFORMANCE: u32 = 0x0007_0020;
const PROCESSOR_INFORMATION_LEVEL: i32 = 11;
const D3DKMT_QUERYSTATISTICS_ADAPTER: u32 = 0;
const D3DKMT_QUERYSTATISTICS_SEGMENT: u32 = 3;
const D3DKMT_QUERYSTATISTICS_NODE: u32 = 5;
const MAX_GPU_NODES: u32 = 64;
const MAX_GPU_SEGMENTS: u32 = 32;

type CallNtPowerInfoFn =
    unsafe extern "system" fn(i32, *const c_void, u32, *mut c_void, u32) -> i32;
type D3dKmtQueryStatsFn = unsafe extern "system" fn(*mut c_void) -> i32;
type GetIfTable2Fn = unsafe extern "system" fn(*mut *mut MIB_IF_TABLE2) -> u32;
type GetIfEntry2Fn = unsafe extern "system" fn(*mut MIB_IF_ROW2) -> u32;
type FreeMibTableFn = unsafe extern "system" fn(*const c_void);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPowerInformation {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle_state: u32,
    current_idle_state: u32,
}

fn call_nt_power_info_fn() -> Option<CallNtPowerInfoFn> {
    static FN: OnceLock<Option<usize>> = OnceLock::new();
    let addr = *FN.get_or_init(|| unsafe {
        let m = GetModuleHandleW(windows::core::w!("powrprof.dll"))
            .or_else(|_| LoadLibraryW(windows::core::w!("powrprof.dll")))
            .ok()?;
        let p = GetProcAddress(m, PCSTR(c"CallNtPowerInformation".as_ptr().cast()))?;
        Some(p as usize)
    });
    addr.map(|p| unsafe { std::mem::transmute::<usize, CallNtPowerInfoFn>(p) })
}

fn d3dkmt_query_stats_fn() -> Option<D3dKmtQueryStatsFn> {
    static FN: OnceLock<Option<usize>> = OnceLock::new();
    let addr = *FN.get_or_init(|| unsafe {
        let m = GetModuleHandleW(windows::core::w!("gdi32.dll"))
            .or_else(|_| LoadLibraryW(windows::core::w!("gdi32.dll")))
            .ok()?;
        let p = GetProcAddress(m, PCSTR(c"D3DKMTQueryStatistics".as_ptr().cast()))?;
        Some(p as usize)
    });
    addr.map(|p| unsafe { std::mem::transmute::<usize, D3dKmtQueryStatsFn>(p) })
}

fn iphlp_fns() -> Option<(GetIfTable2Fn, FreeMibTableFn, Option<GetIfEntry2Fn>)> {
    static FNS: OnceLock<Option<(usize, usize, usize)>> = OnceLock::new();
    let triple = *FNS.get_or_init(|| unsafe {
        let m = GetModuleHandleW(windows::core::w!("iphlpapi.dll"))
            .or_else(|_| LoadLibraryW(windows::core::w!("iphlpapi.dll")))
            .ok()?;
        let get_fn = GetProcAddress(m, PCSTR(c"GetIfTable2".as_ptr().cast()))?;
        let free_fn = GetProcAddress(m, PCSTR(c"FreeMibTable".as_ptr().cast()))?;
        let entry_fn = GetProcAddress(m, PCSTR(c"GetIfEntry2".as_ptr().cast()))
            .map(|p| p as usize)
            .unwrap_or(0);
        Some((get_fn as usize, free_fn as usize, entry_fn))
    });
    triple.map(|(g, f, e)| unsafe {
        (
            std::mem::transmute::<usize, GetIfTable2Fn>(g),
            std::mem::transmute::<usize, FreeMibTableFn>(f),
            (e != 0).then(|| std::mem::transmute::<usize, GetIfEntry2Fn>(e)),
        )
    })
}

#[inline]
fn filetime_to_u64(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

#[inline]
fn read_i64_le(buf: &[u8], off: usize) -> i64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[off..off + 8]);
    i64::from_le_bytes(b)
}

#[inline]
fn read_u64_le(buf: &[u8], off: usize) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[off..off + 8]);
    u64::from_le_bytes(b)
}

#[inline]
fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    let mut b = [0u8; 4];
    b.copy_from_slice(&buf[off..off + 4]);
    u32::from_le_bytes(b)
}

#[derive(Clone, Debug, Default)]
pub struct NetAdapterInfo {
    pub kind: String,
    pub link_mbps: u64,
}

#[derive(Clone, Debug, Default)]
pub struct GpuHardwareInfo {
    pub name: String,
    pub vram_gb: f32,
}

struct CachedGpuAdapter {
    luid: LUID,
    name: String,
    node_count: u32,
    dedicated_vram: u64,
    dedicated_segments: Vec<u32>,
    shared_segments: Vec<u32>,
    active_nodes: Vec<bool>,
    node_idle_streak: Vec<u8>,
    prev_node_rt: Vec<Option<(i64, Instant)>>,
    has_output: bool,
    idle_streak: u8,
    skip_ticks: u8,
}

struct CachedDiskHandle {
    handle: OwnedHandle,
    prev_read_bytes: Option<i64>,
    prev_write_bytes: Option<i64>,
    prev_idle_100ns: Option<i64>,
    prev_query_100ns: Option<i64>,
    prev_rw_100ns: Option<i64>,
}

pub struct SystemTelemetry {
    cpu_power_buf: Vec<ProcessorPowerInformation>,
    prev_cpu: Option<(u64, u64, u64)>,
    last_cpu_pct: f32,

    gpus: Vec<CachedGpuAdapter>,
    gpu_probed: bool,
    gpu_node_scan_tick: u32,
    gpu_vram_tick: u32,
    last_vram_used: u64,
    last_vram_total: u64,
    gpu_fail_streak: u32,
    gpu_reprobe_at: Option<Instant>,
    last_gpu_pct: f32,

    prev_net: Option<(u64, u64, Instant)>,
    last_net_down: f64,
    last_net_up: f64,
    net_info: NetAdapterInfo,
    cached_net_luids: Vec<u64>,
    net_table_refreshed_at: Option<Instant>,

    disks: Vec<CachedDiskHandle>,
    disks_probed: bool,
    disks_prev_at: Option<Instant>,
    last_ssd_read: f64,
    last_ssd_write: f64,
    last_ssd_active: f32,

    cached_drives: Vec<DriveSpaceSample>,
    last_drives_at: Option<Instant>,
}

impl Default for SystemTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemTelemetry {
    pub fn new() -> Self {
        let mut info = SYSTEM_INFO::default();
        unsafe { GetSystemInfo(&mut info) };
        let cpu_count = (info.dwNumberOfProcessors as usize).clamp(1, 256);
        Self {
            cpu_power_buf: vec![ProcessorPowerInformation::default(); cpu_count],
            prev_cpu: None,
            last_cpu_pct: 0.0,
            gpus: Vec::new(),
            gpu_probed: false,
            gpu_node_scan_tick: 0,
            gpu_vram_tick: 0,
            last_vram_used: 0,
            last_vram_total: 0,
            gpu_fail_streak: 0,
            gpu_reprobe_at: None,
            last_gpu_pct: 0.0,
            prev_net: None,
            last_net_down: 0.0,
            last_net_up: 0.0,
            net_info: NetAdapterInfo {
                kind: "Network".into(),
                link_mbps: 0,
            },
            cached_net_luids: Vec::new(),
            net_table_refreshed_at: None,
            disks: Vec::new(),
            disks_probed: false,
            disks_prev_at: None,
            last_ssd_read: 0.0,
            last_ssd_write: 0.0,
            last_ssd_active: 0.0,
            cached_drives: Vec::new(),
            last_drives_at: None,
        }
    }

    pub fn sample(&mut self, settings: &TaskbarHudSettings) -> TelemetrySample {
        self.sample_mask(
            settings.show_cpu,
            settings.cpu_unit == "ghz",
            settings.show_ram,
            settings.show_gpu,
            settings.gpu_unit.starts_with("vram"),
            settings.show_net,
            settings.show_ssd,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sample_mask(
        &mut self,
        cpu: bool,
        ghz: bool,
        ram: bool,
        gpu: bool,
        vram: bool,
        net: bool,
        ssd: bool,
    ) -> TelemetrySample {
        let mut out = TelemetrySample::default();

        if cpu || ghz {
            self.sample_cpu(ghz, &mut out);
        }
        if ram {
            self.sample_ram(&mut out);
        }
        if gpu || vram {
            self.sample_gpu(vram, &mut out);
        }
        if net {
            self.sample_net(&mut out);
        }
        if ssd {
            self.sample_ssd(&mut out);
        }
        out
    }

    pub fn gpu_hardware_info(&mut self) -> GpuHardwareInfo {
        if !self.gpu_probed {
            self.probe_gpus();
        }
        let chosen = self
            .gpus
            .iter()
            .filter(|g| g.dedicated_vram >= 512 * 1024 * 1024)
            .max_by_key(|g| g.dedicated_vram)
            .or_else(|| self.gpus.first());
        match chosen {
            Some(g) => GpuHardwareInfo {
                name: g.name.clone(),
                vram_gb: (g.dedicated_vram as f64 / (1024.0 * 1024.0 * 1024.0)) as f32,
            },
            None => GpuHardwareInfo::default(),
        }
    }

    pub fn net_adapter_info(&self) -> NetAdapterInfo {
        self.net_info.clone()
    }

    fn sample_cpu(&mut self, want_ghz: bool, out: &mut TelemetrySample) {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok() {
            let i = filetime_to_u64(idle);
            let k = filetime_to_u64(kernel);
            let u = filetime_to_u64(user);
            if let Some((pi, pk, pu)) = self.prev_cpu {
                let di = i.saturating_sub(pi);
                let dk = k.saturating_sub(pk);
                let du = u.saturating_sub(pu);
                let total = dk.saturating_add(du);
                let busy = total.saturating_sub(di);
                if total > 0 {
                    self.last_cpu_pct =
                        ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32;
                }
            }
            self.prev_cpu = Some((i, k, u));
        }
        out.cpu_pct = self.last_cpu_pct;

        if want_ghz {
            if let Some(call) = call_nt_power_info_fn() {
                let bytes = (self.cpu_power_buf.len()
                    * std::mem::size_of::<ProcessorPowerInformation>()) as u32;
                let st = unsafe {
                    call(
                        PROCESSOR_INFORMATION_LEVEL,
                        std::ptr::null(),
                        0,
                        self.cpu_power_buf.as_mut_ptr().cast(),
                        bytes,
                    )
                };
                if st == 0 {
                    let mut sum = 0u64;
                    let mut cnt = 0u64;
                    let mut fallback_max = 0u32;
                    for row in &self.cpu_power_buf {
                        fallback_max = fallback_max.max(row.max_mhz);
                        if row.current_mhz > 0 {
                            sum += u64::from(row.current_mhz);
                            cnt += 1;
                        }
                    }
                    let mhz = if cnt > 0 {
                        (sum as f64) / (cnt as f64)
                    } else {
                        f64::from(fallback_max)
                    };
                    if mhz > 0.0 {
                        out.cpu_ghz = (mhz / 1000.0) as f32;
                    }
                }
            }
        }
    }

    fn sample_ram(&self, out: &mut TelemetrySample) {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() {
            out.ram_total_bytes = mem.ullTotalPhys;
            out.ram_avail_bytes = mem.ullAvailPhys;
            out.ram_used_bytes = mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys);
            out.ram_pct = if mem.ullTotalPhys > 0 {
                ((out.ram_used_bytes as f64 / mem.ullTotalPhys as f64) * 100.0).clamp(0.0, 100.0)
                    as f32
            } else {
                (mem.dwMemoryLoad as f32).clamp(0.0, 100.0)
            };
        }
    }

    fn probe_gpus(&mut self) {
        self.gpus.clear();
        self.gpu_probed = true;
        self.gpu_node_scan_tick = 0;
        self.gpu_fail_streak = 0;

        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            self.gpu_reprobe_at = Some(Instant::now() + std::time::Duration::from_secs(60));
            return;
        };
        let query_fn = d3dkmt_query_stats_fn();

        let mut index = 0u32;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
            index += 1;
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0 {
                continue;
            }
            let mut segment_count = 0u32;
            let mut node_count = 0u32;
            let mut dedicated_segments = Vec::new();
            let mut shared_segments = Vec::new();
            #[cfg(target_pointer_width = "64")]
            if let Some(qfn) = query_fn {
                let mut buf = [0u8; 1024];
                buf[0..4].copy_from_slice(&D3DKMT_QUERYSTATISTICS_ADAPTER.to_le_bytes());
                buf[4..8].copy_from_slice(&desc.AdapterLuid.LowPart.to_le_bytes());
                buf[8..12].copy_from_slice(&desc.AdapterLuid.HighPart.to_le_bytes());
                let st = unsafe { qfn(buf.as_mut_ptr().cast()) };
                if st == 0 {
                    segment_count = read_u32_le(&buf, 24).min(MAX_GPU_SEGMENTS);
                    node_count = read_u32_le(&buf, 28).min(MAX_GPU_NODES);
                    for seg in 0..segment_count {
                        let mut sbuf = [0u8; 1024];
                        sbuf[0..4].copy_from_slice(&D3DKMT_QUERYSTATISTICS_SEGMENT.to_le_bytes());
                        sbuf[4..8].copy_from_slice(&desc.AdapterLuid.LowPart.to_le_bytes());
                        sbuf[8..12].copy_from_slice(&desc.AdapterLuid.HighPart.to_le_bytes());
                        sbuf[800..804].copy_from_slice(&seg.to_le_bytes());
                        if unsafe { qfn(sbuf.as_mut_ptr().cast()) } != 0 {
                            continue;
                        }
                        let aperture = read_u32_le(&sbuf, 64);
                        let limit = read_u64_le(&sbuf, 24);
                        if limit == 0 {
                            continue;
                        }
                        if aperture == 0 {
                            dedicated_segments.push(seg);
                        } else {
                            shared_segments.push(seg);
                        }
                    }
                }
            }
            let _ = segment_count;
            let active_nodes = vec![false; node_count as usize];
            let node_idle_streak = vec![0u8; node_count as usize];
            let prev_node_rt = vec![None; node_count as usize];
            let end = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..end])
                .trim()
                .to_string();
            let has_output = unsafe { adapter.EnumOutputs(0).is_ok() };
            let dedicated_vram = desc.DedicatedVideoMemory as u64;
            let initial_skip = if !has_output && dedicated_vram >= 512 * 1024 * 1024 {
                10
            } else {
                0
            };
            self.gpus.push(CachedGpuAdapter {
                luid: desc.AdapterLuid,
                name,
                node_count,
                dedicated_vram,
                dedicated_segments,
                shared_segments,
                active_nodes,
                node_idle_streak,
                prev_node_rt,
                has_output,
                idle_streak: 0,
                skip_ticks: initial_skip,
            });
        }
        self.gpu_reprobe_at = if self.gpus.is_empty() {
            Some(Instant::now() + std::time::Duration::from_secs(60))
        } else {
            None
        };
    }

    fn sample_gpu(&mut self, want_vram: bool, out: &mut TelemetrySample) {
        let now = Instant::now();
        if !self.gpu_probed || self.gpu_reprobe_at.is_some_and(|at| now >= at) {
            self.probe_gpus();
        }
        if self.gpus.is_empty() {
            out.gpu_available = false;
            return;
        }
        out.gpu_available = true;

        #[cfg(not(target_pointer_width = "64"))]
        let _ = want_vram;

        #[cfg(target_pointer_width = "64")]
        if let Some(qfn) = d3dkmt_query_stats_fn() {
            let multi_gpu = self.gpus.len() > 1;
            if want_vram {
                let do_vram = (self.gpu_vram_tick % 2) == 0 || self.last_vram_total == 0;
                self.gpu_vram_tick = self.gpu_vram_tick.wrapping_add(1);
                if do_vram {
                    let query_gpu_vram = |gpu: &CachedGpuAdapter| -> (u64, u64, u64, u64) {
                        let mut ded_used = 0u64;
                        let mut ded_limit = 0u64;
                        let mut shared_used = 0u64;
                        let mut shared_limit = 0u64;
                        for &seg in &gpu.dedicated_segments {
                            let mut buf = [0u8; 1024];
                            buf[0..4].copy_from_slice(&D3DKMT_QUERYSTATISTICS_SEGMENT.to_le_bytes());
                            buf[4..8].copy_from_slice(&gpu.luid.LowPart.to_le_bytes());
                            buf[8..12].copy_from_slice(&gpu.luid.HighPart.to_le_bytes());
                            buf[800..804].copy_from_slice(&seg.to_le_bytes());
                            if unsafe { qfn(buf.as_mut_ptr().cast()) } != 0 {
                                continue;
                            }
                            ded_limit = ded_limit.saturating_add(read_u64_le(&buf, 24));
                            ded_used = ded_used.saturating_add(read_u64_le(&buf, 32));
                        }
                        if ded_used == 0 {
                            for &seg in &gpu.shared_segments {
                                let mut buf = [0u8; 1024];
                                buf[0..4].copy_from_slice(&D3DKMT_QUERYSTATISTICS_SEGMENT.to_le_bytes());
                                buf[4..8].copy_from_slice(&gpu.luid.LowPart.to_le_bytes());
                                buf[8..12].copy_from_slice(&gpu.luid.HighPart.to_le_bytes());
                                buf[800..804].copy_from_slice(&seg.to_le_bytes());
                                if unsafe { qfn(buf.as_mut_ptr().cast()) } != 0 {
                                    continue;
                                }
                                shared_limit = shared_limit.saturating_add(read_u64_le(&buf, 24));
                                shared_used = shared_used.saturating_add(read_u64_le(&buf, 32));
                            }
                        }
                        (ded_used, ded_limit, shared_used, shared_limit)
                    };

                    let has_discrete = self.gpus.iter().any(|g| g.dedicated_vram >= 512 * 1024 * 1024);
                    let mut used_sum = 0u64;
                    let mut total_sum = 0u64;
                    let mut shared_used_sum = 0u64;
                    let mut shared_total_sum = 0u64;
                    for gpu in &self.gpus {
                        if has_discrete && gpu.dedicated_vram < 512 * 1024 * 1024 {
                            continue;
                        }
                        if multi_gpu && gpu.dedicated_vram >= 512 * 1024 * 1024 && gpu.skip_ticks > 0 {
                            total_sum = total_sum.saturating_add(gpu.dedicated_vram);
                            continue;
                        }
                        let (gpu_used, gpu_limit, sh_used, sh_limit) = query_gpu_vram(gpu);
                        used_sum = used_sum.saturating_add(gpu_used);
                        total_sum = total_sum.saturating_add(if gpu_limit > 0 {
                            gpu_limit
                        } else {
                            gpu.dedicated_vram
                        });
                        shared_used_sum = shared_used_sum.saturating_add(sh_used);
                        shared_total_sum = shared_total_sum.saturating_add(sh_limit);
                    }
                    if has_discrete && used_sum == 0 {
                        let mut igpu_ded_used = 0u64;
                        let mut igpu_ded_total = 0u64;
                        let mut igpu_shared_used = 0u64;
                        let mut igpu_shared_total = 0u64;
                        for gpu in &self.gpus {
                            if gpu.dedicated_vram >= 512 * 1024 * 1024 {
                                continue;
                            }
                            let (ded_used, ded_limit, sh_used, sh_limit) = query_gpu_vram(gpu);
                            igpu_ded_used = igpu_ded_used.saturating_add(ded_used);
                            igpu_ded_total = igpu_ded_total.saturating_add(if ded_limit > 0 {
                                ded_limit
                            } else {
                                gpu.dedicated_vram
                            });
                            igpu_shared_used = igpu_shared_used.saturating_add(sh_used);
                            igpu_shared_total = igpu_shared_total.saturating_add(sh_limit);
                        }
                        if igpu_ded_used > 0 {
                            used_sum = igpu_ded_used;
                            total_sum = igpu_ded_total.max(igpu_ded_used);
                        } else if igpu_shared_used > 0 {
                            used_sum = igpu_shared_used;
                            total_sum = igpu_shared_total.max(igpu_shared_used);
                        }
                    } else if !has_discrete && used_sum == 0 && shared_used_sum > 0 {
                        used_sum = shared_used_sum;
                        total_sum = shared_total_sum.max(shared_used_sum);
                    }
                    self.last_vram_used = used_sum;
                    self.last_vram_total = total_sum;
                }
                out.gpu_vram_used_bytes = self.last_vram_used;
                out.gpu_vram_total_bytes = self.last_vram_total;
            }

            let full_scan = (self.gpu_node_scan_tick % 180) == 0;
            self.gpu_node_scan_tick = self.gpu_node_scan_tick.wrapping_add(1);
            let mut max_pct = 0.0f64;
            let mut any_ok = false;
            let mut any_delta = false;

            for gpu in &mut self.gpus {
                // On hybrid laptops, let an idle discrete GPU stay in D3cold rather than waking it every tick.
                if multi_gpu
                    && !gpu.has_output
                    && gpu.dedicated_vram >= 512 * 1024 * 1024
                    && gpu.skip_ticks > 0
                {
                    gpu.skip_ticks -= 1;
                    any_ok = true;
                    continue;
                }
                let mut gpu_active_delta = false;
                for node in 0..gpu.node_count {
                    let idx = node as usize;
                    if !full_scan && node != 0 && !gpu.active_nodes[idx] {
                        continue;
                    }
                    let mut buf = [0u8; 1024];
                    buf[0..4].copy_from_slice(&D3DKMT_QUERYSTATISTICS_NODE.to_le_bytes());
                    buf[4..8].copy_from_slice(&gpu.luid.LowPart.to_le_bytes());
                    buf[8..12].copy_from_slice(&gpu.luid.HighPart.to_le_bytes());
                    // Empirically verified on Windows x64: QueryNode.NodeId resides at byte offset 800.
                    buf[800..804].copy_from_slice(&node.to_le_bytes());
                    let st = unsafe { qfn(buf.as_mut_ptr().cast()) };
                    if st != 0 {
                        continue;
                    }
                    any_ok = true;
                    let rt = read_i64_le(&buf, 24);
                    if let Some((prev_rt, prev_at)) = gpu.prev_node_rt[idx] {
                        let dt_100ns = now.duration_since(prev_at).as_secs_f64() * 10_000_000.0;
                        if dt_100ns > 1_000.0 {
                            any_delta = true;
                            let d_rt = (rt - prev_rt).max(0) as f64;
                            let pct = (d_rt / dt_100ns) * 100.0;
                            if d_rt > 0.0 {
                                gpu.active_nodes[idx] = true;
                                gpu.node_idle_streak[idx] = 0;
                                if pct >= 0.05 {
                                    gpu_active_delta = true;
                                }
                            } else if node != 0 {
                                gpu.node_idle_streak[idx] =
                                    gpu.node_idle_streak[idx].saturating_add(1);
                                if gpu.node_idle_streak[idx] >= 10 {
                                    gpu.active_nodes[idx] = false;
                                }
                            }
                            if pct > max_pct {
                                max_pct = pct;
                            }
                        }
                    }
                    gpu.prev_node_rt[idx] = Some((rt, now));
                }
                if multi_gpu && !gpu.has_output && gpu.dedicated_vram >= 512 * 1024 * 1024 {
                    if gpu_active_delta {
                        gpu.idle_streak = 0;
                        gpu.skip_ticks = 0;
                    } else {
                        gpu.idle_streak = gpu.idle_streak.saturating_add(1);
                        if gpu.idle_streak >= 3 {
                            gpu.skip_ticks = 59;
                        }
                    }
                }
            }
            if any_ok {
                if any_delta {
                    self.last_gpu_pct = max_pct.clamp(0.0, 100.0) as f32;
                }
                self.gpu_fail_streak = 0;
            } else {
                self.gpu_fail_streak += 1;
                if self.gpu_fail_streak >= 3 {
                    self.gpu_probed = false;
                }
            }
        }
        out.gpu_pct = self.last_gpu_pct;
    }

    fn sample_net(&mut self, out: &mut TelemetrySample) {
        let Some((get_table, free_table, get_entry)) = iphlp_fns() else {
            return;
        };

        let mut fast_totals: Option<(u64, u64)> = None;
        if !self.cached_net_luids.is_empty()
            && self
                .net_table_refreshed_at
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(30))
        {
            if let Some(entry_fn) = get_entry {
                let mut sum_in = 0u64;
                let mut sum_out = 0u64;
                let mut all_up = true;
                for &luid_val in &self.cached_net_luids {
                    let mut row = MIB_IF_ROW2::default();
                    unsafe {
                        std::ptr::write(&mut row.InterfaceLuid as *mut _ as *mut u64, luid_val);
                    }
                    if unsafe { entry_fn(&mut row) } != 0 || row.OperStatus.0 != 1 {
                        all_up = false;
                        break;
                    }
                    sum_in = sum_in.saturating_add(row.InOctets);
                    sum_out = sum_out.saturating_add(row.OutOctets);
                }
                if all_up {
                    fast_totals = Some((sum_in, sum_out));
                }
            }
        }

        let (total_in, total_out) = if let Some(totals) = fast_totals {
            totals
        } else {
            let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if unsafe { get_table(&mut table) } != 0 || table.is_null() {
                return;
            }
            let rows: &[MIB_IF_ROW2] = unsafe {
                let count = (*table).NumEntries as usize;
                if count == 0 {
                    &[]
                } else {
                    std::slice::from_raw_parts((*table).Table.as_ptr(), count)
                }
            };

            let mut hw_in = 0u64;
            let mut hw_out = 0u64;
            let mut hw_luids: Vec<u64> = Vec::with_capacity(4);
            let mut all_in = 0u64;
            let mut all_out = 0u64;
            let mut all_luids: Vec<u64> = Vec::with_capacity(4);
            let mut best_traffic = 0u64;
            let mut best_kind = "Network".to_string();
            let mut best_mbps = 0u64;

            for row in rows {
                // IfOperStatusUp == 1, exclude loopback (24) and tunnel (131)
                if row.OperStatus.0 != 1 || row.Type == 24 || row.Type == 131 {
                    continue;
                }
                let luid_val = unsafe { std::ptr::read(&row.InterfaceLuid as *const _ as *const u64) };
                all_in = all_in.saturating_add(row.InOctets);
                all_out = all_out.saturating_add(row.OutOctets);
                all_luids.push(luid_val);
                let flags = row.InterfaceAndOperStatusFlags._bitfield;
                let is_hw = (flags & 0x01) != 0;
                let is_filter = (flags & 0x02) != 0;
                if is_hw && !is_filter {
                    hw_in = hw_in.saturating_add(row.InOctets);
                    hw_out = hw_out.saturating_add(row.OutOctets);
                    hw_luids.push(luid_val);
                    let traffic = row.InOctets.saturating_add(row.OutOctets);
                    if traffic >= best_traffic || best_mbps == 0 {
                        best_traffic = traffic;
                        best_kind = match row.Type {
                            71 => "Wi-Fi".into(),
                            6 => "Ethernet".into(),
                            23 | 243 => "Cellular".into(),
                            _ => "Network".into(),
                        };
                        if row.TransmitLinkSpeed > 0 && row.TransmitLinkSpeed < u64::MAX {
                            best_mbps = row.TransmitLinkSpeed / 1_000_000;
                        }
                    }
                }
            }
            unsafe { free_table(table.cast()) };
            self.net_info = NetAdapterInfo {
                kind: best_kind,
                link_mbps: best_mbps,
            };
            self.net_table_refreshed_at = Some(Instant::now());
            if !hw_luids.is_empty() {
                self.cached_net_luids = hw_luids;
                (hw_in, hw_out)
            } else {
                self.cached_net_luids = all_luids;
                (all_in, all_out)
            }
        };
        let now = Instant::now();
        if let Some((prev_in, prev_out, prev_at)) = self.prev_net {
            let dt = now.duration_since(prev_at).as_secs_f64();
            if dt >= 0.05 {
                self.last_net_down = total_in
                    .checked_sub(prev_in)
                    .map(|d| d as f64 / dt)
                    .unwrap_or(0.0);
                self.last_net_up = total_out
                    .checked_sub(prev_out)
                    .map(|d| d as f64 / dt)
                    .unwrap_or(0.0);
                self.prev_net = Some((total_in, total_out, now));
            }
        } else {
            self.prev_net = Some((total_in, total_out, now));
        }
        out.net_down_bps = self.last_net_down;
        out.net_up_bps = self.last_net_up;
    }

    fn probe_disks(&mut self) {
        self.disks.clear();
        self.disks_probed = true;
        self.disks_prev_at = None;

        for idx in 0..16u32 {
            let path = format!(r"\\.\PhysicalDrive{idx}");
            if let Some(h) = open_perf_device(&path) {
                self.disks.push(h);
            }
        }
        if self.disks.is_empty() {
            for letter in b'C'..=b'Z' {
                let root = to_wide(&format!("{}:\\", letter as char));
                // DRIVE_FIXED == 3
                if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } == 3 {
                    let path = format!(r"\\.\{}:", letter as char);
                    if let Some(h) = open_perf_device(&path) {
                        self.disks.push(h);
                    }
                }
            }
        }
    }

    fn sample_ssd(&mut self, out: &mut TelemetrySample) {
        if !self.disks_probed {
            self.probe_disks();
        }
        if self.disks.is_empty() {
            out.ssd_available = false;
            return;
        }
        out.ssd_available = true;

        let now = Instant::now();
        let dt = self
            .disks_prev_at
            .map(|prev| now.duration_since(prev).as_secs_f64())
            .unwrap_or(0.0);
        let dt_100ns = dt * 10_000_000.0;

        let mut total_read_bps = 0.0f64;
        let mut total_write_bps = 0.0f64;
        let mut max_active_pct = 0.0f64;
        let mut any_ok = false;
        let mut any_failed = false;

        for disk in &mut self.disks {
            let mut buf = [0u8; 128];
            let mut returned = 0u32;
            let ok = unsafe {
                DeviceIoControl(
                    disk.handle.get(),
                    IOCTL_DISK_PERFORMANCE,
                    None,
                    0,
                    Some(buf.as_mut_ptr().cast()),
                    buf.len() as u32,
                    Some(&mut returned),
                    None,
                )
            }
            .is_ok();
            if !ok || returned < 64 {
                any_failed = true;
                continue;
            }
            any_ok = true;
            let bytes_read = read_i64_le(&buf, 0);
            let bytes_written = read_i64_le(&buf, 8);
            let read_time = read_i64_le(&buf, 16);
            let write_time = read_i64_le(&buf, 24);
            let idle_time = read_i64_le(&buf, 32);
            let query_time = read_i64_le(&buf, 56);
            let rw_time = read_time.saturating_add(write_time);

            if dt >= 0.05 {
                if let (Some(pr), Some(pw)) = (disk.prev_read_bytes, disk.prev_write_bytes) {
                    total_read_bps += (bytes_read - pr).max(0) as f64 / dt;
                    total_write_bps += (bytes_written - pw).max(0) as f64 / dt;
                }
                if let (Some(pi), Some(pq)) = (disk.prev_idle_100ns, disk.prev_query_100ns) {
                    let d_idle = (idle_time - pi).max(0) as f64;
                    let d_query = (query_time - pq) as f64;
                    let active = if d_query > 1_000.0 {
                        ((1.0 - (d_idle / d_query)) * 100.0).clamp(0.0, 100.0)
                    } else if let Some(prw) = disk.prev_rw_100ns {
                        let d_rw = (rw_time - prw).max(0) as f64;
                        if dt_100ns > 1_000.0 {
                            ((d_rw / dt_100ns) * 100.0).clamp(0.0, 100.0)
                        } else {
                            0.0
                        }
                    } else {
                        0.0
                    };
                    if active > max_active_pct {
                        max_active_pct = active;
                    }
                }
            }
            disk.prev_read_bytes = Some(bytes_read);
            disk.prev_write_bytes = Some(bytes_written);
            disk.prev_idle_100ns = Some(idle_time);
            disk.prev_query_100ns = Some(query_time);
            disk.prev_rw_100ns = Some(rw_time);
        }

        if any_ok {
            if self.disks_prev_at.is_some() && dt >= 0.05 {
                self.last_ssd_read = total_read_bps;
                self.last_ssd_write = total_write_bps;
                self.last_ssd_active = max_active_pct.clamp(0.0, 100.0) as f32;
            }
            self.disks_prev_at = Some(now);
        } else if any_failed {
            self.disks_probed = false;
        }
        out.ssd_read_bps = self.last_ssd_read;
        out.ssd_write_bps = self.last_ssd_write;
        out.ssd_active_pct = self.last_ssd_active;

        let drives_stale = self
            .last_drives_at
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(10));
        if drives_stale {
            self.last_drives_at = Some(now);
            self.cached_drives = sample_fixed_drives_space();
        }
        out.ssd_drives = self.cached_drives.clone();
    }
}

/// Lists fixed logical drive roots (`["C:", "D:", ...]`) in ascending order for the Studio UI.
pub fn enumerate_fixed_drive_letters() -> Vec<String> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for bit in 0..26u32 {
        if (mask & (1 << bit)) == 0 {
            continue;
        }
        let letter = (b'A' + bit as u8) as char;
        let root = to_wide(&format!("{letter}:\\"));
        // DRIVE_FIXED == 3
        if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } == 3 {
            out.push(format!("{letter}:"));
        }
    }
    out
}

fn sample_fixed_drives_space() -> Vec<DriveSpaceSample> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for bit in 0..26u32 {
        if (mask & (1 << bit)) == 0 {
            continue;
        }
        let letter = (b'A' + bit as u8) as char;
        let root = to_wide(&format!("{letter}:\\"));
        if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != 3 {
            continue;
        }
        let mut free_avail = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(root.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total),
                Some(&mut total_free),
            )
        }
        .is_ok();
        if ok && total > 0 {
            out.push(DriveSpaceSample {
                letter,
                free_bytes: free_avail,
                total_bytes: total,
            });
        }
    }
    out
}

fn open_perf_device(path: &str) -> Option<CachedDiskHandle> {
    let wpath = to_wide(path);
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wpath.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .ok()?;
    let owned = OwnedHandle::new(HANDLE(handle.0))?;
    let mut buf = [0u8; 128];
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            owned.get(),
            IOCTL_DISK_PERFORMANCE,
            None,
            0,
            Some(buf.as_mut_ptr().cast()),
            buf.len() as u32,
            Some(&mut returned),
            None,
        )
    }
    .is_ok();
    if ok && returned >= 64 {
        Some(CachedDiskHandle {
            handle: owned,
            prev_read_bytes: None,
            prev_write_bytes: None,
            prev_idle_100ns: None,
            prev_query_100ns: None,
            prev_rw_100ns: None,
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_live_hardware_accurately_and_fast() {
        let mut tel = SystemTelemetry::new();
        let settings = TaskbarHudSettings {
            show_ssd: true,
            cpu_unit: "ghz".into(),
            gpu_unit: "vram_gb".into(),
            ..TaskbarHudSettings::default()
        };
        let first = tel.sample(&settings);
        assert!(first.ram_total_bytes > 0, "RAM total should be non-zero");
        assert!((0.0..=100.0).contains(&first.ram_pct));
        assert!(first.gpu_available, "Physical GPU should be detected via DXGI");
        assert!(first.ssd_available, "PhysicalDrive or C: disk perf should be available");

        std::thread::sleep(std::time::Duration::from_millis(120));
        let t0 = Instant::now();
        let second = tel.sample(&settings);
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

        assert!((0.0..=100.0).contains(&second.cpu_pct));
        assert!(second.cpu_ghz >= 0.0 && second.cpu_ghz <= 10.0);
        assert!((0.0..=100.0).contains(&second.ram_pct));
        assert!((0.0..=100.0).contains(&second.gpu_pct));
        assert!(
            second.gpu_vram_total_bytes > 0 && second.gpu_vram_used_bytes > 0,
            "System-wide Dedicated VRAM should be non-zero (used={}, total={})",
            second.gpu_vram_used_bytes,
            second.gpu_vram_total_bytes
        );
        assert!(second.net_down_bps.is_finite() && second.net_down_bps >= 0.0);
        assert!(second.net_up_bps.is_finite() && second.net_up_bps >= 0.0);
        assert!(second.ssd_read_bps.is_finite() && second.ssd_read_bps >= 0.0);
        assert!(second.ssd_write_bps.is_finite() && second.ssd_write_bps >= 0.0);
        assert!((0.0..=100.0).contains(&second.ssd_active_pct));
        assert!(elapsed_ms < 25.0, "Sample latency too slow: {elapsed_ms:.2} ms");
    }
}
