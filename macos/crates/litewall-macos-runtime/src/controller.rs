use crate::playlists;
use litewall_core::build;
use litewall_core::config::{
    compute_span_crops_for_source, infer_media_kind, Command, Config, OutputAssignment,
};
use litewall_core::coverage::{classify, Rect};
use litewall_core::output_topology::OutputMapping;
use litewall_core::playlist::{Playlist, PlaylistCursor, Rng};
use litewall_core::policy::{
    APP_RULE, DESKTOP_COVERED, DISPLAY_OFF, FOCUSED_APP, FULLSCREEN, LOCKED, PAUSED, SAVER,
    SUSPENDING,
};
use litewall_core::settings::{evaluate_auto_switch, BehaviorSettings, PlaybackSettings};
use litewall_core::taskbar_hud::TaskbarHudSettings;
use litewall_core::top_bar::TopBarSettings;
use litewall_core::radial::RadialSettings;
use litewall_core::widgets::WidgetsSettings;
use litewall_core::lock_screen::LockScreenSettings;
use litewall_core::cursor::CursorSettings;
use litewall_core::web_wallpaper::is_web_source_path;
use litewall_core::{Error, Json, Result};
use litewall_macos::desktop_tools::DesktopToolsConfig;
use litewall_macos::engine::{format_hud_summary, EngineAction, NativeEngine, OutputRenderSpec};
use litewall_macos::ffi::{lw_macos_install_sig_handlers, LwTelemetry};
use litewall_macos::ipc::{respond_on_stream, UnixIpcServer};
use litewall_macos::{
    autostart, fileio, macos_default_config, paths, sys, topology,
};
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static STOP_SIGNALED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_sig(_sig: std::ffi::c_int) {
    STOP_SIGNALED.store(true, Ordering::Release);
}

#[derive(Debug, Clone)]
struct OutputRuntimeState {
    mapping: OutputMapping,
    assignment: OutputAssignment,
    kind: String,
    paused: bool,
    released: bool,
    muted: bool,
    speed_milli: i32,
    paused_mask: u32,
    covered_pause: bool,
    app_rule: bool,
    crop: [f32; 4],
}

pub struct Controller {
    started_at: Instant,
    startup_ms: f64,
    engine: NativeEngine,
    config: Config,
    tools: DesktopToolsConfig,
    outputs: Vec<OutputMapping>,
    output_states: Vec<OutputRuntimeState>,
    stop_flag: bool,

    user_paused: bool,
    screen_locked: bool,
    display_sleeping: bool,
    on_battery: bool,
    power_saver: bool,
    other_audio_active: bool,
    system_is_light: bool,
    last_auto_switch_slot: Option<(String, bool)>,

    last_config_save_json: String,
    last_applied_signature: String,
    static_applied: HashMap<u32, String>,
    last_policy_probe: Instant,
    last_hud_refresh: Instant,
    last_status_save: Instant,
    last_net_rx: u64,
    last_net_tx: u64,
    last_net_at: Instant,
    latest_telemetry: LwTelemetry,

    run_for: Option<u32>,
    playlists: Vec<Playlist>,
    active_playlist_id: String,
    cursor: PlaylistCursor,
    rng: Rng,
    last_playlist_rotate: Instant,
}

