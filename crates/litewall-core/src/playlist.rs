use crate::json::Json;
use crate::{Error, Result};
use std::collections::BTreeSet;

pub const PLAYLIST_ITEM_LIMIT: usize = 2048;

pub const PLAYLIST_ROTATION_MODES: &[(&str, &str)] = &[
    ("manual", "Manual"),
    ("interval", "Timed"),
    ("startup", "On Startup"),
    ("logon", "On Logon"),
    ("both", "Startup + Timed"),
];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub items: Vec<String>,
    pub seconds: u32,
    pub shuffle: bool,
    pub looped: bool,
    pub rotation_mode: String,
}

impl Playlist {
    pub fn effective_rotation_mode(&self) -> &str {
        match self.rotation_mode.as_str() {
            "manual" | "interval" | "startup" | "logon" | "both" => self.rotation_mode.as_str(),
            _ if self.seconds > 0 => "interval",
            _ => "manual",
        }
    }

    pub fn should_auto_rotate_interval(&self) -> bool {
        self.seconds > 0 && matches!(self.effective_rotation_mode(), "interval" | "both")
    }

    pub fn should_rotate_on_startup(&self) -> bool {
        matches!(self.effective_rotation_mode(), "startup" | "both")
    }

    pub fn should_rotate_on_logon(&self) -> bool {
        self.effective_rotation_mode() == "logon"
    }
}

fn string(value: &Json, key: &str) -> Result<String> {
    let text = value
        .get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| Error::new("Product metadata string"))?;
    if text.len() > 4096 || text.contains('\0') {
        return Err(Error::new("Product metadata string"));
    }
    Ok(text.to_string())
}

fn boolean(value: &Json, key: &str, fallback: bool) -> Result<bool> {
    match value.get(key) {
        None => Ok(fallback),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| Error::new("Product metadata boolean")),
    }
}

impl Playlist {
    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("id", self.id.clone())
            .set("name", self.name.clone());
        let mut items = Json::array();
        for item in &self.items {
            items.push(item.clone());
        }
        value
            .set("items", items)
            .set("seconds", f64::from(self.seconds))
            .set("shuffle", self.shuffle)
            .set("loop", self.looped);
        if !self.rotation_mode.is_empty() {
            value.set("rotation_mode", self.effective_rotation_mode());
        }
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        if !value.is_object() {
            return Err(Error::new("Playlist object"));
        }
        let mut playlist = Playlist {
            id: string(value, "id")?,
            name: string(value, "name")?,
            ..Default::default()
        };
        if playlist.id.is_empty()
            || playlist.id.len() > 64
            || playlist.name.is_empty()
            || playlist.name.len() > 128
        {
            return Err(Error::new("Playlist identity/name"));
        }
        let items = value
            .get("items")
            .and_then(Json::as_array)
            .ok_or_else(|| Error::new("Playlist item bound"))?;
        if items.len() > PLAYLIST_ITEM_LIMIT {
            return Err(Error::new("Playlist item bound"));
        }
        let mut unique = BTreeSet::new();
        for item in items {
            let text = item.as_str().ok_or_else(|| Error::new("Playlist path"))?;
            if text.is_empty() || text.len() > 4096 || text.contains('\0') {
                return Err(Error::new("Playlist path"));
            }
            if !unique.insert(text.to_string()) {
                return Err(Error::new("Duplicate playlist entry"));
            }
            playlist.items.push(text.to_string());
        }
        if let Some(seconds) = value.get("seconds") {
            let number = seconds
                .as_f64()
                .ok_or_else(|| Error::new("Rotation interval: manual or 10..86400 seconds"))?;
            if !(0.0..=86400.0).contains(&number)
                || number != number.floor()
                || (number != 0.0 && number < 10.0)
            {
                return Err(Error::new("Rotation interval: manual or 10..86400 seconds"));
            }
            playlist.seconds = number as u32;
        }
        playlist.shuffle = boolean(value, "shuffle", false)?;
        playlist.looped = boolean(value, "loop", true)?;
        if let Some(mode) = value.get("rotation_mode").and_then(Json::as_str) {
            let low = mode.trim().to_ascii_lowercase();
            playlist.rotation_mode = if matches!(
                low.as_str(),
                "manual" | "interval" | "startup" | "logon" | "both"
            ) {
                low
            } else {
                String::new()
            };
        }
        Ok(playlist)
    }
}

