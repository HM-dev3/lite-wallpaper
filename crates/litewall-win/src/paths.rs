use crate::error::{hr, require, win32_error};
use crate::handles::OwnedHandle;
use crate::strings::{eq_ignore_case, to_utf8_lossy, to_wide};
use litewall_core::{Config, Error, Result};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows::Win32::Foundation::{HANDLE, MAX_PATH};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetFinalPathNameByHandleW, CREATE_NEW, FILE_ATTRIBUTE_TEMPORARY,
    FILE_FLAG_DELETE_ON_CLOSE,
};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_CREATE};

static DATA_DIRECTORY: OnceLock<std::result::Result<PathBuf, String>> = OnceLock::new();

fn init_data_directory() -> Result<PathBuf> {
    // An unrelated MSIX host can redirect AppData writes into its private cache.
    // Logon is unpackaged and cannot see that restore state. This application
    // must never create a second, silently virtualized state store.
    let mut length = 0u32;
    let package = unsafe {
        windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName(&mut length, None)
    };
    const APPMODEL_ERROR_NO_PACKAGE: u32 = 15700;
    if package.0 != APPMODEL_ERROR_NO_PACKAGE {
        return Err(Error::new(
            "Launch installed Lite Wallpaper from Windows outside another app package",
        ));
    }
    let mut buffer = vec![0u16; 32768];
    let name = to_wide("LOCALAPPDATA");
    let size = unsafe {
        windows::Win32::System::Environment::GetEnvironmentVariableW(
            windows::core::PCWSTR(name.as_ptr()),
            Some(&mut buffer),
        )
    };
    require(size != 0 && size < buffer.len() as u32, "LOCALAPPDATA")?;
    buffer.truncate(size as usize);
    let local = PathBuf::from(String::from_utf16_lossy(&buffer));
    let result = local.join("LiteWallpaper");
    std::fs::create_dir_all(&result)
        .map_err(|_| win32_error("Restore directory", crate::error::last_error()))?;
    // Directories can resolve normally while new files are redirected. A
    // bounded, delete-on-close probe verifies where restore writes would land.
    let probe = result.join(format!(".restore-store-check-{}", unsafe {
        windows::Win32::System::Threading::GetCurrentProcessId()
    }));
    let wide_probe = to_wide(&probe.to_string_lossy());
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const DELETE_ACCESS: u32 = 0x10000;
    const GENERIC_WRITE_ACCESS: u32 = 0x4000_0000;
    let probe_handle = hr(
        unsafe {
            CreateFileW(
                windows::core::PCWSTR(wide_probe.as_ptr()),
                FILE_READ_ATTRIBUTES | DELETE_ACCESS | GENERIC_WRITE_ACCESS,
                windows::Win32::Storage::FileSystem::FILE_SHARE_READ
                    | windows::Win32::Storage::FileSystem::FILE_SHARE_WRITE
                    | windows::Win32::Storage::FileSystem::FILE_SHARE_DELETE,
                None,
                CREATE_NEW,
                FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE,
                None,
            )
        },
        "Restore directory identity",
    )?;
    let probe_handle =
        OwnedHandle::new(probe_handle).ok_or_else(|| Error::new("Restore directory identity"))?;
    let mut final_path = vec![0u16; 32768];
    let final_size = unsafe {
        GetFinalPathNameByHandleW(
            probe_handle.get(),
            &mut final_path,
            windows::Win32::Storage::FileSystem::GETFINALPATHNAMEBYHANDLE_FLAGS(
                windows::Win32::Storage::FileSystem::FILE_NAME_NORMALIZED.0
                    | windows::Win32::Storage::FileSystem::VOLUME_NAME_DOS.0,
            ),
        )
    };
    require(
        final_size != 0 && (final_size as usize) < final_path.len(),
        "Resolved restore directory",
    )?;
    final_path.truncate(final_size as usize);
    let mut actual = to_utf8_lossy(&final_path);
    if let Some(stripped) = actual.strip_prefix(r"\\?\") {
        actual = stripped.to_string();
    }
    let expected =
        std::path::absolute(&probe).map_err(|_| Error::new("Resolved restore directory"))?;
    if !eq_ignore_case(&actual, &expected.to_string_lossy()) {
        return Err(Error::new(
            "Restore directory is redirected; launch Lite Wallpaper from Windows File Explorer",
        ));
    }
    // Migrate a valid legacy selection once; leave all historical data intact.
    let legacy = local.join("QuietWall").join("config.json");
    let config = result.join("config.json");
    if !config.is_file() && legacy.is_file() {
        let migrated = crate::fileio::read_json(&legacy, crate::fileio::MESSAGE_LIMIT)
            .and_then(|value| Config::parse(&value))
            .and_then(|value| crate::fileio::write_json(&config, &value.json()));
        let _ = migrated;
    }
    Ok(result)
}

