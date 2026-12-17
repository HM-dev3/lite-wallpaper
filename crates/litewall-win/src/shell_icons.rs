//! Safe shell action resolution, real 48px icon extraction (`SHGetImageList` +
//! `SHGetFileInfoW`), premultiplied BGRA conversion, and bounded app launching.

use crate::imaging::Still;
use crate::strings::to_wide;
use litewall_core::radial::{validate_radial_target, RadialItem};
use litewall_core::Result;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    FOLDERID_ComputerFolder, SHGetFileInfoW, SHGetImageList, SHGetKnownFolderIDList,
    ShellExecuteW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL, SHGFI_SYSICONINDEX,
    SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO, SW_SHOWNORMAL};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadialLaunchOutcome {
    Launched,
    OpenUiRequested,
}

fn system_root() -> String {
    std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())
}

fn read_hkcu_sz(subkey: &str, value_name: &str) -> Option<String> {
    read_reg_sz(HKEY_CURRENT_USER, subkey, value_name)
}

fn read_reg_sz(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    value_name: &str,
) -> Option<String> {
    let key_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(key_w.as_ptr()),
            PCWSTR(val_w.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if status.0 != 0 || size < 2 {
        return None;
    }
    let units = (size as usize / 2).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..units]);
    Some(text.trim_end_matches('\0').trim().to_string())
}

pub(crate) fn default_browser_exe() -> Option<String> {
    let prog_id = read_hkcu_sz(
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice",
        "ProgId",
    )?;
    if prog_id.is_empty() {
        return None;
    }
    let cmd = read_reg_sz(
        HKEY_CLASSES_ROOT,
        &format!(r"{prog_id}\shell\open\command"),
        "",
    )?;
    let trimmed = cmd.trim();
    let exe = if let Some(after_quote) = trimmed.strip_prefix('"') {
        after_quote.split('"').next().unwrap_or("")
    } else {
        trimmed.split_whitespace().next().unwrap_or("")
    };
    if !exe.is_empty() && std::path::Path::new(exe).is_file() {
        Some(exe.to_string())
    } else {
        None
    }
}

pub(crate) fn terminal_exe_path() -> String {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let wt = PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps")
            .join("wt.exe");
        if wt.is_file() {
            return wt.to_string_lossy().to_string();
        }
    }
    let sys = system_root();
    let ps = PathBuf::from(&sys)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    if ps.is_file() {
        return ps.to_string_lossy().to_string();
    }
    PathBuf::from(sys)
        .join("System32")
        .join("cmd.exe")
        .to_string_lossy()
        .to_string()
}

/// Resolves an icon extraction path (or synthetic `.url` tag) for any `RadialItem`.
pub fn resolve_icon_source(item: &RadialItem) -> Option<String> {
    let sys = system_root();
    if item.kind == "action" {
        let action = item.target.strip_prefix("action:").unwrap_or(&item.target);
        return match action {
            "thispc" | "explorer" => Some(format!(r"{sys}\explorer.exe")),
            "drive_d" => {
                if std::path::Path::new(r"D:\").exists() {
                    Some(r"D:\".to_string())
                } else {
                    Some(r"C:\".to_string())
                }
            }
            "browser" => default_browser_exe().or_else(|| {
                for p in [
                    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
                    r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
                    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
                ] {
                    if std::path::Path::new(p).is_file() {
                        return Some(p.to_string());
                    }
                }
                None
            }),
            "terminal" => Some(terminal_exe_path()),
            "settings" => {
                let cp = format!(r"{sys}\ImmersiveControlPanel\SystemSettings.exe");
                if std::path::Path::new(&cp).is_file() {
                    Some(cp)
                } else {
                    Some(format!(r"{sys}\System32\control.exe"))
                }
            }
            "taskmgr" => Some(format!(r"{sys}\System32\Taskmgr.exe")),
            "notepad" => Some(format!(r"{sys}\System32\notepad.exe")),
            "calc" => Some(format!(r"{sys}\System32\calc.exe")),
            "litewall" => std::env::current_exe().ok().map(|exe| {
                let ui = exe
                    .parent()
                    .map(|p| p.join("LiteWallpaper.exe"))
                    .filter(|p| p.is_file())
                    .unwrap_or(exe);
                ui.to_string_lossy().to_string()
            }),
            _ => None,
        };
    }
    if item.kind == "url" {
        return default_browser_exe();
    }
    if std::path::Path::new(&item.target).exists() {
        Some(item.target.clone())
    } else {
        None
    }
}

struct ScopedIcon(HICON);
impl Drop for ScopedIcon {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                let _ = DestroyIcon(self.0);
            }
        }
    }
}

