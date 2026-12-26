use crate::playlists;
use litewall_core::build;
use litewall_core::config::{infer_media_kind, Command, Config, OutputAssignment};
use litewall_core::coverage::Rect;
use litewall_core::output_topology::OutputMapping;
use litewall_core::playlist::{Playlist, PlaylistCursor, Rng};
use litewall_core::policy::{LOCKED, PAUSED, SUSPENDING};
use litewall_core::settings::{evaluate_auto_switch, BehaviorSettings};
use litewall_core::{Error, Json, Result};
use litewall_linux::audio_monitor;
use litewall_linux::hotkeys::{GlobalHotkeys, HotkeyAction};
use litewall_linux::ipc::{respond_on_stream, UnixIpcServer};
use litewall_linux::kwin::{self, KWinWatcherService, WindowStateReport};
use litewall_linux::paths;
use litewall_linux::plasma::{self, PlasmaInfo};
use litewall_linux::system_events::{self, SystemEvent};
use litewall_linux::telemetry;
use litewall_linux::topology;
use litewall_linux::tray::{LinuxTray, TrayAction, TrayState};
use litewall_linux::fileio;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static STOP_SIGNALED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_sig(_sig: libc::c_int) {
    STOP_SIGNALED.store(true, Ordering::Release);
}

pub fn install_signal_handlers() {
    unsafe {
        libc::signal(libc::SIGINT, handle_sig as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, handle_sig as *const () as libc::sighandler_t);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpanCrop {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Default for SpanCrop {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct OutputRuntimeState {
    pub mapping: OutputMapping,
    pub assignment: OutputAssignment,
    pub kind: String,
    pub paused: bool,
    pub released: bool,
    pub muted: bool,
    pub speed_milli: i32,
    pub paused_mask: u32,
    pub covered_pause: bool,
    pub app_rule: bool,
    pub span: SpanCrop,
}

pub struct Controller {
    started_at: Instant,
    startup_ms: f64,
    config: Config,
    outputs: Vec<OutputMapping>,
    output_states: Vec<OutputRuntimeState>,
    plasma_info: PlasmaInfo,
    plasma_attached: bool,
    player_child: Option<Child>,
    own_pids: Arc<Mutex<Vec<u32>>>,
    stop_flag: Arc<AtomicBool>,

    user_paused: bool,
    screen_locked: bool,
    sleeping: bool,
    on_battery: bool,
    power_saver: bool,
    other_audio_active: bool,
    system_is_light: bool,
    last_auto_switch_slot: Option<(String, bool)>,

    window_reports: BTreeMap<String, WindowStateReport>,
    last_dbus_report: Option<Instant>,
    last_written_state_json: String,
    last_config_save_json: String,
    last_status_save: Instant,
    run_for: Option<u32>,
    last_hour_checked: u8,
    last_x11_poll: Instant,

    playlists: Vec<Playlist>,
    active_playlist_id: String,
    cursor: PlaylistCursor,
    rng: Rng,
    last_playlist_rotate: Instant,

    monitors_started: bool,
    tray: Option<LinuxTray>,
    tray_rx: Option<Receiver<TrayAction>>,
    tray_tx: Option<Sender<TrayAction>>,
    hotkeys: GlobalHotkeys,
    hotkey_tx: Sender<HotkeyAction>,
    hotkey_rx: Receiver<HotkeyAction>,
    kwin_watcher: Option<KWinWatcherService>,
    kwin_tx: Sender<WindowStateReport>,
    kwin_rx: Receiver<WindowStateReport>,
    sys_tx: Sender<SystemEvent>,
    sys_rx: Receiver<SystemEvent>,
    audio_tx: Sender<bool>,
    audio_rx: Receiver<bool>,
}

impl Controller {
    pub fn create() -> Result<Self> {
        install_signal_handlers();
        let started_at = Instant::now();
        let outputs = probe_outputs_with_fallback();
        let config = Config::default();

        let (hotkey_tx, hotkey_rx) = mpsc::channel();
        let (kwin_tx, kwin_rx) = mpsc::channel();
        let (sys_tx, sys_rx) = mpsc::channel();
        let (audio_tx, audio_rx) = mpsc::channel();
        let (tray_tx, tray_rx) = mpsc::channel();

        let playlists = playlists::load_playlists().unwrap_or_default();

        Ok(Self {
            started_at,
            startup_ms: 0.0,
            config,
            outputs,
            output_states: Vec::new(),
            plasma_info: PlasmaInfo {
                major_version: 0,
                session_type: std::env::var("XDG_SESSION_TYPE")
                    .unwrap_or_else(|_| "unknown".into())
                    .to_ascii_lowercase(),
                dbus_available: false,
                plugin_installed: false,
            },
            plasma_attached: false,
            player_child: None,
            own_pids: Arc::new(Mutex::new(vec![std::process::id()])),
            stop_flag: Arc::new(AtomicBool::new(false)),
            user_paused: false,
            screen_locked: false,
            sleeping: false,
            on_battery: false,
            power_saver: false,
            other_audio_active: false,
            system_is_light: true,
            last_auto_switch_slot: None,
            window_reports: BTreeMap::new(),
            last_dbus_report: None,
            last_written_state_json: String::new(),
            last_config_save_json: String::new(),
            last_status_save: Instant::now(),
            run_for: None,
            last_hour_checked: local_hour_now(),
            last_x11_poll: Instant::now(),
            playlists,
            active_playlist_id: String::new(),
            cursor: PlaylistCursor::default(),
            rng: Rng::from_entropy(),
            last_playlist_rotate: Instant::now(),
            monitors_started: false,
            tray: None,
            tray_rx: Some(tray_rx),
            tray_tx: Some(tray_tx),
            hotkeys: GlobalHotkeys::new(),
            hotkey_tx,
            hotkey_rx,
            kwin_watcher: None,
            kwin_tx,
            kwin_rx,
            sys_tx,
            sys_rx,
            audio_tx,
            audio_rx,
        })
    }

    pub fn execute(&mut self, command: Command, restored: Option<&Config>) -> Json {
        if command.run_for > 0 {
            self.run_for = Some(command.run_for);
        }

        let res: Result<Json> = (|| -> Result<Json> {
            match command.verb.as_str() {
            "start" | "autostart" => {
                let mut cfg = restored.cloned().unwrap_or_else(|| self.config.clone());
                normalize_config_assignments(&mut cfg, &self.outputs);
                self.system_is_light = system_events::system_uses_light_theme();
                self.screen_locked = system_events::query_screen_locked();
                let (bat, sav) = system_events::query_initial_power();
                self.on_battery = bat;
                self.power_saver = sav;
                self.apply_auto_switch_if_transition(&mut cfg, true);
                self.config = cfg;
                if self.config.active && self.config.kind != "none" {
                    self.activate_current_config()?;
                } else {
                    self.write_runtime_and_boot_state()?;
                }
                self.save_config_if_changed();
                Ok(self.build_status_json("started"))
            }
            "set-video" | "set-image" | "set-gif" => {
                let (resolved_path, resolved_poster) = resolve_existing_media(
                    &command.path,
                    &command.poster,
                    command.verb == "set-video",
                )?;
                let mut cfg = self.config.clone();
                cfg.kind = match command.verb.as_str() {
                    "set-video" => "video".into(),
                    "set-gif" => "gif".into(),
                    _ => "image".into(),
                };
                cfg.path = resolved_path;
                cfg.poster = resolved_poster;
                cfg.fit = command.fit.clone();
                if !command.monitor_mode.is_empty() {
                    cfg.monitor_mode = command.monitor_mode.clone();
                }
                if !command.output.is_empty() {
                    cfg.output = command.output.clone();
                }
                cfg.settings = command.settings.clone();
                cfg.active = true;
                let target_mon = if !command.output.is_empty() {
                    resolve_monitor_name(&command.output, &self.outputs)
                } else {
                    primary_monitor_name(&self.outputs)
                };
                let new_assign = OutputAssignment {
                    monitor: target_mon,
                    path: cfg.path.clone(),
                    poster: cfg.poster.clone(),
                    fit: cfg.fit.clone(),
                    rotation: cfg.rotation,
                    playlist: command.playlist.clone(),
                    identity: command.identity.clone(),
                    settings: cfg.settings.clone(),
                    playlist_index: 0,
                };
                upsert_assignment(&mut cfg, new_assign);
                normalize_config_assignments(&mut cfg, &self.outputs);
                self.sync_auto_switch_slot_without_override(&cfg.settings.behavior);
                self.user_paused = false;
                self.config = cfg;
                if !command.playlist.is_empty() {
                    self.select_playlist(&command.playlist);
                }
                self.activate_current_config()?;
                self.save_config_if_changed();
                Ok(self.build_status_json("playing"))
            }
            "assign" => {
                if command.assignments.is_empty() {
                    return Err(Error::new("Choose at least one display assignment"));
                }
                let mut validated = Vec::with_capacity(command.assignments.len());
                for mut assign in command.assignments.clone() {
                    let is_video = infer_media_kind(&assign.path) == "video";
                    let (rp, rpost) = resolve_existing_media(
                        &assign.path,
                        &assign.poster,
                        is_video && !assign.poster.is_empty(),
                    )?;
                    assign.path = rp;
                    assign.poster = rpost;
                    validated.push(assign);
                }
                let mut cfg = self.config.clone();
                cfg.assignments = validated;
                normalize_config_assignments(&mut cfg, &self.outputs);
                if !command.monitor_mode.is_empty() {
                    cfg.monitor_mode = command.monitor_mode.clone();
                }
                if let Some(first) = cfg.assignments.first() {
                    cfg.path = first.path.clone();
                    cfg.poster = first.poster.clone();
                    cfg.fit = first.fit.clone();
                    cfg.kind = infer_media_kind(&first.path).to_string();
                    cfg.settings = first.settings.clone();
                    cfg.active = true;
                }
                self.sync_auto_switch_slot_without_override(&cfg.settings.behavior);
                self.user_paused = false;
                self.config = cfg;
                self.activate_current_config()?;
                self.save_config_if_changed();
                Ok(self.build_status_json("assigned"))
            }
            "fit" => {
                self.config.fit = command.fit.clone();
                for a in &mut self.config.assignments {
                    a.fit = command.fit.clone();
                }
                self.recompute_and_publish()?;
                self.save_config_if_changed();
                Ok(self.build_status_json("fit-updated"))
            }
            "monitor-mode" => {
                self.config.monitor_mode = command.monitor_mode.clone();
                self.recompute_and_publish()?;
                self.save_config_if_changed();
                Ok(self.build_status_json("monitor-mode-updated"))
            }
            "settings" => {
                let prev_auto = self.config.settings.behavior.auto_switch_mode.clone();
                let prev_day = self.config.settings.behavior.day_path.clone();
                let prev_night = self.config.settings.behavior.night_path.clone();
                let prev_dh = self.config.settings.behavior.day_hour;
                let prev_nh = self.config.settings.behavior.night_hour;
                let auto_changed = prev_auto != command.settings.behavior.auto_switch_mode
                    || prev_day != command.settings.behavior.day_path
                    || prev_night != command.settings.behavior.night_path
                    || prev_dh != command.settings.behavior.day_hour
                    || prev_nh != command.settings.behavior.night_hour;

                self.config.settings = command.settings.clone();
                for a in &mut self.config.assignments {
                    a.settings = command.settings.clone();
                }
                if auto_changed {
                    let mut cfg = self.config.clone();
                    if self.apply_auto_switch_if_transition(&mut cfg, true) {
                        self.config = cfg;
                    }
                }
                if self.monitors_started {
                    let specs = hotkey_specs_array(&self.config.settings.behavior);
                    let ref_specs = [
                        specs[0].as_str(),
                        specs[1].as_str(),
                        specs[2].as_str(),
                        specs[3].as_str(),
                    ];
                    self.hotkeys.sync(
                        self.config.settings.behavior.hotkeys,
                        ref_specs,
                        Some(&self.hotkey_tx),
                    );
                }
                self.recompute_and_publish()?;
                self.save_config_if_changed();
                Ok(self.build_status_json("settings-updated"))
            }
            "pause" => {
                self.user_paused = true;
                self.recompute_and_publish()?;
                Ok(self.build_status_json("paused"))
            }
            "resume" => {
                self.user_paused = false;
                self.recompute_and_publish()?;
                Ok(self.build_status_json("playing"))
            }
            "playlist" => {
                self.playlists = playlists::load_playlists().unwrap_or_default();
                self.select_playlist(&command.playlist);
                let next_item = self
                    .playlists
                    .iter()
                    .find(|p| p.id == command.playlist)
                    .and_then(|p| p.items.first().cloned());
                if let Some(item_path) = next_item {
                    self.switch_to_media_path(&item_path)?;
                }
                Ok(self.build_status_json("playlist-updated"))
            }
            "next" => {
                self.advance_playlist(1)?;
                Ok(self.build_status_json("next"))
            }
            "previous" => {
                self.advance_playlist(-1)?;
                Ok(self.build_status_json("previous"))
            }
            "hotkey" => {
                match command.direction {
                    0 => {
                        self.user_paused = !self.user_paused;
                        self.recompute_and_publish()?;
                    }
                    dir => {
                        let _ = self.advance_playlist(dir);
                    }
                }
                Ok(self.build_status_json("hotkey-handled"))
            }
            "stop" => {
                self.config.active = false;
                self.stop_player_child();
                self.write_runtime_and_boot_state()?;
                self.save_config_if_changed();
                STOP_SIGNALED.store(true, Ordering::Release);
                Ok(self.build_status_json("stopped"))
            }
            "restore" => {
                self.config.active = false;
                self.stop_player_child();
                self.write_runtime_and_boot_state()?;
                self.save_config_if_changed();
                let restore_json = plasma::restore_original_wallpapers().unwrap_or_else(|_| Json::object());
                STOP_SIGNALED.store(true, Ordering::Release);
                let mut reply = self.build_status_json("restored");
                reply.set("static_restore", restore_json);
                Ok(reply)
            }
            "status" | "diagnostics" => Ok(self.build_status_json(if self.config.active {
                if self.user_paused {
                    "paused"
                } else {
                    "playing"
                }
            } else {
                "idle"
            })),
            _ => Err(Error::new("unsupported command")),
            }
        })();

        if self.startup_ms == 0.0 {
            self.startup_ms =
                ((self.started_at.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0).max(0.1);
        }
        match res {
            Ok(mut ok) => {
                ok.set("ok", true).set("startup_ms", self.startup_ms);
                ok
            }
            Err(err) => {
                let mut fail = Json::object();
                fail.set("ok", false)
                    .set("error", err.message())
                    .set("startup_ms", self.startup_ms);
                fail
            }
        }
    }

    pub fn run(&mut self, ipc: &mut UnixIpcServer) -> Result<i32> {
        if STOP_SIGNALED.load(Ordering::Acquire) {
            self.cleanup_on_exit();
            return Ok(0);
        }

        self.start_background_monitors();
        self.write_last_status();

        let loop_start = Instant::now();
        while !STOP_SIGNALED.load(Ordering::Acquire) {
            if let Some(secs) = self.run_for {
                if loop_start.elapsed() >= Duration::from_secs(u64::from(secs)) {
                    break;
                }
            }

            let mut dirty = false;

            while let Some((stream, parsed)) = ipc.try_accept() {
                let reply = match parsed {
                    Ok(cmd) => self.execute(cmd, None),
                    Err(e) => {
                        let mut err = Json::object();
                        err.set("ok", false).set("error", e.message());
                        err
                    }
                };
                respond_on_stream(stream, reply);
                dirty = true;
            }

            while let Ok(action) = self.tray_rx_try_recv() {
                match action {
                    TrayAction::Open => spawn_detached_ui(),
                    TrayAction::PauseResume => {
                        self.user_paused = !self.user_paused;
                        dirty = true;
                    }
                    TrayAction::MuteToggle => {
                        self.config.settings.audio.muted = !self.config.settings.audio.muted;
                        for a in &mut self.config.assignments {
                            a.settings.audio.muted = self.config.settings.audio.muted;
                        }
                        self.save_config_if_changed();
                        dirty = true;
                    }
                    TrayAction::Next => {
                        let _ = self.advance_playlist(1);
                        dirty = true;
                    }
                    TrayAction::Previous => {
                        let _ = self.advance_playlist(-1);
                        dirty = true;
                    }
                    TrayAction::RestoreExit => {
                        let _ = self.execute(
                            Command {
                                verb: "restore".into(),
                                ..Default::default()
                            },
                            None,
                        );
                        break;
                    }
                }
            }

            while let Ok(hk) = self.hotkey_rx.try_recv() {
                match hk {
                    HotkeyAction::PauseResume => {
                        self.user_paused = !self.user_paused;
                        dirty = true;
                    }
                    HotkeyAction::MuteToggle => {
                        self.config.settings.audio.muted = !self.config.settings.audio.muted;
                        for a in &mut self.config.assignments {
                            a.settings.audio.muted = self.config.settings.audio.muted;
                        }
                        self.save_config_if_changed();
                        dirty = true;
                    }
                    HotkeyAction::NextWallpaper => {
                        let _ = self.advance_playlist(1);
                        dirty = true;
                    }
                    HotkeyAction::PrevWallpaper => {
                        let _ = self.advance_playlist(-1);
                        dirty = true;
                    }
                }
            }

            while let Ok(report) = self.kwin_rx.try_recv() {
                self.last_dbus_report = Some(Instant::now());
                if self.window_reports.get(&report.screen) != Some(&report) {
                    self.window_reports.insert(report.screen.clone(), report);
                    dirty = true;
                }
            }

            while let Ok(ev) = self.sys_rx.try_recv() {
                match ev {
                    SystemEvent::PrepareForSleep(s) => {
                        self.sleeping = s;
                        dirty = true;
                    }
                    SystemEvent::ScreenLocked(l) => {
                        self.screen_locked = l;
                        dirty = true;
                    }
                    SystemEvent::OnBattery(b) => {
                        self.on_battery = b;
                        dirty = true;
                    }
                    SystemEvent::PowerSaverActive(p) => {
                        self.power_saver = p;
                        dirty = true;
                    }
                    SystemEvent::ColorSchemeLight(light) => {
                        self.system_is_light = light;
                        let mut cfg = self.config.clone();
                        if self.apply_auto_switch_if_transition(&mut cfg, false) {
                            self.config = cfg;
                            self.save_config_if_changed();
                        }
                        dirty = true;
                    }
                }
            }

            while let Ok(audio_active) = self.audio_rx.try_recv() {
                if self.other_audio_active != audio_active {
                    self.other_audio_active = audio_active;
                    dirty = true;
                }
            }

            // Auto-switch schedule hour transition check
            let current_hr = local_hour_now();
            if current_hr != self.last_hour_checked {
                self.last_hour_checked = current_hr;
                let mut cfg = self.config.clone();
                if self.apply_auto_switch_if_transition(&mut cfg, false) {
                    self.config = cfg;
                    self.save_config_if_changed();
                    dirty = true;
                }
            }

            // X11 fallback window occlusion check if KWin script isn't active and no recent D-Bus watcher report arrived
            if self.kwin_watcher.as_ref().is_none_or(|k| !k.script_active())
                && self
                    .last_dbus_report
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(10))
                && std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty())
                && self.last_x11_poll.elapsed() >= Duration::from_millis(1000)
            {
                self.last_x11_poll = Instant::now();
                let bounds = self
                    .outputs
                    .first()
                    .map(|o| o.bounds)
                    .unwrap_or_else(|| Rect::new(0, 0, 1920, 1080));
                if let Ok(rep) = kwin::observe_x11_windows(bounds) {
                    if self.window_reports.get(&rep.screen) != Some(&rep) {
                        self.window_reports.insert(rep.screen.clone(), rep);
                        dirty = true;
                    }
                }
            }

            // Playlist auto-rotation timer
            if self.config.active && !self.user_paused {
                if let Some(pl) = self.playlists.iter().find(|p| p.id == self.active_playlist_id) {
                    if pl.seconds >= 10
                        && self.last_playlist_rotate.elapsed()
                            >= Duration::from_secs(u64::from(pl.seconds))
                    {
                        let _ = self.advance_playlist(1);
                        self.last_playlist_rotate = Instant::now();
                        dirty = true;
                    }
                }
            }

            if dirty {
                let _ = self.recompute_and_publish();
                self.update_tray_state();
            }

            if self.last_status_save.elapsed() >= Duration::from_secs(10) {
                self.write_last_status();
                self.last_status_save = Instant::now();
            }

            let sleep_ms = if self.config.active && !self.user_paused {
                40
            } else {
                80
            };
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }

        self.cleanup_on_exit();
        Ok(0)
    }

    fn tray_rx_try_recv(&self) -> std::result::Result<TrayAction, mpsc::TryRecvError> {
        match &self.tray_rx {
            Some(rx) => rx.try_recv(),
            None => Err(mpsc::TryRecvError::Empty),
        }
    }

    fn start_background_monitors(&mut self) {
        if self.monitors_started {
            return;
        }
        self.monitors_started = true;

        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
            if let Some(tx) = self.tray_tx.take() {
                self.tray = Some(LinuxTray::start(tx));
            }
            let specs = hotkey_specs_array(&self.config.settings.behavior);
            let ref_specs = [
                specs[0].as_str(),
                specs[1].as_str(),
                specs[2].as_str(),
                specs[3].as_str(),
            ];
            self.hotkeys.sync(
                self.config.settings.behavior.hotkeys,
                ref_specs,
                Some(&self.hotkey_tx),
            );
            let watcher_script = locate_kwin_watcher_script();
            if let Ok(svc) = KWinWatcherService::start(
                self.kwin_tx.clone(),
                watcher_script.as_deref(),
            ) {
                self.kwin_watcher = Some(svc);
            }
            let _ = system_events::spawn_dbus_monitors(self.sys_tx.clone());
        }

        audio_monitor::spawn_audio_monitor(
            self.own_pids.clone(),
            self.stop_flag.clone(),
            self.audio_tx.clone(),
        );
        self.update_tray_state();
    }

    fn activate_current_config(&mut self) -> Result<()> {
        self.recompute_and_publish()?;
        self.attach_backend();
        Ok(())
    }

    fn attach_backend(&mut self) {
        if self.plasma_attached {
            return;
        }
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
            let info = plasma::detect_plasma_version();
            self.plasma_info = info.clone();
            if info.dbus_available && info.plugin_installed {
                let _ = plasma::snapshot_original_wallpapers_if_needed();
                let names: Vec<String> = self.outputs.iter().map(|o| o.monitor.clone()).collect();
                if let Ok(state_path) = paths::state_file() {
                    if plasma::activate_plasma_wallpaper(&names, &state_path).is_ok() {
                        self.plasma_attached = true;
                        return;
                    }
                }
            }
        }
        // Fallback: X11 desktop window player if DISPLAY is present and binary exists
        if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
            && self.player_child.is_none()
        {
            if let Some(player_bin) = paths::find_sibling_binary("litewallpaper-player") {
                if let Ok(child) = ProcessCommand::new(player_bin)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    let pid = child.id();
                    if let Ok(mut pids) = self.own_pids.lock() {
                        pids.push(pid);
                    }
                    self.player_child = Some(child);
                }
            }
        }
    }

    fn stop_player_child(&mut self) {
        if let Some(mut child) = self.player_child.take() {
            let pid = child.id();
            let _ = child.kill();
            let _ = child.wait();
            if let Ok(mut pids) = self.own_pids.lock() {
                pids.retain(|&p| p != pid);
            }
        }
    }

    fn recompute_and_publish(&mut self) -> Result<()> {
        let conserving = self.on_battery || self.power_saver;
        let effective = resolve_effective_outputs(&self.config, &self.outputs);
        let spans = compute_span_crops(&self.config.monitor_mode, &self.outputs);
        let global_mask = (if self.user_paused { PAUSED } else { 0 })
            | (if self.screen_locked { LOCKED } else { 0 })
            | (if self.sleeping { SUSPENDING } else { 0 });

        let mut next_states = Vec::with_capacity(effective.len());
        for (idx, (mapping, assign)) in effective.into_iter().enumerate() {
            let report = self
                .window_reports
                .get(&mapping.monitor)
                .or_else(|| self.window_reports.get("*"))
                .or_else(|| self.window_reports.get("__all__"))
                .or_else(|| {
                    (self.outputs.len() == 1)
                        .then(|| self.window_reports.values().next())
                        .flatten()
                })
                .cloned()
                .unwrap_or_default();
            let (dec, app_rule, covered_pause) =
                kwin::evaluate_screen_policy(&assign.settings.behavior, &report, conserving);
            let combined_mask = dec.local | global_mask;
            let released = !self.config.active
                || self.sleeping
                || self.screen_locked
                || ((dec.local & litewall_core::policy::FULLSCREEN) != 0
                    && assign.settings.behavior.fullscreen == "release");
            let power_pause = conserving && assign.settings.behavior.power == "pause";
            let paused = !self.config.active
                || released
                || self.user_paused
                || combined_mask != 0
                || covered_pause
                || app_rule
                || power_pause;
            let speed_milli = assign.settings.effective_rate(conserving);
            let muted = assign.settings.audio.muted
                || (assign.settings.audio.auto_mute_fullscreen && report.fullscreen)
                || (assign.settings.audio.auto_mute_other_audio && self.other_audio_active);
            let kind = infer_media_kind(&assign.path).to_string();
            let span = spans.get(idx).copied().unwrap_or_default();
            next_states.push(OutputRuntimeState {
                mapping,
                assignment: assign,
                kind,
                paused,
                released,
                muted,
                speed_milli,
                paused_mask: combined_mask,
                covered_pause,
                app_rule,
                span,
            });
        }
        self.output_states = next_states;
        self.write_runtime_and_boot_state()
    }

    fn write_runtime_and_boot_state(&mut self) -> Result<()> {
        let mut root = Json::object();
        let mut outs = Json::array();
        for st in &self.output_states {
            let mut o = Json::object();
            o.set("monitor", st.mapping.monitor.clone())
                .set("primary", st.mapping.primary)
                .set("kind", st.kind.clone())
                .set("path", st.assignment.path.clone())
                .set("poster", st.assignment.poster.clone())
                .set("fit", st.assignment.fit.clone())
                .set("paused", st.paused)
                .set("released", st.released)
                .set("speed", f64::from(st.speed_milli) / 1000.0)
                .set("fps_cap", f64::from(st.assignment.settings.fps_cap))
                .set("brightness", st.assignment.settings.visual.values[0])
                .set("contrast", st.assignment.settings.visual.values[1])
                .set("saturation", st.assignment.settings.visual.values[2])
                .set("hue", st.assignment.settings.visual.values[3])
                .set("sharpness", st.assignment.settings.visual.values[4])
                .set("muted", st.muted)
                .set("volume", st.assignment.settings.audio.volume);
            let mut sp = Json::object();
            sp.set("x", st.span.x)
                .set("y", st.span.y)
                .set("w", st.span.w)
                .set("h", st.span.h);
            o.set("span", sp);
            outs.push(o);
        }
        root.set("schema", 1)
            .set("active", self.config.active && !self.output_states.is_empty())
            .set("monitor_mode", self.config.monitor_mode.clone())
            .set("outputs", outs);

        let serialized = root.dump();
        if serialized == self.last_written_state_json {
            return Ok(());
        }
        self.last_written_state_json = serialized;
        fileio::write_json(&paths::state_file()?, &root)?;
        if self.config.active {
            let _ = fileio::write_json(&paths::boot_state_file()?, &root);
        } else {
            let _ = std::fs::remove_file(paths::boot_state_file()?);
        }
        Ok(())
    }

    fn save_config_if_changed(&mut self) {
        let json = self.config.json();
        let serialized = json.dump();
        if serialized == self.last_config_save_json {
            return;
        }
        self.last_config_save_json = serialized;
        if let Ok(path) = paths::config_file() {
            let _ = fileio::write_json(&path, &json);
        }
    }

    fn write_last_status(&self) {
        if let Ok(path) = paths::last_status_file() {
            let st = self.build_status_json(if self.config.active { "active" } else { "idle" });
            let _ = fileio::write_json(&path, &st);
        }
    }

    fn sync_auto_switch_slot_without_override(&mut self, behavior: &BehaviorSettings) {
        if let Some(is_day) =
            current_auto_switch_is_day(behavior, self.system_is_light, local_hour_now())
        {
            self.last_auto_switch_slot = Some((behavior.auto_switch_mode.clone(), is_day));
        } else {
            self.last_auto_switch_slot = None;
        }
    }

    fn apply_auto_switch_if_transition(&mut self, cfg: &mut Config, force: bool) -> bool {
        let Some(is_day) =
            current_auto_switch_is_day(&cfg.settings.behavior, self.system_is_light, local_hour_now())
        else {
            self.last_auto_switch_slot = None;
            return false;
        };
        let slot = (cfg.settings.behavior.auto_switch_mode.clone(), is_day);
        if !force && self.last_auto_switch_slot.as_ref() == Some(&slot) {
            return false;
        }
        let Some((path, poster)) =
            evaluate_auto_switch(&cfg.settings.behavior, self.system_is_light, local_hour_now())
        else {
            self.last_auto_switch_slot = Some(slot);
            return false;
        };
        let path_owned = path.to_string();
        let poster_owned = resolve_auto_poster(&path_owned, poster);
        if cfg.path == path_owned {
            self.last_auto_switch_slot = Some(slot);
            return false;
        }
        cfg.path = path_owned.clone();
        cfg.poster = poster_owned.clone();
        cfg.kind = infer_media_kind(&path_owned).to_string();
        cfg.active = true;
        if let Some(first) = cfg.assignments.first_mut() {
            first.path = path_owned;
            first.poster = poster_owned;
        } else {
            cfg.assignments.push(OutputAssignment {
                monitor: primary_monitor_name(&self.outputs),
                path: path_owned,
                poster: poster_owned,
                fit: cfg.fit.clone(),
                rotation: cfg.rotation,
                playlist: String::new(),
                identity: String::new(),
                settings: cfg.settings.clone(),
                playlist_index: 0,
            });
        }
        self.last_auto_switch_slot = Some(slot);
        true
    }

    fn select_playlist(&mut self, id: &str) {
        self.active_playlist_id = id.to_string();
        if let Some(pl) = self.playlists.iter().find(|p| p.id == id) {
            let selected = pl
                .items
                .iter()
                .position(|p| p == &self.config.path)
                .unwrap_or(0);
            self.cursor.reset(pl, selected, &mut self.rng);
            self.last_playlist_rotate = Instant::now();
        }
    }

    fn advance_playlist(&mut self, direction: i32) -> Result<()> {
        if self.active_playlist_id.is_empty() {
            return Ok(());
        }
        let Some(pl) = self
            .playlists
            .iter()
            .find(|p| p.id == self.active_playlist_id)
            .cloned()
        else {
            return Ok(());
        };
        if let Some(next_idx) = self.cursor.move_(&pl, direction) {
            if let Some(next_path) = pl.items.get(next_idx) {
                self.switch_to_media_path(next_path)?;
                self.last_playlist_rotate = Instant::now();
            }
        }
        Ok(())
    }

    fn switch_to_media_path(&mut self, path: &str) -> Result<()> {
        let p = Path::new(path);
        if !p.is_file() {
            return Err(Error::new("Playlist wallpaper file missing"));
        }
        let poster = lookup_library_poster(path).unwrap_or_else(|| path.to_string());
        self.config.path = path.to_string();
        self.config.poster = poster.clone();
        self.config.kind = infer_media_kind(path).to_string();
        self.config.active = true;
        for a in &mut self.config.assignments {
            a.path = path.to_string();
            a.poster = poster.clone();
        }
        if self.config.assignments.is_empty() {
            self.config.assignments.push(OutputAssignment {
                monitor: primary_monitor_name(&self.outputs),
                path: path.to_string(),
                poster,
                fit: self.config.fit.clone(),
                rotation: self.config.rotation,
                playlist: self.active_playlist_id.clone(),
                identity: String::new(),
                settings: self.config.settings.clone(),
                playlist_index: self.cursor.position(),
            });
        }
        self.recompute_and_publish()?;
        self.save_config_if_changed();
        Ok(())
    }

    fn update_tray_state(&self) {
        if let Some(tray) = &self.tray {
            let file = Path::new(&self.config.path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            tray.update(TrayState {
                paused: self.user_paused,
                muted: self.config.settings.audio.muted,
                has_playlist: !self.active_playlist_id.is_empty(),
                hotkeys_active: self.hotkeys.active_count(),
                subtitle: file,
            });
        }
    }

    fn backend_label(&self) -> &'static str {
        if self.plasma_attached {
            if self.plasma_info.session_type == "wayland" {
                "plasma-wayland"
            } else {
                "plasma-x11"
            }
        } else if self.player_child.is_some() {
            "x11-player"
        } else {
            "headless"
        }
    }

    fn build_status_json(&self, state: &str) -> Json {
        let sample = telemetry::sample_process(None);
        let sys_mem = telemetry::sample_system_memory();
        let mut tel = telemetry::process_sample_json(&sample);
        tel.set("mem_total_kb", (sys_mem.mem_total_bytes / 1024) as f64)
            .set("mem_available_kb", (sys_mem.mem_available_bytes / 1024) as f64)
            .set("memory_load_pct", f64::from(sys_mem.memory_load_pct()));

        let mut plasma_json = Json::object();
        plasma_json
            .set("major_version", f64::from(self.plasma_info.major_version))
            .set("session_type", self.plasma_info.session_type.clone())
            .set("dbus_available", self.plasma_info.dbus_available)
            .set("plugin_installed", self.plasma_info.plugin_installed)
            .set("attached", self.plasma_attached);

        let mut outs = Json::array();
        for st in &self.output_states {
            let mut o = Json::object();
            o.set("monitor", st.mapping.monitor.clone())
                .set("primary", st.mapping.primary)
                .set("kind", st.kind.clone())
                .set("path", st.assignment.path.clone())
                .set("poster", st.assignment.poster.clone())
                .set("fit", st.assignment.fit.clone())
                .set("dynamic", st.kind == "video" || st.kind == "gif")
                .set("ready", true)
                .set("presenting", !st.paused && !st.released)
                .set("policy_released", st.released)
                .set("covered_pause", st.covered_pause)
                .set("app_rule", st.app_rule)
                .set("paused_mask", f64::from(st.paused_mask))
                .set(
                    "power_reduced",
                    (self.on_battery || self.power_saver)
                        && st.assignment.settings.behavior.power == "reduce",
                )
                .set("muted", st.muted)
                .set("speed", f64::from(st.speed_milli) / 1000.0)
                .set("width", f64::from(st.mapping.bounds.right - st.mapping.bounds.left))
                .set("height", f64::from(st.mapping.bounds.bottom - st.mapping.bounds.top));
            outs.push(o);
        }

        let any_playing = self.output_states.iter().any(|s| !s.paused && !s.released);
        let mut root = Json::object();
        root.set("ok", true)
            .set("state", state)
            .set("version", build::VERSION)
            .set("build", build::metadata())
            .set("product", "Lite Wallpaper")
            .set("platform", "linux")
            .set("backend", self.backend_label())
            .set("plasma", plasma_json)
            .set("active", self.config.active)
            .set("playing", any_playing)
            .set("paused", self.user_paused || (!any_playing && self.config.active))
            .set("user_paused", self.user_paused)
            .set("conserving", self.on_battery || self.power_saver)
            .set("other_audio_active", self.other_audio_active)
            .set("system_is_light", self.system_is_light)
            .set("monitor_mode", self.config.monitor_mode.clone())
            .set("fit", self.config.fit.clone())
            .set("configuration", self.config.json())
            .set("outputs", outs)
            .set(
                "tray",
                self.tray
                    .as_ref()
                    .map(LinuxTray::json)
                    .unwrap_or_else(Json::object),
            )
            .set("hotkeys", self.hotkeys.json())
            .set(
                "kwin_watcher_active",
                self.kwin_watcher.as_ref().is_some_and(KWinWatcherService::script_active),
            )
            .set("telemetry", tel)
            .set("pid", f64::from(std::process::id()));
        root
    }

    fn cleanup_on_exit(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.hotkeys.unregister();
        self.stop_player_child();
        self.write_last_status();
    }
}

