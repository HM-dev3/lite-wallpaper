use crate::ffi::{
    cstr_buf_to_string, lw_macos_copy_to_clipboard, lw_macos_lock_screen_now, lw_macos_open_url,
    lw_macos_pick_files, lw_macos_query_env, lw_macos_reclaim_memory, lw_macos_reveal_in_finder,
    lw_macos_set_desktop_wallpaper, lw_macos_snapshot_desktop_wallpapers, lw_macos_telemetry,
    lw_macos_telemetry_lite, LwEnvSnapshot, LwTelemetry,
};
use crate::{fileio, paths};
use litewall_core::coverage::Rect;
use litewall_core::Json;
use litewall_core::Result;
use std::ffi::CString;
use std::os::raw::c_char;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct EnvSnapshot {
    pub is_light: bool,
    pub screen_locked: bool,
    pub display_sleeping: bool,
    pub on_battery: bool,
    pub power_saver: bool,
    pub other_audio_active: bool,
    pub has_fullscreen: bool,
    pub desktop_focused: bool,
    pub battery_pct: u8,
    pub frontmost_app: String,
    pub visible_apps: Vec<String>,
    pub covered_rects: Vec<Rect>,
}

pub fn query_env(self_pid: u32) -> EnvSnapshot {
    let mut raw = LwEnvSnapshot::default();
    unsafe { lw_macos_query_env(&mut raw, self_pid) };
    let frontmost_app = cstr_buf_to_string(&raw.frontmost_app);
    let visible_raw = cstr_buf_to_string(&raw.visible_apps);
    let visible_apps = visible_raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect();
    let count = (raw.covered_rect_count as usize).min(raw.covered_rects.len());
    let covered_rects = raw.covered_rects[..count]
        .iter()
        .map(|r| Rect::new(r.left, r.top, r.right, r.bottom))
        .collect();

    EnvSnapshot {
        is_light: raw.is_light,
        screen_locked: raw.screen_locked,
        display_sleeping: raw.display_sleeping,
        on_battery: raw.on_battery,
        power_saver: raw.power_saver,
        other_audio_active: raw.other_audio_active,
        has_fullscreen: raw.has_fullscreen,
        desktop_focused: raw.desktop_focused,
        battery_pct: raw.battery_pct,
        frontmost_app,
        visible_apps,
        covered_rects,
    }
}

pub fn normalize_pause_app_macos(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'').trim();
    if trimmed.is_empty() || trimmed.len() > 260 || trimmed.chars().any(char::is_control) {
        return None;
    }
    let base = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    if base.is_empty() || base.len() > 128 {
        return None;
    }
    let lower = base.to_ascii_lowercase();
    let stripped = lower
        .strip_suffix(".exe")
        .or_else(|| lower.strip_suffix(".app"))
        .unwrap_or(&lower);
    if stripped.is_empty() {
        return None;
    }
    let mapped = match stripped {
        "obs64" => "obs",
        "devenv" => "xcode",
        "code" => "visual studio code",
        other => other,
    };
    Some(mapped.to_string())
}

pub fn matches_pause_app_macos(apps: &[String], proc_name: &str) -> bool {
    let Some(norm) = normalize_pause_app_macos(proc_name) else {
        return false;
    };
    let norm_raw = proc_name.trim().to_ascii_lowercase();
    apps.iter().any(|entry| {
        let trimmed_lower = entry.trim().to_ascii_lowercase();
        let entry_low = trimmed_lower
            .strip_suffix(".exe")
            .or_else(|| trimmed_lower.strip_suffix(".app"))
            .unwrap_or(trimmed_lower.as_str());
        if entry_low == norm || entry_low == norm_raw {
            return true;
        }
        if entry_low == "code" && (norm.contains("visual studio code") || norm == "electron" || norm == "code") {
            return true;
        }
        normalize_pause_app_macos(entry).is_some_and(|rule| {
            rule == norm
                || (rule.len() >= 4 && norm.contains(&rule))
                || (norm.len() >= 4 && rule.contains(&norm))
        })
    })
}

pub fn sample_telemetry(target_pid: u32) -> LwTelemetry {
    let mut t = LwTelemetry::default();
    unsafe { lw_macos_telemetry(&mut t, target_pid) };
    t
}

