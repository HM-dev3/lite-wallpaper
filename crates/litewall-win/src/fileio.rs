use crate::error::{error_win32, hr, require, win32_error};
use crate::handles::OwnedHandle;
use litewall_core::build;
use litewall_core::{Config, Error, Json, Result};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetFileInformationByHandle, MoveFileExW, BY_HANDLE_FILE_INFORMATION,
    FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};

pub const MESSAGE_LIMIT: usize = litewall_core::config::MESSAGE_LIMIT;

#[derive(Debug, Clone, Copy, Default)]
pub struct FileFacts {
    pub volume: u32,
    pub file_id: u64,
    pub size: u64,
    pub modified: u64,
}

pub fn file_facts(path: &Path) -> Result<FileFacts> {
    let wide = crate::strings::to_wide(&path.to_string_lossy());
    let handle = hr(
        unsafe {
            CreateFileW(
                windows::core::PCWSTR(wide.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        },
        "open file identity",
    )?;
    let handle = OwnedHandle::new(handle).ok_or_else(|| Error::new("file identity handle"))?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    hr(
        unsafe { GetFileInformationByHandle(handle.get(), &mut info) },
        "file identity",
    )?;
    Ok(FileFacts {
        volume: info.dwVolumeSerialNumber,
        file_id: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        size: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        modified: (u64::from(info.ftLastWriteTime.dwHighDateTime) << 32)
            | u64::from(info.ftLastWriteTime.dwLowDateTime),
    })
}

fn is_transient_read_error(err: &std::io::Error) -> bool {
    matches!(err.raw_os_error(), Some(5 | 32 | 33))
        || err.kind() == std::io::ErrorKind::PermissionDenied
}

pub fn read_json(path: &Path, maximum: usize) -> Result<Json> {
    require(maximum <= 8 * 1024 * 1024, "Metadata read bound")?;
    let mut last_err = None;
    for attempt in 0..6u32 {
        match File::open(path) {
            Ok(file) => {
                let mut buffer = Vec::with_capacity(maximum.min(64 * 1024) + 1);
                match file.take(maximum as u64 + 1).read_to_end(&mut buffer) {
                    Ok(_) => {
                        if buffer.len() > maximum {
                            return Err(Error::new("config size limit"));
                        }
                        let text = String::from_utf8(buffer)
                            .map_err(|_| Error::new("invalid config encoding"))?;
                        return Json::parse(&text).map_err(Error::new);
                    }
                    Err(err) => {
                        if is_transient_read_error(&err) && attempt < 5 {
                            last_err = Some(err);
                            std::thread::sleep(std::time::Duration::from_millis(15));
                            continue;
                        }
                        return Err(Error::new("cannot open config"));
                    }
                }
            }
            Err(err) => {
                if is_transient_read_error(&err) && attempt < 5 {
                    last_err = Some(err);
                    std::thread::sleep(std::time::Duration::from_millis(15));
                    continue;
                }
                return Err(Error::new("cannot open config"));
            }
        }
    }
    let _ = last_err;
    Err(Error::new("cannot open config"))
}

pub fn write_json(path: &Path, value: &Json) -> Result<()> {
    write_json_impl(path, value, true)
}

/// Atomic temp-file rename without `FlushFileBuffers` / `MOVEFILE_WRITE_THROUGH`,
/// suitable for ephemeral status snapshots and caches (`last-status.json`, `widget-cache.json`).
pub fn write_json_relaxed(path: &Path, value: &Json) -> Result<()> {
    write_json_impl(path, value, false)
}

fn write_json_impl(path: &Path, value: &Json, durable: bool) -> Result<()> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
    let mut pending = path.as_os_str().to_owned();
    pending.push(format!(".{pid}.{tid}.{sequence}.pending"));
    let pending = PathBuf::from(pending);
    struct Cleanup {
        path: PathBuf,
        armed: bool,
    }
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if self.armed {
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }
    let mut cleanup = Cleanup {
        path: pending.clone(),
        armed: true,
    };
    {
        let mut file = File::create(&pending).map_err(|_| Error::new("create config"))?;
        let mut text = value.dump();
        text.push('\n');
        file.write_all(text.as_bytes())
            .map_err(|_| Error::new("save config"))?;
        if durable {
            file.sync_all().map_err(|_| Error::new("save config"))?;
        }
    }
    let from = crate::strings::to_wide(&pending.to_string_lossy());
    let to = crate::strings::to_wide(&path.to_string_lossy());
    let move_flags = if durable {
        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH
    } else {
        MOVEFILE_REPLACE_EXISTING
    };
    let mut moved = false;
    for attempt in 0..6u32 {
        match unsafe {
            MoveFileExW(
                windows::core::PCWSTR(from.as_ptr()),
                windows::core::PCWSTR(to.as_ptr()),
                move_flags,
            )
        } {
            Ok(()) => {
                moved = true;
                break;
            }
            Err(error) => {
                let code = error_win32(&error);
                if !matches!(code, 32 | 5 | 33) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(
                    15 * u64::from(attempt + 1),
                ));
            }
        }
    }
    if !moved {
        return Err(win32_error("commit config", crate::error::last_error()));
    }
    cleanup.armed = false;
    Ok(())
}