fn probe_outputs_with_fallback() -> Vec<OutputMapping> {
    let mut outs = topology::inspect_outputs();
    if outs.is_empty() {
        outs.push(OutputMapping {
            monitor: "HEADLESS-1".into(),
            stable_identity: "headless:0".into(),
            bounds: Rect::new(0, 0, 1920, 1080),
            dpi: 96,
            refresh_numerator: 60000,
            refresh_denominator: 1000,
            supported: true,
            primary: true,
            ..Default::default()
        });
    }
    outs
}

pub fn primary_monitor_name(outputs: &[OutputMapping]) -> String {
    outputs
        .iter()
        .find(|o| o.primary)
        .or_else(|| outputs.first())
        .map(|o| o.monitor.clone())
        .unwrap_or_else(|| "HEADLESS-1".into())
}

pub fn resolve_monitor_name(requested: &str, outputs: &[OutputMapping]) -> String {
    if requested.eq_ignore_ascii_case("primary") || requested.trim().is_empty() {
        return primary_monitor_name(outputs);
    }
    outputs
        .iter()
        .find(|o| o.monitor.eq_ignore_ascii_case(requested))
        .map(|o| o.monitor.clone())
        .unwrap_or_else(|| requested.to_string())
}

pub fn normalize_config_assignments(cfg: &mut Config, outputs: &[OutputMapping]) {
    let mut seen = Vec::<String>::new();
    let mut deduped = Vec::with_capacity(cfg.assignments.len());
    for mut item in std::mem::take(&mut cfg.assignments) {
        item.monitor = resolve_monitor_name(&item.monitor, outputs);
        let key = item.monitor.to_ascii_lowercase();
        if !seen.contains(&key) {
            seen.push(key);
            deduped.push(item);
        }
    }
    cfg.assignments = deduped;
}

