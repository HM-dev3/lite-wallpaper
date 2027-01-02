//! Platform-independent Windows File Explorer Crystal glass customization configuration
//! (adjustable blur, tint opacity, corner radius, drive storage bar shape, icon/card framing).

use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};

pub const EXPLORER_STYLES: &[(&str, &str)] = &[("clear", "Crystal")];

pub const EXPLORER_DRIVE_SHAPES: &[(&str, &str)] = &[
    ("pill", "Capsule"),
    ("segmented", "Segmented"),
    ("minimal", "Hairline"),
    ("angled", "Chamfer"),
    ("native", "Classic"),
];

pub const EXPLORER_ICON_STYLES: &[(&str, &str)] = &[("native", "Default"), ("pill", "Pill")];

pub const GLASS_APP_BACKDROPS: &[(&str, &str)] = &[
    ("acrylic", "Acrylic"),
    ("mica", "Mica"),
    ("tabbed", "Tabbed"),
];

pub const MAX_CUSTOM_GLASS_APPS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomGlassAppRule {
    pub exe: String,
    pub backdrop: String,
    pub opacity_pct: u8,
}

impl CustomGlassAppRule {
    pub fn normalize(exe: &str, backdrop: &str, opacity_pct: u8) -> Result<Self> {
        let trimmed = exe.trim().to_ascii_lowercase();
        if trimmed.is_empty()
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains("..")
            || trimmed.contains(':')
        {
            return Err(Error::new("Enter an executable filename like notepad.exe"));
        }
        let normalized_exe = if trimmed.ends_with(".exe") {
            trimmed
        } else {
            format!("{trimmed}.exe")
        };
        let bd = backdrop.trim().to_ascii_lowercase();
        if !GLASS_APP_BACKDROPS.iter().any(|&(id, _)| id == bd) {
            return Err(Error::new("Invalid glass backdrop mode"));
        }
        Ok(Self {
            exe: normalized_exe,
            backdrop: bd,
            opacity_pct: opacity_pct.clamp(55, 100),
        })
    }

    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("exe", self.exe.clone())
            .set("backdrop", self.backdrop.clone())
            .set("opacity_pct", f64::from(self.opacity_pct.clamp(55, 100)));
        obj
    }

    pub fn parse(value: &Json) -> Result<Self> {
        let exe = value
            .get("exe")
            .and_then(Json::as_str)
            .ok_or_else(|| Error::new("invalid custom_glass_apps exe"))?;
        let bd = value
            .get("backdrop")
            .and_then(Json::as_str)
            .unwrap_or("acrylic");
        let op = value
            .get("opacity_pct")
            .and_then(Json::as_f64)
            .filter(|n| n.is_finite())
            .map(|n| n.round().clamp(55.0, 100.0) as u8)
            .unwrap_or(92);
        Self::normalize(exe, bd, op)
    }
}

const LEGACY_EXPLORER_STYLES: &[&str] = &["clear", "glass", "mica", "bento", "obsidian", "frame"];
const LEGACY_ICON_STYLES: &[&str] = &["native", "pill", "framed", "monochrome", "sharp"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerSettings {
    pub enabled: bool,
    pub style: String,
    pub blur_amount: u8,
    pub opacity: u8,
    pub corner_radius: u16,
    pub drive_shape: String,
    pub icon_style: String,
    pub clean_scrollbars: bool,
    pub hide_command_dividers: bool,
    pub compact_tabs: bool,
    pub win11_xaml_tap: bool,
    pub custom_glass_apps: Vec<CustomGlassAppRule>,
}

impl Default for ExplorerSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            style: "clear".into(),
            blur_amount: 16,
            opacity: 14,
            corner_radius: 20,
            drive_shape: "segmented".into(),
            icon_style: "pill".into(),
            clean_scrollbars: true,
            hide_command_dividers: true,
            compact_tabs: true,
            win11_xaml_tap: true,
            custom_glass_apps: Vec::new(),
        }
    }
}

pub fn explorer_style_code(_style: &str) -> u32 {
    0
}

pub fn explorer_drive_shape_code(shape: &str) -> u32 {
    match shape {
        "native" => 0,
        "pill" => 1,
        "segmented" => 2,
        "minimal" => 3,
        "angled" => 4,
        _ => 1,
    }
}

