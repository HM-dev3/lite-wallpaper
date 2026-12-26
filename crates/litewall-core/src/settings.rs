use crate::config::{field, keys};
use crate::json::Json;
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VisualSettings {
    /// brightness, contrast, saturation, hue, sharpness
    pub values: [i32; 5],
}

impl VisualSettings {
    pub fn neutral(&self) -> bool {
        self.values == [0; 5]
    }
}

pub const DEFAULT_TRANSITION_MS: u32 = 500;
pub const MAX_TRANSITION_MS: u32 = 2000;
pub const TRANSITION_PRESETS_MS: [u32; 4] = [0, 300, 500, 1000];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BehaviorSettings {
    pub fullscreen: String,
    pub focus: String,
    pub covered: String,
    pub power: String,
    pub hotkeys: bool,
    pub hotkey_pause: String,
    pub hotkey_mute: String,
    pub hotkey_next: String,
    pub hotkey_prev: String,
    pub pause_apps: Vec<String>,
    pub auto_switch_mode: String,
    pub day_path: String,
    pub day_poster: String,
    pub night_path: String,
    pub night_poster: String,
    pub day_playlist: String,
    pub night_playlist: String,
    pub day_hour: u8,
    pub night_hour: u8,
    pub transition_ms: u32,
    pub adaptive_mode: String,
}

impl Default for BehaviorSettings {
    fn default() -> Self {
        Self {
            fullscreen: "pause".into(),
            focus: "keep".into(),
            covered: "pause".into(),
            power: "reduce".into(),
            hotkeys: true,
            hotkey_pause: String::new(),
            hotkey_mute: String::new(),
            hotkey_next: String::new(),
            hotkey_prev: String::new(),
            pause_apps: vec![
                "code.exe".into(),
                "devenv.exe".into(),
                "obs64.exe".into(),
            ],
            auto_switch_mode: "off".into(),
            day_path: String::new(),
            day_poster: String::new(),
            night_path: String::new(),
            night_poster: String::new(),
            day_playlist: String::new(),
            night_playlist: String::new(),
            day_hour: 6,
            night_hour: 18,
            transition_ms: DEFAULT_TRANSITION_MS,
            adaptive_mode: "auto".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyBinding {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: String,
}

impl HotkeyBinding {
    pub fn canonical(&self) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.win {
            parts.push("Win");
        }
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(self.key.as_str());
        parts.join("+")
    }
}

fn normalize_hotkey_key(token: &str) -> Option<String> {
    let trimmed = token.trim();
    if trimmed.is_empty() || trimmed.len() > 16 {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper.len() == 1 {
        let b = upper.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(upper);
        }
        return None;
    }
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(num) = rest.parse::<u8>() {
            if (1..=12).contains(&num) {
                return Some(format!("F{num}"));
            }
        }
    }
    match upper.as_str() {
        "LEFT" | "ARROWLEFT" => Some("Left".into()),
        "RIGHT" | "ARROWRIGHT" => Some("Right".into()),
        "UP" | "ARROWUP" => Some("Up".into()),
        "DOWN" | "ARROWDOWN" => Some("Down".into()),
        "SPACE" => Some("Space".into()),
        "PAUSE" => Some("Pause".into()),
        "HOME" => Some("Home".into()),
        "END" => Some("End".into()),
        "PAGEUP" | "PGUP" => Some("PageUp".into()),
        "PAGEDOWN" | "PGDN" => Some("PageDown".into()),
        _ => None,
    }
}

pub fn parse_hotkey_binding(raw: &str) -> Option<HotkeyBinding> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    let mut binding = HotkeyBinding {
        ctrl: false,
        alt: false,
        shift: false,
        win: false,
        key: String::new(),
    };
    for part in trimmed.split('+') {
        let token = part.trim();
        if token.is_empty() {
            return None;
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => {
                if !binding.key.is_empty() || binding.ctrl {
                    return None;
                }
                binding.ctrl = true;
            }
            "alt" => {
                if !binding.key.is_empty() || binding.alt {
                    return None;
                }
                binding.alt = true;
            }
            "shift" => {
                if !binding.key.is_empty() || binding.shift {
                    return None;
                }
                binding.shift = true;
            }
            "win" | "super" | "meta" => {
                if !binding.key.is_empty() || binding.win {
                    return None;
                }
                binding.win = true;
            }
            _ => {
                if !binding.key.is_empty() {
                    return None;
                }
                binding.key = normalize_hotkey_key(token)?;
            }
        }
    }
    if !(binding.ctrl || binding.alt || binding.shift || binding.win) || binding.key.is_empty() {
        return None;
    }
    Some(binding)
}

