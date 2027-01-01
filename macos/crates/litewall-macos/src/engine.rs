use crate::desktop_tools::DesktopToolsConfig;
use crate::ffi::{
    lw_macos_engine_apply_outputs, lw_macos_engine_init, lw_macos_engine_register_hotkeys,
    lw_macos_engine_restore_all, lw_macos_engine_stop_loop, lw_macos_engine_take_focus_dirty,
    lw_macos_engine_tick_pump, lw_macos_engine_update_lock_standby, lw_macos_engine_update_radial,
    lw_macos_engine_update_top_bar, lw_macos_engine_update_tray, lw_macos_engine_update_widgets,
    LwOutputConfig, LwTelemetry,
};
use litewall_core::settings::PlaybackSettings;
use litewall_core::web_wallpaper::{
    parse_web_source, youtube_host_page_html_with_poster, youtube_watch_injector_js,
};
use litewall_core::Json;
use std::ffi::{c_char, c_void, CString};
use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineAction {
    OpenStudio,
    TogglePause,
    NextWallpaper,
    PrevWallpaper,
    ToggleMute,
    ToggleRadial,
    LockStandby,
    RestoreDesktop,
    QuitRuntime,
}

#[derive(Debug, Clone)]
pub struct OutputRenderSpec {
    pub display_id: u32,
    pub kind: String,
    pub path: String,
    pub poster: String,
    pub fit: String,
    pub rotation: u16,
    pub crop: [f32; 4], // x, y, w, h in 0..1
    pub paused: bool,
    pub muted: bool,
    pub volume: i32,
    pub speed: f32,
    pub fps_cap: u32,
    pub transition_ms: u32,
    pub visual: [i32; 5],
}

extern "C" fn on_native_action(ctx: *mut c_void, action_id: i32, _arg: *const c_char) {
    if ctx.is_null() {
        return;
    }
    let tx = unsafe { &*(ctx as *const Sender<EngineAction>) };
    let action = match action_id {
        1 => EngineAction::OpenStudio,
        2 => EngineAction::TogglePause,
        3 => EngineAction::NextWallpaper,
        4 => EngineAction::PrevWallpaper,
        5 => EngineAction::ToggleMute,
        6 => EngineAction::ToggleRadial,
        7 => EngineAction::LockStandby,
        8 => EngineAction::RestoreDesktop,
        9 => EngineAction::QuitRuntime,
        _ => return,
    };
    let _ = tx.send(action);
}

pub struct NativeEngine {
    action_rx: Receiver<EngineAction>,
    _tx_box: Box<Sender<EngineAction>>,
}

impl NativeEngine {
    pub fn init() -> Self {
        let (tx, rx) = mpsc::channel();
        let tx_box = Box::new(tx);
        let ptr = (&*tx_box as *const Sender<EngineAction>) as *mut c_void;
        unsafe { lw_macos_engine_init(on_native_action, ptr) };
        Self {
            action_rx: rx,
            _tx_box: tx_box,
        }
    }

    pub fn pump(&self, timeout_ms: u32) -> Vec<EngineAction> {
        unsafe { lw_macos_engine_tick_pump(timeout_ms) };
        let mut actions = Vec::new();
        while let Ok(a) = self.action_rx.try_recv() {
            actions.push(a);
        }
        actions
    }

    pub fn take_focus_dirty(&self) -> bool {
        unsafe { lw_macos_engine_take_focus_dirty() }
    }

    pub fn stop(&self) {
        unsafe { lw_macos_engine_stop_loop() };
    }

    pub fn restore_all(&self) {
        unsafe { lw_macos_engine_restore_all() };
    }