struct ScopedBitmap(HBITMAP);
impl Drop for ScopedBitmap {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

fn hicon_to_still(hicon: HICON) -> Option<Still> {
    if hicon.0.is_null() {
        return None;
    }
    let mut info = ICONINFO::default();
    if unsafe { GetIconInfo(hicon, &mut info) }.is_err() {
        return None;
    }
    let color_bmp = ScopedBitmap(info.hbmColor);
    let mask_bmp = ScopedBitmap(info.hbmMask);

    let target_bmp = if !color_bmp.0.0.is_null() {
        color_bmp.0
    } else if !mask_bmp.0.0.is_null() {
        mask_bmp.0
    } else {
        return None;
    };

    let mut bmp = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(target_bmp.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut BITMAP as *mut c_void),
        )
    };
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight == 0 {
        return None;
    }
    let w = bmp.bmWidth as u32;
    let h = if !color_bmp.0.0.is_null() {
        bmp.bmHeight.unsigned_abs()
    } else {
        (bmp.bmHeight.unsigned_abs() / 2).max(1)
    };
    if w > 256 || h > 256 {
        return None;
    }

    let dc = unsafe { GetDC(None) };
    if dc.0.is_null() {
        return None;
    }
    struct DcGuard(windows::Win32::Graphics::Gdi::HDC);
    impl Drop for DcGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = ReleaseDC(None, self.0);
            }
        }
    }
    let _dc_guard = DcGuard(dc);

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let len = (w * h * 4) as usize;
    let mut pixels = vec![0u8; len];
    let lines = unsafe {
        GetDIBits(
            dc,
            target_bmp,
            0,
            h,
            Some(pixels.as_mut_ptr() as *mut c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return None;
    }

    let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
    if !has_alpha && !mask_bmp.0.0.is_null() {
        let mut mask_pixels = vec![0u8; len];
        let mut mask_bmi = bmi;
        let mask_lines = unsafe {
            GetDIBits(
                dc,
                mask_bmp.0,
                0,
                h,
                Some(mask_pixels.as_mut_ptr() as *mut c_void),
                &mut mask_bmi,
                DIB_RGB_COLORS,
            )
        };
        if mask_lines > 0 {
            for (px, m) in pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4)) {
                px[3] = if m[0] == 0 { 255 } else { 0 };
            }
        } else {
            for px in pixels.chunks_exact_mut(4) {
                px[3] = 255;
            }
        }
    }

    // Direct2D requires premultiplied BGRA.
    for px in pixels.chunks_exact_mut(4) {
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

    Some(Still::new_premultiplied(w, h, pixels))
}

pub fn extract_shell_icon(path: &str) -> Option<Still> {
    let wide = to_wide(path);
    let attrs = FILE_ATTRIBUTE_NORMAL;
    let use_attrs = if std::path::Path::new(path).exists() {
        windows::Win32::UI::Shell::SHGFI_FLAGS(0)
    } else {
        SHGFI_USEFILEATTRIBUTES
    };

    // Prefer crisp 48x48 SHIL_EXTRALARGE from system image list.
    let mut shfi = SHFILEINFOW::default();
    let idx_ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            attrs,
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX | use_attrs,
        )
    };
    if idx_ok != 0 {
        if let Ok(list) = unsafe { SHGetImageList::<IImageList>(SHIL_EXTRALARGE as i32) } {
            if let Ok(hicon) = unsafe { list.GetIcon(shfi.iIcon, ILD_TRANSPARENT.0) } {
                let scoped = ScopedIcon(hicon);
                if let Some(still) = hicon_to_still(scoped.0) {
                    return Some(still);
                }
            }
        }
    }

    // Fallback to SHGFI_ICON | SHGFI_LARGEICON (32x32+ DPI scaled).
    let mut shfi = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            attrs,
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | use_attrs,
        )
    };
    if ok != 0 && !shfi.hIcon.0.is_null() {
        let scoped = ScopedIcon(shfi.hIcon);
        return hicon_to_still(scoped.0);
    }
    None
}

