use litewall_core::library_logic::relink_library_entries;
use litewall_core::optimizer::AssetEvidence;
use litewall_core::{Error, Json, Result};
use litewall_win::fileio;
use litewall_win::paths;
use std::path::PathBuf;

pub struct Library {
    pub entries: Vec<Json>,
    pub last_used: String,
    pub directory: PathBuf,
}

pub const LIMIT: usize = 2048;

impl Library {
    pub fn open() -> Result<Self> {
        let directory = paths::data_directory()?.join("Library");
        std::fs::create_dir_all(&directory)
            .map_err(|error| Error::new(format!("Library directory: {error}")))?;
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
            let value = fileio::read_json(&file, 8 * 1024 * 1024)?;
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
            let backup = self
                .directory
                .join(format!("library.json.corrupt-{}", unsafe {
                    windows::Win32::System::SystemInformation::GetTickCount64()
                }));
            let _ = std::fs::rename(&file, backup);
            self.entries.clear();
            self.last_used.clear();
        }
        parsed
    }

    pub fn refresh_recent(&mut self) {
        let _ = (|| -> Result<()> {
            let file = paths::data_directory()?.join("recent.json");
            if !file.is_file() {
                return Ok(());
            }
            let rows = fileio::read_json(&file, 8 * 1024 * 1024)?;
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
        if value.dump().len() > 8 * 1024 * 1024 {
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
        if item.str_field("kind") == Some("web")
            || litewall_core::web_wallpaper::is_web_source_path(path)
        {
            let lower = path.to_ascii_lowercase();
            let exists = if lower.starts_with("https://") || lower.starts_with("http://") {
                true
            } else {
                std::path::Path::new(path).is_file()
            };
            let has_poster = item
                .str_field("poster")
                .is_some_and(|p| !p.is_empty() && std::path::Path::new(p).is_file());
            return exists && has_poster;
        }
        let Some(poster) = item.get("poster").and_then(Json::as_str) else {
            return false;
        };
        let path = std::path::Path::new(path);
        let poster = std::path::Path::new(poster);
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
        if item.str_field("kind") == Some("web")
            || litewall_core::web_wallpaper::is_web_source_path(path)
        {
            let lower = path.to_ascii_lowercase();
            let exists = if lower.starts_with("https://") || lower.starts_with("http://") {
                true
            } else {
                std::path::Path::new(path).is_file()
            };
            result.exists = exists;
            result.readable = exists;
            result.fresh = exists;
            result.playable = exists;
            result.managed = false;
            return result;
        }
        let path = std::path::Path::new(path);
        result.exists = path.is_file();
        result.readable = result.exists && std::fs::File::open(path).is_ok();
        result.fresh = self.fresh(item);
        let flag = |key: &str| item.bool_field(key).unwrap_or(false);
        result.playable = flag("profile_candidate")
            && flag("preview_available")
            && item.num_field("compatibility_version") == Some(7.0);
        result.managed = paths::data_directory()
            .ok()
            .and_then(|directory| std::fs::canonicalize(directory.join("Prepared")).ok())
            .zip(std::fs::canonicalize(path).ok())
            .is_some_and(|(prepared, path)| {
                path.parent() == Some(prepared.as_path())
                    && path.extension().map(|ext| ext == "mp4").unwrap_or(false)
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
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default();
            if path.extension().map(|ext| ext != "png").unwrap_or(true)
                || name.len() != 42
                || !name.starts_with('{')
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
                litewall_core::optimizer::KEEP_ORIGINAL,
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
    use super::Library;
    use litewall_core::Json;

    #[test]
    fn upsert_preserves_existing_flags_when_new_entry_leaves_them_empty() {
        let dir = std::env::temp_dir().join(format!("litewall-lib-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut lib = Library {
            entries: Vec::new(),
            last_used: String::new(),
            directory: dir.clone(),
        };
        let mut old = Json::object();
        old.set("path", r"C:\wall\demo.mp4")
            .set("favorite", true)
            .set("prepared_path", r"C:\wall\prep.mp4")
            .set("keep_original", true);
        lib.upsert(old).unwrap();

        let mut replacement = Json::object();
        replacement
            .set("path", r"C:\wall\demo.mp4")
            .set("prepared_path", "");
        lib.upsert(replacement).unwrap();
        assert_eq!(lib.entries[0].bool_field("favorite"), Some(true));
        assert_eq!(lib.entries[0].bool_field("keep_original"), Some(true));
        assert_eq!(
            lib.entries[0].str_field("prepared_path"),
            Some(r"C:\wall\prep.mp4")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