pub fn explorer_icon_style_code(icon: &str) -> u32 {
    match icon {
        "native" => 0,
        "pill" => 1,
        _ => 1,
    }
}

fn parse_bool(value: &Json, key: &str, current: &mut bool) -> Result<()> {
    if let Some(v) = value.get(key) {
        *current = v
            .as_bool()
            .ok_or_else(|| Error::new(format!("invalid explorer {key}")))?;
    }
    Ok(())
}

fn parse_u32_range(value: &Json, key: &str, min: u32, max: u32, current: u32) -> Result<u32> {
    let Some(v) = value.get(key) else {
        return Ok(current);
    };
    let n = v
        .as_f64()
        .ok_or_else(|| Error::new(format!("invalid explorer {key}")))?;
    if !n.is_finite() || n != n.round() || n < f64::from(min) || n > f64::from(max) {
        return Err(Error::new(format!("invalid explorer {key} range")));
    }
    Ok(n as u32)
}

impl ExplorerSettings {
    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("enabled", self.enabled)
            .set("style", "clear")
            .set("blur_amount", f64::from(self.blur_amount.min(40)))
            .set("opacity", f64::from(self.opacity.min(100)))
            .set("corner_radius", f64::from(self.corner_radius.min(20)))
            .set("drive_shape", self.drive_shape.clone())
            .set("icon_style", self.icon_style.clone())
            .set("clean_scrollbars", self.clean_scrollbars)
            .set("hide_command_dividers", self.hide_command_dividers)
            .set("compact_tabs", self.compact_tabs)
            .set("win11_xaml_tap", self.win11_xaml_tap);
        if !self.custom_glass_apps.is_empty() {
            let arr = self
                .custom_glass_apps
                .iter()
                .take(MAX_CUSTOM_GLASS_APPS)
                .map(CustomGlassAppRule::json)
                .collect::<Vec<_>>();
            value.set("custom_glass_apps", Json::Array(arr));
        }
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(
            value,
            &[
                "schema",
                "enabled",
                "style",
                "blur_amount",
                "opacity",
                "corner_radius",
                "drive_shape",
                "font_style", // Silently accepted and ignored for legacy config compatibility.
                "icon_style",
                "clean_scrollbars",
                "hide_command_dividers",
                "compact_tabs",
                "win11_xaml_tap",
                "custom_glass_apps",
            ],
        )?;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported explorer schema"));
            }
        }
        let mut out = Self::default();
        parse_bool(value, "enabled", &mut out.enabled)?;
        let raw_style = field(value, "style", &out.style)?;
        if !LEGACY_EXPLORER_STYLES.contains(&raw_style.as_str()) {
            return Err(Error::new("invalid explorer style"));
        }
        out.style = "clear".into();
        out.blur_amount =
            parse_u32_range(value, "blur_amount", 0, 40, u32::from(out.blur_amount))? as u8;
        out.opacity = parse_u32_range(value, "opacity", 0, 100, u32::from(out.opacity))? as u8;
        out.corner_radius =
            parse_u32_range(value, "corner_radius", 0, 20, u32::from(out.corner_radius))? as u16;
        out.drive_shape = field(value, "drive_shape", &out.drive_shape)?;
        if !EXPLORER_DRIVE_SHAPES
            .iter()
            .any(|&(id, _)| id == out.drive_shape)
        {
            return Err(Error::new("invalid explorer drive_shape"));
        }
        let raw_icon = field(value, "icon_style", &out.icon_style)?;
        if !LEGACY_ICON_STYLES.contains(&raw_icon.as_str()) {
            return Err(Error::new("invalid explorer icon_style"));
        }
        out.icon_style = if raw_icon == "native" {
            "native".into()
        } else {
            "pill".into()
        };
        parse_bool(value, "clean_scrollbars", &mut out.clean_scrollbars)?;
        parse_bool(
            value,
            "hide_command_dividers",
            &mut out.hide_command_dividers,
        )?;
        parse_bool(value, "compact_tabs", &mut out.compact_tabs)?;
        parse_bool(value, "win11_xaml_tap", &mut out.win11_xaml_tap)?;
        if let Some(apps_val) = value.get("custom_glass_apps") {
            let items = apps_val
                .as_array()
                .ok_or_else(|| Error::new("invalid explorer custom_glass_apps"))?;
            for item in items.iter().take(MAX_CUSTOM_GLASS_APPS) {
                if let Ok(rule) = CustomGlassAppRule::parse(item) {
                    if !out.custom_glass_apps.iter().any(|r| r.exe == rule.exe) {
                        out.custom_glass_apps.push(rule);
                    }
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_settings_roundtrip_and_legacy_migration() {
        let mut s = ExplorerSettings::default();
        assert!(s.enabled);
        assert_eq!(s.style, "clear");
        assert_eq!(s.blur_amount, 16);
        assert_eq!(s.opacity, 14);
        assert_eq!(s.corner_radius, 20);
        assert_eq!(s.drive_shape, "segmented");
        assert_eq!(s.icon_style, "pill");
        assert!(s.clean_scrollbars && s.hide_command_dividers && s.compact_tabs);
        assert_eq!(EXPLORER_STYLES, &[("clear", "Crystal")]);
        assert_eq!(EXPLORER_ICON_STYLES, &[("native", "Default"), ("pill", "Pill")]);

        for (shape, code) in [
            ("native", 0),
            ("pill", 1),
            ("segmented", 2),
            ("minimal", 3),
            ("angled", 4),
        ] {
            s.drive_shape = shape.into();
            assert_eq!(explorer_drive_shape_code(shape), code);
            assert_eq!(
                ExplorerSettings::parse(&s.json()).unwrap().drive_shape,
                shape
            );
        }
        for (icon, code) in [("native", 0), ("pill", 1)] {
            s.icon_style = icon.into();
            assert_eq!(explorer_icon_style_code(icon), code);
            assert_eq!(ExplorerSettings::parse(&s.json()).unwrap().icon_style, icon);
        }

        s.blur_amount = 34;
        s.opacity = 28;
        s.corner_radius = 16;
        s.compact_tabs = true;
        let roundtrip = ExplorerSettings::parse(&s.json()).unwrap();
        assert_eq!(roundtrip, s);
        assert!(s.json().get("font_style").is_none());

        // Legacy configs migrate cleanly to Crystal + Pill and ignore font_style.
        for legacy_style in ["glass", "mica", "bento", "obsidian", "frame", "clear"] {
            let mut j = s.json();
            j.set("style", legacy_style);
            j.set("font_style", "bold");
            j.set("icon_style", "framed");
            let parsed = ExplorerSettings::parse(&j).unwrap();
            assert_eq!(parsed.style, "clear");
            assert_eq!(parsed.icon_style, "pill");
            assert_eq!(explorer_style_code(&parsed.style), 0);
        }
        for legacy_icon in ["framed", "monochrome", "sharp"] {
            let mut j = s.json();
            j.set("icon_style", legacy_icon);
            assert_eq!(ExplorerSettings::parse(&j).unwrap().icon_style, "pill");
        }

        let mut bad_style = s.json();
        bad_style.set("style", "neon");
        assert!(ExplorerSettings::parse(&bad_style).is_err());

        let mut bad_blur = s.json();
        bad_blur.set("blur_amount", 41);
        assert!(ExplorerSettings::parse(&bad_blur).is_err());

        let mut bad_drive = s.json();
        bad_drive.set("drive_shape", "circle");
        assert!(ExplorerSettings::parse(&bad_drive).is_err());

        let mut bad_icon = s.json();
        bad_icon.set("icon_style", "glossy");
        assert!(ExplorerSettings::parse(&bad_icon).is_err());

        let mut bad_r = s.json();
        bad_r.set("corner_radius", 25);
        assert!(ExplorerSettings::parse(&bad_r).is_err());

        // Custom per-app glass rules normalize, clamp, roundtrip, and stay backward compatible.
        let r1 = CustomGlassAppRule::normalize("Notepad", "acrylic", 40).unwrap();
        assert_eq!(r1.exe, "notepad.exe");
        assert_eq!(r1.backdrop, "acrylic");
        assert_eq!(r1.opacity_pct, 55);
        assert!(CustomGlassAppRule::normalize("../bad.exe", "mica", 80).is_err());
        assert!(CustomGlassAppRule::normalize("foo.exe", "neon", 80).is_err());
        let mut with_apps = ExplorerSettings::default();
        assert!(with_apps.json().get("custom_glass_apps").is_none());
        with_apps.custom_glass_apps.push(r1.clone());
        let parsed = ExplorerSettings::parse(&with_apps.json()).unwrap();
        assert_eq!(parsed.custom_glass_apps, vec![r1]);
    }
}