pub fn sync_global_behavior(dst: &mut BehaviorSettings, src: &BehaviorSettings) {
    dst.hotkeys = src.hotkeys;
    dst.hotkey_pause = src.hotkey_pause.clone();
    dst.hotkey_mute = src.hotkey_mute.clone();
    dst.hotkey_next = src.hotkey_next.clone();
    dst.hotkey_prev = src.hotkey_prev.clone();
    dst.pause_apps = src.pause_apps.clone();
    dst.auto_switch_mode = src.auto_switch_mode.clone();
    dst.day_path = src.day_path.clone();
    dst.day_poster = src.day_poster.clone();
    dst.night_path = src.night_path.clone();
    dst.night_poster = src.night_poster.clone();
    dst.day_playlist = src.day_playlist.clone();
    dst.night_playlist = src.night_playlist.clone();
    dst.day_hour = src.day_hour;
    dst.night_hour = src.night_hour;
    dst.transition_ms = src.transition_ms;
    dst.adaptive_mode = src.adaptive_mode.clone();
}

pub fn auto_switch_signature(
    behavior: &BehaviorSettings,
) -> (&str, &str, &str, &str, &str, u8, u8) {
    (
        behavior.auto_switch_mode.as_str(),
        behavior.day_path.as_str(),
        behavior.day_poster.as_str(),
        behavior.night_path.as_str(),
        behavior.night_poster.as_str(),
        behavior.day_hour,
        behavior.night_hour,
    )
}

pub fn normalize_pause_app(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'').trim();
    if trimmed.is_empty() || trimmed.len() > 260 {
        return None;
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return None;
    }
    let base = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    if base.is_empty() || base.len() > 128 {
        return None;
    }
    let mut lower = base.to_ascii_lowercase();
    if !lower.ends_with(".exe") && !lower.contains('.') {
        lower.push_str(".exe");
    }
    Some(lower)
}

pub fn parse_pause_apps_csv(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.split([',', ';', '\n', '\r']) {
        if let Some(norm) = normalize_pause_app(part) {
            if !out.contains(&norm) {
                out.push(norm);
                if out.len() >= 32 {
                    break;
                }
            }
        }
    }
    out
}

pub fn format_pause_apps_csv(apps: &[String]) -> String {
    apps.join(", ")
}

pub fn matches_pause_app(apps: &[String], exe_name: &str) -> bool {
    let Some(norm) = normalize_pause_app(exe_name) else {
        return false;
    };
    apps.iter().any(|entry| {
        normalize_pause_app(entry).is_some_and(|rule| rule.eq_ignore_ascii_case(&norm))
    })
}

/// Normalizes a Linux process/app rule name (strips directories, lowercases,
/// removes any Windows `.exe` suffix, and maps cross-platform names such as
/// `obs64` -> `obs` so shared pause-rule presets work natively on Linux).
pub fn normalize_pause_app_linux(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'').trim();
    if trimmed.is_empty() || trimmed.len() > 260 {
        return None;
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return None;
    }
    let base = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    if base.is_empty() || base.len() > 128 {
        return None;
    }
    let lower = base.to_ascii_lowercase();
    let stripped = lower.strip_suffix(".exe").unwrap_or(&lower);
    if stripped.is_empty() {
        return None;
    }
    let mapped = match stripped {
        "obs64" => "obs",
        other => other,
    };
    Some(mapped.to_string())
}

pub fn matches_pause_app_linux(apps: &[String], proc_name: &str) -> bool {
    let Some(norm) = normalize_pause_app_linux(proc_name) else {
        return false;
    };
    apps.iter().any(|entry| {
        normalize_pause_app_linux(entry).is_some_and(|rule| {
            rule == norm
                || (rule.len() >= 4 && norm.starts_with(&rule))
                || (norm.len() >= 4 && rule.starts_with(&norm))
        })
    })
}