fn upsert_assignment(cfg: &mut Config, next: OutputAssignment) {
    if let Some(existing) = cfg
        .assignments
        .iter_mut()
        .find(|a| a.monitor.eq_ignore_ascii_case(&next.monitor))
    {
        *existing = next;
    } else {
        cfg.assignments.push(next);
    }
}

pub fn compute_span_crops(mode: &str, outputs: &[OutputMapping]) -> Vec<SpanCrop> {
    if mode != "span" || outputs.len() <= 1 {
        return vec![SpanCrop::default(); outputs.len()];
    }
    let min_x = outputs.iter().map(|o| o.bounds.left).min().unwrap_or(0);
    let min_y = outputs.iter().map(|o| o.bounds.top).min().unwrap_or(0);
    let max_x = outputs.iter().map(|o| o.bounds.right).max().unwrap_or(1920);
    let max_y = outputs.iter().map(|o| o.bounds.bottom).max().unwrap_or(1080);
    let total_w = f64::from((max_x - min_x).max(1));
    let total_h = f64::from((max_y - min_y).max(1));

    outputs
        .iter()
        .map(|o| SpanCrop {
            x: (f64::from(o.bounds.left - min_x) / total_w).clamp(0.0, 1.0),
            y: (f64::from(o.bounds.top - min_y) / total_h).clamp(0.0, 1.0),
            w: (f64::from((o.bounds.right - o.bounds.left).max(1)) / total_w).clamp(0.01, 1.0),
            h: (f64::from((o.bounds.bottom - o.bounds.top).max(1)) / total_h).clamp(0.01, 1.0),
        })
        .collect()
}

