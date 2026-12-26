//! Platform-independent post-install Setup Recommendations state and validation.

use crate::config::keys;
use crate::json::Json;
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupRecommendations {
    pub completed: bool,
    pub apply_taskbar: bool,
    pub apply_start_menu: bool,
    pub auto_optimize_wallpapers: bool,
}

impl Default for SetupRecommendations {
    fn default() -> Self {
        Self {
            completed: false,
            apply_taskbar: true,
            apply_start_menu: true,
            auto_optimize_wallpapers: true,
        }
    }
}

impl SetupRecommendations {
    pub fn defaults_for_platform(windows_build: u32) -> Self {
        Self {
            completed: false,
            apply_taskbar: true,
            apply_start_menu: windows_build == 0 || windows_build >= 22000,
            auto_optimize_wallpapers: true,
        }
    }

    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("schema", 1)
            .set("completed", self.completed)
            .set("apply_taskbar", self.apply_taskbar)
            .set("apply_start_menu", self.apply_start_menu)
            .set("auto_optimize_wallpapers", self.auto_optimize_wallpapers);
        obj
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(
            value,
            &[
                "schema",
                "completed",
                "apply_taskbar",
                "apply_start_menu",
                "auto_optimize_wallpapers",
            ],
        )?;
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported setup recommendations schema"));
            }
        }
        let mut out = Self::default();
        for (key, slot) in [
            ("completed", &mut out.completed),
            ("apply_taskbar", &mut out.apply_taskbar),
            ("apply_start_menu", &mut out.apply_start_menu),
            ("auto_optimize_wallpapers", &mut out.auto_optimize_wallpapers),
        ] {
            if let Some(v) = value.get(key) {
                *slot = v
                    .as_bool()
                    .ok_or_else(|| Error::new(format!("invalid setup field {key}")))?;
            }
        }
        Ok(out)
    }
}

/// Returns true when the post-install Setup Recommendations modal should appear
/// after the welcome screen unlocks.
pub fn should_show_setup_recommendations(completed: bool, is_fresh_install: bool) -> bool {
    !completed || is_fresh_install
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_recommendations_roundtrip_and_platform_defaults() {
        let win10 = SetupRecommendations::defaults_for_platform(19045);
        assert!(!win10.completed);
        assert!(win10.apply_taskbar);
        assert!(!win10.apply_start_menu);
        assert!(win10.auto_optimize_wallpapers);

        let win11 = SetupRecommendations::defaults_for_platform(22631);
        assert!(win11.apply_start_menu);

        let custom = SetupRecommendations {
            completed: true,
            apply_taskbar: false,
            apply_start_menu: true,
            auto_optimize_wallpapers: false,
        };
        let parsed = SetupRecommendations::parse(&custom.json()).unwrap();
        assert_eq!(parsed, custom);

        let mut bad = custom.json();
        bad.set("schema", 2);
        assert!(SetupRecommendations::parse(&bad).is_err());
        let mut bad_bool = custom.json();
        bad_bool.set("apply_taskbar", "yes");
        assert!(SetupRecommendations::parse(&bad_bool).is_err());
        let mut unknown = custom.json();
        unknown.set("extra", true);
        assert!(SetupRecommendations::parse(&unknown).is_err());
    }

    #[test]
    fn should_show_setup_recommendations_logic() {
        assert!(should_show_setup_recommendations(false, false));
        assert!(should_show_setup_recommendations(false, true));
        assert!(should_show_setup_recommendations(true, true));
        assert!(!should_show_setup_recommendations(true, false));
    }
}