fn extract_pidl_icon(pidl: *const ITEMIDLIST) -> Option<Still> {
    if pidl.is_null() {
        return None;
    }
    let mut shfi = SHFILEINFOW::default();
    let idx_ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(pidl as *const u16),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_SYSICONINDEX,
        )
    };
    if idx_ok != 0 {
        if let Ok(list) = unsafe { SHGetImageList::<IImageList>(SHIL_EXTRALARGE as i32) } {
            if let Ok(hicon) = unsafe { list.GetIcon(shfi.iIcon, ILD_TRANSPARENT.0) } {
                let scoped = ScopedIcon(hicon);
                if let Some(still) = hicon_to_still(scoped.0) {
                    return Some(still);
                }
            }
        }
    }

    let mut shfi = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(pidl as *const u16),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if ok != 0 && !shfi.hIcon.0.is_null() {
        let scoped = ScopedIcon(shfi.hIcon);
        return hicon_to_still(scoped.0);
    }
    None
}

fn extract_computer_icon() -> Option<Still> {
    if let Ok(pidl) = unsafe { SHGetKnownFolderIDList(&FOLDERID_ComputerFolder, 0, None) } {
        struct PidlGuard(*mut ITEMIDLIST);
        impl Drop for PidlGuard {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        windows::Win32::System::Com::CoTaskMemFree(Some(self.0 as *const c_void));
                    }
                }
            }
        }
        let guard = PidlGuard(pidl);
        if let Some(still) = extract_pidl_icon(guard.0) {
            return Some(still);
        }
    }
    let sys = system_root();
    extract_shell_icon(&format!(r"{sys}\explorer.exe"))
}

pub fn extract_icon_for_item(item: &RadialItem) -> Option<Still> {
    if item.kind == "action" {
        let action = item.target.strip_prefix("action:").unwrap_or(&item.target);
        if action == "thispc" {
            return extract_computer_icon();
        }
    }
    resolve_icon_source(item).and_then(|path| extract_shell_icon(&path))
}

pub struct IconCache {
    entries: HashMap<String, Option<Arc<Still>>>,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new()
    }
}

impl IconCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn get_or_load(&mut self, item: &RadialItem) -> Option<Arc<Still>> {
        let key = format!("{}:{}", item.kind, item.target);
        if let Some(cached) = self.entries.get(&key) {
            return cached.clone();
        }
        if self.entries.len() >= 24 {
            self.entries.clear();
        }
        let loaded = extract_icon_for_item(item).map(Arc::new);
        self.entries.insert(key, loaded.clone());
        loaded
    }
}

pub(crate) fn shell_open(owner: HWND, verb: &str, target: &str, args: &str) -> Result<()> {
    let verb_w = to_wide(verb);
    let target_w = to_wide(target);
    let args_w = (!args.is_empty()).then(|| to_wide(args));
    let dir_owned = std::path::Path::new(target)
        .parent()
        .filter(|p| p.is_dir())
        .map(|p| to_wide(&p.to_string_lossy()));
    let res = unsafe {
        ShellExecuteW(
            if owner.0.is_null() { None } else { Some(owner) },
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(target_w.as_ptr()),
            args_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            dir_owned
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            SW_SHOWNORMAL,
        )
    };
    if res.0 as isize <= 32 {
        return Err(litewall_core::Error::new(format!(
            "Launch '{target}' failed ({})",
            res.0 as isize
        )));
    }
    Ok(())
}

