//! Platform-independent Radial App & Shortcut Wheel model, validation, polar
//! sector hit-testing, and spring animation math.

use crate::build::safe_link;
use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};
use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseTriggerButton {
    Left,
    Right,
    Middle,
    X1,
    X2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    Key(u32),
    Mouse(MouseTriggerButton),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerBinding {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub kind: TriggerKind,
}

const NAMED_VKS: &[(&str, u32, &str)] = &[
    ("BACKSPACE", 0x08, "Backspace"),
    ("BACK", 0x08, "Backspace"),
    ("TAB", 0x09, "Tab"),
    ("ENTER", 0x0D, "Enter"),
    ("RETURN", 0x0D, "Enter"),
    ("PAUSE", 0x13, "Pause"),
    ("CAPSLOCK", 0x14, "CapsLock"),
    ("CAPITAL", 0x14, "CapsLock"),
    ("SPACE", 0x20, "Space"),
    ("SPACEBAR", 0x20, "Space"),
    ("PAGEUP", 0x21, "PageUp"),
    ("PGUP", 0x21, "PageUp"),
    ("PRIOR", 0x21, "PageUp"),
    ("PAGEDOWN", 0x22, "PageDown"),
    ("PGDN", 0x22, "PageDown"),
    ("NEXT", 0x22, "PageDown"),
    ("END", 0x23, "End"),
    ("HOME", 0x24, "Home"),
    ("LEFT", 0x25, "Left"),
    ("ARROWLEFT", 0x25, "Left"),
    ("UP", 0x26, "Up"),
    ("ARROWUP", 0x26, "Up"),
    ("RIGHT", 0x27, "Right"),
    ("ARROWRIGHT", 0x27, "Right"),
    ("DOWN", 0x28, "Down"),
    ("ARROWDOWN", 0x28, "Down"),
    ("PRINTSCREEN", 0x2C, "PrintScreen"),
    ("PRTSC", 0x2C, "PrintScreen"),
    ("SNAPSHOT", 0x2C, "PrintScreen"),
    ("INSERT", 0x2D, "Insert"),
    ("INS", 0x2D, "Insert"),
    ("DELETE", 0x2E, "Delete"),
    ("DEL", 0x2E, "Delete"),
    ("APPS", 0x5D, "Apps"),
    ("MENU", 0x5D, "Apps"),
    ("NUMPADMULTIPLY", 0x6A, "NumpadMultiply"),
    ("MULTIPLY", 0x6A, "NumpadMultiply"),
    ("NUMPADADD", 0x6B, "NumpadAdd"),
    ("ADD", 0x6B, "NumpadAdd"),
    ("NUMPADSUBTRACT", 0x6D, "NumpadSubtract"),
    ("SUBTRACT", 0x6D, "NumpadSubtract"),
    ("NUMPADDECIMAL", 0x6E, "NumpadDecimal"),
    ("DECIMAL", 0x6E, "NumpadDecimal"),
    ("NUMPADDIVIDE", 0x6F, "NumpadDivide"),
    ("DIVIDE", 0x6F, "NumpadDivide"),
    ("NUMLOCK", 0x90, "NumLock"),
    ("SCROLLLOCK", 0x91, "ScrollLock"),
    ("SCROLL", 0x91, "ScrollLock"),
    ("BROWSERBACK", 0xA6, "BrowserBack"),
    ("BROWSERFORWARD", 0xA7, "BrowserForward"),
    ("BROWSERREFRESH", 0xA8, "BrowserRefresh"),
    ("BROWSERSTOP", 0xA9, "BrowserStop"),
    ("BROWSERSEARCH", 0xAA, "BrowserSearch"),
    ("BROWSERFAVORITES", 0xAB, "BrowserFavorites"),
    ("BROWSERHOME", 0xAC, "BrowserHome"),
    ("VOLUMEMUTE", 0xAD, "VolumeMute"),
    ("VOLUMEDOWN", 0xAE, "VolumeDown"),
    ("VOLUMEUP", 0xAF, "VolumeUp"),
    ("MEDIANEXT", 0xB0, "MediaNext"),
    ("MEDIANEXTTRACK", 0xB0, "MediaNext"),
    ("MEDIAPREV", 0xB1, "MediaPrev"),
    ("MEDIAPREVTRACK", 0xB1, "MediaPrev"),
    ("MEDIASTOP", 0xB2, "MediaStop"),
    ("MEDIAPLAYPAUSE", 0xB3, "MediaPlayPause"),
    ("LAUNCHMAIL", 0xB4, "LaunchMail"),
    ("LAUNCHMEDIASELECT", 0xB5, "LaunchMedia"),
    ("LAUNCHAPP1", 0xB6, "LaunchApp1"),
    ("LAUNCHAPP2", 0xB7, "LaunchApp2"),
    ("SEMICOLON", 0xBA, "Semicolon"),
    ("OEM1", 0xBA, "Semicolon"),
    ("EQUALS", 0xBB, "Equals"),
    ("OEMPLUS", 0xBB, "Equals"),
    ("COMMA", 0xBC, "Comma"),
    ("OEMCOMMA", 0xBC, "Comma"),
    ("MINUS", 0xBD, "Minus"),
    ("OEMMINUS", 0xBD, "Minus"),
    ("PERIOD", 0xBE, "Period"),
    ("OEMPERIOD", 0xBE, "Period"),
    ("SLASH", 0xBF, "Slash"),
    ("OEM2", 0xBF, "Slash"),
    ("BACKTICK", 0xC0, "Backtick"),
    ("GRAVE", 0xC0, "Backtick"),
    ("TILDE", 0xC0, "Backtick"),
    ("OEM3", 0xC0, "Backtick"),
    ("LEFTBRACKET", 0xDB, "LeftBracket"),
    ("OEM4", 0xDB, "LeftBracket"),
    ("BACKSLASH", 0xDC, "Backslash"),
    ("OEM5", 0xDC, "Backslash"),
    ("RIGHTBRACKET", 0xDD, "RightBracket"),
    ("OEM6", 0xDD, "RightBracket"),
    ("QUOTE", 0xDE, "Quote"),
    ("OEM7", 0xDE, "Quote"),
];

fn is_disallowed_main_vk(vk: u32) -> bool {
    matches!(
        vk,
        0x10..=0x12 // VK_SHIFT, VK_CONTROL, VK_MENU
        | 0x1B // VK_ESCAPE
        | 0x5B | 0x5C // VK_LWIN, VK_RWIN
        | 0xA0..=0xA5 // L/R Shift, Control, Alt
    )
}

/// Converts a key token (case-insensitive) to a Win32 Virtual-Key code.
pub fn key_name_to_vk(token: &str) -> Option<u32> {
    let trimmed = token.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper.len() == 1 {
        let ch = upper.as_bytes()[0];
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Some(u32::from(ch));
        }
        return match ch {
            b';' => Some(0xBA),
            b'=' => Some(0xBB),
            b',' => Some(0xBC),
            b'-' => Some(0xBD),
            b'.' => Some(0xBE),
            b'/' => Some(0xBF),
            b'`' | b'~' => Some(0xC0),
            b'[' => Some(0xDB),
            b'\\' => Some(0xDC),
            b']' => Some(0xDD),
            b'\'' => Some(0xDE),
            _ => None,
        };
    }
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(num) = rest.parse::<u32>() {
            if (1..=24).contains(&num) {
                return Some(0x70 + (num - 1));
            }
        }
    }
    if let Some(rest) = upper.strip_prefix("NUMPAD") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            let d = u32::from(rest.as_bytes()[0] - b'0');
            return Some(0x60 + d);
        }
    }
    if let Some(&(_, vk, _)) = NAMED_VKS.iter().find(|&&(alias, _, _)| alias == upper) {
        return Some(vk);
    }
    if let Some(hex) = upper.strip_prefix("VK_") {
        if let Ok(vk) = u32::from_str_radix(hex, 16) {
            if (0x08..=0xFE).contains(&vk) && !is_disallowed_main_vk(vk) {
                return Some(vk);
            }
        }
    }
    None
}

