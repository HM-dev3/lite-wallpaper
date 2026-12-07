//! Atomic POSIX JSON and binary file I/O with strict 0700/0600 permissions.

use litewall_core::{Error, Json, Result};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::UNIX_EPOCH;

pub const MESSAGE_LIMIT: usize = litewall_core::config::MESSAGE_LIMIT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFacts {
    pub size: u64,
    pub modified: u64,
}

pub fn ensure_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).map_err(|e| Error::new(format!("Create directory {}: {e}", dir.display())))?;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    Ok(())
}

pub fn create_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| Error::new(format!("Create parent {}: {e}", parent.display())))?;
        }
    }
    Ok(())
}

pub fn file_facts(path: &Path) -> Result<FileFacts> {
    let meta =
        fs::metadata(path).map_err(|e| Error::new(format!("Stat {}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(Error::new("Expected a regular local file"));
    }
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(FileFacts {
        size: meta.len(),
        modified,
    })
}

pub fn read_json(path: &Path, limit: usize) -> Result<Json> {
    let meta =
        fs::metadata(path).map_err(|e| Error::new(format!("Open {}: {e}", path.display())))?;
    if meta.len() > limit as u64 {
        return Err(Error::new("JSON metadata exceeds size limit"));
    }
    let file =
        File::open(path).map_err(|e| Error::new(format!("Open {}: {e}", path.display())))?;
    let mut buf = String::with_capacity(meta.len() as usize);
    file.take(limit as u64 + 1)
        .read_to_string(&mut buf)
        .map_err(|e| Error::new(format!("Read {}: {e}", path.display())))?;
    if buf.len() > limit {
        return Err(Error::new("JSON metadata exceeds size limit"));
    }
    Ok(Json::parse(&buf)?)
}

pub fn write_bytes_atomic(path: &Path, data: &[u8], mode: u32) -> Result<()> {
    create_parent(path)?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let pid = std::process::id();
    let tmp = parent.join(format!(".{stem}.tmp.{pid}"));
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(mode)
            .open(&tmp)
            .map_err(|e| Error::new(format!("Write temp {}: {e}", tmp.display())))?;
        f.write_all(data)
            .map_err(|e| Error::new(format!("Write {}: {e}", tmp.display())))?;
        let _ = f.sync_all();
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        Error::new(format!("Replace {}: {e}", path.display()))
    })
}

pub fn write_json(path: &Path, value: &Json) -> Result<()> {
    write_bytes_atomic(path, value.dump().as_bytes(), 0o600)
}

pub fn write_text_atomic(path: &Path, content: &str, mode: u32) -> Result<()> {
    write_bytes_atomic(path, content.as_bytes(), mode)
}

pub fn copy_file(source: &Path, target: &Path) -> Result<()> {
    create_parent(target)?;
    let data =
        fs::read(source).map_err(|e| Error::new(format!("Read {}: {e}", source.display())))?;
    write_bytes_atomic(target, &data, 0o644)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_json_roundtrip_and_size_bound() {
        let dir = std::env::temp_dir().join(format!("lw-fileio-test-{}", std::process::id()));
        ensure_private_dir(&dir).unwrap();
        let file = dir.join("test.json");
        let mut obj = Json::object();
        obj.set("hello", "kde").set("n", 42);
        write_json(&file, &obj).unwrap();
        let read_back = read_json(&file, 4096).unwrap();
        assert_eq!(read_back.str_field("hello"), Some("kde"));
        assert_eq!(read_back.num_field("n"), Some(42.0));
        assert!(read_json(&file, 4).is_err());
        let facts = file_facts(&file).unwrap();
        assert!(facts.size > 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
