//! Session display mapping: one finite DisplayConfig snapshot joined to the
//! desktop wallpaper IDs and the monitor-owning DXGI adapter.

use crate::desktop::Topology;
use crate::error::hr;
use crate::strings::to_utf8_lossy;
use litewall_core::coverage::{area, clip, Rect};
use litewall_core::output_topology::OutputMapping;
use litewall_core::{Error, Result};
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_ADAPTER_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{LUID, RECT};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIOutput, DXGI_ERROR_NOT_FOUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONULL,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

pub fn luid(value: LUID) -> u64 {
    (u64::from(value.HighPart as u32) << 32) | u64::from(value.LowPart)
}

fn canonical(value: &[u16]) -> String {
    to_utf8_lossy(value).to_lowercase()
}

fn output_mapping_targets() -> Result<Vec<OutputMapping>> {
    let mut api = crate::wallpaper::PosterApi::new()?;
    api.targets()
}

pub fn active_paths() -> Option<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>)> {
    for _ in 0..3 {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        let status = unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
        };
        if status.0 != 0 || path_count == 0 || path_count > 16 || mode_count == 0 || mode_count > 64 {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        let status = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if status.0 == 0 && path_count > 0 {
            paths.truncate(path_count as usize);
            modes.truncate(mode_count as usize);
            return Some((paths, modes));
        }
        if status.0 != 122 {
            return None;
        }
    }
    None
}

pub fn all_active_sdr() -> bool {
    let Some((paths, _)) = active_paths() else {
        return false;
    };
    for path in &paths {
        let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
        color.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
            size: std::mem::size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        };
        let status = unsafe { DisplayConfigGetDeviceInfo(&mut color.header) };
        if status != 0 {
            // Virtual/RDP/legacy display drivers may return ERROR_NOT_SUPPORTED (50);
            // those outputs do not support HDR.
            if status == 50 {
                continue;
            }
            return false;
        }
        let val = unsafe { color.Anonymous.value };
        let advanced_enabled = (val & 0x2) != 0;
        let wide_color_enforced = (val & 0x4) != 0;
        // Win11 24H2 ACM sets advancedColorEnabled + wideColorEnforced on SDR displays.
        if advanced_enabled && !wide_color_enforced {
            return false;
        }
    }
    true
}