/// Converts a Win32 Virtual-Key code to a canonical key name.
pub fn vk_to_key_name(vk: u32) -> Option<String> {
    if is_disallowed_main_vk(vk) || !(0x08..=0xFE).contains(&vk) {
        return None;
    }
    if (0x30..=0x39).contains(&vk) || (0x41..=0x5A).contains(&vk) {
        return Some(char::from_u32(vk)?.to_string());
    }
    if (0x60..=0x69).contains(&vk) {
        return Some(format!("Numpad{}", vk - 0x60));
    }
    if (0x70..=0x87).contains(&vk) {
        return Some(format!("F{}", (vk - 0x70) + 1));
    }
    if let Some(&(_, _, canonical)) = NAMED_VKS.iter().find(|&&(_, code, _)| code == vk) {
        return Some(canonical.to_string());
    }
    Some(format!("VK_{vk:02X}"))
}

/// Returns `true` when `vk` is safe to bind without any modifier keys.
pub fn vk_allowed_standalone(vk: u32) -> bool {
    matches!(
        vk,
        0x13 // Pause
        | 0x14 // CapsLock
        | 0x2C // PrintScreen
        | 0x2D // Insert
        | 0x5D // Apps
        | 0x60..=0x6B // Numpad 0..9, Multiply, Add
        | 0x6D..=0x6F // Numpad Subtract, Decimal, Divide
        | 0x70..=0x87 // F1..F24
        | 0x90 // NumLock
        | 0x91 // ScrollLock
        | 0xA6..=0xB7 // Browser/Media/Launch keys
    )
}

