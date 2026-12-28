//! Full stateful UI controller and background IPC/media worker for `litewall-linux-ui`.

use crate::canvas::{Canvas, StillImage};
use crate::layout::{
    Scene, ID_ADD_WALLPAPER, ID_APPLY_BTN, ID_AUTO_MUTE_FS, ID_AUTO_MUTE_OTHER, ID_FILTER_ALL,
    ID_FILTER_BRIGHTNESS, ID_FILTER_FAV, ID_FILTER_HUE, ID_FILTER_RECENT, ID_FILTER_RESET,
    ID_FILTER_SHARPNESS,
    ID_FIT_CENTER, ID_FIT_FILL, ID_FIT_FIT, ID_FIT_STRETCH, ID_FPS_15, ID_FPS_24, ID_FPS_30,
    ID_FPS_NATIVE, ID_LIBRARY_LIST, ID_MODE_DUP, ID_MODE_PER_MON, ID_MODE_SPAN, ID_MUTE_TOGGLE,
    ID_NAV_PLAYLISTS, ID_NAV_PREFERENCES, ID_NAV_WALLPAPER, ID_PAUSE_BTN, ID_PLAY_NEXT,
    ID_PLAY_PREV, ID_PL_ADD_SELECTED, ID_PL_APPLY, ID_PL_CREATE, ID_PL_DELETE, ID_PL_ITEMS_LIST,
    ID_PL_ITEM_DOWN, ID_PL_ITEM_REMOVE, ID_PL_ITEM_UP, ID_PL_LIST, ID_PL_LOOP, ID_PL_NEW_INPUT,
    ID_PL_ROT_BASE, ID_PL_SHUFFLE, ID_PREF_APP_ADD, ID_PREF_APP_CHIP_BASE, ID_PREF_APP_INPUT,
    ID_PREF_APP_QUICK_BASE, ID_PREF_AUTOSTART, ID_PREF_AUTO_OFF, ID_PREF_AUTO_SCHED,
    ID_PREF_AUTO_THEME, ID_PREF_COV_BASE, ID_PREF_DAY_BROWSE, ID_PREF_DAY_CLEAR,
    ID_PREF_DAY_HR_MINUS, ID_PREF_DAY_HR_PLUS, ID_PREF_DAY_USE_SEL, ID_PREF_FOC_BASE,
    ID_PREF_FS_BASE, ID_PREF_HK_BIND_BASE, ID_PREF_HK_RESET, ID_PREF_HK_SCHEME_DEF,
    ID_PREF_HK_SCHEME_FN, ID_PREF_HK_SCHEME_SUPER, ID_PREF_HK_TOGGLE, ID_PREF_NIGHT_BROWSE,
    ID_PREF_NIGHT_CLEAR, ID_PREF_NIGHT_HR_MINUS, ID_PREF_NIGHT_HR_PLUS, ID_PREF_NIGHT_USE_SEL,
    ID_PREF_PLASMA_REATTACH, ID_PREF_PLASMA_RESTORE, ID_PREF_PRESET_ALWAYS, ID_PREF_PRESET_BAL,
    ID_PREF_PRESET_EFF, ID_PREF_PWR_BASE, ID_RESTORE_BTN, ID_SEARCH_INPUT, ID_SOCIAL_LINK_BASE,
    ID_SORT_BTN, ID_SPEED_SLIDER, ID_SOURCE_LINK_BASE, ID_SUPPORT_BTN, ID_TAB_ADJUST,
    ID_TAB_PLAYBACK, ID_TARGET_MONITOR, ID_UTIL_FAV, ID_UTIL_OPTIMIZE, ID_UTIL_PIN,
    ID_UTIL_REMOVE, ID_UTIL_REVEAL, ID_VOLUME_SLIDER, INSPECTOR_ADJUST, INSPECTOR_PLAYBACK,
    PAGE_PLAYLISTS, PAGE_PREFERENCES, PAGE_WALLPAPER,
};
use crate::render::{render_ui, LibraryRowView, PlaylistRowView, RenderModel};
use crate::social_links::{SocialLinks, WallpaperSources, SUPPORT_LINK};
use litewall_core::build::safe_link;
use litewall_core::config::{infer_media_kind, Command, Config};
use litewall_core::playlist::Playlist;
use litewall_core::settings::{normalize_pause_app_linux, performance_preset};
use litewall_core::Json;
use litewall_linux::fileio::{read_json, write_json, MESSAGE_LIMIT};
use litewall_linux::library::Library;
use litewall_linux::{autostart, ipc, media_jobs, paths, plasma, telemetry, topology};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::atomic::AtomicBool;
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
    OptimizeItem(PathBuf),
    ReattachPlasma,
    RestoreDesktop,
    BrowseForAutoSwitch {
        is_day: bool,
    },
}

enum WorkerEvent {
    Status(Json),
    PlasmaInfo(plasma::PlasmaInfo),
    Imported(Vec<Json>),
    Optimized {
        original: String,
        prepared: String,
    },
    AutoSwitchChosen {
        is_day: bool,
        path: String,
        poster: String,
    },
    Error(String),
}

pub struct App {
    pub model: RenderModel,
    library: Library,
    config: Config,
    playlists: Vec<Playlist>,
    monitor_names: Vec<String>,
    thumb_cache: HashMap<String, Arc<StillImage>>,
    filtered_indices: Vec<usize>,
    sort_mode: usize,
    last_scene: Scene,
    dragging_slider: Option<i32>,
    last_poll: Instant,
    focused_window: bool,
    dirty: bool,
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
            .and_then(|p| read_json(&p, MESSAGE_LIMIT).ok())
            .and_then(|v| Config::parse(&v).ok())
            .unwrap_or_default();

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

        let brand = StillImage::load_bytes(BRAND_PNG).map(Arc::new);
        let ram_kb = telemetry::sample_process(None).vm_rss_bytes / 1024;