pub fn sample_telemetry_lite() -> LwTelemetry {
    let mut t = LwTelemetry::default();
    unsafe { lw_macos_telemetry_lite(&mut t) };
    t
}

pub fn reclaim_memory() {
    unsafe { lw_macos_reclaim_memory() };
}

pub fn open_external_url(url: &str) -> bool {
    if !litewall_core::build::safe_link(url) {
        return false;
    }
    let Ok(c) = CString::new(url) else {
        return false;
    };
    unsafe { lw_macos_open_url(c.as_ptr()) }
}

pub fn reveal_in_finder(path: &Path) -> bool {
    let Ok(c) = CString::new(path.to_string_lossy().as_bytes()) else {
        return false;
    };
    unsafe { lw_macos_reveal_in_finder(c.as_ptr()) }
}

pub fn pick_media_files(allow_multi: bool, videos: bool, images: bool, gifs: bool) -> Vec<String> {
    let mut buf = vec![0 as c_char; 65536];
    let ok = unsafe {
        lw_macos_pick_files(
            allow_multi,
            videos,
            images,
            gifs,
            buf.as_mut_ptr(),
            buf.len(),
        )
    };
    if !ok {
        return Vec::new();
    }
    cstr_buf_to_string(&buf)
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

pub fn snapshot_static_wallpapers() -> Result<()> {
    let journal = paths::restore_journal_file()?;
    if journal.is_file() {
        return Ok(());
    }
    let mut buf = vec![0 as c_char; 32768];
    if unsafe { lw_macos_snapshot_desktop_wallpapers(buf.as_mut_ptr(), buf.len()) } {
        let raw = cstr_buf_to_string(&buf);
        if let Ok(parsed) = Json::parse(&raw) {
            let mut doc = Json::object();
            doc.set("schema", 1).set("displays", parsed);
            fileio::write_json(&journal, &doc)?;
        }
    }
    Ok(())
}

pub fn set_static_wallpaper_for_display(image_path: &Path, display_id: u32) -> bool {
    if !image_path.is_file() {
        return false;
    }
    let Ok(c) = CString::new(image_path.to_string_lossy().as_bytes()) else {
        return false;
    };
    unsafe { lw_macos_set_desktop_wallpaper(c.as_ptr(), display_id) }
}

pub fn set_static_wallpaper_for_all(poster_path: &Path) -> bool {
    set_static_wallpaper_for_display(poster_path, 0)
}

pub fn restore_static_wallpapers() -> Result<bool> {
    let journal = paths::restore_journal_file()?;
    if !journal.is_file() {
        return Ok(false);
    }
    let doc = fileio::read_json(&journal, 65536)?;
    let mut restored_any = false;
    if let Some(items) = doc.get("displays").and_then(Json::as_array) {
        for item in items {
            let did = item.num_field("display_id").unwrap_or(0.0) as u32;
            let Some(path) = item.str_field("path") else {
                continue;
            };
            if Path::new(path).exists() {
                if let Ok(c) = CString::new(path) {
                    if unsafe { lw_macos_set_desktop_wallpaper(c.as_ptr(), did) } {
                        restored_any = true;
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_file(journal);
    Ok(restored_any)
}

pub fn lock_screen_now() -> bool {
    unsafe { lw_macos_lock_screen_now() }
}

pub fn copy_to_clipboard(text: &str) {
    if let Ok(c) = CString::new(text) {
        unsafe { lw_macos_copy_to_clipboard(c.as_ptr()) };
    }
}

/// Ensures Apple libmalloc initializes in space-efficient mode so freed
/// pages are immediately marked reclaimable rather than held dirty per core.
pub fn ensure_space_efficient_malloc() {
    if std::env::var_os("MallocSpaceEfficient").is_some()
        || std::env::var_os("__LW_MSE_EXEC").is_some()
    {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        use std::os::unix::process::CommandExt;
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let mut cmd = std::process::Command::new(exe);
        cmd.args(args)
            .env("MallocSpaceEfficient", "1")
            .env("__LW_MSE_EXEC", "1");
        let _ = cmd.exec();
    }
}