fn mouse_token_to_button(token: &str) -> Option<MouseTriggerButton> {
    match token.trim().to_ascii_lowercase().as_str() {
        "mouseleft" | "leftclick" | "lbutton" | "mouse1" => Some(MouseTriggerButton::Left),
        "mouseright" | "rightclick" | "rbutton" | "mouse2" => Some(MouseTriggerButton::Right),
        "mousemiddle" | "middleclick" | "mbutton" | "mouse3" => Some(MouseTriggerButton::Middle),
        "mouse4" | "mouseback" | "xbutton1" | "mousex1" => Some(MouseTriggerButton::X1),
        "mouse5" | "mouseforward" | "xbutton2" | "mousex2" => Some(MouseTriggerButton::X2),
        _ => None,
    }
}

impl TriggerBinding {
    pub fn has_modifier(&self) -> bool {
        self.ctrl || self.alt || self.shift || self.win
    }

    pub fn from_vk(ctrl: bool, alt: bool, shift: bool, win: bool, vk: u32) -> Option<Self> {
        if is_disallowed_main_vk(vk) || vk_to_key_name(vk).is_none() {
            return None;
        }
        let has_mod = ctrl || alt || shift || win;
        if !has_mod && !vk_allowed_standalone(vk) {
            return None;
        }
        Some(Self {
            ctrl,
            alt,
            shift,
            win,
            kind: TriggerKind::Key(vk),
        })
    }

    pub fn from_mouse(
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
        button: MouseTriggerButton,
    ) -> Option<Self> {
        let has_mod = ctrl || alt || shift || win;
        if !has_mod && matches!(button, MouseTriggerButton::Left | MouseTriggerButton::Right) {
            return None;
        }
        Some(Self {
            ctrl,
            alt,
            shift,
            win,
            kind: TriggerKind::Mouse(button),
        })
    }

    fn modifier_parts(&self) -> Vec<&'static str> {
        let mut parts = Vec::with_capacity(5);
        if self.win {
            parts.push("Win");
        }
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts
    }

    pub fn canonical(&self) -> String {
        let mut parts: Vec<String> = self
            .modifier_parts()
            .into_iter()
            .map(str::to_string)
            .collect();
        let main = match self.kind {
            TriggerKind::Key(vk) => vk_to_key_name(vk).unwrap_or_else(|| format!("VK_{vk:02X}")),
            TriggerKind::Mouse(MouseTriggerButton::Left) => "MouseLeft".into(),
            TriggerKind::Mouse(MouseTriggerButton::Right) => "MouseRight".into(),
            TriggerKind::Mouse(MouseTriggerButton::Middle) => "MouseMiddle".into(),
            TriggerKind::Mouse(MouseTriggerButton::X1) => "Mouse4".into(),
            TriggerKind::Mouse(MouseTriggerButton::X2) => "Mouse5".into(),
        };
        parts.push(main);
        parts.join("+")
    }

    pub fn display_label(&self) -> String {
        let mut parts: Vec<String> = self
            .modifier_parts()
            .into_iter()
            .map(str::to_string)
            .collect();
        let main = match self.kind {
            TriggerKind::Key(vk) => vk_to_key_name(vk).unwrap_or_else(|| format!("VK_{vk:02X}")),
            TriggerKind::Mouse(MouseTriggerButton::Left) => "Left Click".into(),
            TriggerKind::Mouse(MouseTriggerButton::Right) => "Right Click".into(),
            TriggerKind::Mouse(MouseTriggerButton::Middle) => "Mouse Middle".into(),
            TriggerKind::Mouse(MouseTriggerButton::X1) => "Mouse Back".into(),
            TriggerKind::Mouse(MouseTriggerButton::X2) => "Mouse Forward".into(),
        };
        parts.push(main);
        parts.join("+")
    }
}

