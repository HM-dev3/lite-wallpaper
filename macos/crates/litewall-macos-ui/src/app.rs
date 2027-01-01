//! Full stateful UI controller and background IPC/media worker for `litewall-macos-ui`.

use crate::canvas::{Canvas, StillImage};
use crate::layout::*;
use crate::render::{
    filtered_widget_catalog, render_ui, LibraryRowView, PlaylistRowView, RenderModel,
};
use crate::social_links::{SocialLinks, WallpaperSources, SUPPORT_LINK, YOUTUBE_CHANNEL_LINK};
use litewall_core::build::safe_link;
use litewall_core::config::{infer_media_kind, Command, Config};
use litewall_core::playlist::{Playlist, PLAYLIST_ROTATION_MODES};
use litewall_core::sha256::sha256_hex;
use litewall_core::top_bar::{
    TOP_BAR_GLOW_THEMES, TOP_BAR_MASCOTS, TOP_BAR_MODES, TOP_BAR_SURFACES,
};
use litewall_core::web_wallpaper::{is_web_source_path, parse_web_source};
use litewall_core::widgets::{
    WidgetInstance, WidgetsSettings, WIDGET_ACCENT_PRESETS, WIDGET_SURFACES,
};
use litewall_core::Json;
use litewall_macos::desktop_tools::DesktopToolsConfig;
use litewall_macos::fileio::{read_json, write_json};
use litewall_macos::library::Library;
use litewall_macos::{
    autostart, ipc, load_macos_config, macos_default_config, macos_performance_preset, media,
    paths, sys, topology,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BRAND_PNG: &[u8] = include_bytes!("../../../../assets/branding.png");

enum WorkerTask {
    QueryStatus,
    SendCommand {
        cmd: Box<Command>,
        ensure_runtime: bool,
    },
    ImportFiles(Vec<PathBuf>),
    ImportWebUrl(String),
    OptimizeItem(PathBuf),
}

enum WorkerEvent {
    Status(Json),
    Imported(Vec<Json>),
    Optimized { original: String, prepared: String },
    Error(String),
}

pub struct App {
    pub model: RenderModel,
    library: Library,
    config: Config,
    tools: DesktopToolsConfig,
    playlists: Vec<Playlist>,
    monitor_names: Vec<String>,
    thumb_cache: HashMap<String, Arc<StillImage>>,
    filtered_indices: Vec<usize>,
    sort_mode: usize,
    last_scene: Scene,
    dragging_slider: Option<i32>,
    last_poll: Instant,
    focused_window: bool,
    pub dirty: bool,
    worker_tx: Sender<WorkerTask>,
    worker_rx: Receiver<WorkerEvent>,
}

impl App {
    pub fn new(initial_page: i32, spawn_worker: bool) -> Self {
        let mut library = Library::open().unwrap_or_else(|_| Library {
            entries: Vec::new(),
            last_used: String::new(),
            directory: PathBuf::new(),
        });
        let _ = library.load();
        library.refresh_recent();

        let config = paths::config_file()
            .ok()
            .filter(|p| p.is_file())
            .and_then(|p| load_macos_config(&p))
            .unwrap_or_else(macos_default_config);

        let tools = DesktopToolsConfig::load();

        let playlists = paths::playlists_file()
            .ok()
            .filter(|p| p.is_file())
            .and_then(|p| read_json(&p, 512 * 1024).ok())
            .and_then(|v| {
                v.as_array().map(|arr| {
                    arr.iter()
                        .filter_map(|it| Playlist::parse(it).ok())
                        .collect::<Vec<_>>()
                })
            })
            .unwrap_or_default();

        let mut monitor_names: Vec<String> = topology::probe_outputs()
            .into_iter()
            .map(|o| o.monitor)
            .collect();
        if monitor_names.is_empty() {
            monitor_names.push("Primary".into());
        }

        let brand = StillImage::load_bytes(BRAND_PNG).map(Arc::new);
        let telem = sys::sample_telemetry_lite();
        let ram_mb = (telem.process_rss_bytes / (1024 * 1024)).max(1);

        let (task_tx, task_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        if spawn_worker {
            std::thread::Builder::new()
                .name("lw-mac-ui-worker".into())
                .spawn(move || worker_loop(task_rx, ev_tx))
                .ok();
            let _ = task_tx.send(WorkerTask::QueryStatus);
        }

        let model = RenderModel {
            page: initial_page.clamp(0, 4),
            inspector_tab: INSPECTOR_PLAYBACK,
            prefs_tab: PREFS_GENERAL,
            desktop_tab: DESKTOP_ISLAND,
            snow_enabled: false,
            sort_label: "Newest".into(),
            brand,
            preview_fit: config.fit.clone(),
            monitor_mode: config.monitor_mode.clone(),
            target_monitor: if config.output.is_empty() {
                monitor_names[0].clone()
            } else {
                config.output.clone()
            },
            rotation: config.rotation,
            settings: config.settings.clone(),
            autostart: autostart::is_autostart_enabled(),
            status_line: "Ready".into(),
            telemetry_ram_mb: Some(ram_mb),
            hud: tools.hud.clone(),
            top_bar: tools.top_bar.clone(),
            radial: tools.radial.clone(),
            widgets: tools.widgets.clone(),
            lock_screen: tools.lock_screen.clone(),
            ..Default::default()
        };

        let mut app = Self {
            model,
            library,
            config,
            tools,
            playlists,
            monitor_names,
            thumb_cache: HashMap::new(),
            filtered_indices: Vec::new(),
            sort_mode: 0,
            last_scene: Scene::default(),
            dragging_slider: None,
            last_poll: Instant::now(),
            focused_window: true,
            dirty: true,
            worker_tx: task_tx,
            worker_rx: ev_rx,
        };

        app.rebuild_library_view();
        app.sync_selection_preview();
        app.rebuild_playlist_view();
        app
    }

    pub fn set_window_focused(&mut self, focused: bool) {
        self.focused_window = focused;
    }

    pub fn render(&mut self, canvas: &mut Canvas) {
        self.last_scene = render_ui(canvas, &self.model);
        self.dirty = false;
    }

    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.worker_rx.try_recv() {
            match ev {
                WorkerEvent::Status(doc) => {
                    if self.apply_status_json(&doc) {
                        changed = true;
                    }
                }
                WorkerEvent::Imported(entries) => {
                    changed = true;
                    for entry in entries {
                        let _ = self.library.upsert(entry);
                    }
                    self.rebuild_library_view();
                    if !self.filtered_indices.is_empty() {
                        self.model.selected_library_idx = 0;
                    }
                    self.sync_selection_preview();
                    self.model.status_line = "Imported media into Library".into();
                    self.model.error_banner.clear();
                }
                WorkerEvent::Optimized { original, prepared } => {
                    changed = true;
                    if let Some(idx) = self.library.find(&original) {
                        self.library.entries[idx].set("prepared_path", prepared.clone());
                        let _ = self.library.save();
                    }
                    self.rebuild_library_view();
                    self.sync_selection_preview();
                    self.model.status_line = format!("Optimized -> {}", paths::file_name(&prepared));
                }
                WorkerEvent::Error(err) => {
                    changed = true;
                    self.model.error_banner = err;
                }
            }
        }

        if self.model.snow_enabled {
            self.model.snow_tick += 0.033;
            changed = true;
        }

        if self.last_poll.elapsed() >= Duration::from_secs(2) {
            self.last_poll = Instant::now();
            let telem = sys::sample_telemetry_lite();
            let next_ram = Some((telem.process_rss_bytes / (1024 * 1024)).max(1));
            if self.model.telemetry_ram_mb != next_ram {
                self.model.telemetry_ram_mb = next_ram;
                changed = true;
            }
            if self.focused_window {
                let _ = self.worker_tx.send(WorkerTask::QueryStatus);
            }
        }

        if changed {
            self.dirty = true;
        }
        changed
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) -> bool {
        if let Some(slider_id) = self.dragging_slider {
            self.update_slider_at(slider_id, x, false);
            self.dirty = true;
            return true;
        }
        let next_hover = self.last_scene.hit_test(x, y);
        if next_hover != self.model.hover_id {
            self.model.hover_id = next_hover;
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.model.error_banner.clear();
        let hit = self.last_scene.hit_test(x, y);
        self.model.pressed_id = hit;
        if let Some(id) = hit {
            if matches!(
                id,
                ID_SEARCH_INPUT | ID_URL_INPUT | ID_PL_NEW_INPUT | ID_PREF_APP_INPUT
            ) {
                self.model.focused_input = Some(id);
                self.dirty = true;
                return true;
            } else {
                self.model.focused_input = None;
            }
            if matches!(
                id,
                ID_SPEED_SLIDER
                    | ID_VOLUME_SLIDER
                    | ID_FILTER_BRIGHTNESS
                    | ID_FILTER_CONTRAST
                    | ID_FILTER_SATURATION
                    | ID_FILTER_HUE
                    | ID_FILTER_SHARPNESS
            ) {
                self.dragging_slider = Some(id);
                self.update_slider_at(id, x, false);
                self.dirty = true;
                return true;
            }
        } else {
            self.model.focused_input = None;
        }
        self.dirty = true;
        true
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) -> bool {
        if let Some(slider_id) = self.dragging_slider.take() {
            self.update_slider_at(slider_id, x, true);
            self.model.pressed_id = None;
            self.dirty = true;
            return true;
        }
        let pressed = self.model.pressed_id.take();
        let hit = self.last_scene.hit_test(x, y);
        if pressed.is_some() && pressed == hit {
            if let Some(id) = hit {
                self.handle_click(id, x, y);
            }
        }
        self.dirty = true;
        true
    }

    pub fn on_scroll(&mut self, x: f32, y: f32, delta_y: f32) -> bool {
        let step = -delta_y * 2.5;
        if self.last_scene.rect(ID_LIBRARY_LIST).contains(x, y) {
            let max_s = (self.model.library_rows.len() as f32 * 56.0
                - self.last_scene.rect(ID_LIBRARY_LIST).h
                + 24.0)
                .max(0.0);
            self.model.library_scroll = (self.model.library_scroll + step).clamp(0.0, max_s);
            self.dirty = true;
            return true;
        }
        if self.last_scene.rect(ID_WGT_CATALOG_LIST).contains(x, y) {
            let count = filtered_widget_catalog(self.model.widget_category_idx).len();
            let max_s = (count as f32 * 46.0 - self.last_scene.rect(ID_WGT_CATALOG_LIST).h + 24.0)
                .max(0.0);
            self.model.widget_catalog_scroll =
                (self.model.widget_catalog_scroll + step).clamp(0.0, max_s);
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn on_key_down(&mut self, key_code: u16, modifiers: u32, raw_text: &str) -> bool {
        // Hotkey capture mode
        if let Some(cap_id) = self.model.capturing_hotkey {
            if key_code == 53 {
                // Esc cancels capture
                self.model.capturing_hotkey = None;
                self.dirty = true;
                return true;
            }
            if let Some(hk) = build_hotkey_from_macos_key(key_code, modifiers, raw_text) {
                if cap_id == ID_DT_RAD_HOTKEY {
                    self.tools.radial.hotkey = hk.clone();
                    self.model.radial = self.tools.radial.clone();
                    let _ = self.tools.save();
                    self.send_payload_cmd("radial-config", self.tools.radial.json());
                } else {
                    match cap_id - ID_PREF_HK_BIND_BASE {
                        0 => self.model.settings.behavior.hotkey_pause = hk,
                        1 => self.model.settings.behavior.hotkey_mute = hk,
                        2 => self.model.settings.behavior.hotkey_next = hk,
                        3 => self.model.settings.behavior.hotkey_prev = hk,
                        _ => {}
                    }
                    self.push_settings();
                }
                self.model.capturing_hotkey = None;
                self.dirty = true;
                return true;
            }
            return false;
        }

        // Handle Backspace (51) and Return (36) on focused input
        if let Some(focused) = self.model.focused_input {
            if key_code == 51 {
                match focused {
                    ID_SEARCH_INPUT => {
                        self.model.search_query.pop();
                        self.rebuild_library_view();
                    }
                    ID_URL_INPUT => {
                        self.model.url_input.pop();
                    }
                    ID_PL_NEW_INPUT => {
                        self.model.new_playlist_name.pop();
                    }
                    ID_PREF_APP_INPUT => {
                        self.model.pause_app_input.pop();
                    }
                    _ => {}
                }
                self.dirty = true;
                return true;
            }
            if key_code == 36 || key_code == 76 {
                match focused {
                    ID_URL_INPUT => self.submit_url(),
                    ID_PL_NEW_INPUT => self.create_playlist(),
                    ID_PREF_APP_INPUT => self.add_pause_app_from_input(),
                    _ => {}
                }
                self.dirty = true;
                return true;
            }
        }
        false
    }

    pub fn on_text_input(&mut self, text: &str) -> bool {
        let Some(focused) = self.model.focused_input else {
            return false;
        };
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() {
            return false;
        }
        match focused {
            ID_SEARCH_INPUT => {
                self.model.search_query.push_str(&clean);
                self.rebuild_library_view();
            }
            ID_URL_INPUT => {
                self.model.url_input.push_str(&clean);
            }
            ID_PL_NEW_INPUT => {
                self.model.new_playlist_name.push_str(&clean);
            }
            ID_PREF_APP_INPUT => {
                self.model.pause_app_input.push_str(&clean);
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }

    pub fn on_file_drop(&mut self, paths_joined: &str) -> bool {
        let paths: Vec<PathBuf> = paths_joined
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect();
        if paths.is_empty() {
            return false;
        }
        self.model.status_line = format!("Importing {} item(s)...", paths.len());
        let _ = self.worker_tx.send(WorkerTask::ImportFiles(paths));
        self.dirty = true;
        true
    }

    fn handle_click(&mut self, id: i32, x: f32, y: f32) {
        match id {
            ID_NAV_WALLPAPER => self.set_page(PAGE_WALLPAPER),
            ID_NAV_PLAYLISTS => self.set_page(PAGE_PLAYLISTS),
            ID_NAV_PREFERENCES => self.set_page(PAGE_PREFERENCES),
            ID_NAV_DESKTOP => self.set_page(PAGE_DESKTOP),
            ID_NAV_WIDGETS => self.set_page(PAGE_WIDGETS),
            ID_SNOW_TOGGLE => self.model.snow_enabled = !self.model.snow_enabled,
            ID_SUPPORT_BTN => {
                let _ = sys::open_external_url(SUPPORT_LINK.url);
            }

            ID_SORT_BTN => {
                self.sort_mode = (self.sort_mode + 1) % 3;
                self.model.sort_label = match self.sort_mode {
                    1 => "Name".into(),
                    2 => "Type".into(),
                    _ => "Newest".into(),
                };
                self.rebuild_library_view();
            }
            ID_FILTER_ALL => {
                self.model.filter_mode = 0;
                self.rebuild_library_view();
            }
            ID_FILTER_FAV => {
                self.model.filter_mode = 1;
                self.rebuild_library_view();
            }
            ID_FILTER_RECENT => {
                self.model.filter_mode = 2;
                self.rebuild_library_view();
            }
            ID_LIBRARY_LIST => {
                let lr = self.last_scene.rect(ID_LIBRARY_LIST);
                let idx = ((y - (lr.y + 6.0) + self.model.library_scroll) / 56.0).floor() as isize;
                if idx >= 0 && (idx as usize) < self.model.library_rows.len() {
                    self.model.selected_library_idx = idx as usize;
                    self.sync_selection_preview();
                }
            }
            ID_UTIL_FAV => self.toggle_selected_flag("favorite"),
            ID_UTIL_PIN => self.toggle_selected_flag("pinned"),
            ID_UTIL_OPTIMIZE => {
                if let Some(p) = self
                    .selected_entry()
                    .and_then(|e| e.str_field("path"))
                    .map(ToString::to_string)
                {
                    if !is_web_source_path(&p) {
                        self.model.status_line = "Optimizing video with AVFoundation...".into();
                        let _ = self.worker_tx.send(WorkerTask::OptimizeItem(PathBuf::from(p)));
                    }
                }
            }
            ID_UTIL_REVEAL => {
                if let Some(entry) = self.selected_entry() {
                    if let Some(p) = entry.str_field("path") {
                        if !is_web_source_path(p) {
                            sys::reveal_in_finder(Path::new(p));
                        }
                    }
                }
            }
            ID_UTIL_REMOVE => {
                if let Some(entry) = self.selected_entry() {
                    if let Some(p) = entry.str_field("path").map(ToString::to_string) {
                        let _ = self.library.remove(&p);
                        self.rebuild_library_view();
                        self.sync_selection_preview();
                    }
                }
            }
            ID_UTIL_DEDUP => {
                if let Ok(removed) = self.library.deduplicate_optimized() {
                    self.rebuild_library_view();
                    self.sync_selection_preview();
                    self.model.status_line = format!("Removed {removed} duplicate original(s)");
                }
            }
            ID_ADD_WALLPAPER => {
                let picked = sys::pick_media_files(true, true, true, true);
                if !picked.is_empty() {
                    let paths: Vec<PathBuf> = picked.into_iter().map(PathBuf::from).collect();
                    self.model.status_line = format!("Importing {} item(s)...", paths.len());
                    let _ = self.worker_tx.send(WorkerTask::ImportFiles(paths));
                }
            }
            ID_ADD_URL_TOGGLE => {
                self.model.show_url_bar = !self.model.show_url_bar;
                if self.model.show_url_bar {
                    self.model.focused_input = Some(ID_URL_INPUT);
                }
            }
            ID_URL_SUBMIT => self.submit_url(),

            ID_APPLY_BTN => self.apply_selected_wallpaper(),
            ID_PAUSE_BTN => {
                let mut cmd = Command::default();
                cmd.verb = if self.model.paused { "resume" } else { "pause" }.into();
                self.send_cmd(cmd, false);
            }
            ID_RESTORE_BTN => {
                let mut cmd = Command::default();
                cmd.verb = "restore".into();
                self.send_cmd(cmd, false);
                self.model.status_line = "Desktop restored".into();
            }

            ID_TAB_PLAYBACK => self.model.inspector_tab = INSPECTOR_PLAYBACK,
            ID_TAB_ADJUST => self.model.inspector_tab = INSPECTOR_ADJUST,
            ID_MODE_PER_MON => self.set_monitor_mode("per-monitor"),
            ID_MODE_DUP => self.set_monitor_mode("duplicate"),
            ID_MODE_SPAN => self.set_monitor_mode("span"),
            ID_TARGET_MONITOR => {
                if !self.monitor_names.is_empty() {
                    let pos = self
                        .monitor_names
                        .iter()
                        .position(|m| m == &self.model.target_monitor)
                        .unwrap_or(0);
                    let next = (pos + 1) % self.monitor_names.len();
                    self.model.target_monitor = self.monitor_names[next].clone();
                }
            }
            ID_FIT_FILL => self.set_fit("fill"),
            ID_FIT_FIT => self.set_fit("fit"),
            ID_FIT_STRETCH => self.set_fit("stretch"),
            ID_FIT_CENTER => self.set_fit("center"),
            id if (ID_ROT_BASE..ID_ROT_BASE + 4).contains(&id) => {
                let deg = ((id - ID_ROT_BASE) * 90) as u16;
                self.model.rotation = deg;
                self.config.rotation = deg;
                let mut cmd = Command::default();
                cmd.verb = "rotation".into();
                cmd.rotation = deg;
                self.send_cmd(cmd, false);
            }
            ID_FPS_NATIVE => self.set_fps_cap(0),
            ID_FPS_30 => self.set_fps_cap(30),
            ID_FPS_60 => self.set_fps_cap(60),
            ID_FPS_120 => self.set_fps_cap(120),
            ID_MUTE_TOGGLE => {
                self.model.settings.audio.muted = !self.model.settings.audio.muted;
                self.push_settings();
            }
            ID_AUTO_MUTE_FS => {
                self.model.settings.audio.auto_mute_fullscreen =
                    !self.model.settings.audio.auto_mute_fullscreen;
                self.push_settings();
            }
            ID_AUTO_MUTE_OTHER => {
                self.model.settings.audio.auto_mute_other_audio =
                    !self.model.settings.audio.auto_mute_other_audio;
                self.push_settings();
            }
            ID_PLAY_PREV => {
                let mut cmd = Command::default();
                cmd.verb = "previous".into();
                self.send_cmd(cmd, false);
            }
            ID_PLAY_NEXT => {
                let mut cmd = Command::default();
                cmd.verb = "next".into();
                self.send_cmd(cmd, false);
            }
            ID_FILTER_RESET => {
                self.model.settings.visual.values = [0; 5];
                self.push_settings();
            }

            // Playlists
            ID_PL_CREATE => self.create_playlist(),
            ID_PL_DELETE => self.delete_playlist(),
            ID_PL_LIST => {
                let r = self.last_scene.rect(ID_PL_LIST);
                let idx = ((y - (r.y + 8.0)) / 44.0).floor() as isize;
                if idx >= 0 && (idx as usize) < self.playlists.len() {
                    self.model.selected_playlist_idx = idx as usize;
                    self.rebuild_playlist_view();
                }
            }
            ID_PL_LOOP => {
                if let Some(pl) = self.playlists.get_mut(self.model.selected_playlist_idx) {
                    pl.looped = !pl.looped;
                    self.save_playlists();
                    self.rebuild_playlist_view();
                }
            }
            ID_PL_SHUFFLE => {
                if let Some(pl) = self.playlists.get_mut(self.model.selected_playlist_idx) {
                    pl.shuffle = !pl.shuffle;
                    self.save_playlists();
                    self.rebuild_playlist_view();
                }
            }
            id if (ID_PL_MODE_BASE..ID_PL_MODE_BASE + 5).contains(&id) => {
                let idx = (id - ID_PL_MODE_BASE) as usize;
                if let (Some((mode_id, _)), Some(pl)) = (
                    PLAYLIST_ROTATION_MODES.get(idx),
                    self.playlists.get_mut(self.model.selected_playlist_idx),
                ) {
                    pl.rotation_mode = (*mode_id).into();
                    self.save_playlists();
                    self.rebuild_playlist_view();
                }
            }
            id if (ID_PL_ROT_BASE..ID_PL_ROT_BASE + 6).contains(&id) => {
                let secs = [0u32, 30, 60, 300, 1800, 3600][(id - ID_PL_ROT_BASE) as usize];
                if let Some(pl) = self.playlists.get_mut(self.model.selected_playlist_idx) {
                    pl.seconds = secs;
                    self.save_playlists();
                    self.rebuild_playlist_view();
                }
            }
            ID_PL_ITEMS_LIST => {
                let r = self.last_scene.rect(ID_PL_ITEMS_LIST);
                let idx = ((y - (r.y + 8.0)) / 34.0).floor() as isize;
                if idx >= 0 && (idx as usize) < self.model.pl_items.len() {
                    self.model.selected_pl_item_idx = idx as usize;
                }
            }
            ID_PL_ADD_SELECTED => {
                if let Some(path) = self.selected_entry().and_then(|e| e.str_field("path")).map(ToString::to_string) {
                    if let Some(pl) = self.playlists.get_mut(self.model.selected_playlist_idx) {
                        if !pl.items.contains(&path) && pl.items.len() < 64 {
                            pl.items.push(path);
                            self.save_playlists();
                            self.rebuild_playlist_view();
                        }
                    }
                }
            }
            ID_PL_ITEM_UP => {
                let idx = self.model.selected_pl_item_idx;
                if idx > 0 {
                    if let Some(pl) = self.playlists.get_mut(self.model.selected_playlist_idx) {
                        if idx < pl.items.len() {
                            pl.items.swap(idx, idx - 1);
                            self.model.selected_pl_item_idx = idx - 1;
                            self.save_playlists();
                            self.rebuild_playlist_view();
                        }
                    }
                }
            }
            ID_PL_ITEM_DOWN => {
                let idx = self.model.selected_pl_item_idx;
                if let Some(pl) = self.playlists.get_mut(self.model.selected_playlist_idx) {
                    if idx + 1 < pl.items.len() {
                        pl.items.swap(idx, idx + 1);
                        self.model.selected_pl_item_idx = idx + 1;
                        self.save_playlists();
                        self.rebuild_playlist_view();
                    }
                }
            }
            ID_PL_ITEM_REMOVE => {
                let idx = self.model.selected_pl_item_idx;
                if let Some(pl) = self.playlists.get_mut(self.model.selected_playlist_idx) {
                    if idx < pl.items.len() {
                        pl.items.remove(idx);
                        self.model.selected_pl_item_idx = idx.saturating_sub(1);
                        self.save_playlists();
                        self.rebuild_playlist_view();
                    }
                }
            }
            ID_PL_APPLY => {
                if let Some(pl) = self.playlists.get(self.model.selected_playlist_idx) {
                    let mut cmd = Command::default();
                    cmd.verb = "playlist".into();
                    cmd.playlist = pl.id.clone();
                    self.send_cmd(cmd, true);
                }
            }

            // Preferences
            ID_PREF_TAB_GENERAL => self.model.prefs_tab = PREFS_GENERAL,
            ID_PREF_TAB_AUTOMATION => self.model.prefs_tab = PREFS_AUTOMATION,
            ID_PREF_TAB_ABOUT => self.model.prefs_tab = PREFS_ABOUT,
            ID_PREF_PRESET_EFF => {
                if let Ok(s) = macos_performance_preset("efficiency") {
                    self.model.settings = s;
                    self.push_settings();
                }
            }
            ID_PREF_PRESET_BAL => {
                if let Ok(s) = macos_performance_preset("balanced") {
                    self.model.settings = s;
                    self.push_settings();
                }
            }
            ID_PREF_PRESET_ALWAYS => {
                if let Ok(s) = macos_performance_preset("always") {
                    self.model.settings = s;
                    self.push_settings();
                }
            }
            id if (ID_PREF_FS_BASE..ID_PREF_FS_BASE + 3).contains(&id) => {
                self.model.settings.behavior.fullscreen =
                    ["pause", "release", "keep"][(id - ID_PREF_FS_BASE) as usize].into();
                self.push_settings();
            }
            id if (ID_PREF_COV_BASE..ID_PREF_COV_BASE + 2).contains(&id) => {
                self.model.settings.behavior.covered =
                    ["pause", "keep"][(id - ID_PREF_COV_BASE) as usize].into();
                self.push_settings();
            }
            id if (ID_PREF_FOC_BASE..ID_PREF_FOC_BASE + 2).contains(&id) => {
                self.model.settings.behavior.focus =
                    ["keep", "pause"][(id - ID_PREF_FOC_BASE) as usize].into();
                self.push_settings();
            }
            id if (ID_PREF_PWR_BASE..ID_PREF_PWR_BASE + 3).contains(&id) => {
                self.model.settings.behavior.power =
                    ["reduce", "pause", "normal"][(id - ID_PREF_PWR_BASE) as usize].into();
                self.push_settings();
            }
            ID_PREF_AUTOSTART => {
                let target = !self.model.autostart;
                match autostart::set_autostart_enabled(target) {
                    Ok(()) => {
                        self.model.autostart = target;
                        self.model.status_line = if target {
                            "LaunchAgent login autostart enabled".into()
                        } else {
                            "LaunchAgent login autostart disabled".into()
                        };
                    }
                    Err(e) => self.model.error_banner = e.to_string(),
                }
            }
            ID_PREF_HK_TOGGLE => {
                self.model.settings.behavior.hotkeys = !self.model.settings.behavior.hotkeys;
                self.push_settings();
            }
            ID_PREF_HK_RESET => {
                self.model.settings.behavior.hotkey_pause.clear();
                self.model.settings.behavior.hotkey_mute.clear();
                self.model.settings.behavior.hotkey_next.clear();
                self.model.settings.behavior.hotkey_prev.clear();
                self.push_settings();
            }
            id if (ID_PREF_HK_BIND_BASE..ID_PREF_HK_BIND_BASE + 4).contains(&id) => {
                self.model.capturing_hotkey = Some(id);
            }
            ID_PREF_APP_ADD => self.add_pause_app_from_input(),
            id if (ID_PREF_APP_QUICK_BASE..ID_PREF_APP_QUICK_BASE + 5).contains(&id) => {
                let app = ["Xcode", "Code", "OBS", "Blender", "Logic"]
                    [(id - ID_PREF_APP_QUICK_BASE) as usize];
                if let Some(norm) = sys::normalize_pause_app_macos(app) {
                    if !self.model.settings.behavior.pause_apps.contains(&norm) {
                        self.model.settings.behavior.pause_apps.push(norm);
                        self.push_settings();
                    }
                }
            }
            id if (ID_PREF_APP_CHIP_BASE..ID_PREF_APP_CHIP_BASE + 12).contains(&id) => {
                let idx = (id - ID_PREF_APP_CHIP_BASE) as usize;
                if idx < self.model.settings.behavior.pause_apps.len() {
                    self.model.settings.behavior.pause_apps.remove(idx);
                    self.push_settings();
                }
            }
            ID_PREF_AUTO_OFF => {
                self.model.settings.behavior.auto_switch_mode = "off".into();
                self.push_settings();
            }
            ID_PREF_AUTO_THEME => {
                self.model.settings.behavior.auto_switch_mode = "theme".into();
                self.push_settings();
            }
            ID_PREF_AUTO_SCHED => {
                self.model.settings.behavior.auto_switch_mode = "schedule".into();
                self.push_settings();
            }
            ID_PREF_DAY_USE_SEL => {
                if let Some(e) = self.selected_entry().cloned() {
                    self.model.settings.behavior.day_path =
                        e.str_field("path").unwrap_or("").to_string();
                    self.model.settings.behavior.day_poster =
                        e.str_field("poster").unwrap_or("").to_string();
                    self.push_settings();
                }
            }
            ID_PREF_DAY_CLEAR => {
                self.model.settings.behavior.day_path.clear();
                self.model.settings.behavior.day_poster.clear();
                self.push_settings();
            }
            ID_PREF_NIGHT_USE_SEL => {
                if let Some(e) = self.selected_entry().cloned() {
                    self.model.settings.behavior.night_path =
                        e.str_field("path").unwrap_or("").to_string();
                    self.model.settings.behavior.night_poster =
                        e.str_field("poster").unwrap_or("").to_string();
                    self.push_settings();
                }
            }
            ID_PREF_NIGHT_CLEAR => {
                self.model.settings.behavior.night_path.clear();
                self.model.settings.behavior.night_poster.clear();
                self.push_settings();
            }
            ID_PREF_DAY_HR_MINUS => {
                self.model.settings.behavior.day_hour =
                    (self.model.settings.behavior.day_hour + 23) % 24;
                self.push_settings();
            }
            ID_PREF_DAY_HR_PLUS => {
                self.model.settings.behavior.day_hour =
                    (self.model.settings.behavior.day_hour + 1) % 24;
                self.push_settings();
            }
            ID_PREF_NIGHT_HR_MINUS => {
                self.model.settings.behavior.night_hour =
                    (self.model.settings.behavior.night_hour + 23) % 24;
                self.push_settings();
            }
            ID_PREF_NIGHT_HR_PLUS => {
                self.model.settings.behavior.night_hour =
                    (self.model.settings.behavior.night_hour + 1) % 24;
                self.push_settings();
            }
            id if (ID_SOURCE_LINK_BASE..ID_SOURCE_LINK_BASE + 2).contains(&id) => {
                let idx = (id - ID_SOURCE_LINK_BASE) as usize;
                let _ = sys::open_external_url(WallpaperSources::all[idx].url);
            }
            ID_YT_LINK => {
                let _ = sys::open_external_url(YOUTUBE_CHANNEL_LINK.url);
            }
            id if (ID_SOCIAL_LINK_BASE..ID_SOCIAL_LINK_BASE + 5).contains(&id) => {
                let idx = (id - ID_SOCIAL_LINK_BASE) as usize;
                if let Some(link) = SocialLinks::all.get(idx) {
                    let _ = sys::open_external_url(link.url);
                }
            }

            // Desktop Tools
            id if (ID_DT_TAB_BASE..ID_DT_TAB_BASE + 4).contains(&id) => {
                self.model.desktop_tab = id - ID_DT_TAB_BASE;
            }
            ID_DT_HUD_ENABLE => {
                self.tools.hud.enabled = !self.tools.hud.enabled;
                self.sync_hud();
            }
            ID_DT_HUD_CPU => {
                self.tools.hud.show_cpu = !self.tools.hud.show_cpu;
                self.sync_hud();
            }
            ID_DT_HUD_RAM => {
                self.tools.hud.show_ram = !self.tools.hud.show_ram;
                self.sync_hud();
            }
            ID_DT_HUD_GPU => {
                self.tools.hud.show_gpu = !self.tools.hud.show_gpu;
                self.sync_hud();
            }
            ID_DT_HUD_NET => {
                self.tools.hud.show_net = !self.tools.hud.show_net;
                self.sync_hud();
            }
            ID_DT_HUD_SSD => {
                self.tools.hud.show_ssd = !self.tools.hud.show_ssd;
                self.sync_hud();
            }
            id if (ID_DT_HUD_RATE_BASE..ID_DT_HUD_RATE_BASE + 3).contains(&id) => {
                self.tools.hud.refresh_ms = [500, 1000, 2000][(id - ID_DT_HUD_RATE_BASE) as usize];
                self.sync_hud();
            }
            id if (ID_DT_HUD_RAM_UNIT_BASE..ID_DT_HUD_RAM_UNIT_BASE + 3).contains(&id) => {
                self.tools.hud.ram_unit =
                    ["pct", "gb", "used_total"][(id - ID_DT_HUD_RAM_UNIT_BASE) as usize].into();
                self.sync_hud();
            }
            ID_DT_ISL_ENABLE => {
                self.tools.top_bar.enabled = !self.tools.top_bar.enabled;
                self.sync_top_bar();
            }
            ID_DT_ISL_24H => {
                self.tools.top_bar.clock_24h = !self.tools.top_bar.clock_24h;
                self.sync_top_bar();
            }
            id if (ID_DT_ISL_MODE_BASE..ID_DT_ISL_MODE_BASE + 5).contains(&id) => {
                let idx = (id - ID_DT_ISL_MODE_BASE) as usize;
                self.tools.top_bar.mode = TOP_BAR_MODES[idx].0.into();
                self.sync_top_bar();
            }
            id if (ID_DT_ISL_SURF_BASE..ID_DT_ISL_SURF_BASE + 5).contains(&id) => {
                let idx = (id - ID_DT_ISL_SURF_BASE) as usize;
                self.tools.top_bar.surface = TOP_BAR_SURFACES[idx].0.into();
                self.sync_top_bar();
            }
            id if (ID_DT_ISL_MASCOT_BASE..ID_DT_ISL_MASCOT_BASE + 4).contains(&id) => {
                let idx = (id - ID_DT_ISL_MASCOT_BASE) as usize;
                self.tools.top_bar.mascot = TOP_BAR_MASCOTS[idx].0.into();
                self.sync_top_bar();
            }
            id if (ID_DT_ISL_GLOW_BASE..ID_DT_ISL_GLOW_BASE + 8).contains(&id) => {
                let idx = (id - ID_DT_ISL_GLOW_BASE) as usize;
                self.tools.top_bar.glow_theme = TOP_BAR_GLOW_THEMES[idx].0.into();
                self.sync_top_bar();
            }
            id if (ID_DT_ISL_POS_BASE..ID_DT_ISL_POS_BASE + 4).contains(&id) => {
                let pos = ["top-left", "top-center", "top-right", "bottom-center"]
                    [(id - ID_DT_ISL_POS_BASE) as usize];
                self.tools.top_bar.position = pos.into();
                self.sync_top_bar();
            }
            ID_DT_RAD_ENABLE => {
                self.tools.radial.enabled = !self.tools.radial.enabled;
                self.model.radial = self.tools.radial.clone();
                let _ = self.tools.save();
                self.send_payload_cmd("radial-config", self.tools.radial.json());
            }
            ID_DT_RAD_TOGGLE_NOW => {
                let mut cmd = Command::default();
                cmd.verb = "radial-toggle".into();
                self.send_cmd(cmd, true);
            }
            ID_DT_RAD_HOTKEY => {
                self.model.capturing_hotkey = Some(ID_DT_RAD_HOTKEY);
            }
            ID_DT_LS_STANDBY_NOW => {
                let mut cmd = Command::default();
                cmd.verb = "lock-screen-activate".into();
                self.send_cmd(cmd, true);
            }
            ID_DT_LS_SYNC_NOW => {
                let mut cmd = Command::default();
                cmd.verb = "lock-screen-sync-now".into();
                self.send_cmd(cmd, true);
            }
            ID_DT_LS_24H => {
                self.tools.lock_screen.clock_24h = !self.tools.lock_screen.clock_24h;
                self.sync_lock_screen();
            }
            ID_DT_LS_LOCK_WAKE => {
                self.tools.lock_screen.lock_windows_on_wake =
                    !self.tools.lock_screen.lock_windows_on_wake;
                self.sync_lock_screen();
            }
            id if (ID_DT_LS_STYLE_BASE..ID_DT_LS_STYLE_BASE + 3).contains(&id) => {
                let idx = (id - ID_DT_LS_STYLE_BASE) as usize;
                self.tools.lock_screen.clock_style =
                    litewall_core::lock_screen::LOCK_CLOCK_STYLES[idx].0.into();
                self.sync_lock_screen();
            }

            // 54 Desktop Widgets
            ID_WGT_ENABLE => {
                self.tools.widgets.enabled = !self.tools.widgets.enabled;
                self.sync_widgets();
            }
            ID_WGT_LOCK_ALL => {
                self.tools.widgets.global_locked = !self.tools.widgets.global_locked;
                self.sync_widgets();
            }
            ID_WGT_STARTER => {
                let (w, h) = topology::probe_outputs()
                    .first()
                    .map(|o| (o.bounds.right - o.bounds.left, o.bounds.bottom - o.bounds.top))
                    .unwrap_or((1440, 900));
                self.tools.widgets = WidgetsSettings::starter_pack(w, h);
                self.model.selected_widget_idx = 0;
                self.sync_widgets();
            }
            ID_WGT_CLEAR => {
                self.tools.widgets.widgets.clear();
                self.model.selected_widget_idx = 0;
                self.sync_widgets();
            }
            id if (ID_WGT_CAT_BASE..ID_WGT_CAT_BASE + 7).contains(&id) => {
                self.model.widget_category_idx = (id - ID_WGT_CAT_BASE) as usize;
                self.model.widget_catalog_scroll = 0.0;
            }
            ID_WGT_CATALOG_LIST => {
                let r = self.last_scene.rect(ID_WGT_CATALOG_LIST);
                let idx =
                    ((y - (r.y + 6.0) + self.model.widget_catalog_scroll) / 46.0).floor() as isize;
                let entries = filtered_widget_catalog(self.model.widget_category_idx);
                if idx >= 0 && (idx as usize) < entries.len() {
                    let entry = entries[idx as usize];
                    let uid = self.tools.widgets.next_uid(entry.slug);
                    let (wx, wy) = self.tools.widgets.suggest_position(
                        i32::from(entry.default_w),
                        i32::from(entry.default_h),
                        1440,
                        900,
                    );
                    let inst = WidgetInstance::from_catalog(entry, uid, wx, wy);
                    self.tools.widgets.enabled = true;
                    self.tools.widgets.widgets.push(inst);
                    self.model.selected_widget_idx = self.tools.widgets.widgets.len() - 1;
                    self.sync_widgets();
                }
            }
            ID_WGT_ACTIVE_LIST => {
                let r = self.last_scene.rect(ID_WGT_ACTIVE_LIST);
                let idx = ((y - (r.y + 6.0)) / 36.0).floor() as isize;
                if idx >= 0 && (idx as usize) < self.tools.widgets.widgets.len() {
                    self.model.selected_widget_idx = idx as usize;
                }
            }
            id if (ID_WGT_SURF_BASE..ID_WGT_SURF_BASE + 5).contains(&id) => {
                if let Some(w) = self.tools.widgets.widgets.get_mut(self.model.selected_widget_idx) {
                    w.surface = WIDGET_SURFACES[(id - ID_WGT_SURF_BASE) as usize].0.into();
                    self.sync_widgets();
                }
            }
            id if (ID_WGT_ACCENT_BASE..ID_WGT_ACCENT_BASE + 6).contains(&id) => {
                if let Some(w) = self.tools.widgets.widgets.get_mut(self.model.selected_widget_idx) {
                    w.accent_rgb = WIDGET_ACCENT_PRESETS[(id - ID_WGT_ACCENT_BASE) as usize].1;
                    self.sync_widgets();
                }
            }
            ID_WGT_SCALE_MINUS => {
                if let Some(w) = self.tools.widgets.widgets.get_mut(self.model.selected_widget_idx) {
                    w.scale_pct = w.scale_pct.saturating_sub(10).clamp(70, 180);
                    self.sync_widgets();
                }
            }
            ID_WGT_SCALE_PLUS => {
                if let Some(w) = self.tools.widgets.widgets.get_mut(self.model.selected_widget_idx) {
                    w.scale_pct = w.scale_pct.saturating_add(10).clamp(70, 180);
                    self.sync_widgets();
                }
            }
            ID_WGT_REMOVE_SEL => {
                if self.model.selected_widget_idx < self.tools.widgets.widgets.len() {
                    self.tools.widgets.widgets.remove(self.model.selected_widget_idx);
                    self.model.selected_widget_idx =
                        self.model.selected_widget_idx.saturating_sub(1);
                    self.sync_widgets();
                }
            }
            id if (ID_WGT_SNAP_BASE..ID_WGT_SNAP_BASE + 4).contains(&id) => {
                if let Some(w) = self.tools.widgets.widgets.get_mut(self.model.selected_widget_idx) {
                    let (sw, sh) = w.scaled_size();
                    match id - ID_WGT_SNAP_BASE {
                        0 => {
                            w.x = 36;
                            w.y = 48;
                        }
                        1 => {
                            w.x = (1440 - i32::from(sw)) / 2;
                            w.y = 48;
                        }
                        2 => {
                            w.x = 1440 - i32::from(sw) - 36;
                            w.y = 48;
                        }
                        _ => {
                            w.x = (1440 - i32::from(sw)) / 2;
                            w.y = (900 - i32::from(sh)) / 2;
                        }
                    }
                    self.sync_widgets();
                }
            }
            _ => {
                let _ = x;
            }
        }
    }

    fn update_slider_at(&mut self, id: i32, x: f32, commit: bool) {
        let r = self.last_scene.rect(id);
        if r.w <= 1.0 {
            return;
        }
        let frac = ((x - r.x) / r.w).clamp(0.0, 1.0);
        match id {
            ID_SPEED_SLIDER => {
                self.model.settings.rate_milli = (100.0 + frac * 3900.0).round() as i32;
            }
            ID_VOLUME_SLIDER => {
                self.model.settings.audio.volume = (frac * 100.0).round() as i32;
            }
            ID_FILTER_BRIGHTNESS => {
                self.model.settings.visual.values[0] = (-100.0 + frac * 200.0).round() as i32;
            }
            ID_FILTER_CONTRAST => {
                self.model.settings.visual.values[1] = (-100.0 + frac * 200.0).round() as i32;
            }
            ID_FILTER_SATURATION => {
                self.model.settings.visual.values[2] = (-100.0 + frac * 200.0).round() as i32;
            }
            ID_FILTER_HUE => {
                self.model.settings.visual.values[3] = (-100.0 + frac * 200.0).round() as i32;
            }
            ID_FILTER_SHARPNESS => {
                self.model.settings.visual.values[4] = (frac * 100.0).round() as i32;
            }
            _ => {}
        }
        if commit {
            self.push_settings();
        }
    }

    fn submit_url(&mut self) {
        let raw = self.model.url_input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        self.model.url_input.clear();
        self.model.show_url_bar = false;
        self.model.focused_input = None;
        self.model.status_line = "Adding web wallpaper...".into();
        let _ = self.worker_tx.send(WorkerTask::ImportWebUrl(raw));
    }

    fn apply_selected_wallpaper(&mut self) {
        let Some(entry) = self.selected_entry().cloned() else {
            self.model.error_banner = "Select a wallpaper from the Library first".into();
            return;
        };
        let path = entry
            .str_field("prepared_path")
            .filter(|s| !s.is_empty() && Path::new(s).is_file())
            .or_else(|| entry.str_field("path"))
            .unwrap_or("")
            .to_string();
        let poster = entry.str_field("poster").unwrap_or("").to_string();
        if path.is_empty() {
            return;
        }
        let kind = infer_media_kind(&path);
        let mut cmd = Command::default();
        cmd.verb = match kind {
            "video" => "set-video".into(),
            "gif" => "set-gif".into(),
            "web" => "set-web".into(),
            _ => "set-image".into(),
        };
        cmd.path = path.clone();
        cmd.poster = if poster.is_empty() && kind != "video" {
            path.clone()
        } else {
            poster
        };
        cmd.fit = self.model.preview_fit.clone();
        cmd.rotation = self.model.rotation;
        cmd.monitor_mode = self.model.monitor_mode.clone();
        cmd.output = self.model.target_monitor.clone();
        cmd.settings = self.model.settings.clone();

        let _ = self.library.mark_recent(&path);
        self.model.status_line = format!("Applying {}...", paths::file_name(&path));
        self.send_cmd(cmd, true);
    }

    fn set_monitor_mode(&mut self, mode: &str) {
        self.model.monitor_mode = mode.into();
        let mut cmd = Command::default();
        cmd.verb = "monitor-mode".into();
        cmd.monitor_mode = mode.into();
        self.send_cmd(cmd, false);
    }

    fn set_fit(&mut self, fit: &str) {
        self.model.preview_fit = fit.into();
        let mut cmd = Command::default();
        cmd.verb = "fit".into();
        cmd.fit = fit.into();
        self.send_cmd(cmd, false);
    }

    fn set_fps_cap(&mut self, cap: u32) {
        self.model.settings.fps_cap = cap;
        self.push_settings();
    }

    fn push_settings(&mut self) {
        let mut cmd = Command::default();
        cmd.verb = "settings".into();
        cmd.settings = self.model.settings.clone();
        self.send_cmd(cmd, false);
    }

    fn sync_hud(&mut self) {
        self.model.hud = self.tools.hud.clone();
        let _ = self.tools.save();
        self.send_payload_cmd("taskbar-hud-config", self.tools.hud.json());
    }

    fn sync_top_bar(&mut self) {
        self.model.top_bar = self.tools.top_bar.clone();
        let _ = self.tools.save();
        self.send_payload_cmd("top-bar-config", self.tools.top_bar.json());
    }

    fn sync_lock_screen(&mut self) {
        self.model.lock_screen = self.tools.lock_screen.clone();
        let _ = self.tools.save();
        self.send_payload_cmd("lock-screen-config", self.tools.lock_screen.json());
    }

    fn sync_widgets(&mut self) {
        self.model.widgets = self.tools.widgets.clone();
        let _ = self.tools.save();
        self.send_payload_cmd("widgets-config", self.tools.widgets.json());
    }

    fn send_payload_cmd(&self, verb: &str, payload: Json) {
        let mut cmd = Command::default();
        cmd.verb = verb.into();
        cmd.payload = payload;
        self.send_cmd(cmd, true);
    }

    fn send_cmd(&self, cmd: Command, ensure_runtime: bool) {
        let _ = self.worker_tx.send(WorkerTask::SendCommand {
            cmd: Box::new(cmd),
            ensure_runtime,
        });
    }

    fn add_pause_app_from_input(&mut self) {
        let raw = self.model.pause_app_input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        if let Some(norm) = sys::normalize_pause_app_macos(&raw) {
            if !self.model.settings.behavior.pause_apps.contains(&norm)
                && self.model.settings.behavior.pause_apps.len() < 32
            {
                self.model.settings.behavior.pause_apps.push(norm);
                self.model.pause_app_input.clear();
                self.push_settings();
            }
        }
    }

    fn create_playlist(&mut self) {
        let name = self.model.new_playlist_name.trim().to_string();
        if name.is_empty() || self.playlists.len() >= 32 {
            return;
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        self.playlists.push(Playlist {
            id: format!("pl-{stamp}"),
            name,
            items: Vec::new(),
            seconds: 60,
            shuffle: false,
            looped: true,
            rotation_mode: "interval".into(),
        });
        self.model.new_playlist_name.clear();
        self.model.selected_playlist_idx = self.playlists.len() - 1;
        self.save_playlists();
        self.rebuild_playlist_view();
    }

    fn delete_playlist(&mut self) {
        if self.model.selected_playlist_idx < self.playlists.len() {
            self.playlists.remove(self.model.selected_playlist_idx);
            self.model.selected_playlist_idx = self.model.selected_playlist_idx.saturating_sub(1);
            self.save_playlists();
            self.rebuild_playlist_view();
        }
    }

    fn save_playlists(&self) {
        if let Ok(path) = paths::playlists_file() {
            let arr: Vec<Json> = self.playlists.iter().map(Playlist::json).collect();
            let _ = write_json(&path, &Json::Array(arr));
        }
    }

    fn toggle_selected_flag(&mut self, key: &str) {
        if let Some(&orig_idx) = self.filtered_indices.get(self.model.selected_library_idx) {
            if let Some(entry) = self.library.entries.get_mut(orig_idx) {
                let cur = entry.bool_field(key).unwrap_or(false);
                entry.set(key, !cur);
                let _ = self.library.save();
                self.rebuild_library_view();
            }
        }
    }

    fn selected_entry(&self) -> Option<&Json> {
        self.filtered_indices
            .get(self.model.selected_library_idx)
            .and_then(|&idx| self.library.entries.get(idx))
    }

    fn rebuild_library_view(&mut self) {
        let q = self.model.search_query.trim().to_ascii_lowercase();
        let mut indices: Vec<usize> = self
            .library
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let path = e.str_field("path").unwrap_or("");
                let name = paths::file_name(path).to_ascii_lowercase();
                if !q.is_empty() && !name.contains(&q) && !path.to_ascii_lowercase().contains(&q) {
                    return false;
                }
                match self.model.filter_mode {
                    1 => e.bool_field("favorite").unwrap_or(false),
                    2 => e.num_field("recent").unwrap_or(0.0) > 0.0,
                    _ => true,
                }
            })
            .map(|(i, _)| i)
            .collect();

        match self.sort_mode {
            1 => indices.sort_by_key(|&i| {
                paths::file_name(self.library.entries[i].str_field("path").unwrap_or(""))
                    .to_ascii_lowercase()
            }),
            2 => indices.sort_by_key(|&i| {
                self.library.entries[i]
                    .str_field("kind")
                    .unwrap_or("")
                    .to_string()
            }),
            _ => indices.sort_by(|&a, &b| {
                let pa = self.library.entries[a].bool_field("pinned").unwrap_or(false);
                let pb = self.library.entries[b].bool_field("pinned").unwrap_or(false);
                pb.cmp(&pa)
            }),
        }

        self.filtered_indices = indices;
        if self.model.selected_library_idx >= self.filtered_indices.len() {
            self.model.selected_library_idx = self.filtered_indices.len().saturating_sub(1);
        }

        let mut rows = Vec::with_capacity(self.filtered_indices.len());
        for &idx in &self.filtered_indices {
            let e = &self.library.entries[idx];
            let path = e.str_field("path").unwrap_or("");
            let kind = e.str_field("kind").unwrap_or("video");
            let w = e.num_field("width").unwrap_or(0.0) as u32;
            let h = e.num_field("height").unwrap_or(0.0) as u32;
            let compat = e.str_field("compatibility").unwrap_or("Supported");
            let poster = e.str_field("poster").unwrap_or("");
            let thumb = if !poster.is_empty() {
                if let Some(cached) = self.thumb_cache.get(poster) {
                    Some(Arc::clone(cached))
                } else if let Some(img) = StillImage::load_file_max(Path::new(poster), 128).map(Arc::new) {
                    if self.thumb_cache.len() >= 16 {
                        self.thumb_cache.clear();
                    }
                    self.thumb_cache.insert(poster.to_string(), Arc::clone(&img));
                    Some(img)
                } else {
                    None
                }
            } else {
                None
            };
            let meta = if kind == "web" {
                "URL / YouTube".to_string()
            } else if w > 0 && h > 0 {
                format!("{kind} · {w}×{h}")
            } else {
                kind.to_string()
            };
            rows.push(LibraryRowView {
                name: if kind == "web" {
                    e.str_field("title")
                        .filter(|s| !s.is_empty())
                        .unwrap_or(path)
                        .to_string()
                } else {
                    paths::file_name(path)
                },
                meta,
                favorite: e.bool_field("favorite").unwrap_or(false),
                pinned: e.bool_field("pinned").unwrap_or(false),
                incompatible: compat != "Supported",
                is_web: kind == "web",
                thumb,
            });
        }
        self.model.library_rows = rows;
    }

    fn set_page(&mut self, page: i32) {
        if self.model.page == page {
            return;
        }
        self.model.page = page;
        if page == PAGE_WALLPAPER || page == PAGE_DESKTOP {
            if self.model.preview.is_none() {
                self.sync_selection_preview();
            }
        } else if self.model.preview.take().is_some() {
            sys::reclaim_memory();
        }
    }

    fn sync_selection_preview(&mut self) {
        let Some(entry) = self.selected_entry().cloned() else {
            self.model.preview = None;
            self.model.filename.clear();
            self.model.info_line.clear();
            self.model.compatibility.clear();
            return;
        };
        let path = entry.str_field("path").unwrap_or("");
        let kind = entry.str_field("kind").unwrap_or("image");
        let poster = entry.str_field("poster").unwrap_or("");
        self.model.filename = if kind == "web" {
            path.to_string()
        } else {
            paths::file_name(path)
        };
        let w = entry.num_field("width").unwrap_or(0.0) as u32;
        let h = entry.num_field("height").unwrap_or(0.0) as u32;
        let fps = entry.num_field("fps").unwrap_or(0.0);
        let codec = entry.str_field("codec").unwrap_or(kind);
        self.model.info_line = if kind == "web" {
            "WebKit Live Wallpaper".into()
        } else {
            format!("{w}×{h} · {fps:.1} FPS · {codec}")
        };
        self.model.compatibility = entry.str_field("compatibility").unwrap_or("Supported").into();

        if (self.model.page == PAGE_WALLPAPER || self.model.page == PAGE_DESKTOP)
            && !poster.is_empty()
            && Path::new(poster).is_file()
        {
            self.model.preview = StillImage::load_file_max(Path::new(poster), 440).map(Arc::new);
            sys::reclaim_memory();
        } else {
            self.model.preview = None;
        }
    }

    fn rebuild_playlist_view(&mut self) {
        self.model.playlists = self
            .playlists
            .iter()
            .map(|p| PlaylistRowView {
                name: p.name.clone(),
                count: p.items.len(),
                seconds: p.seconds,
                rotation_mode: p.effective_rotation_mode().into(),
            })
            .collect();
        if let Some(pl) = self.playlists.get(self.model.selected_playlist_idx) {
            self.model.pl_loop = pl.looped;
            self.model.pl_shuffle = pl.shuffle;
            self.model.pl_seconds = pl.seconds;
            self.model.pl_rotation_mode = pl.effective_rotation_mode().into();
            self.model.pl_items = pl.items.clone();
        } else {
            self.model.pl_items.clear();
        }
    }

    fn apply_status_json(&mut self, doc: &Json) -> bool {
        let state = doc.str_field("state").unwrap_or("not-running");
        let next_running = state != "not-running" && state != "stopped" && state != "restored";
        let next_paused = doc.bool_field("paused").unwrap_or(false);
        let next_playing = doc.bool_field("active").unwrap_or(false) && !next_paused;
        let next_autostart = doc
            .bool_field("startup_registered")
            .unwrap_or_else(autostart::is_autostart_enabled);
        let next_status = if next_running {
            if next_paused {
                "Runtime: Paused".to_string()
            } else if next_playing {
                "Runtime: Playing".to_string()
            } else {
                "Runtime: Ready".to_string()
            }
        } else {
            self.model.status_line.clone()
        };
        let changed = self.model.running != next_running
            || self.model.paused != next_paused
            || self.model.playing != next_playing
            || self.model.autostart != next_autostart
            || (next_running && self.model.status_line != next_status);
        self.model.running = next_running;
        self.model.paused = next_paused;
        self.model.playing = next_playing;
        self.model.autostart = next_autostart;
        if next_running {
            self.model.status_line = next_status;
        }
        changed
    }
}

fn build_hotkey_from_macos_key(key_code: u16, modifiers: u32, raw_text: &str) -> Option<String> {
    if modifiers == 0 {
        return None;
    }
    let key = match key_code {
        123 => "Left".to_string(),
        124 => "Right".to_string(),
        125 => "Down".to_string(),
        126 => "Up".to_string(),
        49 => "Space".to_string(),
        122 => "F1".to_string(),
        120 => "F2".to_string(),
        99 => "F3".to_string(),
        118 => "F4".to_string(),
        96 => "F5".to_string(),
        97 => "F6".to_string(),
        98 => "F7".to_string(),
        100 => "F8".to_string(),
        101 => "F9".to_string(),
        109 => "F10".to_string(),
        103 => "F11".to_string(),
        111 => "F12".to_string(),
        _ => {
            let up = raw_text.trim().to_ascii_uppercase();
            if up.len() == 1 && up.as_bytes()[0].is_ascii_alphanumeric() {
                up
            } else {
                return None;
            }
        }
    };
    let mut parts = Vec::new();
    if modifiers & 8 != 0 {
        parts.push("Win");
    }
    if modifiers & 1 != 0 {
        parts.push("Ctrl");
    }
    if modifiers & 2 != 0 {
        parts.push("Alt");
    }
    if modifiers & 4 != 0 {
        parts.push("Shift");
    }
    parts.push(&key);
    Some(parts.join("+"))
}

fn ensure_runtime_running() -> litewall_core::Result<()> {
    if ipc::socket_present() {
        return Ok(());
    }
    let bin = paths::find_runtime_binary()
        .ok_or_else(|| litewall_core::Error::new("LiteWallpaperRuntime binary not found"))?;
    let rdir = paths::runtime_dir()?;
    litewall_macos::fileio::ensure_private_dir(&rdir)?;
    let log_path = rdir.join("runtime.log");
    let log_out = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)
        .map_err(|e| litewall_core::Error::new(format!("Open runtime log: {e}")))?;
    let log_err = log_out
        .try_clone()
        .map_err(|e| litewall_core::Error::new(format!("Clone runtime log fd: {e}")))?;

    let mut child = ProcessCommand::new(&bin)
        .arg("--start")
        .env("MallocSpaceEfficient", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_out))
        .stderr(Stdio::from(log_err))
        .spawn()
        .map_err(|e| litewall_core::Error::new(format!("Launch runtime {}: {e}", bin.display())))?;

    for _ in 0..100 {
        if ipc::socket_present() {
            return Ok(());
        }
        if let Ok(Some(status)) = child.try_wait() {
            let detail = std::fs::read_to_string(&log_path).unwrap_or_default();
            let detail = detail.trim();
            return Err(litewall_core::Error::new(if detail.is_empty() {
                format!("LiteWallpaperRuntime exited early ({status})")
            } else {
                format!("LiteWallpaperRuntime failed ({status}): {detail}")
            }));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let detail = std::fs::read_to_string(&log_path).unwrap_or_default();
    let detail = detail.trim();
    Err(litewall_core::Error::new(if detail.is_empty() {
        "Timed out waiting for LiteWallpaperRuntime IPC socket".to_string()
    } else {
        format!("Timed out waiting for LiteWallpaperRuntime IPC socket: {detail}")
    }))
}

fn worker_loop(rx: Receiver<WorkerTask>, tx: Sender<WorkerEvent>) {
    while let Ok(task) = rx.recv() {
        match task {
            WorkerTask::QueryStatus => {
                if ipc::socket_present() {
                    let mut cmd = Command::default();
                    cmd.verb = "status".into();
                    if let Ok(resp) = ipc::send_command(&cmd) {
                        let _ = tx.send(WorkerEvent::Status(resp));
                    }
                }
            }
            WorkerTask::SendCommand {
                cmd,
                ensure_runtime,
            } => {
                if !ipc::socket_present() && !ensure_runtime {
                    continue;
                }
                if ensure_runtime {
                    if let Err(e) = ensure_runtime_running() {
                        let _ = tx.send(WorkerEvent::Error(e.to_string()));
                        continue;
                    }
                }
                match ipc::send_command(&cmd) {
                    Ok(resp) => {
                        if resp.bool_field("ok") == Some(false) {
                            let err = resp
                                .str_field("error")
                                .unwrap_or("Command failed")
                                .to_string();
                            let _ = tx.send(WorkerEvent::Error(err));
                        } else {
                            let _ = tx.send(WorkerEvent::Status(resp));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(WorkerEvent::Error(e.to_string()));
                    }
                }
            }
            WorkerTask::ImportFiles(paths) => {
                let Ok(pdir) = paths::poster_dir() else {
                    continue;
                };
                let mut entries = Vec::new();
                for path in paths {
                    let digest = sha256_hex(path.to_string_lossy().as_bytes());
                    let poster = pdir.join(format!("{digest}.png"));
                    match media::make_preview(&path, &poster) {
                        Ok(entry) => entries.push(entry),
                        Err(e) => {
                            let _ = tx.send(WorkerEvent::Error(format!(
                                "{}: {e}",
                                path.display()
                            )));
                        }
                    }
                }
                if !entries.is_empty() {
                    let _ = tx.send(WorkerEvent::Imported(entries));
                }
            }
            WorkerTask::ImportWebUrl(raw) => {
                match parse_web_source(&raw) {
                    Ok(src) => {
                        let mut entry = Json::object();
                        entry
                            .set("path", src.resolved_url.clone())
                            .set("kind", "web")
                            .set("title", src.title.clone())
                            .set("poster", "")
                            .set("compatibility", "Supported")
                            .set("compatibility_version", 7)
                            .set("profile_candidate", true)
                            .set("preview_available", true);
                        let _ = tx.send(WorkerEvent::Imported(vec![entry]));
                    }
                    Err(e) => {
                        if !safe_link(&raw) {
                            let _ = tx.send(WorkerEvent::Error(e.to_string()));
                        }
                    }
                }
            }
            WorkerTask::OptimizeItem(src) => {
                let Ok(prep_dir) = paths::prepared_dir() else {
                    continue;
                };
                let digest = sha256_hex(src.to_string_lossy().as_bytes());
                let dst = prep_dir.join(format!("{digest}.mp4"));
                match media::optimization_plan(&src, 1920, 1080, "efficient")
                    .and_then(|plan| media::optimize_copy(&src, &dst, &plan))
                {
                    Ok(_) => {
                        let _ = tx.send(WorkerEvent::Optimized {
                            original: src.to_string_lossy().to_string(),
                            prepared: dst.to_string_lossy().to_string(),
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(WorkerEvent::Error(e.to_string()));
                    }
                }
            }
        }
    }
}
