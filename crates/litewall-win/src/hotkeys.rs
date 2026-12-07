//! System-wide desktop wallpaper hotkeys registered via Win32 RegisterHotKey.
//! Uses zero background threads or keyboard hooks (WH_KEYBOARD_LL); the OS
//! delivers WM_HOTKEY directly to the controller window only on key press.

use litewall_core::settings::{parse_hotkey_binding, HotkeyBinding};
use litewall_core::Json;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_NEXT, VK_PAUSE, VK_PRIOR, VK_RIGHT,
    VK_SPACE, VK_UP,
};

pub const WM_HOTKEY_MSG: u32 = 0x0312;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum HotkeyAction {
    PauseResume = 1,
    MuteToggle = 2,
    NextWallpaper = 3,
    PrevWallpaper = 4,
}

impl HotkeyAction {
    pub fn from_id(id: usize) -> Option<Self> {
        match id {
            1 => Some(Self::PauseResume),
            2 => Some(Self::MuteToggle),
            3 => Some(Self::NextWallpaper),
            4 => Some(Self::PrevWallpaper),
            _ => None,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "pause" | "pause-resume" | "toggle-pause" => Some(Self::PauseResume),
            "mute" | "mute-toggle" | "toggle-mute" => Some(Self::MuteToggle),
            "next" => Some(Self::NextWallpaper),
            "previous" | "prev" => Some(Self::PrevWallpaper),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PauseResume => "Ctrl+Alt+P",
            Self::MuteToggle => "Ctrl+Alt+M",
            Self::NextWallpaper => "Ctrl+Alt+Right",
            Self::PrevWallpaper => "Ctrl+Alt+Left",
        }
    }
}

pub fn vk_from_key_name(key: &str) -> Option<u32> {
    let trimmed = key.trim();
    if trimmed.len() == 1 {
        let ch = trimmed.chars().next()?.to_ascii_uppercase();
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Some(u32::from(ch));
        }
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(num) = rest.parse::<u32>() {
            if (1..=12).contains(&num) {
                return Some(0x70 + (num - 1));
            }
        }
    }
    match upper.as_str() {
        "LEFT" | "ARROWLEFT" => Some(u32::from(VK_LEFT.0)),
        "RIGHT" | "ARROWRIGHT" => Some(u32::from(VK_RIGHT.0)),
        "UP" | "ARROWUP" => Some(u32::from(VK_UP.0)),
        "DOWN" | "ARROWDOWN" => Some(u32::from(VK_DOWN.0)),
        "SPACE" => Some(u32::from(VK_SPACE.0)),
        "PAUSE" => Some(u32::from(VK_PAUSE.0)),
        "HOME" => Some(u32::from(VK_HOME.0)),
        "END" => Some(u32::from(VK_END.0)),
        "PAGEUP" | "PGUP" => Some(u32::from(VK_PRIOR.0)),
        "PAGEDOWN" | "PGDN" => Some(u32::from(VK_NEXT.0)),
        _ => None,
    }
}

pub fn mods_from_binding(b: &HotkeyBinding) -> HOT_KEY_MODIFIERS {
    let mut flags = MOD_NOREPEAT.0;
    if b.ctrl {
        flags |= MOD_CONTROL.0;
    }
    if b.alt {
        flags |= MOD_ALT.0;
    }
    if b.shift {
        flags |= MOD_SHIFT.0;
    }
    if b.win {
        flags |= MOD_WIN.0;
    }
    HOT_KEY_MODIFIERS(flags)
}

pub struct GlobalHotkeys {
    hwnd: HWND,
    registered: [bool; 4],
    applied_specs: [String; 4],
}

impl Default for GlobalHotkeys {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalHotkeys {
    pub fn new() -> Self {
        Self {
            hwnd: HWND::default(),
            registered: [false; 4],
            applied_specs: [
                HotkeyAction::PauseResume.label().into(),
                HotkeyAction::MuteToggle.label().into(),
                HotkeyAction::NextWallpaper.label().into(),
                HotkeyAction::PrevWallpaper.label().into(),
            ],
        }
    }

    pub fn register(&mut self, hwnd: HWND) {
        self.register_bindings(hwnd, ["", "", "", ""]);
    }

