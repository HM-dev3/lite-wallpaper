//! Platform-independent taskbar transparency configuration, style resolution,
//! and ABGR color conversion shared between runtime, UI, and tests.

use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};

pub const TASKBAR_STYLES: &[&str] = &[
    "normal", "clear", "pill", "islands", "smooth", "shelf", "notch", "dock", "unified", "frame",
    "rail", "prism", "nothing", "tiles", "blur", "acrylic", "tinted", "opaque",
];
pub const UI_TASKBAR_STYLES: &[(&str, &str)] = &[
    ("clear", "Clear"),
    ("dock", "Unified"),
    ("tiles", "Tiles"),
    ("islands", "Smooth"),
    ("shelf", "Shelf"),
    ("notch", "Notch"),
];
pub const MAXIMIZED_STYLES: &[&str] = &["same", "normal", "acrylic", "blur", "opaque", "clear"];
pub const START_MENU_STYLES: &[&str] = &["same", "normal", "acrylic", "blur"];

pub const TINT_PRESETS: &[(&str, u32)] = &[
    ("Dark", 0x101010),
    ("Light", 0xF0F0F0),
    ("Slate", 0x1E2228),
];

pub const SIMPLE_TINTS: &[(&str, u32)] = TINT_PRESETS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskbarSettings {
    pub enabled: bool,
    pub style: String,
    pub opacity: u8,
    pub tint_rgb: u32,
    pub use_accent_color: bool,
    pub hide_border: bool,
    pub floating: bool,
    pub margin_x: u16,
    pub margin_y: u16,
    pub corner_radius: u16,
    pub maximized_style: String,
    pub start_menu_style: String,
    pub all_monitors: bool,
    pub win11_xaml_tap: bool,
    pub rim_intensity: u8,
    pub adaptive_frost: bool,
    pub compact_height: bool,
}

impl Default for TaskbarSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            style: "tiles".into(),
            opacity: 0,
            tint_rgb: 0x000000,
            use_accent_color: false,
            hide_border: true,
            floating: false,
            margin_x: 14,
            margin_y: 4,
            corner_radius: 0,
            maximized_style: "same".into(),
            start_menu_style: "same".into(),
            all_monitors: true,
            win11_xaml_tap: true,
            rim_intensity: 100,
            adaptive_frost: true,
            compact_height: true,
        }
    }
}

/// Resolves the active taskbar backdrop style considering maximized window state.
/// Start menu no longer alters the taskbar appearance.
pub fn effective_style(
    settings: &TaskbarSettings,
    maximized: bool,
    _start_open: bool,
    _windows_build: u32,
) -> &str {
    if !settings.enabled {
        return "normal";
    }
    if maximized && settings.maximized_style != "same" {
        "opaque"
    } else {
        match settings.style.as_str() {
            "clear" | "dock" | "tiles" | "islands" | "shelf" | "notch" => {
                settings.style.as_str()
            }
            "smooth" => "islands",
            "pill" | "rail" | "prism" | "unified" => "dock",
            "frame" | "nothing" => "tiles",
            _ => "clear",
        }
    }
}

/// Converts a `0xRRGGBB` tint and `0..=100` opacity percentage into Windows
/// `ACCENT_POLICY.GradientColor` (`0xAABBGGRR`) for the requested style.
pub fn accent_abgr(rgb: u32, opacity_pct: u8, style: &str) -> u32 {
    if style == "normal" {
        return 0;
    }
    let rgb = rgb & 0x00FF_FFFF;
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    let bgr = (b << 16) | (g << 8) | r;
    if style == "opaque" {
        return 0xFF00_0000 | bgr;
    }
    let pct = opacity_pct.min(100);
    if pct == 0 {
        return 0;
    }
    let alpha = (u32::from(pct) * 255 + 50) / 100;
    (alpha << 24) | bgr
}

/// Converts a `0xRRGGBB` tint and `0..=100` opacity percentage into Windows 11
/// XAML `ARGB` (`0xAARRGGBB`) for `SolidColorBrush`.
pub fn taskbar_tint_argb(tint_rgb: u32, opacity: u8, style: &str) -> u32 {
    if style == "normal" {
        return 0;
    }
    let rgb = tint_rgb & 0x00FF_FFFF;
    if style == "opaque" {
        return 0xFF00_0000 | rgb;
    }
    let pct = opacity.min(100);
    if pct == 0 {
        return 0;
    }
    let alpha = (u32::from(pct) * 255 + 50) / 100;
    (alpha << 24) | rgb
}

fn parse_bool(value: &Json, key: &str, current: &mut bool) -> Result<()> {
    if let Some(v) = value.get(key) {
        *current = v
            .as_bool()
            .ok_or_else(|| Error::new(format!("invalid taskbar {key}")))?;
    }
    Ok(())
}