pub fn file_exists(path: &Path) -> bool {
    path.is_file()
}

pub fn file_size(path: &Path) -> Result<u64> {
    std::fs::metadata(path)
        .map(|meta| meta.len())
        .map_err(|error| Error::new(format!("file size: {error}")))
}

/// Move a fully written pending file into place with retries for transient
/// sharing/access failures. WIC encoders can briefly hold a just-written file.
pub fn publish_file(pending: &Path, target: &Path) -> Result<()> {
    let from = crate::strings::to_wide(&pending.to_string_lossy());
    let to = crate::strings::to_wide(&target.to_string_lossy());
    for attempt in 0..5u32 {
        match unsafe {
            MoveFileExW(
                windows::core::PCWSTR(from.as_ptr()),
                windows::core::PCWSTR(to.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } {
            Ok(()) => return Ok(()),
            Err(error) => {
                let code = error_win32(&error);
                if !matches!(code, 32 | 5) {
                    return Err(win32_error("publish file", code));
                }
                std::thread::sleep(std::time::Duration::from_millis(20 << attempt));
            }
        }
    }
    Err(win32_error("publish file", crate::error::last_error()))
}

pub fn record_fatal_exit(reason: &str) {
    let result: Result<()> = (|| {
        let mut value = Json::object();
        value
            .set(
                "reason",
                if reason.is_empty() {
                    "unspecified terminal runtime failure"
                } else {
                    reason
                },
            )
            .set("pid", f64::from(unsafe { GetCurrentProcessId() }))
            .set("version", build::VERSION)
            .set("commit", build::COMMIT)
            .set("utc_filetime", crate::session::now_filetime().to_string());
        write_json(
            &crate::paths::data_directory()?.join("last-exit.json"),
            &value,
        )
    })();
    let _ = result;
}

fn fatal_exit_matches_current_build(value: &Json) -> bool {
    value.contains("reason") && value.get("commit").and_then(Json::as_str) == Some(build::COMMIT)
}

pub fn read_fatal_exit() -> Json {
    let Ok(directory) = crate::paths::data_directory() else {
        return Json::Null;
    };
    let path = directory.join("last-exit.json");
    if !path.is_file() {
        return Json::Null;
    }
    match read_json(&path, MESSAGE_LIMIT) {
        Ok(value) if fatal_exit_matches_current_build(&value) => value,
        Ok(_) => Json::Null,
        Err(_) => {
            let mut value = Json::object();
            value.set("reason", "unanchored runtime exit record");
            value
        }
    }
}

pub fn clear_fatal_exit() {
    if let Ok(directory) = crate::paths::data_directory() {
        let _ = std::fs::remove_file(directory.join("last-exit.json"));
    }
}

pub fn restore_store(directory: &Path) -> Json {
    let mut result = Json::object();
    let file = directory.join("config.json");
    match Config::parse(&read_json(&file, MESSAGE_LIMIT).unwrap_or(Json::Null)) {
        Ok(saved) => {
            result
                .set("active", saved.active)
                .set("type", saved.kind.clone())
                .set("assignment_count", saved.assignments.len() as f64)
                .set(
                    "first_rate_milli",
                    f64::from(
                        saved
                            .assignments
                            .first()
                            .map(|assignment| assignment.settings.rate_milli)
                            .unwrap_or(saved.settings.rate_milli),
                    ),
                );
        }
        Err(error) => {
            result.set("error", error.to_string());
        }
    }
    if let Ok(facts) = file_facts(&file) {
        result
            .set("volume", facts.volume.to_string())
            .set("file_id", facts.file_id.to_string())
            .set("written_utc_filetime", facts.modified.to_string());
        if let Ok(final_path) = crate::paths::final_path(&file) {
            result.set("final_path", final_path);
        }
    }
    result
}

pub fn create_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| Error::new(format!("create directory: {error}")))?;
    }
    Ok(())
}