fn resolve_effective_outputs(
    cfg: &Config,
    outputs: &[OutputMapping],
) -> Vec<(OutputMapping, OutputAssignment)> {
    let primary_name = primary_monitor_name(outputs);
    let fallback_assign = cfg
        .assignments
        .iter()
        .find(|a| a.monitor.eq_ignore_ascii_case(&primary_name))
        .or_else(|| cfg.assignments.first())
        .cloned()
        .unwrap_or_else(|| cfg.assignment(&primary_name));

    if matches!(cfg.monitor_mode.as_str(), "duplicate" | "span") {
        return outputs
            .iter()
            .map(|o| {
                let mut a = fallback_assign.clone();
                a.monitor = o.monitor.clone();
                (o.clone(), a)
            })
            .collect();
    }

    outputs
        .iter()
        .filter_map(|o| {
            if let Some(exact) = cfg
                .assignments
                .iter()
                .find(|a| a.monitor.eq_ignore_ascii_case(&o.monitor))
            {
                Some((o.clone(), exact.clone()))
            } else if !fallback_assign.path.is_empty() && (o.primary || outputs.len() == 1) {
                let mut a = fallback_assign.clone();
                a.monitor = o.monitor.clone();
                Some((o.clone(), a))
            } else {
                None
            }
        })
        .collect()
}