impl Controller {
    pub fn create() -> Result<Self> {
        unsafe { lw_macos_install_sig_handlers(handle_sig) };
        let started_at = Instant::now();
        let engine = NativeEngine::init();
        let mut outputs = topology::probe_outputs();
        if outputs.is_empty() {
            outputs.push(OutputMapping {
                monitor: "display-1".into(),
                source: 1,
                target: 1,
                bounds: Rect::new(0, 0, 1440, 900),
                dpi: 192,
                refresh_numerator: 60,
                refresh_denominator: 1,
                supported: true,
                primary: true,
                stable_identity: "Primary Display".into(),
                ..Default::default()
            });
        }
        let tools = DesktopToolsConfig::load();
        let playlists = playlists::load_playlists().unwrap_or_default();
        let latest_telemetry = sys::sample_telemetry_lite();
        let net_rx = latest_telemetry.net_rx_bytes;
        let net_tx = latest_telemetry.net_tx_bytes;

        let mut ctrl = Self {
            started_at,
            startup_ms: 0.0,
            engine,
            config: macos_default_config(),
            tools,
            outputs,
            output_states: Vec::new(),
            stop_flag: false,
            user_paused: false,
            screen_locked: false,
            display_sleeping: false,
            on_battery: false,
            power_saver: false,
            other_audio_active: false,
            system_is_light: true,
            last_auto_switch_slot: None,
            last_config_save_json: String::new(),
            last_applied_signature: String::new(),
            static_applied: HashMap::new(),
            last_policy_probe: Instant::now() - Duration::from_secs(5),
            last_hud_refresh: Instant::now() - Duration::from_secs(5),
            last_status_save: Instant::now(),
            last_net_rx: net_rx,
            last_net_tx: net_tx,
            last_net_at: Instant::now(),
            latest_telemetry,
            run_for: None,
            playlists,
            active_playlist_id: String::new(),
            cursor: PlaylistCursor::default(),
            rng: Rng::from_entropy(),
            last_playlist_rotate: Instant::now(),
        };

        ctrl.engine.register_hotkeys(&ctrl.config.settings, &ctrl.tools);
        ctrl.refresh_overlays(false);
        Ok(ctrl)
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
                    let env = sys::query_env(std::process::id());
                    self.system_is_light = env.is_light;
                    self.screen_locked = env.screen_locked;
                    self.display_sleeping = env.display_sleeping;
                    self.on_battery = env.on_battery;
                    self.power_saver = env.power_saver;
                    self.apply_auto_switch_if_transition(&mut cfg, true);
                    self.config = cfg;
                    self.engine.register_hotkeys(&self.config.settings, &self.tools);
                    if self.config.active && self.config.kind != "none" {
                        self.activate_current_config()?;
                    } else {
                        self.write_runtime_state()?;
                    }
                    self.save_config_if_changed();
                    Ok(self.build_status_json("started"))
                }
                "set-video" | "set-image" | "set-gif" | "set-web" => {
                    let (resolved_path, resolved_poster) = resolve_existing_media(
                        &command.path,
                        &command.poster,
                        command.verb == "set-video",
                        command.verb == "set-web",
                    )?;
                    let mut cfg = self.config.clone();
                    cfg.kind = match command.verb.as_str() {
                        "set-video" => "video".into(),
                        "set-gif" => "gif".into(),
                        "set-web" => "web".into(),
                        _ => "image".into(),
                    };
                    cfg.path = resolved_path;
                    cfg.poster = resolved_poster;
                    cfg.fit = command.fit.clone();
                    cfg.rotation = command.rotation;
                    if !command.monitor_mode.is_empty() {
                        cfg.monitor_mode = command.monitor_mode.clone();
                    }
                    if !command.output.is_empty() {
                        cfg.output = command.output.clone();
                    }
                    cfg.settings = if command.settings == PlaybackSettings::default() {
                        self.config.settings.clone()
                    } else {
                        command.settings.clone()
                    };
                    cfg.active = true;

                    let target_mon = if !command.output.is_empty() {
                        resolve_monitor_name(&command.output, &self.outputs)
                    } else {
                        primary_monitor_name(&self.outputs)
                    };
                    let assign = OutputAssignment {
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
                    upsert_assignment(&mut cfg, assign);
                    normalize_config_assignments(&mut cfg, &self.outputs);
                    self.config = cfg;
                    self.user_paused = false;
                    self.active_playlist_id = command.playlist.clone();
                    self.sync_playlist_cursor();
                    self.engine.register_hotkeys(&self.config.settings, &self.tools);
                    self.activate_current_config()?;
                    self.save_config_if_changed();
                    Ok(self.build_status_json("applied"))
                }
                "assign" => {
                    let mut cfg = self.config.clone();
                    if !command.monitor_mode.is_empty() {
                        cfg.monitor_mode = command.monitor_mode.clone();
                    }
                    cfg.assignments = command.assignments.clone();
                    if let Some(first) = cfg.assignments.first() {
                        cfg.path = first.path.clone();
                        cfg.poster = first.poster.clone();
                        cfg.fit = first.fit.clone();
                        cfg.rotation = first.rotation;
                        cfg.kind = infer_media_kind(&first.path).into();
                        cfg.settings = first.settings.clone();
                        cfg.output = first.monitor.clone();
                    }
                    cfg.active = true;
                    normalize_config_assignments(&mut cfg, &self.outputs);
                    self.config = cfg;
                    self.user_paused = false;
                    self.engine.register_hotkeys(&self.config.settings, &self.tools);
                    self.activate_current_config()?;
                    self.save_config_if_changed();
                    Ok(self.build_status_json("assigned"))
                }
                "settings" => {
                    let old_sig = (
                        self.config.settings.behavior.hotkey_pause.clone(),
                        self.config.settings.behavior.hotkey_mute.clone(),
                        self.config.settings.behavior.hotkey_next.clone(),
                        self.config.settings.behavior.hotkey_prev.clone(),
                        self.config.settings.behavior.hotkeys,
                    );
                    self.config.settings = command.settings.clone();
                    if !command.output.is_empty() {
                        let target = resolve_monitor_name(&command.output, &self.outputs);
                        for a in &mut self.config.assignments {
                            if a.monitor == target {
                                a.settings = command.settings.clone();
                            }
                        }
                    } else {
                        for a in &mut self.config.assignments {
                            a.settings = command.settings.clone();
                        }
                    }
                    let new_sig = (
                        self.config.settings.behavior.hotkey_pause.clone(),
                        self.config.settings.behavior.hotkey_mute.clone(),
                        self.config.settings.behavior.hotkey_next.clone(),
                        self.config.settings.behavior.hotkey_prev.clone(),
                        self.config.settings.behavior.hotkeys,
                    );
                    if old_sig != new_sig {
                        self.engine.register_hotkeys(&self.config.settings, &self.tools);
                    }
                    self.apply_auto_switch_if_transition(&mut self.config.clone(), false);
                    self.evaluate_policies_and_sync(true);
                    self.save_config_if_changed();
                    Ok(self.build_status_json("settings-updated"))
                }
                "fit" => {
                    self.config.fit = command.fit.clone();
                    if !command.output.is_empty() {
                        let target = resolve_monitor_name(&command.output, &self.outputs);
                        for a in &mut self.config.assignments {
                            if a.monitor == target {
                                a.fit = command.fit.clone();
                            }
                        }
                    } else {
                        for a in &mut self.config.assignments {
                            a.fit = command.fit.clone();
                        }
                    }
                    self.evaluate_policies_and_sync(true);
                    self.save_config_if_changed();
                    Ok(self.build_status_json("fit-updated"))
                }
                "rotation" => {
                    self.config.rotation = command.rotation;
                    if !command.output.is_empty() {
                        let target = resolve_monitor_name(&command.output, &self.outputs);
                        for a in &mut self.config.assignments {
                            if a.monitor == target {
                                a.rotation = command.rotation;
                            }
                        }
                    } else {
                        for a in &mut self.config.assignments {
                            a.rotation = command.rotation;
                        }
                    }
                    self.evaluate_policies_and_sync(true);
                    self.save_config_if_changed();
                    Ok(self.build_status_json("rotation-updated"))
                }
                "monitor-mode" => {
                    self.config.monitor_mode = command.monitor_mode.clone();
                    self.evaluate_policies_and_sync(true);
                    self.save_config_if_changed();
                    Ok(self.build_status_json("monitor-mode-updated"))
                }
                "pause" => {
                    self.user_paused = true;
                    self.evaluate_policies_and_sync(true);
                    Ok(self.build_status_json("paused"))
                }
                "resume" => {
                    self.user_paused = false;
                    self.evaluate_policies_and_sync(true);
                    Ok(self.build_status_json("playing"))
                }
                "playlist" => {
                    self.playlists = playlists::load_playlists().unwrap_or_default();
                    self.active_playlist_id = command.playlist.clone();
                    self.sync_playlist_cursor();
                    if let Some(pl) = self.playlists.iter().find(|p| p.id == self.active_playlist_id) {
                        if let Some(first_path) = pl.items.first().cloned() {
                            self.apply_playlist_item(&first_path)?;
                        }
                    }
                    Ok(self.build_status_json("playlist-activated"))
                }
                "next" | "previous" => {
                    let dir = if command.verb == "previous" { -1 } else { 1 };
                    self.advance_playlist(dir)?;
                    Ok(self.build_status_json("playlist-stepped"))
                }
                "hotkey" => {
                    let dir = command.direction;
                    if dir == 0 {
                        self.user_paused = !self.user_paused;
                    } else {
                        self.advance_playlist(dir)?;
                    }
                    self.evaluate_policies_and_sync(true);
                    Ok(self.build_status_json("hotkey"))
                }
                "taskbar-hud-config" => {
                    self.tools.hud = TaskbarHudSettings::parse(&command.payload)?;
                    let _ = self.tools.save();
                    self.refresh_overlays(true);
                    Ok(self.build_status_json("hud-updated"))
                }
                "taskbar-hud-restore" => {
                    self.tools.hud = TaskbarHudSettings::default();
                    self.tools.hud.enabled = false;
                    let _ = self.tools.save();
                    self.refresh_overlays(true);
                    Ok(self.build_status_json("hud-restored"))
                }
                "top-bar-config" => {
                    self.tools.top_bar = TopBarSettings::parse(&command.payload)?;
                    let _ = self.tools.save();
                    self.refresh_overlays(true);
                    Ok(self.build_status_json("top-bar-updated"))
                }
                "top-bar-restore" => {
                    self.tools.top_bar = TopBarSettings::default();
                    self.tools.top_bar.enabled = false;
                    let _ = self.tools.save();
                    self.refresh_overlays(true);
                    Ok(self.build_status_json("top-bar-restored"))
                }
                "radial-config" => {
                    self.tools.radial = RadialSettings::parse(&command.payload)?;
                    let _ = self.tools.save();
                    self.engine.register_hotkeys(&self.config.settings, &self.tools);
                    self.engine.update_radial(&self.tools, 0);
                    Ok(self.build_status_json("radial-updated"))
                }
                "radial-open" => {
                    self.engine.update_radial(&self.tools, 1);
                    Ok(self.build_status_json("radial-opened"))
                }
                "radial-close" => {
                    self.engine.update_radial(&self.tools, 2);
                    Ok(self.build_status_json("radial-closed"))
                }
                "radial-toggle" => {
                    self.engine.update_radial(&self.tools, 3);
                    Ok(self.build_status_json("radial-toggled"))
                }
                "widgets-config" => {
                    self.tools.widgets = WidgetsSettings::parse(&command.payload)?;
                    let _ = self.tools.save();
                    self.refresh_overlays(true);
                    Ok(self.build_status_json("widgets-updated"))
                }
                "widgets-restore" => {
                    self.tools.widgets = WidgetsSettings::default();
                    self.tools.widgets.enabled = false;
                    let _ = self.tools.save();
                    self.refresh_overlays(true);
                    Ok(self.build_status_json("widgets-restored"))
                }
                "cursor-config" => {
                    self.tools.cursor = CursorSettings::parse(&command.payload)?;
                    let _ = self.tools.save();
                    Ok(self.build_status_json("cursor-updated"))
                }
                "cursor-restore" => {
                    self.tools.cursor = CursorSettings::default();
                    self.tools.cursor.enabled = false;
                    let _ = self.tools.save();
                    Ok(self.build_status_json("cursor-restored"))
                }
                "lock-screen-config" => {
                    self.tools.lock_screen = LockScreenSettings::parse(&command.payload)?;
                    let _ = self.tools.save();
                    self.engine.register_hotkeys(&self.config.settings, &self.tools);
                    Ok(self.build_status_json("lock-screen-updated"))
                }
                "lock-screen-activate" => {
                    let title = self.current_media_title();
                    let poster = self.config.poster.clone();
                    self.engine.update_lock_standby(
                        &self.tools,
                        1,
                        &title,
                        !self.user_paused && self.config.active,
                        &poster,
                    );
                    Ok(self.build_status_json("standby-active"))
                }
                "lock-screen-dismiss" => {
                    self.engine.update_lock_standby(&self.tools, 2, "", false, "");
                    Ok(self.build_status_json("standby-dismissed"))
                }
                "lock-screen-sync-now" => {
                    if !self.config.poster.is_empty() {
                        sys::snapshot_static_wallpapers()?;
                        sys::set_static_wallpaper_for_all(Path::new(&self.config.poster));
                    }
                    Ok(self.build_status_json("lock-synced"))
                }
                "stop" => {
                    self.stop_flag = true;
                    self.static_applied.clear();
                    self.engine.restore_all();
                    Ok(self.build_status_json("stopped"))
                }
                "restore" => {
                    self.config.active = false;
                    self.user_paused = false;
                    self.last_applied_signature.clear();
                    self.static_applied.clear();
                    self.output_states.clear();
                    self.engine.restore_all();
                    let _ = sys::restore_static_wallpapers();
                    if let Ok(st_path) = paths::state_file() {
                        let _ = std::fs::remove_file(st_path);
                    }
                    if let Ok(boot_path) = paths::boot_state_file() {
                        let _ = std::fs::remove_file(boot_path);
                    }
                    self.save_config_if_changed();
                    self.stop_flag = true;
                    Ok(self.build_status_json("restored"))
                }
                "status" | "diagnostics" => {
                    self.latest_telemetry = sys::sample_telemetry(std::process::id());
                    Ok(self.build_status_json("running"))
                }
                _ => Ok(self.build_status_json("ok")),
            }
        })();

        match res {
            Ok(doc) => doc,
            Err(err) => {
                let mut v = Json::object();
                v.set("ok", false).set("error", err.to_string());
                v
            }
        }
    }

    pub fn run_event_loop(&mut self, server: UnixIpcServer) -> Result<()> {
        self.startup_ms = self.started_at.elapsed().as_secs_f64() * 1000.0;
        let deadline = self
            .run_for
            .map(|secs| Instant::now() + Duration::from_secs(u64::from(secs)));

        while !self.stop_flag && !STOP_SIGNALED.load(Ordering::Acquire) {
            if let Some(dl) = deadline {
                if Instant::now() >= dl {
                    break;
                }
            }

            // 1. Pump AppKit events & handle tray/hotkey callbacks
            let any_live = self
                .output_states
                .iter()
                .any(|o| !o.paused && !o.released && o.kind != "none");
            for action in self.engine.pump(if any_live { 40 } else { 150 }) {
                self.handle_engine_action(action);
            }
            if self.engine.take_focus_dirty() {
                self.evaluate_policies_and_sync(false);
            }

            // 2. Drain pending IPC requests
            while let Some((stream, parsed)) = server.try_accept() {
                let reply = match parsed {
                    Ok(cmd) => self.execute(cmd, None),
                    Err(e) => {
                        let mut v = Json::object();
                        v.set("ok", false).set("error", e.to_string());
                        v
                    }
                };
                respond_on_stream(stream, reply);
                if self.stop_flag {
                    break;
                }
            }

            // 3. Policy evaluation every 250 ms
            if self.last_policy_probe.elapsed() >= Duration::from_millis(250) {
                self.last_policy_probe = Instant::now();
                let mut cloned = self.config.clone();
                if self.apply_auto_switch_if_transition(&mut cloned, false) {
                    self.config = cloned;
                    let _ = self.activate_current_config();
                    self.save_config_if_changed();
                } else {
                    self.evaluate_policies_and_sync(false);
                }
                self.check_playlist_timer();
            }

            // 4. HUD, Island & Widgets telemetry refresh
            let hud_cadence = Duration::from_millis(u64::from(self.tools.hud.refresh_ms.max(500)));
            if self.last_hud_refresh.elapsed() >= hud_cadence {
                self.last_hud_refresh = Instant::now();
                self.refresh_overlays(false);
            }

            // 5. Periodic last-status snapshot
            if self.last_status_save.elapsed() >= Duration::from_secs(5) {
                self.last_status_save = Instant::now();
                let _ = paths::last_status_file()
                    .and_then(|p| fileio::write_json(&p, &self.build_status_json("running")));
            }
        }

        self.engine.stop();
        let _ = paths::last_status_file()
            .and_then(|p| fileio::write_json(&p, &self.build_status_json("stopped")));
        Ok(())
    }

    fn handle_engine_action(&mut self, action: EngineAction) {
        match action {
            EngineAction::OpenStudio => {
                if let Some(ui_bin) = paths::find_ui_binary() {
                    let _ = ProcessCommand::new(ui_bin)
                        .env("MallocSpaceEfficient", "1")
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn();
                }
            }
            EngineAction::TogglePause => {
                self.user_paused = !self.user_paused;
                self.evaluate_policies_and_sync(true);
            }
            EngineAction::NextWallpaper => {
                let _ = self.advance_playlist(1);
            }
            EngineAction::PrevWallpaper => {
                let _ = self.advance_playlist(-1);
            }
            EngineAction::ToggleMute => {
                self.config.settings.audio.muted = !self.config.settings.audio.muted;
                for a in &mut self.config.assignments {
                    a.settings.audio.muted = self.config.settings.audio.muted;
                }
                self.evaluate_policies_and_sync(true);
                self.save_config_if_changed();
            }
            EngineAction::ToggleRadial => {
                self.engine.update_radial(&self.tools, 3);
            }
            EngineAction::LockStandby => {
                let title = self.current_media_title();
                let poster = self.config.poster.clone();
                self.engine.update_lock_standby(
                    &self.tools,
                    1,
                    &title,
                    !self.user_paused && self.config.active,
                    &poster,
                );
            }
            EngineAction::RestoreDesktop => {
                let mut cmd = Command::default();
                cmd.verb = "restore".into();
                let _ = self.execute(cmd, None);
            }
            EngineAction::QuitRuntime => {
                self.stop_flag = true;
            }
        }
    }

    fn activate_current_config(&mut self) -> Result<()> {
        if self.config.active && self.config.kind != "none" {
            let _ = sys::snapshot_static_wallpapers();
        }
        self.outputs = topology::probe_outputs();
        if self.outputs.is_empty() {
            return Err(Error::new("No active macOS displays found"));
        }
        self.evaluate_policies_and_sync(true);
        self.write_runtime_state()?;
        Ok(())
    }

    fn evaluate_policies_and_sync(&mut self, force_apply: bool) {
        if !self.config.active || self.config.kind == "none" {
            self.static_applied.clear();
            if !self.last_applied_signature.is_empty() {
                self.engine.apply_outputs(&[]);
                self.last_applied_signature.clear();
            }
            self.refresh_overlays(false);
            return;
        }

        let env = sys::query_env(std::process::id());
        self.system_is_light = env.is_light;
        self.screen_locked = env.screen_locked;
        self.display_sleeping = env.display_sleeping;
        self.on_battery = env.on_battery;
        self.power_saver = env.power_saver;
        self.other_audio_active = env.other_audio_active;

        let span_crops: Vec<(u64, [i32; 4])> = if self.config.monitor_mode == "span" {
            let pairs: Vec<(u64, Rect)> = self
                .outputs
                .iter()
                .map(|o| (u64::from(o.source), o.bounds))
                .collect();
            compute_span_crops_for_source(&pairs, 1920, 1080, &self.config.fit)
        } else {
            Vec::new()
        };

        let mut next_states = Vec::with_capacity(self.outputs.len());
        let mut specs = Vec::with_capacity(self.outputs.len());
        let mut sig_parts = Vec::new();

        for (idx, mapping) in self.outputs.iter().enumerate() {
            let assign = if self.config.monitor_mode == "duplicate" || self.config.monitor_mode == "span" {
                OutputAssignment {
                    monitor: mapping.monitor.clone(),
                    path: self.config.path.clone(),
                    poster: self.config.poster.clone(),
                    fit: self.config.fit.clone(),
                    rotation: self.config.rotation,
                    playlist: String::new(),
                    identity: String::new(),
                    settings: self.config.settings.clone(),
                    playlist_index: 0,
                }
            } else {
                self.config.assignment(&mapping.monitor)
            };

            let beh = &assign.settings.behavior;
            let mut mask = 0u32;
            if self.user_paused {
                mask |= PAUSED;
            }
            if self.screen_locked {
                mask |= LOCKED;
            }
            if self.display_sleeping {
                mask |= DISPLAY_OFF | SUSPENDING;
            }
            if env.has_fullscreen && beh.fullscreen != "keep" {
                mask |= FULLSCREEN;
            }
            let app_rule = (!env.frontmost_app.is_empty()
                && sys::matches_pause_app_macos(&beh.pause_apps, &env.frontmost_app))
                || env
                    .visible_apps
                    .iter()
                    .any(|a| sys::matches_pause_app_macos(&beh.pause_apps, a));
            if app_rule {
                mask |= APP_RULE;
            }
            let is_studio_front =
                env.frontmost_app == "Lite Wallpaper" || env.frontmost_app == "LiteWallpaper";
            let desktop_focused = env.desktop_focused || is_studio_front;
            if beh.focus == "pause" && !desktop_focused {
                mask |= FOCUSED_APP;
            }
            let cov = classify(&env.covered_rects, mapping.bounds, false, true);
            let covered_pct = cov
                .covered_area
                .saturating_mul(100)
                .checked_div(cov.target_area)
                .unwrap_or(0) as u32;
            let covered_pause = beh.covered == "pause"
                && (covered_pct >= 98 || (!desktop_focused && covered_pct >= 85));
            if covered_pause {
                mask |= DESKTOP_COVERED;
            }
            let conserving = self.on_battery || self.power_saver;
            if conserving && beh.power == "pause" {
                mask |= SAVER;
            }

            let paused = mask != 0;
            let fs_release = env.has_fullscreen && beh.fullscreen == "release";
            let auto_muted = (assign.settings.audio.auto_mute_fullscreen && env.has_fullscreen)
                || (assign.settings.audio.auto_mute_other_audio && env.other_audio_active);
            let muted = assign.settings.audio.muted || auto_muted || paused;
            let eff_rate = assign.settings.effective_rate(conserving);
            let speed = (eff_rate as f32) / 1000.0;

            let crop = if self.config.monitor_mode == "span" {
                span_crops
                    .iter()
                    .find(|(id, _)| *id == u64::from(mapping.source))
                    .map(|(_, c)| [
                        c[0] as f32 / 10_000.0,
                        c[1] as f32 / 10_000.0,
                        (c[2] - c[0]) as f32 / 10_000.0,
                        (c[3] - c[1]) as f32 / 10_000.0,
                    ])
                    .unwrap_or([0.0, 0.0, 1.0, 1.0])
            } else {
                [0.0, 0.0, 1.0, 1.0]
            };

            let did = topology::display_id_from_mapping(mapping);
            let raw_kind = infer_media_kind(&assign.path);
            let static_fallback = if raw_kind == "image" && Path::new(&assign.path).is_file() {
                Some(assign.path.clone())
            } else if !assign.poster.is_empty() && Path::new(&assign.poster).is_file() {
                Some(assign.poster.clone())
            } else {
                None
            };

            let mut released = fs_release;
            let kind = if paused || fs_release {
                if let Some(static_path) = static_fallback {
                    let _ = sys::snapshot_static_wallpapers();
                    if self.static_applied.get(&did) != Some(&static_path)
                        && sys::set_static_wallpaper_for_display(Path::new(&static_path), did)
                    {
                        self.static_applied.insert(did, static_path);
                    }
                    released = true;
                    "none".to_string()
                } else if fs_release {
                    "none".to_string()
                } else {
                    raw_kind.to_string()
                }
            } else {
                self.static_applied.remove(&did);
                raw_kind.to_string()
            };
            sig_parts.push(format!(
                "{did}:{kind}:{}:{}:{}:{}:{},{},{},{}:{paused}:{muted}:{}:{speed:.2}:{:?}:{}",
                assign.path,
                assign.fit,
                assign.rotation,
                assign.settings.audio.volume,
                crop[0],
                crop[1],
                crop[2],
                crop[3],
                assign.settings.fps_cap,
                assign.settings.visual.values,
                idx
            ));

            specs.push(OutputRenderSpec {
                display_id: did,
                kind: kind.clone(),
                path: assign.path.clone(),
                poster: assign.poster.clone(),
                fit: assign.fit.clone(),
                rotation: assign.rotation,
                crop,
                paused,
                muted,
                volume: assign.settings.audio.volume,
                speed,
                fps_cap: assign.settings.fps_cap,
                transition_ms: assign.settings.behavior.transition_ms,
                visual: assign.settings.visual.values,
            });

            next_states.push(OutputRuntimeState {
                mapping: mapping.clone(),
                assignment: assign,
                kind,
                paused,
                released,
                muted,
                speed_milli: eff_rate,
                paused_mask: mask,
                covered_pause,
                app_rule,
                crop,
            });
        }

        let new_sig = sig_parts.join("|");
        self.output_states = next_states;
        if force_apply || new_sig != self.last_applied_signature {
            self.engine.apply_outputs(&specs);
            self.last_applied_signature = new_sig;
            let _ = self.write_runtime_state();
        }
        self.refresh_overlays(false);
    }

    fn refresh_overlays(&mut self, force_widgets: bool) {
        let need_full_telem = self.tools.hud.enabled
            || self.tools.top_bar.enabled
            || (self.tools.widgets.enabled && self.tools.widgets.widgets.iter().any(|w| {
                w.enabled && !w.kind.contains("clock") && !w.kind.contains("calendar") && !w.kind.contains("day")
            }));
        let (rx_rate, tx_rate) = if need_full_telem {
            let now = Instant::now();
            let dt = now.duration_since(self.last_net_at).as_secs_f64().max(0.2);
            let telem = sys::sample_telemetry(std::process::id());
            let rx = telem.net_rx_bytes.saturating_sub(self.last_net_rx) as f64 / dt;
            let tx = telem.net_tx_bytes.saturating_sub(self.last_net_tx) as f64 / dt;
            self.last_net_rx = telem.net_rx_bytes;
            self.last_net_tx = telem.net_tx_bytes;
            self.last_net_at = now;
            self.latest_telemetry = telem;
            (rx, tx)
        } else {
            self.latest_telemetry = sys::sample_telemetry_lite();
            (0.0, 0.0)
        };
        let telem = self.latest_telemetry;

        let hud_text = format_hud_summary(&self.tools, &self.latest_telemetry, rx_rate, tx_rate);
        let running = self.config.active && self.config.kind != "none";
        let any_paused = self.user_paused || self.output_states.iter().all(|o| o.paused);
        let status_line = if !running {
            "Ready"
        } else if self.user_paused {
            "Paused"
        } else if any_paused {
            "Suspended"
        } else {
            "Playing"
        };

        self.engine.update_tray(
            running,
            any_paused,
            self.config.settings.audio.muted,
            &hud_text,
            status_line,
        );

        let title = self.current_media_title();
        let ram_pct = if telem.total_ram_bytes > 0 {
            (telem.used_ram_bytes as f64 * 100.0) / telem.total_ram_bytes as f64
        } else {
            0.0
        };
        let island_telem = format!(
            "CPU {:.0}% · RAM {:.0}% · GPU {:.0}%",
            telem.cpu_pct, ram_pct, telem.gpu_pct
        );
        self.engine
            .update_top_bar(&self.tools, &title, running && !any_paused, &island_telem);
        if force_widgets || self.tools.widgets.enabled {
            self.engine.update_widgets(
                &self.tools,
                &self.latest_telemetry,
                &title,
                running && !any_paused,
            );
        }
    }

    fn current_media_title(&self) -> String {
        if self.config.path.is_empty() {
            return String::new();
        }
        if is_web_source_path(&self.config.path) {
            self.config.path.clone()
        } else {
            paths::file_name(&self.config.path)
        }
    }

    fn sync_playlist_cursor(&mut self) {
        if self.active_playlist_id.is_empty() {
            return;
        }
        if let Some(pl) = self.playlists.iter().find(|p| p.id == self.active_playlist_id) {
            let selected = pl
                .items
                .iter()
                .position(|p| p == &self.config.path)
                .unwrap_or(0);
            self.cursor.reset(pl, selected, &mut self.rng);
            self.last_playlist_rotate = Instant::now();
        }
    }

    fn check_playlist_timer(&mut self) {
        if self.active_playlist_id.is_empty() || self.user_paused || !self.config.active {
            return;
        }
        let Some(pl) = self
            .playlists
            .iter()
            .find(|p| p.id == self.active_playlist_id)
            .cloned()
        else {
            return;
        };
        if !pl.should_auto_rotate_interval() {
            return;
        }
        if self.last_playlist_rotate.elapsed() >= Duration::from_secs(u64::from(pl.seconds)) {
            self.last_playlist_rotate = Instant::now();
            let _ = self.advance_playlist(1);
        }
    }

    fn advance_playlist(&mut self, direction: i32) -> Result<()> {
        if self.active_playlist_id.is_empty() {
            if let Some(first) = self.playlists.first() {
                self.active_playlist_id = first.id.clone();
                self.sync_playlist_cursor();
            } else {
                return Ok(());
            }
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
            if let Some(next_path) = pl.items.get(next_idx).cloned() {
                self.last_playlist_rotate = Instant::now();
                self.apply_playlist_item(&next_path)?;
            }
        }
        Ok(())
    }

    fn apply_playlist_item(&mut self, path: &str) -> Result<()> {
        let kind = infer_media_kind(path).to_string();
        let poster = if kind == "video" {
            let pdir = paths::poster_dir()?;
            let digest = litewall_core::sha256::sha256_hex(path.as_bytes());
            let candidate = pdir.join(format!("{digest}.png"));
            if !candidate.is_file() {
                let _ = litewall_macos::media::make_preview(Path::new(path), &candidate);
            }
            candidate.to_string_lossy().to_string()
        } else {
            path.to_string()
        };
        self.config.kind = kind;
        self.config.path = path.to_string();
        self.config.poster = poster.clone();
        self.config.active = true;
        for a in &mut self.config.assignments {
            a.path = path.to_string();
            a.poster = poster.clone();
        }
        self.activate_current_config()?;
        self.save_config_if_changed();
        Ok(())
    }

    fn apply_auto_switch_if_transition(&mut self, cfg: &mut Config, force: bool) -> bool {
        let beh: &BehaviorSettings = &cfg.settings.behavior;
        if beh.auto_switch_mode == "off" {
            self.last_auto_switch_slot = None;
            return false;
        }
        let hour = local_hour_now();
        let is_day = match beh.auto_switch_mode.as_str() {
            "theme" => self.system_is_light,
            "schedule" => {
                let d = beh.day_hour.min(23);
                let n = beh.night_hour.min(23);
                if d == n {
                    true
                } else if d < n {
                    hour >= d && hour < n
                } else {
                    hour >= d || hour < n
                }
            }
            _ => return false,
        };
        let slot = (beh.auto_switch_mode.clone(), is_day);
        if !force && self.last_auto_switch_slot.as_ref() == Some(&slot) {
            return false;
        }
        self.last_auto_switch_slot = Some(slot);
        let Some((target_path, target_poster)) = evaluate_auto_switch(beh, self.system_is_light, hour) else {
            return false;
        };
        if target_path == cfg.path {
            return false;
        }
        cfg.path = target_path.to_string();
        cfg.poster = target_poster.to_string();
        cfg.kind = infer_media_kind(target_path).to_string();
        cfg.active = true;
        for a in &mut cfg.assignments {
            a.path = cfg.path.clone();
            a.poster = cfg.poster.clone();
        }
        true
    }

    fn write_runtime_state(&self) -> Result<()> {
        let st = self.build_status_json("running");
        fileio::write_json(&paths::state_file()?, &st)?;
        fileio::write_json(&paths::boot_state_file()?, &st)?;
        Ok(())
    }

    fn save_config_if_changed(&mut self) {
        let dump = self.config.json().dump();
        if dump == self.last_config_save_json {
            return;
        }
        if let Ok(path) = paths::config_file() {
            if fileio::write_json(&path, &self.config.json()).is_ok() {
                self.last_config_save_json = dump;
            }
        }
    }

    fn build_status_json(&self, state: &str) -> Json {
        let mut out = Json::object();
        let active_outputs = self.output_states.iter().filter(|o| o.kind != "none").count();
        let decoder_outputs = self
            .output_states
            .iter()
            .filter(|o| o.kind == "video" && !o.paused)
            .count();
        let mut outputs_arr = Json::array();
        for os in &self.output_states {
            let mut row = Json::object();
            row.set("monitor", os.mapping.monitor.clone())
                .set("identity", os.mapping.stable_identity.clone())
                .set("kind", os.kind.clone())
                .set("path", os.assignment.path.clone())
                .set("fit", os.assignment.fit.clone())
                .set("rotation", f64::from(os.assignment.rotation))
                .set("dynamic", os.kind != "none")
                .set("ready", true)
                .set("presenting", !os.paused && !os.released)
                .set("paused", os.paused)
                .set("policy_released", os.released)
                .set("muted", os.muted)
                .set("covered_pause", os.covered_pause)
                .set("app_rule", os.app_rule)
                .set("paused_mask", f64::from(os.paused_mask))
                .set("speed_milli", f64::from(os.speed_milli))
                .set("poster_verified", !os.assignment.poster.is_empty());
            let mut crop_arr = Json::array();
            for v in os.crop {
                crop_arr.push(f64::from(v));
            }
            row.set("crop", crop_arr);
            outputs_arr.push(row);
        }

        let mut telemetry = Json::object();
        telemetry
            .set("rss_bytes", self.latest_telemetry.process_rss_bytes as f64)
            .set("cpu_pct", f64::from(self.latest_telemetry.cpu_pct))
            .set("gpu_pct", f64::from(self.latest_telemetry.gpu_pct))
            .set("ram_used_bytes", self.latest_telemetry.used_ram_bytes as f64)
            .set("ram_total_bytes", self.latest_telemetry.total_ram_bytes as f64);

        out.set("ok", true)
            .set("state", state)
            .set("platform", "macos")
            .set("version", build::VERSION)
            .set("build", build::metadata())
            .set("product", "Lite Wallpaper")
            .set("control_protocol", 3)
            .set("startup_ms", self.startup_ms)
            .set("startup_registered", autostart::is_autostart_enabled())
            .set("active", self.config.active)
            .set("paused", self.user_paused)
            .set("own_host_count", active_outputs as f64)
            .set("decoder_count", decoder_outputs as f64)
            .set("outputs", outputs_arr)
            .set("telemetry", telemetry)
            .set("configuration", self.config.json())
            .set("desktop_tools", self.tools.json())
            .set("system_is_light", self.system_is_light)
            .set("on_battery", self.on_battery)
            .set("power_saver", self.power_saver)
            .set("other_audio_active", self.other_audio_active);
        out
    }
}

