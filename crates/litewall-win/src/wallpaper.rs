//! Desktop wallpaper API, per-output static posters and the restoration journal.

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
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::UI::Shell::{IDesktopWallpaper, DWPOS_CENTER, DWPOS_FILL, DWPOS_SPAN};

const CLSID_DESKTOP_WALLPAPER: windows::core::GUID =
    windows::core::GUID::from_u128(0xc2cf3110_460e_4fc1_b9d0_8a1c0c9cc4bd);

pub struct PosterApi {
    api: IDesktopWallpaper,
    native_ids: BTreeMap<String, Vec<u16>>,
}

fn canonical(value: &[u16]) -> String {
    to_utf8_lossy(value).to_lowercase()
}

impl PosterApi {
    pub fn new() -> Result<Self> {
        let api: IDesktopWallpaper = hr(
            unsafe { CoCreateInstance(&CLSID_DESKTOP_WALLPAPER, None, CLSCTX_ALL) },
            "targeted wallpaper API",
        )?;
        Ok(Self {
            api,
            native_ids: BTreeMap::new(),
        })
    }

    pub fn targets(&mut self) -> Result<Vec<OutputMapping>> {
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

    pub fn set(&mut self, monitor: &str, image: &str) -> Result<bool> {
        let native = self.native_id(monitor)?;
        let image = to_wide(image);
        Ok(unsafe {
            self.api.SetWallpaper(
                windows::core::PCWSTR(native.as_ptr()),
                windows::core::PCWSTR(image.as_ptr()),
            )
        }
        .is_ok())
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
        let result = unsafe {
            api.SetWallpaper(
                windows::core::PCWSTR(id.0),
                windows::core::PCWSTR(image.as_ptr()),
            )
        };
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
        if !eq_ignore_case(&text, &expected) {
            return Err(Error::new("poster API path verification"));
        }
    }
    require(updated > 0, "attached wallpaper monitor")?;
    Ok(())
}

pub fn set_wallpaper_fit_fill() -> Result<()> {
    let api: IDesktopWallpaper = hr(
        unsafe { CoCreateInstance(&CLSID_DESKTOP_WALLPAPER, None, CLSCTX_ALL) },
        "wallpaper fit",
    )?;
    hr(unsafe { api.SetPosition(DWPOS_FILL) }, "wallpaper fit")
}

fn position_allows_targeted_poster(api: &IDesktopWallpaper, reason: &mut String) -> bool {
    reason.clear();
    match unsafe { api.GetPosition() } {
        Ok(position) => {
            if position == DWPOS_SPAN {
                *reason = "Windows wallpaper 'Choose a fit' is Span, which stretches a single image across all displays and blocks the per-display static wallpaper, so motion cannot start. Set it to Fill in Windows wallpaper settings, or press Apply in Lite Wallpaper and accept the prompt that sets it to Fill.".into();
                return false;
            }
            true
        }
        Err(_) => {
            *reason = "Windows did not report the desktop wallpaper fit, so the per-display static wallpaper cannot be verified. Set 'Choose a fit' to Fill in Windows wallpaper settings and press Apply.".into();
            false
        }
    }
}

pub fn targeted_poster_allowed(reason: &mut String) -> bool {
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
    eq_ignore_case(a, b)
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
        if let Ok(poster_dir) = crate::paths::poster_directory() {
            if candidate
                .parent()
                .is_some_and(|p| eq_ignore_case(&p.to_string_lossy(), &poster_dir.to_string_lossy()))
            {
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
        let mut api = PosterApi::new()?;
        for target in api.targets()? {
            let current = api.get(&target.monitor)?;
            if same_image(image, &current) {
                return Ok(true);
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
    let mut api = PosterApi::new()?;
    let targets = api.targets()?;
    let matches = targets
        .iter()
        .filter(|target| target.monitor == output.monitor && target.bounds == output.bounds)
        .count();
    if matches != 1 {
        return Ok(false);
    }
    let attached: Vec<String> = targets
        .iter()
        .map(|target| target.monitor.clone())
        .collect();
    let mut rows = journal()?;
    let mut index =
        find_restore_journal_entry(&rows, &output.monitor, &output.stable_identity, &attached);
    let current = api.get(&output.monitor)?;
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
        return Ok(true);
    }
    let mut reason = String::new();
    if !position_allows_targeted_poster(&api.api, &mut reason) {
        return Ok(false);
    }
    if let Some(row) = rows.as_array_mut().and_then(|array| array.get_mut(index)) {
        row.set("pending", image);
    }
    write_journal(&rows)?;
    let installed = targeted_poster(&mut api, output, image)?;
    if installed {
        if let Some(row) = rows.as_array_mut().and_then(|array| array.get_mut(index)) {
            row.set("owned", image).set("pending", "");
        }
        write_journal(&rows)?;
    }
    Ok(installed)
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