pub fn current_auto_switch_is_day(
    behavior: &BehaviorSettings,
    system_is_light: bool,
    local_hour: u8,
) -> Option<bool> {
    match behavior.auto_switch_mode.as_str() {
        "theme" => Some(system_is_light),
        "schedule" => {
            let hour = local_hour % 24;
            let day = behavior.day_hour.min(23);
            let night = behavior.night_hour.min(23);
            if day == night {
                Some(true)
            } else if day < night {
                Some(hour >= day && hour < night)
            } else {
                Some(hour >= day || hour < night)
            }
        }
        _ => None,
    }
}

fn resolve_auto_poster(path: &str, candidate: &str) -> String {
    if !candidate.is_empty() {
        return candidate.to_string();
    }
    if infer_media_kind(path) != "video" {
        return path.to_string();
    }
    lookup_library_poster(path).unwrap_or_default()
}

fn find_library_poster_in_json(lib: &Json, path: &str) -> Option<String> {
    let arr = lib
        .get("items")
        .and_then(Json::as_array)
        .or_else(|| lib.as_array())?;
    for item in arr {
        if item.str_field("path") == Some(path) {
            if let Some(p) = item.str_field("poster") {
                if !p.is_empty() {
                    return Some(p.to_string());
                }
            }
        }
    }
    None
}

