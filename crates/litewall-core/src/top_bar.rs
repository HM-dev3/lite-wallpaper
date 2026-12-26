//! Platform-independent configuration and pure layout helpers for the
//! Living Concave Notch / Dynamic Island / Top Control Bar.

use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};

pub const TOP_BAR_MODES: &[(&str, &str)] = &[
    ("notch", "Notch"),
    ("island", "Dynamic"),
    ("split", "Twin"),
    ("orb", "Orb"),
    ("auto-reveal", "Edge"),
    ("full", "Menu Bar"),
];

pub const TOP_BAR_SURFACES: &[(&str, &str)] = &[
    ("glass", "Glass"),
    ("adaptive", "Adaptive"),
    ("obsidian", "Obsidian"),
    ("clear", "Clear"),
    ("frame", "Frame"),
];

pub const TOP_BAR_MASCOTS: &[(&str, &str)] = &[
    ("eyes", "Eyes"),
    ("cat", "Cat"),
    ("pulse", "Pulse"),
    ("off", "Off"),
];

/// `(id, display_name, preview_rgb)` ambient aura glow themes for the Notch/Island.
pub const TOP_BAR_GLOW_THEMES: &[(&str, &str, u32)] = &[
    ("auto", "Auto", 0x7A8CFF),
    ("mono", "Mono", 0xE6E6EA),
    ("aurora", "Aurora", 0x6E78FF),
    ("cyan", "Cyan", 0x38D9FF),
    ("violet", "Violet", 0xA86BFF),
    ("emerald", "Emerald", 0x2CE69B),
    ("amber", "Amber", 0xFFB020),
    ("rose", "Rose", 0xFF55A3),
];

pub const TOP_BAR_SCALES: &[u16] = &[85, 100, 115, 130];

pub fn normalize_top_bar_scale(pct: u16) -> u16 {
    let mut best = 100u16;
    let mut best_diff = u16::MAX;
    for &opt in TOP_BAR_SCALES {
        let diff = opt.abs_diff(pct);
        if diff < best_diff {
            best = opt;
            best_diff = diff;
        }
    }
    best
}

pub fn glow_theme_rgb(theme_id: &str) -> u32 {
    TOP_BAR_GLOW_THEMES
        .iter()
        .find(|&&(id, _, _)| id == theme_id)
        .map_or(0x6E78FF, |&(_, _, rgb)| rgb)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopBarSettings {
    pub enabled: bool,
    pub mode: String,
    pub surface: String,
    pub opacity: u8,
    pub all_monitors: bool,
    pub hide_in_fullscreen: bool,
    pub show_media: bool,
    pub media_only_when_playing: bool,
    pub show_brightness: bool,
    pub show_volume: bool,
    pub show_clock: bool,
    pub show_battery: bool,
    pub show_notifications: bool,
    pub show_quick_actions: bool,
    pub height_px: u16,
    pub mascot: String,
    pub glow_theme: String,
    pub scale_pct: u16,
    pub minimal_notch: bool,
    pub show_shelf: bool,
}

impl Default for TopBarSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: "notch".into(),
            surface: "frame".into(),
            opacity: 78,
            all_monitors: false,
            hide_in_fullscreen: true,
            show_media: true,
            media_only_when_playing: true,
            show_brightness: true,
            show_volume: true,
            show_clock: true,
            show_battery: true,
            show_notifications: true,
            show_quick_actions: true,
            height_px: 29,
            mascot: "eyes".into(),
            glow_theme: "violet".into(),
            scale_pct: 100,
            minimal_notch: false,
            show_shelf: true,
        }
    }
}

fn parse_bool(value: &Json, key: &str, current: &mut bool) -> Result<()> {
    if let Some(v) = value.get(key) {
        *current = v
            .as_bool()
            .ok_or_else(|| Error::new(format!("invalid top_bar {key}")))?;
    }
    Ok(())
}

fn parse_u32_range(value: &Json, key: &str, min: u32, max: u32, current: u32) -> Result<u32> {
    let Some(v) = value.get(key) else {
        return Ok(current);
    };
    let n = v
        .as_f64()
        .ok_or_else(|| Error::new(format!("invalid top_bar {key}")))?;
    if !n.is_finite() || n != n.round() || n < f64::from(min) || n > f64::from(max) {
        return Err(Error::new(format!("invalid top_bar {key} range")));
    }
    Ok(n as u32)
}