pub fn parse_trigger_binding(raw: &str) -> Option<TriggerBinding> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut win = false;
    let mut kind: Option<TriggerKind> = None;

    for part in trimmed.split('+') {
        let token = part.trim();
        if token.is_empty() {
            return None;
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => {
                if kind.is_some() || ctrl {
                    return None;
                }
                ctrl = true;
            }
            "alt" => {
                if kind.is_some() || alt {
                    return None;
                }
                alt = true;
            }
            "shift" => {
                if kind.is_some() || shift {
                    return None;
                }
                shift = true;
            }
            "win" | "super" | "meta" => {
                if kind.is_some() || win {
                    return None;
                }
                win = true;
            }
            _ => {
                if kind.is_some() {
                    return None;
                }
                if let Some(btn) = mouse_token_to_button(token) {
                    kind = Some(TriggerKind::Mouse(btn));
                } else {
                    kind = Some(TriggerKind::Key(key_name_to_vk(token)?));
                }
            }
        }
    }

    match kind? {
        TriggerKind::Key(vk) => TriggerBinding::from_vk(ctrl, alt, shift, win, vk),
        TriggerKind::Mouse(btn) => TriggerBinding::from_mouse(ctrl, alt, shift, win, btn),
    }
}

pub const MAX_RADIAL_ITEMS: usize = 12;
pub const RADIAL_LAUNCH_MODES: &[&str] = &["hover-instant", "hover-dwell", "click"];
pub const RADIAL_ANIM_SPEEDS: &[&str] = &["instant", "snappy", "smooth", "cinematic"];
pub const RADIAL_EDGES: &[&str] = &["right", "left", "bottom-right", "top-right"];
pub const RADIAL_KINDS: &[&str] = &["app", "folder", "url", "action"];

pub const SAFE_ACTIONS: &[&str] = &[
    "thispc", "explorer", "browser", "terminal", "settings", "taskmgr", "drive_d", "notepad",
    "calc", "litewall",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadialItem {
    pub id: String,
    pub label: String,
    pub target: String,
    pub args: String,
    pub kind: String,
}

impl RadialItem {
    pub fn new(id: &str, label: &str, target: &str, args: &str, kind: &str) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            target: target.into(),
            args: args.into(),
            kind: kind.into(),
        }
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("id", self.id.clone())
            .set("label", self.label.clone())
            .set("target", self.target.clone())
            .set("kind", self.kind.clone());
        if !self.args.is_empty() {
            value.set("args", self.args.clone());
        }
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(value, &["id", "label", "target", "args", "kind"])?;
        let id = field(value, "id", "")?;
        let label = field(value, "label", "")?;
        let target = field(value, "target", "")?;
        let args = field(value, "args", "")?;
        let kind = field(value, "kind", "app")?;
        if id.trim().is_empty() || id.len() > 64 {
            return Err(Error::new("invalid radial item id"));
        }
        if label.trim().is_empty() || label.len() > 48 || label.chars().any(char::is_control) {
            return Err(Error::new("invalid radial item label"));
        }
        if !RADIAL_KINDS.contains(&kind.as_str()) {
            return Err(Error::new("invalid radial item kind"));
        }
        validate_radial_target(&kind, &target)?;
        if args.len() > 512 || args.chars().any(char::is_control) {
            return Err(Error::new("invalid radial item args"));
        }
        Ok(Self {
            id,
            label,
            target,
            args,
            kind,
        })
    }
}