fn local_hour_now() -> u8 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // Use libc localtime-equivalent via `date +%H`? Wait: faster without fork is localtime_r via extern "C"
    extern "C" {
        fn time(t: *mut i64) -> i64;
        fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
    }
    #[repr(C)]
    #[derive(Default)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: isize,
        tm_zone: *const i8,
    }
    let _ = secs;
    let mut now_t: i64 = 0;
    let mut tm = Tm::default();
    unsafe {
        time(&mut now_t);
        if !localtime_r(&now_t, &mut tm).is_null() {
            return (tm.tm_hour.clamp(0, 23)) as u8;
        }
    }
    12
}

fn primary_monitor_name(outputs: &[OutputMapping]) -> String {
    outputs
        .iter()
        .find(|o| o.primary)
        .or_else(|| outputs.first())
        .map(|o| o.monitor.clone())
        .unwrap_or_else(|| "display-1".into())
}

fn resolve_monitor_name(requested: &str, outputs: &[OutputMapping]) -> String {
    if requested.eq_ignore_ascii_case("primary") {
        return primary_monitor_name(outputs);
    }
    outputs
        .iter()
        .find(|o| o.monitor == requested || o.stable_identity == requested)
        .map(|o| o.monitor.clone())
        .unwrap_or_else(|| primary_monitor_name(outputs))
}