fn lookup_library_poster(path: &str) -> Option<String> {
    let lib = playlists::read_library().ok()?;
    find_library_poster_in_json(&lib, path)
}

fn local_hour_now() -> u8 {
    unsafe {
        let mut t: libc::time_t = 0;
        libc::time(&mut t);
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&t, &mut tm);
        tm.tm_hour.clamp(0, 23) as u8
    }
}

fn hotkey_specs_array(b: &BehaviorSettings) -> [String; 4] {
    [
        if b.hotkey_pause.is_empty() {
            HotkeyAction::PauseResume.default_spec().into()
        } else {
            b.hotkey_pause.clone()
        },
        if b.hotkey_mute.is_empty() {
            HotkeyAction::MuteToggle.default_spec().into()
        } else {
            b.hotkey_mute.clone()
        },
        if b.hotkey_next.is_empty() {
            HotkeyAction::NextWallpaper.default_spec().into()
        } else {
            b.hotkey_next.clone()
        },
        if b.hotkey_prev.is_empty() {
            HotkeyAction::PrevWallpaper.default_spec().into()
        } else {
            b.hotkey_prev.clone()
        },
    ]
}

fn resolve_existing_media(
    path: &str,
    poster: &str,
    require_poster: bool,
) -> Result<(String, String)> {
    let source = paths::absolute(Path::new(path))?;
    if !source.is_file() {
        return Err(Error::new("Choose an existing local media file"));
    }
    let resolved_poster = if require_poster {
        let p = paths::absolute(Path::new(poster))?;
        if !p.is_file() {
            return Err(Error::new("Choose an existing local poster image"));
        }
        p.to_string_lossy().to_string()
    } else if !poster.is_empty() {
        paths::absolute(Path::new(poster))
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| poster.to_string())
    } else {
        String::new()
    };
    Ok((source.to_string_lossy().to_string(), resolved_poster))
}