pub fn validate_radial_target(kind: &str, target: &str) -> Result<()> {
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_control) {
        return Err(Error::new("invalid radial target"));
    }
    match kind {
        "action" => {
            let action = trimmed.strip_prefix("action:").unwrap_or(trimmed);
            if !SAFE_ACTIONS.contains(&action) {
                return Err(Error::new("unknown built-in radial action"));
            }
            Ok(())
        }
        "url" => {
            if !safe_link(trimmed) {
                return Err(Error::new("radial URL must be a safe https:// link"));
            }
            Ok(())
        }
        "app" | "folder" => {
            if trimmed.starts_with(r"\\")
                || trimmed.starts_with("//")
                || trimmed
                    .chars()
                    .any(|c| matches!(c, '<' | '>' | '|' | '"' | '*' | '?'))
            {
                return Err(Error::new("unsafe local path in radial item"));
            }
            Ok(())
        }
        _ => Err(Error::new("invalid radial kind")),
    }
}

pub fn default_items() -> Vec<RadialItem> {
    vec![
        RadialItem::new("thispc", "This PC", "action:thispc", "", "action"),
        RadialItem::new("browser", "Browser", "action:browser", "", "action"),
        RadialItem::new("taskmgr", "Task Manager", "action:taskmgr", "", "action"),
        RadialItem::new("drive_d", "Drive D", "action:drive_d", "", "action"),
        RadialItem::new("settings", "Settings", "action:settings", "", "action"),
    ]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadialSettings {
    pub enabled: bool,
    pub hotkey: String,
    pub launch_mode: String,
    pub dwell_ms: u16,
    pub outer_flick_launch: bool,
    pub radius_dip: u16,
    pub anim_speed: String,
    pub glass_opacity: u8,
    pub floating_button: bool,
    pub floating_edge: String,
    pub hide_on_overlap: bool,
    pub hide_in_fullscreen: bool,
    pub items: Vec<RadialItem>,
}

impl Default for RadialSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: "Ctrl+Alt+Space".into(),
            launch_mode: "hover-instant".into(),
            dwell_ms: 140,
            outer_flick_launch: true,
            radius_dip: 138,
            anim_speed: "snappy".into(),
            glass_opacity: 88,
            floating_button: true,
            floating_edge: "right".into(),
            hide_on_overlap: true,
            hide_in_fullscreen: true,
            items: default_items(),
        }
    }
}

fn parse_bool(value: &Json, key: &str, current: &mut bool) -> Result<()> {
    if let Some(v) = value.get(key) {
        *current = v
            .as_bool()
            .ok_or_else(|| Error::new(format!("invalid radial {key}")))?;
    }
    Ok(())
}

fn parse_u32_range(value: &Json, key: &str, min: u32, max: u32, current: u32) -> Result<u32> {
    let Some(v) = value.get(key) else {
        return Ok(current);
    };
    let n = v
        .as_f64()
        .ok_or_else(|| Error::new(format!("invalid radial {key}")))?;
    if !n.is_finite() || n != n.round() || n < f64::from(min) || n > f64::from(max) {
        return Err(Error::new(format!("invalid radial {key} range")));
    }
    Ok(n as u32)
}

