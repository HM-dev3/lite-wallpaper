//! Desktop wallpaper API, per-output static posters and the restoration journal.

use crate::dpi::set_thread_dpi_awareness_context;
use crate::error::{hr, require};
use crate::strings::{eq_ignore_case, to_utf8_lossy, to_wide};
use litewall_core::output_topology::{targeted_poster, OutputMapping, PosterApi as CorePosterApi};
use litewall_core::restore_journal::{
    find_restore_journal_entry, journal_row_identity, resolve_restore_target_monitor,
    AttachedMonitorIdentity,
};
use litewall_core::{Error, Json, Result};
use std::collections::BTreeMap;
use std::path::Path;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::{
    IDesktopWallpaper, DSS_ENABLED, DWPOS_CENTER, DWPOS_FILL, DWPOS_SPAN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId,
    SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETDESKWALLPAPER,
    SPI_SETDESKWALLPAPER,
};

const CLSID_DESKTOP_WALLPAPER: windows::core::GUID =
    windows::core::GUID::from_u128(0xc2cf3110_460e_4fc1_b9d0_8a1c0c9cc4bd);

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

pub struct PosterApi {
    api: IDesktopWallpaper,
    native_ids: BTreeMap<String, Vec<u16>>,
}

fn canonical(value: &[u16]) -> String {
    to_utf8_lossy(value).to_lowercase()
}

fn strip_verbatim_and_normalize(raw: &str) -> String {
    let trimmed = raw.trim();
    let without = if let Some(rest) = trimmed.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = trimmed.strip_prefix(r"\\?\") {
        rest.to_string()
    } else if let Some(rest) = trimmed.strip_prefix("//?/UNC/") {
        format!(r"\\{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("//?/") {
        rest.to_string()
    } else {
        trimmed.to_string()
    };
    without.replace('/', r"\")
}

pub(crate) fn paths_refer_to_same_file(a: &str, b: &str) -> bool {
    let a_trim = a.trim();
    let b_trim = b.trim();
    if a_trim.is_empty() && b_trim.is_empty() {
        return true;
    }
    if a_trim.is_empty() || b_trim.is_empty() {
        return false;
    }
    let na = strip_verbatim_and_normalize(a_trim);
    let nb = strip_verbatim_and_normalize(b_trim);
    if eq_ignore_case(&na, &nb) {
        return true;
    }
    let fa = crate::paths::final_path(Path::new(a_trim));
    let fb = crate::paths::final_path(Path::new(b_trim));
    if let (Ok(fa), Ok(fb)) = (fa, fb) {
        let nfa = strip_verbatim_and_normalize(&fa);
        let nfb = strip_verbatim_and_normalize(&fb);
        if eq_ignore_case(&nfa, &nfb) {
            return true;
        }
    }
    false
}

pub(crate) fn match_target_count(targets: &[OutputMapping], output: &OutputMapping) -> usize {
    let exact = targets
        .iter()
        .filter(|target| target.monitor == output.monitor && target.bounds == output.bounds)
        .count();
    if exact > 0 {
        exact
    } else {
        targets
            .iter()
            .filter(|target| target.monitor == output.monitor)
            .count()
    }
}

pub fn is_explorer_exe_path(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| eq_ignore_case(name, "explorer.exe"))
}

fn hwnd_owned_by_explorer(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid != 0
        && crate::desktop::process_basename(pid)
            .is_some_and(|name| is_explorer_exe_path(&name))
}

unsafe extern "system" fn find_explorer_progman(
    hwnd: HWND,
    opaque: LPARAM,
) -> windows::core::BOOL {
    let found = &mut *(opaque.0 as *mut bool);
    let mut class_buf = [0u16; 32];
    let class_len = GetClassNameW(hwnd, &mut class_buf);
    if class_len <= 0 || to_utf8_lossy(&class_buf[..class_len as usize]) != "Progman" {
        return windows::core::BOOL(1);
    }
    let mut title_buf = [0u16; 64];
    let title_len = GetWindowTextW(hwnd, &mut title_buf);
    let title = if title_len <= 0 {
        String::new()
    } else {
        to_utf8_lossy(&title_buf[..title_len as usize])
    };
    if !eq_ignore_case(&title, "rs-desktop") && hwnd_owned_by_explorer(hwnd) {
        *found = true;
        return windows::core::BOOL(0);
    }
    windows::core::BOOL(1)
}

/// Returns `false` when `explorer.exe` is not hosting the desktop shell (for
/// example when replaced by WinRust), avoiding synchronous out-of-process DCOM
/// stalls in `CoCreateInstance(&CLSID_DESKTOP_WALLPAPER)`.
pub fn explorer_desktop_wallpaper_available() -> bool {
    if let Ok(tray) = unsafe { FindWindowW(windows::core::w!("Shell_TrayWnd"), None) } {
        if !tray.0.is_null() && hwnd_owned_by_explorer(tray) {
            return true;
        }
    }
    let mut found = false;
    unsafe {
        let _ = EnumWindows(
            Some(find_explorer_progman),
            LPARAM(&mut found as *mut bool as isize),
        );
    }
    found
}

/// Updates the persisted wallpaper path without broadcasting `WM_SETTINGCHANGE`
/// (`SPIF_SENDCHANGE`) so third-party or hung shells cannot block the caller.
pub fn set_static_wallpaper_spi_only(image: &str) -> Result<()> {
    let wide = to_wide(image);
    hr(
        unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(wide.as_ptr() as *mut _),
                SPIF_UPDATEINIFILE,
            )
        },
        "static wallpaper SPI update",
    )
}

