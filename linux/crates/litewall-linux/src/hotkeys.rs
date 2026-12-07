//! Native KDE KGlobalAccel global hotkey integration (works on Wayland and X11).

use litewall_core::settings::parse_hotkey_binding;
use litewall_core::Json;
use std::sync::mpsc::Sender;
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::MatchRule;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    PauseResume = 1,
    MuteToggle = 2,
    NextWallpaper = 3,
    PrevWallpaper = 4,
}

impl HotkeyAction {
    pub fn unique_name(self) -> &'static str {
        match self {
            Self::PauseResume => "litewallpaper_pause_resume",
            Self::MuteToggle => "litewallpaper_mute_toggle",
            Self::NextWallpaper => "litewallpaper_next",
            Self::PrevWallpaper => "litewallpaper_previous",
        }
    }

    pub fn friendly_name(self) -> &'static str {
        match self {
            Self::PauseResume => "Pause or Resume Wallpaper",
            Self::MuteToggle => "Mute or Unmute Wallpaper Audio",
            Self::NextWallpaper => "Next Wallpaper in Playlist",
            Self::PrevWallpaper => "Previous Wallpaper in Playlist",
        }
    }

    pub fn default_spec(self) -> &'static str {
        match self {
            Self::PauseResume => "Ctrl+Alt+P",
            Self::MuteToggle => "Ctrl+Alt+M",
            Self::NextWallpaper => "Ctrl+Alt+Right",
            Self::PrevWallpaper => "Ctrl+Alt+Left",
        }
    }

    pub fn from_unique_name(name: &str) -> Option<Self> {
        match name {
            "litewallpaper_pause_resume" => Some(Self::PauseResume),
            "litewallpaper_mute_toggle" => Some(Self::MuteToggle),
            "litewallpaper_next" => Some(Self::NextWallpaper),
            "litewallpaper_previous" => Some(Self::PrevWallpaper),
            _ => None,
        }
    }
}