pub fn copy_file(from: &Path, to: &Path) -> Result<()> {
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|error| Error::new(format!("copy file: {error}")))
}

pub fn remove_file(path: &Path) -> bool {
    std::fs::remove_file(path).is_ok()
}

pub fn is_directory(path: &Path) -> bool {
    path.is_dir()
}

/// Read a whole file with a bound.
pub fn read_bytes(path: &Path, maximum: usize) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(|error| Error::new(format!("open: {error}")))?;
    let mut buffer = Vec::new();
    file.take(maximum as u64 + 1)
        .read_to_end(&mut buffer)
        .map_err(|error| Error::new(format!("read: {error}")))?;
    if buffer.len() > maximum {
        return Err(Error::new("file size limit"));
    }
    Ok(buffer)
}

pub fn raw_handle_valid(handle: HANDLE) -> bool {
    let raw = handle.0 as isize;
    !handle.0.is_null() && raw != -1
}

#[cfg(test)]
mod tests {
    use super::fatal_exit_matches_current_build;
    use litewall_core::{build, Json};

    #[test]
    fn fatal_exit_from_another_build_is_ignored() {
        let mut value = Json::object();
        value
            .set("reason", "media owner shutdown timeout")
            .set("commit", "f7b2476fa6552687959351d8064ed84d0c54528a");
        assert!(!fatal_exit_matches_current_build(&value));
    }

    #[test]
    fn fatal_exit_from_the_current_build_is_reported() {
        let mut value = Json::object();
        value
            .set("reason", "terminal media failure")
            .set("commit", build::COMMIT);
        assert!(fatal_exit_matches_current_build(&value));
    }

    #[test]
    fn unanchored_fatal_exit_is_ignored() {
        let mut value = Json::object();
        value.set("reason", "unanchored runtime exit record");
        assert!(!fatal_exit_matches_current_build(&value));
    }

    #[test]
    fn read_json_supports_large_library_and_fast_fails_missing_file() {
        let dir = std::env::temp_dir().join(format!(
            "litewall-fileio-test-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let big = dir.join("big.json");
        let pad = "x".repeat(600 * 1024);
        std::fs::write(&big, format!(r#"{{"pad":"{pad}"}}"#)).unwrap();
        let parsed = super::read_json(&big, 2 * 1024 * 1024).expect("600KB JSON should parse");
        assert_eq!(parsed.str_field("pad").map(str::len), Some(600 * 1024));
        let _ = std::fs::remove_file(&big);

        let missing = dir.join("does-not-exist.json");
        let started = std::time::Instant::now();
        assert!(super::read_json(&missing, 64 * 1024).is_err());
        assert!(
            started.elapsed() < std::time::Duration::from_millis(80),
            "missing file should fail immediately without retry sleeps"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
