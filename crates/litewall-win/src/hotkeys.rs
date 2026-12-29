//! System-wide desktop wallpaper hotkeys registered via Win32 RegisterHotKey.
//! Uses zero background threads or keyboard hooks (WH_KEYBOARD_LL); the OS
//! delivers WM_HOTKEY directly to the controller window only on key press.

use litewall_core::radial::{key_name_to_vk, parse_trigger_binding, TriggerBinding, TriggerKind};
use litewall_core::settings::{parse_hotkey_binding, HotkeyBinding};
use litewall_core::Json;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};

pub const WM_HOTKEY_MSG: u32 = 0x0312;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum HotkeyAction {
    PauseResume = 1,
    MuteToggle = 2,
    NextWallpaper = 3,
    PrevWallpaper = 4,
    RadialMenu = 5,
    LockScreen = 6,
    TopBar = 7,
    TopBarEdgeToggle = 8,
}

impl HotkeyAction {
    pub fn from_id(id: usize) -> Option<Self> {
        match id {
            1 => Some(Self::PauseResume),
            2 => Some(Self::MuteToggle),
            3 => Some(Self::NextWallpaper),
            4 => Some(Self::PrevWallpaper),
            5 => Some(Self::RadialMenu),
            6 => Some(Self::LockScreen),
            7 => Some(Self::TopBar),
            8 => Some(Self::TopBarEdgeToggle),
            _ => None,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "pause" | "pause-resume" | "toggle-pause" => Some(Self::PauseResume),
            "mute" | "mute-toggle" | "toggle-mute" => Some(Self::MuteToggle),
            "next" => Some(Self::NextWallpaper),
            "previous" | "prev" => Some(Self::PrevWallpaper),
            "radial" | "wheel" | "radial-menu" | "launcher" => Some(Self::RadialMenu),
            "lock" | "lock-screen" | "live-lock" => Some(Self::LockScreen),
            "top-bar" | "island" | "dynamic-island" | "notch" => Some(Self::TopBar),
            "top-bar-edge" | "island-edge" | "edge-toggle" | "toggle-edge" => {
                Some(Self::TopBarEdgeToggle)
            }
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PauseResume => "Ctrl+Alt+P",
            Self::MuteToggle => "Ctrl+Alt+M",
            Self::NextWallpaper => "Ctrl+Alt+Right",
            Self::PrevWallpaper => "Ctrl+Alt+Left",
            Self::RadialMenu => "Ctrl+Alt+Space",
            Self::LockScreen => "Ctrl+Alt+L",
            Self::TopBar | Self::TopBarEdgeToggle => "",
        }
    }
}

pub fn vk_from_key_name(key: &str) -> Option<u32> {
    key_name_to_vk(key)
}