        let (task_tx, task_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        if spawn_worker {
            std::thread::Builder::new()
                .name("lw-ui-worker".into())
                .spawn(move || worker_loop(task_rx, ev_tx))
                .ok();
            let _ = task_tx.send(WorkerTask::QueryStatus);
        }

        let model = RenderModel {
            page: initial_page.clamp(0, 2),
            inspector_tab: INSPECTOR_PLAYBACK,
            sort_label: "Newest".into(),
            brand,
            preview_fit: config.fit.clone(),
            monitor_mode: config.monitor_mode.clone(),
            target_monitor: if config.output.is_empty() {
                "Primary".into()
            } else {
                config.output.clone()
            },
            settings: config.settings.clone(),
            autostart: autostart::is_autostart_enabled(),
            status_line: "Ready".into(),
            plasma_summary: initial_plasma_summary(),
            telemetry_ram_mb: Some((ram_kb / 1024).max(1)),
            ..Default::default()
        };

        let mut app = Self {
            model,
            library,
            config,
            playlists,
            monitor_names: vec!["Primary".into()],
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
            changed = true;
            match ev {
                WorkerEvent::Status(doc) => self.apply_status_json(&doc),
                WorkerEvent::PlasmaInfo(info) => {
                    let ver = if info.major_version > 0 {
                        format!("Plasma {}", info.major_version)
                    } else {
                        "Desktop".into()
                    };
                    let plug = if info.plugin_installed {
                        "Plugin OK"
                    } else {
                        "Fallback"
                    };
                    self.model.plasma_summary = format!("{ver} • {} • {plug}", info.session_type);
                }
                WorkerEvent::Imported(items) => {
                    for item in items {
                        let _ = self.library.upsert(item);
                    }
                    let _ = self.library.save();
                    self.rebuild_library_view();
                    self.sync_selection_preview();
                    self.model.error_banner.clear();
                }
                WorkerEvent::Optimized { original, prepared } => {
                    if let Some(idx) = self.library.find(&original) {
                        self.library.entries[idx].set("prepared_path", prepared);
                        self.library.entries[idx].set("compatibility", "compatible");
                        let _ = self.library.save();
                        self.rebuild_library_view();
                        self.sync_selection_preview();
                    }
                    self.model.status_line = "Optimized copy ready".into();
                }
                WorkerEvent::AutoSwitchChosen {
                    is_day,
                    path,
                    poster,
                } => {
                    if is_day {
                        self.config.settings.behavior.day_path = path;
                        self.config.settings.behavior.day_poster = poster;
                    } else {
                        self.config.settings.behavior.night_path = path;
                        self.config.settings.behavior.night_poster = poster;
                    }
                    self.model.settings = self.config.settings.clone();
                    self.push_settings_if_running();
                }
                WorkerEvent::Error(err) => {
                    self.model.error_banner = err;
                }
            }
        }

        let poll_interval = if self.focused_window {
            Duration::from_millis(500)
        } else {
            Duration::from_millis(2000)
        };
        if self.last_poll.elapsed() >= poll_interval {
            self.last_poll = Instant::now();
            let _ = self.worker_tx.send(WorkerTask::QueryStatus);
        }

        if changed {
            self.dirty = true;
        }
        changed || self.dirty
    }