/// Small deterministic random source. The runtime seeds it from the system
/// clock and process id; tests use a fixed seed.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn from_entropy() -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self::new(now ^ (std::process::id() as u64).wrapping_mul(0x2545_F491_4F6C_DD1D))
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn shuffle<T>(&mut self, values: &mut [T]) {
        if values.len() < 2 {
            return;
        }
        for index in (1..values.len()).rev() {
            let swap = (self.next_u64() % (index as u64 + 1)) as usize;
            values.swap(index, swap);
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PlaylistCursor {
    order: Vec<usize>,
    position: usize,
}

impl PlaylistCursor {
    pub fn reset(&mut self, playlist: &Playlist, selected: usize, rng: &mut Rng) {
        self.order.clear();
        self.order.extend(0..playlist.items.len());
        if playlist.shuffle {
            rng.shuffle(&mut self.order);
        }
        self.position = self
            .order
            .iter()
            .position(|index| *index == selected)
            .unwrap_or(0);
    }

    pub fn move_(&mut self, playlist: &Playlist, direction: i32) -> Option<usize> {
        if self.order.is_empty() || direction == 0 {
            return None;
        }
        let max_len = self.order.len().min(playlist.items.len());
        if max_len == 0 {
            return None;
        }
        if self.position >= max_len {
            self.position = 0;
        }
        if direction > 0 {
            if self.position + 1 < max_len {
                self.position += 1;
            } else if playlist.looped {
                self.position = 0;
            } else {
                return None;
            }
        } else if self.position > 0 {
            self.position -= 1;
        } else if playlist.looped {
            self.position = max_len - 1;
        } else {
            return None;
        }
        self.order.get(self.position).copied()
    }

    pub fn position(&self) -> usize {
        self.position
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_playlist_auto_rotate_and_loop_at_30s() {
        let items = vec![
            r"C:\Walls\one.mp4".into(),
            r"C:\Walls\two.mp4".into(),
            r"C:\Walls\three.mp4".into(),
        ];
        for mode in ["interval", "both", ""] {
            let pl = Playlist {
                id: "p1".into(),
                name: "Test".into(),
                items: items.clone(),
                seconds: 30,
                shuffle: false,
                looped: true,
                rotation_mode: mode.into(),
            };
            assert!(pl.should_auto_rotate_interval(), "mode={mode:?}");
            let mut rng = Rng::new(7);
            let mut cursor = PlaylistCursor::default();
            cursor.reset(&pl, 0, &mut rng);
            assert_eq!(cursor.move_(&pl, 1), Some(1));
            assert_eq!(cursor.move_(&pl, 1), Some(2));
            assert_eq!(cursor.move_(&pl, 1), Some(0));
        }

        let manual = Playlist {
            id: "p2".into(),
            name: "Manual".into(),
            items,
            seconds: 30,
            shuffle: false,
            looped: true,
            rotation_mode: "manual".into(),
        };
        assert!(!manual.should_auto_rotate_interval());
    }

    #[test]
    fn playlist_accepts_200_items_and_rejects_over_limit() {
        let mut items = Vec::with_capacity(200);
        for i in 0..200 {
            items.push(format!(r"C:\Walls\wall_{i}.mp4"));
        }
        let pl = Playlist {
            id: "bulk".into(),
            name: "Bulk".into(),
            items,
            seconds: 0,
            shuffle: false,
            looped: true,
            rotation_mode: "manual".into(),
        };
        let parsed = Playlist::parse(&pl.json()).expect("200 items must parse");
        assert_eq!(parsed.items.len(), 200);

        let mut too_many = Vec::with_capacity(PLAYLIST_ITEM_LIMIT + 1);
        for i in 0..=PLAYLIST_ITEM_LIMIT {
            too_many.push(format!(r"C:\Walls\wall_{i}.mp4"));
        }
        let bad = Playlist {
            id: "too_many".into(),
            name: "TooMany".into(),
            items: too_many,
            ..Default::default()
        };
        assert!(Playlist::parse(&bad.json()).is_err());
    }
}
