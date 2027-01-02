//! Platform-independent Windows 11 Start Menu customization configuration,
//! mode normalization, and JSON validation shared between runtime, UI, and tests.

use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};

pub const START_MENU_THEMES: &[(&str, &str)] = &[
    ("bento", "Bento"),
    ("glass", "Frosted"),
    ("clear", "Crystal"),
    ("docked", "Docked"),
    ("frame", "Wireframe"),
    ("obsidian", "Obsidian"),
];

pub const START_MENU_SIZES: &[(&str, &str)] = &[
    ("compact", "Compact"),
    ("standard", "Standard"),
    ("wide", "Wide"),
];

/// Schema 2 keeps the footer (Account + Power) visible under the Minimal preset.
/// Older configs from the schema 1 Minimal preset saved `hide_footer = true`.
pub const START_MENU_SCHEMA: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartMenuSettings {
    pub enabled: bool,
    pub style: String,
    pub opacity: u8,
    pub corner_radius: u16,
    pub size: String,
    pub hide_recommended: bool,
    pub hide_all_apps: bool,
    pub hide_search: bool,
    pub hide_footer: bool,
    pub win11_xaml_tap: bool,
    pub float_gap: u16,
    pub power_buttons: bool,
}

impl Default for StartMenuSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            style: "clear".into(),
            opacity: 0,
            corner_radius: 28,
            size: "compact".into(),
            hide_recommended: true,
            hide_all_apps: true,
            hide_search: false,
            hide_footer: false,
            win11_xaml_tap: true,
            float_gap: 0,
            power_buttons: false,
        }
    }
}

pub fn start_menu_style_code(style: &str) -> u32 {
    match style {
        "glass" | "frosted" => 1,
        "docked" => 2,
        "bento" | "floating" | "prism" => 3,
        "frame" | "nothing" => 4,
        "obsidian" => 5,
        _ => 0,
    }
}

pub fn start_menu_size_code(size: &str) -> u32 {
    match size {
        "standard" => 1,
        "wide" => 2,
        _ => 0,
    }
}

fn parse_bool(value: &Json, key: &str, current: &mut bool) -> Result<()> {
    if let Some(v) = value.get(key) {
        *current = v
            .as_bool()
            .ok_or_else(|| Error::new(format!("invalid start_menu {key}")))?;
    }
    Ok(())
}

fn parse_u32_range(value: &Json, key: &str, min: u32, max: u32, current: u32) -> Result<u32> {
    let Some(v) = value.get(key) else {
        return Ok(current);
    };
    let n = v
        .as_f64()
        .ok_or_else(|| Error::new(format!("invalid start_menu {key}")))?;
    if !n.is_finite() || n != n.round() || n < f64::from(min) || n > f64::from(max) {
        return Err(Error::new(format!("invalid start_menu {key} range")));
    }
    Ok(n as u32)
}

