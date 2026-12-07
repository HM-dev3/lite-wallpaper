//! XDG Library metadata persistence, freshness verification, relinking, and pruning.

use crate::{fileio, paths};
use litewall_core::library_logic::relink_library_entries;
use litewall_core::optimizer::AssetEvidence;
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
        std::fs::create_dir_all(&directory)
            .map_err(|e| Error::new(format!("Library directory: {e}")))?;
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

    pub fn prune(&self) {
        let Ok(entries) = std::fs::read_dir(&self.directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .file_name()
                .map(|v| v.to_string_lossy().to_string())
                .unwrap_or_default();
            if path.extension().map(|ext| ext != "png").unwrap_or(true)
                || !name.starts_with("poster-")
            {
                continue;
            }
            let text = path.to_string_lossy().to_string();
            let used = self
                .entries
                .iter()
                .any(|item| item.str_field("poster") == Some(text.as_str()));
            if !used {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    pub fn upsert(&mut self, mut item: Json) -> Result<()> {
        let path = item
            .str_field("path")
            .ok_or_else(|| Error::new("Library entry"))?
            .to_string();
        if let Some(index) = self.find(&path) {
            let old = self.entries[index].clone();
            for key in [
                "favorite",
                "pinned",
                "recent",
                "prepared_path",
                "prepared_revision",
                "original_path",
            ] {
                if let Some(value) = old.get(key) {
                    let item_empty = item
                        .get(key)
                        .is_none_or(|cur| cur.as_str().is_some_and(str::is_empty));
                    let old_nonempty = !value.as_str().is_some_and(str::is_empty);
                    if item_empty && old_nonempty {
                        item.set(key, value.clone());
                    }
                }
            }
            self.entries[index] = item;
        } else {
            if self.entries.len() >= LIMIT {
                return Err(Error::new(
                    "Library limit: remove an item before adding more",
                ));
            }
            self.entries.push(item);
        }
        self.save()?;
        self.prune();
        Ok(())
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.entries.len() {
            self.entries.remove(index);
            let _ = self.save();
            self.prune();
        }
    }

    pub fn relink(&mut self, missing: &str, replacement: &mut Json) -> Result<()> {
        let mut entries = Json::Array(self.entries.clone());
        if !relink_library_entries(&mut entries, missing, replacement) {
            return Ok(());
        }
        self.entries = entries.as_array().cloned().unwrap_or_default();
        if self.last_used == missing {
            self.last_used = replacement.str_field("path").unwrap_or("").to_string();
        }
        self.save()?;
        self.prune();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_upsert_preserves_flags_on_refresh() {
        let dir = std::env::temp_dir().join(format!("lw-lib-test-{}", std::process::id()));
        fileio::ensure_private_dir(&dir).unwrap();
        let mut lib = Library {
            entries: Vec::new(),
            last_used: String::new(),
            directory: dir.clone(),
        };
        let mut first = Json::object();
        first
            .set("path", "/tmp/a.mp4")
            .set("favorite", true)
            .set("pinned", true)
            .set("prepared_path", "/tmp/a-lite.mp4")
            .set("prepared_revision", "rev1");
        lib.upsert(first).unwrap();

        let mut updated = Json::object();
        updated.set("path", "/tmp/a.mp4").set("width", 1920);
        lib.upsert(updated).unwrap();

        assert_eq!(lib.entries.len(), 1);
        assert_eq!(lib.entries[0].bool_field("favorite"), Some(true));
        assert_eq!(lib.entries[0].bool_field("pinned"), Some(true));
        assert_eq!(
            lib.entries[0].str_field("prepared_path"),
            Some("/tmp/a-lite.mp4")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