impl PosterApi {
    pub fn new() -> Result<Self> {
        if !explorer_desktop_wallpaper_available() {
            return Err(Error::new("Explorer desktop wallpaper API unavailable"));
        }
        let api: IDesktopWallpaper = hr(
            unsafe { CoCreateInstance(&CLSID_DESKTOP_WALLPAPER, None, CLSCTX_ALL) },
            "targeted wallpaper API",
        )?;
        Ok(Self {
            api,
            native_ids: BTreeMap::new(),
        })
    }

    pub fn ensure_enabled(&self) {
        let should_enable = match unsafe { self.api.GetStatus() } {
            Ok(status) => (status.0 & DSS_ENABLED.0) == 0,
            Err(_) => false,
        };
        if should_enable {
            let _ = unsafe { self.api.Enable(true) };
        }
    }

    pub fn targets(&mut self) -> Result<Vec<OutputMapping>> {
        let _dpi_guard = DpiContextGuard::push(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let count = hr(
            unsafe { self.api.GetMonitorDevicePathCount() },
            "targeted monitors",
        )?;
        if count > 16 {
            return Err(Error::new("targeted monitor budget"));
        }
        let mut result = Vec::new();
        self.native_ids.clear();
        for index in 0..count {
            let id = hr(
                unsafe { self.api.GetMonitorDevicePathAt(index) },
                "targeted monitor ID",
            )?;
            if id.0.is_null() {
                continue;
            }
            let mut length = 0usize;
            while unsafe { *id.0.add(length) } != 0 {
                length += 1;
            }
            let slice = unsafe { std::slice::from_raw_parts(id.0, length) };
            let monitor = canonical(slice);
            let mut native = slice.to_vec();
            native.push(0);
            let status = unsafe { self.api.GetMonitorRECT(windows::core::PCWSTR(id.0)) };
            unsafe {
                CoTaskMemFree(Some(id.0 as *const _));
            }
            let Ok(bounds) = status else {
                continue;
            };
            if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
                continue; // S_FALSE-like detached reply.
            }
            if self.native_ids.insert(monitor.clone(), native).is_some() {
                return Err(Error::new("unambiguous native wallpaper ID"));
            }
            let mut mapping = OutputMapping::default();
            mapping.monitor = monitor;
            mapping.bounds = litewall_core::coverage::Rect::new(
                bounds.left,
                bounds.top,
                bounds.right,
                bounds.bottom,
            );
            result.push(mapping);
        }
        Ok(result)
    }

    fn native_id(&mut self, monitor: &str) -> Result<Vec<u16>> {
        if self.native_ids.is_empty() {
            self.targets()?;
        }
        self.native_ids
            .get(monitor)
            .cloned()
            .ok_or_else(|| Error::new("attached native wallpaper ID"))
    }

    pub fn set_with_hr(&mut self, monitor: &str, image: &str) -> Result<windows::core::Result<()>> {
        let native = self.native_id(monitor)?;
        let image = to_wide(image);
        Ok(unsafe {
            self.api.SetWallpaper(
                windows::core::PCWSTR(native.as_ptr()),
                windows::core::PCWSTR(image.as_ptr()),
            )
        })
    }

