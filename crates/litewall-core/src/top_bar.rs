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

pub const TOP_BAR_TRIGGERS: &[(&str, &str)] = &[
    ("hover", "Hover"),
    ("ctrl-hover", "Ctrl+Hover"),
    ("alt-hover", "Alt+Hover"),
    ("click", "Click Only"),
];

pub const TOP_BAR_NOTIF_MODES: &[(&str, &str)] = &[
    ("island", "Island Only"),
    ("both", "Both"),
    ("windows", "Windows Only"),
];

pub const TOP_BAR_POSITIONS: &[(&str, &str)] = &[
    ("top-left", "Top L"),
    ("top-center", "Top C"),
    ("top-right", "Top R"),
    ("left", "Left"),
    ("bottom-left", "Bot L"),
    ("bottom-center", "Bot C"),
    ("bottom-right", "Bot R"),
    ("right", "Right"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandDockEdge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl IslandDockEdge {
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

pub fn island_dock_edge(pos: &str, custom_x_pct: u8, custom_y_pct: u8) -> IslandDockEdge {
    match pos {
        "left" => IslandDockEdge::Left,
        "right" => IslandDockEdge::Right,
        "bottom-left" | "bottom-center" | "bottom-right" => IslandDockEdge::Bottom,
        "custom" => {
            if custom_x_pct <= 6 && (8..=92).contains(&custom_y_pct) {
                IslandDockEdge::Left
            } else if custom_x_pct >= 94 && (8..=92).contains(&custom_y_pct) {
                IslandDockEdge::Right
            } else if custom_y_pct >= 50 {
                IslandDockEdge::Bottom
            } else {
                IslandDockEdge::Top
            }
        }
        _ => IslandDockEdge::Top,
    }
}

pub fn normalize_top_bar_app(raw: &str) -> Option<String> {
    crate::settings::normalize_pause_app(raw)
}

pub fn parse_top_bar_apps(raw: &str) -> Vec<String> {
    crate::settings::parse_pause_apps_csv(raw)
}

pub fn format_top_bar_apps(apps: &[String]) -> String {
    crate::settings::format_pause_apps_csv(apps)
}

pub fn top_bar_app_matches(apps: &[String], exe_name: &str) -> bool {
    crate::settings::matches_pause_app(apps, exe_name)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UserActivityKind {
    #[default]
    Idle,
    Tracking,
    MouseFast,
    Typing,
    Coding,
    Media,
    Gaming,
    Listening,
    Camera,
    Copied,
    Drowsy,
    Sleepy,
    Petting,
    Alert,
}

impl UserActivityKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Tracking => "tracking",
            Self::MouseFast => "mouse-fast",
            Self::Typing => "typing",
            Self::Coding => "coding",
            Self::Media => "media",
            Self::Gaming => "gaming",
            Self::Listening => "listening",
            Self::Camera => "camera",
            Self::Copied => "copied",
            Self::Drowsy => "drowsy",
            Self::Sleepy => "sleepy",
            Self::Petting => "petting",
            Self::Alert => "alert",
        }
    }
}

pub fn classify_app_activity(exe_name: &str) -> &'static str {
    let base = exe_name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe_name)
        .trim()
        .to_ascii_lowercase();
    if base.is_empty() {
        return "general";
    }
    let stem = base.strip_suffix(".exe").unwrap_or(&base);
    match stem {
        "code" | "code - insiders" | "cursor" | "windsurf" | "devenv" | "idea64" | "clion64"
        | "rider64" | "pycharm64" | "goland64" | "rustrover64" | "webstorm64" | "zed"
        | "sublime_text" | "neovide" | "nvim" | "vim" | "windowsterminal" | "wt"
        | "powershell" | "pwsh" | "cmd" | "wezterm-gui" | "alacritty" | "kitty"
        | "git-bash" | "notepad++" => "coding",
        "vlc" | "mpv" | "potplayermini64" | "spotify" | "music.ui" | "itunes" | "netflix"
        | "wmplayer" | "foobar2000" | "musicbee" | "mpc-hc64" | "mpc-be64" => "media",
        "chrome" | "msedge" | "firefox" | "brave" | "arc" | "opera" | "vivaldi" | "zen"
        | "librewolf" | "waterfox" | "thorium" => "browser",
        "discord" | "slack" | "whatsapp" | "teams" | "ms-teams" | "signal"
        | "element" | "zoom" => "chat",
        _ => "general",
    }
}