impl RadialSettings {
    pub fn json(&self) -> Json {
        let mut items = Json::array();
        for item in self.items.iter().take(MAX_RADIAL_ITEMS) {
            items.push(item.json());
        }
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("enabled", self.enabled)
            .set("hotkey", self.hotkey.clone())
            .set("launch_mode", self.launch_mode.clone())
            .set("dwell_ms", f64::from(self.dwell_ms))
            .set("outer_flick_launch", self.outer_flick_launch)
            .set("radius_dip", f64::from(self.radius_dip))
            .set("anim_speed", self.anim_speed.clone())
            .set("glass_opacity", f64::from(self.glass_opacity))
            .set("floating_button", self.floating_button)
            .set("floating_edge", self.floating_edge.clone())
            .set("hide_on_overlap", self.hide_on_overlap)
            .set("hide_in_fullscreen", self.hide_in_fullscreen)
            .set("items", items);
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(
            value,
            &[
                "schema",
                "enabled",
                "hotkey",
                "launch_mode",
                "dwell_ms",
                "outer_flick_launch",
                "radius_dip",
                "anim_speed",
                "glass_opacity",
                "floating_button",
                "floating_edge",
                "hide_on_overlap",
                "hide_in_fullscreen",
                "items",
            ],
        )?;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported radial schema"));
            }
        }
        let mut out = Self::default();
        parse_bool(value, "enabled", &mut out.enabled)?;
        let raw_hotkey = field(value, "hotkey", &out.hotkey)?;
        if raw_hotkey.trim().is_empty() {
            out.hotkey.clear();
        } else {
            let parsed = parse_trigger_binding(&raw_hotkey)
                .ok_or_else(|| Error::new("invalid radial hotkey binding"))?;
            out.hotkey = parsed.canonical();
        }
        out.launch_mode = field(value, "launch_mode", &out.launch_mode)?;
        if !RADIAL_LAUNCH_MODES.contains(&out.launch_mode.as_str()) {
            return Err(Error::new("invalid radial launch_mode"));
        }
        out.dwell_ms = parse_u32_range(value, "dwell_ms", 80, 600, u32::from(out.dwell_ms))? as u16;
        parse_bool(value, "outer_flick_launch", &mut out.outer_flick_launch)?;
        out.radius_dip =
            parse_u32_range(value, "radius_dip", 105, 190, u32::from(out.radius_dip))? as u16;
        out.anim_speed = field(value, "anim_speed", &out.anim_speed)?;
        if !RADIAL_ANIM_SPEEDS.contains(&out.anim_speed.as_str()) {
            return Err(Error::new("invalid radial anim_speed"));
        }
        out.glass_opacity =
            parse_u32_range(value, "glass_opacity", 55, 100, u32::from(out.glass_opacity))? as u8;
        parse_bool(value, "floating_button", &mut out.floating_button)?;
        out.floating_edge = field(value, "floating_edge", &out.floating_edge)?;
        if !RADIAL_EDGES.contains(&out.floating_edge.as_str()) {
            return Err(Error::new("invalid radial floating_edge"));
        }
        parse_bool(value, "hide_on_overlap", &mut out.hide_on_overlap)?;
        parse_bool(value, "hide_in_fullscreen", &mut out.hide_in_fullscreen)?;
        if let Some(arr) = value.get("items") {
            let list = arr
                .as_array()
                .ok_or_else(|| Error::new("invalid radial items array"))?;
            if list.len() > MAX_RADIAL_ITEMS {
                return Err(Error::new("too many radial items"));
            }
            let mut parsed = Vec::with_capacity(list.len());
            for entry in list {
                parsed.push(RadialItem::parse(entry)?);
            }
            out.items = parsed;
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PolarHit {
    pub index: Option<usize>,
    pub distance: f32,
    pub in_dead_zone: bool,
    pub past_outer_flick: bool,
    pub angle_rad: f32,
}

/// Returns the center angle in radians for radial node `index` of `count`,
/// starting at 12 o'clock (`-PI / 2`) and proceeding clockwise.
pub fn node_angle_rad(index: usize, count: usize) -> f32 {
    if count == 0 {
        return -PI * 0.5;
    }
    -PI * 0.5 + (index as f32) * (TAU / count as f32)
}

/// Divides the wheel outside `inner_dead_r` into full 360-degree Voronoi angular
/// sectors centered on each item angle.
pub fn hit_test_wheel(
    dx: f32,
    dy: f32,
    item_count: usize,
    inner_dead_r: f32,
    outer_flick_r: f32,
) -> PolarHit {
    let distance = (dx * dx + dy * dy).sqrt();
    let angle_rad = dy.atan2(dx);
    if item_count == 0 || distance < inner_dead_r {
        return PolarHit {
            index: None,
            distance,
            in_dead_zone: true,
            past_outer_flick: false,
            angle_rad,
        };
    }
    let step = TAU / item_count as f32;
    let from_top = (angle_rad + PI * 0.5).rem_euclid(TAU);
    let shifted = (from_top + step * 0.5).rem_euclid(TAU);
    let idx = ((shifted / step).floor() as usize).min(item_count - 1);
    PolarHit {
        index: Some(idx),
        distance,
        in_dead_zone: false,
        past_outer_flick: distance >= outer_flick_r,
        angle_rad,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
}

impl Spring {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
        }
    }

    pub fn step(&mut self, target: f32, stiffness: f32, damping: f32, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let mut remaining = dt.min(0.05);
        const MAX_STEP: f32 = 1.0 / 240.0;
        while remaining > 0.0 {
            let h = remaining.min(MAX_STEP);
            let force = (target - self.value) * stiffness - self.velocity * damping;
            self.velocity += force * h;
            self.value += self.velocity * h;
            remaining -= h;
        }
    }

    pub fn is_settled(&self, target: f32, eps: f32) -> bool {
        (target - self.value).abs() <= eps && self.velocity.abs() <= eps * 8.0
    }

    pub fn snap(&mut self, target: f32) {
        self.value = target;
        self.velocity = 0.0;
    }
}

