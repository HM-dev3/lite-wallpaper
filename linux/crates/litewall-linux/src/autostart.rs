//! Native XDG KDE autostart integration (`~/.config/autostart/com.hasib.LiteWallpaper.desktop`).
//! Uses `X-KDE-autostart-phase=1` so the wallpaper engine restores early at desktop login.

use crate::{fileio, paths};
use litewall_core::{Error, Result};
use std::fs;
use std::path::Path;

pub fn build_autostart_desktop_entry(runtime_bin: &Path) -> String {
    let exec = if runtime_bin.to_string_lossy().contains(' ') {
        format!("\"{}\" --autostart", runtime_bin.display())
    } else {
        format!("{} --autostart", runtime_bin.display())
    };
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Lite Wallpaper Runtime\n\
         Comment=Native live wallpaper engine for KDE Plasma\n\
         Exec={exec}\n\
         Icon=com.hasib.LiteWallpaper\n\
         Terminal=false\n\
         Categories=Utility;KDE;\n\
         X-KDE-autostart-phase=1\n\
         X-KDE-StartupNotify=false\n\
         OnlyShowIn=KDE;\n"
    )
}

pub fn is_autostart_enabled_at(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(contents) = fs::read_to_string(path) else {
        return false;
    };
    !contents.lines().any(|l| l.trim().eq_ignore_ascii_case("Hidden=true"))
}

pub fn is_autostart_enabled() -> bool {
    paths::autostart_file()
        .map(|p| is_autostart_enabled_at(&p))
        .unwrap_or(false)
}

pub fn set_autostart_enabled_at(path: &Path, enabled: bool, runtime_bin: &Path) -> Result<()> {
    if !enabled {
        if path.exists() {
            fs::remove_file(path)
                .map_err(|e| Error::new(format!("Remove autostart {}: {e}", path.display())))?;
        }
        return Ok(());
    }
    if !runtime_bin.is_file() {
        return Err(Error::new("Runtime executable is missing"));
    }
    let body = build_autostart_desktop_entry(runtime_bin);
    fileio::write_text_atomic(path, &body, 0o644)
}

pub fn set_autostart_enabled(enabled: bool, runtime_bin: &Path) -> Result<()> {
    set_autostart_enabled_at(&paths::autostart_file()?, enabled, runtime_bin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostart_entry_lifecycle_works_cleanly() {
        let dir = std::env::temp_dir().join(format!("lw-autostart-test-{}", std::process::id()));
        fileio::ensure_private_dir(&dir).unwrap();
        let fake_bin = dir.join("litewallpaper-runtime");
        fs::write(&fake_bin, b"#!/bin/sh\n").unwrap();
        let desktop = dir.join("autostart.desktop");

        assert!(!is_autostart_enabled_at(&desktop));
        set_autostart_enabled_at(&desktop, true, &fake_bin).unwrap();
        assert!(is_autostart_enabled_at(&desktop));
        let text = fs::read_to_string(&desktop).unwrap();
        assert!(text.contains("--autostart"));
        assert!(text.contains("X-KDE-autostart-phase=1"));

        set_autostart_enabled_at(&desktop, false, &fake_bin).unwrap();
        assert!(!is_autostart_enabled_at(&desktop));
        let _ = fs::remove_dir_all(&dir);
    }
}