fn parse_u32_range(value: &Json, key: &str, min: u32, max: u32, current: u32) -> Result<u32> {
    let Some(v) = value.get(key) else {
        return Ok(current);
    };
    let n = v
        .as_f64()
        .ok_or_else(|| Error::new(format!("invalid taskbar {key}")))?;
    if !n.is_finite() || n != n.round() || n < f64::from(min) || n > f64::from(max) {
        return Err(Error::new(format!("invalid taskbar {key} range")));
    }
    Ok(n as u32)
}

impl TaskbarSettings {
    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("enabled", self.enabled)
            .set("style", self.style.clone())
            .set("opacity", f64::from(self.opacity))
            .set("tint_rgb", f64::from(self.tint_rgb & 0x00FF_FFFF))
            .set("use_accent_color", self.use_accent_color)
            .set("hide_border", self.hide_border)
            .set("floating", self.floating)
            .set("margin_x", f64::from(self.margin_x))
            .set("margin_y", f64::from(self.margin_y))
            .set("corner_radius", f64::from(self.corner_radius))
            .set("maximized_style", self.maximized_style.clone())
            .set("start_menu_style", self.start_menu_style.clone())
            .set("all_monitors", self.all_monitors)
            .set("win11_xaml_tap", self.win11_xaml_tap)
            .set("rim_intensity", f64::from(self.rim_intensity.min(100)))
            .set("adaptive_frost", self.adaptive_frost)
            .set("compact_height", self.compact_height);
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
                "tint_rgb",
                "use_accent_color",
                "hide_border",
                "floating",
                "margin_x",
                "margin_y",
                "corner_radius",
                "maximized_style",
                "start_menu_style",
                "all_monitors",
                "win11_xaml_tap",
                "rim_intensity",
                "adaptive_frost",
                "compact_height",
            ],
        )?;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported taskbar schema"));
            }
        }
        let mut out = Self::default();
        parse_bool(value, "enabled", &mut out.enabled)?;
        out.style = field(value, "style", &out.style)?;
        if !TASKBAR_STYLES.contains(&out.style.as_str()) {
            return Err(Error::new("invalid taskbar style"));
        }
        out.opacity = parse_u32_range(value, "opacity", 0, 100, u32::from(out.opacity))? as u8;
        out.tint_rgb = parse_u32_range(value, "tint_rgb", 0, 0x00FF_FFFF, out.tint_rgb)?;
        parse_bool(value, "use_accent_color", &mut out.use_accent_color)?;
        parse_bool(value, "hide_border", &mut out.hide_border)?;
        parse_bool(value, "floating", &mut out.floating)?;
        out.margin_x = parse_u32_range(value, "margin_x", 0, 120, u32::from(out.margin_x))? as u16;
        out.margin_y = parse_u32_range(value, "margin_y", 0, 12, u32::from(out.margin_y))? as u16;
        out.corner_radius =
            parse_u32_range(value, "corner_radius", 0, 24, u32::from(out.corner_radius))? as u16;
        out.maximized_style = field(value, "maximized_style", &out.maximized_style)?;
        if !MAXIMIZED_STYLES.contains(&out.maximized_style.as_str()) {
            return Err(Error::new("invalid taskbar maximized_style"));
        }
        out.start_menu_style = field(value, "start_menu_style", &out.start_menu_style)?;
        if !START_MENU_STYLES.contains(&out.start_menu_style.as_str()) {
            return Err(Error::new("invalid taskbar start_menu_style"));
        }
        parse_bool(value, "all_monitors", &mut out.all_monitors)?;
        parse_bool(value, "win11_xaml_tap", &mut out.win11_xaml_tap)?;
        out.rim_intensity =
            parse_u32_range(value, "rim_intensity", 0, 100, u32::from(out.rim_intensity))? as u8;
        parse_bool(value, "adaptive_frost", &mut out.adaptive_frost)?;
        parse_bool(value, "compact_height", &mut out.compact_height)?;
        // Map legacy style names and normalize older backdrop styles to Clear.
        out.style = match out.style.as_str() {
            "smooth" => "islands".into(),
            "pill" | "rail" | "prism" | "unified" => "dock".into(),
            "frame" | "nothing" => "tiles".into(),
            "normal" | "clear" | "dock" | "tiles" | "islands" | "shelf" | "notch" => out.style,
            _ => "clear".into(),
        };
        out.use_accent_color = false;
        out.tint_rgb = 0x000000;
        out.start_menu_style = "same".into();
        if out.maximized_style != "same" {
            out.maximized_style = "opaque".into();
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taskbar_settings_roundtrip_and_validation() {
        let mut s = TaskbarSettings::default();
        assert!(s.enabled);
        assert_eq!(s.style, "tiles");
        assert_eq!(s.margin_x, 14);
        assert_eq!(s.opacity, 0);
        assert!(s.hide_border);
        assert!(!s.floating);
        assert_eq!(s.maximized_style, "same");
        assert_eq!(s.corner_radius, 0);
        assert_eq!(s.rim_intensity, 100);
        assert!(s.adaptive_frost);
        assert!(s.compact_height);

        s.enabled = true;
        s.style = "islands".into();
        s.opacity = 84;
        s.floating = true;
        s.margin_x = 24;
        s.corner_radius = 16;
        s.rim_intensity = 72;
        s.adaptive_frost = false;
        s.compact_height = true;

        let parsed = TaskbarSettings::parse(&s.json()).unwrap();
        assert_eq!(parsed, s);

        for style in ["clear", "dock", "tiles", "islands", "shelf", "notch"] {
            let mut st = s.clone();
            st.style = style.into();
            assert_eq!(TaskbarSettings::parse(&st.json()).unwrap().style, style);
        }

        for legacy_dock in ["pill", "rail", "prism", "unified"] {
            let mut j = s.json();
            j.set("style", legacy_dock);
            assert_eq!(TaskbarSettings::parse(&j).unwrap().style, "dock");
        }

        for legacy_tiles in ["frame", "nothing"] {
            let mut j = s.json();
            j.set("style", legacy_tiles);
            assert_eq!(TaskbarSettings::parse(&j).unwrap().style, "tiles");
        }

        let mut legacy = s.json();
        legacy.set("style", "smooth");
        assert_eq!(TaskbarSettings::parse(&legacy).unwrap().style, "islands");

        legacy
            .set("style", "blur")
            .set("tint_rgb", 0x18202C)
            .set("use_accent_color", true)
            .set("maximized_style", "acrylic")
            .set("start_menu_style", "acrylic");
        let normalized = TaskbarSettings::parse(&legacy).unwrap();
        assert_eq!(normalized.style, "clear");
        assert_eq!(normalized.tint_rgb, 0x000000);
        assert!(!normalized.use_accent_color);
        assert_eq!(normalized.maximized_style, "opaque");
        assert_eq!(normalized.start_menu_style, "same");

        let mut bad_style = s.json();
        bad_style.set("style", "neon");
        assert!(TaskbarSettings::parse(&bad_style).is_err());

        let mut bad_opacity = s.json();
        bad_opacity.set("opacity", 101);
        assert!(TaskbarSettings::parse(&bad_opacity).is_err());

        let mut bad_key = s.json();
        bad_key.set("unknown", true);
        assert!(TaskbarSettings::parse(&bad_key).is_err());
    }

    #[test]
    fn effective_style_supports_themes_and_ignores_start_menu() {
        let mut s = TaskbarSettings::default();
        assert_eq!(effective_style(&s, false, false, 26300), "tiles");
        // Start menu open never overrides taskbar appearance.
        assert_eq!(effective_style(&s, false, true, 26300), "tiles");
        // Default maximized_style is "same", so maximized keeps tiles.
        assert_eq!(effective_style(&s, true, true, 26300), "tiles");

        for style in ["clear", "dock", "tiles", "islands", "shelf", "notch"] {
            s.style = style.into();
            assert_eq!(effective_style(&s, false, false, 26300), style);
            assert_eq!(effective_style(&s, true, true, 26300), style);
        }
        for legacy_dock in ["pill", "rail", "prism"] {
            s.style = legacy_dock.into();
            assert_eq!(effective_style(&s, false, false, 26300), "dock");
        }
        for legacy_tiles in ["frame", "nothing"] {
            s.style = legacy_tiles.into();
            assert_eq!(effective_style(&s, false, false, 26300), "tiles");
        }

        // Solid when maximized uses "opaque".
        s.maximized_style = "opaque".into();
        assert_eq!(effective_style(&s, true, false, 26300), "opaque");
        assert_eq!(effective_style(&s, true, true, 26300), "opaque");
        assert_eq!(effective_style(&s, true, false, 16299), "opaque");

        s.enabled = false;
        assert_eq!(effective_style(&s, true, true, 26300), "normal");
    }

    #[test]
    fn accent_abgr_packs_clear_opacity_and_opaque() {
        assert_eq!(accent_abgr(0x112233, 50, "normal"), 0);
        assert_eq!(accent_abgr(0x112233, 0, "clear"), 0);
        // 50% -> alpha 128 (0x80), RGB(0x11, 0x22, 0x33) -> ABGR 0x8033_2211
        assert_eq!(accent_abgr(0x112233, 50, "clear"), 0x8033_2211);
        assert_eq!(accent_abgr(0x112233, 100, "clear"), 0xFF33_2211);
        assert_eq!(accent_abgr(0x112233, 0, "opaque"), 0xFF33_2211);
    }

    #[test]
    fn taskbar_tint_argb_packs_clear_opacity_and_opaque() {
        assert_eq!(taskbar_tint_argb(0x102030, 50, "normal"), 0);
        assert_eq!(taskbar_tint_argb(0x102030, 0, "clear"), 0);
        assert_eq!(taskbar_tint_argb(0x102030, 50, "clear"), 0x8010_2030);
        assert_eq!(taskbar_tint_argb(0x102030, 100, "clear"), 0xFF10_2030);
        assert_eq!(taskbar_tint_argb(0x102030, 0, "opaque"), 0xFF10_2030);
    }
}
