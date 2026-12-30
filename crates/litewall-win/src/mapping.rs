//! Session display mapping: one finite DisplayConfig snapshot joined to the
//! desktop wallpaper IDs and the monitor-owning DXGI adapter.

use crate::desktop::Topology;
use crate::dpi::{dpi_for_monitor, dpi_for_window, set_thread_dpi_awareness_context};
use crate::error::hr;
use crate::strings::to_utf8_lossy;
use litewall_core::coverage::{area, clip, Rect};
use litewall_core::output_topology::OutputMapping;
use litewall_core::{Error, Result};
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_ADAPTER_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_ROTATION_ROTATE270,
    DISPLAYCONFIG_ROTATION_ROTATE90, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{LPARAM, LUID, RECT};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIOutput, DXGI_ERROR_NOT_FOUND,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromRect, HDC, HMONITOR, MONITORINFO,
    MONITORINFOEXW, MONITOR_DEFAULTTONULL,
};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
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
            // Virtual/RDP/legacy display drivers and Windows 10 <1803 may return
            // ERROR_NOT_SUPPORTED (50) or ERROR_INVALID_PARAMETER (87); those outputs
            // do not support HDR.
            if status == 50 || status == 87 {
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

struct DpiContextGuard(DPI_AWARENESS_CONTEXT);

impl DpiContextGuard {
    fn push(ctx: DPI_AWARENESS_CONTEXT) -> Self {
        Self(set_thread_dpi_awareness_context(ctx))
    }
}

impl Drop for DpiContextGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            let _ = set_thread_dpi_awareness_context(self.0);
        }
    }
}

#[derive(Debug, Clone)]
struct GdiMonitor {
    handle: HMONITOR,
    gdi_name: String,
    bounds: Rect,
    primary: bool,
}

unsafe extern "system" fn collect_gdi_monitor(
    handle: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    opaque: LPARAM,
) -> windows::core::BOOL {
    let list = &mut *(opaque.0 as *mut Vec<GdiMonitor>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(handle, &mut info.monitorInfo).as_bool() {
        let rc = info.monitorInfo.rcMonitor;
        if rc.right > rc.left && rc.bottom > rc.top {
            list.push(GdiMonitor {
                handle,
                gdi_name: canonical(&info.szDevice),
                bounds: Rect::new(rc.left, rc.top, rc.right, rc.bottom),
                primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
            });
        }
    }
    windows::core::BOOL(1)
}

fn enumerate_gdi_monitors() -> Vec<GdiMonitor> {
    let mut list = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect_gdi_monitor),
            LPARAM(&mut list as *mut Vec<GdiMonitor> as isize),
        );
    }
    list
}

fn make_rect(pos_x: i32, pos_y: i32, width: u32, height: u32) -> Option<Rect> {
    let right = i64::from(pos_x) + i64::from(width);
    let bottom = i64::from(pos_y) + i64::from(height);
    if right > i64::from(i32::MAX) || bottom > i64::from(i32::MAX) {
        return None;
    }
    Some(Rect::new(pos_x, pos_y, right as i32, bottom as i32))
}

/// Computes `(direct, swapped)` source bounding boxes. Some WDDM drivers report
/// `DISPLAYCONFIG_SOURCE_MODE.width/height` pre-rotation (e.g. `1920x1080`) even
/// when `path.targetInfo.rotation` is 90/270 degrees, whereas Win32 desktop
/// coordinates (`MONITORINFO.rcMonitor`) occupy `1080x1920`.
fn source_bounds_candidates(
    pos_x: i32,
    pos_y: i32,
    width: u32,
    height: u32,
    rotated_90_270: bool,
) -> (Option<Rect>, Option<Rect>) {
    let direct = make_rect(pos_x, pos_y, width, height);
    let swapped = if rotated_90_270 && width != height {
        make_rect(pos_x, pos_y, height, width)
    } else {
        None
    };
    (direct, swapped)
}

fn unique_monitor_by<F>(monitors: &[GdiMonitor], predicate: F) -> Option<&GdiMonitor>
where
    F: Fn(&GdiMonitor) -> bool,
{
    let mut found = None;
    for item in monitors {
        if predicate(item) {
            if found.is_some() {
                return None;
            }
            found = Some(item);
        }
    }
    found
}

