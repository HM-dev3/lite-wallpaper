//! Platform-independent configuration for the 8 bundled animated custom mouse cursor packs.

use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};

/// `(id, display_name, tagline)` for all 8 bundled custom cursor packs.
pub const CURSOR_PACKS: &[(&str, &str, &str)] = &[
    ("azure_chrome", "Azure Chrome", "Liquid metallic animated chrome"),
    ("sakura_petal", "Sakura Aurora", "Luminous animated sakura petals"),
    ("my_melody", "My Melody", "Animated Sanrio bunny set"),
    ("matrix", "Matrix", "Animated digital code rain"),
    ("kagamine_rin", "Kagamine Rin", "Animated chibi pixel Vocaloid"),
    ("cartoon_cat", "Black Cat", "Animated cute black cat & paw"),
    ("floating_pixel", "Floating Pixel", "Crisp retro floating pixel set"),
    ("oss_old_school", "Old School", "Faceted retro obsidian pointer"),
];

fn normalize_pack_id(id: &str) -> &str {
    match id {
        "obsidian" | "katana" => "oss_old_school",
        "liquid_glass" | "neon_prism" => "azure_chrome",
        "halo_orb" | "pulse_chevron" => "sakura_petal",
        "nothing_dot" => "cartoon_cat",
        "cyber_reticle" | "aero_wing" => "matrix",
        "pixel_retro" => "floating_pixel",
        other => other,
    }
}

/// `(name, primary_rgb, accent_rgb)` curated color palettes.
pub const CURSOR_COLOR_PRESETS: &[(&str, u32, u32)] = &[
    ("Pure White", 0xFFFFFF, 0xDCDCDC),
    ("Obsidian", 0x161618, 0xFFFFFF),
    ("Ice Cyan", 0xF2FCFF, 0x38D9FF),
    ("Electric Violet", 0xF6F2FF, 0x9C6BFF),
    ("Emerald", 0xF0FFF8, 0x2CE69B),
    ("Crimson", 0xFFF2F4, 0xFF4757),
    ("Solar Amber", 0xFFFBF0, 0xFFB020),
    ("Rose Neon", 0xFFF2F9, 0xFF55A3),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorSettings {
    pub enabled: bool,
    pub pack: String,
    pub size_px: u16,
    pub text_size_pct: u8,
    pub custom_dir: String,
    pub primary_rgb: u32,
    pub accent_rgb: u32,
    pub outline_width: u8,
    pub reactive_click_shapes: bool,
    pub click_ripple: bool,
    pub glow_pct: u8,
    pub cursor_trail: bool,
}

impl Default for CursorSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            pack: "sakura_petal".into(),
            size_px: 40,
            text_size_pct: 75,
            custom_dir: String::new(),
            primary_rgb: 0xFFFFFF,
            accent_rgb: 0x38D9FF,
            outline_width: 2,
            reactive_click_shapes: true,
            click_ripple: true,
            glow_pct: 45,
            cursor_trail: false,
        }
    }
}

fn parse_bool(value: &Json, key: &str, current: &mut bool) -> Result<()> {
    if let Some(v) = value.get(key) {
        *current = v
            .as_bool()
            .ok_or_else(|| Error::new(format!("invalid cursor {key}")))?;
    }
    Ok(())
}

fn parse_u32_range(value: &Json, key: &str, min: u32, max: u32, current: u32) -> Result<u32> {
    let Some(v) = value.get(key) else {
        return Ok(current);
    };
    let n = v
        .as_f64()
        .ok_or_else(|| Error::new(format!("invalid cursor {key}")))?;
    if !n.is_finite() || n != n.round() || n < f64::from(min) || n > f64::from(max) {
        return Err(Error::new(format!("invalid cursor {key} range")));
    }
    Ok(n as u32)
}