    pub fn set(&mut self, monitor: &str, image: &str) -> Result<bool> {
        Ok(self.set_with_hr(monitor, image)?.is_ok())
    }

    pub fn get(&mut self, monitor: &str) -> Result<String> {
        let native = self.native_id(monitor)?;
        let raw = hr(
            unsafe {
                self.api
                    .GetWallpaper(windows::core::PCWSTR(native.as_ptr()))
            },
            "targeted poster readback",
        )?;
        if raw.0.is_null() {
            return Ok(String::new());
        }
        let mut length = 0usize;
        while unsafe { *raw.0.add(length) } != 0 {
            length += 1;
        }
        let value = to_utf8_lossy(unsafe { std::slice::from_raw_parts(raw.0, length) });
        unsafe {
            CoTaskMemFree(Some(raw.0 as *const _));
        }
        Ok(value)
    }
}

fn verify_monitor_wallpaper(api: &mut PosterApi, monitor: &str, image: &str) -> bool {
    for attempt in 0..4 {
        if let Ok(observed) = api.get(monitor) {
            if paths_refer_to_same_file(&observed, image) {
                return true;
            }
        }
        if attempt < 3 {
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }
    false
}

fn spi_get_wallpaper() -> Option<String> {
    let mut buf = vec![0u16; 32768];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut _),
            windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_ok() {
        Some(to_utf8_lossy(&buf))
    } else {
        None
    }
}

fn apply_single_monitor_fallbacks(api: &mut PosterApi, monitor: &str, image: &str) -> bool {
    let _ = unsafe { api.api.Enable(true) };
    let wide = to_wide(image);
    if unsafe {
        api.api
            .SetWallpaper(windows::core::PCWSTR::null(), windows::core::PCWSTR(wide.as_ptr()))
    }
    .is_ok()
        && verify_monitor_wallpaper(api, monitor, image)
    {
        return true;
    }
    let spi_ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .is_ok();
    if spi_ok {
        if verify_monitor_wallpaper(api, monitor, image) {
            return true;
        }
        if let Some(observed) = spi_get_wallpaper() {
            if paths_refer_to_same_file(&observed, image) {
                return true;
            }
        }
    }
    false
}

impl CorePosterApi for PosterApi {
    fn targets(&mut self) -> Result<Vec<OutputMapping>> {
        PosterApi::targets(self)
    }

    fn set(&mut self, monitor: &str, image: &str) -> Result<bool> {
        PosterApi::set(self, monitor, image)
    }

    fn get(&mut self, monitor: &str) -> Result<String> {
        PosterApi::get(self, monitor)
    }
}

pub fn set_static_wallpaper(image: &str, fit: &str) -> Result<()> {
    if !explorer_desktop_wallpaper_available() {
        return set_static_wallpaper_spi_only(image);
    }
    let api: IDesktopWallpaper = hr(
        unsafe { CoCreateInstance(&CLSID_DESKTOP_WALLPAPER, None, CLSCTX_ALL) },
        "wallpaper API",
    )?;
    let position = match fit {
        "fit" => windows::Win32::UI::Shell::DWPOS_FIT,
        "stretch" => windows::Win32::UI::Shell::DWPOS_STRETCH,
        "center" => DWPOS_CENTER,
        _ => DWPOS_FILL,
    };
    hr(unsafe { api.SetPosition(position) }, "wallpaper fit")?;
    let count = hr(
        unsafe { api.GetMonitorDevicePathCount() },
        "wallpaper monitors",
    )?;
    require(count > 0, "wallpaper monitor available")?;
    let image = to_wide(image);
    let mut updated = 0u32;
    for index in 0..count {
        let id = hr(
            unsafe { api.GetMonitorDevicePathAt(index) },
            "wallpaper monitor",
        )?;
        if id.0.is_null() {
            continue;
        }
        let attached = match unsafe { api.GetMonitorRECT(windows::core::PCWSTR(id.0)) } {
            Ok(rect) => rect.right > rect.left && rect.bottom > rect.top,
            Err(_) => false,
        };
        if !attached {
            unsafe {
                CoTaskMemFree(Some(id.0 as *const _));
            }
            continue;
        }
        updated += 1;
        let mut result = unsafe {
            api.SetWallpaper(
                windows::core::PCWSTR(id.0),
                windows::core::PCWSTR(image.as_ptr()),
            )
        };
        if result.is_err() {
            let _ = unsafe { api.Enable(true) };
            result = unsafe {
                api.SetWallpaper(
                    windows::core::PCWSTR(id.0),
                    windows::core::PCWSTR(image.as_ptr()),
                )
            };
        }
        if let Err(error) = result {
            unsafe {
                CoTaskMemFree(Some(id.0 as *const _));
            }
            return Err(Error::new(format!(
                "static wallpaper HRESULT={}",
                error.code().0 as u32
            )));
        }
        let status = unsafe { api.GetWallpaper(windows::core::PCWSTR(id.0)) };
        unsafe {
            CoTaskMemFree(Some(id.0 as *const _));
        }
        let observed = hr(status, "wallpaper query")?;
        if observed.0.is_null() {
            return Err(Error::new("poster API path verification"));
        }
        let mut length = 0usize;
        while unsafe { *observed.0.add(length) } != 0 {
            length += 1;
        }
        let text = to_utf8_lossy(unsafe { std::slice::from_raw_parts(observed.0, length) });
        unsafe {
            CoTaskMemFree(Some(observed.0 as *const _));
        }
        let expected = to_utf8_lossy(&image);
        if !paths_refer_to_same_file(&text, &expected) {
            return Err(Error::new("poster API path verification"));
        }
    }
    require(updated > 0, "attached wallpaper monitor")?;
    Ok(())
}