    pub fn apply_outputs(&self, specs: &[OutputRenderSpec]) {
        struct Owned {
            kind: CString,
            path: CString,
            poster: CString,
            fit: CString,
            web_html: CString,
            web_js: CString,
        }

        let mut owned = Vec::with_capacity(specs.len());
        for spec in specs {
            let (resolved_path, web_html, web_js) = if spec.kind == "web" {
                if let Ok(parsed) = parse_web_source(&spec.path) {
                    if let Some(yt_id) = parsed.youtube_id {
                        let html = youtube_host_page_html_with_poster(
                            &yt_id,
                            parsed.start_secs,
                            !spec.poster.is_empty(),
                        );
                        (
                            parsed.resolved_url,
                            html,
                            youtube_watch_injector_js().to_string(),
                        )
                    } else {
                        (parsed.resolved_url, String::new(), String::new())
                    }
                } else {
                    (spec.path.clone(), String::new(), String::new())
                }
            } else {
                (spec.path.clone(), String::new(), String::new())
            };

            owned.push(Owned {
                kind: CString::new(spec.kind.as_str()).unwrap_or_default(),
                path: CString::new(resolved_path.as_str()).unwrap_or_default(),
                poster: CString::new(spec.poster.as_str()).unwrap_or_default(),
                fit: CString::new(spec.fit.as_str()).unwrap_or_default(),
                web_html: CString::new(web_html.as_str()).unwrap_or_default(),
                web_js: CString::new(web_js.as_str()).unwrap_or_default(),
            });
        }

        let mut ffi_specs = Vec::with_capacity(specs.len());
        for (idx, spec) in specs.iter().enumerate() {
            let o = &owned[idx];
            ffi_specs.push(LwOutputConfig {
                display_id: spec.display_id,
                kind: o.kind.as_ptr(),
                path: o.path.as_ptr(),
                poster: o.poster.as_ptr(),
                fit: o.fit.as_ptr(),
                rotation: spec.rotation,
                crop_x: spec.crop[0],
                crop_y: spec.crop[1],
                crop_w: spec.crop[2],
                crop_h: spec.crop[3],
                paused: spec.paused,
                muted: spec.muted,
                volume: spec.volume,
                speed: spec.speed,
                fps_cap: spec.fps_cap,
                transition_ms: spec.transition_ms,
                brightness: spec.visual[0],
                contrast: spec.visual[1],
                saturation: spec.visual[2],
                hue: spec.visual[3],
                sharpness: spec.visual[4],
                web_html: o.web_html.as_ptr(),
                web_inject_js: o.web_js.as_ptr(),
            });
        }

        unsafe {
            lw_macos_engine_apply_outputs(ffi_specs.as_ptr(), ffi_specs.len() as u32);
        }
    }

    pub fn update_tray(&self, running: bool, paused: bool, muted: bool, hud_text: &str, status_line: &str) {
        let hud = CString::new(hud_text).unwrap_or_default();
        let st = CString::new(status_line).unwrap_or_default();
        unsafe { lw_macos_engine_update_tray(running, paused, muted, hud.as_ptr(), st.as_ptr()) };
    }

    pub fn update_top_bar(&self, tools: &DesktopToolsConfig, media_title: &str, playing: bool, telemetry_summary: &str) {
        let json = CString::new(tools.top_bar.json().dump()).unwrap_or_default();
        let title = CString::new(media_title).unwrap_or_default();
        let telem = CString::new(telemetry_summary).unwrap_or_default();
        unsafe {
            lw_macos_engine_update_top_bar(json.as_ptr(), title.as_ptr(), playing, telem.as_ptr());
        }
    }

    pub fn update_radial(&self, tools: &DesktopToolsConfig, mode: i32) {
        let json = CString::new(tools.radial.json().dump()).unwrap_or_default();
        unsafe { lw_macos_engine_update_radial(json.as_ptr(), mode) };
    }

    pub fn update_widgets(&self, tools: &DesktopToolsConfig, telemetry: &LwTelemetry, media_title: &str, playing: bool) {
        let mut root = tools.widgets.json();
        // Enrich serialized widgets with resolved pixel dimensions so native renderer stays exact
        if let Some(arr) = root.get_mut("widgets").and_then(Json::as_array_mut) {
            for (idx, item) in arr.iter_mut().enumerate() {
                if let Some(inst) = tools.widgets.widgets.get(idx) {
                    let (w, h) = inst.scaled_size();
                    item.set("w", f64::from(w))
                        .set("h", f64::from(h))
                        .set("effective_surface", inst.effective_surface());
                }
            }
        }
        let json = CString::new(root.dump()).unwrap_or_default();
        let title = CString::new(media_title).unwrap_or_default();
        unsafe {
            lw_macos_engine_update_widgets(json.as_ptr(), telemetry, title.as_ptr(), playing);
        }
    }