fn match_gdi_monitor<'a>(
    monitors: &'a [GdiMonitor],
    gdi_name: &str,
    direct: Option<Rect>,
    swapped: Option<Rect>,
    target_bounds: Option<Rect>,
) -> Option<&'a GdiMonitor> {
    if !gdi_name.is_empty() {
        if let Some(m) = unique_monitor_by(monitors, |m| m.gdi_name == gdi_name) {
            return Some(m);
        }
    }
    if let Some(r) = swapped {
        if let Some(m) = unique_monitor_by(monitors, |m| m.bounds == r) {
            return Some(m);
        }
    }
    if let Some(r) = direct {
        if let Some(m) = unique_monitor_by(monitors, |m| m.bounds == r) {
            return Some(m);
        }
    }
    if let Some(r) = target_bounds {
        if let Some(m) = unique_monitor_by(monitors, |m| m.bounds == r) {
            return Some(m);
        }
    }
    None
}

fn unique_target_by<F>(targets: &[OutputMapping], predicate: F) -> Option<&OutputMapping>
where
    F: Fn(&OutputMapping) -> bool,
{
    let mut found = None;
    for item in targets {
        if predicate(item) {
            if found.is_some() {
                return None;
            }
            found = Some(item);
        }
    }
    found
}

fn match_poster_target<'a>(
    targets: &'a [OutputMapping],
    monitor_path: &str,
    bounds: Rect,
    alt_bounds: Option<Rect>,
) -> Option<&'a OutputMapping> {
    if !monitor_path.is_empty() {
        if let Some(t) = unique_target_by(targets, |t| t.monitor == monitor_path && t.bounds == bounds) {
            return Some(t);
        }
        if let Some(alt) = alt_bounds {
            if let Some(t) =
                unique_target_by(targets, |t| t.monitor == monitor_path && t.bounds == alt)
            {
                return Some(t);
            }
        }
        if let Some(t) = unique_target_by(targets, |t| t.monitor == monitor_path) {
            return Some(t);
        }
    }
    if let Some(t) = unique_target_by(targets, |t| t.bounds == bounds) {
        return Some(t);
    }
    if let Some(alt) = alt_bounds {
        if let Some(t) = unique_target_by(targets, |t| t.bounds == alt) {
            return Some(t);
        }
    }
    None
}

fn fallback_monitor_id(device_path: &str, gdi_name: &str) -> Option<String> {
    let device = device_path.trim();
    if !device.is_empty() {
        return Some(device.to_lowercase());
    }
    let gdi = gdi_name.trim();
    if !gdi.is_empty() {
        return Some(gdi.to_lowercase());
    }
    None
}

pub fn inspect_output_mapping(shell: &Topology) -> Vec<OutputMapping> {
    let _dpi_guard = DpiContextGuard::push(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let Some((paths, modes)) = active_paths() else {
        return Vec::new();
    };
    let targets = output_mapping_targets().unwrap_or_default();
    let gdi_monitors = enumerate_gdi_monitors();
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
        let rotated_90_270 = matches!(
            path.targetInfo.rotation,
            DISPLAYCONFIG_ROTATION_ROTATE90 | DISPLAYCONFIG_ROTATION_ROTATE270
        );
        let (direct_bounds, swapped_bounds) = source_bounds_candidates(
            source.position.x,
            source.position.y,
            source.width,
            source.height,
            rotated_90_270,
        );
        if direct_bounds.is_none() && swapped_bounds.is_none() {
            continue;
        }
        let mut source_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        source_name.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        };
        let gdi_name = if unsafe { DisplayConfigGetDeviceInfo(&mut source_name.header) } == 0 {
            canonical(&source_name.viewGdiDeviceName)
        } else {
            String::new()
        };
        let monitor = canonical(&target.monitorDevicePath);
        let prelim_target_bounds = (!monitor.is_empty())
            .then(|| unique_target_by(&targets, |c| c.monitor == monitor).map(|c| c.bounds))
            .flatten();

        let fallback_gdi: Option<GdiMonitor>;
        let gdi = if let Some(found) = match_gdi_monitor(
            &gdi_monitors,
            &gdi_name,
            direct_bounds,
            swapped_bounds,
            prelim_target_bounds,
        ) {
            found
        } else {
            let probe_rect = swapped_bounds.or(direct_bounds).unwrap();
            let native_rect = RECT {
                left: probe_rect.left,
                top: probe_rect.top,
                right: probe_rect.right,
                bottom: probe_rect.bottom,
            };
            let mh = unsafe { MonitorFromRect(&native_rect, MONITOR_DEFAULTTONULL) };
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if mh.0.is_null() || !unsafe { GetMonitorInfoW(mh, &mut mi) }.as_bool() {
                continue;
            }
            let rc_bounds = Rect::new(
                mi.rcMonitor.left,
                mi.rcMonitor.top,
                mi.rcMonitor.right,
                mi.rcMonitor.bottom,
            );
            if Some(rc_bounds) != direct_bounds && Some(rc_bounds) != swapped_bounds {
                continue;
            }
            fallback_gdi = Some(GdiMonitor {
                handle: mh,
                gdi_name: String::new(),
                bounds: rc_bounds,
                primary: (mi.dwFlags & MONITORINFOF_PRIMARY) != 0,
            });
            fallback_gdi.as_ref().unwrap()
        };

        let bounds = gdi.bounds;
        let monitor_handle = gdi.handle;
        let alt_bounds = if direct_bounds != Some(bounds) {
            direct_bounds
        } else {
            swapped_bounds
        };
        let monitor_id = if let Some(matched_target) =
            match_poster_target(&targets, &monitor, bounds, alt_bounds)
                .or_else(|| (targets.len() == 1 && gdi_monitors.len() == 1).then(|| &targets[0]))
        {
            matched_target.monitor.clone()
        } else if targets.is_empty() {
            let fallback_gdi = if gdi_name.is_empty() {
                gdi.gdi_name.as_str()
            } else {
                gdi_name.as_str()
            };
            let Some(id) = fallback_monitor_id(&monitor, fallback_gdi) else {
                continue;
            };
            id
        } else {
            continue;
        };

        let mut output = OutputMapping::default();
        output.monitor = monitor_id;
        output.bounds = bounds;
        let src_adapter = luid(path.sourceInfo.adapterId);
        output.adapter = src_adapter;
        output.source = path.sourceInfo.id;
        output.target = path.targetInfo.id;
        output.primary = gdi.primary;
        // Match the same HMONITOR -> DXGI adapter resolution used by the media
        // owner; fall back to the DisplayConfig source LUID adapter on hybrid/indirect
        // (USB-C / DisplayLink) setups so secondary displays never silently vanish.
        let owner = dxgi_output_owner_with_factory(&factory, monitor_handle)
            .or_else(|_| dxgi_adapter_by_luid(&factory, src_adapter));
        let owner = match owner {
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
        output.dpi = dpi_for_window(shell.progman);
        if output.dpi == 0 {
            output.dpi = 96;
        }
        if !monitor_handle.0.is_null() {
            if let Some(dpi_x) = dpi_for_monitor(monitor_handle) {
                output.dpi = dpi_x;
            }
        }
        output.supported = shell.qualified() && output.adapter != 0;
        source_ids.push((src_adapter, path.sourceInfo.id));
        result.push(output);
    }
    deduplicate_cloned_outputs(&mut result, &mut source_ids);
    result
}