pub fn mods_from_trigger(b: &TriggerBinding) -> HOT_KEY_MODIFIERS {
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
    registered: [bool; 8],
    applied_specs: [String; 8],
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
            registered: [false; 8],
            applied_specs: [
                HotkeyAction::PauseResume.label().into(),
                HotkeyAction::MuteToggle.label().into(),
                HotkeyAction::NextWallpaper.label().into(),
                HotkeyAction::PrevWallpaper.label().into(),
                HotkeyAction::RadialMenu.label().into(),
                HotkeyAction::LockScreen.label().into(),
                String::new(),
                String::new(),
            ],
        }
    }

    pub fn register(&mut self, hwnd: HWND) {
        self.register_bindings(hwnd, ["", "", "", ""]);
    }

    pub fn register_bindings(&mut self, hwnd: HWND, specs: [&str; 4]) {
        self.register_bindings_with_radial(hwnd, true, specs, None);
    }

    pub fn register_bindings_with_radial(
        &mut self,
        hwnd: HWND,
        wallpaper_enabled: bool,
        specs: [&str; 4],
        radial_spec: Option<&str>,
    ) {
        self.register_bindings_all(hwnd, wallpaper_enabled, specs, radial_spec, None, None);
    }

    pub fn register_bindings_all(
        &mut self,
        hwnd: HWND,
        wallpaper_enabled: bool,
        specs: [&str; 4],
        radial_spec: Option<&str>,
        lock_spec: Option<&str>,
        top_bar_spec: Option<&str>,
    ) {
        self.register_bindings_all_with_edge(
            hwnd,
            wallpaper_enabled,
            specs,
            radial_spec,
            lock_spec,
            top_bar_spec,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn register_bindings_all_with_edge(
        &mut self,
        hwnd: HWND,
        wallpaper_enabled: bool,
        specs: [&str; 4],
        radial_spec: Option<&str>,
        lock_spec: Option<&str>,
        top_bar_spec: Option<&str>,
        top_bar_edge_spec: Option<&str>,
    ) {
        if hwnd.0.is_null() {
            return;
        }
        let defaults = [
            HotkeyAction::PauseResume,
            HotkeyAction::MuteToggle,
            HotkeyAction::NextWallpaper,
            HotkeyAction::PrevWallpaper,
        ];
        let mut effective: [String; 8] = Default::default();
        let mut wants: [bool; 8] = [wallpaper_enabled; 8];
        for i in 0..4 {
            let trimmed = specs[i].trim();
            effective[i] = if trimmed.is_empty() {
                defaults[i].label().to_string()
            } else if let Some(parsed) = parse_hotkey_binding(trimmed) {
                parsed.canonical()
            } else {
                defaults[i].label().to_string()
            };
        }
        match radial_spec {
            Some(spec) if !spec.trim().is_empty() => {
                if let Some(parsed) = parse_trigger_binding(spec) {
                    effective[4] = parsed.canonical();
                    wants[4] = matches!(parsed.kind, TriggerKind::Key(_));
                } else {
                    wants[4] = false;
                    effective[4].clear();
                }
            }
            Some(_) => {
                wants[4] = false;
                effective[4] = String::new();
            }
            None => {
                wants[4] = false;
                effective[4] = HotkeyAction::RadialMenu.label().to_string();
            }
        }
        match lock_spec {
            Some(spec) if !spec.trim().is_empty() => {
                if let Some(parsed) = parse_hotkey_binding(spec) {
                    effective[5] = parsed.canonical();
                    wants[5] = true;
                } else {
                    effective[5] = HotkeyAction::LockScreen.label().to_string();
                    wants[5] = true;
                }
            }
            _ => {
                wants[5] = false;
                effective[5] = HotkeyAction::LockScreen.label().to_string();
            }
        }
        for (idx, spec_opt) in [(6usize, top_bar_spec), (7usize, top_bar_edge_spec)] {
            match spec_opt {
                Some(spec) if !spec.trim().is_empty() => {
                    if let Some(parsed) = parse_hotkey_binding(spec) {
                        effective[idx] = parsed.canonical();
                        wants[idx] = true;
                    } else {
                        wants[idx] = false;
                        effective[idx].clear();
                    }
                }
                _ => {
                    wants[idx] = false;
                    effective[idx].clear();
                }
            }
        }
        if self.hwnd == hwnd
            && self.applied_specs == effective
            && self.registered == wants
        {
            return;
        }
        self.unregister();
        self.hwnd = hwnd;
        let actions = [
            HotkeyAction::PauseResume,
            HotkeyAction::MuteToggle,
            HotkeyAction::NextWallpaper,
            HotkeyAction::PrevWallpaper,
            HotkeyAction::RadialMenu,
            HotkeyAction::LockScreen,
            HotkeyAction::TopBar,
            HotkeyAction::TopBarEdgeToggle,
        ];
        for (idx, action) in actions.into_iter().enumerate() {
            if !wants[idx] {
                self.registered[idx] = false;
                continue;
            }
            if action == HotkeyAction::RadialMenu {
                self.registered[idx] = match parse_trigger_binding(&effective[idx]) {
                    Some(ref trig) => match trig.kind {
                        TriggerKind::Key(vk) => {
                            let mods = mods_from_trigger(trig);
                            unsafe { RegisterHotKey(Some(hwnd), action as i32, mods, vk) }.is_ok()
                        }
                        TriggerKind::Mouse(_) => false,
                    },
                    None => false,
                };
                continue;
            }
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
            HotkeyAction::RadialMenu as i32,
            HotkeyAction::LockScreen as i32,
            HotkeyAction::TopBar as i32,
            HotkeyAction::TopBarEdgeToggle as i32,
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
        self.registered[..4].iter().filter(|&&r| r).count()
    }

    pub fn total_active_count(&self) -> usize {
        self.registered.iter().filter(|&&r| r).count()
    }

    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        let mut bindings = Json::object();
        bindings
            .set("pause_resume", self.applied_specs[0].clone())
            .set("mute_toggle", self.applied_specs[1].clone())
            .set("next", self.applied_specs[2].clone())
            .set("previous", self.applied_specs[3].clone())
            .set("radial_menu", self.applied_specs[4].clone())
            .set("lock_screen", self.applied_specs[5].clone())
            .set("top_bar", self.applied_specs[6].clone())
            .set("top_bar_edge", self.applied_specs[7].clone());
        obj.set("active", self.total_active_count() as f64)
            .set("pause_resume", self.registered[0])
            .set("mute_toggle", self.registered[1])
            .set("next", self.registered[2])
            .set("previous", self.registered[3])
            .set("radial_menu", self.registered[4])
            .set("lock_screen", self.registered[5])
            .set("top_bar", self.registered[6])
            .set("top_bar_edge", self.registered[7])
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
        assert_eq!(vk_from_key_name("Left"), Some(0x25));
        assert_eq!(vk_from_key_name("Right"), Some(0x27));
        assert_eq!(vk_from_key_name("PageUp"), Some(0x21));
        assert_eq!(vk_from_key_name("PageDown"), Some(0x22));
        assert_eq!(vk_from_key_name("F13"), Some(0x7C));
        assert_eq!(vk_from_key_name("F24"), Some(0x87));
        assert_eq!(vk_from_key_name("F25"), None);
        assert_eq!(vk_from_key_name("CapsLock"), Some(0x14));

        let b = parse_hotkey_binding("win+shift+f9").unwrap();
        let mods = mods_from_binding(&b);
        assert_eq!(
            mods,
            HOT_KEY_MODIFIERS(MOD_WIN.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0)
        );
        assert_eq!(vk_from_key_name(&b.key), Some(0x78));

        let standalone = parse_trigger_binding("F9").unwrap();
        assert_eq!(mods_from_trigger(&standalone), MOD_NOREPEAT);
    }

    #[test]
    fn json_includes_lock_screen_registration_and_binding() {
        let hk = GlobalHotkeys::new();
        let obj = hk.json();
        assert_eq!(obj.bool_field("lock_screen"), Some(false));
        assert_eq!(obj.bool_field("top_bar"), Some(false));
        assert_eq!(obj.bool_field("top_bar_edge"), Some(false));
        let bindings = obj.get("bindings").expect("bindings object");
        assert_eq!(bindings.str_field("lock_screen"), Some("Ctrl+Alt+L"));
        assert_eq!(bindings.str_field("top_bar"), Some(""));
        assert_eq!(bindings.str_field("top_bar_edge"), Some(""));
        assert_eq!(HotkeyAction::from_id(7), Some(HotkeyAction::TopBar));
        assert_eq!(
            HotkeyAction::from_id(8),
            Some(HotkeyAction::TopBarEdgeToggle)
        );
        assert_eq!(HotkeyAction::from_name("island"), Some(HotkeyAction::TopBar));
        assert_eq!(
            HotkeyAction::from_name("edge-toggle"),
            Some(HotkeyAction::TopBarEdgeToggle)
        );
    }
}
