use litewall_core::playlist::Playlist;
use litewall_core::{Error, Json, Result};
use litewall_linux::{fileio, paths};
use std::collections::BTreeSet;

pub fn load_playlists() -> Result<Vec<Playlist>> {
    let file = paths::playlists_file()?;
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let value = fileio::read_json(&file, 512 * 1024)?;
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

#[allow(dead_code)]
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
    if array.dump().len() > 512 * 1024 {
        return Err(Error::new("Playlist metadata bound"));
    }
    fileio::write_json(&paths::playlists_file()?, &array)
}

pub fn read_library() -> Result<Json> {
    let file = paths::library_dir()?.join("library.json");
    if !file.is_file() {
        return Ok(Json::array());
    }
    fileio::read_json(&file, 512 * 1024)
}