/// Keeps the primary (or first) output for Windows-duplicated/cloned displays that
/// share the same `(adapter, source_id)` or identical bounds, instead of marking
/// both displays unsupported. Truly conflicting partial overlaps are still flagged.
fn deduplicate_cloned_outputs(result: &mut Vec<OutputMapping>, source_ids: &mut Vec<(u64, u32)>) {
    let mut keep = vec![true; result.len()];
    for i in 0..result.len() {
        if !keep[i] {
            continue;
        }
        for j in (i + 1)..result.len() {
            if !keep[j] {
                continue;
            }
            let same_source = source_ids[i] == source_ids[j];
            let exact_dup_bounds = result[i].bounds == result[j].bounds;
            let same_monitor = result[i].monitor == result[j].monitor;
            if same_source || exact_dup_bounds || same_monitor {
                if result[j].primary && !result[i].primary {
                    keep[i] = false;
                    break;
                }
                keep[j] = false;
            } else if area(clip(result[i].bounds, result[j].bounds)) != 0 {
                result[i].supported = false;
                result[j].supported = false;
            }
        }
    }
    let mut idx = 0usize;
    result.retain(|_| {
        let k = keep[idx];
        idx += 1;
        k
    });
    let mut sidx = 0usize;
    source_ids.retain(|_| {
        let k = keep[sidx];
        sidx += 1;
        k
    });
}

fn dxgi_adapter_by_luid(
    factory: &windows::Win32::Graphics::Dxgi::IDXGIFactory1,
    target_luid: u64,
) -> Result<IDXGIAdapter1> {
    if target_luid == 0 {
        return Err(Error::new("adapter luid missing"));
    }
    for index in 0..16u32 {
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(a) => a,
            Err(_) => break,
        };
        if let Ok(desc) = unsafe { adapter.GetDesc1() } {
            if luid(desc.AdapterLuid) == target_luid {
                return Ok(adapter);
            }
        }
    }
    Err(Error::new("adapter luid not found"))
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

#[cfg(test)]
mod tests {
    use super::{match_gdi_monitor, match_poster_target, source_bounds_candidates, GdiMonitor};
    use litewall_core::coverage::Rect;
    use litewall_core::output_topology::OutputMapping;
    use windows::Win32::Graphics::Gdi::HMONITOR;