/// Computes continuous eye gaze `(gx, gy, proximity)` toward any desktop cursor
/// coordinate (including negative multi-monitor coordinates) using a soft radial
/// response curve so eyes track accurately near and far from the island.
pub fn compute_cursor_eye_gaze(
    eye_center: (f32, f32),
    cursor: (f32, f32),
    max_x: f32,
    max_y: f32,
    falloff_px: f32,
) -> (f32, f32, f32) {
    let dx = cursor.0 - eye_center.0;
    let dy = cursor.1 - eye_center.1;
    let dist = dx.hypot(dy);
    if !dist.is_finite() || dist < 0.5 || !falloff_px.is_finite() || falloff_px <= 1.0 {
        return (0.0, 0.0, 1.0);
    }
    let strength = (dist / (dist + falloff_px)).clamp(0.0, 1.0);
    let gx = (dx / dist) * max_x.max(0.0) * strength;
    let gy = (dy / dist) * max_y.max(0.0) * strength;
    let proximity = (1.0 - (dist / (falloff_px * 1.4)).clamp(0.0, 1.0)).clamp(0.0, 1.0);
    (gx, gy, proximity)
}

pub fn next_idle_variety(idx: u8) -> u8 {
    (idx + 1) % 3
}

pub fn is_bottom_position(pos: &str, custom_y_pct: u8) -> bool {
    match pos {
        "bottom-left" | "bottom-center" | "bottom-right" => true,
        "custom" => custom_y_pct >= 50,
        _ => false,
    }
}

/// Computes `(win_left, win_top, bottom_anchored)` in physical screen pixels for
/// a Dynamic Island / Notch overlay canvas across single/multi-monitor setups and DPIs.
/// Respects ALL 4 work-area edges so the Island automatically clears the taskbar on
/// top/bottom/left/right AND hugs the free opposite edge cleanly with zero gap.
#[allow(clippy::too_many_arguments)]
pub fn compute_anchor_window_rect(
    mon: (i32, i32, i32, i32),
    work: (i32, i32, i32, i32),
    pos: &str,
    custom_x_pct: u8,
    custom_y_pct: u8,
    scale: f32,
    sc: f32,
    canvas_w_dip: f32,
    canvas_h_dip: f32,
    exp_w_dip: f32,
    exp_h_dip: f32,
) -> (i32, i32, bool) {
    let (mon_l, mon_t, mon_r, mon_b) = mon;
    let (work_l, work_t, work_r, work_b) = work;
    let s = scale.max(0.5);
    let sc_eff = sc.clamp(0.5, 2.0);
    let px_w = (canvas_w_dip * s).round().max(1.0) as i32;
    let px_h = (canvas_h_dip * s).round().max(1.0) as i32;
    let eff_work_l = if work_l >= mon_l && work_l < mon_r {
        work_l
    } else {
        mon_l
    };
    let eff_work_r = if work_r > eff_work_l && work_r <= mon_r {
        work_r
    } else {
        mon_r
    };
    let eff_work_t = if work_t >= mon_t && work_t < mon_b {
        work_t
    } else {
        mon_t
    };
    let eff_work_b = if work_b > eff_work_t && work_b <= mon_b {
        work_b
    } else {
        mon_b
    };

    let edge = island_dock_edge(pos, custom_x_pct, custom_y_pct);
    if matches!(edge, IslandDockEdge::Left | IslandDockEdge::Right) {
        let max_top = (eff_work_b - px_h).max(eff_work_t);
        let win_top = if pos == "custom" {
            let t = f32::from(custom_y_pct.min(100)) / 100.0;
            (eff_work_t as f32 + (max_top - eff_work_t) as f32 * t)
                .round()
                .clamp(eff_work_t as f32, max_top as f32) as i32
        } else {
            let mid_y = (eff_work_t + eff_work_b) / 2;
            (mid_y - px_h / 2).clamp(eff_work_t, max_top)
        };
        let win_left = if edge == IslandDockEdge::Left {
            eff_work_l
        } else {
            eff_work_r - px_w
        };
        return (win_left, win_top, false);
    }

    let work_w = (eff_work_r - eff_work_l).max(1);
    let half_exp_px = (exp_w_dip * 0.5 * sc_eff * s).round() as i32;
    let margin_px = (12.0 * s).round() as i32;
    let mid_cx = eff_work_l + work_w / 2;
    let min_cx = (eff_work_l + half_exp_px + margin_px).min(mid_cx);
    let max_cx = (eff_work_r - half_exp_px - margin_px).max(mid_cx);

    let anchor_cx = match pos {
        "top-left" | "bottom-left" => min_cx,
        "top-right" | "bottom-right" => max_cx,
        "custom" => {
            let t = f32::from(custom_x_pct.min(100)) / 100.0;
            (min_cx as f32 + (max_cx - min_cx) as f32 * t).round() as i32
        }
        _ => mid_cx,
    };
    let win_left = anchor_cx - px_w / 2;

    match pos {
        "bottom-left" | "bottom-center" | "bottom-right" => (win_left, eff_work_b - px_h, true),
        "custom" => {
            let bottom_anchored = custom_y_pct >= 50;
            let pill_min_y = eff_work_t + (8.0 * s).round() as i32;
            let pill_max_y = (eff_work_b - (42.0 * s).round() as i32).max(pill_min_y);
            let t = f32::from(custom_y_pct.min(100)) / 100.0;
            let pill_y = (pill_min_y as f32 + (pill_max_y - pill_min_y) as f32 * t).round() as i32;
            let exp_h_px = (exp_h_dip * sc_eff * s).round() as i32;
            let win_top = if bottom_anchored {
                let raw = pill_y + (34.0 * sc_eff * s).round() as i32 + (8.0 * s).round() as i32 - px_h;
                let min_top = eff_work_t + exp_h_px - px_h;
                let max_top = eff_work_b - px_h;
                raw.clamp(min_top.min(max_top), max_top)
            } else {
                let raw = pill_y - (8.0 * s).round() as i32;
                let min_top = eff_work_t;
                let max_top = (eff_work_b - exp_h_px).max(min_top);
                raw.clamp(min_top, max_top)
            };
            (win_left, win_top, bottom_anchored)
        }
        _ => (win_left, eff_work_t, false),
    }
}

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