    pub fn on_cursor_moved(&mut self, x: f32, y: f32) -> bool {
        if let Some(slider_id) = self.dragging_slider {
            self.update_slider_value(slider_id, x, false);
            return true;
        }
        let next = self.last_scene.hit_test(x, y);
        if next != self.model.hover_id {
            self.model.hover_id = next;
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32) -> bool {
        let hit = self.last_scene.hit_test(x, y);
        self.model.pressed_id = hit;
        if let Some(id) = hit {
            if is_slider_id(id) {
                self.dragging_slider = Some(id);
                self.update_slider_value(id, x, false);
                return true;
            }
        }
        self.dirty = true;
        true
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) -> bool {
        let was_slider = self.dragging_slider.take();
        let pressed = self.model.pressed_id.take();
        if let Some(slider_id) = was_slider {
            self.update_slider_value(slider_id, x, true);
            return true;
        }
        let hit = self.last_scene.hit_test(x, y);
        if hit == pressed {
            if let Some(id) = hit {
                self.handle_click(id, x, y);
            } else {
                self.model.focused_input = None;
                self.model.capturing_hotkey_idx = None;
            }
        }
        self.dirty = true;
        true
    }

    pub fn on_scroll(&mut self, delta_y: f32) -> bool {
        let total = (self.model.library_rows.len() as f32 * 56.0).max(0.0);
        let view_h = self.last_scene.rect(ID_LIBRARY_LIST).h.max(100.0);
        let max_scroll = (total - view_h + 12.0).max(0.0);
        let next = (self.model.library_scroll - delta_y * 36.0).clamp(0.0, max_scroll);
        if (next - self.model.library_scroll).abs() > 0.5 {
            self.model.library_scroll = next;
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn on_drop_files(&mut self, paths_in: Vec<PathBuf>) {
        if !paths_in.is_empty() {
            let _ = self.worker_tx.send(WorkerTask::ImportFiles(paths_in));
            self.dirty = true;
        }
    }

    pub fn on_key_event(
        &mut self,
        text: Option<&str>,
        backspace: bool,
        enter: bool,
        escape: bool,
        hotkey_candidate: Option<String>,
    ) -> bool {
        if let Some(slot) = self.model.capturing_hotkey_idx {
            if escape {
                self.model.capturing_hotkey_idx = None;
                self.dirty = true;
                return true;
            }
            if let Some(spec) = hotkey_candidate {
                match slot {
                    0 => self.config.settings.behavior.hotkey_pause = spec,
                    1 => self.config.settings.behavior.hotkey_mute = spec,
                    2 => self.config.settings.behavior.hotkey_next = spec,
                    _ => self.config.settings.behavior.hotkey_prev = spec,
                }
                self.model.settings = self.config.settings.clone();
                self.model.capturing_hotkey_idx = None;
                self.push_settings_if_running();
                self.dirty = true;
                return true;
            }
            return false;
        }

        let Some(focus_id) = self.model.focused_input else {
            return false;
        };
        if escape {
            self.model.focused_input = None;
            self.dirty = true;
            return true;
        }
        if enter {
            match focus_id {
                ID_PL_NEW_INPUT => self.create_playlist(),
                ID_PREF_APP_INPUT => self.add_pause_app_from_input(),
                _ => self.model.focused_input = None,
            }
            self.dirty = true;
            return true;
        }
        let buf = match focus_id {
            ID_SEARCH_INPUT => &mut self.model.search_query,
            ID_PL_NEW_INPUT => &mut self.model.new_playlist_name,
            ID_PREF_APP_INPUT => &mut self.model.pause_app_input,
            _ => return false,
        };
        if backspace {
            buf.pop();
        } else if let Some(ch) = text {
            for c in ch.chars() {
                if !c.is_control() && buf.len() < 48 {
                    buf.push(c);
                }
            }
        }
        if focus_id == ID_SEARCH_INPUT {
            self.rebuild_library_view();
        }
        self.dirty = true;
        true
    }

    fn handle_click(&mut self, id: i32, _x: f32, y: f32) {
        self.model.focused_input = match id {
            ID_SEARCH_INPUT | ID_PL_NEW_INPUT | ID_PREF_APP_INPUT => Some(id),
            _ => None,
        };
        if !(ID_PREF_HK_BIND_BASE..ID_PREF_HK_BIND_BASE + 4).contains(&id) {
            self.model.capturing_hotkey_idx = None;
        }

        match id {
            ID_NAV_WALLPAPER => self.model.page = PAGE_WALLPAPER,
            ID_NAV_PLAYLISTS => self.model.page = PAGE_PLAYLISTS,
            ID_NAV_PREFERENCES => self.model.page = PAGE_PREFERENCES,
            ID_SORT_BTN => {
                self.sort_mode = (self.sort_mode + 1) % 3;
                self.model.sort_label = match self.sort_mode {
                    1 => "A-Z".into(),
                    2 => "Plays".into(),
                    _ => "Newest".into(),
                };
                self.rebuild_library_view();
            }
            ID_FILTER_ALL | ID_FILTER_FAV | ID_FILTER_RECENT => {
                self.model.filter_mode = id - ID_FILTER_ALL;
                self.rebuild_library_view();
            }
            ID_LIBRARY_LIST => {
                let list_r = self.last_scene.rect(ID_LIBRARY_LIST);
                let rel_y = y - list_r.y - 4.0 + self.model.library_scroll;
                if rel_y >= 0.0 {
                    let row = (rel_y / 56.0) as usize;
                    if row < self.model.library_rows.len() {
                        self.model.selected_library_idx = row;
                        self.sync_selection_preview();
                    }
                }
            }
            ID_UTIL_FAV => {
                if let Some(lib_idx) = self.selected_library_storage_index() {
                    let cur = self.library.entries[lib_idx].bool_field("favorite").unwrap_or(false);
                    self.library.entries[lib_idx].set("favorite", !cur);
                    let _ = self.library.save();
                    self.rebuild_library_view();
                }
            }
            ID_UTIL_PIN => {
                if let Some(lib_idx) = self.selected_library_storage_index() {
                    let cur = self.library.entries[lib_idx].bool_field("pinned").unwrap_or(false);
                    self.library.entries[lib_idx].set("pinned", !cur);
                    let _ = self.library.save();
                    self.rebuild_library_view();
                }
            }
            ID_UTIL_OPTIMIZE => {
                if let Some(path) = self.selected_media_path() {
                    self.model.status_line = "Optimizing video copy...".into();
                    let _ = self.worker_tx.send(WorkerTask::OptimizeItem(PathBuf::from(path)));
                }
            }
            ID_UTIL_REVEAL => {
                if let Some(path) = self.selected_media_path() {
                    if let Some(parent) = Path::new(&path).parent() {
                        open_path_with_xdg(parent);
                    }
                }
            }
            ID_UTIL_REMOVE => {
                if let Some(lib_idx) = self.selected_library_storage_index() {
                    self.library.remove(lib_idx);
                    let _ = self.library.save();
                    self.rebuild_library_view();
                    self.sync_selection_preview();
                }
            }
            ID_ADD_WALLPAPER => {
                let picked = pick_media_files_dialog(true);
                if !picked.is_empty() {
                    let _ = self.worker_tx.send(WorkerTask::ImportFiles(picked));
                }
            }
            ID_APPLY_BTN => self.apply_selected_wallpaper(),
            ID_PAUSE_BTN => {
                let verb = if self.model.paused { "resume" } else { "pause" };
                let cmd = Command {
                    verb: verb.into(),
                    ..Default::default()
                };
                let _ = self.worker_tx.send(WorkerTask::SendCommand {
                    cmd: Box::new(cmd),
                    ensure_runtime: false,
                });
            }
            ID_RESTORE_BTN => {
                let _ = self.worker_tx.send(WorkerTask::RestoreDesktop);
            }
            ID_TAB_PLAYBACK => self.model.inspector_tab = INSPECTOR_PLAYBACK,
            ID_TAB_ADJUST => self.model.inspector_tab = INSPECTOR_ADJUST,
            ID_MODE_PER_MON => self.set_monitor_mode("per-monitor"),
            ID_MODE_DUP => self.set_monitor_mode("duplicate"),
            ID_MODE_SPAN => self.set_monitor_mode("span"),
            ID_TARGET_MONITOR => {
                if self.monitor_names.len() > 1 {
                    let pos = self
                        .monitor_names
                        .iter()
                        .position(|m| m == &self.model.target_monitor)
                        .unwrap_or(0);
                    self.model.target_monitor =
                        self.monitor_names[(pos + 1) % self.monitor_names.len()].clone();
                    self.config.output = self.model.target_monitor.clone();
                }
            }
            ID_FIT_FILL => self.set_fit("fill"),
            ID_FIT_FIT => self.set_fit("fit"),
            ID_FIT_STRETCH => self.set_fit("stretch"),
            ID_FIT_CENTER => self.set_fit("center"),
            ID_FPS_NATIVE => self.set_fps_cap(0),
            ID_FPS_30 => self.set_fps_cap(30),
            ID_FPS_24 => self.set_fps_cap(24),
            ID_FPS_15 => self.set_fps_cap(15),
            ID_MUTE_TOGGLE => {
                self.config.settings.audio.muted = !self.config.settings.audio.muted;
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_AUTO_MUTE_OTHER => {
                self.config.settings.audio.auto_mute_other_audio =
                    !self.config.settings.audio.auto_mute_other_audio;
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_AUTO_MUTE_FS => {
                self.config.settings.audio.auto_mute_fullscreen =
                    !self.config.settings.audio.auto_mute_fullscreen;
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_PLAY_NEXT | ID_PLAY_PREV => {
                let cmd = Command {
                    verb: if id == ID_PLAY_NEXT { "next" } else { "previous" }.into(),
                    ..Default::default()
                };
                let _ = self.worker_tx.send(WorkerTask::SendCommand {
                    cmd: Box::new(cmd),
                    ensure_runtime: false,
                });
            }
            ID_FILTER_RESET => {
                self.config.settings.visual.values = [0; 5];
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }

            // Playlists page
            ID_PL_CREATE => self.create_playlist(),
            ID_PL_DELETE => {
                if self.model.selected_playlist_idx < self.playlists.len() {
                    self.playlists.remove(self.model.selected_playlist_idx);
                    self.save_playlists();
                    self.rebuild_playlist_view();
                }
            }
            ID_PL_LIST => {
                let r = self.last_scene.rect(ID_PL_LIST);
                let rel = y - r.y - 6.0;
                if rel >= 0.0 {
                    let row = (rel / 40.0) as usize;
                    if row < self.playlists.len() {
                        self.model.selected_playlist_idx = row;
                        self.rebuild_playlist_view();
                    }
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
            id if (ID_PL_ROT_BASE..ID_PL_ROT_BASE + 6).contains(&id) => {
                let secs = [0u32, 30, 60, 300, 900, 3600][(id - ID_PL_ROT_BASE) as usize];
                if let Some(pl) = self.playlists.get_mut(self.model.selected_playlist_idx) {
                    pl.seconds = secs;
                    self.save_playlists();
                    self.rebuild_playlist_view();
                }
            }
            ID_PL_ADD_SELECTED => {
                if let Some(path) = self.selected_media_path() {
                    if let Some(pl) = self.playlists.get_mut(self.model.selected_playlist_idx) {
                        if !pl.items.contains(&path) && pl.items.len() < 64 {
                            pl.items.push(path);
                            self.save_playlists();
                            self.rebuild_playlist_view();
                        }
                    }
                }
            }
            ID_PL_ITEMS_LIST => {
                let r = self.last_scene.rect(ID_PL_ITEMS_LIST);
                let rel = y - r.y - 6.0;
                if rel >= 0.0 {
                    let row = (rel / 36.0) as usize;
                    if row < self.model.pl_items.len() {
                        self.model.selected_pl_item_idx = row;
                    }
                }
            }
            ID_PL_ITEM_UP => {
                let idx = self.model.selected_pl_item_idx;
                if let Some(pl) = self.playlists.get_mut(self.model.selected_playlist_idx) {
                    if idx > 0 && idx < pl.items.len() {
                        pl.items.swap(idx, idx - 1);
                        self.model.selected_pl_item_idx = idx - 1;
                        self.save_playlists();
                        self.rebuild_playlist_view();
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
                        self.save_playlists();
                        self.rebuild_playlist_view();
                    }
                }
            }
            ID_PL_APPLY => {
                if let Some(pl) = self.playlists.get(self.model.selected_playlist_idx) {
                    if let Some(first) = pl.items.first() {
                        let poster = self.poster_for_path(first);
                        let kind = infer_media_kind(first);
                        let cmd = Command {
                            verb: match kind {
                                "video" => "set-video",
                                "gif" => "set-gif",
                                _ => "set-image",
                            }
                            .into(),
                            path: first.clone(),
                            poster,
                            fit: self.config.fit.clone(),
                            monitor_mode: self.config.monitor_mode.clone(),
                            playlist: pl.id.clone(),
                            settings: self.config.settings.clone(),
                            ..Default::default()
                        };
                        let _ = self.worker_tx.send(WorkerTask::SendCommand {
                            cmd: Box::new(cmd),
                            ensure_runtime: true,
                        });
                    }
                }
            }

            // Preferences page
            ID_PREF_PRESET_EFF | ID_PREF_PRESET_BAL | ID_PREF_PRESET_ALWAYS => {
                let name = match id {
                    ID_PREF_PRESET_EFF => "efficiency",
                    ID_PREF_PRESET_BAL => "balanced",
                    _ => "always",
                };
                if let Ok(preset) = performance_preset(name) {
                    self.config.settings.behavior.fullscreen = preset.behavior.fullscreen;
                    self.config.settings.behavior.covered = preset.behavior.covered;
                    self.config.settings.behavior.focus = preset.behavior.focus;
                    self.config.settings.behavior.power = preset.behavior.power;
                    self.model.settings = self.config.settings.clone();
                    self.push_settings_if_running();
                }
            }
            id if (ID_PREF_FS_BASE..ID_PREF_FS_BASE + 3).contains(&id) => {
                self.config.settings.behavior.fullscreen =
                    ["pause", "release", "keep"][(id - ID_PREF_FS_BASE) as usize].into();
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            id if (ID_PREF_COV_BASE..ID_PREF_COV_BASE + 2).contains(&id) => {
                self.config.settings.behavior.covered =
                    ["pause", "keep"][(id - ID_PREF_COV_BASE) as usize].into();
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            id if (ID_PREF_FOC_BASE..ID_PREF_FOC_BASE + 2).contains(&id) => {
                self.config.settings.behavior.focus =
                    ["keep", "pause"][(id - ID_PREF_FOC_BASE) as usize].into();
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            id if (ID_PREF_PWR_BASE..ID_PREF_PWR_BASE + 3).contains(&id) => {
                self.config.settings.behavior.power =
                    ["reduce", "pause", "normal"][(id - ID_PREF_PWR_BASE) as usize].into();
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_PREF_AUTOSTART => {
                let target = !self.model.autostart;
                let rt_bin = paths::find_sibling_binary("litewallpaper-runtime")
                    .unwrap_or_else(|| PathBuf::from("litewallpaper-runtime"));
                if autostart::set_autostart_enabled(target, &rt_bin).is_ok() {
                    self.model.autostart = target;
                }
            }
            ID_PREF_APP_ADD => self.add_pause_app_from_input(),
            id if (ID_PREF_APP_QUICK_BASE..ID_PREF_APP_QUICK_BASE + 6).contains(&id) => {
                let name = ["vlc", "mpv", "obs", "kdenlive", "steam", "blender"]
                    [(id - ID_PREF_APP_QUICK_BASE) as usize];
                self.toggle_pause_app(name);
            }
            id if (ID_PREF_APP_CHIP_BASE..ID_PREF_APP_CHIP_BASE + 8).contains(&id) => {
                let idx = (id - ID_PREF_APP_CHIP_BASE) as usize;
                if idx < self.config.settings.behavior.pause_apps.len() {
                    self.config.settings.behavior.pause_apps.remove(idx);
                    self.model.settings = self.config.settings.clone();
                    self.push_settings_if_running();
                }
            }
            ID_PREF_AUTO_OFF | ID_PREF_AUTO_THEME | ID_PREF_AUTO_SCHED => {
                self.config.settings.behavior.auto_switch_mode = match id {
                    ID_PREF_AUTO_THEME => "theme",
                    ID_PREF_AUTO_SCHED => "schedule",
                    _ => "off",
                }
                .into();
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_PREF_DAY_USE_SEL => {
                if let Some(p) = self.selected_media_path() {
                    self.config.settings.behavior.day_poster = self.poster_for_path(&p);
                    self.config.settings.behavior.day_path = p;
                    self.model.settings = self.config.settings.clone();
                    self.push_settings_if_running();
                }
            }
            ID_PREF_NIGHT_USE_SEL => {
                if let Some(p) = self.selected_media_path() {
                    self.config.settings.behavior.night_poster = self.poster_for_path(&p);
                    self.config.settings.behavior.night_path = p;
                    self.model.settings = self.config.settings.clone();
                    self.push_settings_if_running();
                }
            }
            ID_PREF_DAY_BROWSE => {
                let _ = self.worker_tx.send(WorkerTask::BrowseForAutoSwitch { is_day: true });
            }
            ID_PREF_NIGHT_BROWSE => {
                let _ = self.worker_tx.send(WorkerTask::BrowseForAutoSwitch { is_day: false });
            }
            ID_PREF_DAY_CLEAR => {
                self.config.settings.behavior.day_path.clear();
                self.config.settings.behavior.day_poster.clear();
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_PREF_NIGHT_CLEAR => {
                self.config.settings.behavior.night_path.clear();
                self.config.settings.behavior.night_poster.clear();
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_PREF_DAY_HR_MINUS => {
                self.config.settings.behavior.day_hour =
                    (self.config.settings.behavior.day_hour + 23) % 24;
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_PREF_DAY_HR_PLUS => {
                self.config.settings.behavior.day_hour =
                    (self.config.settings.behavior.day_hour + 1) % 24;
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_PREF_NIGHT_HR_MINUS => {
                self.config.settings.behavior.night_hour =
                    (self.config.settings.behavior.night_hour + 23) % 24;
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_PREF_NIGHT_HR_PLUS => {
                self.config.settings.behavior.night_hour =
                    (self.config.settings.behavior.night_hour + 1) % 24;
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_PREF_HK_TOGGLE => {
                self.config.settings.behavior.hotkeys = !self.config.settings.behavior.hotkeys;
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
            ID_PREF_HK_SCHEME_DEF => self.apply_hotkey_scheme([
                "Ctrl+Alt+Shift+P",
                "Ctrl+Alt+Shift+M",
                "Ctrl+Alt+Shift+N",
                "Ctrl+Alt+Shift+B",
            ]),
            ID_PREF_HK_SCHEME_SUPER => {
                self.apply_hotkey_scheme(["Win+Alt+P", "Win+Alt+M", "Win+Alt+N", "Win+Alt+B"])
            }
            ID_PREF_HK_SCHEME_FN => self.apply_hotkey_scheme([
                "Ctrl+Shift+F9",
                "Ctrl+Shift+F10",
                "Ctrl+Shift+F12",
                "Ctrl+Shift+F11",
            ]),
            ID_PREF_HK_RESET => self.apply_hotkey_scheme(["", "", "", ""]),
            id if (ID_PREF_HK_BIND_BASE..ID_PREF_HK_BIND_BASE + 4).contains(&id) => {
                self.model.capturing_hotkey_idx = Some((id - ID_PREF_HK_BIND_BASE) as usize);
            }
            ID_PREF_PLASMA_REATTACH => {
                let _ = self.worker_tx.send(WorkerTask::ReattachPlasma);
            }
            ID_PREF_PLASMA_RESTORE => {
                let _ = self.worker_tx.send(WorkerTask::RestoreDesktop);
            }
            ID_SUPPORT_BTN => {
                open_external_url(SUPPORT_LINK.url);
            }
            id if (ID_SOURCE_LINK_BASE..ID_SOURCE_LINK_BASE + 2).contains(&id) => {
                let url = WallpaperSources::all[(id - ID_SOURCE_LINK_BASE) as usize].url;
                open_external_url(url);
            }
            id if (ID_SOCIAL_LINK_BASE..ID_SOCIAL_LINK_BASE + SocialLinks::all.len() as i32)
                .contains(&id) => {
                let url = SocialLinks::all[(id - ID_SOCIAL_LINK_BASE) as usize].url;
                open_external_url(url);
            }
            _ => {}
        }
    }

    fn apply_hotkey_scheme(&mut self, specs: [&str; 4]) {
        let b = &mut self.config.settings.behavior;
        b.hotkey_pause = specs[0].into();
        b.hotkey_mute = specs[1].into();
        b.hotkey_next = specs[2].into();
        b.hotkey_prev = specs[3].into();
        self.model.settings = self.config.settings.clone();
        self.push_settings_if_running();
    }

    fn add_pause_app_from_input(&mut self) {
        let raw = self.model.pause_app_input.trim().to_string();
        self.model.pause_app_input.clear();
        if let Some(norm) = normalize_pause_app_linux(&raw) {
            if !self.config.settings.behavior.pause_apps.contains(&norm) {
                self.config.settings.behavior.pause_apps.push(norm);
                self.model.settings = self.config.settings.clone();
                self.push_settings_if_running();
            }
        }
    }

    fn toggle_pause_app(&mut self, name: &str) {
        if let Some(pos) = self
            .config
            .settings
            .behavior
            .pause_apps
            .iter()
            .position(|p| p.strip_suffix(".exe").unwrap_or(p) == name)
        {
            self.config.settings.behavior.pause_apps.remove(pos);
        } else {
            self.config.settings.behavior.pause_apps.push(name.into());
        }
        self.model.settings = self.config.settings.clone();
        self.push_settings_if_running();
    }

    fn create_playlist(&mut self) {
        let name = self.model.new_playlist_name.trim().to_string();
        if name.is_empty() || self.playlists.len() >= 16 {
            return;
        }
        self.model.new_playlist_name.clear();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(1);
        self.playlists.push(Playlist {
            id: format!("pl-{nonce}"),
            name,
            items: Vec::new(),
            seconds: 0,
            shuffle: false,
            looped: true,
            rotation_mode: String::new(),
        });
        self.model.selected_playlist_idx = self.playlists.len() - 1;
        self.save_playlists();
        self.rebuild_playlist_view();
    }

    fn save_playlists(&self) {
        if let Ok(path) = paths::playlists_file() {
            let mut arr = Json::array();
            for p in &self.playlists {
                arr.push(p.json());
            }
            let _ = write_json(&path, &arr);
        }
    }

    fn set_monitor_mode(&mut self, mode: &str) {
        self.config.monitor_mode = mode.into();
        self.model.monitor_mode = mode.into();
        self.save_config();
        let cmd = Command {
            verb: "monitor-mode".into(),
            monitor_mode: mode.into(),
            ..Default::default()
        };
        let _ = self.worker_tx.send(WorkerTask::SendCommand {
            cmd: Box::new(cmd),
            ensure_runtime: false,
        });
    }

    fn set_fit(&mut self, fit: &str) {
        self.config.fit = fit.into();
        self.model.preview_fit = fit.into();
        self.save_config();
        let cmd = Command {
            verb: "fit".into(),
            fit: fit.into(),
            ..Default::default()
        };
        let _ = self.worker_tx.send(WorkerTask::SendCommand {
            cmd: Box::new(cmd),
            ensure_runtime: false,
        });
    }

    fn set_fps_cap(&mut self, cap: u32) {
        self.config.settings.fps_cap = cap;
        self.model.settings = self.config.settings.clone();
        self.push_settings_if_running();
    }

    fn update_slider_value(&mut self, slider_id: i32, mouse_x: f32, commit: bool) {
        let r = self.last_scene.rect(slider_id);
        if r.w <= 1.0 {
            return;
        }
        let frac = ((mouse_x - r.x) / r.w).clamp(0.0, 1.0);
        match slider_id {
            ID_SPEED_SLIDER => {
                let speed = 0.25 + frac * 1.75;
                self.config.settings.rate_milli = (speed * 1000.0).round() as i32;
            }
            ID_VOLUME_SLIDER => {
                self.config.settings.audio.volume = (frac * 100.0).round() as i32;
            }
            id if (ID_FILTER_BRIGHTNESS..=ID_FILTER_HUE).contains(&id) => {
                let idx = (id - ID_FILTER_BRIGHTNESS) as usize;
                self.config.settings.visual.values[idx] = (frac * 200.0 - 100.0).round() as i32;
            }
            ID_FILTER_SHARPNESS => {
                self.config.settings.visual.values[4] = (frac * 100.0).round() as i32;
            }
            _ => return,
        }
        self.model.settings = self.config.settings.clone();
        self.dirty = true;
        if commit {
            self.push_settings_if_running();
        }
    }

    fn push_settings_if_running(&self) {
        self.save_config();
        let cmd = Command {
            verb: "settings".into(),
            settings: self.config.settings.clone(),
            ..Default::default()
        };
        let _ = self.worker_tx.send(WorkerTask::SendCommand {
            cmd: Box::new(cmd),
            ensure_runtime: false,
        });
    }

    fn apply_selected_wallpaper(&mut self) {
        let Some(lib_idx) = self.selected_library_storage_index() else {
            self.model.error_banner = "Select a wallpaper first".into();
            return;
        };
        let item = &self.library.entries[lib_idx];
        let raw_path = item.str_field("path").unwrap_or("").to_string();
        let prepared = item.str_field("prepared_path").unwrap_or("").to_string();
        let effective_path = if !prepared.is_empty() && Path::new(&prepared).is_file() {
            prepared
        } else {
            raw_path.clone()
        };
        if !Path::new(&effective_path).is_file() {
            self.model.error_banner = "Wallpaper file not found on disk".into();
            return;
        }
        let kind = infer_media_kind(&effective_path);
        let poster = item
            .str_field("poster")
            .filter(|s| !s.is_empty())
            .unwrap_or(&effective_path)
            .to_string();

        self.config.kind = kind.into();
        self.config.path = effective_path.clone();
        self.config.poster = poster.clone();
        self.config.active = true;
        self.save_config();

        let cmd = Command {
            verb: match kind {
                "video" => "set-video",
                "gif" => "set-gif",
                _ => "set-image",
            }
            .into(),
            path: effective_path,
            poster,
            fit: self.config.fit.clone(),
            monitor_mode: self.config.monitor_mode.clone(),
            output: if self.model.target_monitor == "Primary" {
                "primary".into()
            } else {
                self.model.target_monitor.clone()
            },
            settings: self.config.settings.clone(),
            ..Default::default()
        };
        self.model.error_banner.clear();
        self.model.status_line = "Applying wallpaper...".into();
        let _ = self.worker_tx.send(WorkerTask::SendCommand {
            cmd: Box::new(cmd),
            ensure_runtime: true,
        });
    }

    fn selected_library_storage_index(&self) -> Option<usize> {
        self.filtered_indices
            .get(self.model.selected_library_idx)
            .copied()
    }

    fn selected_media_path(&self) -> Option<String> {
        let idx = self.selected_library_storage_index()?;
        self.library.entries[idx]
            .str_field("path")
            .map(|s| s.to_string())
    }

    fn poster_for_path(&self, path: &str) -> String {
        if let Some(idx) = self.library.find(path) {
            if let Some(p) = self.library.entries[idx].str_field("poster") {
                if !p.is_empty() {
                    return p.to_string();
                }
            }
        }
        path.to_string()
    }

    fn rebuild_library_view(&mut self) {
        let q = self.model.search_query.trim().to_ascii_lowercase();

        let mut indices: Vec<usize> = self
            .library
            .entries
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| {
                let path = item.str_field("path").unwrap_or("");
                if self.model.filter_mode == 1 && !item.bool_field("favorite").unwrap_or(false) {
                    return None;
                }
                if self.model.filter_mode == 2 && item.get("recent").is_none() {
                    return None;
                }
                if !q.is_empty() && !path.to_ascii_lowercase().contains(&q) {
                    return None;
                }
                Some(idx)
            })
            .collect();

        match self.sort_mode {
            1 => indices.sort_by(|&a, &b| {
                let an = Path::new(self.library.entries[a].str_field("path").unwrap_or(""))
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                let bn = Path::new(self.library.entries[b].str_field("path").unwrap_or(""))
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                an.cmp(&bn)
            }),
            2 => indices.sort_by(|&a, &b| {
                let ac = self.library.entries[a]
                    .get("use_count")
                    .and_then(Json::as_f64)
                    .unwrap_or(0.0);
                let bc = self.library.entries[b]
                    .get("use_count")
                    .and_then(Json::as_f64)
                    .unwrap_or(0.0);
                bc.total_cmp(&ac)
            }),
            _ => indices.reverse(),
        }

        let mut rows = Vec::with_capacity(indices.len());
        let mut row_thumbs = Vec::with_capacity(indices.len());
        for &idx in &indices {
            let item = &self.library.entries[idx];
            let path = item.str_field("path").unwrap_or("").to_string();
            let poster = item
                .str_field("poster")
                .filter(|s| !s.is_empty())
                .unwrap_or(&path)
                .to_string();
            let name = Path::new(&path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());
            let w = item.get("width").and_then(Json::as_f64).unwrap_or(0.0) as u32;
            let h = item.get("height").and_then(Json::as_f64).unwrap_or(0.0) as u32;
            let fps = item.get("fps").and_then(Json::as_f64).unwrap_or(0.0).round() as u32;
            let meta = if w > 0 && h > 0 {
                if fps > 0 {
                    format!("{w}x{h} • {fps}fps")
                } else {
                    format!("{w}x{h}")
                }
            } else {
                infer_media_kind(&path).to_string()
            };
            row_thumbs.push(poster);
            rows.push(LibraryRowView {
                name,
                meta,
                favorite: item.bool_field("favorite").unwrap_or(false),
                pinned: item.bool_field("pinned").unwrap_or(false),
                incompatible: item.str_field("compatibility") == Some("warning"),
                thumb: None,
            });
        }
        for (row, poster_path) in rows.iter_mut().zip(row_thumbs) {
            row.thumb = self.load_cached_image(&poster_path);
        }
        self.filtered_indices = indices;
        self.model.library_rows = rows;
        if !self.model.library_rows.is_empty() {
            self.model.selected_library_idx = self
                .model
                .selected_library_idx
                .min(self.model.library_rows.len() - 1);
        } else {
            self.model.selected_library_idx = 0;
        }
    }

    fn sync_selection_preview(&mut self) {
        let Some(idx) = self.selected_library_storage_index() else {
            self.model.preview = None;
            self.model.filename.clear();
            self.model.info_line = "No media selected".into();
            self.model.compatibility.clear();
            return;
        };
        let item = &self.library.entries[idx];
        let path = item.str_field("path").unwrap_or("").to_string();
        let poster = item
            .str_field("poster")
            .filter(|s| !s.is_empty())
            .unwrap_or(&path)
            .to_string();
        let filename = Path::new(&path)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or(path);
        let w = item.get("width").and_then(Json::as_f64).unwrap_or(0.0) as u32;
        let h = item.get("height").and_then(Json::as_f64).unwrap_or(0.0) as u32;
        let fps = item.get("fps").and_then(Json::as_f64).unwrap_or(0.0);
        let bytes = item.get("bytes").and_then(Json::as_f64).unwrap_or(0.0);
        let mb = bytes / (1024.0 * 1024.0);
        let codec = item.str_field("codec").unwrap_or("").to_string();
        let info_line = if w > 0 && h > 0 {
            format!("{w}x{h} • {fps:.1} fps • {mb:.1} MB • {codec}")
        } else {
            format!("{mb:.1} MB")
        };
        let compatibility = item
            .str_field("compatibility")
            .unwrap_or("Ready")
            .to_string();
        self.model.filename = filename;
        self.model.info_line = info_line;
        self.model.compatibility = compatibility;
        self.model.preview = self.load_cached_image(&poster);
    }

    fn rebuild_playlist_view(&mut self) {
        self.model.playlists = self
            .playlists
            .iter()
            .map(|p| PlaylistRowView {
                name: p.name.clone(),
                count: p.items.len(),
                seconds: p.seconds,
            })
            .collect();
        if !self.playlists.is_empty() {
            self.model.selected_playlist_idx = self
                .model
                .selected_playlist_idx
                .min(self.playlists.len() - 1);
            let pl = &self.playlists[self.model.selected_playlist_idx];
            self.model.pl_loop = pl.looped;
            self.model.pl_shuffle = pl.shuffle;
            self.model.pl_seconds = pl.seconds;
            self.model.pl_items = pl.items.clone();
        } else {
            self.model.selected_playlist_idx = 0;
            self.model.pl_items.clear();
        }
    }

    fn load_cached_image(&mut self, path: &str) -> Option<Arc<StillImage>> {
        if path.is_empty() {
            return None;
        }
        if let Some(found) = self.thumb_cache.get(path) {
            return Some(found.clone());
        }
        let img = StillImage::load_file(Path::new(path)).map(Arc::new)?;
        self.thumb_cache.insert(path.to_string(), img.clone());
        Some(img)
    }

    fn save_config(&self) {
        if let Ok(path) = paths::config_file() {
            let _ = write_json(&path, &self.config.json());
        }
    }

    fn apply_status_json(&mut self, doc: &Json) {
        let state = doc.str_field("state").unwrap_or("not-running");
        let running = state != "not-running" && state != "stopped" && state != "restored";
        self.model.running = running;
        self.model.playing = doc.bool_field("playing").unwrap_or(false);
        self.model.paused = doc.bool_field("paused").unwrap_or(false);

        let self_kb = telemetry::sample_process(None).vm_rss_bytes / 1024;
        let rt_kb = doc
            .get("telemetry")
            .and_then(|t| t.get("working_set_bytes"))
            .and_then(Json::as_f64)
            .unwrap_or(0.0) as u64
            / 1024;
        self.model.telemetry_ram_mb = Some(((self_kb + rt_kb) / 1024).max(1));

        let backend = doc.str_field("backend").unwrap_or("linux");
        self.model.status_line = if !running {
            "Ready • Click Apply to start wallpaper".into()
        } else if self.model.paused {
            format!("Paused ({backend})")
        } else if self.model.playing {
            format!("Playing ({backend})")
        } else {
            format!("Active ({backend})")
        };

        if let Some(outs) = doc.get("outputs").and_then(Json::as_array) {
            let mut names = vec!["Primary".into()];
            for o in outs {
                if let Some(m) = o.str_field("monitor") {
                    if !names.iter().any(|x| x == m) {
                        names.push(m.to_string());
                    }
                }
            }
            if !names.is_empty() {
                self.monitor_names = names;
            }
        }
    }
}

fn initial_plasma_summary() -> String {
    let ver = std::env::var("KDE_SESSION_VERSION").unwrap_or_default();
    let sess = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "desktop".into());
    if let Ok(v) = ver.trim().parse::<u8>() {
        format!("Plasma {v} • {sess}")
    } else {
        format!("KDE Plasma • {sess}")
    }
}

fn is_slider_id(id: i32) -> bool {
    id == ID_SPEED_SLIDER
        || id == ID_VOLUME_SLIDER
        || (ID_FILTER_BRIGHTNESS..=ID_FILTER_SHARPNESS).contains(&id)
}

fn worker_loop(rx: Receiver<WorkerTask>, tx: Sender<WorkerEvent>) {
    let info = plasma::detect_plasma_version();
    let _ = tx.send(WorkerEvent::PlasmaInfo(info));

    while let Ok(task) = rx.recv() {
        match task {
            WorkerTask::QueryStatus => {
                if ipc::socket_present() {
                    if let Ok(st) = ipc::query_status() {
                        let _ = tx.send(WorkerEvent::Status(st));
                    }
                } else {
                    let mut st = Json::object();
                    st.set("state", "not-running");
                    let _ = tx.send(WorkerEvent::Status(st));
                }
            }
            WorkerTask::SendCommand {
                cmd,
                ensure_runtime,
            } => {
                if !ipc::socket_present() && ensure_runtime {
                    if let Err(err) = ensure_runtime_started(&cmd) {
                        let _ = tx.send(WorkerEvent::Error(err));
                        continue;
                    }
                }
                if ipc::socket_present() {
                    match ipc::send_command(&cmd) {
                        Ok(st) => {
                            let _ = tx.send(WorkerEvent::Status(st));
                        }
                        Err(e) => {
                            let _ = tx.send(WorkerEvent::Error(e.message().to_string()));
                        }
                    }
                }
            }
            WorkerTask::ImportFiles(files) => {
                let mut imported = Vec::new();
                for path in files {
                    let poster_name = format!(
                        "{}.png",
                        path.file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                    );
                    if let Ok(poster_dir) = paths::poster_dir() {
                        let poster_out = poster_dir.join(poster_name);
                        if let Ok(meta) = media_jobs::make_preview(&path, &poster_out) {
                            imported.push(meta);
                        }
                    }
                }
                if !imported.is_empty() {
                    let _ = tx.send(WorkerEvent::Imported(imported));
                }
            }
            WorkerTask::OptimizeItem(src) => {
                let outs = topology::inspect_outputs();
                let (mw, mh, refresh) = outs
                    .first()
                    .map(|o| {
                        let w = (o.bounds.right - o.bounds.left).max(1920) as u32;
                        let h = (o.bounds.bottom - o.bounds.top).max(1080) as u32;
                        let hz = if o.refresh_denominator > 0 {
                            f64::from(o.refresh_numerator) / f64::from(o.refresh_denominator)
                        } else {
                            60.0
                        };
                        (w, h, hz)
                    })
                    .unwrap_or((1920, 1080, 60.0));
                if let Ok(prep_dir) = paths::prepared_dir() {
                    let out = prep_dir.join(format!(
                        "{}-opt.mp4",
                        src.file_stem().unwrap_or_default().to_string_lossy()
                    ));
                    let cancel = AtomicBool::new(false);
                    match media_jobs::optimization_plan(
                        &src,
                        mw,
                        mh,
                        "balanced",
                        0,
                        refresh,
                        "fill",
                        "",
                        outs.len().max(1) as u32,
                    )
                    .and_then(|plan| {
                        media_jobs::optimize_copy(&src, &out, &plan, |_| {}, &cancel)
                    }) {
                        Ok(_) => {
                            let _ = tx.send(WorkerEvent::Optimized {
                                original: src.to_string_lossy().to_string(),
                                prepared: out.to_string_lossy().to_string(),
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(WorkerEvent::Error(e.message().to_string()));
                        }
                    }
                }
            }
            WorkerTask::ReattachPlasma => {
                let outs = topology::inspect_outputs();
                let names: Vec<String> = outs.into_iter().map(|o| o.monitor).collect();
                if let Ok(state_path) = paths::state_file() {
                    let _ = plasma::snapshot_original_wallpapers_if_needed();
                    if let Err(e) = plasma::activate_plasma_wallpaper(&names, &state_path) {
                        let _ = tx.send(WorkerEvent::Error(e.message().to_string()));
                    }
                }
            }
            WorkerTask::RestoreDesktop => {
                if ipc::socket_present() {
                    let _ = ipc::send_command(&Command {
                        verb: "restore".into(),
                        ..Default::default()
                    });
                } else {
                    let _ = plasma::restore_original_wallpapers();
                }
                let _ = tx.send(WorkerEvent::Status(Json::object()));
            }
            WorkerTask::BrowseForAutoSwitch { is_day } => {
                if let Some(chosen) = pick_media_files_dialog(false).into_iter().next() {
                    let poster = paths::poster_dir()
                        .ok()
                        .map(|d| {
                            d.join(format!(
                                "{}-auto.png",
                                chosen.file_stem().unwrap_or_default().to_string_lossy()
                            ))
                        })
                        .filter(|out| media_jobs::make_preview(&chosen, out).is_ok())
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|| chosen.to_string_lossy().to_string());
                    let _ = tx.send(WorkerEvent::AutoSwitchChosen {
                        is_day,
                        path: chosen.to_string_lossy().to_string(),
                        poster,
                    });
                }
            }
        }
    }
}

fn ensure_runtime_started(_initial_cmd: &Command) -> std::result::Result<(), String> {
    let rt = paths::find_sibling_binary("litewallpaper-runtime")
        .ok_or_else(|| "litewallpaper-runtime binary not found".to_string())?;
    ProcessCommand::new(rt)
        .arg("--start")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn runtime: {e}"))?;

    for _ in 0..40 {
        if ipc::socket_present() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err("Timed out waiting for litewallpaper-runtime IPC socket".into())
}

fn pick_media_files_dialog(multiple: bool) -> Vec<PathBuf> {
    let filter = "Media Files (*.mp4 *.webm *.mkv *.mov *.gif *.png *.jpg *.jpeg *.webp)";
    let mut kd = ProcessCommand::new("kdialog");
    if multiple {
        kd.arg("--multiple").arg("--separate-output");
    }
    kd.arg("--getopenfilename").arg(".").arg(filter);
    if let Ok(out) = kd.output() {
        if out.status.success() {
            return String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect();
        }
    }
    let mut zen = ProcessCommand::new("zenity");
    zen.arg("--file-selection");
    if multiple {
        zen.arg("--multiple").arg("--separator=\n");
    }
    if let Ok(out) = zen.output() {
        if out.status.success() {
            return String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect();
        }
    }
    Vec::new()
}

fn open_path_with_xdg(target: &Path) {
    let _ = ProcessCommand::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn open_external_url(url: &str) {
    if safe_link(url) {
        let _ = ProcessCommand::new("xdg-open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}