pub fn evaluate_auto_switch(
    behavior: &BehaviorSettings,
    system_is_light: bool,
    local_hour: u8,
) -> Option<(&str, &str)> {
    let use_day = match behavior.auto_switch_mode.as_str() {
        "theme" => system_is_light,
        "schedule" => {
            let hour = local_hour % 24;
            let day = behavior.day_hour.min(23);
            let night = behavior.night_hour.min(23);
            if day == night {
                true
            } else if day < night {
                hour >= day && hour < night
            } else {
                hour >= day || hour < night
            }
        }
        _ => return None,
    };
    let (path, poster) = if use_day {
        (behavior.day_path.as_str(), behavior.day_poster.as_str())
    } else {
        (behavior.night_path.as_str(), behavior.night_poster.as_str())
    };
    if path.is_empty() {
        None
    } else {
        Some((path, poster))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSettings {
    pub muted: bool,
    pub volume: i32,
    pub auto_mute_other_audio: bool,
    pub auto_mute_fullscreen: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            muted: true,
            volume: 50,
            auto_mute_other_audio: true,
            auto_mute_fullscreen: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybackSettings {
    pub rate_milli: i32,
    pub fps_cap: u32,
    pub visual: VisualSettings,
    pub behavior: BehaviorSettings,
    pub audio: AudioSettings,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            rate_milli: 1000,
            fps_cap: 30,
            visual: VisualSettings::default(),
            behavior: BehaviorSettings::default(),
            audio: AudioSettings::default(),
        }
    }
}

impl PlaybackSettings {
    pub fn effective_rate(&self, conserving: bool) -> i32 {
        if conserving && self.behavior.power == "reduce" {
            self.rate_milli / 2
        } else {
            self.rate_milli
        }
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("speed", f64::from(self.rate_milli) / 1000.0)
            .set("fps_cap", f64::from(self.fps_cap));
        let mut visual = Json::object();
        const NAMES: [&str; 5] = ["brightness", "contrast", "saturation", "hue", "sharpness"];
        for (index, name) in NAMES.iter().enumerate() {
            visual.set(*name, self.visual.values[index]);
        }
        let mut behavior = Json::object();
        behavior
            .set("fullscreen", self.behavior.fullscreen.clone())
            .set("focus", self.behavior.focus.clone())
            .set("covered", self.behavior.covered.clone())
            .set("power", self.behavior.power.clone())
            .set("hotkeys", self.behavior.hotkeys)
            .set("transition_ms", f64::from(self.behavior.transition_ms));
        if self.behavior.adaptive_mode != "auto" {
            behavior.set("adaptive_mode", self.behavior.adaptive_mode.clone());
        }
        if !self.behavior.hotkey_pause.is_empty() {
            behavior.set("hotkey_pause", self.behavior.hotkey_pause.clone());
        }
        if !self.behavior.hotkey_mute.is_empty() {
            behavior.set("hotkey_mute", self.behavior.hotkey_mute.clone());
        }
        if !self.behavior.hotkey_next.is_empty() {
            behavior.set("hotkey_next", self.behavior.hotkey_next.clone());
        }
        if !self.behavior.hotkey_prev.is_empty() {
            behavior.set("hotkey_prev", self.behavior.hotkey_prev.clone());
        }
        let mut arr = Json::array();
        for app in &self.behavior.pause_apps {
            arr.push(app.clone());
        }
        behavior.set("pause_apps", arr);
        if self.behavior.auto_switch_mode != "off"
            || !self.behavior.day_path.is_empty()
            || !self.behavior.night_path.is_empty()
            || !self.behavior.day_playlist.is_empty()
            || !self.behavior.night_playlist.is_empty()
            || self.behavior.day_hour != 6
            || self.behavior.night_hour != 18
        {
            behavior
                .set("auto_switch_mode", self.behavior.auto_switch_mode.clone())
                .set("day_path", self.behavior.day_path.clone())
                .set("day_poster", self.behavior.day_poster.clone())
                .set("night_path", self.behavior.night_path.clone())
                .set("night_poster", self.behavior.night_poster.clone())
                .set("day_hour", f64::from(self.behavior.day_hour))
                .set("night_hour", f64::from(self.behavior.night_hour));
            if !self.behavior.day_playlist.is_empty() {
                behavior.set("day_playlist", self.behavior.day_playlist.clone());
            }
            if !self.behavior.night_playlist.is_empty() {
                behavior.set("night_playlist", self.behavior.night_playlist.clone());
            }
        }
        let mut audio = Json::object();
        audio
            .set("muted", self.audio.muted)
            .set("volume", f64::from(self.audio.volume))
            .set("auto_mute_other_audio", self.audio.auto_mute_other_audio)
            .set("auto_mute_fullscreen", self.audio.auto_mute_fullscreen);
        value
            .set("visual", visual)
            .set("behavior", behavior)
            .set("audio", audio);
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(value, &["speed", "fps_cap", "visual", "behavior", "audio"])?;
        let mut settings = PlaybackSettings::default();
        if let Some(speed) = value.get("speed") {
            let speed = speed
                .as_f64()
                .ok_or_else(|| crate::Error::new("invalid speed"))?;
            if !speed.is_finite() {
                return Err(crate::Error::new("invalid speed"));
            }
            let milli = (speed * 1000.0).round();
            if speed < 0.10 || speed > 4.00 || (speed * 1000.0 - milli).abs() > 0.000001 {
                return Err(crate::Error::new(
                    "Playback speed must be 0.10–4.00 with at most three decimal places",
                ));
            }
            settings.rate_milli = milli as i32;
        }
        if let Some(fps_cap) = value.get("fps_cap") {
            let x = fps_cap
                .as_f64()
                .ok_or_else(|| crate::Error::new("invalid fps_cap"))?;
            if !x.is_finite() || x != x.round() || x < 0.0 || x > 240.0 {
                return Err(crate::Error::new("invalid fps_cap"));
            }
            let cap = x as u32;
            if !matches!(cap, 0 | 30 | 60 | 120) {
                return Err(crate::Error::new("fps_cap must be 0, 30, 60 or 120"));
            }
            settings.fps_cap = cap;
        }
        if let Some(visual) = value.get("visual") {
            keys(
                visual,
                &["brightness", "contrast", "saturation", "hue", "sharpness"],
            )?;
            const NAMES: [&str; 5] = ["brightness", "contrast", "saturation", "hue", "sharpness"];
            const MINIMUMS: [i32; 5] = [-100, -100, -100, -100, 0];
            for (index, name) in NAMES.iter().enumerate() {
                if let Some(number) = visual.get(name) {
                    let x = number
                        .as_f64()
                        .ok_or_else(|| crate::Error::new("invalid visual setting"))?;
                    if !x.is_finite()
                        || x < f64::from(MINIMUMS[index])
                        || x > 100.0
                        || x != x.round()
                    {
                        return Err(crate::Error::new("invalid visual setting"));
                    }
                    settings.visual.values[index] = x as i32;
                }
            }
        }
        if let Some(behavior) = value.get("behavior") {
            keys(
                behavior,
                &[
                    "fullscreen",
                    "focus",
                    "covered",
                    "power",
                    "hotkeys",
                    "hotkey_pause",
                    "hotkey_mute",
                    "hotkey_next",
                    "hotkey_prev",
                    "pause_apps",
                    "auto_switch_mode",
                    "day_path",
                    "day_poster",
                    "night_path",
                    "night_poster",
                    "day_playlist",
                    "night_playlist",
                    "day_hour",
                    "night_hour",
                    "transition_ms",
                    "adaptive_mode",
                ],
            )?;
            settings.behavior.fullscreen = field(behavior, "fullscreen", "pause")?;
            settings.behavior.focus = field(behavior, "focus", "keep")?;
            settings.behavior.covered = field(behavior, "covered", "pause")?;
            settings.behavior.power = field(behavior, "power", "reduce")?;
            settings.behavior.adaptive_mode = field(behavior, "adaptive_mode", "auto")?;
            if let Some(hotkeys) = behavior.get("hotkeys") {
                settings.behavior.hotkeys = hotkeys
                    .as_bool()
                    .ok_or_else(|| crate::Error::new("invalid hotkeys setting"))?;
            }
            for (key_name, target) in [
                ("hotkey_pause", &mut settings.behavior.hotkey_pause),
                ("hotkey_mute", &mut settings.behavior.hotkey_mute),
                ("hotkey_next", &mut settings.behavior.hotkey_next),
                ("hotkey_prev", &mut settings.behavior.hotkey_prev),
            ] {
                let raw = field(behavior, key_name, "")?;
                if !raw.is_empty() {
                    let parsed = parse_hotkey_binding(&raw)
                        .ok_or_else(|| crate::Error::new("invalid hotkey binding"))?;
                    *target = parsed.canonical();
                }
            }
            if let Some(apps) = behavior.get("pause_apps") {
                settings.behavior.pause_apps.clear();
                let array = apps
                    .as_array()
                    .ok_or_else(|| crate::Error::new("invalid pause_apps setting"))?;
                for item in array.iter().take(32) {
                    let s = item
                        .as_str()
                        .ok_or_else(|| crate::Error::new("invalid pause_apps entry"))?;
                    if let Some(norm) = normalize_pause_app(s) {
                        if !settings.behavior.pause_apps.contains(&norm) {
                            settings.behavior.pause_apps.push(norm);
                        }
                    }
                }
            }
            settings.behavior.auto_switch_mode =
                field(behavior, "auto_switch_mode", "off")?;
            settings.behavior.day_path = field(behavior, "day_path", "")?;
            settings.behavior.day_poster = field(behavior, "day_poster", "")?;
            settings.behavior.night_path = field(behavior, "night_path", "")?;
            settings.behavior.night_poster = field(behavior, "night_poster", "")?;
            settings.behavior.day_playlist = field(behavior, "day_playlist", "")?;
            settings.behavior.night_playlist = field(behavior, "night_playlist", "")?;
            if let Some(h) = behavior.get("day_hour") {
                let x = h
                    .as_f64()
                    .ok_or_else(|| crate::Error::new("invalid day_hour"))?;
                if !x.is_finite() || x != x.round() || !(0.0..=23.0).contains(&x) {
                    return Err(crate::Error::new("invalid day_hour"));
                }
                settings.behavior.day_hour = x as u8;
            }
            if let Some(h) = behavior.get("night_hour") {
                let x = h
                    .as_f64()
                    .ok_or_else(|| crate::Error::new("invalid night_hour"))?;
                if !x.is_finite() || x != x.round() || !(0.0..=23.0).contains(&x) {
                    return Err(crate::Error::new("invalid night_hour"));
                }
                settings.behavior.night_hour = x as u8;
            }
            if let Some(ms) = behavior.get("transition_ms") {
                let x = ms
                    .as_f64()
                    .ok_or_else(|| crate::Error::new("invalid transition_ms"))?;
                if !x.is_finite()
                    || x != x.round()
                    || x < 0.0
                    || x > f64::from(MAX_TRANSITION_MS)
                {
                    return Err(crate::Error::new("invalid transition_ms"));
                }
                settings.behavior.transition_ms = x as u32;
            }
            if !matches!(
                settings.behavior.fullscreen.as_str(),
                "pause" | "keep" | "release"
            ) || !matches!(settings.behavior.focus.as_str(), "keep" | "pause")
                || !matches!(settings.behavior.covered.as_str(), "keep" | "pause")
                || !matches!(
                    settings.behavior.power.as_str(),
                    "normal" | "reduce" | "pause"
                )
                || !matches!(
                    settings.behavior.auto_switch_mode.as_str(),
                    "off" | "theme" | "schedule"
                )
                || !matches!(
                    settings.behavior.adaptive_mode.as_str(),
                    "auto" | "quality" | "eco"
                )
            {
                return Err(crate::Error::new("invalid behavior setting"));
            }
        }
        if let Some(audio) = value.get("audio") {
            keys(
                audio,
                &[
                    "muted",
                    "volume",
                    "auto_mute_other_audio",
                    "auto_mute_fullscreen",
                ],
            )?;
            if let Some(muted) = audio.get("muted") {
                settings.audio.muted = muted
                    .as_bool()
                    .ok_or_else(|| crate::Error::new("invalid audio setting"))?;
            }
            if let Some(volume) = audio.get("volume") {
                let x = volume
                    .as_f64()
                    .ok_or_else(|| crate::Error::new("invalid audio setting"))?;
                if !x.is_finite() || x != x.round() || !(0.0..=100.0).contains(&x) {
                    return Err(crate::Error::new("invalid audio setting"));
                }
                settings.audio.volume = x as i32;
            }
            if let Some(other) = audio.get("auto_mute_other_audio") {
                settings.audio.auto_mute_other_audio = other
                    .as_bool()
                    .ok_or_else(|| crate::Error::new("invalid audio setting"))?;
            }
            if let Some(fs) = audio.get("auto_mute_fullscreen") {
                settings.audio.auto_mute_fullscreen = fs
                    .as_bool()
                    .ok_or_else(|| crate::Error::new("invalid audio setting"))?;
            }
        }
        Ok(settings)
    }
}

pub fn performance_preset(name: &str) -> Result<PlaybackSettings> {
    let mut settings = PlaybackSettings::default();
    match name {
        "efficiency" => {
            settings.behavior.fullscreen = "release".into();
            settings.behavior.power = "pause".into();
            settings.behavior.adaptive_mode = "eco".into();
        }
        "balanced" => {
            settings.behavior.power = "reduce".into();
            settings.behavior.adaptive_mode = "auto".into();
        }
        "quality" => {
            settings.behavior.adaptive_mode = "quality".into();
        }
        "always" => {
            settings.behavior = BehaviorSettings {
                fullscreen: "keep".into(),
                focus: "keep".into(),
                covered: "keep".into(),
                power: "normal".into(),
                adaptive_mode: "quality".into(),
                ..BehaviorSettings::default()
            };
        }
        _ => return Err(crate::Error::new("Unknown performance preset")),
    }
    Ok(settings)
}
