//! XDG Base Directory paths and persistent boot-fast-path files.

use litewall_core::{Error, Result};
use std::path::{Path, PathBuf};

const APP_DIR: &str = "lite-wallpaper";
pub const DESKTOP_ID: &str = "com.hasib.LiteWallpaper.desktop";

pub fn config_dir() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs_next::config_dir)
        .ok_or_else(|| Error::new("Could not resolve XDG_CONFIG_HOME"))?;
    Ok(base.join(APP_DIR))
}

pub fn data_dir() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs_next::data_local_dir)
        .ok_or_else(|| Error::new("Could not resolve XDG_DATA_HOME"))?;
    Ok(base.join(APP_DIR))
}

pub fn cache_dir() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs_next::cache_dir)
        .ok_or_else(|| Error::new("Could not resolve XDG_CACHE_HOME"))?;
    Ok(base.join(APP_DIR))
}

pub fn runtime_dir() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let uid = unsafe { libc::getuid() };
            std::env::temp_dir().join(format!("lite-wallpaper-uid-{uid}"))
        });
    Ok(base.join(APP_DIR))
}

pub fn socket_path() -> Result<PathBuf> {
    Ok(runtime_dir()?.join("control.sock"))
}

pub fn runtime_lock_path() -> Result<PathBuf> {
    Ok(runtime_dir()?.join("runtime.lock"))
}

/// Volatile live state file in `$XDG_RUNTIME_DIR/lite-wallpaper/wallpaper-state.json`
/// watched via kernel `inotify` by the Plasma QML plugin and standalone player.
pub fn state_file() -> Result<PathBuf> {
    Ok(runtime_dir()?.join("wallpaper-state.json"))
}

/// Persistent copy of last active playback state in `$XDG_CONFIG_HOME/lite-wallpaper/last-state.json`
/// so Plasma QML can start decoding immediately on reboot before D-Bus/runtime finish startup.
pub fn boot_state_file() -> Result<PathBuf> {
    Ok(config_dir()?.join("last-state.json"))
}

pub fn config_file() -> Result<PathBuf> {
    Ok(config_dir()?.join("config.json"))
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

pub fn autostart_file() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs_next::config_dir)
        .ok_or_else(|| Error::new("Could not resolve autostart directory"))?;
    Ok(base.join("autostart").join(DESKTOP_ID))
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

pub fn current_executable() -> Result<PathBuf> {
    std::env::current_exe().map_err(|e| Error::new(format!("Current executable: {e}")))
}

pub fn find_sibling_binary(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_paths_respect_env_overrides() {
        let old = std::env::var_os("XDG_CONFIG_HOME");
        std::env::set_var("XDG_CONFIG_HOME", "/tmp/litewall-test-cfg");
        let cfg = config_dir().unwrap();
        assert_eq!(cfg, PathBuf::from("/tmp/litewall-test-cfg/lite-wallpaper"));
        assert_eq!(
            boot_state_file().unwrap(),
            PathBuf::from("/tmp/litewall-test-cfg/lite-wallpaper/last-state.json")
        );
        assert_eq!(
            autostart_file().unwrap(),
            PathBuf::from("/tmp/litewall-test-cfg/autostart/com.hasib.LiteWallpaper.desktop")
        );
        match old {
            Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
            None => std::env::remove_var("XDG_CONFIG_HOME"),
        }
    }
}
