//! Platform-independent Lock Screen configuration (Layer 1 real Windows `Win+L`
//! poster sync + Layer 2 pure-Rust Live Standby overlay with monochrome widgets).

use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};

pub const LOCK_CLOCK_STYLES: &[(&str, &str)] = &[
    ("editorial", "Editorial"),
    ("minimal", "Minimal"),
    ("mono", "Mono"),
];

pub const LOCK_WIDGET_SURFACES: &[(&str, &str)] = &[
    ("clear", "Clear"),
    ("glass", "Glass"),
    ("obsidian", "Obsidian"),
];

pub const LOCK_IDLE_OPTIONS: &[(u16, &str)] = &[
    (0, "Manual (Ctrl+Alt+L)"),
    (1, "After 1 min"),
    (3, "After 3 min"),
    (5, "After 5 min"),
    (10, "After 10 min"),
    (15, "After 15 min"),
    (30, "After 30 min"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockScreenSettings {
    pub sync_os_lock_wallpaper: bool,
    pub sync_source: String,
    pub custom_path: String,
    pub custom_poster: String,
    pub live_standby_enabled: bool,
    pub idle_minutes: u16,
    pub hotkey: String,
    pub lock_windows_on_wake: bool,
    pub all_monitors: bool,
    pub show_clock: bool,
    pub show_date: bool,
    pub show_weather: bool,
    pub show_media: bool,
    pub show_battery: bool,
    pub clock_style: String,
    pub clock_24h: bool,
    pub weather_city: String,
    pub widget_surface: String,
    pub screensaver_mode: bool,
    pub native_live_lock_enabled: bool,
    pub native_pause_on_pin: bool,
    pub fast_boot_launch: bool,
}

impl Default for LockScreenSettings {
    fn default() -> Self {
        Self {
            sync_os_lock_wallpaper: true,
            sync_source: "current".into(),
            custom_path: String::new(),
            custom_poster: String::new(),
            live_standby_enabled: true,
            idle_minutes: 0,
            hotkey: "Ctrl+Alt+L".into(),
            lock_windows_on_wake: false,
            all_monitors: true,
            show_clock: true,
            show_date: true,
            show_weather: true,
            show_media: true,
            show_battery: true,
            clock_style: "editorial".into(),
            clock_24h: false,
            weather_city: String::new(),
            widget_surface: "clear".into(),
            screensaver_mode: false,
            native_live_lock_enabled: false,
            native_pause_on_pin: false,
            fast_boot_launch: true,
        }
    }
}

fn parse_bool(value: &Json, key: &str, current: &mut bool) -> Result<()> {
    if let Some(v) = value.get(key) {
        *current = v
            .as_bool()
            .ok_or_else(|| Error::new(format!("invalid lock_screen {key}")))?;
    }
    Ok(())
}

fn parse_u32_range(value: &Json, key: &str, min: u32, max: u32, current: u32) -> Result<u32> {
    let Some(v) = value.get(key) else {
        return Ok(current);
    };
    let n = v
        .as_f64()
        .ok_or_else(|| Error::new(format!("invalid lock_screen {key}")))?;
    if !n.is_finite() || n != n.round() || n < f64::from(min) || n > f64::from(max) {
        return Err(Error::new(format!("invalid lock_screen {key} range")));
    }
    Ok(n as u32)
}

impl LockScreenSettings {
    pub fn json(&self) -> Json {
        let mut v = Json::object();
        v.set("schema", 1)
            .set("sync_os_lock_wallpaper", self.sync_os_lock_wallpaper)
            .set("sync_source", self.sync_source.clone())
            .set("custom_path", self.custom_path.clone())
            .set("custom_poster", self.custom_poster.clone())
            .set("live_standby_enabled", self.live_standby_enabled)
            .set("idle_minutes", f64::from(self.idle_minutes.min(120)))
            .set("hotkey", self.hotkey.clone())
            .set("lock_windows_on_wake", self.lock_windows_on_wake)
            .set("all_monitors", self.all_monitors)
            .set("show_clock", self.show_clock)
            .set("show_date", self.show_date)
            .set("show_weather", self.show_weather)
            .set("show_media", self.show_media)
            .set("show_battery", self.show_battery)
            .set("clock_style", self.clock_style.clone())
            .set("clock_24h", self.clock_24h)
            .set("weather_city", self.weather_city.clone())
            .set("widget_surface", self.widget_surface.clone())
            .set("screensaver_mode", self.screensaver_mode)
            .set("native_live_lock_enabled", self.native_live_lock_enabled)
            .set("native_pause_on_pin", self.native_pause_on_pin)
            .set("fast_boot_launch", self.fast_boot_launch);
        v
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(
            value,
            &[
                "schema",
                "sync_os_lock_wallpaper",
                "sync_source",
                "custom_path",
                "custom_poster",
                "live_standby_enabled",
                "idle_minutes",
                "hotkey",
                "lock_windows_on_wake",
                "all_monitors",
                "show_clock",
                "show_date",
                "show_weather",
                "show_media",
                "show_battery",
                "clock_style",
                "clock_24h",
                "weather_city",
                "widget_surface",
                "screensaver_mode",
                "native_live_lock_enabled",
                "native_pause_on_pin",
                "fast_boot_launch",
            ],
        )?;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported lock_screen schema"));
            }
        }
        let mut out = Self::default();
        parse_bool(value, "sync_os_lock_wallpaper", &mut out.sync_os_lock_wallpaper)?;
        out.sync_source = field(value, "sync_source", &out.sync_source)?;
        if !matches!(out.sync_source.as_str(), "current" | "custom") {
            return Err(Error::new("invalid lock_screen sync_source"));
        }
        out.custom_path = field(value, "custom_path", &out.custom_path)?;
        out.custom_poster = field(value, "custom_poster", &out.custom_poster)?;
        parse_bool(value, "live_standby_enabled", &mut out.live_standby_enabled)?;
        out.idle_minutes =
            parse_u32_range(value, "idle_minutes", 0, 120, u32::from(out.idle_minutes))? as u16;
        out.hotkey = field(value, "hotkey", &out.hotkey)?;
        if out.hotkey.trim().is_empty() {
            out.hotkey = "Ctrl+Alt+L".into();
        }
        parse_bool(value, "lock_windows_on_wake", &mut out.lock_windows_on_wake)?;
        parse_bool(value, "all_monitors", &mut out.all_monitors)?;
        parse_bool(value, "show_clock", &mut out.show_clock)?;
        parse_bool(value, "show_date", &mut out.show_date)?;
        parse_bool(value, "show_weather", &mut out.show_weather)?;
        parse_bool(value, "show_media", &mut out.show_media)?;
        parse_bool(value, "show_battery", &mut out.show_battery)?;
        out.clock_style = field(value, "clock_style", &out.clock_style)?;
        if !LOCK_CLOCK_STYLES.iter().any(|&(id, _)| id == out.clock_style) {
            return Err(Error::new("invalid lock_screen clock_style"));
        }
        parse_bool(value, "clock_24h", &mut out.clock_24h)?;
        out.weather_city = field(value, "weather_city", &out.weather_city)?;
        out.widget_surface = field(value, "widget_surface", &out.widget_surface)?;
        if !LOCK_WIDGET_SURFACES
            .iter()
            .any(|&(id, _)| id == out.widget_surface)
        {
            return Err(Error::new("invalid lock_screen widget_surface"));
        }
        parse_bool(value, "screensaver_mode", &mut out.screensaver_mode)?;
        parse_bool(
            value,
            "native_live_lock_enabled",
            &mut out.native_live_lock_enabled,
        )?;
        parse_bool(value, "native_pause_on_pin", &mut out.native_pause_on_pin)?;
        parse_bool(value, "fast_boot_launch", &mut out.fast_boot_launch)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_screen_settings_roundtrip_and_validation() {
        let mut s = LockScreenSettings::default();
        assert!(s.sync_os_lock_wallpaper);
        assert_eq!(s.sync_source, "current");
        assert!(s.live_standby_enabled);
        assert_eq!(s.idle_minutes, 0);
        assert_eq!(s.hotkey, "Ctrl+Alt+L");
        assert_eq!(s.clock_style, "editorial");
        assert_eq!(s.widget_surface, "clear");
        assert!(!s.native_live_lock_enabled);
        assert!(!s.native_pause_on_pin);
        assert!(s.fast_boot_launch);

        s.sync_source = "custom".into();
        s.custom_path = r"C:\Walls\night.mp4".into();
        s.live_standby_enabled = true;
        s.idle_minutes = 5;
        s.lock_windows_on_wake = true;
        s.clock_style = "mono".into();
        s.clock_24h = true;
        s.widget_surface = "obsidian".into();
        s.weather_city = "Tokyo".into();
        s.native_live_lock_enabled = true;
        s.native_pause_on_pin = true;
        s.fast_boot_launch = false;

        let parsed = LockScreenSettings::parse(&s.json()).unwrap();
        assert_eq!(parsed, s);

        let legacy = Json::parse(
            r#"{"schema":1,"sync_os_lock_wallpaper":true,"sync_source":"current","custom_path":"","custom_poster":"","live_standby_enabled":true,"idle_minutes":0,"hotkey":"Ctrl+Alt+L","lock_windows_on_wake":false,"all_monitors":true,"show_clock":true,"show_date":true,"show_weather":true,"show_media":true,"show_battery":true,"clock_style":"editorial","clock_24h":false,"weather_city":"","widget_surface":"clear","screensaver_mode":false}"#,
        )
        .unwrap();
        let legacy_parsed = LockScreenSettings::parse(&legacy).unwrap();
        assert!(!legacy_parsed.native_live_lock_enabled);
        assert!(!legacy_parsed.native_pause_on_pin);
        assert!(legacy_parsed.fast_boot_launch);

        let mut bad_style = s.json();
        bad_style.set("clock_style", "neon");
        assert!(LockScreenSettings::parse(&bad_style).is_err());

        let mut bad_idle = s.json();
        bad_idle.set("idle_minutes", 500);
        assert!(LockScreenSettings::parse(&bad_idle).is_err());

        let mut bad_src = s.json();
        bad_src.set("sync_source", "other");
        assert!(LockScreenSettings::parse(&bad_src).is_err());
    }
}
