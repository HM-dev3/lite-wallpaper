use litewall_core::playlist::Playlist;
use litewall_core::{Json, Result};
use litewall_macos::{fileio, paths};

pub fn load_playlists() -> Result<Vec<Playlist>> {
    let path = paths::playlists_file()?;
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let val = fileio::read_json(&path, 512 * 1024)?;
    let Some(items) = val.as_array() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in items {
        if let Ok(pl) = Playlist::parse(item) {
            out.push(pl);
        }
    }
    Ok(out)
}

#[allow(dead_code)]
pub fn save_playlists(playlists: &[Playlist]) -> Result<()> {
    let path = paths::playlists_file()?;
    let arr = playlists.iter().map(Playlist::json).collect();
    fileio::write_json(&path, &Json::Array(arr))
}
