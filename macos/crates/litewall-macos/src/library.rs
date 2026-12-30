use crate::{fileio, paths};
use litewall_core::library_logic::relink_library_entries;
use litewall_core::optimizer::{deduplicate_optimized_entries, AssetEvidence};
use litewall_core::{Error, Json, Result};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const LIMIT: usize = 64;

pub struct Library {
    pub entries: Vec<Json>,
    pub last_used: String,
    pub directory: PathBuf,
}

impl Library {
    pub fn open() -> Result<Self> {
        let directory = paths::library_dir()?;
        fileio::ensure_private_dir(&directory)?;
        Ok(Self {
            entries: Vec::new(),
            last_used: String::new(),
            directory,
        })
    }

    pub fn load(&mut self) -> Result<()> {
        let file = self.directory.join("library.json");
        if !file.is_file() {
            return Ok(());
        }
        let parsed = (|| -> Result<()> {
            let value = fileio::read_json(&file, 512 * 1024)?;
            if value.num_field("schema") != Some(1.0) {
                return Err(Error::new("Library metadata"));
            }
            let items = value
                .get("items")
                .and_then(Json::as_array)
                .ok_or_else(|| Error::new("Library metadata"))?;
            if items.len() > LIMIT {
                return Err(Error::new("Library metadata"));
            }
            let mut entries = Vec::new();
            for item in items {
                if item.get("path").and_then(Json::as_str).is_none() {
                    return Err(Error::new("Library entry"));
                }
                entries.push(item.clone());
            }
            self.entries = entries;
            self.last_used = value.str_field("last_used").unwrap_or("").to_string();
            self.refresh_recent();
            Ok(())
        })();
        if parsed.is_err() {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let backup = self.directory.join(format!("library.json.corrupt-{stamp}"));
            let _ = std::fs::rename(&file, backup);
            self.entries.clear();
            self.last_used.clear();
        }
        parsed
    }

    pub fn refresh_recent(&mut self) {
        let _ = (|| -> Result<()> {
            let file = paths::recent_file()?;
            if !file.is_file() {
                return Ok(());
            }
            let rows = fileio::read_json(&file, 512 * 1024)?;
            let rows = rows
                .as_array()
                .ok_or_else(|| Error::new("Recent metadata bound"))?;
            if rows.len() > LIMIT {
                return Err(Error::new("Recent metadata bound"));
            }
            for row in rows {
                let Some(path) = row.get("path").and_then(Json::as_str) else {
                    continue;
                };
                if let Some(at) = row.get("at") {
                    for entry in &mut self.entries {
                        if entry.get("path").and_then(Json::as_str) == Some(path) {
                            entry.set("recent", at.clone());
                        }
                    }
                }
            }
            Ok(())
        })();
    }

    pub fn save(&self) -> Result<()> {
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("items", Json::Array(self.entries.clone()))
            .set("last_used", self.last_used.clone());
        if value.dump().len() > 512 * 1024 {
            return Err(Error::new("Library size limit"));
        }
        fileio::write_json(&self.directory.join("library.json"), &value)
    }

    pub fn find(&self, path: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.get("path").and_then(Json::as_str) == Some(path))
    }

    pub fn fresh(&self, item: &Json) -> bool {
        let Some(path) = item.get("path").and_then(Json::as_str) else {
            return false;
        };
        if litewall_core::web_wallpaper::is_web_source_path(path) {
            return true;
        }
        let Some(poster) = item.get("poster").and_then(Json::as_str) else {
            return false;
        };
        let path = Path::new(path);
        let poster = Path::new(poster);
        if !path.is_file() || !poster.is_file() {
            return false;
        }
        let Ok(facts) = fileio::file_facts(path) else {
            return false;
        };
        item.num_field("bytes") == Some(facts.size as f64)
            && item.str_field("revision") == Some(facts.modified.to_string().as_str())
    }

    pub fn evidence(&self, item: &Json) -> AssetEvidence {
        let mut result = AssetEvidence::default();
        let Some(path) = item.get("path").and_then(Json::as_str) else {
            return result;
        };
        if litewall_core::web_wallpaper::is_web_source_path(path) {
            result.exists = true;
            result.readable = true;
            result.fresh = true;
            result.playable = true;
            return result;
        }
        let path = Path::new(path);
        result.exists = path.is_file();
        result.readable = result.exists && std::fs::File::open(path).is_ok();
        result.fresh = self.fresh(item);
        let flag = |key: &str| item.bool_field(key).unwrap_or(false);
        result.playable = flag("profile_candidate")
            && flag("preview_available")
            && item.num_field("compatibility_version") == Some(7.0);
        result.managed = paths::prepared_dir()
            .ok()
            .and_then(|dir| std::fs::canonicalize(dir).ok())
            .zip(std::fs::canonicalize(path).ok())
            .is_some_and(|(prepared, canon)| {
                canon.parent() == Some(prepared.as_path())
                    && canon.extension().map(|ext| ext == "mp4").unwrap_or(false)
            });
        result
    }

    pub fn upsert(&mut self, mut entry: Json) -> Result<()> {
        let path = entry
            .get("path")
            .and_then(Json::as_str)
            .ok_or_else(|| Error::new("Library entry path missing"))?
            .to_string();
        if let Some(idx) = self.find(&path) {
            for key in ["favorite", "pinned", "recent", "prepared_path", "original_path", "prepared_revision"] {
                if entry.get(key).is_none() {
                    if let Some(existing) = self.entries[idx].get(key) {
                        entry.set(key, existing.clone());
                    }
                }
            }
            self.entries[idx] = entry;
        } else {
            if self.entries.len() >= LIMIT {
                self.entries.pop();
            }
            self.entries.insert(0, entry);
        }
        self.save()
    }

    pub fn remove(&mut self, path: &str) -> Result<bool> {
        let Some(idx) = self.find(path) else {
            return Ok(false);
        };
        let removed = self.entries.remove(idx);
        if self.last_used == path {
            self.last_used.clear();
        }
        // Clean orphaned prepared copy if managed
        if let Some(prep) = removed.str_field("prepared_path") {
            if !prep.is_empty() {
                if let Ok(prep_dir) = paths::prepared_dir() {
                    let p = Path::new(prep);
                    if p.starts_with(&prep_dir) && p.is_file() {
                        let _ = std::fs::remove_file(p);
                    }
                }
            }
        }
        self.save()?;
        Ok(true)
    }

    pub fn relink(&mut self, missing: &str, mut replacement: Json) -> Result<bool> {
        let mut arr = Json::Array(self.entries.clone());
        if !relink_library_entries(&mut arr, missing, &mut replacement) {
            return Ok(false);
        }
        if let Json::Array(updated) = arr {
            self.entries = updated;
        }
        self.save()?;
        Ok(true)
    }

    pub fn deduplicate_optimized(&mut self) -> Result<usize> {
        let removed = deduplicate_optimized_entries(&mut self.entries);
        if removed > 0 {
            self.save()?;
        }
        Ok(removed)
    }

    pub fn mark_recent(&mut self, path: &str) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.last_used = path.to_string();
        if let Some(idx) = self.find(path) {
            self.entries[idx].set("recent", now as f64);
        }
        self.save()?;

        let file = paths::recent_file()?;
        let mut rows = if file.is_file() {
            fileio::read_json(&file, 512 * 1024)
                .ok()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        rows.retain(|r| r.str_field("path") != Some(path));
        let mut rec = Json::object();
        rec.set("path", path).set("at", now as f64);
        rows.insert(0, rec);
        rows.truncate(LIMIT);
        fileio::write_json(&file, &Json::Array(rows))
    }
}