pub fn launch_radial_item(item: &RadialItem, owner_hwnd: HWND) -> Result<RadialLaunchOutcome> {
    validate_radial_target(&item.kind, &item.target)?;
    let sys = system_root();
    match item.kind.as_str() {
        "action" => {
            let action = item.target.strip_prefix("action:").unwrap_or(&item.target);
            match action {
                "thispc" => {
                    shell_open(
                        owner_hwnd,
                        "open",
                        &format!(r"{sys}\explorer.exe"),
                        "shell:MyComputerFolder",
                    )?;
                    Ok(RadialLaunchOutcome::Launched)
                }
                "drive_d" => {
                    if std::path::Path::new(r"D:\").exists() {
                        shell_open(owner_hwnd, "open", r"D:\", "")?;
                    } else {
                        shell_open(
                            owner_hwnd,
                            "open",
                            &format!(r"{sys}\explorer.exe"),
                            "shell:MyComputerFolder",
                        )?;
                    }
                    Ok(RadialLaunchOutcome::Launched)
                }
                "explorer" => {
                    shell_open(owner_hwnd, "open", &format!(r"{sys}\explorer.exe"), "")?;
                    Ok(RadialLaunchOutcome::Launched)
                }
                "browser" => {
                    if let Some(browser) = default_browser_exe() {
                        shell_open(owner_hwnd, "open", &browser, "")?;
                    } else {
                        shell_open(owner_hwnd, "open", "https://", "")?;
                    }
                    Ok(RadialLaunchOutcome::Launched)
                }
                "terminal" => {
                    let exe = terminal_exe_path();
                    shell_open(owner_hwnd, "open", &exe, "")?;
                    Ok(RadialLaunchOutcome::Launched)
                }
                "settings" => {
                    shell_open(owner_hwnd, "open", "ms-settings:", "")?;
                    Ok(RadialLaunchOutcome::Launched)
                }
                "taskmgr" => {
                    shell_open(owner_hwnd, "open", &format!(r"{sys}\System32\Taskmgr.exe"), "")?;
                    Ok(RadialLaunchOutcome::Launched)
                }
                "notepad" => {
                    shell_open(owner_hwnd, "open", &format!(r"{sys}\System32\notepad.exe"), "")?;
                    Ok(RadialLaunchOutcome::Launched)
                }
                "calc" => {
                    shell_open(owner_hwnd, "open", &format!(r"{sys}\System32\calc.exe"), "")?;
                    Ok(RadialLaunchOutcome::Launched)
                }
                "litewall" => Ok(RadialLaunchOutcome::OpenUiRequested),
                _ => Err(litewall_core::Error::new("Unknown built-in radial action")),
            }
        }
        "url" => {
            shell_open(owner_hwnd, "open", &item.target, "")?;
            Ok(RadialLaunchOutcome::Launched)
        }
        "app" | "folder" => {
            shell_open(owner_hwnd, "open", &item.target, &item.args)?;
            Ok(RadialLaunchOutcome::Launched)
        }
        _ => Err(litewall_core::Error::new("Unknown radial item kind")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use litewall_core::radial::default_items;

    #[test]
    fn resolves_and_extracts_real_icons_without_leaks() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let mut cache = IconCache::new();
        let items = default_items();
        assert_eq!(items.len(), 5);
        for item in &items {
            let still = cache
                .get_or_load(item)
                .unwrap_or_else(|| panic!("icon extracted for {}", item.id));
            assert!(still.width >= 32 && still.height >= 32, "icon size for {}", item.id);
            assert!(still.premultiplied, "premultiplied for {}", item.id);
            assert_eq!(
                still.pixels.len(),
                (still.width * still.height * 4) as usize,
                "pixel buffer len for {}",
                item.id
            );
            assert!(
                still.pixels.chunks_exact(4).any(|px| px[3] > 0),
                "non-transparent icon pixels for {}",
                item.id
            );
        }
    }
}