    #[test]
    fn rotated_portrait_source_matches_vertical_gdi_monitor_by_name_and_swapped_bounds() {
        // Vertical monitor positioned on the right at (1920, 0) where DisplayConfig reports
        // pre-rotation source size 1920x1080 with 90-degree rotation.
        let (direct, swapped) = source_bounds_candidates(1920, 0, 1920, 1080, true);
        assert_eq!(direct, Some(Rect::new(1920, 0, 3840, 1080)));
        assert_eq!(swapped, Some(Rect::new(1920, 0, 3000, 1920)));

        let monitors = vec![
            GdiMonitor {
                handle: HMONITOR(std::ptr::dangling_mut::<core::ffi::c_void>()),
                gdi_name: r"\\.\display1".into(),
                bounds: Rect::new(0, 0, 1920, 1080),
                primary: true,
            },
            GdiMonitor {
                handle: HMONITOR(std::ptr::dangling_mut::<core::ffi::c_void>()),
                gdi_name: r"\\.\display2".into(),
                bounds: Rect::new(1920, 0, 3000, 1920),
                primary: false,
            },
        ];

        // Matches cleanly by GDI device name.
        let by_name =
            match_gdi_monitor(&monitors, r"\\.\display2", direct, swapped, None).unwrap();
        assert_eq!(by_name.bounds, Rect::new(1920, 0, 3000, 1920));
        assert!(!by_name.primary);

        // Even if GDI source name is unavailable, matches by swapped vertical bounds.
        let by_swapped = match_gdi_monitor(&monitors, "", direct, swapped, None).unwrap();
        assert_eq!(by_swapped.bounds, Rect::new(1920, 0, 3000, 1920));

        // Vertical monitor positioned on the left at (-1080, 0).
        let (left_direct, left_swapped) = source_bounds_candidates(-1080, 0, 1920, 1080, true);
        let left_monitors = vec![GdiMonitor {
            handle: HMONITOR(std::ptr::dangling_mut::<core::ffi::c_void>()),
            gdi_name: r"\\.\display3".into(),
            bounds: Rect::new(-1080, 0, 0, 1920),
            primary: false,
        }];
        let by_left =
            match_gdi_monitor(&left_monitors, "", left_direct, left_swapped, None).unwrap();
        assert_eq!(by_left.bounds, Rect::new(-1080, 0, 0, 1920));
    }

    #[test]
    fn match_poster_target_prefers_exact_and_falls_back_to_unique_monitor_or_bounds() {
        let mut portrait_target = OutputMapping::default();
        portrait_target.monitor = r"\\?\display#vert001".into();
        portrait_target.bounds = Rect::new(1920, 0, 3000, 1920);
        let targets = vec![portrait_target];

        // Exact monitor + portrait bounds match.
        let exact = match_poster_target(
            &targets,
            r"\\?\display#vert001",
            Rect::new(1920, 0, 3000, 1920),
            Some(Rect::new(1920, 0, 3840, 1080)),
        )
        .unwrap();
        assert_eq!(exact.monitor, r"\\?\display#vert001");

        // Falls back to unique monitor path when target reports unrotated bounds.
        let by_path = match_poster_target(
            &targets,
            r"\\?\display#vert001",
            Rect::new(-1, -1, 1, 1),
            None,
        )
        .unwrap();
        assert_eq!(by_path.monitor, r"\\?\display#vert001");

        // Ambiguous duplicate monitor entries are rejected safely.
        let dup_targets = vec![targets[0].clone(), targets[0].clone()];
        assert!(match_poster_target(
            &dup_targets,
            r"\\?\display#vert001",
            Rect::new(1920, 0, 3000, 1920),
            None,
        )
        .is_none());
    }

    #[test]
    fn cloned_displays_keep_primary_instead_of_disabling_both() {
        let mut a = OutputMapping::default();
        a.monitor = r"\\?\display#a".into();
        a.bounds = Rect::new(0, 0, 1920, 1080);
        a.primary = false;
        a.supported = true;

        let mut b = a.clone();
        b.monitor = r"\\?\display#b".into();
        b.primary = true;

        let mut list = vec![a, b];
        let mut src = vec![(1u64, 0u32), (1u64, 0u32)];
        super::deduplicate_cloned_outputs(&mut list, &mut src);
        assert_eq!(list.len(), 1);
        assert!(list[0].primary);
        assert!(list[0].supported);
    }

    #[test]
    fn fallback_monitor_id_prefers_device_path_then_gdi_name() {
        assert_eq!(
            super::fallback_monitor_id(r"\\?\DISPLAY#MON1", r"\\.\DISPLAY1"),
            Some(r"\\?\display#mon1".into())
        );
        assert_eq!(
            super::fallback_monitor_id("  ", r"\\.\DISPLAY2"),
            Some(r"\\.\display2".into())
        );
        assert_eq!(super::fallback_monitor_id("", "  "), None);
    }
}