impl TopBarSettings {
    pub fn json(&self) -> Json {
        let mut v = Json::object();
        v.set("schema", 1)
            .set("enabled", self.enabled)
            .set("mode", self.mode.clone())
            .set("surface", self.surface.clone())
            .set("opacity", f64::from(self.opacity.min(100)))
            .set("all_monitors", self.all_monitors)
            .set("hide_in_fullscreen", self.hide_in_fullscreen)
            .set("show_media", self.show_media)
            .set("media_only_when_playing", self.media_only_when_playing)
            .set("show_brightness", self.show_brightness)
            .set("show_volume", self.show_volume)
            .set("show_clock", self.show_clock)
            .set("show_battery", self.show_battery)
            .set("show_notifications", self.show_notifications)
            .set("show_quick_actions", self.show_quick_actions)
            .set("height_px", f64::from(self.height_px.clamp(28, 44)))
            .set("mascot", self.mascot.clone())
            .set("glow_theme", self.glow_theme.clone())
            .set("scale_pct", f64::from(normalize_top_bar_scale(self.scale_pct)))
            .set("minimal_notch", self.minimal_notch)
            .set("show_shelf", self.show_shelf);
        v
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(
            value,
            &[
                "schema",
                "enabled",
                "mode",
                "surface",
                "opacity",
                "all_monitors",
                "hide_in_fullscreen",
                "show_media",
                "media_only_when_playing",
                "show_brightness",
                "show_volume",
                "show_clock",
                "show_battery",
                "show_notifications",
                "show_quick_actions",
                "height_px",
                "mascot",
                "glow_theme",
                "scale_pct",
                "minimal_notch",
                "show_shelf",
            ],
        )?;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported top_bar schema"));
            }
        }
        let mut out = Self::default();
        parse_bool(value, "enabled", &mut out.enabled)?;
        out.mode = field(value, "mode", &out.mode)?;
        if out.mode == "pill" {
            out.mode = "island".into();
        }
        if !TOP_BAR_MODES.iter().any(|&(id, _)| id == out.mode) {
            return Err(Error::new("invalid top_bar mode"));
        }
        out.surface = field(value, "surface", &out.surface)?;
        if out.surface == "nothing" {
            out.surface = "frame".into();
        }
        if !TOP_BAR_SURFACES.iter().any(|&(id, _)| id == out.surface) {
            return Err(Error::new("invalid top_bar surface"));
        }
        out.opacity = parse_u32_range(value, "opacity", 0, 100, u32::from(out.opacity))? as u8;
        parse_bool(value, "all_monitors", &mut out.all_monitors)?;
        parse_bool(value, "hide_in_fullscreen", &mut out.hide_in_fullscreen)?;
        parse_bool(value, "show_media", &mut out.show_media)?;
        parse_bool(
            value,
            "media_only_when_playing",
            &mut out.media_only_when_playing,
        )?;
        parse_bool(value, "show_brightness", &mut out.show_brightness)?;
        parse_bool(value, "show_volume", &mut out.show_volume)?;
        parse_bool(value, "show_clock", &mut out.show_clock)?;
        parse_bool(value, "show_battery", &mut out.show_battery)?;
        parse_bool(value, "show_notifications", &mut out.show_notifications)?;
        parse_bool(value, "show_quick_actions", &mut out.show_quick_actions)?;
        out.height_px =
            parse_u32_range(value, "height_px", 28, 44, u32::from(out.height_px))? as u16;
        out.mascot = field(value, "mascot", &out.mascot)?;
        if !TOP_BAR_MASCOTS.iter().any(|&(id, _)| id == out.mascot) {
            out.mascot = "eyes".into();
        }
        out.glow_theme = field(value, "glow_theme", &out.glow_theme)?;
        if !TOP_BAR_GLOW_THEMES.iter().any(|&(id, _, _)| id == out.glow_theme) {
            out.glow_theme = "auto".into();
        }
        if value.get("scale_pct").is_some() {
            let raw = parse_u32_range(value, "scale_pct", 70, 150, u32::from(out.scale_pct))? as u16;
            out.scale_pct = normalize_top_bar_scale(raw);
        }
        parse_bool(value, "minimal_notch", &mut out.minimal_notch)?;
        parse_bool(value, "show_shelf", &mut out.show_shelf)?;
        Ok(out)
    }
}

/// Centered top-edge hotspot `(x, width)` in DIPs for `auto-reveal` mode so
/// top-left browser tabs and top-right window `— □ ×` controls are never blocked.
pub fn auto_reveal_hotspot_dip(mon_w_dip: f32) -> (f32, f32) {
    let mw = mon_w_dip.max(1.0);
    let w = (mw * 0.40).clamp(320.0, 680.0).min(mw);
    let x = ((mw - w) * 0.5).max(0.0);
    (x, w)
}

/// Cubic ease-out curve clamped to `[0.0, 1.0]` for smooth ~180ms reveal/collapse motion.
pub fn ease_out_cubic(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    let inv = 1.0 - clamped;
    1.0 - inv * inv * inv
}

/// Critically/lightly-underdamped spring integrator with configurable convergence epsilons.
/// Clamps `dt_sec` to `<= 0.05` so frame hitches never explode velocity.
#[allow(clippy::too_many_arguments)]
pub fn spring_step_eps(
    value: f32,
    velocity: f32,
    target: f32,
    dt_sec: f32,
    stiffness: f32,
    damping: f32,
    pos_eps: f32,
    vel_eps: f32,
) -> (f32, f32) {
    let dt = dt_sec.clamp(0.0, 0.05);
    if dt <= 0.0 || !value.is_finite() || !velocity.is_finite() || !target.is_finite() {
        return (target, 0.0);
    }
    let accel = stiffness * (target - value) - damping * velocity;
    let mut next_vel = velocity + accel * dt;
    let mut next_val = value + next_vel * dt;
    if (next_val - target).abs() < pos_eps && next_vel.abs() < vel_eps {
        next_val = target;
        next_vel = 0.0;
    }
    (next_val, next_vel)
}

