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
pub const TASKBAR_COMBINE_MODES: &[(&str, &str)] = &[
    ("always", "Icons Only"),
    ("when_full", "When Full"),
    ("never", "With Labels"),
];

/// Maps combine mode to Windows `TaskbarGlomLevel` registry DWORD (`0=always`, `1=when_full`, `2=never`).
pub fn taskbar_combine_glom_level(mode: &str) -> u32 {
    match mode {
        "when_full" => 1,
        "never" => 2,
        _ => 0,
    }
}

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
    pub combine_mode: String,
    pub dock_animation: bool,
    pub dock_max_scale_pct: u8,
    pub height_px: u8,
    pub icon_scale_pct: u8,
    pub hide_tray_show_desktop: bool,
    pub hide_tray_bell: bool,
    pub hide_tray_clock: bool,
    pub hide_tray_input: bool,
    pub hide_tray_chevron: bool,
    pub tray_icon_spacing: u8,
    pub overflow_grid_cols: u8,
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
            combine_mode: "always".into(),
            dock_animation: false,
            dock_max_scale_pct: 130,
            height_px: 0,
            icon_scale_pct: 100,
            hide_tray_show_desktop: false,
            hide_tray_bell: false,
            hide_tray_clock: false,
            hide_tray_input: false,
            hide_tray_chevron: false,
            tray_icon_spacing: 0,
            overflow_grid_cols: 0,
        }
    }
}

impl TaskbarSettings {
    pub fn tray_hide_flags(&self) -> u32 {
        (u32::from(self.hide_tray_show_desktop))
            | (u32::from(self.hide_tray_bell) << 1)
            | (u32::from(self.hide_tray_clock) << 2)
            | (u32::from(self.hide_tray_input) << 3)
            | (u32::from(self.hide_tray_chevron) << 4)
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
            .set("compact_height", self.compact_height)
            .set("combine_mode", self.combine_mode.clone())
            .set("dock_animation", self.dock_animation)
            .set("dock_max_scale_pct", f64::from(self.dock_max_scale_pct.clamp(110, 155)))
            .set("height_px", f64::from(if self.height_px == 0 { 0 } else { self.height_px.clamp(36, 68) }))
            .set("icon_scale_pct", f64::from(self.icon_scale_pct.clamp(75, 140)))
            .set("hide_tray_show_desktop", self.hide_tray_show_desktop)
            .set("hide_tray_bell", self.hide_tray_bell)
            .set("hide_tray_clock", self.hide_tray_clock)
            .set("hide_tray_input", self.hide_tray_input)
            .set("hide_tray_chevron", self.hide_tray_chevron)
            .set("tray_icon_spacing", f64::from(self.tray_icon_spacing.min(16)))
            .set("overflow_grid_cols", f64::from(if self.overflow_grid_cols == 0 { 0 } else { self.overflow_grid_cols.clamp(3, 8) }));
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
                // Legacy ignored key so pre-existing taskbar.json files still parse cleanly.
                "position",
                "combine_mode",
                "dock_animation",
                "dock_max_scale_pct",
                "height_px",
                "icon_scale_pct",
                "hide_tray_show_desktop",
                "hide_tray_bell",
                "hide_tray_clock",
                "hide_tray_input",
                "hide_tray_chevron",
                "tray_icon_spacing",
                "overflow_grid_cols",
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
        out.combine_mode = field(value, "combine_mode", &out.combine_mode)?;
        if !TASKBAR_COMBINE_MODES.iter().any(|&(id, _)| id == out.combine_mode) {
            return Err(Error::new("invalid taskbar combine_mode"));
        }
        parse_bool(value, "dock_animation", &mut out.dock_animation)?;
        out.dock_max_scale_pct =
            parse_u32_range(value, "dock_max_scale_pct", 110, 155, u32::from(out.dock_max_scale_pct))? as u8;
        let raw_h = parse_u32_range(value, "height_px", 0, 68, u32::from(out.height_px))? as u8;
        if raw_h != 0 && raw_h < 36 {
            return Err(Error::new("invalid taskbar height_px range"));
        }
        out.height_px = raw_h;
        out.icon_scale_pct =
            parse_u32_range(value, "icon_scale_pct", 75, 140, u32::from(out.icon_scale_pct))? as u8;
        parse_bool(value, "hide_tray_show_desktop", &mut out.hide_tray_show_desktop)?;
        parse_bool(value, "hide_tray_bell", &mut out.hide_tray_bell)?;
        parse_bool(value, "hide_tray_clock", &mut out.hide_tray_clock)?;
        parse_bool(value, "hide_tray_input", &mut out.hide_tray_input)?;
        parse_bool(value, "hide_tray_chevron", &mut out.hide_tray_chevron)?;
        out.tray_icon_spacing =
            parse_u32_range(value, "tray_icon_spacing", 0, 16, u32::from(out.tray_icon_spacing))? as u8;
        let raw_cols =
            parse_u32_range(value, "overflow_grid_cols", 0, 8, u32::from(out.overflow_grid_cols))? as u8;
        if raw_cols != 0 && raw_cols < 3 {
            return Err(Error::new("invalid taskbar overflow_grid_cols range"));
        }
        out.overflow_grid_cols = raw_cols;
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

        // Windhawk-style tweaks roundtrip & validation.
        s.combine_mode = "never".into();
        s.dock_animation = true;
        s.dock_max_scale_pct = 140;
        s.height_px = 52;
        s.icon_scale_pct = 115;
        s.hide_tray_show_desktop = true;
        s.hide_tray_bell = true;
        s.tray_icon_spacing = 6;
        s.overflow_grid_cols = 5;
        let tw_parsed = TaskbarSettings::parse(&s.json()).unwrap();
        assert_eq!(tw_parsed, s);
        assert_eq!(taskbar_combine_glom_level("always"), 0);
        assert_eq!(taskbar_combine_glom_level("when_full"), 1);
        assert_eq!(taskbar_combine_glom_level("never"), 2);
        assert_eq!(tw_parsed.tray_hide_flags(), 0b00011);
        // Legacy "position" key is silently ignored on load and omitted on save.
        let mut legacy_pos = s.json();
        legacy_pos.set("position", "top");
        let parsed_legacy_pos = TaskbarSettings::parse(&legacy_pos).unwrap();
        assert_eq!(parsed_legacy_pos, s);
        assert!(parsed_legacy_pos.json().get("position").is_none());
        let mut bad_h = s.json();
        bad_h.set("height_px", 24);
        assert!(TaskbarSettings::parse(&bad_h).is_err());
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