impl StartMenuSettings {
    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("schema", START_MENU_SCHEMA)
            .set("enabled", self.enabled)
            .set("style", self.style.clone())
            .set("opacity", f64::from(self.opacity))
            .set("corner_radius", f64::from(self.corner_radius))
            .set("size", self.size.clone())
            .set("hide_recommended", self.hide_recommended)
            .set("hide_all_apps", self.hide_all_apps)
            .set("hide_search", self.hide_search)
            .set("hide_footer", self.hide_footer)
            .set("win11_xaml_tap", self.win11_xaml_tap)
            .set("float_gap", f64::from(self.float_gap.min(24)))
            .set("power_buttons", self.power_buttons);
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(
            value,
            &[
                "schema",
                "enabled",
                "style",
                "opacity",
                "corner_radius",
                "size",
                "hide_recommended",
                "hide_all_apps",
                "hide_search",
                "hide_footer",
                "win11_xaml_tap",
                "float_gap",
                "power_buttons",
            ],
        )?;
        let mut legacy_schema = false;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema == 1.0 {
                legacy_schema = true;
            } else if schema != f64::from(START_MENU_SCHEMA) {
                return Err(Error::new("unsupported start_menu schema"));
            }
        }
        let mut out = Self::default();
        parse_bool(value, "enabled", &mut out.enabled)?;
        out.style = field(value, "style", &out.style)?;
        out.style = match out.style.as_str() {
            "floating" | "prism" => "bento".into(),
            "nothing" => "frame".into(),
            "frosted" => "glass".into(),
            _ => out.style,
        };
        if !START_MENU_THEMES.iter().any(|&(id, _)| id == out.style) {
            return Err(Error::new("invalid start_menu style"));
        }
        out.opacity = parse_u32_range(value, "opacity", 0, 100, u32::from(out.opacity))? as u8;
        out.corner_radius =
            parse_u32_range(value, "corner_radius", 0, 28, u32::from(out.corner_radius))? as u16;
        out.size = field(value, "size", &out.size)?;
        if !START_MENU_SIZES.iter().any(|&(id, _)| id == out.size) {
            return Err(Error::new("invalid start_menu size"));
        }
        parse_bool(value, "hide_recommended", &mut out.hide_recommended)?;
        parse_bool(value, "hide_all_apps", &mut out.hide_all_apps)?;
        parse_bool(value, "hide_search", &mut out.hide_search)?;
        parse_bool(value, "hide_footer", &mut out.hide_footer)?;
        parse_bool(value, "win11_xaml_tap", &mut out.win11_xaml_tap)?;
        out.float_gap =
            parse_u32_range(value, "float_gap", 0, 24, u32::from(out.float_gap))? as u16;
        parse_bool(value, "power_buttons", &mut out.power_buttons)?;
        // Migrate the old Minimal preset, which hid the Start Menu footer (issue #58).
        if legacy_schema
            && out.size == "compact"
            && out.hide_recommended
            && out.hide_all_apps
            && !out.hide_search
            && out.hide_footer
        {
            out.hide_footer = false;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_menu_settings_roundtrip_and_validation() {
        let mut s = StartMenuSettings::default();
        assert!(s.enabled);
        assert_eq!(s.style, "clear");
        assert_eq!(s.opacity, 0);
        assert_eq!(s.corner_radius, 28);
        assert_eq!(s.size, "compact");
        assert!(s.hide_recommended);
        assert!(s.hide_all_apps);
        assert!(!s.hide_search);
        assert!(!s.hide_footer);
        assert!(s.win11_xaml_tap);

        for (style, code) in [
            ("clear", 0),
            ("glass", 1),
            ("docked", 2),
            ("bento", 3),
            ("frame", 4),
            ("obsidian", 5),
        ] {
            s.style = style.into();
            assert_eq!(StartMenuSettings::parse(&s.json()).unwrap().style, style);
            assert_eq!(start_menu_style_code(style), code);
        }

        for (legacy, mapped) in [
            ("floating", "bento"),
            ("prism", "bento"),
            ("nothing", "frame"),
            ("frosted", "glass"),
        ] {
            let mut j = s.json();
            j.set("style", legacy);
            assert_eq!(StartMenuSettings::parse(&j).unwrap().style, mapped);
        }

        s.style = "glass".into();
        s.opacity = 35;
        s.corner_radius = 24;
        s.size = "wide".into();
        s.hide_search = true;
        s.hide_footer = true;
        s.float_gap = 12;
        s.power_buttons = true;

        let parsed = StartMenuSettings::parse(&s.json()).unwrap();
        assert_eq!(parsed, s);

        let mut bad_gap = s.json();
        bad_gap.set("float_gap", 25);
        assert!(StartMenuSettings::parse(&bad_gap).is_err());

        let mut bad_style = s.json();
        bad_style.set("style", "neon");
        assert!(StartMenuSettings::parse(&bad_style).is_err());

        let mut bad_size = s.json();
        bad_size.set("size", "huge");
        assert!(StartMenuSettings::parse(&bad_size).is_err());

        let mut bad_radius = s.json();
        bad_radius.set("corner_radius", 60);
        assert!(StartMenuSettings::parse(&bad_radius).is_err());
    }

    #[test]
    fn legacy_minimal_preset_restores_power_footer() {
        let mut legacy = StartMenuSettings {
            size: "compact".into(),
            hide_recommended: true,
            hide_all_apps: true,
            hide_search: false,
            hide_footer: true,
            ..StartMenuSettings::default()
        }
        .json();
        legacy.set("schema", 1);
        let migrated = StartMenuSettings::parse(&legacy).unwrap();
        assert!(!migrated.hide_footer);
        assert_eq!(migrated.json().get("schema").and_then(Json::as_f64), Some(2.0));

        // Explicitly hiding the footer outside the Minimal preset is kept.
        let mut explicit = StartMenuSettings {
            style: "bento".into(),
            hide_recommended: false,
            hide_footer: true,
            ..StartMenuSettings::default()
        }
        .json();
        explicit.set("schema", 1);
        assert!(StartMenuSettings::parse(&explicit).unwrap().hide_footer);

        // Schema 2 always keeps the user's current choice, including the preset.
        let current = StartMenuSettings {
            size: "compact".into(),
            hide_recommended: true,
            hide_all_apps: true,
            hide_footer: true,
            ..StartMenuSettings::default()
        };
        assert!(StartMenuSettings::parse(&current.json()).unwrap().hide_footer);
    }
}