/// Critically/lightly-underdamped spring integrator for silky Dynamic Island / Notch morphs.
/// Clamps `dt_sec` to `<= 0.05` so frame hitches never explode velocity.
pub fn spring_step(
    value: f32,
    velocity: f32,
    target: f32,
    dt_sec: f32,
    stiffness: f32,
    damping: f32,
) -> (f32, f32) {
    spring_step_eps(value, velocity, target, dt_sec, stiffness, damping, 0.05, 0.15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_bar_settings_roundtrip_and_validation() {
        let mut s = TopBarSettings::default();
        assert!(s.enabled);
        assert_eq!(s.mode, "notch");
        assert_eq!(s.surface, "frame");
        assert_eq!(s.opacity, 78);
        assert_eq!(s.height_px, 29);
        assert_eq!(s.mascot, "eyes");
        assert_eq!(s.glow_theme, "violet");
        assert_eq!(s.scale_pct, 100);
        assert!(!s.minimal_notch);
        assert!(s.show_shelf);

        s.enabled = true;
        s.mode = "auto-reveal".into();
        s.surface = "adaptive".into();
        s.opacity = 92;
        s.all_monitors = true;
        s.hide_in_fullscreen = false;
        s.show_media = true;
        s.media_only_when_playing = false;
        s.show_brightness = false;
        s.height_px = 36;
        s.mascot = "cat".into();
        s.glow_theme = "violet".into();
        s.scale_pct = 115;
        s.minimal_notch = true;
        s.show_shelf = false;

        let parsed = TopBarSettings::parse(&s.json()).unwrap();
        assert_eq!(parsed, s);

        // Legacy JSON missing all new v4.1 keys must parse cleanly with defaults.
        let mut legacy = Json::object();
        legacy
            .set("schema", 1)
            .set("enabled", true)
            .set("mode", "pill")
            .set("surface", "nothing")
            .set("opacity", 75)
            .set("height_px", 32);
        let parsed_legacy = TopBarSettings::parse(&legacy).unwrap();
        assert_eq!(parsed_legacy.surface, "frame");
        assert_eq!(parsed_legacy.mode, "island");
        assert_eq!(parsed_legacy.mascot, "eyes");
        assert_eq!(parsed_legacy.glow_theme, "violet");
        assert_eq!(parsed_legacy.scale_pct, 100);
        assert!(!parsed_legacy.minimal_notch);
        assert!(parsed_legacy.show_shelf);

        let mut bad_mode = s.json();
        bad_mode.set("mode", "sidebar");
        assert!(TopBarSettings::parse(&bad_mode).is_err());

        for mode in ["notch", "island", "split", "orb", "auto-reveal", "full"] {
            let mut m = s.json();
            m.set("mode", mode);
            let parsed_m = TopBarSettings::parse(&m).unwrap();
            assert_eq!(parsed_m.mode, mode);
        }

        let mut bad_surface = s.json();
        bad_surface.set("surface", "neon");
        assert!(TopBarSettings::parse(&bad_surface).is_err());

        let mut bad_height = s.json();
        bad_height.set("height_px", 10);
        assert!(TopBarSettings::parse(&bad_height).is_err());
    }

    #[test]
    fn auto_reveal_hotspot_stays_centered_and_clears_corners() {
        let (x1, w1) = auto_reveal_hotspot_dip(1707.0);
        assert!(x1 > 400.0 && x1 + w1 < 1307.0);
        assert!((w1 - 680.0).abs() < 0.5);
        let (x2, w2) = auto_reveal_hotspot_dip(1024.0);
        assert!(x2 > 250.0 && x2 + w2 < 774.0);
        assert!((320.0..=680.0).contains(&w2));
    }

    #[test]
    fn ease_out_cubic_is_monotonic_and_clamped() {
        assert_eq!(ease_out_cubic(-1.0), 0.0);
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_cubic(2.0), 1.0);
        let a = ease_out_cubic(0.25);
        let b = ease_out_cubic(0.5);
        let c = ease_out_cubic(0.75);
        assert!(0.0 < a && a < b && b < c && c < 1.0);
    }

    #[test]
    fn spring_step_converges_and_clamps_large_dt() {
        let mut val = 210.0f32;
        let mut vel = 0.0f32;
        for _ in 0..90 {
            let (nv, nvel) = spring_step(val, vel, 464.0, 1.0 / 60.0, 340.0, 30.0);
            val = nv;
            vel = nvel;
        }
        assert!((val - 464.0).abs() < 0.2, "settled val={val}");
        assert!(vel.abs() < 0.5, "settled vel={vel}");

        // Large dt hitch stays bounded and finite
        let (hv, hvel) = spring_step(210.0, 0.0, 464.0, 5.0, 340.0, 30.0);
        assert!(hv.is_finite() && hvel.is_finite() && hv > 210.0 && hv < 600.0);
    }
}