pub fn set_wallpaper_fit_fill() -> Result<()> {
    if !explorer_desktop_wallpaper_available() {
        return Err(Error::new("Explorer desktop wallpaper API unavailable"));
    }
    let api: IDesktopWallpaper = hr(
        unsafe { CoCreateInstance(&CLSID_DESKTOP_WALLPAPER, None, CLSCTX_ALL) },
        "wallpaper fit",
    )?;
    hr(unsafe { api.SetPosition(DWPOS_FILL) }, "wallpaper fit")
}

fn position_allows_targeted_poster(api: &IDesktopWallpaper, reason: &mut String) -> bool {
    reason.clear();
    if let Ok(position) = unsafe { api.GetPosition() } {
        if position == DWPOS_SPAN {
            *reason = "Windows wallpaper 'Choose a fit' is Span, which stretches a single image across all displays and blocks the per-display static wallpaper, so motion cannot start. Set it to Fill in Windows wallpaper settings, or press Apply in Lite Wallpaper and accept the prompt that sets it to Fill.".into();
            return false;
        }
    }
    true
}

pub fn targeted_poster_allowed(reason: &mut String) -> bool {
    if !explorer_desktop_wallpaper_available() {
        reason.clear();
        return true;
    }
    match PosterApi::new() {
        Ok(api) => position_allows_targeted_poster(&api.api, reason),
        Err(_) => {
            *reason = "Windows did not report the desktop wallpaper fit, so the per-display static wallpaper cannot be verified. Set 'Choose a fit' to Fill in Windows wallpaper settings and press Apply.".into();
            false
        }
    }
}

pub fn set_output_static_wallpaper(output: &OutputMapping, image: &str) -> Result<bool> {
    let mut api = PosterApi::new()?;
    let mut reason = String::new();
    if !position_allows_targeted_poster(&api.api, &mut reason) {
        return Ok(false);
    }
    targeted_poster(&mut api, output, image)
}

fn journal_path() -> Result<std::path::PathBuf> {
    Ok(crate::paths::data_directory()?.join("static-restore.json"))
}

fn journal() -> Result<Json> {
    let path = journal_path()?;
    if !path.is_file() {
        return Ok(Json::array());
    }
    let value = crate::fileio::read_json(&path, crate::fileio::MESSAGE_LIMIT)?;
    let array = value
        .as_array()
        .ok_or_else(|| Error::new("static restore journal"))?;
    if array.len() > 16 {
        return Err(Error::new("static restore journal"));
    }
    for row in array {
        for key in ["monitor", "original", "owned", "pending"] {
            if row.get(key).and_then(Json::as_str).is_none() {
                return Err(Error::new("static restore entry"));
            }
        }
        if let Some(identity) = row.get("identity") {
            if identity.as_str().is_none() {
                return Err(Error::new("static restore identity"));
            }
        }
    }
    Ok(value)
}