pub fn spring_params(anim_speed: &str) -> (f32, f32) {
    match anim_speed {
        "instant" => (2400.0, 98.0),
        "smooth" => (360.0, 28.0),
        "cinematic" => (220.0, 22.0),
        _ => (560.0, 34.0), // "snappy"
    }
}

pub fn normalize_angle_rad(angle: f32) -> f32 {
    let wrapped = (angle + PI).rem_euclid(TAU) - PI;
    if wrapped == -PI {
        PI
    } else {
        wrapped
    }
}

/// Steps an angular spring across the `-PI..=PI` wrap seam via shortest arc.
pub fn step_angle(
    current: &mut f32,
    velocity: &mut f32,
    target: f32,
    stiffness: f32,
    damping: f32,
    dt: f32,
) {
    let diff = normalize_angle_rad(target - *current);
    let unwrapped_target = *current + diff;
    let mut s = Spring {
        value: *current,
        velocity: *velocity,
    };
    s.step(unwrapped_target, stiffness, damping, dt);
    *current = normalize_angle_rad(s.value);
    *velocity = s.velocity;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radial_settings_roundtrip_and_security_validation() {
        let s = RadialSettings::default();
        assert_eq!(s.items.len(), 5);
        assert_eq!(
            s.items
                .iter()
                .map(|i| (i.id.as_str(), i.label.as_str(), i.target.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("thispc", "This PC", "action:thispc"),
                ("browser", "Browser", "action:browser"),
                ("taskmgr", "Task Manager", "action:taskmgr"),
                ("drive_d", "Drive D", "action:drive_d"),
                ("settings", "Settings", "action:settings"),
            ]
        );
        assert!(s.hide_on_overlap);
        assert!(s.hide_in_fullscreen);
        let parsed = RadialSettings::parse(&s.json()).unwrap();
        assert_eq!(parsed, s);

        let mut custom = s.clone();
        custom.hide_on_overlap = false;
        custom.hide_in_fullscreen = false;
        let round_custom = RadialSettings::parse(&custom.json()).unwrap();
        assert!(!round_custom.hide_on_overlap);
        assert!(!round_custom.hide_in_fullscreen);

        // Legacy configs missing newer visibility flags fall back to enabled.
        let mut legacy = Json::object();
        legacy.set("schema", 1).set("enabled", true);
        let parsed_legacy = RadialSettings::parse(&legacy).unwrap();
        assert!(parsed_legacy.hide_on_overlap);
        assert!(parsed_legacy.hide_in_fullscreen);

        let bad_url = RadialItem::new("bad", "Local", "http://127.0.0.1/test", "", "url");
        assert!(RadialItem::parse(&bad_url.json()).is_err());

        let bad_unc = RadialItem::new("unc", "Share", r"\\server\share\app.exe", "", "app");
        assert!(RadialItem::parse(&bad_unc.json()).is_err());

        let bad_action = RadialItem::new("act", "Unknown", "action:format_disk", "", "action");
        assert!(RadialItem::parse(&bad_action.json()).is_err());

        let good_url = RadialItem::new("web", "MotionBGs", "https://motionbgs.com/", "", "url");
        assert!(RadialItem::parse(&good_url.json()).is_ok());
    }

    #[test]
    fn polar_hit_test_sectors_and_dead_zone() {
        let dead = hit_test_wheel(10.0, 10.0, 8, 42.0, 210.0);
        assert!(dead.in_dead_zone);
        assert_eq!(dead.index, None);

        // 12 o'clock -> slot 0
        let top = hit_test_wheel(0.0, -100.0, 8, 42.0, 210.0);
        assert_eq!(top.index, Some(0));
        assert!(!top.past_outer_flick);

        // 3 o'clock -> slot 2 of 8
        let right = hit_test_wheel(220.0, 0.0, 8, 42.0, 210.0);
        assert_eq!(right.index, Some(2));
        assert!(right.past_outer_flick);

        // 6 o'clock -> slot 4 of 8
        let bottom = hit_test_wheel(0.0, 100.0, 8, 42.0, 210.0);
        assert_eq!(bottom.index, Some(4));

        // 9 o'clock -> slot 6 of 8
        let left = hit_test_wheel(-100.0, 0.0, 8, 42.0, 210.0);
        assert_eq!(left.index, Some(6));
    }

    #[test]
    fn spring_converges_and_angle_wraps_shortest_arc() {
        let (stiff, damp) = spring_params("snappy");
        let mut s = Spring::new(0.0);
        for _ in 0..120 {
            s.step(1.0, stiff, damp, 1.0 / 120.0);
        }
        assert!(s.is_settled(1.0, 0.005));

        let mut angle = 3.0f32;
        let mut vel = 0.0f32;
        // Target -3.0 is only ~0.28 rad away across PI (not 6.0 rad backwards).
        step_angle(&mut angle, &mut vel, -3.0, stiff, damp, 1.0 / 60.0);
        assert!(angle.abs() > 2.8);
    }

    #[test]
    fn trigger_binding_parses_keyboard_and_mouse_safely() {
        // Keyboard combos & standalone function/special keys
        let b1 = parse_trigger_binding("ctrl+alt+space").unwrap();
        assert_eq!(b1.canonical(), "Ctrl+Alt+Space");
        assert_eq!(b1.display_label(), "Ctrl+Alt+Space");

        let b2 = parse_trigger_binding("F9").unwrap();
        assert_eq!(b2.canonical(), "F9");
        assert_eq!(b2.kind, TriggerKind::Key(0x78));

        let b3 = parse_trigger_binding("f16").unwrap();
        assert_eq!(b3.canonical(), "F16");
        assert_eq!(b3.kind, TriggerKind::Key(0x7F));

        let b4 = parse_trigger_binding("CapsLock").unwrap();
        assert_eq!(b4.canonical(), "CapsLock");

        let b5 = parse_trigger_binding("shift+numpad0").unwrap();
        assert_eq!(b5.canonical(), "Shift+Numpad0");

        // Standalone mouse buttons (Middle, X1/Back, X2/Forward)
        let m1 = parse_trigger_binding("mousemiddle").unwrap();
        assert_eq!(m1.canonical(), "MouseMiddle");
        assert_eq!(m1.display_label(), "Mouse Middle");
        assert_eq!(m1.kind, TriggerKind::Mouse(MouseTriggerButton::Middle));

        let m2 = parse_trigger_binding("XButton1").unwrap();
        assert_eq!(m2.canonical(), "Mouse4");
        assert_eq!(m2.display_label(), "Mouse Back");

        let m3 = parse_trigger_binding("mouse5").unwrap();
        assert_eq!(m3.canonical(), "Mouse5");
        assert_eq!(m3.display_label(), "Mouse Forward");

        // Modifier + Left/Right Click allowed
        let m4 = parse_trigger_binding("alt+mouseright").unwrap();
        assert_eq!(m4.canonical(), "Alt+MouseRight");
        assert_eq!(m4.display_label(), "Alt+Right Click");

        let m5 = parse_trigger_binding("ctrl+LeftClick").unwrap();
        assert_eq!(m5.canonical(), "Ctrl+MouseLeft");

        // Bare typing keys, Escape, and bare Left/Right clicks are rejected
        assert!(parse_trigger_binding("A").is_none());
        assert!(parse_trigger_binding("Space").is_none());
        assert!(parse_trigger_binding("Escape").is_none());
        assert!(parse_trigger_binding("Ctrl+Escape").is_none());
        assert!(parse_trigger_binding("MouseLeft").is_none());
        assert!(parse_trigger_binding("MouseRight").is_none());
        assert!(parse_trigger_binding("Ctrl+Alt").is_none());

        // RadialSettings roundtrip with mouse binding
        let mut s = RadialSettings::default();
        s.hotkey = "Mouse4".into();
        let round = RadialSettings::parse(&s.json()).unwrap();
        assert_eq!(round.hotkey, "Mouse4");
    }
}
