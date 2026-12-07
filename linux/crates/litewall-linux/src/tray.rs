//! Native KDE StatusNotifierItem system tray integration via `ksni`.

use ksni::blocking::TrayMethods;
use ksni::menu::{MenuItem, StandardItem};
use litewall_core::Json;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Open = 1,
    PauseResume = 2,
    MuteToggle = 3,
    Next = 4,
    Previous = 5,
    RestoreExit = 6,
}

#[derive(Debug, Clone, Default)]
pub struct TrayState {
    pub paused: bool,
    pub muted: bool,
    pub has_playlist: bool,
    pub hotkeys_active: usize,
    pub subtitle: String,
}

struct LiteWallTray {
    tx: Sender<TrayAction>,
    state: Arc<Mutex<TrayState>>,
    icon: Vec<ksni::Icon>,
}

impl ksni::Tray for LiteWallTray {
    fn id(&self) -> String {
        "com.hasib.LiteWallpaper".into()
    }

    fn title(&self) -> String {
        let st = self.state.lock().unwrap();
        if st.subtitle.is_empty() {
            "Lite Wallpaper".into()
        } else {
            format!("Lite Wallpaper — {}", st.subtitle)
        }
    }

    fn icon_name(&self) -> String {
        "com.hasib.LiteWallpaper".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icon.clone()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(TrayAction::Open);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let st = self.state.lock().unwrap().clone();
        let pause_label = if st.paused {
            "Resume Wallpaper"
        } else {
            "Pause Wallpaper"
        };
        let mute_label = if st.muted {
            "Unmute Wallpaper Audio"
        } else {
            "Mute Wallpaper Audio"
        };

        let mut items = vec![
            StandardItem {
                label: "Open Lite Wallpaper".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayAction::Open);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: pause_label.into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayAction::PauseResume);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: mute_label.into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayAction::MuteToggle);
                }),
                ..Default::default()
            }
            .into(),
        ];
        if st.has_playlist {
            items.push(MenuItem::Separator);
            items.push(
                StandardItem {
                    label: "Previous Wallpaper".into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayAction::Previous);
                    }),
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                StandardItem {
                    label: "Next Wallpaper".into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayAction::Next);
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(MenuItem::Separator);
        if st.hotkeys_active > 0 {
            items.push(
                StandardItem {
                    label: format!("Global Hotkeys Ready ({}/4)", st.hotkeys_active),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(
            StandardItem {
                label: "Restore Desktop & Exit".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayAction::RestoreExit);
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

fn load_tray_pixmap() -> Vec<ksni::Icon> {
    let png = include_bytes!("../../../../assets/branding.png");
    let Ok(img) = image::load_from_memory(png) else {
        return Vec::new();
    };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut argb = Vec::with_capacity((w * h * 4) as usize);
    for px in rgba.pixels() {
        argb.push(px[3]);
        argb.push(px[0]);
        argb.push(px[1]);
        argb.push(px[2]);
    }
    vec![ksni::Icon {
        width: w as i32,
        height: h as i32,
        data: argb,
    }]
}

pub struct LinuxTray {
    handle: Option<ksni::blocking::Handle<LiteWallTray>>,
    state: Arc<Mutex<TrayState>>,
}

impl LinuxTray {
    pub fn start(tx: Sender<TrayAction>) -> Self {
        let state = Arc::new(Mutex::new(TrayState::default()));
        let tray = LiteWallTray {
            tx,
            state: state.clone(),
            icon: load_tray_pixmap(),
        };
        let handle = tray.spawn().ok();
        Self { handle, state }
    }

    pub fn registered(&self) -> bool {
        self.handle.is_some()
    }

    pub fn update(&self, next: TrayState) {
        *self.state.lock().unwrap() = next;
        if let Some(handle) = &self.handle {
            handle.update(|_| {});
        }
    }

    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("owner", "runtime")
            .set("registered", self.registered())
            .set("protocol", "StatusNotifierItem");
        obj
    }
}

impl Drop for LinuxTray {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_embedded_icon_decodes_cleanly() {
        let icons = load_tray_pixmap();
        assert!(!icons.is_empty());
        assert!(icons[0].width > 0 && icons[0].height > 0);
        assert_eq!(
            icons[0].data.len(),
            (icons[0].width * icons[0].height * 4) as usize
        );
    }
}