pub fn inspect_output_mapping(shell: &Topology) -> Vec<OutputMapping> {
    let Some((paths, modes)) = active_paths() else {
        return Vec::new();
    };
    let targets = match output_mapping_targets() {
        Ok(targets) => targets,
        Err(_) => return Vec::new(),
    };
    let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory1 =
        match unsafe { CreateDXGIFactory1() } {
            Ok(f) => f,
            Err(_) => return Vec::new(),
        };
    let mut result = Vec::new();
    let mut source_ids: Vec<(u64, u32)> = Vec::new();
    for path in &paths {
        let index = unsafe { path.sourceInfo.Anonymous.modeInfoIdx } as usize;
        if index >= modes.len()
            || modes[index].infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE
            || modes[index].id != path.sourceInfo.id
            || luid(modes[index].adapterId) != luid(path.sourceInfo.adapterId)
        {
            continue;
        }
        let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        };
        if unsafe { DisplayConfigGetDeviceInfo(&mut target.header) } != 0 {
            continue;
        }
        let source = unsafe { modes[index].Anonymous.sourceMode };
        if source.width == 0 || source.height == 0 || source.width > 16384 || source.height > 16384
        {
            continue;
        }
        let right = i64::from(source.position.x) + i64::from(source.width);
        let bottom = i64::from(source.position.y) + i64::from(source.height);
        if right > i64::from(i32::MAX) || bottom > i64::from(i32::MAX) {
            continue;
        }
        let bounds = Rect::new(
            source.position.x,
            source.position.y,
            right as i32,
            bottom as i32,
        );
        let monitor = canonical(&target.monitorDevicePath);
        let matches_exact = targets
            .iter()
            .filter(|candidate| candidate.monitor == monitor && candidate.bounds == bounds)
            .count();
        let matches = if matches_exact == 1 {
            1
        } else if matches_exact > 1 {
            matches_exact
        } else {
            let by_monitor = targets
                .iter()
                .filter(|candidate| !monitor.is_empty() && candidate.monitor == monitor)
                .count();
            if by_monitor == 1 {
                1
            } else {
                targets
                    .iter()
                    .filter(|candidate| candidate.bounds == bounds)
                    .count()
            }
        };
        if matches != 1 {
            continue;
        }
        let mut output = OutputMapping::default();
        output.monitor = monitor;
        output.bounds = bounds;
        let src_adapter = luid(path.sourceInfo.adapterId);
        output.adapter = src_adapter;
        output.source = path.sourceInfo.id;
        output.target = path.targetInfo.id;
        let native_rect = RECT {
            left: bounds.left,
            top: bounds.top,
            right: bounds.right,
            bottom: bounds.bottom,
        };
        let monitor_handle = unsafe { MonitorFromRect(&native_rect, MONITOR_DEFAULTTONULL) };
        let mut monitor_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if monitor_handle.0.is_null()
            || !unsafe { GetMonitorInfoW(monitor_handle, &mut monitor_info) }.as_bool()
            || Rect::new(
                monitor_info.rcMonitor.left,
                monitor_info.rcMonitor.top,
                monitor_info.rcMonitor.right,
                monitor_info.rcMonitor.bottom,
            ) != bounds
        {
            continue;
        }
        output.primary = monitor_info.dwFlags & MONITORINFOF_PRIMARY != 0;
        // Match the same HMONITOR -> DXGI adapter resolution used by the media
        // owner. DisplayConfig source LUIDs can differ on hybrid systems.
        let owner = match dxgi_output_owner_with_factory(&factory, monitor_handle) {
            Ok(owner) => owner,
            Err(_) => continue,
        };
        let owner_desc = match unsafe { owner.GetDesc1() } {
            Ok(desc) => desc,
            Err(_) => continue,
        };
        output.adapter = luid(owner_desc.AdapterLuid);
        let mut adapter = DISPLAYCONFIG_ADAPTER_NAME::default();
        adapter.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_ADAPTER_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: 0,
        };
        let edid_valid = (unsafe { target.flags.Anonymous.value } & 4) != 0;
        if edid_valid && unsafe { DisplayConfigGetDeviceInfo(&mut adapter.header) } == 0 {
            output.stable_identity = format!(
                "{}:{}:{}:{}",
                canonical(&adapter.adapterDevicePath),
                target.edidManufactureId,
                target.edidProductCodeId,
                target.connectorInstance
            );
        }
        output.refresh_numerator = path.targetInfo.refreshRate.Numerator;
        output.refresh_denominator = path.targetInfo.refreshRate.Denominator;
        output.anchor = shell.defview.0 as usize as u64;
        output.shell_birth = shell.birth;
        output.parent_anchor = shell.progman.0 as usize as u64;
        output.dpi = unsafe { GetDpiForWindow(shell.progman) };
        if output.dpi == 0 {
            output.dpi = 96;
        }
        if !monitor_handle.0.is_null() {
            let mut dpi_x = 0u32;
            let mut dpi_y = 0u32;
            if unsafe {
                GetDpiForMonitor(
                    monitor_handle,
                    windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI,
                    &mut dpi_x,
                    &mut dpi_y,
                )
            }
            .is_ok()
                && dpi_x >= 96
            {
                output.dpi = dpi_x;
            }
        }
        output.supported = shell.qualified() && output.adapter != 0;
        source_ids.push((src_adapter, path.sourceInfo.id));
        result.push(output);
    }
    for index in 0..result.len() {
        for prior in 0..index {
            if result[index].monitor == result[prior].monitor
                || source_ids[index] == source_ids[prior]
                || area(clip(result[index].bounds, result[prior].bounds)) != 0
            {
                result[index].supported = false;
                result[prior].supported = false;
            }
        }
    }
    result
}

pub fn dxgi_output_owner(
    monitor: windows::Win32::Graphics::Gdi::HMONITOR,
) -> Result<IDXGIAdapter1> {
    let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory1 =
        hr(unsafe { CreateDXGIFactory1() }, "DXGI factory")?;
    dxgi_output_owner_with_factory(&factory, monitor)
}

fn dxgi_output_owner_with_factory(
    factory: &windows::Win32::Graphics::Dxgi::IDXGIFactory1,
    monitor: windows::Win32::Graphics::Gdi::HMONITOR,
) -> Result<IDXGIAdapter1> {
    if monitor.0.is_null() {
        return Err(Error::new("mapped output monitor required"));
    }
    for index in 0..16u32 {
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(_) => break,
        };
        for output_index in 0..16u32 {
            let output: IDXGIOutput = match unsafe { adapter.EnumOutputs(output_index) } {
                Ok(output) => output,
                Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(error) => {
                    return Err(Error::new(format!(
                        "output enumeration HRESULT={}",
                        error.code().0 as u32
                    )))
                }
            };
            let desc = hr(unsafe { output.GetDesc() }, "output identity")?;
            if desc.AttachedToDesktop.as_bool() && desc.Monitor == monitor {
                return Ok(adapter);
            }
        }
    }
    Err(Error::new("output owning adapter required"))
}
