use litewall_core::json::Json;
use litewall_core::playlist::Playlist;
use litewall_core::{Error, Result};
use litewall_win::fileio::{read_json, write_json, MESSAGE_LIMIT};
use litewall_win::paths;
use std::collections::BTreeSet;

pub fn load_playlists() -> Result<Vec<Playlist>> {
    let file = paths::data_directory()?.join("playlists.json");
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let value = read_json(&file, 4 * 1024 * 1024)?;
    let array = value
        .as_array()
        .ok_or_else(|| Error::new("Playlist limit"))?;
    if array.len() > 16 {
        return Err(Error::new("Playlist limit"));
    }
    let mut result = Vec::new();
    let mut ids = BTreeSet::new();
    for item in array {
        let playlist = Playlist::parse(item)?;
        if !ids.insert(playlist.id.clone()) {
            return Err(Error::new("Duplicate playlist ID"));
        }
        result.push(playlist);
    }
    Ok(result)
}

pub fn save_playlists(lists: &[Playlist]) -> Result<()> {
    if lists.len() > 16 {
        return Err(Error::new("Playlist limit"));
    }
    let mut array = Json::array();
    let mut ids = BTreeSet::new();
    for playlist in lists {
        let value = Playlist::parse(&playlist.json())?;
        if !ids.insert(value.id.clone()) {
            return Err(Error::new("Duplicate playlist ID"));
        }
        array.push(value.json());
    }
    if array.dump().len() > 4 * 1024 * 1024 {
        return Err(Error::new("Playlist metadata bound"));
    }
    write_json(&paths::data_directory()?.join("playlists.json"), &array)
}

pub fn read_library() -> Result<Json> {
    let file = paths::data_directory()?
        .join("Library")
        .join("library.json");
    if !file.is_file() {
        return Ok(Json::array());
    }
    read_json(&file, 8 * 1024 * 1024)
}

#[allow(dead_code)]
fn unused(_: usize) {
    let _ = MESSAGE_LIMIT;
}