fn upsert_assignment(cfg: &mut Config, assign: OutputAssignment) {
    if let Some(existing) = cfg
        .assignments
        .iter_mut()
        .find(|a| a.monitor == assign.monitor)
    {
        *existing = assign;
    } else {
        cfg.assignments.push(assign);
    }
}

fn normalize_config_assignments(cfg: &mut Config, outputs: &[OutputMapping]) {
    if outputs.is_empty() || cfg.path.is_empty() {
        return;
    }
    for o in outputs {
        if !cfg.assignments.iter().any(|a| a.monitor == o.monitor) {
            cfg.assignments.push(OutputAssignment {
                monitor: o.monitor.clone(),
                path: cfg.path.clone(),
                poster: cfg.poster.clone(),
                fit: cfg.fit.clone(),
                rotation: cfg.rotation,
                playlist: String::new(),
                identity: String::new(),
                settings: cfg.settings.clone(),
                playlist_index: 0,
            });
        }
    }
}

fn resolve_existing_media(
    path: &str,
    poster: &str,
    is_video: bool,
    is_web: bool,
) -> Result<(String, String)> {
    if is_web || is_web_source_path(path) {
        return Ok((path.to_string(), poster.to_string()));
    }
    let abs = paths::absolute(Path::new(path))?;
    if !abs.is_file() {
        return Err(Error::new(format!("Media file not found: {}", abs.display())));
    }
    let resolved_poster = if !poster.is_empty() {
        let p = paths::absolute(Path::new(poster))?;
        if !p.is_file() {
            return Err(Error::new(format!("Poster file not found: {}", p.display())));
        }
        p.to_string_lossy().to_string()
    } else if is_video {
        return Err(Error::new("select a representative --poster image"));
    } else {
        abs.to_string_lossy().to_string()
    };
    Ok((abs.to_string_lossy().to_string(), resolved_poster))
}