pub fn format_top_bar_clock(hour: u8, minute: u8, use_24h: bool) -> String {
    let h = hour % 24;
    let m = minute % 60;
    if use_24h {
        format!("{h:02}:{m:02}")
    } else {
        let suffix = if h >= 12 { "PM" } else { "AM" };
        let h12 = match h % 12 {
            0 => 12,
            n => n,
        };
        format!("{h12}:{m:02} {suffix}")
    }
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
    pub clock_24h: bool,
    pub show_battery: bool,
    pub show_notifications: bool,
    pub show_quick_actions: bool,
    pub height_px: u16,
    pub mascot: String,
    pub reactive_eyes: bool,
    pub glow_theme: String,
    pub scale_pct: u16,
    pub minimal_notch: bool,
    pub show_shelf: bool,
    pub show_focus: bool,
    pub hover_delay_ms: u16,
    pub trigger_mode: String,
    pub hotkey: String,
    pub position: String,
    pub custom_x_pct: u8,
    pub custom_y_pct: u8,
    pub intercept_windows_toasts: bool,
    pub show_downloads: bool,
    pub show_live_calls: bool,
    pub hide_apps: Vec<String>,
    pub reposition_apps: Vec<String>,
    pub reposition_position: String,
}

impl Default for TopBarSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: "split".into(),
            surface: "obsidian".into(),
            opacity: 78,
            all_monitors: false,
            hide_in_fullscreen: true,
            show_media: true,
            media_only_when_playing: true,
            show_brightness: true,
            show_volume: true,
            show_clock: true,
            clock_24h: true,
            show_battery: true,
            show_notifications: true,
            show_quick_actions: true,
            height_px: 29,
            mascot: "cat".into(),
            reactive_eyes: true,
            glow_theme: "violet".into(),
            scale_pct: 100,
            minimal_notch: false,
            show_shelf: true,
            show_focus: true,
            hover_delay_ms: 180,
            trigger_mode: "hover".into(),
            hotkey: String::new(),
            position: "top-center".into(),
            custom_x_pct: 50,
            custom_y_pct: 0,
            intercept_windows_toasts: true,
            show_downloads: true,
            show_live_calls: true,
            hide_apps: Vec::new(),
            reposition_apps: Vec::new(),
            reposition_position: "bottom-right".into(),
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
    pub fn notification_mode(&self) -> &'static str {
        if !self.show_notifications {
            "windows"
        } else if self.intercept_windows_toasts {
            "island"
        } else {
            "both"
        }
    }

    pub fn set_notification_mode(&mut self, mode: &str) {
        match mode {
            "both" => {
                self.show_notifications = true;
                self.intercept_windows_toasts = false;
            }
            "windows" => {
                self.show_notifications = false;
                self.intercept_windows_toasts = false;
            }
            _ => {
                self.show_notifications = true;
                self.intercept_windows_toasts = true;
            }
        }
    }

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
            .set("clock_24h", self.clock_24h)
            .set("show_battery", self.show_battery)
            .set("show_notifications", self.show_notifications)
            .set("show_quick_actions", self.show_quick_actions)
            .set("height_px", f64::from(self.height_px.clamp(28, 44)))
            .set("mascot", self.mascot.clone())
            .set("reactive_eyes", self.reactive_eyes)
            .set("glow_theme", self.glow_theme.clone())
            .set("scale_pct", f64::from(normalize_top_bar_scale(self.scale_pct)))
            .set("minimal_notch", self.minimal_notch)
            .set("show_shelf", self.show_shelf)
            .set("show_focus", self.show_focus)
            .set("hover_delay_ms", f64::from(self.hover_delay_ms.min(1500)))
            .set("trigger_mode", self.trigger_mode.clone())
            .set("hotkey", self.hotkey.clone())
            .set("position", self.position.clone())
            .set("custom_x_pct", f64::from(self.custom_x_pct.min(100)))
            .set("custom_y_pct", f64::from(self.custom_y_pct.min(100)))
            .set("intercept_windows_toasts", self.intercept_windows_toasts)
            .set("show_downloads", self.show_downloads)
            .set("show_live_calls", self.show_live_calls)
            .set(
                "hide_apps",
                Json::Array(self.hide_apps.iter().cloned().map(Json::from).collect()),
            )
            .set(
                "reposition_apps",
                Json::Array(
                    self.reposition_apps
                        .iter()
                        .cloned()
                        .map(Json::from)
                        .collect(),
                ),
            )
            .set("reposition_position", self.reposition_position.clone());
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
                "clock_24h",
                "show_battery",
                "show_notifications",
                "show_quick_actions",
                "height_px",
                "mascot",
                "reactive_eyes",
                "glow_theme",
                "scale_pct",
                "minimal_notch",
                "show_shelf",
                "show_focus",
                "hover_delay_ms",
                "trigger_mode",
                "hotkey",
                "position",
                "custom_x_pct",
                "custom_y_pct",
                "position_locked", // Silently ignored for legacy config compatibility (Island is always draggable).
                "intercept_windows_toasts",
                "show_downloads",
                "show_live_calls",
                "hide_apps",
                "reposition_apps",
                "reposition_position",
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
        } else if out.mode == "full" {
            out.mode = "notch".into();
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
        parse_bool(value, "clock_24h", &mut out.clock_24h)?;
        parse_bool(value, "show_battery", &mut out.show_battery)?;
        parse_bool(value, "show_notifications", &mut out.show_notifications)?;
        parse_bool(value, "show_quick_actions", &mut out.show_quick_actions)?;
        out.height_px =
            parse_u32_range(value, "height_px", 28, 44, u32::from(out.height_px))? as u16;
        out.mascot = field(value, "mascot", &out.mascot)?;
        if !TOP_BAR_MASCOTS.iter().any(|&(id, _)| id == out.mascot) {
            out.mascot = "eyes".into();
        }
        parse_bool(value, "reactive_eyes", &mut out.reactive_eyes)?;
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
        parse_bool(value, "show_focus", &mut out.show_focus)?;
        out.hover_delay_ms =
            parse_u32_range(value, "hover_delay_ms", 0, 1500, u32::from(out.hover_delay_ms))?
                as u16;
        out.trigger_mode = field(value, "trigger_mode", &out.trigger_mode)?;
        if !matches!(
            out.trigger_mode.as_str(),
            "hover" | "ctrl-hover" | "alt-hover" | "shift-hover" | "click"
        ) {
            out.trigger_mode = "hover".into();
        }
        out.hotkey = field(value, "hotkey", &out.hotkey)?;
        let hk_trim = out.hotkey.trim();
        if hk_trim.is_empty() {
            out.hotkey.clear();
        } else if let Some(parsed) = crate::settings::parse_hotkey_binding(hk_trim) {
            out.hotkey = parsed.canonical();
        } else {
            out.hotkey.clear();
        }
        out.position = field(value, "position", &out.position)?;
        if out.position != "custom"
            && !TOP_BAR_POSITIONS.iter().any(|&(id, _)| id == out.position)
        {
            out.position = "top-center".into();
        }
        out.custom_x_pct =
            parse_u32_range(value, "custom_x_pct", 0, 100, u32::from(out.custom_x_pct))? as u8;
        out.custom_y_pct =
            parse_u32_range(value, "custom_y_pct", 0, 100, u32::from(out.custom_y_pct))? as u8;
        parse_bool(
            value,
            "intercept_windows_toasts",
            &mut out.intercept_windows_toasts,
        )?;
        parse_bool(value, "show_downloads", &mut out.show_downloads)?;
        parse_bool(value, "show_live_calls", &mut out.show_live_calls)?;
        out.hide_apps = parse_app_list_json(value, "hide_apps");
        out.reposition_apps = parse_app_list_json(value, "reposition_apps");
        out.reposition_position = field(value, "reposition_position", &out.reposition_position)?;
        if !TOP_BAR_POSITIONS
            .iter()
            .any(|&(id, _)| id == out.reposition_position)
        {
            out.reposition_position = "bottom-right".into();
        }
        Ok(out)
    }
}