    pub fn register_bindings(&mut self, hwnd: HWND, specs: [&str; 4]) {
        if hwnd.0.is_null() {
            return;
        }
        let defaults = [
            HotkeyAction::PauseResume,
            HotkeyAction::MuteToggle,
            HotkeyAction::NextWallpaper,
            HotkeyAction::PrevWallpaper,
        ];
        let effective: [String; 4] = std::array::from_fn(|i| {
            let trimmed = specs[i].trim();
            if trimmed.is_empty() {
                defaults[i].label().to_string()
            } else if let Some(parsed) = parse_hotkey_binding(trimmed) {
                parsed.canonical()
            } else {
                defaults[i].label().to_string()
            }
        });
        if self.hwnd == hwnd
            && self.applied_specs == effective
            && self.registered.iter().any(|&v| v)
        {
            return;
        }
        self.unregister();
        self.hwnd = hwnd;
        for (idx, action) in defaults.into_iter().enumerate() {
            let parsed = parse_hotkey_binding(&effective[idx])
                .or_else(|| parse_hotkey_binding(action.label()));
            self.registered[idx] = match parsed {
                Some(ref binding) => match vk_from_key_name(&binding.key) {
                    Some(vk) => {
                        let mods = mods_from_binding(binding);
                        unsafe { RegisterHotKey(Some(hwnd), action as i32, mods, vk) }.is_ok()
                    }
                    None => false,
                },
                None => false,
            };
        }
        self.applied_specs = effective;
    }

    pub fn unregister(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        let ids = [
            HotkeyAction::PauseResume as i32,
            HotkeyAction::MuteToggle as i32,
            HotkeyAction::NextWallpaper as i32,
            HotkeyAction::PrevWallpaper as i32,
        ];
        for (idx, id) in ids.into_iter().enumerate() {
            if self.registered[idx] {
                unsafe {
                    let _ = UnregisterHotKey(Some(self.hwnd), id);
                }
                self.registered[idx] = false;
            }
        }
        self.hwnd = HWND::default();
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

impl Drop for GlobalHotkeys {
    fn drop(&mut self) {
        self.unregister();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_id_and_name_mapping_roundtrips() {
        assert_eq!(HotkeyAction::from_id(1), Some(HotkeyAction::PauseResume));
        assert_eq!(HotkeyAction::from_id(2), Some(HotkeyAction::MuteToggle));
        assert_eq!(HotkeyAction::from_id(3), Some(HotkeyAction::NextWallpaper));
        assert_eq!(HotkeyAction::from_id(4), Some(HotkeyAction::PrevWallpaper));
        assert_eq!(HotkeyAction::from_id(0), None);
        assert_eq!(
            HotkeyAction::from_name("Pause"),
            Some(HotkeyAction::PauseResume)
        );
        assert_eq!(
            HotkeyAction::from_name("mute-toggle"),
            Some(HotkeyAction::MuteToggle)
        );
        assert_eq!(
            HotkeyAction::from_name("NEXT"),
            Some(HotkeyAction::NextWallpaper)
        );
        assert_eq!(
            HotkeyAction::from_name("prev"),
            Some(HotkeyAction::PrevWallpaper)
        );
        assert_eq!(HotkeyAction::PauseResume.label(), "Ctrl+Alt+P");
    }

    #[test]
    fn vk_and_modifiers_map_cleanly() {
        assert_eq!(vk_from_key_name("p"), Some(0x50));
        assert_eq!(vk_from_key_name("0"), Some(0x30));
        assert_eq!(vk_from_key_name("F1"), Some(0x70));
        assert_eq!(vk_from_key_name("F12"), Some(0x7B));
        assert_eq!(vk_from_key_name("Left"), Some(u32::from(VK_LEFT.0)));
        assert_eq!(vk_from_key_name("Right"), Some(u32::from(VK_RIGHT.0)));
        assert_eq!(vk_from_key_name("PageUp"), Some(u32::from(VK_PRIOR.0)));
        assert_eq!(vk_from_key_name("PageDown"), Some(u32::from(VK_NEXT.0)));
        assert_eq!(vk_from_key_name("F13"), None);

        let b = parse_hotkey_binding("win+shift+f9").unwrap();
        let mods = mods_from_binding(&b);
        assert_eq!(
            mods,
            HOT_KEY_MODIFIERS(MOD_WIN.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0)
        );
        assert_eq!(vk_from_key_name(&b.key), Some(0x78));
    }
}