    pub fn update_lock_standby(
        &self,
        tools: &DesktopToolsConfig,
        mode: i32,
        media_title: &str,
        playing: bool,
        poster: &str,
    ) {
        let json = CString::new(tools.lock_screen.json().dump()).unwrap_or_default();
        let title = CString::new(media_title).unwrap_or_default();
        let bg = CString::new(poster).unwrap_or_default();
        unsafe {
            lw_macos_engine_update_lock_standby(json.as_ptr(), mode, title.as_ptr(), playing, bg.as_ptr());
        }
    }

    pub fn register_hotkeys(&self, settings: &PlaybackSettings, tools: &DesktopToolsConfig) {
        let p = CString::new(settings.behavior.hotkey_pause.as_str()).unwrap_or_default();
        let m = CString::new(settings.behavior.hotkey_mute.as_str()).unwrap_or_default();
        let n = CString::new(settings.behavior.hotkey_next.as_str()).unwrap_or_default();
        let pr = CString::new(settings.behavior.hotkey_prev.as_str()).unwrap_or_default();
        let rad = CString::new(tools.radial.hotkey.as_str()).unwrap_or_default();
        let lck = CString::new(tools.lock_screen.hotkey.as_str()).unwrap_or_default();
        unsafe {
            lw_macos_engine_register_hotkeys(
                settings.behavior.hotkeys,
                p.as_ptr(),
                m.as_ptr(),
                n.as_ptr(),
                pr.as_ptr(),
                rad.as_ptr(),
                lck.as_ptr(),
            );
        }
    }
}

pub fn format_hud_summary(tools: &DesktopToolsConfig, telemetry: &LwTelemetry, net_rx_rate: f64, net_tx_rate: f64) -> String {
    if !tools.hud.enabled || !tools.hud.any_metric_enabled() {
        return String::new();
    }
    let mut parts = Vec::new();
    if tools.hud.show_cpu {
        if tools.hud.cpu_unit == "ghz" {
            parts.push(format!("CPU {:.1}G", telemetry.cpu_ghz));
        } else {
            parts.push(format!("CPU {:.0}%", telemetry.cpu_pct));
        }
    }
    if tools.hud.show_ram {
        let ram_pct = if telemetry.total_ram_bytes > 0 {
            (telemetry.used_ram_bytes as f64 * 100.0) / telemetry.total_ram_bytes as f64
        } else {
            0.0
        };
        let used_gb = telemetry.used_ram_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let total_gb = telemetry.total_ram_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let s = match tools.hud.ram_unit.as_str() {
            "gb" => format!("RAM {used_gb:.1}G"),
            "used_total" => format!("RAM {used_gb:.0}/{total_gb:.0}G"),
            "free" => format!("RAM {:.1}G free", (total_gb - used_gb).max(0.0)),
            _ => format!("RAM {ram_pct:.0}%"),
        };
        parts.push(s);
    }
    if tools.hud.show_gpu {
        parts.push(format!("GPU {:.0}%", telemetry.gpu_pct));
    }
    if tools.hud.show_net {
        let total_rate = (net_rx_rate + net_tx_rate).max(0.0);
        if total_rate >= 1024.0 * 1024.0 {
            parts.push(format!("NET {:.1}M", total_rate / (1024.0 * 1024.0)));
        } else {
            parts.push(format!("NET {:.0}K", total_rate / 1024.0));
        }
    }
    if tools.hud.show_ssd {
        let free_gb = telemetry.disk_free_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        parts.push(format!("SSD {free_gb:.0}G"));
    }
    parts.join(" · ")
}

#[allow(dead_code)]
fn _unused_json_check(_j: &Json) {}