fn parse_app_list_json(value: &Json, key: &str) -> Vec<String> {
    let Some(v) = value.get(key) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match v {
        Json::Array(items) => {
            for item in items {
                if let Some(s) = item.as_str() {
                    if let Some(norm) = normalize_top_bar_app(s) {
                        if !out.contains(&norm) && out.len() < 32 {
                            out.push(norm);
                        }
                    }
                }
            }
        }
        Json::String(csv) => {
            out = parse_top_bar_apps(csv);
        }
        _ => {}
    }
    out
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
        assert_eq!(s.mode, "split");
        assert_eq!(s.surface, "obsidian");
        assert_eq!(s.opacity, 78);
        assert_eq!(s.height_px, 29);
        assert_eq!(s.mascot, "cat");
        assert_eq!(s.glow_theme, "violet");
        assert_eq!(s.scale_pct, 100);
        assert!(!s.minimal_notch);
        assert!(s.show_shelf);
        assert!(s.show_focus);
        assert!(s.clock_24h);

        s.enabled = true;
        s.clock_24h = false;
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
        s.show_focus = false;
        s.hover_delay_ms = 450;
        s.trigger_mode = "ctrl-hover".into();
        s.hotkey = "Ctrl+Alt+I".into();
        s.position = "custom".into();
        s.custom_x_pct = 72;
        s.custom_y_pct = 84;
        s.hide_apps = vec!["chrome.exe".into(), "brave.exe".into()];
        s.reposition_apps = vec!["code.exe".into()];
        s.reposition_position = "bottom-left".into();

        let parsed = TopBarSettings::parse(&s.json()).unwrap();
        assert_eq!(parsed, s);

        // Legacy JSON missing all new v4.x keys must parse cleanly with defaults.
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
        assert_eq!(parsed_legacy.mascot, "cat");
        assert_eq!(parsed_legacy.glow_theme, "violet");
        assert_eq!(parsed_legacy.scale_pct, 100);
        assert!(!parsed_legacy.minimal_notch);
        assert!(parsed_legacy.show_shelf);
        assert!(parsed_legacy.show_focus);
        assert!(parsed_legacy.clock_24h);
        assert_eq!(format_top_bar_clock(0, 5, true), "00:05");
        assert_eq!(format_top_bar_clock(0, 5, false), "12:05 AM");
        assert_eq!(format_top_bar_clock(12, 30, false), "12:30 PM");
        assert_eq!(format_top_bar_clock(15, 24, false), "3:24 PM");
        assert_eq!(format_top_bar_clock(15, 24, true), "15:24");
        assert_eq!(parsed_legacy.hover_delay_ms, 180);
        assert_eq!(parsed_legacy.trigger_mode, "hover");
        assert_eq!(parsed_legacy.hotkey, "");
        assert_eq!(parsed_legacy.position, "top-center");
        assert_eq!(parsed_legacy.custom_x_pct, 50);
        assert_eq!(parsed_legacy.custom_y_pct, 0);
        assert!(parsed_legacy.hide_apps.is_empty());
        assert!(parsed_legacy.reposition_apps.is_empty());
        assert_eq!(parsed_legacy.reposition_position, "bottom-right");

        // CSV strings are accepted for hide_apps and reposition_apps
        let mut csv_in = legacy.clone();
        csv_in.set("hide_apps", "Chrome, BRAVE.EXE, C:\\Apps\\edge.exe");
        let parsed_csv = TopBarSettings::parse(&csv_in).unwrap();
        assert_eq!(
            parsed_csv.hide_apps,
            vec!["chrome.exe", "brave.exe", "edge.exe"]
        );

        let mut bad_mode = s.json();
        bad_mode.set("mode", "sidebar");
        assert!(TopBarSettings::parse(&bad_mode).is_err());

        for mode in ["notch", "island", "split", "orb", "auto-reveal"] {
            let mut m = s.json();
            m.set("mode", mode);
            let parsed_m = TopBarSettings::parse(&m).unwrap();
            assert_eq!(parsed_m.mode, mode);
        }

        // Legacy removed "full" (Menu Bar) mode migrates cleanly to "notch".
        let mut legacy_full = s.json();
        legacy_full.set("mode", "full");
        assert_eq!(TopBarSettings::parse(&legacy_full).unwrap().mode, "notch");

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

    #[test]
    fn app_matching_normalizes_paths_case_and_exe_suffix() {
        let apps = parse_top_bar_apps("Chrome, BRAVE.EXE; C:\\Program Files\\Arc\\arc.exe");
        assert_eq!(apps, vec!["chrome.exe", "brave.exe", "arc.exe"]);
        assert!(top_bar_app_matches(&apps, "chrome.exe"));
        assert!(top_bar_app_matches(&apps, "CHROME"));
        assert!(top_bar_app_matches(&apps, r"C:\Apps\brave.exe"));
        assert!(!top_bar_app_matches(&apps, "firefox.exe"));
    }

    #[test]
    fn anchor_window_rect_handles_edges_bottom_dpi_secondary_and_custom() {
        // 1080p @ 100%
        let (lx, ly, bot) = compute_anchor_window_rect(
            (0, 0, 1920, 1080),
            (0, 0, 1920, 1032),
            "top-center",
            50,
            0,
            1.0,
            1.0,
            740.0,
            312.0,
            468.0,
            186.0,
        );
        assert_eq!((lx, ly, bot), ((1920 - 740) / 2, 0, false));

        // Top-right stays clear of edge and bottom-right sits above taskbar
        let (rx, ry, rbot) = compute_anchor_window_rect(
            (0, 0, 1920, 1080),
            (0, 0, 1920, 1032),
            "top-right",
            50,
            0,
            1.0,
            1.0,
            740.0,
            312.0,
            468.0,
            186.0,
        );
        assert!(rx > lx && ry == 0 && !rbot);

        let (bx, by, bbot) = compute_anchor_window_rect(
            (0, 0, 1920, 1080),
            (0, 0, 1920, 1032),
            "bottom-left",
            50,
            0,
            1.0,
            1.0,
            740.0,
            312.0,
            468.0,
            186.0,
        );
        assert!(bx < lx && by == 1032 - 312 && bbot);

        // Negative secondary monitor 2560x1440 @ 150%
        let (sx, sy, sbot) = compute_anchor_window_rect(
            (-2560, -100, 0, 1340),
            (-2560, -100, 0, 1270),
            "bottom-right",
            50,
            0,
            1.5,
            1.0,
            740.0,
            312.0,
            468.0,
            186.0,
        );
        assert!(sx < 0 && sx > -2560 && sy == 1270 - 468 && sbot);

        // Custom y crosses anchor at 50%
        let (_, cy49, cbot49) = compute_anchor_window_rect(
            (0, 0, 1920, 1080),
            (0, 0, 1920, 1032),
            "custom",
            25,
            49,
            1.0,
            1.0,
            740.0,
            312.0,
            468.0,
            186.0,
        );
        let (_, cy51, cbot51) = compute_anchor_window_rect(
            (0, 0, 1920, 1080),
            (0, 0, 1920, 1032),
            "custom",
            25,
            51,
            1.0,
            1.0,
            740.0,
            312.0,
            468.0,
            186.0,
        );
        let (_, cy0, _) = compute_anchor_window_rect(
            (0, 0, 1920, 1080),
            (0, 0, 1920, 1032),
            "custom",
            25,
            0,
            1.0,
            1.0,
            740.0,
            312.0,
            468.0,
            186.0,
        );
        let (_, cy100, _) = compute_anchor_window_rect(
            (0, 0, 1920, 1080),
            (0, 0, 1920, 1032),
            "custom",
            25,
            100,
            1.0,
            1.0,
            740.0,
            312.0,
            468.0,
            186.0,
        );
        assert!(!cbot49 && cbot51);
        assert!(cy0 >= 0 && cy49 > cy0 && cy51 < cy100 && cy100 <= 1032 - 312);
    }

    #[test]
    fn reactive_eyes_and_activity_helpers() {
        let mut s = TopBarSettings::default();
        assert!(s.reactive_eyes);
        s.reactive_eyes = false;
        assert!(!TopBarSettings::parse(&s.json()).unwrap().reactive_eyes);

        let mut legacy = Json::object();
        legacy.set("schema", 1).set("enabled", true);
        assert!(TopBarSettings::parse(&legacy).unwrap().reactive_eyes);

        assert_eq!(classify_app_activity(r"C:\Apps\Code.exe"), "coding");
        assert_eq!(classify_app_activity("WindowsTerminal.exe"), "coding");
        assert_eq!(classify_app_activity("Spotify.exe"), "media");
        assert_eq!(classify_app_activity("chrome"), "browser");
        assert_eq!(classify_app_activity("Discord.exe"), "chat");
        assert_eq!(classify_app_activity("explorer.exe"), "general");
        assert_eq!(classify_app_activity(""), "general");

        assert_eq!(UserActivityKind::Coding.as_str(), "coding");
        assert_eq!(UserActivityKind::Listening.as_str(), "listening");

        let (zx, zy, zp) = compute_cursor_eye_gaze((500.0, 20.0), (500.0, 20.0), 4.6, 2.5, 220.0);
        assert_eq!((zx, zy, zp), (0.0, 0.0, 1.0));

        let (lx, ly, lp) = compute_cursor_eye_gaze((500.0, 20.0), (100.0, 220.0), 4.6, 2.5, 220.0);
        assert!(lx < -2.0 && ly > 0.5 && lp < 0.2);

        let (rx, ry, rp) = compute_cursor_eye_gaze((500.0, 20.0), (560.0, 30.0), 4.6, 2.5, 220.0);
        assert!(rx > 0.5 && ry > 0.0 && rp > 0.7);

        let (nx, ny, _) = compute_cursor_eye_gaze((500.0, 20.0), (-1200.0, -300.0), 4.6, 2.5, 220.0);
        assert!(nx < -3.5 && nx > -4.6 && ny < 0.0 && ny > -2.5);

        let mut idx = 0;
        let mut seq = Vec::new();
        for _ in 0..6 {
            idx = next_idle_variety(idx);
            seq.push(idx);
        }
        assert_eq!(seq, vec![1, 2, 0, 1, 2, 0]);
    }

    #[test]
    fn top_bar_always_draggable_ignores_legacy_position_locked_and_defaults_toast_intercept() {
        let mut s = TopBarSettings::default();
        assert!(s.intercept_windows_toasts);
        assert!(s.show_downloads);
        assert!(s.show_live_calls);
        s.position = "custom".into();
        s.custom_x_pct = 32;
        s.custom_y_pct = 18;
        s.intercept_windows_toasts = false;
        s.show_downloads = false;
        s.show_live_calls = false;
        let json = s.json();
        assert!(json.get("position_locked").is_none());
        let parsed = TopBarSettings::parse(&json).expect("parse settings");
        assert_eq!(parsed.position, "custom");
        assert_eq!(parsed.custom_x_pct, 32);
        assert_eq!(parsed.custom_y_pct, 18);
        assert!(!parsed.intercept_windows_toasts);
        assert!(!parsed.show_downloads);
        assert!(!parsed.show_live_calls);

        // Legacy JSON with `position_locked: true` parses cleanly without error.
        let legacy = Json::parse(r#"{"schema":1,"enabled":true,"mode":"island","position_locked":true}"#).expect("legacy");
        let parsed_legacy = TopBarSettings::parse(&legacy).expect("parse legacy");
        assert!(parsed_legacy.intercept_windows_toasts);
        assert!(parsed_legacy.show_downloads);
        assert!(parsed_legacy.show_live_calls);
        assert_eq!(parsed_legacy.notification_mode(), "island");

        // All 3 notification display modes map cleanly and survive JSON round-trip.
        for (mode, want_island, want_intercept) in [
            ("island", true, true),
            ("both", true, false),
            ("windows", false, false),
        ] {
            let mut m = TopBarSettings::default();
            m.set_notification_mode(mode);
            assert_eq!(m.show_notifications, want_island);
            assert_eq!(m.intercept_windows_toasts, want_intercept);
            assert_eq!(m.notification_mode(), mode);
            let round = TopBarSettings::parse(&m.json()).expect("round-trip notif mode");
            assert_eq!(round.notification_mode(), mode);
        }

        // Top taskbar work_t > mon_t shifts top-anchored Island cleanly below the bar.
        let (_, top_y, _) = compute_anchor_window_rect(
            (0, 0, 1920, 1080),
            (0, 48, 1920, 1080),
            "top-center",
            50,
            0,
            1.0,
            1.0,
            760.0,
            340.0,
            504.0,
            242.0,
        );
        assert_eq!(top_y, 48);
    }

    #[test]
    fn four_edge_taskbar_and_island_clearance_matrix() {
        let mon = (0, 0, 1920, 1080);
        let cw = 760.0;
        let ch = 340.0;
        let ew = 504.0;
        let eh = 242.0;

        // Top taskbar (48px) + bottom-center Island sits flush at monitor bottom.
        let (_, by, bot_flag) = compute_anchor_window_rect(
            mon, (0, 48, 1920, 1080), "bottom-center", 50, 0, 1.0, 1.0, cw, ch, ew, eh,
        );
        assert!(bot_flag);
        assert_eq!(by, 1080 - ch as i32);

        // Top taskbar (48px) + top-center Island clears below top taskbar.
        let (_, ty, top_flag) = compute_anchor_window_rect(
            mon, (0, 48, 1920, 1080), "top-center", 50, 0, 1.0, 1.0, cw, ch, ew, eh,
        );
        assert!(!top_flag);
        assert_eq!(ty, 48);

        // Bottom taskbar (48px) + bottom-center Island clears above bottom taskbar.
        let (_, bby, bbot_flag) = compute_anchor_window_rect(
            mon, (0, 0, 1920, 1032), "bottom-center", 50, 0, 1.0, 1.0, cw, ch, ew, eh,
        );
        assert!(bbot_flag);
        assert_eq!(bby, 1032 - ch as i32);

        // Left taskbar (64px) + left Island clears right of left taskbar and centers vertically.
        let (llx, lly, lbot) = compute_anchor_window_rect(
            mon, (64, 0, 1920, 1080), "left", 50, 0, 1.0, 1.0, cw, ch, ew, eh,
        );
        assert!(!lbot);
        assert_eq!(llx, 64);
        assert_eq!(lly, (1080 - ch as i32) / 2);

        // Right taskbar (64px) + right Island clears left of right taskbar and centers vertically.
        let (rrx, rry, rbot) = compute_anchor_window_rect(
            mon, (0, 0, 1856, 1080), "right", 50, 0, 1.0, 1.0, cw, ch, ew, eh,
        );
        assert!(!rbot);
        assert_eq!(rrx, 1856 - cw as i32);
        assert_eq!(rry, (1080 - ch as i32) / 2);

        // Bottom taskbar (48px) + left/right Island centers within work area vertically.
        let (blx, bly, _) = compute_anchor_window_rect(
            mon, (0, 0, 1920, 1032), "left", 50, 0, 1.0, 1.0, cw, ch, ew, eh,
        );
        assert_eq!(blx, 0);
        assert_eq!(bly, (1032 - ch as i32) / 2);

        let (brx, bry, _) = compute_anchor_window_rect(
            mon, (0, 0, 1920, 1032), "right", 50, 0, 1.0, 1.0, cw, ch, ew, eh,
        );
        assert_eq!(brx, 1920 - cw as i32);
        assert_eq!(bry, (1032 - ch as i32) / 2);

        // Custom drag along Left/Right edge respects custom_y_pct cleanly.
        let (clx, cly_top, clb) = compute_anchor_window_rect(
            mon, (0, 0, 1920, 1032), "custom", 0, 20, 1.0, 1.0, cw, ch, ew, eh,
        );
        let (_, cly_bot, _) = compute_anchor_window_rect(
            mon, (0, 0, 1920, 1032), "custom", 0, 80, 1.0, 1.0, cw, ch, ew, eh,
        );
        assert!(!clb);
        assert_eq!(clx, 0);
        assert!(cly_bot > cly_top);
        assert!(cly_bot + ch as i32 <= 1032);

        let (crx, cry, _) = compute_anchor_window_rect(
            mon, (0, 0, 1920, 1032), "custom", 100, 60, 1.0, 1.0, cw, ch, ew, eh,
        );
        assert_eq!(crx, 1920 - cw as i32);
        assert!(cry > 0 && cry + ch as i32 <= 1032);

        assert_eq!(island_dock_edge("left", 50, 0), IslandDockEdge::Left);
        assert_eq!(island_dock_edge("right", 50, 0), IslandDockEdge::Right);
        assert_eq!(island_dock_edge("top-center", 50, 0), IslandDockEdge::Top);
        assert_eq!(island_dock_edge("bottom-center", 50, 0), IslandDockEdge::Bottom);
        assert_eq!(island_dock_edge("custom", 0, 10), IslandDockEdge::Left);
        assert_eq!(island_dock_edge("custom", 100, 10), IslandDockEdge::Right);
        assert_eq!(island_dock_edge("custom", 0, 90), IslandDockEdge::Left);
        assert_eq!(island_dock_edge("custom", 100, 90), IslandDockEdge::Right);
        assert_eq!(island_dock_edge("custom", 0, 0), IslandDockEdge::Top);
        assert_eq!(island_dock_edge("custom", 100, 100), IslandDockEdge::Bottom);
    }
}