pub fn data_directory() -> Result<PathBuf> {
    let cached =
        DATA_DIRECTORY.get_or_init(|| init_data_directory().map_err(|error| error.to_string()));
    match cached {
        Ok(path) => Ok(path.clone()),
        Err(error) => Err(Error::new(error.clone())),
    }
}

pub fn legacy_poster_directory() -> Option<PathBuf> {
    known_folder_pictures()
        .ok()
        .map(|path| path.join("LiteWallpaper"))
}

pub fn poster_directory() -> Result<PathBuf> {
    match data_directory() {
        Ok(path) => Ok(path.join("posters")),
        Err(_) => known_folder_pictures().map(|path| path.join("LiteWallpaper")),
    }
}

fn known_folder_pictures() -> Result<PathBuf> {
    let raw = hr(
        unsafe { SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_CREATE, None) },
        "Pictures folder",
    )?;
    let path = if raw.0.is_null() {
        PathBuf::new()
    } else {
        let mut length = 0usize;
        while unsafe { *raw.0.add(length) } != 0 {
            length += 1;
        }
        let slice = unsafe { std::slice::from_raw_parts(raw.0, length) };
        PathBuf::from(String::from_utf16_lossy(slice))
    };
    unsafe {
        windows::Win32::System::Com::CoTaskMemFree(Some(raw.0 as *const _));
    }
    Ok(path)
}

pub fn final_path(path: &Path) -> Result<String> {
    let wide = to_wide(&path.to_string_lossy());
    let handle = hr(
        unsafe {
            CreateFileW(
                windows::core::PCWSTR(wide.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES.0,
                windows::Win32::Storage::FileSystem::FILE_SHARE_READ
                    | windows::Win32::Storage::FileSystem::FILE_SHARE_WRITE
                    | windows::Win32::Storage::FileSystem::FILE_SHARE_DELETE,
                None,
                windows::Win32::Storage::FileSystem::OPEN_EXISTING,
                windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
                None,
            )
        },
        "open final path",
    )?;
    let handle = OwnedHandle::new(handle).ok_or_else(|| Error::new("open final path"))?;
    let mut buffer = vec![0u16; 32768];
    let length = unsafe {
        GetFinalPathNameByHandleW(
            handle.get(),
            &mut buffer,
            windows::Win32::Storage::FileSystem::GETFINALPATHNAMEBYHANDLE_FLAGS(
                windows::Win32::Storage::FileSystem::FILE_NAME_NORMALIZED.0
                    | windows::Win32::Storage::FileSystem::VOLUME_NAME_DOS.0,
            ),
        )
    };
    if length == 0 || length as usize >= buffer.len() {
        return Err(Error::new("Resolved restore directory"));
    }
    buffer.truncate(length as usize);
    Ok(to_utf8_lossy(&buffer))
}

pub fn executable() -> Result<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let length = unsafe { GetModuleFileNameW(None, &mut buffer) };
    require(
        length != 0 && (length as usize) < buffer.len(),
        "Runtime location",
    )?;
    buffer.truncate(length as usize);
    Ok(PathBuf::from(String::from_utf16_lossy(&buffer)))
}

pub fn sibling_runtime() -> Result<PathBuf> {
    let exe = executable()?;
    let dir = exe
        .parent()
        .ok_or_else(|| Error::new("Runtime directory missing"))?;
    for name in ["LiteWallpaper.Runtime.exe", "LiteWallpaperRuntime.exe"] {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(Error::new("Runtime executable missing"))
}

pub fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).map_err(|error| Error::new(format!("absolute path: {error}")))
}

pub fn quote(value: &str) -> String {
    let mut result = String::from("\"");
    let mut slashes = 0usize;
    for c in value.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        if c == '"' {
            result.push_str(&"\\".repeat(slashes * 2 + 1));
        } else {
            result.push_str(&"\\".repeat(slashes));
        }
        slashes = 0;
        result.push(c);
    }
    result.push_str(&"\\".repeat(slashes * 2));
    result.push('"');
    result
}

pub fn is_regular_file(path: &Path) -> bool {
    path.is_file()
}

pub fn exists(path: &Path) -> bool {
    path.exists()
}

pub fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn remove(path: &Path) -> bool {
    std::fs::remove_file(path).is_ok()
}

pub fn known_path_from_utf16(value: &[u16]) -> String {
    to_utf8_lossy(value)
}

pub fn max_path() -> usize {
    MAX_PATH as usize
}

pub fn invalid_handle(handle: HANDLE) -> bool {
    handle.0.is_null() || handle.0 as isize == -1
}