/// Converts a canonical hotkey string (`Ctrl+Alt+P`, `Win+Alt+Right`, ...) into
/// the exact Qt key+modifier bitmask expected by `org.kde.KGlobalAccel`.
pub fn hotkey_to_qt_key_code(spec: &str) -> Option<i32> {
    let b = parse_hotkey_binding(spec)?;
    let mut mods: u32 = 0;
    if b.shift {
        mods |= 0x0200_0000; // Qt::ShiftModifier
    }
    if b.ctrl {
        mods |= 0x0400_0000; // Qt::ControlModifier
    }
    if b.alt {
        mods |= 0x0800_0000; // Qt::AltModifier
    }
    if b.win {
        mods |= 0x1000_0000; // Qt::MetaModifier
    }
    let key: u32 = match b.key.as_str() {
        k if k.len() == 1 => {
            let ch = k.chars().next()?;
            if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
                u32::from(ch)
            } else {
                return None;
            }
        }
        "Space" => 0x20,
        "Left" => 0x0100_0012,
        "Up" => 0x0100_0013,
        "Right" => 0x0100_0014,
        "Down" => 0x0100_0015,
        "Pause" => 0x0100_0008,
        "Home" => 0x0100_0010,
        "End" => 0x0100_0011,
        "PageUp" => 0x0100_0016,
        "PageDown" => 0x0100_0017,
        f if f.starts_with('F') => {
            let num = f[1..].parse::<u32>().ok()?;
            if (1..=12).contains(&num) {
                0x0100_0030 + (num - 1)
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some((mods | key) as i32)
}

pub struct GlobalHotkeys {
    registered: [bool; 4],
    applied_specs: [String; 4],
    component_path: String,
    listener_started: bool,
}

impl GlobalHotkeys {
    pub fn new() -> Self {
        Self {
            registered: [false; 4],
            applied_specs: [
                HotkeyAction::PauseResume.default_spec().into(),
                HotkeyAction::MuteToggle.default_spec().into(),
                HotkeyAction::NextWallpaper.default_spec().into(),
                HotkeyAction::PrevWallpaper.default_spec().into(),
            ],
            component_path: String::new(),
            listener_started: false,
        }
    }

    pub fn sync(&mut self, enabled: bool, specs: [&str; 4], tx: Option<&Sender<HotkeyAction>>) {
        if !enabled {
            self.unregister();
            return;
        }
        let actions = [
            HotkeyAction::PauseResume,
            HotkeyAction::MuteToggle,
            HotkeyAction::NextWallpaper,
            HotkeyAction::PrevWallpaper,
        ];
        let effective: [String; 4] = std::array::from_fn(|i| {
            let trimmed = specs[i].trim();
            if trimmed.is_empty() {
                actions[i].default_spec().to_string()
            } else if let Some(parsed) = parse_hotkey_binding(trimmed) {
                parsed.canonical()
            } else {
                actions[i].default_spec().to_string()
            }
        });

        if self.applied_specs == effective && self.registered.iter().any(|&v| v) {
            return;
        }

        let Ok(conn) = Connection::session() else {
            self.registered = [false; 4];
            return;
        };
        let Ok(kga) = Proxy::new(
            &conn,
            "org.kde.kglobalaccel",
            "/kglobalaccel",
            "org.kde.KGlobalAccel",
        ) else {
            self.registered = [false; 4];
            return;
        };

        for (idx, action) in actions.into_iter().enumerate() {
            let Some(qt_code) = hotkey_to_qt_key_code(&effective[idx]) else {
                self.registered[idx] = false;
                continue;
            };
            let action_id = [
                "LiteWallpaper",
                action.unique_name(),
                "Lite Wallpaper",
                action.friendly_name(),
            ];
            let reg_ok = kga
                .call::<_, _, ()>("doRegister", &(&action_id[..],))
                .is_ok();
            let set_ok = reg_ok
                && kga
                    .call::<_, _, Vec<i32>>("setShortcut", &(&action_id[..], vec![qt_code], 0x2u32))
                    .is_ok();
            self.registered[idx] = set_ok;
        }

        if let Ok(path) = kga.call::<_, _, zbus::zvariant::OwnedObjectPath>(
            "getComponent",
            &("LiteWallpaper",),
        ) {
            self.component_path = path.as_str().to_string();
        }
        self.applied_specs = effective;

        if !self.listener_started {
            if let Some(sender) = tx.cloned() {
                if !self.component_path.is_empty() && self.active_count() > 0 {
                    let comp_path = self.component_path.clone();
                    self.listener_started = true;
                    let _ = std::thread::Builder::new()
                        .name("lw-hotkeys".into())
                        .spawn(move || listen_kglobalaccel_signals(comp_path, sender));
                }
            }
        }
    }

    pub fn unregister(&mut self) {
        if !self.registered.iter().any(|&v| v) {
            return;
        }
        if let Ok(conn) = Connection::session() {
            if let Ok(kga) = Proxy::new(
                &conn,
                "org.kde.kglobalaccel",
                "/kglobalaccel",
                "org.kde.KGlobalAccel",
            ) {
                for action in [
                    HotkeyAction::PauseResume,
                    HotkeyAction::MuteToggle,
                    HotkeyAction::NextWallpaper,
                    HotkeyAction::PrevWallpaper,
                ] {
                    let _ = kga.call::<_, _, bool>(
                        "cleanComponent",
                        &(action.unique_name(),),
                    );
                }
                let _ = kga.call::<_, _, bool>("cleanComponent", &("LiteWallpaper",));
            }
        }
        self.registered = [false; 4];
    }

    pub fn active_count(&self) -> usize {
        self.registered.iter().filter(|&&r| r).count()
    }

    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        let mut bindings = Json::object();
        bindings
            .set("pause_resume", self.applied_specs[0].clone())
            .set("mute_toggle", self.applied_specs[1].clone())
            .set("next", self.applied_specs[2].clone())
            .set("previous", self.applied_specs[3].clone());
        obj.set("active", self.active_count() as f64)
            .set("pause_resume", self.registered[0])
            .set("mute_toggle", self.registered[1])
            .set("next", self.registered[2])
            .set("previous", self.registered[3])
            .set("bindings", bindings);
        obj
    }
}

impl Default for GlobalHotkeys {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for GlobalHotkeys {
    fn drop(&mut self) {
        self.unregister();
    }
}

fn listen_kglobalaccel_signals(component_path: String, tx: Sender<HotkeyAction>) {
    let Ok(conn) = Connection::session() else {
        return;
    };
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&conn) else {
        return;
    };
    let rule_str = format!(
        "type='signal',sender='org.kde.kglobalaccel',path='{component_path}',interface='org.kde.kglobalaccel.Component',member='globalShortcutPressed'"
    );
    if let Ok(rule) = MatchRule::try_from(rule_str.as_str()) {
        let _ = dbus.add_match_rule(rule);
    }
    for msg in MessageIterator::from(&conn) {
        let Ok(msg) = msg else { continue };
        let header = msg.header();
        if header.member().map(|m| m.as_str()) == Some("globalShortcutPressed") {
            if let Ok((_comp, action_unique, _ts)) =
                msg.body().deserialize::<(String, String, i64)>()
            {
                if let Some(action) = HotkeyAction::from_unique_name(&action_unique) {
                    if tx.send(action).is_err() {
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qt_key_code_conversion_matches_modifiers_and_keys() {
        assert_eq!(hotkey_to_qt_key_code("Ctrl+Alt+P"), Some(0x0C00_0050));
        assert_eq!(
            hotkey_to_qt_key_code("Win+Shift+Right"),
            Some(0x1200_0000 | 0x0100_0014)
        );
        assert_eq!(
            hotkey_to_qt_key_code("Alt+F9"),
            Some(0x0800_0000 | (0x0100_0030 + 8))
        );
        assert_eq!(hotkey_to_qt_key_code("P"), None);
    }
}