fn write_journal(rows: &Json) -> Result<()> {
    crate::fileio::write_json(&journal_path()?, rows)
}

fn same_image(a: &str, b: &str) -> bool {
    paths_refer_to_same_file(a, b)
}

fn is_managed_poster_path(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let candidate = Path::new(path);
    let name = candidate
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.starts_with("beta-") && name.ends_with(".png") {
        let Some(parent) = candidate.parent() else {
            return false;
        };
        let parent_text = parent.to_string_lossy();
        if let Ok(poster_dir) = crate::paths::poster_directory() {
            if paths_refer_to_same_file(&parent_text, &poster_dir.to_string_lossy()) {
                return true;
            }
        }
        if let Some(legacy_dir) = crate::paths::legacy_poster_directory() {
            if paths_refer_to_same_file(&parent_text, &legacy_dir.to_string_lossy()) {
                return true;
            }
        }
    }
    false
}

fn ours(row: &Json, current: &str) -> bool {
    if is_managed_poster_path(current) {
        return true;
    }
    for key in ["owned", "pending"] {
        let value = row.get(key).and_then(Json::as_str).unwrap_or("");
        if !value.is_empty() && same_image(current, value) {
            return true;
        }
    }
    false
}

pub fn poster_file_in_use(image: &str) -> bool {
    let check = || -> Result<bool> {
        if explorer_desktop_wallpaper_available() {
            let mut api = PosterApi::new()?;
            for target in api.targets()? {
                let current = api.get(&target.monitor)?;
                if same_image(image, &current) {
                    return Ok(true);
                }
            }
        }
        let rows = journal()?;
        if let Some(array) = rows.as_array() {
            for row in array {
                for key in ["original", "owned", "pending"] {
                    if same_image(image, row.get(key).and_then(Json::as_str).unwrap_or("")) {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    };
    check().unwrap_or(true) // Uncertain ownership preserves the image.
}

pub fn install_managed_poster(output: &OutputMapping, image: &str) -> Result<bool> {
    Ok(install_managed_poster_detailed(output, image)?.is_ok())
}

pub fn install_managed_poster_detailed(
    output: &OutputMapping,
    image: &str,
) -> Result<std::result::Result<(), String>> {
    let mut api = PosterApi::new()?;
    let targets = api.targets()?;
    if match_target_count(&targets, output) != 1 {
        return Ok(Err("Could not uniquely match the display ID for static wallpaper.".into()));
    }
    let attached: Vec<String> = targets
        .iter()
        .map(|target| target.monitor.clone())
        .collect();
    let mut rows = journal()?;
    let mut index =
        find_restore_journal_entry(&rows, &output.monitor, &output.stable_identity, &attached);
    let current = api.get(&output.monitor).unwrap_or_default();
    let array_length = rows.as_array().map(|array| array.len()).unwrap_or(0);
    if index.is_none() {
        if array_length >= 16 {
            return Err(Error::new("static restore budget"));
        }
        let initial_original = if is_managed_poster_path(&current) {
            String::new()
        } else {
            current.clone()
        };
        let mut row = Json::object();
        row.set("monitor", output.monitor.clone())
            .set("original", initial_original)
            .set("owned", "")
            .set("pending", "");
        if !output.stable_identity.is_empty() {
            row.set("identity", output.stable_identity.clone());
        }
        if let Some(array) = rows.as_array_mut() {
            array.push(row);
            index = Some(array.len() - 1);
        }
    } else if let Some(index) = index {
        if let Some(row) = rows.as_array_mut().and_then(|array| array.get_mut(index)) {
            row.set("monitor", output.monitor.clone());
            if !output.stable_identity.is_empty() {
                row.set("identity", output.stable_identity.clone());
            }
            if !ours(row, &current) {
                row.set("original", current.clone());
                row.set("owned", "");
            }
        }
    }
    let index = index.ok_or_else(|| Error::new("static restore entry"))?;
    let row = rows
        .as_array()
        .and_then(|array| array.get(index))
        .ok_or_else(|| Error::new("static restore entry"))?;
    if same_image(&current, image)
        && same_image(
            row.get("owned").and_then(Json::as_str).unwrap_or(""),
            &current,
        )
        && row
            .get("pending")
            .and_then(Json::as_str)
            .unwrap_or("")
            .is_empty()
    {
        return Ok(Ok(()));
    }
    let mut reason = String::new();
    if !position_allows_targeted_poster(&api.api, &mut reason) {
        return Ok(Err(reason));
    }
    if let Some(row) = rows.as_array_mut().and_then(|array| array.get_mut(index)) {
        row.set("pending", image);
    }
    write_journal(&rows)?;

    api.ensure_enabled();
    let mut last_set_hr: Option<u32> = None;
    let mut installed = match api.set_with_hr(&output.monitor, image)? {
        Ok(()) => verify_monitor_wallpaper(&mut api, &output.monitor, image),
        Err(err) => {
            last_set_hr = Some(err.code().0 as u32);
            false
        }
    };
    if !installed {
        let _ = unsafe { api.api.Enable(true) };
        match api.set_with_hr(&output.monitor, image)? {
            Ok(()) => {
                last_set_hr = None;
                installed = verify_monitor_wallpaper(&mut api, &output.monitor, image);
            }
            Err(err) => {
                last_set_hr = Some(err.code().0 as u32);
            }
        }
    }
    if !installed && targets.len() == 1 {
        installed = apply_single_monitor_fallbacks(&mut api, &output.monitor, image);
    }
    if installed {
        if let Some(row) = rows.as_array_mut().and_then(|array| array.get_mut(index)) {
            row.set("owned", image).set("pending", "");
        }
        write_journal(&rows)?;
        return Ok(Ok(()));
    }
    let observed = api.get(&output.monitor).unwrap_or_default();
    let detail = if let Some(code) = last_set_hr {
        format!("Windows SetWallpaper failed (HRESULT=0x{code:08X}).")
    } else if observed.is_empty() {
        "Windows did not verify the composed static wallpaper (empty readback; Spotlight/Slideshow or policy may be active).".into()
    } else {
        format!("Windows did not verify the composed static wallpaper (observed '{observed}').")
    };
    Ok(Err(detail))
}

pub fn restore_managed_wallpapers(keep_output: &str, keep_all: bool) -> Json {
    let mut result = Json::object();
    result
        .set("restored", 0)
        .set("pending", 0)
        .set("changed_externally", 0);
    if keep_all {
        return result;
    }
    let Ok(rows) = journal() else {
        return result;
    };
    let Some(array) = rows.as_array() else {
        return result;
    };
    if array.is_empty() {
        return result;
    }
    if !explorer_desktop_wallpaper_available() {
        result.set("pending", array.len() as f64);
        return result;
    }
    let Ok(mut api) = PosterApi::new() else {
        return result;
    };
    let Ok(targets) = api.targets() else {
        return result;
    };
    let attached: Vec<String> = targets
        .iter()
        .map(|target| target.monitor.clone())
        .collect();
    let mut remaining = Json::array();
    let mut restored = 0u32;
    let mut changed = 0u32;
    let mut mapped_identities: Vec<AttachedMonitorIdentity> = Vec::new();
    let mut mapped_loaded = false;
    for (index, row) in array.iter().enumerate() {
        let monitor = row.get("monitor").and_then(Json::as_str).unwrap_or("");
        if !keep_output.is_empty() && monitor == keep_output {
            remaining.push(row.clone());
            continue;
        }
        let exact_attached = attached.iter().filter(|id| id.as_str() == monitor).count() == 1;
        if !exact_attached && !journal_row_identity(row).is_empty() && !mapped_loaded {
            mapped_loaded = true;
            let topology = crate::desktop::inspect_topology(false);
            for mapping in crate::mapping::inspect_output_mapping(&topology) {
                if !mapping.stable_identity.is_empty() {
                    mapped_identities.push(AttachedMonitorIdentity {
                        monitor: mapping.monitor,
                        stable_identity: mapping.stable_identity,
                    });
                }
            }
        }
        let resolved = resolve_restore_target_monitor(&rows, index, &attached, &mapped_identities);
        if resolved.is_empty() {
            remaining.push(row.clone());
            continue;
        }
        if !keep_output.is_empty() && resolved == keep_output {
            let mut row = row.clone();
            row.set("monitor", resolved);
            remaining.push(row);
            continue;
        }
        let current = match api.get(&resolved) {
            Ok(value) => value,
            Err(_) => {
                remaining.push(row.clone());
                continue;
            }
        };
        if !ours(row, &current) {
            changed += 1;
            continue; // Preserve a user's Windows wallpaper change.
        }
        let original = row
            .get("original")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        let set = api.set(&resolved, &original).unwrap_or(false);
        if !set
            || !api
                .get(&resolved)
                .map(|value| same_image(&value, &original))
                .unwrap_or(false)
        {
            remaining.push(row.clone());
            continue;
        }
        restored += 1;
    }
    if write_journal(&remaining).is_err() {
        return result;
    }
    result
        .set("restored", f64::from(restored))
        .set(
            "pending",
            remaining.as_array().map(|array| array.len()).unwrap_or(0) as f64,
        )
        .set("changed_externally", f64::from(changed));
    result
}

/// The application-wide wallpaper position blocks per-output posters only for
/// Span. Never changes the position; that requires explicit consent.
pub fn wallpaper_position_blocker() -> Option<String> {
    let mut reason = String::new();
    if targeted_poster_allowed(&mut reason) || reason.is_empty() {
        None
    } else {
        Some(reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use litewall_core::coverage::Rect;

    #[test]
    fn paths_refer_to_same_file_handles_prefixes_slashes_case_and_empty() {
        assert!(paths_refer_to_same_file("", ""));
        assert!(!paths_refer_to_same_file("", r"C:\a.png"));
        assert!(!paths_refer_to_same_file(r"C:\a.png", ""));

        let tmp = std::env::temp_dir().join(format!(
            "litewall-poster-path-test-{}.png",
            std::process::id()
        ));
        std::fs::write(&tmp, b"png").unwrap();
        let plain = tmp.to_string_lossy().to_string();
        let verbatim = format!(r"\\?\{plain}");
        let slashes = plain.replace('\\', "/").to_uppercase();
        assert!(paths_refer_to_same_file(&plain, &verbatim));
        assert!(paths_refer_to_same_file(&plain, &slashes));
        assert!(paths_refer_to_same_file(&verbatim, &slashes));

        let other = std::env::temp_dir().join(format!(
            "litewall-poster-path-other-{}.png",
            std::process::id()
        ));
        std::fs::write(&other, b"png").unwrap();
        assert!(!paths_refer_to_same_file(&plain, &other.to_string_lossy()));

        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(&other);
    }

    #[test]
    fn match_target_count_prefers_exact_falls_back_to_unique_monitor_and_rejects_dupes() {
        let mut t1 = OutputMapping::default();
        t1.monitor = r"\\?\display#mon1".into();
        t1.bounds = Rect::new(0, 0, 1920, 1080);

        let mut exact = t1.clone();
        assert_eq!(match_target_count(&[t1.clone()], &exact), 1);

        // Portrait / DPI-scaled bounds mismatch still uniquely matches by monitor path.
        exact.bounds = Rect::new(0, 0, 1080, 1920);
        assert_eq!(match_target_count(&[t1.clone()], &exact), 1);

        // Ambiguous duplicate monitor entries are rejected safely.
        assert_eq!(match_target_count(&[t1.clone(), t1.clone()], &exact), 2);
        assert_eq!(match_target_count(&[t1.clone(), t1], &OutputMapping::default()), 0);
    }

    #[test]
    fn is_managed_poster_path_recognizes_new_and_legacy_poster_directories() {
        if let Ok(new_dir) = crate::paths::poster_directory() {
            let p = new_dir.join("beta-test123.png");
            assert!(is_managed_poster_path(&p.to_string_lossy()));
            let non_beta = new_dir.join("other.png");
            assert!(!is_managed_poster_path(&non_beta.to_string_lossy()));
        }
        if let Some(legacy_dir) = crate::paths::legacy_poster_directory() {
            let p = legacy_dir.join("beta-legacy123.png");
            assert!(is_managed_poster_path(&p.to_string_lossy()));
        }
        assert!(!is_managed_poster_path(""));
    }

    #[test]
    fn is_explorer_exe_path_matches_case_insensitively() {
        assert!(is_explorer_exe_path(r"C:\Windows\explorer.exe"));
        assert!(is_explorer_exe_path(r"C:\Windows\SysWOW64\Explorer.EXE"));
        assert!(is_explorer_exe_path("explorer.exe"));
        assert!(!is_explorer_exe_path(r"C:\Tools\rust-explorer.exe"));
        assert!(!is_explorer_exe_path(r"C:\Tools\rustyfiles.exe"));
        assert!(!is_explorer_exe_path(""));
    }
}
