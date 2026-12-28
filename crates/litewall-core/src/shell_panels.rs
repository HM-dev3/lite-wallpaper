//! Platform-independent Windows 11 Notification Center, Calendar, Toast, and
//! Quick Settings (Control Center) customization configuration and validation.

use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};

pub const SHELL_PANEL_THEMES: &[(&str, &str)] = &[
    ("glass", "Liquid Glass"),
];

pub const SHELL_PANEL_TILE_SHAPES: &[(&str, &str)] = &[
    ("rounded", "Rounded"),
    ("pill", "Pill"),
    ("sharp", "Sharp"),
];

pub const CONTROL_CENTER_STYLE_OPTIONS: &[(&str, &str)] = &[
    ("match", "Match Notif"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellPanelsSettings {
    pub enabled: bool,
    pub style: String,
    pub control_center_style: String,
    pub opacity: u8,
    pub blur_amount: u8,
    pub corner_radius: u16,
    pub tile_shape: String,
    pub style_notifications: bool,
    pub style_control_center: bool,
    pub style_toasts: bool,
    pub hide_focus_section: bool,
    pub hide_scrollbars: bool,
    pub hide_pipspager: bool,
    pub win11_xaml_tap: bool,
}

impl Default for ShellPanelsSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            style: "glass".into(),
            control_center_style: "match".into(),
            opacity: 100,
            blur_amount: 40,
            corner_radius: 28,
            tile_shape: "pill".into(),
            style_notifications: true,
            style_control_center: true,
            style_toasts: true,
            hide_focus_section: true,
            hide_scrollbars: true,
            hide_pipspager: true,
            win11_xaml_tap: true,
        }
    }
}

pub fn shell_panel_style_code(_style: &str) -> u32 {
    // Shell Panels use pure Liquid Glass only.
    1
}

pub fn effective_control_center_style(_settings: &ShellPanelsSettings) -> &str {
    "glass"
}

pub fn tile_shape_code(shape: &str) -> u32 {
    match shape {
        "pill" => 1,
        "sharp" => 2,
        _ => 0,
    }
}

fn parse_bool(value: &Json, key: &str, current: &mut bool) -> Result<()> {
    if let Some(v) = value.get(key) {
        *current = v
            .as_bool()
            .ok_or_else(|| Error::new(format!("invalid shell_panels {key}")))?;
    }
    Ok(())
}

fn parse_u32_range(value: &Json, key: &str, min: u32, max: u32, current: u32) -> Result<u32> {
    let Some(v) = value.get(key) else {
        return Ok(current);
    };
    let n = v
        .as_f64()
        .ok_or_else(|| Error::new(format!("invalid shell_panels {key}")))?;
    if !n.is_finite() || n != n.round() || n < f64::from(min) || n > f64::from(max) {
        return Err(Error::new(format!("invalid shell_panels {key} range")));
    }
    Ok(n as u32)
}

