//! Platform-independent Windows 11 Start Menu customization configuration,
//! mode normalization, and JSON validation shared between runtime, UI, and tests.

use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};

pub const START_MENU_THEMES: &[(&str, &str)] = &[
    ("clear", "Clear"),
    ("glass", "Glass"),
    ("prism", "Prism"),
];

pub const START_MENU_SIZES: &[(&str, &str)] = &[
    ("compact", "Compact"),
    ("standard", "Standard"),
    ("wide", "Wide"),
];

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
}

impl Default for StartMenuSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            style: "glass".into(),
            opacity: 0,
            corner_radius: 28,
            size: "compact".into(),
            hide_recommended: true,
            hide_all_apps: true,
            hide_search: false,
            hide_footer: false,
            win11_xaml_tap: true,
        }
    }
}

pub fn start_menu_style_code(style: &str) -> u32 {
    match style {
        "glass" => 1,
        "prism" | "obsidian" => 2,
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
            .set("schema", 1)
            .set("enabled", self.enabled)
            .set("style", self.style.clone())
            .set("opacity", f64::from(self.opacity))
            .set("corner_radius", f64::from(self.corner_radius))
            .set("size", self.size.clone())
            .set("hide_recommended", self.hide_recommended)
            .set("hide_all_apps", self.hide_all_apps)
            .set("hide_search", self.hide_search)
            .set("hide_footer", self.hide_footer)
            .set("win11_xaml_tap", self.win11_xaml_tap);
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
            ],
        )?;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported start_menu schema"));
            }
        }
        let mut out = Self::default();
        parse_bool(value, "enabled", &mut out.enabled)?;
        out.style = field(value, "style", &out.style)?;
        if out.style == "obsidian" {
            out.style = "prism".into();
        }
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
        assert_eq!(s.style, "glass");
        assert_eq!(s.opacity, 0);
        assert_eq!(s.corner_radius, 28);
        assert_eq!(s.size, "compact");
        assert!(s.hide_recommended);
        assert!(s.hide_all_apps);
        assert!(!s.hide_search);
        assert!(!s.hide_footer);
        assert!(s.win11_xaml_tap);

        s.style = "prism".into();
        assert_eq!(StartMenuSettings::parse(&s.json()).unwrap().style, "prism");

        let mut legacy = s.json();
        legacy.set("style", "obsidian");
        assert_eq!(StartMenuSettings::parse(&legacy).unwrap().style, "prism");
        assert_eq!(start_menu_style_code("prism"), 2);
        assert_eq!(start_menu_style_code("obsidian"), 2);

        s.style = "glass".into();
        s.opacity = 35;
        s.corner_radius = 24;
        s.size = "wide".into();
        s.hide_search = true;
        s.hide_footer = true;

        let parsed = StartMenuSettings::parse(&s.json()).unwrap();
        assert_eq!(parsed, s);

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
}
