use crate::ffi::lw_macos_getuid;
use litewall_core::{Error, Result};
use std::path::{Path, PathBuf};

const APP_SUPPORT_DIR: &str = "LiteWallpaper";
pub const LAUNCH_AGENT_LABEL: &str = "com.hasib.LiteWallpaper.runtime";
pub const BUNDLE_ID: &str = "com.hasib.LiteWallpaper";

fn home_dir() -> Result<PathBuf> {
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(home));
    }
    Err(Error::new("Could not resolve HOME directory"))
}

pub fn config_dir() -> Result<PathBuf> {
    if let Some(override_dir) = std::env::var_os("LITEWALL_DATA_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(override_dir));
    }
    Ok(home_dir()?
        .join("Library")
        .join("Application Support")
        .join(APP_SUPPORT_DIR))
}

pub fn data_dir() -> Result<PathBuf> {
    config_dir()
}

pub fn cache_dir() -> Result<PathBuf> {
    if let Some(override_dir) = std::env::var_os("LITEWALL_CACHE_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(override_dir));
    }
    Ok(home_dir()?.join("Library").join("Caches").join(APP_SUPPORT_DIR))
}

pub fn runtime_dir() -> Result<PathBuf> {
    if let Some(override_dir) = std::env::var_os("LITEWALL_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(override_dir));
    }
    // Keep Unix socket path deterministic across Finder, LaunchAgent, and terminal,
    // staying well within macOS's 104-byte sockaddr_un.sun_path limit.
    if let Ok(cdir) = cache_dir() {
        let candidate = cdir.join("run");
        if candidate.join("control.sock").to_string_lossy().len() < 96 {
            return Ok(candidate);
        }
    }
    let uid = unsafe { lw_macos_getuid() };
    Ok(PathBuf::from(format!("/tmp/lite-wallpaper-uid-{uid}")))
}

pub fn socket_path() -> Result<PathBuf> {
    Ok(runtime_dir()?.join("control.sock"))
}

pub fn runtime_lock_path() -> Result<PathBuf> {
    Ok(runtime_dir()?.join("runtime.lock"))
}

pub fn state_file() -> Result<PathBuf> {
    Ok(runtime_dir()?.join("wallpaper-state.json"))
}

pub fn boot_state_file() -> Result<PathBuf> {
    Ok(config_dir()?.join("last-state.json"))
}

pub fn config_file() -> Result<PathBuf> {
    Ok(config_dir()?.join("config.json"))
}

pub fn desktop_tools_file() -> Result<PathBuf> {
    Ok(config_dir()?.join("desktop-tools.json"))
}

pub fn selection_file() -> Result<PathBuf> {
    Ok(config_dir()?.join("selection.json"))
}

pub fn library_dir() -> Result<PathBuf> {
    Ok(data_dir()?.join("Library"))
}

pub fn prepared_dir() -> Result<PathBuf> {
    Ok(data_dir()?.join("Prepared"))
}

pub fn poster_dir() -> Result<PathBuf> {
    Ok(cache_dir()?.join("Posters"))
}

pub fn playlists_file() -> Result<PathBuf> {
    Ok(data_dir()?.join("playlists.json"))
}

pub fn recent_file() -> Result<PathBuf> {
    Ok(data_dir()?.join("recent.json"))
}

pub fn restore_journal_file() -> Result<PathBuf> {
    Ok(data_dir()?.join("static-restore.json"))
}

pub fn last_status_file() -> Result<PathBuf> {
    Ok(data_dir()?.join("last-status.json"))
}

pub fn launch_agent_file() -> Result<PathBuf> {
    Ok(home_dir()?
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{LAUNCH_AGENT_LABEL}.plist")))
}

pub fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

pub fn absolute(path: &Path) -> Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(Error::new("Empty path"));
    }
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .map_err(|e| Error::new(format!("Resolve path: {e}")))
    }
}

pub fn find_runtime_binary() -> Option<PathBuf> {
    find_bundle_or_sibling("LiteWallpaperRuntime")
}

pub fn find_ui_binary() -> Option<PathBuf> {
    find_bundle_or_sibling("LiteWallpaper")
}

fn find_bundle_or_sibling(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // Same directory (e.g., cargo target/release or Contents/MacOS)
            let direct = dir.join(name);
            if direct.is_file() {
                return Some(direct);
            }
            // If running from Contents/MacOS/LiteWallpaper -> Contents/Helpers/LiteWallpaperRuntime
            if let Some(contents) = dir.parent() {
                let helper = contents.join("Helpers").join(name);
                if helper.is_file() {
                    return Some(helper);
                }
                let macos_bin = contents.join("MacOS").join(name);
                if macos_bin.is_file() {
                    return Some(macos_bin);
                }
            }
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
