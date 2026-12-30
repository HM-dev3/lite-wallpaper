use crate::{fileio, paths};
use litewall_core::cursor::CursorSettings;
use litewall_core::lock_screen::LockScreenSettings;
use litewall_core::radial::RadialSettings;
use litewall_core::taskbar_hud::TaskbarHudSettings;
use litewall_core::top_bar::TopBarSettings;
use litewall_core::widgets::WidgetsSettings;
use litewall_core::{Json, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopToolsConfig {
    pub hud: TaskbarHudSettings,
    pub top_bar: TopBarSettings,
    pub radial: RadialSettings,
    pub widgets: WidgetsSettings,
    pub lock_screen: LockScreenSettings,
    pub cursor: CursorSettings,
}

impl Default for DesktopToolsConfig {
    fn default() -> Self {
        let mut hud = TaskbarHudSettings::default();
        hud.enabled = false;
        let mut top_bar = TopBarSettings::default();
        top_bar.enabled = false;
        Self {
            hud,
            top_bar,
            radial: RadialSettings::default(),
            widgets: WidgetsSettings::default(),
            lock_screen: LockScreenSettings::default(),
            cursor: CursorSettings::default(),
        }
    }
}

impl DesktopToolsConfig {
    pub fn json(&self) -> Json {
        let mut v = Json::object();
        v.set("schema", 1)
            .set("hud", self.hud.json())
            .set("top_bar", self.top_bar.json())
            .set("radial", self.radial.json())
            .set("widgets", self.widgets.json())
            .set("lock_screen", self.lock_screen.json())
            .set("cursor", self.cursor.json());
        v
    }

    pub fn parse(value: &Json) -> Self {
        let mut out = Self::default();
        if let Some(j) = value.get("hud") {
            if let Ok(parsed) = TaskbarHudSettings::parse(j) {
                out.hud = parsed;
            }
        }
        if let Some(j) = value.get("top_bar") {
            if let Ok(parsed) = TopBarSettings::parse(j) {
                out.top_bar = parsed;
            }
        }
        if let Some(j) = value.get("radial") {
            if let Ok(parsed) = RadialSettings::parse(j) {
                out.radial = parsed;
            }
        }
        if let Some(j) = value.get("widgets") {
            if let Ok(parsed) = WidgetsSettings::parse(j) {
                out.widgets = parsed;
            }
        }
        if let Some(j) = value.get("lock_screen") {
            if let Ok(parsed) = LockScreenSettings::parse(j) {
                out.lock_screen = parsed;
            }
        }
        if let Some(j) = value.get("cursor") {
            if let Ok(parsed) = CursorSettings::parse(j) {
                out.cursor = parsed;
            }
        }
        out
    }

    pub fn load() -> Self {
        paths::desktop_tools_file()
            .ok()
            .filter(|p| p.is_file())
            .and_then(|p| fileio::read_json(&p, 512 * 1024).ok())
            .map(|v| Self::parse(&v))
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = paths::desktop_tools_file()?;
        fileio::write_json(&path, &self.json())
    }
}