impl ShellPanelsSettings {
    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("enabled", self.enabled)
            .set("style", self.style.clone())
            .set("control_center_style", self.control_center_style.clone())
            .set("opacity", f64::from(self.opacity.min(100)))
            .set("blur_amount", f64::from(self.blur_amount.min(40)))
            .set("corner_radius", f64::from(self.corner_radius.min(28)))
            .set("tile_shape", self.tile_shape.clone())
            .set("style_notifications", self.style_notifications)
            .set("style_control_center", self.style_control_center)
            .set("style_toasts", self.style_toasts)
            .set("hide_focus_section", self.hide_focus_section)
            .set("hide_scrollbars", self.hide_scrollbars)
            .set("hide_pipspager", self.hide_pipspager)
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
                "control_center_style",
                "opacity",
                "blur_amount",
                "corner_radius",
                "tile_shape",
                "style_notifications",
                "style_control_center",
                "style_toasts",
                "hide_focus_section",
                "hide_scrollbars",
                "hide_pipspager",
                "win11_xaml_tap",
            ],
        )?;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported shell_panels schema"));
            }
        }
        let mut out = Self::default();
        parse_bool(value, "enabled", &mut out.enabled)?;
        out.style = field(value, "style", &out.style)?;
        match out.style.as_str() {
            "glass" | "clear" | "bento" | "obsidian" | "frame" | "acrylic" | "frosted"
            | "floating" | "nothing" => {
                out.style = "glass".into();
            }
            _ => return Err(Error::new("invalid shell_panels style")),
        }
        out.control_center_style = field(value, "control_center_style", &out.control_center_style)?;
        match out.control_center_style.as_str() {
            "match" | "glass" | "clear" | "bento" | "obsidian" | "frame" | "acrylic"
            | "frosted" | "floating" | "nothing" => {
                out.control_center_style = "match".into();
            }
            _ => return Err(Error::new("invalid shell_panels control_center_style")),
        }
        out.opacity = parse_u32_range(value, "opacity", 0, 100, u32::from(out.opacity))? as u8;
        out.blur_amount =
            parse_u32_range(value, "blur_amount", 0, 40, u32::from(out.blur_amount))? as u8;
        out.corner_radius =
            parse_u32_range(value, "corner_radius", 0, 28, u32::from(out.corner_radius))? as u16;
        out.tile_shape = field(value, "tile_shape", &out.tile_shape)?;
        if !SHELL_PANEL_TILE_SHAPES
            .iter()
            .any(|&(id, _)| id == out.tile_shape)
        {
            return Err(Error::new("invalid shell_panels tile_shape"));
        }
        parse_bool(value, "style_notifications", &mut out.style_notifications)?;
        parse_bool(value, "style_control_center", &mut out.style_control_center)?;
        parse_bool(value, "style_toasts", &mut out.style_toasts)?;
        parse_bool(value, "hide_focus_section", &mut out.hide_focus_section)?;
        parse_bool(value, "hide_scrollbars", &mut out.hide_scrollbars)?;
        parse_bool(value, "hide_pipspager", &mut out.hide_pipspager)?;
        parse_bool(value, "win11_xaml_tap", &mut out.win11_xaml_tap)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_panels_roundtrip_and_validation() {
        let mut s = ShellPanelsSettings::default();
        assert!(s.enabled);
        assert_eq!(s.style, "glass");
        assert_eq!(s.control_center_style, "match");
        assert_eq!(effective_control_center_style(&s), "glass");
        assert_eq!(s.opacity, 100);
        assert_eq!(s.blur_amount, 40);
        assert_eq!(s.corner_radius, 28);
        assert_eq!(s.tile_shape, "pill");
        assert!(s.style_notifications && s.style_control_center && s.style_toasts);
        assert!(s.hide_scrollbars && s.hide_focus_section && s.hide_pipspager);

        for legacy in ["clear", "glass", "bento", "obsidian", "frame", "acrylic", "frosted", "floating", "nothing"] {
            s.style = legacy.into();
            assert_eq!(shell_panel_style_code(legacy), 1);
            let parsed = ShellPanelsSettings::parse(&s.json()).unwrap();
            assert_eq!(parsed.style, "glass");
            assert_eq!(parsed.control_center_style, "match");
        }

        s.style = "glass".into();
        s.control_center_style = "obsidian".into();
        assert_eq!(effective_control_center_style(&s), "glass");
        assert_eq!(
            ShellPanelsSettings::parse(&s.json()).unwrap().control_center_style,
            "match"
        );
        s.control_center_style = "match".into();
        for (shape, code) in [("rounded", 0), ("pill", 1), ("sharp", 2)] {
            s.tile_shape = shape.into();
            assert_eq!(tile_shape_code(shape), code);
            assert_eq!(
                ShellPanelsSettings::parse(&s.json()).unwrap().tile_shape,
                shape
            );
        }

        s.opacity = 42;
        s.blur_amount = 34;
        s.corner_radius = 24;
        s.hide_focus_section = true;
        s.hide_pipspager = true;
        assert_eq!(ShellPanelsSettings::parse(&s.json()).unwrap(), s);

        let mut zero_blur = s.json();
        zero_blur.set("blur_amount", 0);
        assert_eq!(ShellPanelsSettings::parse(&zero_blur).unwrap().blur_amount, 0);

        let mut bad_style = s.json();
        bad_style.set("style", "neon");
        assert!(ShellPanelsSettings::parse(&bad_style).is_err());

        let mut bad_cc = s.json();
        bad_cc.set("control_center_style", "rainbow");
        assert!(ShellPanelsSettings::parse(&bad_cc).is_err());

        let mut bad_blur = s.json();
        bad_blur.set("blur_amount", 41);
        assert!(ShellPanelsSettings::parse(&bad_blur).is_err());

        let mut bad_shape = s.json();
        bad_shape.set("tile_shape", "hex");
        assert!(ShellPanelsSettings::parse(&bad_shape).is_err());

        let mut bad_radius = s.json();
        bad_radius.set("corner_radius", 30);
        assert!(ShellPanelsSettings::parse(&bad_radius).is_err());
    }
}