fn locate_kwin_watcher_script() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("../share/kwin/scripts/com.hasib.litewallpaper.watcher/contents/code/main.js"));
            candidates.push(dir.join("plasma/kwin-watcher/contents/code/main.js"));
        }
    }
    if let Ok(data_file) = paths::data_dir() {
        if let Some(data_base) = data_file.parent() {
            candidates.push(data_base.join("kwin/scripts/com.hasib.litewallpaper.watcher/contents/code/main.js"));
        }
    }
    candidates.push(PathBuf::from("/usr/share/kwin/scripts/com.hasib.litewallpaper.watcher/contents/code/main.js"));
    candidates.push(PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plasma/kwin-watcher/contents/code/main.js"
    )));
    candidates.into_iter().find(|p| p.is_file())
}

fn spawn_detached_ui() {
    if let Some(ui_bin) = paths::find_sibling_binary("litewallpaper") {
        let _ = ProcessCommand::new(ui_bin)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        compute_span_crops, normalize_config_assignments, Controller, SpanCrop,
    };
    use litewall_core::config::{command_from_args, Config, OutputAssignment};
    use litewall_core::coverage::Rect;
    use litewall_core::output_topology::OutputMapping;
    use litewall_core::settings::PlaybackSettings;
    use litewall_linux::ipc::{send_command_at, UnixIpcServer};
    use std::fs;
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn dummy_outputs() -> Vec<OutputMapping> {
        vec![
            OutputMapping {
                monitor: "DP-1".into(),
                stable_identity: "id:1".into(),
                bounds: Rect::new(0, 0, 1920, 1080),
                dpi: 96,
                refresh_numerator: 60000,
                refresh_denominator: 1000,
                supported: true,
                primary: true,
                ..Default::default()
            },
            OutputMapping {
                monitor: "HDMI-A-1".into(),
                stable_identity: "id:2".into(),
                bounds: Rect::new(1920, 0, 3840, 1080),
                dpi: 96,
                refresh_numerator: 60000,
                refresh_denominator: 1000,
                supported: true,
                primary: false,
                ..Default::default()
            },
        ]
    }

    #[test]
    fn primary_and_concrete_assignments_deduplicate_cleanly() {
        let outs = dummy_outputs();
        let mut cfg = Config {
            kind: "image".into(),
            path: "/tmp/a.png".into(),
            active: true,
            assignments: vec![
                OutputAssignment {
                    monitor: "primary".into(),
                    path: "/tmp/first.png".into(),
                    ..Default::default()
                },
                OutputAssignment {
                    monitor: "DP-1".into(),
                    path: "/tmp/dup.png".into(),
                    ..Default::default()
                },
                OutputAssignment {
                    monitor: "HDMI-A-1".into(),
                    path: "/tmp/second.png".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        normalize_config_assignments(&mut cfg, &outs);
        assert_eq!(cfg.assignments.len(), 2);
        assert_eq!(cfg.assignments[0].monitor, "DP-1");
        assert_eq!(cfg.assignments[0].path, "/tmp/first.png");
        assert_eq!(cfg.assignments[1].monitor, "HDMI-A-1");
    }

    #[test]
    fn span_crop_math_divides_dual_monitors_accurately() {
        let outs = dummy_outputs();
        let crops = compute_span_crops("span", &outs);
        assert_eq!(crops.len(), 2);
        assert_eq!(
            crops[0],
            SpanCrop {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            }
        );
        assert_eq!(
            crops[1],
            SpanCrop {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            }
        );
    }

    #[test]
    fn auto_switch_does_not_override_manual_apply() {
        let _guard = ENV_LOCK.lock().unwrap();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lw-ctrl-auto-{nonce}"));
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        std::env::set_var("XDG_DATA_HOME", &dir);
        std::env::set_var("XDG_CACHE_HOME", &dir);
        std::env::set_var("XDG_RUNTIME_DIR", &dir);

        let mut settings = PlaybackSettings::default();
        settings.behavior.auto_switch_mode = "theme".into();
        settings.behavior.day_path = "/tmp/day.png".into();
        settings.behavior.day_poster = "/tmp/day.png".into();
        settings.behavior.night_path = "/tmp/night.png".into();
        settings.behavior.night_poster = "/tmp/night.png".into();

        let manual = dir.join("manual.png");
        fs::write(&manual, b"png").unwrap();
        let manual_path = manual.to_string_lossy().to_string();

        let mut ctrl = Controller::create().unwrap();
        let mut cmd = command_from_args(&["--status".into()], |_| Ok(litewall_core::Json::object())).unwrap();
        cmd.verb = "set-image".into();
        cmd.path = manual_path.clone();
        cmd.poster = manual_path.clone();
        cmd.settings = settings;

        let rep = ctrl.execute(cmd, None);
        assert_eq!(rep.bool_field("ok"), Some(true));
        assert_eq!(ctrl.config.path, manual_path);
        let _ = ctrl.apply_auto_switch_if_transition(&mut ctrl.config.clone(), false);
        assert_eq!(ctrl.config.path, manual_path);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_missing_media_file_over_ipc() {
        let _guard = ENV_LOCK.lock().unwrap();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lw-ctrl-missing-{nonce}"));
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        std::env::set_var("XDG_DATA_HOME", &dir);
        std::env::set_var("XDG_CACHE_HOME", &dir);
        std::env::set_var("XDG_RUNTIME_DIR", &dir);

        let img = dir.join("valid.png");
        fs::write(&img, b"png").unwrap();
        let valid_path = img.to_string_lossy().to_string();

        let mut ctrl = Controller::create().unwrap();
        let mut ok_cmd = command_from_args(&[], |_| Ok(litewall_core::Json::object())).unwrap();
        ok_cmd.verb = "set-image".into();
        ok_cmd.path = valid_path.clone();
        ok_cmd.poster = valid_path.clone();
        assert_eq!(ctrl.execute(ok_cmd, None).bool_field("ok"), Some(true));

        let mut bad_cmd = command_from_args(&[], |_| Ok(litewall_core::Json::object())).unwrap();
        bad_cmd.verb = "set-video".into();
        bad_cmd.path = dir.join("missing.mp4").to_string_lossy().to_string();
        bad_cmd.poster = valid_path.clone();
        let bad_rep = ctrl.execute(bad_cmd, None);
        assert_eq!(bad_rep.bool_field("ok"), Some(false));
        assert!(bad_rep
            .str_field("error")
            .unwrap_or("")
            .contains("existing"));
        assert_eq!(ctrl.config.path, valid_path);
        assert_eq!(ctrl.config.kind, "image");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ipc_roundtrip_controls_runtime_state() {
        let _guard = ENV_LOCK.lock().unwrap();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lw-ctrl-ipc-{nonce}"));
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        std::env::set_var("XDG_DATA_HOME", &dir);
        std::env::set_var("XDG_CACHE_HOME", &dir);
        std::env::set_var("XDG_RUNTIME_DIR", &dir);

        let sock = dir.join("ipc.sock");
        let server = UnixIpcServer::bind_at(&sock).unwrap();
        let mut ctrl = Controller::create().unwrap();

        let img = dir.join("wall.png");
        fs::write(&img, b"png").unwrap();

        let mut set_cmd = command_from_args(&[], |_| Ok(litewall_core::Json::object())).unwrap();
        set_cmd.verb = "set-image".into();
        set_cmd.path = img.to_string_lossy().to_string();
        set_cmd.poster = img.to_string_lossy().to_string();
        let r1 = ctrl.execute(set_cmd, None);
        assert_eq!(r1.bool_field("ok"), Some(true));

        let client = std::thread::spawn(move || {
            let pause = command_from_args(&["--pause".into()], |_| Ok(litewall_core::Json::object())).unwrap();
            let rep_p = send_command_at(&sock, &pause).unwrap();
            assert_eq!(rep_p.str_field("state"), Some("paused"));

            let status = command_from_args(&["--status".into()], |_| Ok(litewall_core::Json::object())).unwrap();
            let rep_s = send_command_at(&sock, &status).unwrap();
            assert_eq!(rep_s.str_field("platform"), Some("linux"));
            assert!(rep_s.get("telemetry").and_then(|t| t.get("gpu_load_pct")).is_none());
        });

        for _ in 0..40 {
            if let Some((stream, Ok(cmd))) = server.try_accept() {
                let rep = ctrl.execute(cmd, None);
                litewall_linux::ipc::respond_on_stream(stream, rep);
            }
            if client.is_finished() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        client.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn library_poster_lookup_and_single_unflagged_output_resolution_work() {
        use super::{find_library_poster_in_json, resolve_effective_outputs};
        let obj_lib = litewall_core::Json::parse(
            r#"{"schema":1,"items":[{"path":"/tmp/day.mp4","poster":"/tmp/day.png"}]}"#,
        )
        .unwrap();
        assert_eq!(
            find_library_poster_in_json(&obj_lib, "/tmp/day.mp4").as_deref(),
            Some("/tmp/day.png")
        );

        let arr_lib = litewall_core::Json::parse(
            r#"[{"path":"/tmp/night.mp4","poster":"/tmp/night.png"}]"#,
        )
        .unwrap();
        assert_eq!(
            find_library_poster_in_json(&arr_lib, "/tmp/night.mp4").as_deref(),
            Some("/tmp/night.png")
        );

        let sole = vec![OutputMapping {
            monitor: "HDMI-A-1".into(),
            primary: false,
            ..Default::default()
        }];
        let mut cfg = Config::default();
        cfg.path = "/tmp/day.mp4".into();
        cfg.poster = "/tmp/day.png".into();
        let resolved = resolve_effective_outputs(&cfg, &sole);
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].0.monitor, "HDMI-A-1");
        assert_eq!(resolved[0].1.path, "/tmp/day.mp4");
    }
}
