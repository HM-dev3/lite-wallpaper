use litewall_core::{Error, Json, Result};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::UNIX_EPOCH;

pub const MESSAGE_LIMIT: usize = litewall_core::config::MESSAGE_LIMIT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFacts {
    pub size: u64,
    pub modified: u64,
}

pub fn ensure_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)
        .map_err(|e| Error::new(format!("Create directory {}: {e}", dir.display())))?;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    Ok(())
}

pub fn file_facts(path: &Path) -> Result<FileFacts> {
    let meta = fs::metadata(path)
        .map_err(|e| Error::new(format!("Stat {}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(Error::new(format!("Not a regular file: {}", path.display())));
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

pub fn read_text(path: &Path, limit: usize) -> Result<String> {
    let mut file = File::open(path)
        .map_err(|e| Error::new(format!("Open {}: {e}", path.display())))?;
    let mut buf = Vec::new();
    std::io::Read::by_ref(&mut file)
        .take((limit + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| Error::new(format!("Read {}: {e}", path.display())))?;
    if buf.len() > limit {
        return Err(Error::new(format!("File exceeds limit: {}", path.display())));
    }
    String::from_utf8(buf).map_err(|e| Error::new(format!("Invalid UTF-8 {}: {e}", path.display())))
}

pub fn read_json(path: &Path, limit: usize) -> Result<Json> {
    let raw = read_text(path, limit)?;
    Ok(Json::parse(&raw)?)
}

pub fn write_text_atomic(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)
        .map_err(|e| Error::new(format!("Write temp {}: {e}", tmp.display())))?;
    file.write_all(text.as_bytes())
        .map_err(|e| Error::new(format!("Write {}: {e}", tmp.display())))?;
    file.sync_all()
        .map_err(|e| Error::new(format!("Sync {}: {e}", tmp.display())))?;
    fs::rename(&tmp, path)
        .map_err(|e| Error::new(format!("Rename {}: {e}", path.display())))?;
    Ok(())
}

pub fn write_json(path: &Path, value: &Json) -> Result<()> {
    let mut text = value.dump();
    text.push('\n');
    write_text_atomic(path, &text)
}

pub fn copy_file(src: &Path, dst: &Path) -> Result<()> {
    if let Some(parent) = dst.parent() {
        ensure_private_dir(parent)?;
    }
    fs::copy(src, dst)
        .map_err(|e| Error::new(format!("Copy {} -> {}: {e}", src.display(), dst.display())))?;
    Ok(())
}