impl CursorSettings {
    pub fn json(&self) -> Json {
        let mut v = Json::object();
        v.set("schema", 1)
            .set("enabled", self.enabled)
            .set("pack", self.pack.clone())
            .set("size_px", f64::from(self.size_px.clamp(24, 64)))
            .set("text_size_pct", f64::from(self.text_size_pct.clamp(50, 100)))
            .set("custom_dir", self.custom_dir.clone())
            .set("primary_rgb", f64::from(self.primary_rgb & 0x00FF_FFFF))
            .set("accent_rgb", f64::from(self.accent_rgb & 0x00FF_FFFF))
            .set("outline_width", f64::from(self.outline_width.min(3)))
            .set("reactive_click_shapes", self.reactive_click_shapes)
            .set("click_ripple", self.click_ripple)
            .set("glow_pct", f64::from(self.glow_pct.min(100)))
            .set("cursor_trail", self.cursor_trail);
        v
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(
            value,
            &[
                "schema",
                "enabled",
                "pack",
                "size_px",
                "text_size_pct",
                "custom_dir",
                "primary_rgb",
                "accent_rgb",
                "outline_width",
                "reactive_click_shapes",
                "click_ripple",
                "glow_pct",
                "cursor_trail",
            ],
        )?;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported cursor schema"));
            }
        }
        let mut out = Self::default();
        parse_bool(value, "enabled", &mut out.enabled)?;
        let raw_pack = field(value, "pack", &out.pack)?;
        out.pack = normalize_pack_id(&raw_pack).into();
        if out.pack != "native"
            && out.pack != "custom"
            && !CURSOR_PACKS.iter().any(|&(id, _, _)| id == out.pack)
        {
            return Err(Error::new("invalid cursor pack"));
        }
        out.size_px = parse_u32_range(value, "size_px", 24, 64, u32::from(out.size_px))? as u16;
        out.text_size_pct = parse_u32_range(
            value,
            "text_size_pct",
            50,
            100,
            u32::from(out.text_size_pct),
        )? as u8;
        out.custom_dir = field(value, "custom_dir", &out.custom_dir)?;
        out.primary_rgb = parse_u32_range(value, "primary_rgb", 0, 0x00FF_FFFF, out.primary_rgb)?;
        out.accent_rgb = parse_u32_range(value, "accent_rgb", 0, 0x00FF_FFFF, out.accent_rgb)?;
        out.outline_width =
            parse_u32_range(value, "outline_width", 0, 3, u32::from(out.outline_width))? as u8;
        parse_bool(
            value,
            "reactive_click_shapes",
            &mut out.reactive_click_shapes,
        )?;
        parse_bool(value, "click_ripple", &mut out.click_ripple)?;
        out.glow_pct = parse_u32_range(value, "glow_pct", 0, 100, u32::from(out.glow_pct))? as u8;
        parse_bool(value, "cursor_trail", &mut out.cursor_trail)?;
        Ok(out)
    }

    pub fn pack_display_name(pack_id: &str) -> &'static str {
        let norm = normalize_pack_id(pack_id);
        match norm {
            "native" => "Windows Native",
            "custom" => "Custom Folder",
            _ => CURSOR_PACKS
                .iter()
                .find(|&&(id, _, _)| id == norm)
                .map_or("Azure Chrome", |&(_, name, _)| name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_packs_and_settings_roundtrip() {
        assert_eq!(CURSOR_PACKS.len(), 8);
        assert_eq!(CURSOR_COLOR_PRESETS.len(), 8);
        let mut s = CursorSettings::default();
        assert!(s.enabled);
        assert_eq!(s.pack, "sakura_petal");
        assert_eq!(s.size_px, 40);
        assert!(s.reactive_click_shapes);
        assert_eq!(s.glow_pct, 45);
        s.enabled = true;
        s.pack = "sakura_petal".into();
        s.size_px = 48;
        s.primary_rgb = 0xF6F2FF;
        s.accent_rgb = 0x9C6BFF;
        s.outline_width = 3;
        s.reactive_click_shapes = true;
        s.click_ripple = false;
        s.glow_pct = 80;
        s.cursor_trail = true;
        assert_eq!(CursorSettings::parse(&s.json()).unwrap(), s);

        // Legacy procedural IDs migrate cleanly without erroring.
        for (legacy, expected) in [
            ("obsidian", "oss_old_school"),
            ("liquid_glass", "azure_chrome"),
            ("halo_orb", "sakura_petal"),
            ("nothing_dot", "cartoon_cat"),
            ("cyber_reticle", "matrix"),
            ("pixel_retro", "floating_pixel"),
        ] {
            let mut j = s.json();
            j.set("pack", legacy);
            assert_eq!(CursorSettings::parse(&j).unwrap().pack, expected);
        }

        let mut bad_pack = s.json();
        bad_pack.set("pack", "banana");
        assert!(CursorSettings::parse(&bad_pack).is_err());

        let mut bad_size = s.json();
        bad_size.set("size_px", 120);
        assert!(CursorSettings::parse(&bad_size).is_err());

        let mut bad_glow = s.json();
        bad_glow.set("glow_pct", 101);
        assert!(CursorSettings::parse(&bad_glow).is_err());
    }

    #[test]
    fn native_custom_and_text_size_settings_roundtrip() {
        let mut s = CursorSettings::default();
        assert_eq!(s.text_size_pct, 75);
        assert!(s.custom_dir.is_empty());

        s.pack = "native".into();
        s.text_size_pct = 55;
        assert_eq!(CursorSettings::parse(&s.json()).unwrap(), s);
        assert_eq!(CursorSettings::pack_display_name("native"), "Windows Native");

        s.pack = "custom".into();
        s.custom_dir = r"C:\Cursors\Minimal".into();
        s.text_size_pct = 100;
        assert_eq!(CursorSettings::parse(&s.json()).unwrap(), s);
        assert_eq!(CursorSettings::pack_display_name("custom"), "Custom Folder");

        let mut bad_text_low = s.json();
        bad_text_low.set("text_size_pct", 49);
        assert!(CursorSettings::parse(&bad_text_low).is_err());

        let mut bad_text_high = s.json();
        bad_text_high.set("text_size_pct", 101);
        assert!(CursorSettings::parse(&bad_text_high).is_err());

        // Legacy JSON missing text_size_pct and custom_dir defaults cleanly.
        let mut legacy = Json::object();
        legacy
            .set("schema", 1)
            .set("enabled", true)
            .set("pack", "matrix")
            .set("size_px", 40);
        let parsed = CursorSettings::parse(&legacy).unwrap();
        assert_eq!(parsed.text_size_pct, 75);
        assert_eq!(parsed.custom_dir, "");
    }
}
