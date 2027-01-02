//! Runtime control owner: desktop topology, up to 8 output hosts, coverage
//! leases, event-driven media admission, tray, IPC commands and diagnostics.

use crate::playlists;
use litewall_core::adaptive::{
    compute_adaptive_profile, is_effectively_covered, AdaptiveGovernor, AdaptiveMode,
    AdaptiveProfile, HardwareTier,
};
use litewall_core::blocker::{playback_blocker, BlockerInput};
use litewall_core::build;
use litewall_core::config::{infer_media_kind, Command, Config, OutputAssignment};
use litewall_core::coverage::{
    Certificate, Coalescer, State as CoverageState, Token, CERTIFICATE_AGE_US,
};
use litewall_core::gpu_guard::{
    is_gpu_driver_crash_reason, GpuCrashDecision, GpuCrashGuardState, GPU_STABLE_CLEAR_SECS,
};
use litewall_core::output_policy::output_policy;
use litewall_core::output_selection::{
    heal_config_assignments, merge_assignment_resolved, resolve_outputs, resolve_target,
    PRIMARY_TARGET,
};
use litewall_core::output_topology::OutputMapping;
use litewall_core::playlist::{Playlist, PlaylistCursor, Rng};
use litewall_core::policy::{
    self, Generations, Policy, APP_RULE, DESKTOP_COVERED, FOCUSED_APP, FULLSCREEN, INVALID_HOST,
    LOCKED, PAUSED, REMOTE, SAVER, STOPPING, SUSPENDING,
};
use litewall_core::presenters::{OutputIdentity, OutputRecord};
use litewall_core::radial::{parse_trigger_binding, RadialSettings};
use litewall_core::resource_gate::ResourceGate;
use litewall_core::session_gate::SessionGate;
use litewall_core::settings::{auto_switch_signature, sync_global_behavior};
use litewall_core::explorer::ExplorerSettings;
use litewall_core::shell_panels::ShellPanelsSettings;
use litewall_core::start_menu::StartMenuSettings;
use litewall_core::startup_trace::{startup_trace, Stage};
use litewall_core::taskbar::TaskbarSettings;
use litewall_core::taskbar_hud::TaskbarHudSettings;
use litewall_core::cursor::CursorSettings;
use litewall_core::lock_screen::LockScreenSettings;
use litewall_core::top_bar::TopBarSettings;
use litewall_core::web_wallpaper::parse_web_source;
use litewall_core::widgets::{WidgetPresetStore, WidgetsSettings};
use litewall_core::trace::RENEWAL_LEAD_US;
use litewall_core::updates::UpdateInfo;
use litewall_core::{now_us, Error, Json, Result};
use litewall_media::{
    Binding, MediaSwapRequest, VideoSession, WallpaperPreloader, VIDEO_FAILED_MESSAGE,
    VIDEO_READY_MESSAGE, VIDEO_RETIRED_MESSAGE, VIDEO_WAITING_MESSAGE,
};
use litewall_win::coverage::{CoverageClassifier, CoverageSnapshot};
use litewall_win::desktop::{
    exclusive_d3d_fullscreen_active, foreground_process_name, inspect_topology,
    is_desktop_shell_overlay, observe_foreground, DesktopHost, Topology, CONTROLLER_CLASS,
    CONTROL_CLASS, HOST_DESTROYED_MESSAGE,
};
use litewall_win::error::{hr, require};
use litewall_win::handles::OwnedHandle;
use litewall_win::hotkeys::{GlobalHotkeys, HotkeyAction, WM_HOTKEY_MSG};
use litewall_win::ipc::PipeServer;
use litewall_win::lock_screen::LockScreenController;
use litewall_win::qos::{QosMode, ThreadQos};
use litewall_win::radial::RadialOverlay;
use litewall_win::session::{
    is_remote_session, local_hour_minute, power_snapshot, read_session, system_uses_light_theme,
};
use litewall_win::explorer::ExplorerController;
use litewall_win::shell_panels::ShellPanelsController;
use litewall_win::start_menu::StartMenuController;
use litewall_win::strings::to_wide;
use litewall_win::taskbar::{TapStatus, TaskbarController};
use litewall_win::taskbar_hud::{HudTaskbarContext, TaskbarHudController};
use litewall_win::telemetry::SystemTelemetry;
use litewall_win::cursor::CursorController;
use litewall_win::top_bar::{TopBarAction, TopBarController};
use litewall_win::webview::WebViewHost;
use litewall_win::tray::{Action as TrayAction, RuntimeTray, TRAY_CALLBACK};
use litewall_win::trigger::{GlobalMouseTrigger, WM_RADIAL_MOUSE_TRIGGER};
use litewall_win::widget_providers::GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS;
use litewall_win::widgets::DesktopWidgetsController;
use litewall_win::{fileio, imaging, paths, strings, wallpaper};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, RECT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    CreateMemoryResourceNotification, HighMemoryResourceNotification, LowMemoryResourceNotification,
};
use windows::Win32::System::Power::{
    RegisterPowerSettingNotification, UnregisterPowerSettingNotification, POWERBROADCAST_SETTING,
};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::SystemServices::{
    GUID_ACDC_POWER_SOURCE, GUID_CONSOLE_DISPLAY_STATE, GUID_POWER_SAVING_STATUS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, SetPriorityClass,
    HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW,
    GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW, RegisterClassExW,
    RegisterWindowMessageW, ShowWindow, TranslateMessage, DEVICE_NOTIFY_WINDOW_HANDLE,
    GWL_EXSTYLE, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
    PBT_POWERSETTINGCHANGE, QS_ALLINPUT, SW_SHOWNOACTIVATE, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CLOSE, WM_COMMAND, WM_DEVICECHANGE, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ENDSESSION, WM_NCCREATE, WM_NCDESTROY, WM_POWERBROADCAST, WM_QUERYENDSESSION,
    WM_SETTINGCHANGE, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

const VISIBILITY_MESSAGE: u32 = WM_APP + 7;
const COVERAGE_MESSAGE: u32 = WM_APP + 8;
const STARTUP_HOUSEKEEPING_MESSAGE: u32 = WM_APP + 11;
const INBOX_WAKE_MESSAGE: u32 = WM_APP + 12;
const UI_REFRESH_MESSAGE: u32 = WM_APP + 43;
const WIDGETS_EVENT_MESSAGE: u32 = WM_APP + 46;
const TOP_BAR_EVENT_MSG: u32 = WM_APP + 52;
const CURSOR_EVENT_MSG: u32 = WM_APP + 53;
const LOCK_SCREEN_SYNC_DONE_MESSAGE: u32 = WM_APP + 54;
const EXPLORER_EVENT_MSG: u32 = WM_APP + 55;

#[derive(Clone, Debug)]
enum QueuedPower {
    Suspend,
    Resume,
    Setting { guid: windows::core::GUID, value: u32 },
}

#[derive(Clone, Debug)]
enum QueuedMsg {
    TaskbarCreated,
    HostDestroyed { host: u64 },
    VideoReady { host: u64 },
    VideoFailed { host: u64 },
    VideoWaiting,
    VideoRetired,
    Visibility,
    Coverage,
    TrayCallback { lparam: isize },
    TrayCommand { id: u32 },
    Hotkey { id: i32 },
    RadialMouseTrigger,
    ThemeChanged,
    WorkAreaChanged,
    Power(QueuedPower),
    WtsSessionChange,
    DisplayChange,
    DeviceChange { event_type: u32 },
    WidgetsEvent,
    LockScreenSyncDone,
    ExplorerEvent { is_cabinet_show: bool },
    UpdateCheckDone { info: Option<UpdateInfo> },
    Shutdown,
}

#[derive(Clone, Copy, Debug)]
struct QueuedWinEvent {
    event: u32,
    hwnd: isize,
    object: i32,
    child: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AutoSwitchTrigger {
    Periodic,
    SystemEvent,
    UserConfigChanged,
}

#[derive(Default)]
struct CallbackInbox {
    hwnd: isize,
    taskbar_message: u32,
    wake_posted: bool,
    msgs: VecDeque<QueuedMsg>,
    events: VecDeque<QueuedWinEvent>,
}

static SHUTDOWN_SIGNALED: AtomicBool = AtomicBool::new(false);

fn inbox() -> &'static Mutex<CallbackInbox> {
    static INSTANCE: OnceLock<Mutex<CallbackInbox>> = OnceLock::new();
    INSTANCE.get_or_init(|| Mutex::new(CallbackInbox::default()))
}

fn base_generations() -> Generations {
    Generations::new()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HibernateTrigger {
    DisplayOff,
    Locked,
    TrueFullscreen,
    VisibleDesktop,
}

impl HibernateTrigger {
    fn requires_verified_poster(self) -> bool {
        matches!(self, Self::VisibleDesktop)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct TargetHibernateFacts {
    ready: bool,
    poster_verified: bool,
    fullscreen_pauses: bool,
    covered_pauses: bool,
    fullscreen_inhibited: bool,
    true_fullscreen: bool,
    covered_certified: bool,
}

struct Target {
    mapping: OutputMapping,
    assignment: OutputAssignment,
    media: Arc<OutputRecord>,
    host: DesktopHost,
    webview: Option<WebViewHost>,
    classifier: CoverageClassifier,
    certificate: Certificate,
    coalescer: Coalescer,
    local_mask: u32,
    fullscreen_inhibited: bool,
    true_fullscreen: bool,
    dynamic: bool,
    ready: bool,
    poster_verified: bool,
    poster_error: String,
    proof: Token,
    topology_id: u64,
    notified_mask: u32,
    released: bool,
}

struct Rotation {
    playlist: Playlist,
    cursor: PlaylistCursor,
    due: Option<Instant>,
    remaining: Option<Duration>,
    eligible: bool,
}

pub struct Controller {
    window: HWND,
    taskbar_message: u32,
    tray: RuntimeTray,
    qos: ThreadQos,
    hooks: Vec<HWINEVENTHOOK>,
    power_notifications: Vec<windows::Win32::System::Power::HPOWERNOTIFY>,
    wts: bool,
    memory_low: Option<OwnedHandle>,
    memory_high: Option<OwnedHandle>,
    memory_low_active: bool,
    kernel_memory_low: bool,
    soft_memory_recheck_at: Option<Instant>,
    last_memory_pressure: litewall_win::session::MemoryPressure,
    memory_query_ok: bool,
    memory_transitions: u64,
    saver_active: bool,
    energy_saver_active: bool,
    ac_dc: u8,
    session_gate: SessionGate,
    resource_gate: ResourceGate,
    policy: Policy,
    config: Config,
    directory: std::path::PathBuf,
    targets: Vec<Target>,
    media: Option<VideoSession>,
    preloader: WallpaperPreloader,
    last_video: Json,
    completed_counters: Json,
    shell_process: Option<OwnedHandle>,
    topology: Topology,
    generations: Generations,
    assignment_epoch: u64,
    next_host: u64,
    next_output_id: u64,
    next_incarnation: u64,
    topology_id: u64,
    output_ids: BTreeMap<String, u64>,
    session_generation: u64,
    state: String,
    error: String,
    recovery_reason: String,
    shutdown: bool,
    disposed: bool,
    rotations: BTreeMap<String, Rotation>,
    playlists_mtime: Option<(u64, u64)>,
    last_playlists_check: Option<Instant>,
    rng: Rng,
    started: Instant,
    run_deadline: Option<Instant>,
    needs_rebuild: bool,
    rebuild_at: Option<Instant>,
    suspended_restore: bool,
    resource_restore: bool,
    resource_retry_at: Option<Instant>,
    resource_retry_attempts: u32,
    visibility_dirty: bool,
    coverage_msg_posted: bool,
    gate_dirty: bool,
    foreground: HWND,
    notifications_sent: u32,
    unresolved_outputs: Vec<String>,
    recovery_attempts: u32,
    recovery_count: u64,
    last_ready_at: Option<Instant>,
    gpu_guard: GpuCrashGuardState,
    gpu_stable_since: Option<Instant>,
    hotkeys: GlobalHotkeys,
    mouse_trigger: GlobalMouseTrigger,
    radial_capturing: bool,
    foreground_app: String,
    paused_by_app_rule: bool,
    auto_switch_slot: String,
    last_auto_switch_applied_slot: String,
    last_auto_switch_check: Option<Instant>,
    in_auto_switch: bool,
    available_update: Option<UpdateInfo>,
    last_update_spawn: Option<Instant>,
    update_check_in_flight: bool,
    taskbar_settings: TaskbarSettings,
    taskbar: TaskbarController,
    taskbar_hud_settings: TaskbarHudSettings,
    taskbar_hud: TaskbarHudController,
    taskbar_hud_dirty: bool,
    smooth_hud_settle_until: Option<Instant>,
    smooth_hud_next_poll: Option<Instant>,
    top_bar_settings: TopBarSettings,
    top_bar: TopBarController,
    top_bar_fs_mons: Vec<isize>,
    top_bar_fs_checked: Option<Instant>,
    top_bar_fg_hwnd: isize,
    top_bar_fg_exe: String,
    top_bar_fg_checked: Option<Instant>,
    top_bar_capturing: bool,
    island_telemetry: litewall_core::taskbar_hud::TelemetrySample,
    island_telemetry_at: Option<Instant>,
    island_telemetry_primed: bool,
    cursor_settings: CursorSettings,
    cursor: CursorController,
    adaptive_tint_poster: String,
    lock_screen_settings: LockScreenSettings,
    lock_screen: LockScreenController,
    lock_media: Option<VideoSession>,
    lock_media_hosts: Vec<u64>,
    lock_media_outputs: Vec<OutputIdentity>,
    lock_media_preview: bool,
    lock_media_sw_retried: bool,
    lock_media_source: Option<(String, String, String)>,
    last_idle_trim: Option<Instant>,
    telemetry: SystemTelemetry,
    widgets_settings: WidgetsSettings,
    widgets: DesktopWidgetsController,
    widgets_dirty: bool,
    wallpaper_fps_sample: Option<(u64, Instant)>,
    last_wallpaper_fps: f32,
    start_menu_settings: StartMenuSettings,
    start_menu: StartMenuController,
    shell_panels_settings: ShellPanelsSettings,
    shell_panels: ShellPanelsController,
    shell_panels_dirty: bool,
    shell_panels_last_eval: Option<Instant>,
    explorer_settings: ExplorerSettings,
    explorer: ExplorerController,
    explorer_dirty: bool,
    explorer_last_eval: Option<Instant>,
    radial_settings: RadialSettings,
    radial: RadialOverlay,
    radial_vis_dirty: bool,
    radial_vis_dirty_at: Option<Instant>,
    radial_last_vis_eval: Option<Instant>,
    taskbar_dirty: bool,
    taskbar_dirty_at: Option<Instant>,
    taskbar_last_eval: Option<Instant>,
    taskbar_recheck_until: Option<Instant>,
    taskbar_status_sig: (bool, TapStatus, u32, u8),
    last_taskbar_metrics_seq: u32,
    last_smooth_hud_widths: (f32, f32),
    taskbar_recreate_times: VecDeque<Instant>,
    start_menu_dirty: bool,
    start_menu_last_eval: Option<Instant>,
    start_menu_recheck_until: Option<Instant>,
    start_menu_status_sig: (bool, TapStatus, u32, u8),
    visibility_dirty_at: Option<Instant>,
    last_fullscreen_active: bool,
    all_outputs_inhibited: bool,
    all_outputs_true_fullscreen: bool,
    last_ui_notify: Option<Instant>,
    last_status_persist: Option<Instant>,
    pending_poster_sync: Option<(Instant, Vec<(OutputMapping, OutputAssignment)>)>,
    pending_start_transition: Option<(String, u32)>,
    boot_boost_until: Option<Instant>,
    post_boot_z_verify_at: Option<Instant>,
    hibernated: bool,
    hibernate_due_at: Option<Instant>,
    hibernated_count: u64,
    adaptive_tier: HardwareTier,
    adaptive_tier_verified: bool,
    adaptive_governor: AdaptiveGovernor,
    adaptive_profile: AdaptiveProfile,
    last_gov_sample_at: Option<Instant>,
    last_gov_cpu_100ns: u64,
    last_gov_drops: u64,
    logical_cpus: u32,
    remaining_tools_loaded: bool,
    top_bar_loaded: bool,
    deferred_tools_due: Option<Instant>,
    deferred_tint_due: Option<Instant>,
    tray_retry_at: Option<Instant>,
    tray_retry_attempts: u32,
    idle_trimmed: bool,
    qos_deadline_until: Option<Instant>,
    verbose_hooks_active: bool,
    hibernation_dirty: bool,
    last_hibernation_check: Option<Instant>,
}

fn should_run_idle_trim(
    deep_idle: bool,
    ui_animating: bool,
    idle_trimmed: bool,
    last_trim_elapsed_secs: Option<u64>,
) -> bool {
    deep_idle
        && !ui_animating
        && !idle_trimmed
        && last_trim_elapsed_secs.is_none_or(|s| s >= 120)
}

fn effective_coverage_bounds(
    target_bounds: litewall_core::coverage::Rect,
) -> litewall_core::coverage::Rect {
    if litewall_win::taskbar::is_taskbar_auto_hide_enabled() {
        return target_bounds;
    }
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    let rc = RECT {
        left: target_bounds.left,
        top: target_bounds.top,
        right: target_bounds.right,
        bottom: target_bounds.bottom,
    };
    let mon = unsafe { MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
        return target_bounds;
    }
    let work = litewall_core::coverage::Rect::new(
        mi.rcWork.left,
        mi.rcWork.top,
        mi.rcWork.right,
        mi.rcWork.bottom,
    );
    let clipped = litewall_core::coverage::clip(target_bounds, work);
    let target_area = litewall_core::coverage::area(target_bounds);
    let clipped_area = litewall_core::coverage::area(clipped);
    if target_area > 0 && clipped_area > 0 && clipped_area * 100 >= target_area * 85 {
        clipped
    } else {
        target_bounds
    }
}

impl Controller {
    pub fn create() -> Result<Box<Self>> {
        let directory = paths::data_directory()?;
        let (logical_cpus_raw, total_ram_mb) = litewall_win::session::system_cpu_and_ram();
        let logical_cpus = logical_cpus_raw.max(1);
        let preliminary_tier =
            if logical_cpus <= 2 || (total_ram_mb > 0 && total_ram_mb < 4096) {
                HardwareTier::Legacy
            } else if logical_cpus <= 4 || (total_ram_mb > 0 && total_ram_mb < 8192) {
                HardwareTier::Standard
            } else {
                HardwareTier::Modern
            };
        let initial_adaptive_profile =
            compute_adaptive_profile(preliminary_tier, AdaptiveMode::Auto, 0, false);
        let gpu_guard = fileio::read_json(&directory.join("gpu-safe-mode.json"), fileio::MESSAGE_LIMIT)
            .map(|doc| GpuCrashGuardState::from_json(&doc))
            .unwrap_or_default();
        SHUTDOWN_SIGNALED.store(false, Ordering::Release);
        {
            let mut box_q = inbox().lock().unwrap();
            box_q.msgs.clear();
            box_q.events.clear();
            box_q.wake_posted = false;
            box_q.hwnd = 0;
            box_q.taskbar_message = 0;
        }
        let shared_media = litewall_win::widget_providers::MediaSessionWorker::new();
        let shared_net = litewall_win::widget_providers::NetFeedWorker::new();
        let mut controller = Box::new(Self {
            window: HWND::default(),
            taskbar_message: 0,
            tray: RuntimeTray::new(),
            qos: ThreadQos::new(),
            hooks: Vec::new(),
            power_notifications: Vec::new(),
            wts: false,
            memory_low: None,
            memory_high: None,
            memory_low_active: false,
            kernel_memory_low: false,
            soft_memory_recheck_at: None,
            last_memory_pressure: litewall_win::session::MemoryPressure::default(),
            memory_query_ok: false,
            memory_transitions: 0,
            saver_active: false,
            energy_saver_active: false,
            ac_dc: 255,
            session_gate: SessionGate::default(),
            resource_gate: ResourceGate::default(),
            policy: Policy::new(0),
            config: Config::default(),
            directory,
            targets: Vec::new(),
            media: None,
            preloader: WallpaperPreloader::new(),
            last_video: Json::object(),
            completed_counters: Json::object(),
            shell_process: None,
            topology: Topology::default(),
            generations: base_generations(),
            assignment_epoch: 1,
            next_host: 1,
            next_output_id: 0,
            next_incarnation: 0,
            topology_id: 0,
            output_ids: BTreeMap::new(),
            session_generation: 1,
            state: "starting".into(),
            error: String::new(),
            recovery_reason: String::new(),
            shutdown: false,
            disposed: false,
            rotations: BTreeMap::new(),
            playlists_mtime: None,
            last_playlists_check: None,
            rng: Rng::from_entropy(),
            started: Instant::now(),
            run_deadline: None,
            needs_rebuild: false,
            rebuild_at: None,
            suspended_restore: false,
            resource_restore: false,
            resource_retry_at: None,
            resource_retry_attempts: 0,
            visibility_dirty: true,
            coverage_msg_posted: false,
            gate_dirty: false,
            foreground: HWND::default(),
            notifications_sent: 0,
            unresolved_outputs: Vec::new(),
            recovery_attempts: 0,
            recovery_count: 0,
            last_ready_at: None,
            gpu_guard,
            gpu_stable_since: None,
            hotkeys: GlobalHotkeys::new(),
            mouse_trigger: GlobalMouseTrigger::new(),
            radial_capturing: false,
            foreground_app: String::new(),
            paused_by_app_rule: false,
            auto_switch_slot: String::new(),
            last_auto_switch_applied_slot: String::new(),
            last_auto_switch_check: None,
            in_auto_switch: false,
            available_update: litewall_win::updates::load_state().available,
            last_update_spawn: None,
            update_check_in_flight: false,
            taskbar_settings: TaskbarSettings::default(),
            taskbar: TaskbarController::new(),
            taskbar_hud_settings: TaskbarHudSettings::default(),
            taskbar_hud: TaskbarHudController::new(),
            taskbar_hud_dirty: false,
            smooth_hud_settle_until: None,
            smooth_hud_next_poll: None,
            top_bar_settings: TopBarSettings::default(),
            top_bar: TopBarController::with_shared_media(shared_media.clone()),
            top_bar_fs_mons: Vec::new(),
            top_bar_fs_checked: None,
            top_bar_fg_hwnd: 0,
            top_bar_fg_exe: String::new(),
            top_bar_fg_checked: None,
            top_bar_capturing: false,
            island_telemetry: litewall_core::taskbar_hud::TelemetrySample::default(),
            island_telemetry_at: None,
            island_telemetry_primed: false,
            cursor_settings: CursorSettings::default(),
            cursor: CursorController::new(),
            adaptive_tint_poster: String::new(),
            lock_screen_settings: LockScreenSettings::default(),
            lock_screen: LockScreenController::with_shared_workers(
                shared_media.clone(),
                shared_net.clone(),
            ),
            lock_media: None,
            lock_media_hosts: Vec::new(),
            lock_media_outputs: Vec::new(),
            lock_media_preview: false,
            lock_media_sw_retried: false,
            lock_media_source: None,
            last_idle_trim: None,
            telemetry: SystemTelemetry::new(),
            widgets_settings: WidgetsSettings::default(),
            widgets: DesktopWidgetsController::with_shared_workers(shared_media, shared_net),
            widgets_dirty: false,
            wallpaper_fps_sample: None,
            last_wallpaper_fps: 0.0,
            start_menu_settings: StartMenuSettings::default(),
            start_menu: StartMenuController::new(),
            shell_panels_settings: ShellPanelsSettings::default(),
            shell_panels: ShellPanelsController::new(),
            shell_panels_dirty: false,
            shell_panels_last_eval: None,
            explorer_settings: ExplorerSettings::default(),
            explorer: ExplorerController::new(),
            explorer_dirty: false,
            explorer_last_eval: None,
            radial_settings: RadialSettings::default(),
            radial: RadialOverlay::new(),
            radial_vis_dirty: false,
            radial_vis_dirty_at: None,
            radial_last_vis_eval: None,
            taskbar_dirty: false,
            taskbar_dirty_at: None,
            taskbar_last_eval: None,
            taskbar_recheck_until: None,
            taskbar_status_sig: (false, TapStatus::Disabled, 0, 0),
            last_taskbar_metrics_seq: 0,
            last_smooth_hud_widths: (0.0, 0.0),
            taskbar_recreate_times: VecDeque::new(),
            start_menu_dirty: false,
            start_menu_last_eval: None,
            start_menu_recheck_until: None,
            start_menu_status_sig: (false, TapStatus::Disabled, 0, 0),
            visibility_dirty_at: None,
            last_fullscreen_active: false,
            all_outputs_inhibited: false,
            all_outputs_true_fullscreen: false,
            last_ui_notify: None,
            last_status_persist: None,
            pending_poster_sync: None,
            pending_start_transition: None,
            boot_boost_until: None,
            post_boot_z_verify_at: None,
            hibernated: false,
            hibernate_due_at: None,
            hibernated_count: 0,
            adaptive_tier: preliminary_tier,
            adaptive_tier_verified: false,
            adaptive_governor: AdaptiveGovernor::new(),
            adaptive_profile: initial_adaptive_profile,
            last_gov_sample_at: None,
            last_gov_cpu_100ns: 0,
            last_gov_drops: 0,
            logical_cpus,
            remaining_tools_loaded: false,
            top_bar_loaded: false,
            deferred_tools_due: None,
            deferred_tint_due: None,
            tray_retry_at: None,
            tray_retry_attempts: 0,
            idle_trimmed: false,
            qos_deadline_until: None,
            verbose_hooks_active: true,
            hibernation_dirty: true,
            last_hibernation_check: None,
        });
        controller.initialize()?;
        Ok(controller)
    }

    fn initialize(&mut self) -> Result<()> {
        self.qos.set(QosMode::Deadline);
        let class = to_wide(CONTROLLER_CLASS);
        let title = to_wide("Lite Wallpaper controller");
        let module =
            unsafe { GetModuleHandleW(None) }.map_err(|_| Error::new("controller class"))?;
        let instance = windows::Win32::Foundation::HINSTANCE(module.0);
        let (big_icon, small_icon) = litewall_win::icon::load_app_icons(instance);
        let window_class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: PCWSTR(class.as_ptr()),
            hIcon: big_icon,
            hIconSm: small_icon,
            ..Default::default()
        };
        let atom = unsafe { RegisterClassExW(&window_class) };
        if atom == 0 && litewall_win::error::last_error() != 1410 {
            return Err(litewall_win::error::win32_error(
                "controller class",
                litewall_win::error::last_error(),
            ));
        }
        let taskbar = to_wide("TaskbarCreated");
        self.taskbar_message = unsafe { RegisterWindowMessageW(PCWSTR(taskbar.as_ptr())) };
        self.window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(class.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
        }
        .map_err(|_| {
            litewall_win::error::win32_error("controller window", litewall_win::error::last_error())
        })?;
        litewall_win::icon::apply_window_icons(self.window, big_icon, small_icon);
        {
            let mut box_q = inbox().lock().unwrap();
            box_q.hwnd = self.window.0 as isize;
            box_q.taskbar_message = self.taskbar_message;
        }
        self.wts = unsafe { WTSRegisterSessionNotification(self.window, 0) }.is_ok();
        require(self.wts, "session events")?;
        for guid in [
            GUID_CONSOLE_DISPLAY_STATE,
            GUID_POWER_SAVING_STATUS,
            GUID_ACDC_POWER_SOURCE,
        ] {
            let notification = hr(
                unsafe {
                    RegisterPowerSettingNotification(
                        HANDLE(self.window.0),
                        &guid,
                        DEVICE_NOTIFY_WINDOW_HANDLE,
                    )
                },
                "power events",
            )?;
            self.power_notifications.push(notification);
        }
        if let Ok(notification) = unsafe {
            RegisterPowerSettingNotification(
                HANDLE(self.window.0),
                &GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
        } {
            self.power_notifications.push(notification);
        }
        self.memory_low = Some(
            OwnedHandle::new(hr(
                unsafe { CreateMemoryResourceNotification(LowMemoryResourceNotification) },
                "controller resource notifications",
            )?)
            .ok_or_else(|| Error::new("controller resource notifications"))?,
        );
        self.memory_high = Some(
            OwnedHandle::new(hr(
                unsafe { CreateMemoryResourceNotification(HighMemoryResourceNotification) },
                "controller resource notifications",
            )?)
            .ok_or_else(|| Error::new("controller resource notifications"))?,
        );
        for range in litewall_win::event_hooks::BETA_SESSION_HOOKS {
            let hook = unsafe {
                SetWinEventHook(
                    range.first,
                    range.last,
                    None,
                    Some(event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if hook.0.is_null() {
                return Err(Error::new("foreground event subscriptions"));
            }
            self.hooks.push(hook);
        }
        self.session_snapshot(false);
        self.widgets
            .set_notify_target(self.window, WIDGETS_EVENT_MESSAGE);
        self.lock_screen
            .set_notify_target(self.window, LOCK_SCREEN_SYNC_DONE_MESSAGE);
        self.kickstart_shell_taps_early();
        Ok(())
    }

    /// Loads only Taskbar & Start Menu settings and kicks off asynchronous TAP attachment
    /// before wallpaper startup probes Explorer or starts GPU decode.
    fn kickstart_shell_taps_early(&mut self) {
        let tb_path = self.directory.join("taskbar.json");
        if tb_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&tb_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| TaskbarSettings::parse(&v))
            {
                self.taskbar_settings = parsed;
            }
        }
        if self.taskbar_settings.enabled || litewall_win::session::windows_build() >= 22000 {
            self.taskbar.apply(&self.taskbar_settings);
            if self.top_bar_settings.enabled {
                self.top_bar.refresh_work_areas_and_reposition();
            }
            self.taskbar_last_eval = Some(Instant::now());
            self.taskbar_status_sig = self.taskbar.status_signature();
            self.taskbar_recheck_until = if self.taskbar_settings.enabled
                && litewall_win::session::windows_build() >= 22000
                && self.taskbar_status_sig.2 == 0
            {
                Some(Instant::now() + Duration::from_secs(30))
            } else {
                None
            };
        }
        let sm_path = self.directory.join("start-menu.json");
        if sm_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&sm_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| StartMenuSettings::parse(&v))
            {
                self.start_menu_settings = parsed;
            }
        }
        if self.start_menu_settings.enabled || litewall_win::session::windows_build() >= 22000 {
            self.start_menu.apply(&self.start_menu_settings);
            self.start_menu_last_eval = Some(Instant::now());
            self.start_menu_status_sig = self.start_menu.status_signature();
            self.start_menu_recheck_until = if self.start_menu_settings.enabled
                && litewall_win::session::windows_build() >= 22000
                && self.start_menu_status_sig.2 == 0
            {
                Some(Instant::now() + Duration::from_secs(25))
            } else {
                None
            };
        }
        let tb_bar_path = self.directory.join("top-bar.json");
        if tb_bar_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&tb_bar_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| TopBarSettings::parse(&v))
            {
                self.top_bar_settings = parsed;
            }
        }
        self.top_bar
            .set_notify_target(self.window, TOP_BAR_EVENT_MSG);
        if self.top_bar_settings.enabled {
            let playing = self.config.active && !self.policy.has(PAUSED);
            self.top_bar.apply(&self.top_bar_settings, playing);
        }
        self.top_bar_loaded = true;
        let sp_path = self.directory.join("shell-panels.json");
        if sp_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&sp_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| ShellPanelsSettings::parse(&v))
            {
                self.shell_panels_settings = parsed;
            }
        }
        if self.shell_panels_settings.enabled {
            self.taskbar.set_flyout_glass(&self.shell_panels_settings);
            self.sync_shell_panels_island_integration();
            self.shell_panels.apply(&self.shell_panels_settings);
            self.shell_panels_last_eval = Some(Instant::now());
        } else {
            self.taskbar.set_flyout_glass(&self.shell_panels_settings);
            self.sync_shell_panels_island_integration();
        }
        let ex_path = self.directory.join("explorer.json");
        if ex_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&ex_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| ExplorerSettings::parse(&v))
            {
                self.explorer_settings = parsed;
            }
        }
        self.explorer
            .set_cabinet_notify(self.window, EXPLORER_EVENT_MSG);
        if self.explorer_settings.enabled {
            self.explorer.apply(&self.explorer_settings);
            self.explorer_last_eval = Some(Instant::now());
        }
    }

    fn sync_shell_panels_island_integration(&mut self) {
        let suppress = self.top_bar_settings.enabled
            && self.top_bar_settings.show_notifications
            && self.top_bar_settings.intercept_windows_toasts;
        self.shell_panels.set_island_integration(suppress);
    }

    fn load_remaining_desktop_tools(&mut self) {
        if self.remaining_tools_loaded {
            return;
        }
        self.remaining_tools_loaded = true;
        let rad_path = self.directory.join("radial-wheel.json");
        if rad_path.is_file() {
            if let Ok(parsed) =
                fileio::read_json(&rad_path, fileio::MESSAGE_LIMIT).and_then(|v| RadialSettings::parse(&v))
            {
                self.radial_settings = parsed;
            }
        }
        let hud_path = self.directory.join("taskbar-hud.json");
        if hud_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&hud_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| TaskbarHudSettings::parse(&v))
            {
                self.taskbar_hud_settings = parsed;
            }
        }
        let wgt_path = self.directory.join("widgets.json");
        if wgt_path.is_file() {
            match fileio::read_json(&wgt_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| WidgetsSettings::parse(&v))
            {
                Ok(mut parsed) => {
                    if parsed.migrate_legacy_default_clock(primary_logical_work_width()) {
                        let _ = fileio::write_json(&wgt_path, &parsed.json());
                    }
                    self.widgets_settings = parsed;
                }
                Err(_) => {
                    let backup = self.directory.join(format!("widgets.json.corrupt-{}", unsafe {
                        windows::Win32::System::SystemInformation::GetTickCount64()
                    }));
                    let _ = std::fs::copy(&wgt_path, backup);
                }
            }
        } else {
            self.widgets_settings = WidgetsSettings::default_centered(primary_logical_work_width());
        }
        if !self.top_bar_loaded {
            let tb_bar_path = self.directory.join("top-bar.json");
            if tb_bar_path.is_file() {
                if let Ok(parsed) = fileio::read_json(&tb_bar_path, fileio::MESSAGE_LIMIT)
                    .and_then(|v| TopBarSettings::parse(&v))
                {
                    self.top_bar_settings = parsed;
                }
            }
        }
        let cur_path = self.directory.join("cursor.json");
        if cur_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&cur_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| CursorSettings::parse(&v))
            {
                self.cursor_settings = parsed;
            }
        }
        CursorController::recover_if_dirty_unless_applying(self.cursor_settings.enabled);
        self.cursor
            .set_notify_target(self.window, CURSOR_EVENT_MSG);
        if self.cursor_settings.enabled {
            self.cursor.apply(&self.cursor_settings);
        }
        if !self.top_bar_loaded {
            self.top_bar
                .set_notify_target(self.window, TOP_BAR_EVENT_MSG);
            if self.top_bar_settings.enabled {
                let playing = self.config.active && !self.policy.has(PAUSED);
                self.top_bar.apply(&self.top_bar_settings, playing);
            }
            self.top_bar_loaded = true;
        }
        if self.deferred_tint_due.is_none() {
            self.sync_adaptive_wallpaper_tint();
        }
        let ls_path = self.directory.join("lock-screen.json");
        if ls_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&ls_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| LockScreenSettings::parse(&v))
            {
                self.lock_screen_settings = parsed;
            }
        }
        self.lock_screen.apply_settings(&self.lock_screen_settings);
        self.maybe_sync_lock_poster();
        self.sync_native_lock_engine();
        let _ = self.radial.init(self.window, &self.radial_settings);
        self.sync_radial_visibility();
        if self.taskbar_hud_settings.enabled {
            self.taskbar_hud_dirty = true;
        }
        if self.widgets_settings.any_active() {
            self.widgets_dirty = true;
        }
        self.sync_hotkeys();
    }

    fn hud_context(&self) -> HudTaskbarContext {
        let effective_style = if self.taskbar_settings.enabled {
            self.taskbar.effective_style().to_string()
        } else {
            "normal".to_string()
        };
        let bar_bounds = if self.taskbar_settings.enabled {
            self.taskbar.live_bar_bounds().1
        } else {
            Vec::new()
        };
        HudTaskbarContext {
            taskbar_enabled: self.taskbar_settings.enabled,
            effective_style,
            opacity: self.taskbar_settings.opacity,
            floating: self.taskbar_settings.floating,
            corner_radius: self.taskbar_settings.corner_radius.min(24) as u8,
            margin_x: self.taskbar_settings.margin_x.min(120) as u8,
            margin_y: self.taskbar_settings.margin_y.min(24) as u8,
            all_monitors: self.taskbar_settings.all_monitors,
            session_blocked: self.policy.has(SUSPENDING | LOCKED | policy::DISPLAY_OFF),
            bar_bounds,
            adaptive_frost: self.taskbar_settings.adaptive_frost,
            rim_intensity: self.taskbar_settings.rim_intensity,
        }
    }

    fn build_adaptive_directive(
        profile: &AdaptiveProfile,
        boot_boost: bool,
    ) -> litewall_media::session::AdaptiveDirective {
        litewall_media::session::AdaptiveDirective {
            render_scale_pct: profile.render_scale_pct,
            max_swapchain_size: profile.max_swapchain_size,
            adaptive_fps_cap: profile.adaptive_fps_cap,
            allow_crossfade: profile.allow_crossfade,
            media_eco_qos: profile.media_eco_qos,
            boot_boost,
        }
    }

    fn effective_hud_settings_for(
        settings: &TaskbarHudSettings,
        profile: &AdaptiveProfile,
    ) -> TaskbarHudSettings {
        let mut out = settings.clone();
        if profile.hud_min_refresh_ms > 0 {
            let min_ms = u16::try_from(profile.hud_min_refresh_ms).unwrap_or(u16::MAX);
            out.refresh_ms = out.refresh_ms.max(min_ms);
        }
        out
    }

    fn effective_hud_settings(&self) -> TaskbarHudSettings {
        let mut out =
            Self::effective_hud_settings_for(&self.taskbar_hud_settings, &self.adaptive_profile);
        if self.hibernated {
            out.refresh_ms = out.refresh_ms.max(2000);
        }
        out
    }

    fn recompute_adaptive_profile(&mut self, push_to_media: bool) {
        if let Some(tier) = self
            .media
            .as_ref()
            .and_then(|media| media.detected_hardware_tier())
        {
            self.adaptive_tier = tier;
            self.adaptive_tier_verified = true;
        }
        let mode = AdaptiveMode::parse(&self.config.settings.behavior.adaptive_mode);
        if mode == AdaptiveMode::Quality {
            self.adaptive_governor.reset();
        }
        let conserving = self.conserving();
        let next = compute_adaptive_profile(
            self.adaptive_tier,
            mode,
            self.adaptive_governor.level(),
            conserving,
        );
        let low_end_policy =
            self.adaptive_tier == HardwareTier::Legacy || mode == AdaptiveMode::Eco || conserving;
        litewall_win::comp_glass::set_low_end_policy(low_end_policy);
        self.top_bar.set_low_end_mode(low_end_policy);
        let threshold_changed =
            next.partial_occlusion_pct != self.adaptive_profile.partial_occlusion_pct;
        self.adaptive_profile = next;
        if threshold_changed {
            self.invalidate_all_coverage();
        }
        if push_to_media {
            if let Some(media) = &self.media {
                media.set_adaptive_directive(Self::build_adaptive_directive(
                    &self.adaptive_profile,
                    self.boot_boost_until.is_some(),
                ));
            }
        }
    }

    fn governor_sampling_active(&self) -> bool {
        self.media.is_some()
            && !self.shutdown
            && !self.hibernated
            && matches!(self.config.kind.as_str(), "video" | "gif")
            && self.boot_boost_until.is_none()
            && self.policy.eligible()
            && self
                .targets
                .iter()
                .any(|t| t.dynamic && !t.released && t.ready)
    }

    fn service_adaptive_governor(&mut self) {
        if !self.adaptive_tier_verified
            && self
                .media
                .as_ref()
                .and_then(|media| media.detected_hardware_tier())
                .is_some()
        {
            self.recompute_adaptive_profile(true);
        }
        if !self.governor_sampling_active() {
            self.last_gov_sample_at = None;
            return;
        }
        let now = Instant::now();
        let Some(prev_at) = self.last_gov_sample_at else {
            self.last_gov_sample_at = Some(now);
            self.last_gov_cpu_100ns = litewall_win::process::current_cpu_100ns();
            self.last_gov_drops = self
                .media
                .as_ref()
                .map(|media| media.governor_metrics().0)
                .unwrap_or(0);
            return;
        };
        let dt = now.duration_since(prev_at);
        if dt < Duration::from_secs(4) {
            return;
        }
        let cpu_100ns = litewall_win::process::current_cpu_100ns();
        let (drops, sw_decode) = self
            .media
            .as_ref()
            .map(|media| media.governor_metrics())
            .unwrap_or((0, false));
        let wall_100ns = (dt.as_nanos() / 100).max(1) as f64;
        let cpu_delta = cpu_100ns.saturating_sub(self.last_gov_cpu_100ns) as f64;
        let process_cpu_pct =
            ((cpu_delta / (wall_100ns * f64::from(self.logical_cpus.max(1)))) * 100.0) as f32;
        let drop_delta = drops.saturating_sub(self.last_gov_drops);
        self.last_gov_sample_at = Some(now);
        self.last_gov_cpu_100ns = cpu_100ns;
        self.last_gov_drops = drops;

        let mode = AdaptiveMode::parse(&self.config.settings.behavior.adaptive_mode);
        let prev_level = self.adaptive_governor.level();
        let next_level = self.adaptive_governor.observe(
            process_cpu_pct,
            drop_delta,
            sw_decode,
            self.adaptive_tier,
            mode,
        );
        if next_level != prev_level {
            self.recompute_adaptive_profile(true);
            self.notify_ui();
        }
    }

    fn sync_taskbar_hud(&mut self, poll: bool) {
        if self.shutdown || self.lock_screen.is_active() {
            if self.lock_screen.is_active() && self.taskbar_hud_settings.enabled {
                self.taskbar_hud_dirty = true;
            }
            return;
        }
        self.taskbar_hud_dirty = false;
        let ctx = self.hud_context();
        let effective = self.effective_hud_settings();
        self.taskbar_hud.sync_with_telemetry(
            &effective,
            &ctx,
            &mut self.telemetry,
            poll,
        );
        if self.taskbar_settings.enabled && self.taskbar_settings.style == "islands" {
            let (sw_l, sw_r) = self.taskbar_hud.desired_smooth_widths(&effective, &ctx);
            if (sw_l - self.last_smooth_hud_widths.0).abs() >= 1.0
                || (sw_r - self.last_smooth_hud_widths.1).abs() >= 1.0
            {
                self.last_smooth_hud_widths = (sw_l, sw_r);
                self.taskbar.set_smooth_hud_widths(sw_l, sw_r);
                self.taskbar.apply(&self.taskbar_settings);
                if self.top_bar_settings.enabled {
                    self.top_bar.refresh_work_areas_and_reposition();
                }
                self.sync_shell_panels_island_integration();
                self.shell_panels.apply(&self.shell_panels_settings);
                self.start_menu.apply(&self.start_menu_settings);
            }
        }
    }

    fn current_wallpaper_fps(&mut self) -> f32 {
        if self.state != "video" || self.policy.has(PAUSED | SUSPENDING | LOCKED | FULLSCREEN) {
            self.wallpaper_fps_sample = None;
            self.last_wallpaper_fps = 0.0;
            return 0.0;
        }
        if let Some(ref media) = self.media {
            let snap = media.snapshot(false);
            let presents = snap
                .get("counters")
                .and_then(|c| c.num_field("presents"))
                .unwrap_or(0.0) as u64;
            let now = Instant::now();
            if let Some((prev_p, prev_t)) = self.wallpaper_fps_sample {
                let dt = now.duration_since(prev_t).as_secs_f32();
                if dt >= 0.4 {
                    if presents >= prev_p {
                        self.last_wallpaper_fps = ((presents - prev_p) as f32 / dt).clamp(0.0, 240.0);
                    }
                    self.wallpaper_fps_sample = Some((presents, now));
                }
            } else {
                self.wallpaper_fps_sample = Some((presents, now));
                let cap = self.config.settings.fps_cap;
                self.last_wallpaper_fps = if cap > 0 { cap as f32 } else { 60.0 };
            }
            self.last_wallpaper_fps
        } else {
            0.0
        }
    }

    fn foreground_is_desktop(&self) -> bool {
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() || is_desktop_shell_overlay(fg) {
            return true;
        }
        let mut class = [0u16; 64];
        let len = unsafe { GetClassNameW(fg, &mut class) };
        if len <= 0 {
            return false;
        }
        let cname = strings::to_utf8_lossy(&class[..len as usize]);
        matches!(cname.as_str(), "Progman" | "WorkerW" | "SHELLDLL_DefView")
    }

    fn active_poster_path(&self) -> String {
        if !self.config.poster.is_empty() {
            return self.config.poster.clone();
        }
        self.config
            .assignments
            .first()
            .map(|a| a.poster.clone())
            .unwrap_or_default()
    }

    fn sync_widgets(&mut self, force_redraw: bool) {
        if self.shutdown || self.lock_screen.is_active() {
            if self.lock_screen.is_active() && self.widgets_settings.any_active() {
                self.widgets_dirty = true;
            }
            return;
        }
        self.widgets_dirty = false;
        let session_blocked = self.policy.has(SUSPENDING | LOCKED | policy::DISPLAY_OFF);
        let light_theme = system_uses_light_theme();
        let fps = self.current_wallpaper_fps();
        let fg_desk = self.foreground_is_desktop();
        let poster = self.active_poster_path();
        self.widgets.sync(
            &self.widgets_settings,
            &mut self.telemetry,
            session_blocked,
            light_theme,
            fps,
            &self.state,
            fg_desk,
            &poster,
            force_redraw,
        );
        if self.widgets.take_updates(&mut self.widgets_settings) {
            let _ = fileio::write_json(
                &self.directory.join("widgets.json"),
                &self.widgets_settings.json(),
            );
            self.notify_ui();
            self.persist_status_throttled();
        }
    }

    fn sync_taskbar(&mut self) {
        self.taskbar_dirty = false;
        if self.shutdown {
            return;
        }
        let ctx = self.hud_context();
        let eff_hud = self.effective_hud_settings();
        let (sw_l, sw_r) = self.taskbar_hud.desired_smooth_widths(&eff_hud, &ctx);
        self.last_smooth_hud_widths = (sw_l, sw_r);
        self.taskbar.set_smooth_hud_widths(sw_l, sw_r);
        self.taskbar.apply(&self.taskbar_settings);
        if self.top_bar_settings.enabled {
            self.top_bar.refresh_work_areas_and_reposition();
        }
        self.taskbar_last_eval = Some(Instant::now());
        let sig = self.taskbar.status_signature();
        if sig.2 > 0 || !self.taskbar_settings.enabled {
            self.taskbar_recheck_until = None;
        }
        if sig != self.taskbar_status_sig {
            self.taskbar_status_sig = sig;
            self.notify_ui();
            self.persist_status_throttled();
        }
        if self.taskbar_hud_settings.enabled {
            self.sync_taskbar_hud(false);
        }
    }

    fn sync_start_menu(&mut self) {
        self.start_menu_dirty = false;
        if self.shutdown {
            return;
        }
        self.start_menu.apply(&self.start_menu_settings);
        self.start_menu_last_eval = Some(Instant::now());
        let sig = self.start_menu.status_signature();
        if sig.2 > 0 || !self.start_menu_settings.enabled {
            self.start_menu_recheck_until = None;
        }
        if sig != self.start_menu_status_sig {
            self.start_menu_status_sig = sig;
            self.notify_ui();
            self.persist_status_throttled();
        }
    }

    fn sync_shell_panels(&mut self) {
        self.shell_panels_dirty = false;
        if self.shutdown {
            return;
        }
        self.taskbar.set_flyout_glass(&self.shell_panels_settings);
        self.shell_panels.apply(&self.shell_panels_settings);
        self.shell_panels_last_eval = Some(Instant::now());
    }

    fn sync_explorer(&mut self) {
        self.explorer_dirty = false;
        if self.shutdown {
            return;
        }
        self.explorer.apply(&self.explorer_settings);
        self.explorer_last_eval = Some(Instant::now());
    }

    fn sync_radial_visibility(&mut self) {
        self.radial_vis_dirty = false;
        self.radial_vis_dirty_at = None;
        if self.shutdown || !self.radial_settings.enabled {
            return;
        }
        let own_pid = unsafe { GetCurrentProcessId() };
        self.radial
            .sync_visibility(own_pid, exclusive_d3d_fullscreen_active());
        self.radial_last_vis_eval = Some(Instant::now());
    }

    fn sync_hotkeys(&mut self) {
        if self.window.0.is_null() {
            self.hotkeys.unregister();
            self.mouse_trigger.unregister();
            return;
        }
        let wallpaper_hk = self.config.settings.behavior.hotkeys;
        let b = &self.config.settings.behavior;
        let radial_spec = (!self.radial_capturing && self.radial_settings.enabled)
            .then_some(self.radial_settings.hotkey.as_str());
        let lock_spec = self
            .lock_screen_settings
            .live_standby_enabled
            .then_some(self.lock_screen_settings.hotkey.as_str());
        let top_bar_spec = (!self.top_bar_capturing
            && self.top_bar_settings.enabled
            && !self.top_bar_settings.hotkey.trim().is_empty())
        .then_some(self.top_bar_settings.hotkey.as_str());
        self.hotkeys.register_bindings_all(
            self.window,
            wallpaper_hk,
            [
                b.hotkey_pause.as_str(),
                b.hotkey_mute.as_str(),
                b.hotkey_next.as_str(),
                b.hotkey_prev.as_str(),
            ],
            radial_spec,
            lock_spec,
            top_bar_spec,
        );
        let mouse_binding = radial_spec.and_then(parse_trigger_binding);
        self.mouse_trigger.sync(self.window, mouse_binding.as_ref());
    }

    fn ensure_topology_outputs(&self) -> Vec<OutputMapping> {
        if !self.topology.outputs.is_empty() {
            self.topology.outputs.clone()
        } else {
            inspect_topology(false).outputs
        }
    }

    fn resolve_command_target(
        &self,
        outputs: &[OutputMapping],
        output: &str,
        identity: &str,
    ) -> (String, String) {
        if output.is_empty() {
            return (String::new(), String::new());
        }
        let sole = output == PRIMARY_TARGET;
        if let Some(mapping) = resolve_target(output, identity, outputs, sole) {
            return (mapping.monitor.clone(), mapping.stable_identity.clone());
        }
        if output == PRIMARY_TARGET {
            if let Some(target) = self
                .targets
                .iter()
                .find(|t| t.mapping.primary)
                .or_else(|| (self.targets.len() == 1).then(|| &self.targets[0]))
            {
                return (
                    target.mapping.monitor.clone(),
                    target.mapping.stable_identity.clone(),
                );
            }
        }
        (output.to_string(), identity.to_string())
    }

    fn heal_current_config(&mut self, outputs: &[OutputMapping]) -> bool {
        heal_config_assignments(&mut self.config, outputs)
    }

    fn current_auto_switch_slot_key(&self) -> String {
        let mode = self.config.settings.behavior.auto_switch_mode.as_str();
        if mode == "off" {
            return String::new();
        }
        let is_light = system_uses_light_theme();
        let (hour, _m, _s) = local_hour_minute();
        let slot = Self::auto_switch_slot_name(&self.config.settings.behavior, is_light, hour);
        if slot.is_empty() {
            String::new()
        } else {
            format!("{mode}:{slot}")
        }
    }

    fn record_manual_auto_switch_slot(&mut self) {
        if !self.in_auto_switch {
            self.last_auto_switch_applied_slot = self.current_auto_switch_slot_key();
        }
    }

    fn switch_to_named_playlist(&mut self, playlist_id: &str) -> bool {
        let Ok(lists) = playlists::load_playlists() else {
            return false;
        };
        let Some(pl) = lists.iter().find(|p| p.id == playlist_id && !p.items.is_empty()) else {
            return false;
        };
        let mut cmd = Command::default();
        cmd.verb = "playlist".into();
        cmd.playlist = pl.id.clone();
        self.execute(cmd, None).bool_field("ok") == Some(true)
    }

    fn advance_playlists_for_trigger(&mut self, trigger: &str) {
        if !self.config.active || self.config.assignments.is_empty() {
            return;
        }
        let Ok(lists) = playlists::load_playlists() else {
            return;
        };
        let mut changed = false;
        let mut switched_path = String::new();
        let mut assignments = self.config.assignments.clone();
        for assignment in &mut assignments {
            if assignment.playlist.is_empty() {
                continue;
            }
            let Some(pl) = lists.iter().find(|p| p.id == assignment.playlist) else {
                continue;
            };
            let should_advance = match trigger {
                "startup" => pl.should_rotate_on_startup(),
                "logon" => pl.should_rotate_on_logon(),
                _ => false,
            };
            if !should_advance || pl.items.len() < 2 {
                continue;
            }
            let next_idx = if pl.shuffle {
                (self.rng.next_u64() as usize) % pl.items.len()
            } else {
                (assignment.playlist_index + 1) % pl.items.len()
            };
            let next_path = pl.items[next_idx].clone();
            if !std::path::Path::new(&next_path).is_file() {
                continue;
            }
            assignment.playlist_index = next_idx;
            assignment.path = next_path.clone();
            if infer_media_kind(&next_path) == "video" {
                let p = self.resolve_library_poster(&next_path);
                if !p.is_empty() {
                    assignment.poster = p;
                }
            } else {
                assignment.poster = next_path.clone();
            }
            switched_path = next_path;
            changed = true;
        }
        if changed {
            self.config.assignments = assignments;
            if let Some(first) = self.config.assignments.first() {
                self.config.path = first.path.clone();
                self.config.poster = first.poster.clone();
                self.config.kind = infer_media_kind(&first.path).into();
            }
            self.persist_config();
            if !switched_path.is_empty() {
                self.apply_linked_widget_preset(&switched_path);
            }
            if trigger == "logon" {
                let _ = self.try_hot_swap_media();
            }
        }
    }

    fn apply_named_widget_preset(&mut self, name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let path = self.directory.join("widget-presets.json");
        let Ok(store) = fileio::read_json(&path, fileio::MESSAGE_LIMIT)
            .and_then(|v| WidgetPresetStore::parse(&v))
        else {
            return false;
        };
        let Some(preset) = store.find(trimmed) else {
            return false;
        };
        self.widgets_settings.widgets = preset.widgets.clone();
        self.widgets_settings.enabled = !self.widgets_settings.widgets.is_empty();
        let _ = fileio::write_json(
            &self.directory.join("widgets.json"),
            &self.widgets_settings.json(),
        );
        self.sync_widgets(true);
        true
    }

    fn find_linked_widget_preset(library: &Json, wallpaper_path: &str) -> Option<String> {
        let entries = library
            .get("items")
            .and_then(Json::as_array)
            .or_else(|| library.as_array())?;
        let target_norm = Self::normalized_path_str(wallpaper_path);
        let name = entries
            .iter()
            .find(|item| {
                item.get("path")
                    .and_then(Json::as_str)
                    .is_some_and(|p| Self::normalized_path_str(p).eq_ignore_ascii_case(&target_norm))
            })
            .and_then(|item| item.get("widget_preset"))
            .and_then(Json::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        (!name.is_empty()).then_some(name)
    }

    fn should_apply_linked_widget_preset(prev_path: &str, new_path: &str) -> bool {
        !prev_path.is_empty()
            && !new_path.is_empty()
            && !prev_path.eq_ignore_ascii_case(new_path)
    }

    fn apply_linked_widget_preset_on_switch(&mut self, prev_path: &str, wallpaper_path: &str) {
        if !Self::should_apply_linked_widget_preset(prev_path, wallpaper_path) {
            return;
        }
        self.apply_linked_widget_preset(wallpaper_path);
    }

    fn apply_linked_widget_preset(&mut self, wallpaper_path: &str) {
        if wallpaper_path.is_empty() {
            return;
        }
        let Ok(library) = playlists::read_library() else {
            return;
        };
        if let Some(preset_name) = Self::find_linked_widget_preset(&library, wallpaper_path) {
            let _ = self.apply_named_widget_preset(&preset_name);
        }
    }

    fn find_library_poster_in_doc(library: &Json, target_path: &str) -> Option<String> {
        let items = library
            .get("items")
            .and_then(Json::as_array)
            .or_else(|| library.as_array())?;
        let target_abs = Self::normalized_path_str(target_path);
        for item in items {
            let matches_path = item
                .get("path")
                .and_then(Json::as_str)
                .is_some_and(|p| Self::normalized_path_str(p).eq_ignore_ascii_case(&target_abs))
                || item
                    .get("prepared_path")
                    .and_then(Json::as_str)
                    .filter(|p| !p.is_empty())
                    .is_some_and(|p| {
                        Self::normalized_path_str(p).eq_ignore_ascii_case(&target_abs)
                    });
            if matches_path {
                if let Some(poster) = item.get("poster").and_then(Json::as_str) {
                    if !poster.is_empty() && std::path::Path::new(poster).is_file() {
                        return Some(poster.to_string());
                    }
                }
            }
        }
        None
    }

    fn resolve_library_poster(&self, target_path: &str) -> String {
        let Ok(library) = playlists::read_library() else {
            return String::new();
        };
        Self::find_library_poster_in_doc(&library, target_path).unwrap_or_default()
    }

    fn resolve_fallback_poster_source(
        data_dir: &std::path::Path,
        library: Option<&Json>,
        assignment_path: &str,
        assignment_poster: &str,
    ) -> Option<std::path::PathBuf> {
        let kind = infer_media_kind(assignment_path);
        if kind == "web" {
            return (!assignment_poster.is_empty()
                && std::path::Path::new(assignment_poster).is_file())
            .then(|| std::path::PathBuf::from(assignment_poster));
        }
        if !assignment_poster.is_empty() && std::path::Path::new(assignment_poster).is_file() {
            return Some(std::path::PathBuf::from(assignment_poster));
        }
        if kind != "video"
            && !assignment_path.is_empty()
            && std::path::Path::new(assignment_path).is_file()
        {
            return Some(std::path::PathBuf::from(assignment_path));
        }
        if let Some(lib) = library {
            if let Some(p) = Self::find_library_poster_in_doc(lib, assignment_path) {
                return Some(std::path::PathBuf::from(p));
            }
        }
        if !assignment_poster.is_empty() {
            if let Some(name) = std::path::Path::new(assignment_poster)
                .file_name()
                .and_then(|n| n.to_str())
            {
                if name.len() > 7 && name[..7].eq_ignore_ascii_case("poster-") {
                    let stripped = &name[7..];
                    for folder in ["Prepared", "Library"] {
                        let candidate = data_dir.join(folder).join(stripped);
                        if candidate.is_file() {
                            return Some(candidate);
                        }
                    }
                }
            }
        }
        None
    }

    fn heal_poster_path(
        &self,
        media_path: &str,
        poster_path: &mut String,
        library: Option<&Json>,
    ) -> bool {
        let kind = infer_media_kind(media_path);
        if kind == "web" {
            return false;
        }
        if !poster_path.is_empty() && std::path::Path::new(poster_path.as_str()).is_file() {
            return false;
        }
        let Some(src) = Self::resolve_fallback_poster_source(
            &self.directory,
            library,
            media_path,
            poster_path,
        ) else {
            return false;
        };
        if imaging::validate_image(&src).is_err() {
            return false;
        }
        if kind != "video" && src == std::path::Path::new(media_path) {
            *poster_path = media_path.to_string();
            return true;
        }
        let Ok(poster_dir) = paths::poster_directory() else {
            return false;
        };
        let existing_in_poster_dir = if !poster_path.is_empty() {
            let p = std::path::Path::new(poster_path.as_str());
            p.parent() == Some(poster_dir.as_path())
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| name.len() > 7 && name[..7].eq_ignore_ascii_case("poster-"))
        } else {
            false
        };
        if existing_in_poster_dir {
            let target = std::path::PathBuf::from(poster_path.as_str());
            if fileio::create_parent(&target).is_ok() && fileio::copy_file(&src, &target).is_ok() {
                return true;
            }
            return false;
        }
        let ext = src
            .extension()
            .map(|value| value.to_string_lossy().to_string())
            .unwrap_or_else(|| "png".into());
        let id = if src.parent().is_some_and(|parent| {
            parent == self.directory.join("Library") || parent == self.directory.join("Prepared")
        }) && src.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"))
            && src
                .file_stem()
                .is_some_and(|stem| stem.to_string_lossy().len() == 38)
        {
            src.file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
                .unwrap_or_else(guid_string)
        } else {
            guid_string()
        };
        let target = poster_dir.join(format!("poster-{id}.{ext}"));
        if fileio::create_parent(&target).is_ok() && fileio::copy_file(&src, &target).is_ok() {
            *poster_path = target.to_string_lossy().to_string();
            return true;
        }
        false
    }

    fn heal_config_posters(&mut self) -> bool {
        let library = playlists::read_library().ok();
        let mut changed = false;
        if !self.config.path.is_empty() {
            let media_path = self.config.path.clone();
            let mut poster = self.config.poster.clone();
            if self.heal_poster_path(&media_path, &mut poster, library.as_ref()) {
                self.config.poster = poster;
                changed = true;
            }
        }
        let mut healed_assignments = Vec::new();
        for assignment in &self.config.assignments {
            let mut poster = assignment.poster.clone();
            if self.heal_poster_path(&assignment.path, &mut poster, library.as_ref()) {
                healed_assignments.push((assignment.monitor.clone(), poster));
            }
        }
        for (monitor, poster) in healed_assignments {
            if let Some(assignment) = self
                .config
                .assignments
                .iter_mut()
                .find(|a| a.monitor == monitor)
            {
                assignment.poster = poster;
                changed = true;
            }
        }
        if self.config.poster.is_empty()
            || !std::path::Path::new(&self.config.poster).is_file()
        {
            if let Some(first_poster) = self
                .config
                .assignments
                .first()
                .map(|a| a.poster.clone())
                .filter(|p| !p.is_empty() && std::path::Path::new(p).is_file())
            {
                self.config.poster = first_poster;
                changed = true;
            }
        }
        if changed {
            self.adaptive_tint_poster.clear();
        }
        changed
    }

    fn handle_hotkey_action(&mut self, action: HotkeyAction) {
        match action {
            HotkeyAction::PauseResume => self.tray_action(TrayAction::PauseResume as u32),
            HotkeyAction::MuteToggle => self.tray_action(TrayAction::MuteToggle as u32),
            HotkeyAction::NextWallpaper => self.tray_action(TrayAction::Next as u32),
            HotkeyAction::PrevWallpaper => self.tray_action(TrayAction::Previous as u32),
            HotkeyAction::RadialMenu => {
                if !self.lock_screen.is_active() {
                    let own_pid = unsafe { GetCurrentProcessId() };
                    self.radial
                        .toggle_at_cursor_checked(own_pid, exclusive_d3d_fullscreen_active());
                }
            }
            HotkeyAction::LockScreen => {
                if !self.lock_screen.is_active() {
                    self.activate_lock_screen(false);
                }
            }
            HotkeyAction::TopBar => {
                if !self.lock_screen.is_active() {
                    self.top_bar.toggle_by_hotkey();
                }
            }
        }
    }

    fn auto_switch_deadline(&self) -> Option<Instant> {
        if !self.config.active || self.config.settings.behavior.auto_switch_mode != "schedule" {
            return None;
        }
        let (_h, m, s) = local_hour_minute();
        let elapsed_secs = u64::from(m.min(59)) * 60 + u64::from(s.min(59));
        let secs_to_next_hour = 3600u64.saturating_sub(elapsed_secs).max(1);
        Some(Instant::now() + Duration::from_secs(secs_to_next_hour))
    }

    fn auto_switch_slot_name(
        behavior: &litewall_core::settings::BehaviorSettings,
        is_light: bool,
        hour: u8,
    ) -> &'static str {
        match behavior.auto_switch_mode.as_str() {
            "theme" => {
                if is_light {
                    "light"
                } else {
                    "dark"
                }
            }
            "schedule" => {
                let h = hour % 24;
                let day = behavior.day_hour.min(23);
                let night = behavior.night_hour.min(23);
                let is_day = if day == night {
                    true
                } else if day < night {
                    h >= day && h < night
                } else {
                    h >= day || h < night
                };
                if is_day {
                    "day"
                } else {
                    "night"
                }
            }
            _ => "",
        }
    }

    fn normalized_path_str(raw: &str) -> String {
        paths::absolute(std::path::Path::new(raw))
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| raw.to_string())
    }

    fn apply_startup_auto_switch(&mut self) {
        if !self.config.active || self.config.settings.behavior.auto_switch_mode == "off" {
            self.auto_switch_slot.clear();
            self.last_auto_switch_applied_slot.clear();
            return;
        }
        self.last_auto_switch_check = Some(Instant::now());
        let is_light = system_uses_light_theme();
        let (hour, _m, _s) = local_hour_minute();
        let behavior = self.config.settings.behavior.clone();
        let slot_name = Self::auto_switch_slot_name(&behavior, is_light, hour);
        self.auto_switch_slot = slot_name.into();
        let slot_key = if slot_name.is_empty() {
            String::new()
        } else {
            format!("{}:{slot_name}", behavior.auto_switch_mode)
        };
        self.last_auto_switch_applied_slot = slot_key;
        let slot_pl = match slot_name {
            "day" | "light" => behavior.day_playlist.as_str(),
            "night" | "dark" => behavior.night_playlist.as_str(),
            _ => "",
        };
        if !slot_pl.is_empty() && self.switch_to_named_playlist(slot_pl) {
            return;
        }
        let Some((target_path, target_poster)) =
            litewall_core::settings::evaluate_auto_switch(&behavior, is_light, hour)
        else {
            return;
        };
        let target_path = target_path.to_string();
        let mut target_poster = target_poster.to_string();
        let target_abs = Self::normalized_path_str(&target_path);
        let all_already_match = Self::normalized_path_str(&self.config.path)
            .eq_ignore_ascii_case(&target_abs)
            && self
                .config
                .assignments
                .iter()
                .all(|a| Self::normalized_path_str(&a.path).eq_ignore_ascii_case(&target_abs));
        if all_already_match {
            return;
        }
        let Ok(abs_path) = paths::absolute(std::path::Path::new(&target_path)) else {
            return;
        };
        if abs_path.to_string_lossy().starts_with(r"\\") || !abs_path.is_file() {
            return;
        }
        let kind = infer_media_kind(&target_path);
        if kind == "video"
            && (target_poster.is_empty() || !std::path::Path::new(&target_poster).is_file())
        {
            target_poster = self.resolve_library_poster(&target_path);
        }
        let next_poster = if kind == "video" {
            if target_poster.is_empty() {
                return;
            }
            let Ok(abs_poster) = paths::absolute(std::path::Path::new(&target_poster)) else {
                return;
            };
            if imaging::validate_image(&abs_poster).is_err() {
                return;
            }
            abs_poster.to_string_lossy().to_string()
        } else {
            if imaging::validate_image(&abs_path).is_err() {
                return;
            }
            abs_path.to_string_lossy().to_string()
        };
        self.config.kind = kind.into();
        self.config.path = abs_path.to_string_lossy().to_string();
        self.config.poster = next_poster.clone();
        if self.config.monitor_mode == "per-monitor" && self.config.assignments.len() > 1 {
            for assignment in &mut self.config.assignments {
                assignment.path = self.config.path.clone();
                assignment.poster = next_poster.clone();
                assignment.playlist.clear();
                assignment.playlist_index = 0;
            }
        } else {
            self.config.assignments.clear();
        }
        self.persist_config();
    }

    fn service_auto_switch(&mut self, trigger: AutoSwitchTrigger) {
        if self.shutdown || !self.config.active {
            self.auto_switch_slot.clear();
            self.last_auto_switch_applied_slot.clear();
            return;
        }
        let mode = self.config.settings.behavior.auto_switch_mode.clone();
        if mode == "off" {
            self.auto_switch_slot.clear();
            self.last_auto_switch_applied_slot.clear();
            return;
        }
        if trigger == AutoSwitchTrigger::Periodic
            && self
                .last_auto_switch_check
                .is_some_and(|at| at.elapsed() < Duration::from_secs(15))
        {
            return;
        }
        self.last_auto_switch_check = Some(Instant::now());
        let is_light = system_uses_light_theme();
        let (hour, _m, _s) = local_hour_minute();
        let behavior = self.config.settings.behavior.clone();
        let slot_name = Self::auto_switch_slot_name(&behavior, is_light, hour);
        self.auto_switch_slot = slot_name.into();
        let slot_key = if slot_name.is_empty() {
            String::new()
        } else {
            format!("{mode}:{slot_name}")
        };
        if trigger != AutoSwitchTrigger::UserConfigChanged
            && !slot_key.is_empty()
            && self.last_auto_switch_applied_slot == slot_key
        {
            return;
        }
        let slot_pl = match slot_name {
            "day" | "light" => behavior.day_playlist.as_str(),
            "night" | "dark" => behavior.night_playlist.as_str(),
            _ => "",
        };
        if !slot_pl.is_empty() && self.switch_to_named_playlist(slot_pl) {
            self.last_auto_switch_applied_slot = slot_key;
            return;
        }
        let Some((target_path, target_poster)) =
            litewall_core::settings::evaluate_auto_switch(&behavior, is_light, hour)
        else {
            self.last_auto_switch_applied_slot = slot_key;
            return;
        };
        let target_path = target_path.to_string();
        let mut target_poster = target_poster.to_string();
        if !std::path::Path::new(&target_path).is_file() {
            return;
        }
        let kind = infer_media_kind(&target_path);
        if kind == "video"
            && (target_poster.is_empty() || !std::path::Path::new(&target_poster).is_file())
        {
            target_poster = self.resolve_library_poster(&target_path);
        }
        if kind == "video"
            && (target_poster.is_empty() || !std::path::Path::new(&target_poster).is_file())
        {
            return;
        }
        if kind != "video" && target_poster.is_empty() {
            target_poster = target_path.clone();
        }
        self.last_auto_switch_applied_slot = slot_key;
        let target_abs = Self::normalized_path_str(&target_path);
        let already_matches = Self::normalized_path_str(&self.config.path)
            .eq_ignore_ascii_case(&target_abs)
            && self
                .config
                .assignments
                .iter()
                .all(|a| Self::normalized_path_str(&a.path).eq_ignore_ascii_case(&target_abs));
        if already_matches {
            return;
        }
        self.in_auto_switch = true;
        if self.config.monitor_mode == "per-monitor" && self.config.assignments.len() > 1 {
            let mut next_assignments = self.config.assignments.clone();
            for assignment in &mut next_assignments {
                assignment.path = target_path.clone();
                assignment.poster = target_poster.clone();
                assignment.playlist.clear();
                assignment.playlist_index = 0;
            }
            let mut assign = Command::default();
            assign.verb = "assign".into();
            assign.assignments = next_assignments;
            assign.monitor_mode = self.config.monitor_mode.clone();
            let _ = self.execute_inner(assign, None);
        } else {
            let mut command = Command::default();
            command.verb = match kind {
                "gif" => "set-gif",
                "image" => "set-image",
                _ => "set-video",
            }
            .into();
            command.path = target_path;
            command.poster = target_poster;
            command.fit = self.config.fit.clone();
            command.monitor_mode = self.config.monitor_mode.clone();
            command.output = String::new();
            command.settings = self.config.settings.clone();
            let _ = self.execute_inner(command, None);
        }
        self.in_auto_switch = false;
    }

    fn notify_ui(&mut self) {
        if self
            .last_ui_notify
            .is_some_and(|t| t.elapsed() < Duration::from_millis(200))
        {
            return;
        }
        let name = to_wide(CONTROL_CLASS);
        if let Ok(window) = unsafe { FindWindowW(PCWSTR(name.as_ptr()), None) } {
            if !window.0.is_null() {
                let _ =
                    unsafe { PostMessageW(Some(window), UI_REFRESH_MESSAGE, WPARAM(0), LPARAM(0)) };
                self.last_ui_notify = Some(Instant::now());
                self.notifications_sent = self.notifications_sent.wrapping_add(1);
            }
        }
    }

    fn open_ui(&mut self) -> Result<()> {
        let cls = to_wide(CONTROL_CLASS);
        if let Ok(existing) = unsafe { FindWindowW(PCWSTR(cls.as_ptr()), None) } {
            if !existing.0.is_null() {
                unsafe {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(existing, Some(&mut pid));
                    if pid != 0 {
                        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                            pid,
                        );
                    }
                    let cmd = if IsIconic(existing).as_bool() {
                        windows::Win32::UI::WindowsAndMessaging::SW_RESTORE
                    } else {
                        windows::Win32::UI::WindowsAndMessaging::SW_SHOW
                    };
                    let _ = ShowWindow(existing, cmd);
                    let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(existing);
                }
                return Ok(());
            }
        }
        let exe = paths::executable()?;
        let ui = exe
            .parent()
            .map(|parent| parent.join("LiteWallpaper.exe"))
            .ok_or_else(|| Error::new("Runtime location"))?;
        let operation = to_wide("open");
        let file = to_wide(&ui.to_string_lossy());
        let directory = to_wide(
            &ui.parent()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default(),
        );
        let result = unsafe {
            ShellExecuteW(
                Some(self.window),
                PCWSTR(operation.as_ptr()),
                PCWSTR(file.as_ptr()),
                None,
                PCWSTR(directory.as_ptr()),
                windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            )
        };
        let code = result.0 as isize;
        if code <= 32 {
            let win32_err = litewall_win::error::last_error();
            let policy_blocked =
                code == 5 || matches!(win32_err, 4551 | 1260 | 577);
            if policy_blocked {
                self.tray.notify_notice(
                    "Lite Wallpaper blocked by Windows policy",
                    "Smart App Control blocked unsigned LiteWallpaper.exe. Right-click this tray icon to Pause, Stop & restore, or Exit.",
                );
            }
        }
        require(code > 32, "Open Lite Wallpaper controls")
    }

    fn global_mask(&self) -> u32 {
        self.policy.gates
            & !(FULLSCREEN | DESKTOP_COVERED | INVALID_HOST | FOCUSED_APP | SAVER | APP_RULE)
    }

    fn foreground_app_focused(&self, foreground: HWND) -> bool {
        if foreground.0.is_null()
            || !unsafe { IsWindow(Some(foreground)) }.as_bool()
            || !unsafe { IsWindowVisible(foreground) }.as_bool()
            || unsafe { IsIconic(foreground) }.as_bool()
        {
            return false;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(foreground, Some(&mut pid));
        }
        if pid == unsafe { GetCurrentProcessId() } || is_desktop_shell_overlay(foreground) {
            return false;
        }
        let ex = unsafe { GetWindowLongPtrW(foreground, GWL_EXSTYLE) };
        if (ex & WS_EX_TRANSPARENT.0 as isize) != 0
            || ((ex & WS_EX_TOOLWINDOW.0 as isize) != 0 && (ex & WS_EX_APPWINDOW.0 as isize) == 0)
        {
            return false;
        }
        let mut class = [0u16; 128];
        let length = unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetClassNameW(foreground, &mut class)
        };
        if length <= 0 {
            return false;
        }
        let class = strings::to_utf8_lossy(&class[..length as usize]);
        !matches!(
            class.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "SHELLDLL_DefView"
                | "LiteWallpaperControl"
                | "QuietWallProductionHost"
                | "QuietWallRuntimeController"
                | "#32768"
                | "tooltips_class32"
        )
    }

    fn conserving(&self) -> bool {
        self.saver_active || self.energy_saver_active || self.ac_dc == 1
    }

    fn desktop_policy_mask_for(global: u32, local_mask: u32, lock_active: bool) -> u32 {
        let lock_pause = if lock_active { PAUSED } else { 0 };
        global | local_mask | lock_pause
    }

    fn desktop_policy_mask(&self, local_mask: u32) -> u32 {
        Self::desktop_policy_mask_for(
            self.global_mask(),
            local_mask,
            self.lock_screen.is_active(),
        )
    }

    fn publish_policy(&mut self, acknowledge: bool) {
        if self.shutdown {
            return;
        }
        let foreground = unsafe { GetForegroundWindow() };
        self.foreground = foreground;
        let own_pid = unsafe { GetCurrentProcessId() };
        let app_focused = self.foreground_app_focused(foreground);
        let conserving = self.conserving();
        let fg_exe = foreground_process_name(foreground).unwrap_or_default();
        self.foreground_app = fg_exe.clone();
        let exclusive_fs = exclusive_d3d_fullscreen_active();
        let multi_target = self.targets.len() > 1;
        let mut any_fullscreen = false;
        let mut any_app_rule = false;
        let mut unblock_occlusion = false;
        let mut became_visible = false;
        let mut changed = false;
        let prev_paused_by_app_rule = self.paused_by_app_rule;
        let mut releases = Vec::new();
        for index in 0..self.targets.len() {
            let target = &self.targets[index];
            if target.media.admission.read(false, None).gates & INVALID_HOST != 0 && !target.dynamic
            {
                continue;
            }
            let observation = observe_foreground(foreground, target.mapping.bounds_rect(), own_pid);
            let is_true_fs = (observation.valid && observation.fullscreen)
                || (exclusive_fs && (!multi_target || observation.valid));
            let full = observation.inhibits() || is_true_fs;
            any_fullscreen |= full;
            let app_rule = !fg_exe.is_empty()
                && litewall_core::settings::matches_pause_app(
                    &target.assignment.settings.behavior.pause_apps,
                    &fg_exe,
                );
            any_app_rule |= app_rule;
            let decision = output_policy(
                &target.assignment.settings.behavior,
                &litewall_core::output_policy::PolicyObservation {
                    fullscreen: full,
                    focused: app_focused,
                    conserving,
                    app_rule,
                },
            );
            let mask = self.desktop_policy_mask(decision.local);
            let target = &mut self.targets[index];
            target.local_mask = decision.local;
            target.fullscreen_inhibited = full;
            target.true_fullscreen = is_true_fs;
            target.media.admission.set_policy_gates(mask, None);
            if decision.release && !target.released {
                releases.push(index);
                continue;
            }
            if target.released {
                if !full {
                    self.needs_rebuild = true;
                    self.rebuild_at
                        .get_or_insert_with(|| Instant::now() + Duration::from_millis(200));
                } else {
                    let fullscreen = FULLSCREEN;
                    target
                        .media
                        .admission
                        .set_policy_gates(mask | fullscreen, None);
                }
                continue;
            }
            if target.dynamic {
                if let Some(media) = &self.media {
                    let old_mask = target.notified_mask;
                    let gates = target.media.admission.read(false, None).gates;
                    if !self.lock_screen.is_active()
                        && gates == 0
                        && (target.media.presentation_blocked()
                            || (old_mask != 0 && old_mask != u32::MAX))
                    {
                        unblock_occlusion = true;
                    }
                    if !self.lock_screen.is_active() && gates == 0 && old_mask != 0 {
                        became_visible = true;
                    }
                    if gates == 0 && old_mask != 0 && old_mask != u32::MAX {
                        target.coalescer.discover(now_us());
                    }
                    if acknowledge || target.notified_mask != gates {
                        let result =
                            media.set_output_gates(target.media.identity, gates, acknowledge);
                        if let Err(error) = result {
                            self.error = error.to_string();
                        }
                    }
                    if target.notified_mask != gates {
                        target.notified_mask = gates;
                        changed = true;
                    }
                }
            }
        }
        if !self.targets.is_empty() {
            let mut any_dyn = false;
            let mut all_inhibited = true;
            let mut all_true_fs = true;
            for target in &self.targets {
                if target.dynamic && !target.released {
                    any_dyn = true;
                    all_inhibited &= target.fullscreen_inhibited;
                    all_true_fs &= target.true_fullscreen;
                }
            }
            self.all_outputs_inhibited = any_dyn && all_inhibited;
            self.all_outputs_true_fullscreen = any_dyn && all_true_fs;
        } else if self.hibernated && self.targets.is_empty() {
            if !fg_exe.is_empty()
                && litewall_core::settings::matches_pause_app(
                    &self.config.settings.behavior.pause_apps,
                    &fg_exe,
                )
            {
                any_app_rule = true;
            }
            for assignment in &self.config.assignments {
                if !fg_exe.is_empty()
                    && litewall_core::settings::matches_pause_app(
                        &assignment.settings.behavior.pause_apps,
                        &fg_exe,
                    )
                {
                    any_app_rule = true;
                    break;
                }
            }
            let mut all_inhibited = !self.topology.outputs.is_empty();
            let mut all_true_fs = !self.topology.outputs.is_empty();
            for output in &self.topology.outputs {
                let obs = observe_foreground(foreground, output.bounds_rect(), own_pid);
                let is_true_fs = (obs.valid && obs.fullscreen)
                    || (exclusive_fs && (!multi_target || obs.valid));
                let is_inhibited = obs.inhibits() || is_true_fs;
                any_fullscreen |= is_inhibited;
                all_inhibited &= is_inhibited;
                all_true_fs &= is_true_fs;
            }
            self.all_outputs_inhibited = all_inhibited;
            self.all_outputs_true_fullscreen = all_true_fs;
        }
        self.paused_by_app_rule = any_app_rule;
        if any_app_rule != prev_paused_by_app_rule {
            changed = true;
        }
        if any_fullscreen != self.last_fullscreen_active {
            self.last_fullscreen_active = any_fullscreen;
            if let Some(media) = &self.media {
                media.set_fullscreen_active(any_fullscreen);
            }
            if self.radial_settings.enabled {
                self.radial_vis_dirty = true;
            }
            changed = true;
        } else if exclusive_fs && self.radial_settings.enabled && self.radial_settings.hide_in_fullscreen {
            self.radial_vis_dirty = true;
        }
        if let Some(media) = &self.media {
            if unblock_occlusion {
                media.presentation_changed();
            }
        }
        let had_releases = !releases.is_empty();
        for index in releases {
            self.release_target(index);
        }
        if became_visible {
            self.ensure_hosts_attached();
        }
        if changed || had_releases {
            self.notify_ui();
        }
    }

    /// Checks whether the foreground window is maximized/covering all desktop outputs while hibernated.
    fn foreground_covers_all_outputs(&self, foreground: HWND, own_pid: u32) -> bool {
        if exclusive_d3d_fullscreen_active() {
            return true;
        }
        if foreground.0.is_null()
            || unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(foreground) }.as_bool()
            || !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(foreground) }
                .as_bool()
        {
            return false;
        }
        if !self.foreground_app_focused(foreground) || self.topology.outputs.is_empty() {
            return false;
        }
        let mut fg_rect = RECT::default();
        let have_rect = unsafe { GetWindowRect(foreground, &mut fg_rect) }.is_ok();
        let zoomed = unsafe { IsZoomed(foreground) }.as_bool();
        self.topology.outputs.iter().all(|output| {
            if observe_foreground(foreground, output.bounds_rect(), own_pid).inhibits() {
                return true;
            }
            if !zoomed || !have_rect {
                return false;
            }
            let ob = output.bounds_rect();
            let ix0 = fg_rect.left.max(ob.left);
            let iy0 = fg_rect.top.max(ob.top);
            let ix1 = fg_rect.right.min(ob.right);
            let iy1 = fg_rect.bottom.min(ob.bottom);
            let iw = i64::from((ix1 - ix0).max(0));
            let ih = i64::from((iy1 - iy0).max(0));
            let ow = i64::from((ob.right - ob.left).max(1));
            let oh = i64::from((ob.bottom - ob.top).max(1));
            (iw * ih * 100) >= (ow * oh * 85)
        })
    }

    fn config_fullscreen_pauses(config: &Config) -> bool {
        if !config.assignments.is_empty() {
            config
                .assignments
                .iter()
                .all(|a| a.settings.behavior.fullscreen != "keep")
        } else {
            config.settings.behavior.fullscreen != "keep"
        }
    }

    fn config_covered_pauses(config: &Config) -> bool {
        if !config.assignments.is_empty() {
            config
                .assignments
                .iter()
                .all(|a| a.settings.behavior.covered != "keep")
        } else {
            config.settings.behavior.covered != "keep"
        }
    }

    fn fullscreen_pauses_playback(&self) -> bool {
        if !self.targets.is_empty() {
            let dynamic: Vec<_> = self
                .targets
                .iter()
                .filter(|t| t.dynamic && !t.released)
                .collect();
            return !dynamic.is_empty()
                && dynamic
                    .iter()
                    .all(|t| t.assignment.settings.behavior.fullscreen != "keep");
        }
        Self::config_fullscreen_pauses(&self.config)
    }

    fn covered_pauses_playback(&self) -> bool {
        Self::config_covered_pauses(&self.config)
    }

    fn release_all_d2d_targets(&mut self) {
        self.taskbar_hud.trim_smooth_gpu();
        self.taskbar_hud.release_surface_caches();
        self.widgets.release_surface_caches();
        if !self.radial.is_open() {
            self.radial.release_surface_caches();
        }
        self.cursor.release_idle_caches();
        self.lock_screen.release_caches();
        litewall_win::d2d_shared::release_target();
    }

    fn decide_active_hibernation(
        targets: &[TargetHibernateFacts],
        global_fullscreen: bool,
    ) -> Option<(HibernateTrigger, Duration)> {
        if targets.is_empty() {
            return None;
        }
        if targets.iter().all(|t| {
            t.ready && t.fullscreen_pauses && (global_fullscreen || t.fullscreen_inhibited)
        }) {
            if targets.iter().all(|t| t.true_fullscreen) {
                return Some((HibernateTrigger::TrueFullscreen, Duration::from_secs(8)));
            }
            if targets.iter().all(|t| t.poster_verified) {
                return Some((HibernateTrigger::VisibleDesktop, Duration::from_secs(8)));
            }
            return None;
        }
        if targets.iter().all(|t| {
            t.ready
                && t.poster_verified
                && ((t.fullscreen_pauses && t.fullscreen_inhibited)
                    || (t.covered_pauses && t.covered_certified))
        }) {
            return Some((HibernateTrigger::VisibleDesktop, Duration::from_secs(12)));
        }
        None
    }

    fn hibernation_condition(&self) -> Option<(HibernateTrigger, Duration)> {
        if self.lock_screen.is_active()
            || !self.config.active
            || !matches!(self.config.kind.as_str(), "video" | "gif")
        {
            return None;
        }
        if self.policy.has(policy::DISPLAY_OFF) {
            return Some((HibernateTrigger::DisplayOff, Duration::from_secs(3)));
        }
        if self.policy.has(SAVER) {
            return if self.targets.is_empty() || self.targets.iter().all(|t| t.poster_verified) {
                Some((HibernateTrigger::VisibleDesktop, Duration::from_secs(3)))
            } else {
                None
            };
        }
        if self.policy.has(LOCKED) {
            return Some((HibernateTrigger::Locked, Duration::from_secs(10)));
        }
        if self.policy.has(PAUSED) {
            return if self.targets.is_empty() || self.targets.iter().all(|t| t.poster_verified) {
                Some((HibernateTrigger::VisibleDesktop, Duration::from_secs(15)))
            } else {
                None
            };
        }
        if self.paused_by_app_rule {
            return if self.targets.is_empty() || self.targets.iter().all(|t| t.poster_verified) {
                Some((HibernateTrigger::VisibleDesktop, Duration::from_secs(8)))
            } else {
                None
            };
        }
        if !self.targets.is_empty() {
            let facts: Vec<TargetHibernateFacts> = self
                .targets
                .iter()
                .filter(|t| t.dynamic && !t.released)
                .map(|t| TargetHibernateFacts {
                    ready: t.ready,
                    poster_verified: t.poster_verified,
                    fullscreen_pauses: t.assignment.settings.behavior.fullscreen != "keep",
                    covered_pauses: t.assignment.settings.behavior.covered != "keep",
                    fullscreen_inhibited: t.fullscreen_inhibited,
                    true_fullscreen: t.true_fullscreen,
                    covered_certified: (t.certificate.positive
                        && t.coalescer.state == CoverageState::Covered)
                        || (t.notified_mask & DESKTOP_COVERED) != 0,
                })
                .collect();
            return Self::decide_active_hibernation(&facts, self.policy.has(FULLSCREEN));
        }
        if self.hibernated {
            if (self.policy.has(FULLSCREEN) || self.all_outputs_inhibited)
                && self.fullscreen_pauses_playback()
            {
                let trig = if self.all_outputs_true_fullscreen {
                    HibernateTrigger::TrueFullscreen
                } else {
                    HibernateTrigger::VisibleDesktop
                };
                return Some((trig, Duration::from_secs(8)));
            }
            if self.covered_pauses_playback() {
                let fg = unsafe { GetForegroundWindow() };
                let own_pid = unsafe { GetCurrentProcessId() };
                if self.foreground_covers_all_outputs(fg, own_pid) {
                    return Some((HibernateTrigger::VisibleDesktop, Duration::from_secs(12)));
                }
            }
        }
        None
    }

    fn sync_verbose_hooks(&mut self) {
        let want_verbose = !self.hibernated || !self.targets.is_empty();
        if want_verbose == self.verbose_hooks_active || self.hooks.len() < 6 {
            return;
        }
        self.verbose_hooks_active = want_verbose;
        for idx in [3usize, 4usize] {
            if want_verbose {
                if self.hooks[idx].0.is_null() {
                    let range = litewall_win::event_hooks::BETA_SESSION_HOOKS[idx];
                    self.hooks[idx] = unsafe {
                        SetWinEventHook(
                            range.first,
                            range.last,
                            None,
                            Some(event_proc),
                            0,
                            0,
                            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                        )
                    };
                }
            } else if !self.hooks[idx].0.is_null() {
                unsafe {
                    let _ = UnhookWinEvent(self.hooks[idx]);
                }
                self.hooks[idx] = HWINEVENTHOOK::default();
            }
        }
    }

    /// Stops GPU decoder/swapchain domains after sustained occlusion or fullscreen to drop VRAM to 0 MB.
    fn service_hibernation(&mut self) {
        if self.shutdown || self.policy.has(SUSPENDING | REMOTE | policy::RESOURCE_PRESSURE) {
            self.hibernate_due_at = None;
            return;
        }
        if self.lock_screen.is_active() {
            self.hibernate_due_at = None;
            return;
        }
        if self.hibernated
            && self.targets.is_empty()
            && !self.hibernation_dirty
            && self.hibernate_due_at.is_none_or(|d| Instant::now() < d)
            && self
                .last_hibernation_check
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        self.hibernation_dirty = false;
        self.last_hibernation_check = Some(Instant::now());
        if self.policy.has(LOCKED) {
            self.session_snapshot(true);
            if !self.policy.has(LOCKED) {
                self.hibernate_due_at = None;
                self.publish_policy(false);
                return;
            }
        }
        if self.hibernated
            && (self.all_outputs_inhibited || self.policy.has(FULLSCREEN) || self.paused_by_app_rule)
        {
            self.publish_policy(false);
        }
        let cond = self.hibernation_condition();
        if self.media.is_some() {
            if let Some((trigger, grace)) = cond {
                let due = *self
                    .hibernate_due_at
                    .get_or_insert_with(|| Instant::now() + grace);
                if Instant::now() >= due {
                    self.flush_pending_poster_sync(true);
                    let posters: Vec<(usize, OutputMapping, OutputAssignment)> = self
                        .targets
                        .iter()
                        .enumerate()
                        .map(|(idx, t)| (idx, t.mapping.clone(), t.assignment.clone()))
                        .collect();
                    let mut all_posters_ok = true;
                    for (idx, mapping, assignment) in posters {
                        match self.poster_for(&mapping, &assignment) {
                            Ok(()) => {
                                self.targets[idx].poster_verified = true;
                                self.targets[idx].poster_error.clear();
                            }
                            Err(err) => {
                                self.targets[idx].poster_verified = false;
                                self.targets[idx].poster_error = capability_message(&err);
                                all_posters_ok = false;
                            }
                        }
                    }
                    if trigger.requires_verified_poster() && !all_posters_ok {
                        self.hibernate_due_at = None;
                        self.notify_ui();
                        return;
                    }
                    self.stop_domain();
                    self.hibernated = true;
                    self.hibernate_due_at = None;
                    self.hibernated_count = self.hibernated_count.saturating_add(1);
                    self.state = "quiescent-hibernated".into();
                    self.top_bar.trim_gpu();
                    self.release_all_d2d_targets();
                    if self
                        .last_idle_trim
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
                    {
                        litewall_win::process::trim_working_set();
                        self.last_idle_trim = Some(Instant::now());
                    }
                    self.idle_trimmed = true;
                    self.persist_status();
                    self.notify_ui();
                }
            } else {
                self.hibernate_due_at = None;
            }
            return;
        }
        if self.hibernated
            && cond.is_none()
            && self.config.active
            && matches!(self.config.kind.as_str(), "video" | "gif")
            && !self.policy.has(PAUSED)
        {
            self.hibernated = false;
            self.hibernate_due_at = None;
            if let Err(error) = self.start_domain() {
                let reason = capability_message(&error);
                if Self::is_resource_pressure_reason(&reason) {
                    self.enter_resource_fallback(&reason);
                } else {
                    self.fallback_internal(&reason);
                    let _ = self.schedule_auto_recovery("Automatic hibernation resume", &reason);
                }
            }
        }
    }

    fn release_target(&mut self, index: usize) {
        if index >= self.targets.len() || self.targets[index].released {
            return;
        }
        self.targets[index].released = true;
        let identity = self.targets[index].media.identity;
        if let Some(media) = &self.media {
            media.remove_output(identity);
        }
        let mask = self.desktop_policy_mask(FULLSCREEN);
        self.targets[index]
            .media
            .admission
            .set_policy_gates(mask, None);
        let mapping = self.targets[index].mapping.clone();
        let assignment = self.targets[index].assignment.clone();
        match self.poster_for(&mapping, &assignment) {
            Ok(()) => {
                self.targets[index].poster_verified = true;
                self.targets[index].poster_error.clear();
            }
            Err(error) => {
                self.targets[index].poster_verified = false;
                self.targets[index].poster_error = capability_message(&error);
            }
        }
        self.targets[index].dynamic = false;
        self.targets[index].ready = false;
        self.notify_ui();
    }

    fn library_media_entries() -> Vec<(String, String)> {
        let Ok(library) = playlists::read_library() else {
            return Vec::new();
        };
        let Some(items) = library.get("items").and_then(Json::as_array) else {
            return Vec::new();
        };
        let mut entries = Vec::new();
        for item in items {
            let Some(path) = item.get("path").and_then(Json::as_str) else {
                continue;
            };
            if path.is_empty() || path.starts_with(r"\\") {
                continue;
            }
            let file = std::path::Path::new(path);
            if !file.is_file() {
                continue;
            }
            let poster = item
                .get("poster")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            if infer_media_kind(path) == "video"
                && (poster.is_empty() || !std::path::Path::new(&poster).is_file())
            {
                continue;
            }
            if !entries
                .iter()
                .any(|(existing, _): &(String, String)| existing.eq_ignore_ascii_case(path))
            {
                entries.push((path.to_string(), poster));
            }
        }
        entries
    }

    pub fn cycle_library_items(
        entries: &[(String, String)],
        current_path: &str,
        direction: i32,
    ) -> Option<(String, String)> {
        if entries.is_empty() {
            return None;
        }
        if let Some(pos) = entries
            .iter()
            .position(|(p, _)| p.eq_ignore_ascii_case(current_path))
        {
            if entries.len() <= 1 {
                return None;
            }
            let len = entries.len() as isize;
            let step = if direction < 0 { -1 } else { 1 };
            let next = (pos as isize + step).rem_euclid(len) as usize;
            return Some(entries[next].clone());
        }
        if direction < 0 {
            entries.last().cloned()
        } else {
            entries.first().cloned()
        }
    }

    pub fn collect_preload_neighbors(
        items: &[String],
        current_path: &str,
    ) -> Vec<(String, String)> {
        if items.len() <= 1 {
            return Vec::new();
        }
        let mut out: Vec<(String, String)> = Vec::new();
        let push_item = |out: &mut Vec<(String, String)>, path: &str| {
            if path.is_empty()
                || path.eq_ignore_ascii_case(current_path)
                || path.starts_with(r"\\")
                || out.iter().any(|(e, _)| e.eq_ignore_ascii_case(path))
            {
                return;
            }
            out.push((path.to_string(), infer_media_kind(path).into()));
        };
        if let Some(pos) = items
            .iter()
            .position(|p| p.eq_ignore_ascii_case(current_path))
        {
            let next = &items[(pos + 1) % items.len()];
            let prev = &items[(pos + items.len() - 1) % items.len()];
            push_item(&mut out, next);
            push_item(&mut out, prev);
        } else {
            push_item(&mut out, &items[0]);
            if items.len() > 1 {
                push_item(&mut out, &items[items.len() - 1]);
            }
        }
        out.truncate(litewall_media::preloader::MAX_PRELOAD_ITEMS);
        out
    }

    fn schedule_neighbor_preload(&mut self) {
        if !self.config.active
            || self.hibernated
            || self.conserving()
            || self.policy.has(
                PAUSED | policy::RESOURCE_PRESSURE | SUSPENDING | LOCKED | SAVER | REMOTE | policy::DISPLAY_OFF,
            )
        {
            self.preloader.clear();
            return;
        }
        let mut candidates: Vec<(String, String)> = Vec::new();
        if let Some((monitor, rotation)) = self.rotations.iter().next() {
            let cur_path = self
                .targets
                .iter()
                .find(|t| &t.mapping.monitor == monitor)
                .map(|t| t.assignment.path.as_str())
                .unwrap_or(self.config.path.as_str());
            candidates = Self::collect_preload_neighbors(&rotation.playlist.items, cur_path);
        } else {
            let library = Self::library_media_entries();
            if library.len() > 1 {
                let paths: Vec<String> = library.into_iter().map(|(p, _)| p).collect();
                let cur_path = self
                    .targets
                    .iter()
                    .find(|t| t.dynamic && t.mapping.primary)
                    .or_else(|| self.targets.iter().find(|t| t.dynamic))
                    .map(|t| t.assignment.path.as_str())
                    .unwrap_or(self.config.path.as_str());
                candidates = Self::collect_preload_neighbors(&paths, cur_path);
            }
        }
        self.preloader.request(candidates);
    }

    fn try_hot_swap_media(&mut self) -> bool {
        if self.media.is_none()
            || self.targets.is_empty()
            || !self.targets.iter().any(|t| t.dynamic)
            || self.needs_rebuild
            || self.hibernated
            || self.policy.has(policy::RESOURCE_PRESSURE)
            || !self.topology.qualified()
            || self.topology.outputs.is_empty()
        {
            return false;
        }
        let outputs_snapshot = self.topology.outputs.clone();
        let mut config_dirty = heal_config_assignments(&mut self.config, &outputs_snapshot);
        if self.heal_config_posters() {
            config_dirty = true;
        }
        if config_dirty {
            self.persist_config();
        }
        let resolved = resolve_outputs(&self.config, &self.topology.outputs);
        let conserving = self.conserving();
        let transition_ms = self.config.settings.behavior.transition_ms;
        let mut updated_assignments: Vec<(usize, OutputAssignment)> = Vec::new();
        let mut requests: Vec<MediaSwapRequest> = Vec::new();

        for (idx, target) in self.targets.iter().enumerate() {
            let assignment = if self.config.monitor_mode == "per-monitor" {
                resolved.concrete.assignment(&target.mapping.monitor)
            } else {
                OutputAssignment {
                    monitor: target.mapping.monitor.clone(),
                    path: self.config.path.clone(),
                    poster: self.config.poster.clone(),
                    fit: self.config.fit.clone(),
                    rotation: self.config.rotation,
                    playlist: String::new(),
                    identity: target.mapping.stable_identity.clone(),
                    settings: self.config.settings.clone(),
                    playlist_index: 0,
                }
            };
            let should_be_dynamic = target.mapping.supported
                && !assignment.path.is_empty()
                && !assignment.path.starts_with(r"\\")
                && std::path::Path::new(&assignment.path).is_file();
            if target.dynamic != should_be_dynamic {
                return false;
            }
            if !target.dynamic {
                continue;
            }
            let changed = target.assignment.path != assignment.path
                || target.assignment.fit != assignment.fit
                || target.assignment.rotation != assignment.rotation
                || target.assignment.settings != assignment.settings;
            if changed {
                let mut asset = self.config.clone();
                asset.kind = infer_media_kind(&assignment.path).into();
                asset.assignments.clear();
                asset.path = assignment.path.clone();
                asset.poster = assignment.poster.clone();
                asset.fit = assignment.fit.clone();
                asset.rotation = assignment.rotation;
                asset.settings = assignment.settings.clone();
                let preloaded = self.preloader.take(&assignment.path);
                requests.push(MediaSwapRequest {
                    output: target.media.identity,
                    assignment: asset,
                    fit: assignment.fit.clone(),
                    effective_rate: assignment.settings.effective_rate(conserving),
                    transition_ms,
                    preloaded,
                });
            }
            updated_assignments.push((idx, assignment));
        }

        if let Some(ref media) = self.media {
            if !requests.is_empty() && media.swap_media(requests).is_err() {
                return false;
            }
            if self.config.monitor_mode == "span" {
                let crops = self.compute_span_crops();
                if !crops.is_empty() {
                    media.set_span_crops(crops);
                }
            } else {
                let cleared: Vec<_> = self
                    .targets
                    .iter()
                    .filter(|t| t.dynamic)
                    .map(|t| (t.media.identity, None))
                    .collect();
                if !cleared.is_empty() {
                    media.set_span_crops(cleared);
                }
            }
        } else {
            return false;
        }

        self.unresolved_outputs = resolved.unresolved;
        let mut deferred_posters = Vec::new();
        for (idx, assignment) in updated_assignments {
            let mapping = self.targets[idx].mapping.clone();
            let poster_changed = self.targets[idx].assignment.poster != assignment.poster
                || self.targets[idx].assignment.fit != assignment.fit
                || self.targets[idx].assignment.rotation != assignment.rotation;
            self.targets[idx].assignment = assignment.clone();
            if poster_changed {
                self.targets[idx].poster_verified = false;
                if transition_ms > 0 {
                    deferred_posters.push((mapping, assignment));
                } else if let Err(err) = self.poster_for(&mapping, &assignment) {
                    self.targets[idx].poster_verified = false;
                    self.targets[idx].poster_error = capability_message(&err);
                } else {
                    self.targets[idx].poster_verified = true;
                    self.targets[idx].poster_error.clear();
                }
            }
        }
        if !deferred_posters.is_empty() {
            let due = Instant::now() + Duration::from_millis(u64::from(transition_ms).saturating_add(180));
            if let Some((existing_due, existing_posters)) = &mut self.pending_poster_sync {
                *existing_due = (*existing_due).max(due);
                for (mapping, assignment) in deferred_posters {
                    if let Some(pos) = existing_posters
                        .iter()
                        .position(|(m, _)| m.monitor == mapping.monitor)
                    {
                        existing_posters[pos] = (mapping, assignment);
                    } else {
                        existing_posters.push((mapping, assignment));
                    }
                }
            } else {
                self.pending_poster_sync = Some((due, deferred_posters));
            }
        }
        self.state = if self.config.kind == "image" {
            "static-gpu".into()
        } else {
            "video".into()
        };
        self.error.clear();
        self.recovery_reason.clear();
        self.publish_policy(false);
        self.attach_tray();
        self.sync_hotkeys();
        if self.rotations.is_empty() {
            self.load_rotations();
        }
        self.schedule_neighbor_preload();
        self.notify_ui();
        true
    }

    fn flush_pending_poster_sync(&mut self, force: bool) {
        let should_flush = self
            .pending_poster_sync
            .as_ref()
            .is_some_and(|(due, _)| force || Instant::now() >= *due);
        if !should_flush {
            return;
        }
        let Some((_, posters)) = self.pending_poster_sync.take() else {
            return;
        };
        for (mapping, assignment) in posters {
            let res = self.poster_for(&mapping, &assignment);
            if let Some(target) = self
                .targets
                .iter_mut()
                .find(|t| t.mapping.monitor == mapping.monitor)
            {
                match res {
                    Ok(()) => {
                        target.poster_verified = true;
                        target.poster_error.clear();
                    }
                    Err(err) => {
                        target.poster_verified = false;
                        target.poster_error = capability_message(&err);
                    }
                }
            }
        }
    }

    fn try_hot_swap_web(&mut self) -> bool {
        if self.targets.is_empty()
            || !self.targets.iter().all(|t| t.dynamic && t.webview.is_some())
            || self.needs_rebuild
            || self.hibernated
            || !self.topology.qualified()
            || self.topology.outputs.is_empty()
        {
            return false;
        }
        let outputs_snapshot = self.topology.outputs.clone();
        let mut config_dirty = heal_config_assignments(&mut self.config, &outputs_snapshot);
        if self.heal_config_posters() {
            config_dirty = true;
        }
        if config_dirty {
            self.persist_config();
        }
        let resolved = resolve_outputs(&self.config, &self.topology.outputs);
        let mut updates = Vec::with_capacity(self.targets.len());
        for (idx, target) in self.targets.iter().enumerate() {
            let assignment = if self.config.monitor_mode == "per-monitor" {
                resolved.concrete.assignment(&target.mapping.monitor)
            } else {
                OutputAssignment {
                    monitor: target.mapping.monitor.clone(),
                    path: self.config.path.clone(),
                    poster: self.config.poster.clone(),
                    fit: self.config.fit.clone(),
                    rotation: self.config.rotation,
                    playlist: String::new(),
                    identity: target.mapping.stable_identity.clone(),
                    settings: self.config.settings.clone(),
                    playlist_index: 0,
                }
            };
            if infer_media_kind(&assignment.path) != "web" {
                return false;
            }
            let Ok(src) = parse_web_source(&assignment.path) else {
                return false;
            };
            updates.push((idx, assignment, src));
        }
        let mut posters = Vec::new();
        for (idx, assignment, src) in updates {
            let target = &mut self.targets[idx];
            if let Some(ref mut wv) = target.webview {
                wv.set_muted(assignment.settings.audio.muted);
                wv.navigate_with_poster(&src, &assignment.poster);
                wv.ensure_visible();
            }
            let poster_changed = target.assignment.poster != assignment.poster
                || target.assignment.fit != assignment.fit
                || target.assignment.rotation != assignment.rotation;
            target.assignment = assignment.clone();
            if poster_changed && !assignment.poster.is_empty() {
                posters.push((target.mapping.clone(), assignment));
            }
        }
        for (mapping, assignment) in posters {
            let _ = self.poster_for(&mapping, &assignment);
        }
        self.state = "video".into();
        self.error.clear();
        self.recovery_reason.clear();
        self.publish_policy(false);
        self.attach_tray();
        self.sync_hotkeys();
        self.notify_ui();
        true
    }

    fn resolve_lock_poster_path(&self) -> Option<std::path::PathBuf> {
        Self::resolve_lock_poster_path_for(&self.lock_screen_settings, &self.config)
    }

    fn resolve_lock_poster_path_for(
        ls: &LockScreenSettings,
        cfg: &Config,
    ) -> Option<std::path::PathBuf> {
        if ls.sync_source == "custom" {
            if !ls.custom_poster.is_empty() {
                let p = std::path::PathBuf::from(&ls.custom_poster);
                if p.is_file() {
                    return Some(p);
                }
            }
            if !ls.custom_path.is_empty() && infer_media_kind(&ls.custom_path) == "image" {
                let p = std::path::PathBuf::from(&ls.custom_path);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        if !cfg.poster.is_empty() {
            let p = std::path::PathBuf::from(&cfg.poster);
            if p.is_file() {
                return Some(p);
            }
        }
        if !cfg.path.is_empty() && infer_media_kind(&cfg.path) == "image" {
            let p = std::path::PathBuf::from(&cfg.path);
            if p.is_file() {
                return Some(p);
            }
        }
        for a in &cfg.assignments {
            if !a.poster.is_empty() {
                let p = std::path::PathBuf::from(&a.poster);
                if p.is_file() {
                    return Some(p);
                }
            }
            if !a.path.is_empty() && infer_media_kind(&a.path) == "image" {
                let p = std::path::PathBuf::from(&a.path);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        None
    }

    fn maybe_sync_lock_poster(&self) {
        if self.lock_screen_settings.sync_os_lock_wallpaper {
            if let Some(p) = self.resolve_lock_poster_path() {
                self.lock_screen.sync_os_poster(&p);
            }
        }
        self.sync_native_lock_engine();
    }

    fn sync_native_lock_engine(&self) {
        let video_path = self.resolve_lock_media_source().and_then(|(path, kind, _)| {
            if kind == "video" {
                let pb = std::path::PathBuf::from(path);
                pb.is_file().then_some(pb)
            } else {
                None
            }
        });
        let poster_path = self.resolve_lock_poster_path();
        if let Ok(rt_exe) = std::env::current_exe() {
            let _ = litewall_win::lock_service::sync_native_lock_config(
                &self.lock_screen_settings,
                video_path.as_deref(),
                poster_path.as_deref(),
                &rt_exe,
            );
        }
    }

    fn resolve_lock_media_source(&self) -> Option<(String, String, String)> {
        Self::select_lock_media_source(&self.lock_screen_settings, &self.config)
    }

    fn select_lock_media_source(
        ls: &LockScreenSettings,
        cfg: &Config,
    ) -> Option<(String, String, String)> {
        if ls.sync_source == "custom"
            && !ls.custom_path.is_empty()
            && std::path::Path::new(&ls.custom_path).is_file()
        {
            return Some((
                ls.custom_path.clone(),
                infer_media_kind(&ls.custom_path).to_string(),
                ls.custom_poster.clone(),
            ));
        }
        if !cfg.path.is_empty() && std::path::Path::new(&cfg.path).is_file() {
            return Some((
                cfg.path.clone(),
                infer_media_kind(&cfg.path).to_string(),
                cfg.poster.clone(),
            ));
        }
        for a in &cfg.assignments {
            if !a.path.is_empty() && std::path::Path::new(&a.path).is_file() {
                return Some((
                    a.path.clone(),
                    infer_media_kind(&a.path).to_string(),
                    a.poster.clone(),
                ));
            }
        }
        None
    }

    fn user_busy_for_idle_lock(&self) -> bool {
        matches!(
            unsafe { windows::Win32::UI::Shell::SHQueryUserNotificationState() },
            Ok(
                windows::Win32::UI::Shell::QUNS_BUSY
                    | windows::Win32::UI::Shell::QUNS_RUNNING_D3D_FULL_SCREEN
                    | windows::Win32::UI::Shell::QUNS_PRESENTATION_MODE
                    | windows::Win32::UI::Shell::QUNS_QUIET_TIME
            )
        )
    }

    fn stop_lock_media(&mut self) {
        self.lock_media_hosts.clear();
        self.lock_media_outputs.clear();
        if let Some(mut media) = self.lock_media.take() {
            media.stop();
        }
        self.lock_screen.set_live_video_active(false);
    }

    fn start_lock_media(&mut self, force_software: bool) {
        let Some((lock_path, lock_kind, lock_poster)) = self.lock_media_source.clone() else {
            return;
        };
        if lock_kind == "web" {
            self.lock_screen.set_video_error(
                "Web/YouTube wallpapers cannot animate in Live Lock — pick a local video or GIF",
            );
            self.lock_screen.set_live_video_active(false);
            return;
        }
        if !matches!(lock_kind.as_str(), "video" | "gif") {
            return;
        }
        let bds = self.lock_screen.backdrop_windows();
        if bds.is_empty() {
            return;
        }
        let mut lock_cfg = Config::default();
        lock_cfg.active = true;
        lock_cfg.path = lock_path;
        lock_cfg.kind = lock_kind;
        lock_cfg.poster = lock_poster;
        lock_cfg.fit = "fill".into();
        lock_cfg.settings.audio.muted = true;
        lock_cfg.settings.fps_cap = 30;
        lock_cfg.settings.rate_milli = 1000;
        lock_cfg.settings.behavior.transition_ms = 0;
        lock_cfg.settings.behavior.covered = "keep".into();
        lock_cfg.settings.behavior.fullscreen = "keep".into();
        lock_cfg.settings.behavior.focus = "keep".into();
        lock_cfg.settings.behavior.power = "keep".into();
        let mut bindings = Vec::with_capacity(bds.len());
        let mut hosts = Vec::with_capacity(bds.len());
        let mut outputs = Vec::with_capacity(bds.len());
        for (idx, (hwnd, _rc)) in bds.into_iter().take(8).enumerate() {
            self.next_host += 1;
            self.next_incarnation += 1;
            let gen = Generations {
                shell: self.topology.birth.max(1),
                host: self.next_host,
                graphics: 1,
                media: self.assignment_epoch.max(1),
            };
            let id = OutputIdentity {
                id: 9000 + idx as u64,
                incarnation: self.next_incarnation,
            };
            let rec = Arc::new(OutputRecord::new(id, gen, 0, Certificate::default()));
            hosts.push(gen.host);
            outputs.push(id);
            bindings.push(Binding {
                window: hwnd,
                output: rec,
                fit: "fill".into(),
                expected_adapter: 0,
                assignment: lock_cfg.clone(),
                effective_rate: 1000,
                initial_transition_poster: None,
            });
        }
        match VideoSession::new_for_overlay(self.window, lock_cfg, bindings, force_software) {
            Ok(session) => {
                self.lock_media = Some(session);
                self.lock_media_hosts = hosts;
                self.lock_media_outputs = outputs;
                // Keep live_video=false until VideoReady confirms frame 1 presented.
                self.lock_screen.set_live_video_active(false);
            }
            Err(_) if !force_software => {
                self.lock_media_sw_retried = true;
                self.start_lock_media(true);
            }
            Err(err) => {
                self.lock_screen.set_video_error(&err.to_string());
                self.lock_screen.set_live_video_active(false);
            }
        }
    }

    fn activate_lock_screen(&mut self, preview_only: bool) {
        self.stop_lock_media();
        // Suppress our own topmost overlays while Live Lock Screen owns the screen.
        self.top_bar.suspend_gpu_surfaces();
        self.radial.hide_wheel();
        self.taskbar_hud.restore();
        let poster = self.resolve_lock_poster_path();
        self.lock_screen.activate(poster.as_deref(), preview_only);
        if self.lock_screen.is_active() {
            self.lock_media_preview = preview_only;
            self.lock_media_sw_retried = false;
            self.lock_media_source = self.resolve_lock_media_source();
            self.publish_policy(false);
            self.start_lock_media(false);
            self.persist_status();
            self.notify_ui();
        }
    }

    fn dismiss_lock_screen_with_os(&mut self, invoke_os_lock: bool) {
        // ALWAYS stop lock_media before destroying backdrop HWNDs.
        self.stop_lock_media();
        self.lock_media_source = None;
        self.lock_media_sw_retried = false;
        self.lock_media_preview = false;
        if self.lock_screen.is_active() {
            self.lock_screen.dismiss(invoke_os_lock);
            if self.taskbar_hud_settings.enabled {
                self.taskbar_hud_dirty = true;
            }
            if self.radial_settings.enabled {
                self.radial_vis_dirty = true;
            }
            self.publish_policy(false);
            self.top_bar.trim_gpu();
            litewall_win::process::trim_working_set();
            self.persist_status();
            self.notify_ui();
        }
    }

    fn poster_for(&self, mapping: &OutputMapping, assignment: &OutputAssignment) -> Result<()> {
        if infer_media_kind(&assignment.path) == "web" && assignment.poster.is_empty() {
            return Ok(());
        }
        let poster_path = if !assignment.poster.is_empty()
            && std::path::Path::new(&assignment.poster).is_file()
        {
            std::path::PathBuf::from(&assignment.poster)
        } else {
            let library = playlists::read_library().ok();
            Self::resolve_fallback_poster_source(
                &self.directory,
                library.as_ref(),
                &assignment.path,
                &assignment.poster,
            )
            .ok_or_else(|| Error::new("poster image file missing"))?
        };
        let image = imaging::compose_output_poster_rotated(
            &poster_path,
            mapping,
            &assignment.fit,
            assignment.rotation,
            None,
        )?;
        if !wallpaper::explorer_desktop_wallpaper_available() {
            return wallpaper::set_static_wallpaper_spi_only(&image.to_string_lossy());
        }
        if let Err(reason) = wallpaper::install_managed_poster_detailed(mapping, &image.to_string_lossy())? {
            return Err(Error::new(reason));
        }
        Ok(())
    }

    fn invalidate_target(&mut self, index: usize, immediate: bool) {
        if index >= self.targets.len() {
            return;
        }
        let target = &mut self.targets[index];
        if !target.certificate.positive && target.coalescer.dirty && !immediate {
            return;
        }
        let now = now_us();
        let prev_record = target.media.admission.read(false, None);
        let had_positive = target.certificate.positive
            || prev_record.lease.positive
            || (prev_record.gates & litewall_core::policy::DESKTOP_COVERED) != 0;
        if target.certificate.positive {
            target.certificate.revoke();
        }
        target.coalescer.invalidate(now, immediate);
        let token = self.coverage_token(index);
        let mask = self.desktop_policy_mask(self.targets[index].local_mask);
        let target = &mut self.targets[index];
        target.proof = token;
        target.media.admission.scope(token);
        target.media.admission.set_policy_gates(mask, None);
        if had_positive {
            target.media.admission.revoke_coverage(None);
        }
        let mut notify = false;
        if target.dynamic {
            if let Some(media) = &self.media {
                let gates = target.media.admission.read(false, None).gates;
                if gates != target.notified_mask {
                    target.notified_mask = gates;
                    let _ = media.set_output_gates(target.media.identity, gates, false);
                    notify = true;
                }
            }
        }
        if notify {
            self.notify_ui();
        }
    }

    fn coverage_token(&self, index: usize) -> Token {
        let target = &self.targets[index];
        Token {
            output: target.media.identity.incarnation,
            shell: target.media.generations.shell,
            host: target.media.generations.host,
            session: self.session_generation,
            event: target.coalescer.event_generation,
            output_id: target.media.identity.id,
            topology: target.topology_id,
        }
    }

    fn messages_pending(&self) -> bool {
        let mut message = MSG::default();
        unsafe {
            PeekMessageW(
                &mut message,
                None,
                0,
                0,
                windows::Win32::UI::WindowsAndMessaging::PM_NOREMOVE,
            )
            .as_bool()
        }
    }

    fn service_coverage(&mut self) {
        if self.shutdown || self.media.is_none() {
            return;
        }
        let own_pid = unsafe { GetCurrentProcessId() };
        let threshold_pct = self.adaptive_profile.partial_occlusion_pct;
        for index in 0..self.targets.len() {
            if !self.targets[index].dynamic
                || self.targets[index].released
                || self.targets[index].assignment.settings.behavior.covered == "keep"
            {
                continue;
            }
            if !self.targets[index].certificate.positive
                && (self.global_mask() | self.targets[index].local_mask) != 0
            {
                self.targets[index].coalescer.dirty = false;
                self.targets[index].coalescer.deadline = i64::MAX;
                continue;
            }
            let now = now_us();
            let positive = self.targets[index].certificate.positive;
            let due = self.targets[index].coalescer.due(now);
            if positive
                && now < self.targets[index].certificate.expires_at - RENEWAL_LEAD_US
                && !due
            {
                continue;
            }
            if positive {
                let captured = self.targets[index].certificate;
                if now < captured.expires_at {
                    let host = self.targets[index].host.window();
                    let target_bounds =
                        effective_coverage_bounds(self.targets[index].mapping.bounds);
                    let valid = self.targets[index]
                        .classifier
                        .validate_with_threshold(&self.topology, host, target_bounds, threshold_pct);
                    let drained = !self.messages_pending();
                    let token = self.coverage_token(index);
                    let accepted = valid
                        && drained
                        && token == captured.token
                        && self
                            .media
                            .as_ref()
                            .map(|media| {
                                media.renew_output_coverage(
                                    self.targets[index].media.identity,
                                    &captured,
                                    now,
                                    token,
                                    None,
                                )
                            })
                            .transpose()
                            .ok()
                            .flatten()
                            .unwrap_or(false);
                    if accepted {
                        self.targets[index].certificate.observed_at = now;
                        self.targets[index].certificate.expires_at = now + CERTIFICATE_AGE_US;
                        let events = self.targets[index].coalescer.event_generation;
                        let leases = self.targets[index].coalescer.lease_generation;
                        let hints = self.targets[index].coalescer.discovery_generation;
                        self.targets[index].coalescer.publish(
                            events,
                            leases,
                            CoverageState::Covered,
                            hints,
                        );
                        let mask = self.desktop_policy_mask(self.targets[index].local_mask);
                        self.targets[index]
                            .media
                            .admission
                            .set_policy_gates(mask, None);
                        continue;
                    }
                }
                self.invalidate_target(index, true);
                continue;
            }
            if !due {
                continue;
            }
            let host = self.targets[index].host.window();
            let target_bounds = effective_coverage_bounds(self.targets[index].mapping.bounds);
            let snapshot: CoverageSnapshot = self.targets[index].classifier.snapshot_with_threshold(
                &self.topology,
                host,
                own_pid,
                target_bounds,
                threshold_pct,
            );
            let drained = !self.messages_pending();
            let token = self.coverage_token(index);
            self.targets[index].proof = token;
            self.targets[index].media.admission.scope(token);
            let covered =
                drained && is_effectively_covered(snapshot.result, threshold_pct);
            let witnesses = self.targets[index].classifier.witness_count();
            let issued = self.targets[index].certificate.issue(
                token,
                token,
                now,
                now_us(),
                witnesses,
                covered,
            );
            let accepted = issued
                && self
                    .media
                    .as_ref()
                    .map(|media| {
                        media.issue_output_coverage(
                            self.targets[index].media.identity,
                            &self.targets[index].certificate,
                        )
                    })
                    .transpose()
                    .ok()
                    .flatten()
                    .unwrap_or(false);
            if !accepted {
                let has_cov = self.targets[index].certificate.positive
                    || (self.targets[index]
                        .media
                        .admission
                        .read(false, None)
                        .gates
                        & litewall_core::policy::DESKTOP_COVERED)
                        != 0;
                if self.targets[index].certificate.positive {
                    self.targets[index].certificate.revoke();
                }
                let mask = self.desktop_policy_mask(self.targets[index].local_mask);
                self.targets[index]
                    .media
                    .admission
                    .set_policy_gates(mask, None);
                if has_cov {
                    self.targets[index].media.admission.revoke_coverage(None);
                }
            }
            let events = self.targets[index].coalescer.event_generation;
            let leases = self.targets[index].coalescer.lease_generation;
            let hints = self.targets[index].coalescer.discovery_generation;
            self.targets[index].coalescer.publish(
                events,
                leases,
                if accepted {
                    CoverageState::Covered
                } else {
                    CoverageState::Unknown
                },
                hints,
            );
            self.notify_ui();
        }
    }

    fn session_snapshot(&mut self, force: bool) {
        let observation = read_session();
        self.session_gate.observe(&observation, now_us());
        self.policy.set(LOCKED, self.session_gate.locked());
        self.policy.set(REMOTE, is_remote_session());
        let (saver, ac_dc) = power_snapshot();
        self.saver_active = saver;
        self.ac_dc = ac_dc;
        self.resource_snapshot(force);
        self.power_policy();
        self.gate_dirty = true;
    }

    fn resource_snapshot(&mut self, force: bool) {
        let pressure = self
            .memory_low
            .as_ref()
            .map(|handle| litewall_win::session::read_memory_pressure(handle.get()))
            .unwrap_or_default();
        self.memory_query_ok = pressure.query_ok;
        self.last_memory_pressure = pressure;
        let prev_kernel_low = self.kernel_memory_low;
        self.kernel_memory_low = pressure.query_ok && pressure.kernel_low;
        let changed = self.resource_gate.observe(
            self.memory_query_ok,
            pressure.is_critical(),
            now_us(),
            force,
        );
        self.memory_low_active = self.resource_gate.active();
        self.policy
            .set(policy::RESOURCE_PRESSURE, self.memory_low_active);
        if self.kernel_memory_low && !self.memory_low_active {
            if !prev_kernel_low {
                if let Some(media) = &self.media {
                    media.trim_memory();
                }
            }
            self.soft_memory_recheck_at = Some(Instant::now() + Duration::from_secs(5));
        } else {
            self.soft_memory_recheck_at = None;
        }
        if changed {
            self.memory_transitions += 1;
            self.gate_dirty = true;
        }
    }

    fn power_policy(&mut self) {
        let conserving = self.conserving();
        let all_pause = if self.config.assignments.is_empty() {
            self.config.settings.behavior.power == "pause"
        } else {
            self.config
                .assignments
                .iter()
                .all(|assignment| assignment.settings.behavior.power == "pause")
        };
        self.policy.set(SAVER, conserving && all_pause);
        if let Some(media) = &self.media {
            media.settings(
                &self.config.settings,
                self.config.settings.effective_rate(conserving),
            );
            for target in &self.targets {
                if target.dynamic {
                    media.output_settings(
                        target.media.identity,
                        &target.assignment.settings,
                        target.assignment.settings.effective_rate(conserving),
                    );
                }
            }
        }
        self.recompute_adaptive_profile(true);
    }

    fn reconcile_transient(&mut self) {
        let now = now_us();
        if self.session_gate.due(now) {
            let observation = read_session();
            if self.session_gate.observe(&observation, now) {
                self.policy.set(LOCKED, self.session_gate.locked());
                self.gate_dirty = true;
            }
        }
        if self.resource_gate.due(now) {
            self.resource_snapshot(false);
        }
        if self
            .soft_memory_recheck_at
            .is_some_and(|at| Instant::now() >= at)
        {
            self.soft_memory_recheck_at = None;
            self.resource_snapshot(false);
        }
    }

    fn stop_domain(&mut self) {
        self.flush_pending_poster_sync(true);
        self.preloader.clear();
        if let Some(mut media) = self.media.take() {
            let snapshot = media.snapshot(false);
            accumulate_counters(&mut self.completed_counters, &snapshot);
            self.last_video = snapshot;
            media.stop();
        }
        self.targets.clear();
        self.shell_process = None;
        self.rotations.clear();
        self.top_bar.trim_gpu();
        self.release_all_d2d_targets();
        if self
            .last_idle_trim
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
        {
            litewall_win::process::trim_working_set();
            self.last_idle_trim = Some(Instant::now());
            self.idle_trimmed = true;
        }
    }

    fn fallback_internal(&mut self, reason: &str) {
        let posters: Vec<(OutputMapping, OutputAssignment)> = self
            .targets
            .iter()
            .map(|target| (target.mapping.clone(), target.assignment.clone()))
            .collect();
        let unchanged = self.state == "static-fallback"
            && self.error == reason
            && self.recovery_reason == reason
            && posters.is_empty()
            && self.media.is_none()
            && self.targets.is_empty();
        if unchanged {
            return;
        }
        self.stop_domain();
        self.error = reason.to_string();
        self.recovery_reason = reason.to_string();
        self.state = "static-fallback".into();
        if !posters.is_empty() {
            for (mapping, assignment) in posters {
                let _ = self.poster_for(&mapping, &assignment);
            }
        } else if !self.config.poster.is_empty() {
            let _ = wallpaper::set_static_wallpaper(
                &self.config.poster,
                if self.config.fit.is_empty() {
                    "fill"
                } else {
                    &self.config.fit
                },
            );
        }
        self.persist_status();
        self.notify_ui();
    }

    fn start_domain(&mut self) -> Result<()> {
        self.start_domain_with_options(None, true, false)
    }

    fn start_domain_with_options(
        &mut self,
        pre_probed: Option<Topology>,
        restore_untargeted: bool,
        defer_poster_sync: bool,
    ) -> Result<()> {
        self.stop_domain();
        self.hibernated = false;
        self.hibernate_due_at = None;
        if self.policy.has(policy::RESOURCE_PRESSURE) {
            self.enter_resource_fallback("system low-memory state; static poster required");
            self.attach_tray();
            self.sync_hotkeys();
            return Ok(());
        }
        self.assignment_epoch += 1;
        self.topology_id += 1;
        self.topology = match pre_probed {
            Some(topology) => topology,
            None => inspect_topology(true),
        };
        if !self.topology.qualified() || self.topology.outputs.is_empty() {
            let reason = Self::host_fallback_reason(
                self.topology.qualified(),
                self.topology.outputs.is_empty(),
                &self.topology.reason,
            );
            self.fallback_internal(&reason);
            self.attach_tray();
            self.sync_hotkeys();
            if !self.topology.qualified() && !self.topology.shell_pending {
                let _ = self.schedule_auto_recovery("Waiting for desktop host", &reason);
            } else {
                let _ = self.schedule_fast_host_recovery("Waiting for desktop host", &reason);
            }
            return Ok(());
        }
        startup_trace().mark(Stage::Mapping);
        let outputs_snapshot = self.topology.outputs.clone();
        let mut config_dirty = heal_config_assignments(&mut self.config, &outputs_snapshot);
        if self.heal_config_posters() {
            config_dirty = true;
        }
        if config_dirty {
            self.persist_config();
        }
        if restore_untargeted {
            let _ = wallpaper::restore_managed_wallpapers(
                &self.config.output,
                self.config.output.is_empty(),
            );
        }
        let resolved = resolve_outputs(&self.config, &self.topology.outputs);
        self.unresolved_outputs = resolved.unresolved.clone();
        let global = self.global_mask();
        let mut dynamic = 0usize;
        let mut failures = Vec::new();
        let mut deferred_boot_posters: Vec<(OutputMapping, OutputAssignment)> = Vec::new();
        for mapping in self.topology.outputs.clone().into_iter().take(8) {
            let assignment = if self.config.monitor_mode == "per-monitor" {
                resolved.concrete.assignment(&mapping.monitor)
            } else {
                OutputAssignment {
                    monitor: mapping.monitor.clone(),
                    path: self.config.path.clone(),
                    poster: self.config.poster.clone(),
                    fit: self.config.fit.clone(),
                    rotation: self.config.rotation,
                    playlist: String::new(),
                    identity: mapping.stable_identity.clone(),
                    settings: self.config.settings.clone(),
                    playlist_index: 0,
                }
            };
            let id = if let Some(id) = self.output_ids.get(&mapping.monitor) {
                *id
            } else {
                self.next_output_id += 1;
                self.output_ids
                    .insert(mapping.monitor.clone(), self.next_output_id);
                self.next_output_id
            };
            self.next_incarnation += 1;
            self.next_host += 1;
            let generations = Generations {
                shell: self.topology.birth,
                host: self.next_host,
                graphics: 1,
                media: self.assignment_epoch,
            };
            let incarnation = self.next_incarnation;
            let mut record = OutputRecord::new(
                OutputIdentity { id, incarnation },
                generations,
                global | INVALID_HOST,
                Certificate::default(),
            );
            record.topology_generation = self.topology_id;
            let media = Arc::new(record);
            let proof = Token {
                output: incarnation,
                shell: generations.shell,
                host: generations.host,
                session: self.session_generation,
                event: 1,
                output_id: id,
                topology: self.topology_id,
            };
            media.admission.scope(proof);
            let mut target = Target {
                mapping: mapping.clone(),
                assignment: assignment.clone(),
                media: media.clone(),
                host: DesktopHost::default(),
                webview: None,
                classifier: CoverageClassifier::new()?,
                certificate: Certificate::default(),
                coalescer: Coalescer::default(),
                local_mask: 0,
                fullscreen_inhibited: false,
                true_fullscreen: false,
                dynamic: false,
                ready: false,
                poster_verified: false,
                poster_error: String::new(),
                proof,
                topology_id: self.topology_id,
                notified_mask: u32::MAX,
                released: false,
            };
            if defer_poster_sync
                && !assignment.poster.is_empty()
                && std::path::Path::new(&assignment.poster).is_file()
            {
                target.poster_verified = true;
                deferred_boot_posters.push((mapping.clone(), assignment.clone()));
            } else {
                match self.poster_for(&mapping, &assignment) {
                    Ok(()) => target.poster_verified = true,
                    Err(error) => {
                        target.poster_error = capability_message(&error);
                    }
                }
            }
            if !mapping.supported {
                failures.push("output unsupported".into());
            } else {
                let callback = litewall_core::output_topology::OutputCallback {
                    output: media.identity,
                    topology: self.topology_id,
                    host: generations.host,
                };
                match target
                    .host
                    .create_output(&self.topology, &mapping, self.window, callback)
                {
                    Ok(()) => {
                        let mask = self.desktop_policy_mask(0);
                        target.dynamic = true;
                        target.media.admission.set_policy_gates(mask, None);
                        dynamic += 1;
                    }
                    Err(error) => failures.push(format!("host: {}", capability_message(&error))),
                }
            }
            if !target.dynamic && !target.poster_error.is_empty() {
                failures.push(format!("poster: {}", target.poster_error));
            }
            self.targets.push(target);
        }
        if dynamic == 0 {
            let reason = if failures.is_empty() {
                "targeted poster/host attachment".to_string()
            } else {
                format!("targeted poster/host attachment: {}", failures.join("; "))
            };
            self.fallback_internal(&reason);
            self.attach_tray();
            self.sync_hotkeys();
            if !self.topology.qualified() && !self.topology.shell_pending {
                let _ = self.schedule_auto_recovery("Waiting for desktop host", &reason);
            } else {
                let _ = self.schedule_fast_host_recovery("Waiting for desktop host", &reason);
            }
            return Ok(());
        }
        let shell = hr(
            unsafe {
                OpenProcess(
                    windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS(
                        PROCESS_QUERY_LIMITED_INFORMATION.0 | 0x0010_0000,
                    ),
                    false,
                    self.topology.pid,
                )
            },
            "shell process notification",
        )?;
        let shell =
            OwnedHandle::new(shell).ok_or_else(|| Error::new("shell process notification"))?;
        let mut created = windows::Win32::Foundation::FILETIME::default();
        let mut exited = windows::Win32::Foundation::FILETIME::default();
        let mut kernel = windows::Win32::Foundation::FILETIME::default();
        let mut user = windows::Win32::Foundation::FILETIME::default();
        if unsafe {
            windows::Win32::System::Threading::GetProcessTimes(
                shell.get(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        }
        .is_err()
        {
            return Err(Error::new("shell lease birth"));
        }
        let stamp = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        require(stamp == self.topology.birth, "shell lease identity")?;
        self.shell_process = Some(shell);
        let conserving = self.conserving();
        let mut bindings = Vec::new();
        let mut web_count = 0usize;
        for target in &mut self.targets {
            if !target.dynamic {
                continue;
            }
            if infer_media_kind(&target.assignment.path) == "web" {
                match parse_web_source(&target.assignment.path) {
                    Ok(src) => {
                        let rc = windows::Win32::Foundation::RECT {
                            left: 0,
                            top: 0,
                            right: (target.mapping.bounds.right - target.mapping.bounds.left).max(1),
                            bottom: (target.mapping.bounds.bottom - target.mapping.bounds.top).max(1),
                        };
                        match WebViewHost::create_with_poster(
                            target.host.window(),
                            rc,
                            src,
                            &target.assignment.poster,
                        ) {
                            Ok(mut wv) => {
                                wv.set_muted(target.assignment.settings.audio.muted);
                                target.webview = Some(wv);
                                target.ready = true;
                                web_count += 1;
                                unsafe {
                                    let _ = ShowWindow(target.host.window(), SW_SHOWNOACTIVATE);
                                }
                            }
                            Err(err) => {
                                failures.push(format!("web: {}", capability_message(&err)));
                                target.dynamic = false;
                            }
                        }
                    }
                    Err(err) => {
                        failures.push(format!("web url: {}", capability_message(&err)));
                        target.dynamic = false;
                    }
                }
                continue;
            }
            let mut asset = self.config.clone();
            asset.kind = infer_media_kind(&target.assignment.path).into();
            asset.assignments.clear();
            asset.path = target.assignment.path.clone();
            asset.poster = target.assignment.poster.clone();
            asset.fit = target.assignment.fit.clone();
            asset.rotation = target.assignment.rotation;
            asset.settings = target.assignment.settings.clone();
            let binding = Binding {
                window: target.host.window(),
                output: target.media.clone(),
                fit: target.assignment.fit.clone(),
                expected_adapter: target.mapping.adapter,
                assignment: asset,
                effective_rate: target.assignment.settings.effective_rate(conserving),
                initial_transition_poster: self.pending_start_transition.clone(),
            };
            bindings.push(binding);
        }
        if bindings.is_empty() && web_count > 0 {
            self.last_gov_sample_at = None;
            self.recompute_adaptive_profile(true);
            startup_trace().mark(Stage::Host);
            self.state = "video".into();
            self.error.clear();
            self.recovery_reason.clear();
            self.publish_policy(false);
            self.attach_tray();
            self.sync_hotkeys();
            self.load_rotations();
            if self.remaining_tools_loaded {
                self.maybe_sync_lock_poster();
            }
            self.notify_ui();
            return Ok(());
        }
        match VideoSession::new_with_safe_gpu(
            self.window,
            self.config.clone(),
            bindings,
            self.gpu_guard.safe_gpu_mode,
        ) {
            Ok(media) => {
                if self.config.monitor_mode == "span" {
                    let crops = self.compute_span_crops();
                    if !crops.is_empty() {
                        media.set_span_crops(crops);
                    }
                }
                self.media = Some(media);
                self.last_gov_sample_at = None;
                self.recompute_adaptive_profile(true);
                startup_trace().mark(Stage::Host);
                self.state = if self.config.kind == "image" {
                    "static-gpu".into()
                } else {
                    "video-starting".into()
                };
                self.error.clear();
                self.recovery_reason.clear();
                self.publish_policy(false);
                self.attach_tray();
                self.sync_hotkeys();
                self.load_rotations();
                if !deferred_boot_posters.is_empty() {
                    let due = Instant::now() + Duration::from_millis(2500);
                    if let Some((existing_due, existing_posters)) = &mut self.pending_poster_sync {
                        *existing_due = (*existing_due).max(due);
                        for (mapping, assignment) in deferred_boot_posters {
                            if let Some(pos) = existing_posters
                                .iter()
                                .position(|(m, _)| m.monitor == mapping.monitor)
                            {
                                existing_posters[pos] = (mapping, assignment);
                            } else {
                                existing_posters.push((mapping, assignment));
                            }
                        }
                    } else {
                        self.pending_poster_sync = Some((due, deferred_boot_posters));
                    }
                }
                if self.remaining_tools_loaded {
                    self.maybe_sync_lock_poster();
                }
                if !defer_poster_sync {
                    self.schedule_neighbor_preload();
                }
                self.notify_ui();
                Ok(())
            }
            Err(error) => {
                let reason = capability_message(&error);
                if Self::is_resource_pressure_reason(&reason) {
                    self.enter_resource_fallback(&reason);
                } else if is_gpu_driver_crash_reason(&reason) {
                    self.handle_gpu_driver_crash(&reason);
                } else {
                    self.fallback_internal(&reason);
                    let _ = self.schedule_auto_recovery("Automatic playback recovery", &reason);
                }
                self.attach_tray();
                self.sync_hotkeys();
                Ok(())
            }
        }
    }

    fn compute_span_crops(
        &self,
    ) -> Vec<(OutputIdentity, Option<windows::Win32::Foundation::RECT>)> {
        let outputs: Vec<(u64, litewall_core::coverage::Rect)> = self
            .targets
            .iter()
            .filter(|t| t.dynamic)
            .map(|t| (t.media.identity.id, t.mapping.bounds))
            .collect();
        if outputs.is_empty() {
            return Vec::new();
        }
        let (src_w, src_h) = self
            .media
            .as_ref()
            .map(|m| m.source_size())
            .unwrap_or((0, 0));
        let computed = litewall_core::config::compute_span_crops_for_source(
            &outputs,
            src_w,
            src_h,
            &self.config.fit,
        );
        self.targets
            .iter()
            .filter(|t| t.dynamic)
            .filter_map(|t| {
                computed
                    .iter()
                    .find(|&&(id, _)| id == t.media.identity.id)
                    .map(|&(_, r)| {
                        (
                            t.media.identity,
                            Some(windows::Win32::Foundation::RECT {
                                left: r[0],
                                top: r[1],
                                right: r[2],
                                bottom: r[3],
                            }),
                        )
                    })
            })
            .collect()
    }

    fn attach_tray(&mut self) {
        if self.tray.registered() {
            self.tray_retry_at = None;
            self.tray_retry_attempts = 0;
            return;
        }
        let module = unsafe { GetModuleHandleW(None) };
        if let Ok(module) = module {
            self.tray
                .attach_async(self.window, windows::Win32::Foundation::HINSTANCE(module.0));
        }
        if !self.tray.registered() && self.tray_retry_attempts < 6 {
            let secs = match self.tray_retry_attempts {
                0 => 2,
                1 => 5,
                2 => 10,
                _ => 20,
            };
            self.tray_retry_attempts = self.tray_retry_attempts.saturating_add(1);
            self.tray_retry_at = Some(Instant::now() + Duration::from_secs(secs));
        } else {
            self.tray_retry_at = None;
        }
    }

    fn request_rebuild(&mut self, reason: &str) {
        self.request_rebuild_after(reason, Duration::from_millis(150));
    }

    fn request_rebuild_after(&mut self, reason: &str, delay: Duration) {
        if self.shutdown || !self.config.active {
            return;
        }
        self.needs_rebuild = true;
        let candidate = Instant::now() + delay;
        self.rebuild_at = Some(self.rebuild_at.map_or(candidate, |prev| prev.max(candidate)));
        self.recovery_reason = reason.to_string();
        self.invalidate_all_coverage();
    }

    fn invalidate_all_coverage(&mut self) {
        for index in 0..self.targets.len() {
            if self.targets[index].dynamic {
                self.invalidate_target(index, true);
            }
        }
    }

    fn is_resource_pressure_reason(reason: &str) -> bool {
        let lower = reason.to_ascii_lowercase();
        lower.contains("low-memory")
            || lower.contains("low memory")
            || lower.contains("memory pressure")
            || lower.contains("graphics budget")
            || lower.contains("budget exceeded")
            || lower.contains("allocation budget")
    }

    fn host_fallback_reason(
        qualified: bool,
        outputs_empty: bool,
        topology_reason: &str,
    ) -> String {
        if qualified && outputs_empty {
            "display output mapping is not ready yet".to_string()
        } else if topology_reason.is_empty() {
            "desktop host structure is not ready or unsupported".to_string()
        } else {
            topology_reason.to_string()
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn is_transient_gpu_reason(reason: &str) -> bool {
        let lower = reason.to_ascii_lowercase();
        lower.contains("removed")
            || lower.contains("reset")
            || lower.contains("device")
            || lower.contains("gpu")
            || lower.contains("swapchain")
            || lower.contains("timeout")
            || lower.contains("capacity")
    }

    fn is_terminal_media_reason(reason: &str) -> bool {
        let lower = reason.to_ascii_lowercase();
        lower.contains("missing")
            || lower.contains("not found")
            || lower.contains("choose an existing local")
            || lower.contains("cannot find the file")
            || lower.contains("path not found")
            || lower.contains("hdr")
            || lower.contains("10-bit")
            || lower.contains("bt.2020")
            || lower.contains("interlaced")
            || lower.contains("4k")
            || lower.contains("codec")
            || lower.contains("unsupported decoded format")
            || lower.contains("unsupported format")
            || lower.contains("no video stream")
            || lower.contains("contains no frames")
    }

    fn fast_host_wait_delay(attempt: u32) -> Duration {
        let ms = match attempt {
            0..=3 => 25,
            4..=8 => 50,
            9..=15 => 150,
            16..=25 => 500,
            26..=35 => 2_000,
            36..=45 => 5_000,
            _ => 15_000,
        };
        Duration::from_millis(ms)
    }

    fn auto_recovery_delay(attempt: u32) -> Duration {
        let ms = match attempt {
            0 => 250,
            1 => 500,
            2 => 1_000,
            3 => 2_000,
            4 => 5_000,
            5 => 10_000,
            _ => 30_000,
        };
        Duration::from_millis(ms)
    }

    fn has_existing_media_asset(&self) -> bool {
        (!self.config.path.is_empty() && std::path::Path::new(&self.config.path).is_file())
            || self
                .config
                .assignments
                .iter()
                .any(|assignment| {
                    !assignment.path.is_empty() && std::path::Path::new(&assignment.path).is_file()
                })
    }

    fn schedule_fast_host_recovery(&mut self, prefix: &str, reason: &str) -> bool {
        self.schedule_recovery_with(prefix, reason, Self::fast_host_wait_delay)
    }

    fn schedule_auto_recovery(&mut self, prefix: &str, reason: &str) -> bool {
        self.schedule_recovery_with(prefix, reason, Self::auto_recovery_delay)
    }

    fn schedule_recovery_with(
        &mut self,
        prefix: &str,
        reason: &str,
        backoff: fn(u32) -> Duration,
    ) -> bool {
        if Self::is_resource_pressure_reason(reason) {
            self.enter_resource_fallback(reason);
            return true;
        }
        if self.shutdown
            || !self.config.active
            || !matches!(self.config.kind.as_str(), "video" | "gif" | "image" | "web")
            || (self.config.kind != "web" && !self.has_existing_media_asset())
            || Self::is_terminal_media_reason(reason)
        {
            return false;
        }
        if !self.needs_rebuild {
            let attempt = self.recovery_attempts;
            self.recovery_attempts = self.recovery_attempts.saturating_add(1);
            self.recovery_count += 1;
            let delay = backoff(attempt);
            self.request_rebuild_after(&format!("{prefix}: {reason}"), delay);
        }
        true
    }

    fn ensure_hosts_attached(&mut self) {
        if self.shutdown || self.needs_rebuild || self.targets.is_empty() {
            return;
        }
        let broken = self.targets.iter().any(|target| {
            target.dynamic
                && !target.released
                && !target.host.ensure_attached(&self.topology, target.ready)
        });
        if broken {
            self.request_rebuild("Explorer/host Z-order detached");
            return;
        }
        let deep_suspended = self.lock_screen.is_active()
            || self
                .policy
                .has(SUSPENDING | LOCKED | SAVER | policy::DISPLAY_OFF);
        if !deep_suspended {
            for target in &self.targets {
                if let Some(ref wv) = target.webview {
                    unsafe {
                        let _ = ShowWindow(target.host.window(), SW_SHOWNOACTIVATE);
                    }
                    wv.ensure_visible();
                }
            }
        }
    }

    fn resource_retry_backoff_secs(attempt: u32) -> u64 {
        match attempt {
            0 => 10,
            1 => 15,
            _ => 30,
        }
    }

    fn clear_resource_restore(&mut self) {
        self.resource_restore = false;
        self.resource_retry_at = None;
        self.resource_retry_attempts = 0;
    }

    fn schedule_resource_retry(&mut self) {
        let delay = Duration::from_secs(Self::resource_retry_backoff_secs(
            self.resource_retry_attempts,
        ));
        self.resource_retry_attempts = self.resource_retry_attempts.saturating_add(1);
        self.resource_retry_at = Some(Instant::now() + delay);
    }

    fn graphics_budget_ready(&self) -> bool {
        let mut adapters: Vec<u64> = Vec::new();
        for output in &self.topology.outputs {
            if output.supported && !adapters.contains(&output.adapter) {
                adapters.push(output.adapter);
            }
        }
        if adapters.is_empty() {
            adapters.push(0);
        }
        adapters
            .into_iter()
            .all(litewall_media::d3d::graphics_budget_available)
    }

    fn enter_resource_fallback(&mut self, reason: &str) {
        self.preloader.clear();
        self.resource_snapshot(true);
        let is_media_kind = matches!(self.config.kind.as_str(), "video" | "gif" | "image");
        self.resource_restore |= self.config.active && is_media_kind;
        if self.resource_restore && !self.memory_low_active {
            self.schedule_resource_retry();
        } else {
            self.resource_retry_at = None;
        }
        if self.media.is_some() || !self.targets.is_empty() || self.state != "static-fallback" {
            self.fallback_internal(reason);
        } else {
            self.error = reason.to_string();
            self.recovery_reason = reason.to_string();
            self.persist_status();
            self.notify_ui();
        }
    }

    fn check_terminate_gates(&mut self) {
        let is_media_kind = matches!(self.config.kind.as_str(), "video" | "gif" | "image" | "web");
        if self.media.is_some() {
            if self.policy.has(SUSPENDING | REMOTE) {
                self.suspended_restore |= self.config.active && is_media_kind;
                self.fallback_internal(
                    "power/session policy uses static poster; explicit resume requalifies",
                );
                return;
            }
            if self.policy.has(policy::RESOURCE_PRESSURE) {
                self.enter_resource_fallback("system low-memory state; static poster required");
                return;
            }
        }
        if self.media.is_none()
            && (self.suspended_restore || self.resource_restore)
            && self.config.active
            && is_media_kind
            && !self.policy.has(
                SUSPENDING | REMOTE | LOCKED | policy::DISPLAY_OFF | policy::RESOURCE_PRESSURE,
            )
        {
            if let Some(retry_at) = self.resource_retry_at {
                if Instant::now() < retry_at {
                    return;
                }
            }
            if self.resource_restore
                && self.resource_retry_at.is_some()
                && !self.graphics_budget_ready()
            {
                self.schedule_resource_retry();
                return;
            }
            self.suspended_restore = false;
            self.resource_restore = false;
            self.resource_retry_at = None;
            if let Err(error) = self.start_domain() {
                let reason = capability_message(&error);
                if Self::is_resource_pressure_reason(&reason) {
                    self.enter_resource_fallback(&reason);
                } else {
                    self.fallback_internal(&reason);
                    let _ = self.schedule_auto_recovery("Automatic resume recovery", &reason);
                }
            }
        }
    }

    fn load_rotations(&mut self) {
        self.rotations.clear();
        if self
            .config
            .assignments
            .iter()
            .all(|assignment| assignment.playlist.is_empty())
        {
            return;
        }
        let Ok(lists) = playlists::load_playlists() else {
            return;
        };
        for assignment in &self.config.assignments {
            if assignment.playlist.is_empty() {
                continue;
            }
            let Some(playlist) = lists.iter().find(|list| list.id == assignment.playlist) else {
                continue;
            };
            if playlist.items.is_empty() {
                continue;
            }
            let mut cursor = PlaylistCursor::default();
            cursor.reset(playlist, assignment.playlist_index, &mut self.rng);
            self.rotations.insert(
                assignment.monitor.clone(),
                Rotation {
                    playlist: playlist.clone(),
                    cursor,
                    due: None,
                    remaining: None,
                    eligible: false,
                },
            );
        }
    }

    fn sync_rotations_from_disk(&mut self) {
        if self.rotations.is_empty() || self.hibernated || self.policy.has(PAUSED) {
            return;
        }
        let now = Instant::now();
        if self
            .last_playlists_check
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(15))
        {
            return;
        }
        self.last_playlists_check = Some(now);
        let path = self.directory.join("playlists.json");
        let Ok(facts) = fileio::file_facts(&path) else {
            return;
        };
        let stamp = (facts.size, facts.modified);
        if self.playlists_mtime == Some(stamp) {
            return;
        }
        self.playlists_mtime = Some(stamp);
        let Ok(lists) = playlists::load_playlists() else {
            return;
        };
        for (monitor, rotation) in &mut self.rotations {
            let Some(fresh) = lists.iter().find(|p| p.id == rotation.playlist.id) else {
                continue;
            };
            if fresh.json().dump() == rotation.playlist.json().dump() {
                continue;
            }
            let cur_idx = self
                .config
                .assignments
                .iter()
                .find(|a| a.monitor == *monitor)
                .map(|a| a.playlist_index)
                .unwrap_or_else(|| rotation.cursor.position());
            let mut cursor = PlaylistCursor::default();
            cursor.reset(fresh, cur_idx, &mut self.rng);
            rotation.playlist = fresh.clone();
            rotation.cursor = cursor;
            rotation.due = None;
            rotation.remaining = None;
            rotation.eligible = false;
        }
    }

    fn rotation_deadline(&self) -> Option<Instant> {
        self.rotations
            .values()
            .filter_map(|rotation| rotation.due)
            .min()
    }

    fn service_rotations(&mut self) {
        self.sync_rotations_from_disk();
        if self.rotations.is_empty() || self.shutdown {
            return;
        }
        let now = Instant::now();
        let hard_blocked = self.policy.has(
            PAUSED | LOCKED | SAVER | SUSPENDING | REMOTE | policy::DISPLAY_OFF | FULLSCREEN,
        ) || self.lock_screen.is_active()
            || self.hibernated
            || self.needs_rebuild;
        let single_target = self.targets.len() == 1;
        let mut advance = Vec::new();
        for (monitor, rotation) in &mut self.rotations {
            if !rotation.playlist.should_auto_rotate_interval()
                || rotation.playlist.items.len() < 2
            {
                rotation.eligible = false;
                rotation.due = None;
                rotation.remaining = None;
                continue;
            }
            let has_target = self.targets.iter().any(|t| &t.mapping.monitor == monitor)
                || (single_target && monitor.is_empty());
            if !has_target || hard_blocked {
                if rotation.eligible {
                    rotation.remaining = rotation
                        .due
                        .map(|d| d.saturating_duration_since(now).max(Duration::from_secs(1)));
                    rotation.eligible = false;
                    rotation.due = None;
                }
                continue;
            }
            if !rotation.eligible {
                rotation.eligible = true;
                let wait = rotation
                    .remaining
                    .take()
                    .unwrap_or_else(|| Duration::from_secs(u64::from(rotation.playlist.seconds)));
                rotation.due = Some(now + wait);
            } else if rotation.due.is_some_and(|due| now >= due) {
                rotation.due = None;
                rotation.remaining = None;
                rotation.eligible = false;
                advance.push(monitor.clone());
            }
        }
        for monitor in advance {
            let mut command = Command::default();
            command.verb = "next".into();
            command.output = monitor.clone();
            let result = self.execute(command, None);
            if result.bool_field("ok") == Some(false) {
                if let Some(rotation) = self.rotations.get_mut(&monitor) {
                    rotation.eligible = true;
                    rotation.remaining = None;
                    rotation.due = Some(Instant::now() + Duration::from_secs(10));
                }
                eprintln!(
                    "playlist retry scheduled (10s): {}",
                    result.str_field("error").unwrap_or("unknown error")
                );
            }
        }
    }

    fn active_assignments(&self, outputs: &[OutputMapping]) -> Vec<OutputAssignment> {
        if !self.config.assignments.is_empty() {
            let mut copy = self.config.clone();
            heal_config_assignments(&mut copy, outputs);
            return copy.assignments;
        }
        if !self.targets.is_empty() {
            return self
                .targets
                .iter()
                .map(|target| {
                    let mut assignment = target.assignment.clone();
                    assignment.monitor = target.mapping.monitor.clone();
                    assignment.identity = target.mapping.stable_identity.clone();
                    assignment
                })
                .collect();
        }
        Vec::new()
    }

    fn select_playlist_item(
        &self,
        assignment: &mut OutputAssignment,
        playlist: &Playlist,
        index: usize,
    ) -> Result<()> {
        let source = playlist
            .items
            .get(index)
            .ok_or_else(|| Error::new("Playlist index"))?;
        let library = playlists::read_library().ok();
        let found = library
            .as_ref()
            .and_then(|lib| lib.get("items"))
            .and_then(Json::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("path").and_then(Json::as_str) == Some(source.as_str()))
            });
        if infer_media_kind(source) == "web" {
            assignment.path = source.clone();
            assignment.poster = found
                .and_then(|item| item.get("poster").and_then(Json::as_str))
                .unwrap_or("")
                .to_string();
            assignment.playlist = playlist.id.clone();
            assignment.playlist_index = index;
            let validated = self.validate_assignment(assignment.clone())?;
            *assignment = validated;
            return Ok(());
        }
        let file = std::path::Path::new(source);
        require(file.is_file(), "Playlist source file is missing")?;
        assignment.path = source.clone();
        assignment.poster = found
            .and_then(|item| item.get("poster").and_then(Json::as_str))
            .unwrap_or("")
            .to_string();
        assignment.playlist = playlist.id.clone();
        assignment.playlist_index = index;
        let validated = self.validate_assignment(assignment.clone())?;
        *assignment = validated;
        Ok(())
    }

    fn validate_assignment(&self, mut assignment: OutputAssignment) -> Result<OutputAssignment> {
        if infer_media_kind(&assignment.path) == "web" {
            let parsed = parse_web_source(&assignment.path)?;
            assignment.path = parsed.raw_url;
            let copied_poster = if !assignment.poster.is_empty() {
                if let Ok(poster_source) = paths::absolute(std::path::Path::new(&assignment.poster)) {
                    if poster_source.is_file() && imaging::validate_image(&poster_source).is_ok() {
                        if let Ok(poster_dir) = paths::poster_directory() {
                            if std::fs::create_dir_all(&poster_dir).is_ok() {
                                let ext = poster_source
                                    .extension()
                                    .map(|v| v.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "png".into());
                                let target = poster_dir.join(format!("poster-{}.{ext}", guid_string()));
                                if fileio::copy_file(&poster_source, &target).is_ok() {
                                    Some(target.to_string_lossy().to_string())
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            assignment.poster = copied_poster.unwrap_or_default();
            return Ok(assignment);
        }
        let source = paths::absolute(std::path::Path::new(&assignment.path))?;
        require(
            !source.to_string_lossy().starts_with(r"\\") && source.is_file(),
            "Existing local assignment video",
        )?;
        assignment.path = source.to_string_lossy().to_string();
        if assignment.poster.is_empty() && infer_media_kind(&assignment.path) != "video" {
            imaging::validate_image(&source)?;
            assignment.poster = assignment.path.clone();
            return Ok(assignment);
        }
        let poster_source = paths::absolute(std::path::Path::new(&assignment.poster))?;
        imaging::validate_image(&poster_source)?;
        let poster_dir = paths::poster_directory()?;
        if poster_source.parent() != Some(&poster_dir) {
            let id = if poster_source.parent().is_some_and(|parent| {
                parent == self.directory.join("Library")
                    || parent == self.directory.join("Prepared")
            }) && poster_source
                .extension()
                .map(|ext| ext == "png")
                .unwrap_or(false)
                && poster_source
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().len() == 38)
                    .unwrap_or(false)
            {
                poster_source
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().to_string())
                    .unwrap_or_default()
            } else {
                guid_string()
            };
            let extension = poster_source
                .extension()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default();
            let target = poster_dir.join(format!("poster-{id}.{extension}"));
            fileio::create_parent(&target)?;
            let identical = target.is_file()
                && fileio::file_size(&target).ok() == fileio::file_size(&poster_source).ok()
                && std::fs::read(&target).ok() == std::fs::read(&poster_source).ok();
            if !identical {
                let final_target = if target.is_file() {
                    poster_dir.join(format!("poster-{}.{extension}", guid_string()))
                } else {
                    target
                };
                fileio::copy_file(&poster_source, &final_target)?;
                assignment.poster = final_target.to_string_lossy().to_string();
            } else {
                assignment.poster = target.to_string_lossy().to_string();
            }
        }
        Ok(assignment)
    }

    fn record_recent(&self) {
        let _ = (|| -> Result<()> {
            let file = self.directory.join("recent.json");
            let mut rows = if file.is_file() {
                fileio::read_json(&file, 4 * 1024 * 1024)?
            } else {
                Json::array()
            };
            let array = rows
                .as_array_mut()
                .ok_or_else(|| Error::new("Recent metadata bound"))?;
            if array.len() > 2048 {
                return Err(Error::new("Recent metadata bound"));
            }
            let at = (litewall_win::session::now_filetime() / 10_000_000) as f64;
            let paths: Vec<String> = if self.config.assignments.is_empty() {
                vec![self.config.path.clone()]
            } else {
                self.config
                    .assignments
                    .iter()
                    .map(|assignment| assignment.path.clone())
                    .collect()
            };
            for path in paths {
                array.retain(|row| row.get("path").and_then(Json::as_str) != Some(path.as_str()));
                let mut item = Json::object();
                item.set("path", path).set("at", at);
                array.insert(0, item);
                if array.len() > 64 {
                    array.pop();
                }
            }
            fileio::write_json(&file, &rows)
        })();
    }

    fn current_unix_secs() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    fn persist_gpu_guard(&self) {
        let _ = fileio::write_json(
            &self.directory.join("gpu-safe-mode.json"),
            &self.gpu_guard.to_json(),
        );
    }

    fn handle_gpu_driver_crash(&mut self, reason: &str) {
        self.gpu_stable_since = None;
        let decision = self
            .gpu_guard
            .record_crash(Self::current_unix_secs(), reason);
        self.persist_gpu_guard();
        match decision {
            GpuCrashDecision::RecoverInSafeMode { delay_secs } => {
                self.request_rebuild_after(
                    &format!("GPU driver reset; switching to Safe GPU Mode: {reason}"),
                    Duration::from_secs(delay_secs),
                );
            }
            GpuCrashDecision::TripCircuitBreaker { message } => {
                self.needs_rebuild = false;
                self.rebuild_at = None;
                self.fallback_internal(&message);
            }
        }
    }

    fn service_gpu_guard(&mut self) {
        if self.media.is_some()
            && !self.gpu_guard.recent_crash_unix.is_empty()
            && self
                .gpu_stable_since
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(GPU_STABLE_CLEAR_SECS))
        {
            self.gpu_guard.mark_stable();
            self.persist_gpu_guard();
        }
    }

    fn persist_config(&mut self) {
        let _ = fileio::write_json(&self.directory.join("config.json"), &self.config.json());
    }

    fn persist_status(&mut self) {
        let status = self.snapshot(false);
        let _ = fileio::write_json_relaxed(&self.directory.join("last-status.json"), &status);
        self.last_status_persist = Some(Instant::now());
    }

    fn persist_status_throttled(&mut self) {
        if self
            .last_status_persist
            .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
        {
            return;
        }
        self.persist_status();
    }

    pub fn execute(&mut self, command: Command, restored: Option<&Config>) -> Json {
        match self.execute_inner(command, restored) {
            Ok(value) => value,
            Err(error) => {
                let mut value = Json::object();
                value.set("ok", false).set("error", error.to_string());
                value
            }
        }
    }

    fn execute_inner(&mut self, command: Command, restored: Option<&Config>) -> Result<Json> {
        if !matches!(command.verb.as_str(), "start" | "autostart") {
            self.load_remaining_desktop_tools();
        }
        if command.run_for > 0 {
            self.run_deadline = Some(Instant::now() + Duration::from_secs(u64::from(command.run_for)));
        }
        if command.fix_fit {
            let _ = wallpaper::set_wallpaper_fit_fill();
        }
        if matches!(
            command.verb.as_str(),
            "set-video" | "set-gif" | "set-image" | "set-web"
        ) && !command.output.is_empty()
            && self.config.kind == "none"
            && self.directory.join("config.json").is_file()
        {
            if let Ok(saved) =
                fileio::read_json(&self.directory.join("config.json"), fileio::MESSAGE_LIMIT)
                    .and_then(|value| Config::parse(&value))
            {
                self.config = saved;
            }
        }
        match command.verb.as_str() {
            "assign" => {
                require(
                    !command.assignments.is_empty() && command.assignments.len() <= 8,
                    "Assignment bound",
                )?;
                let previous_poster = self.config.poster.clone();
                let outputs = self.ensure_topology_outputs();
                let (resolved_target, _) =
                    self.resolve_command_target(&outputs, &command.output, &command.identity);
                let mut next = self.config.clone();
                next.output.clear();
                next.assignments.clear();
                for assignment in command.assignments {
                    let mut validated = self.validate_assignment(assignment)?;
                    let (mon, id) =
                        self.resolve_command_target(&outputs, &validated.monitor, &validated.identity);
                    if !mon.is_empty() {
                        validated.monitor = mon;
                    }
                    if !id.is_empty() {
                        validated.identity = id;
                    }
                    merge_assignment_resolved(&mut next.assignments, validated, &outputs);
                }
                require(
                    !next.assignments.is_empty() && next.assignments.len() <= 8,
                    "Assignment bound",
                )?;
                let authoritative_behavior = next
                    .assignments
                    .iter()
                    .find(|a| {
                        !resolved_target.is_empty() && a.monitor == resolved_target
                    })
                    .or_else(|| next.assignments.first())
                    .map(|a| a.settings.behavior.clone());
                if let Some(ref auth_b) = authoritative_behavior {
                    for assignment in &mut next.assignments {
                        sync_global_behavior(&mut assignment.settings.behavior, auth_b);
                    }
                }
                if next.assignments.len() == 1 {
                    next.settings = next.assignments[0].settings.clone();
                } else if let Some(ref auth_b) = authoritative_behavior {
                    sync_global_behavior(&mut next.settings.behavior, auth_b);
                }
                self.rotations.retain(|monitor, rotation| {
                    next.assignments.iter().any(|assignment| {
                        assignment.monitor == *monitor
                            && assignment.playlist == rotation.playlist.id
                    })
                });
                let first = next
                    .assignments
                    .first()
                    .cloned()
                    .ok_or_else(|| Error::new("Assignment bound"))?;
                next.kind = infer_media_kind(&first.path).into();
                next.path = first.path;
                next.poster = first.poster;
                next.fit = first.fit;
                if !command.monitor_mode.is_empty() {
                    next.monitor_mode = command.monitor_mode.clone();
                }
                next.active = true;
                self.clear_resource_restore();
                self.gpu_guard.reset_for_manual_apply();
                self.persist_gpu_guard();
                self.gpu_stable_since = None;
                self.hibernated = false;
                self.hibernate_due_at = None;
                self.needs_rebuild = false;
                self.rebuild_at = None;
                self.recovery_attempts = 0;
                let prev_config = self.config.clone();
                let swapped_live = {
                    self.config = next.clone();
                    if self.media.is_some() && next.kind != "web" && prev_config.kind != "web" {
                        self.try_hot_swap_media()
                    } else if next.kind == "web" && prev_config.kind == "web" {
                        self.try_hot_swap_web()
                    } else {
                        false
                    }
                };
                if swapped_live {
                    self.persist_config();
                    self.sync_hotkeys();
                    self.maybe_sync_lock_poster();
                    self.apply_linked_widget_preset_on_switch(&prev_config.path, &self.config.path.clone());
                    self.record_manual_auto_switch_slot();
                    self.retire_previous_poster(&previous_poster);
                    self.record_recent();
                    self.persist_status();
                    return Ok(self.snapshot(false));
                }
                self.config = next;
                self.pending_start_transition = if !previous_poster.is_empty()
                    && std::path::Path::new(&previous_poster).is_file()
                    && self.config.settings.behavior.transition_ms > 0
                {
                    Some((previous_poster.clone(), self.config.settings.behavior.transition_ms))
                } else {
                    None
                };
                self.persist_config();
                self.sync_hotkeys();
                self.apply_linked_widget_preset_on_switch(&prev_config.path, &self.config.path.clone());
                self.record_manual_auto_switch_slot();
                self.generations.media_changed();
                self.session_snapshot(true);
                self.publish_policy(true);
                let start_res = self.start_domain();
                self.pending_start_transition = None;
                start_res?;
                self.retire_previous_poster(&previous_poster);
                self.record_recent();
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "set-video" | "set-gif" | "set-image" | "set-web" => {
                let outputs = self.ensure_topology_outputs();
                self.heal_current_config(&outputs);
                let monitor_mode = if !command.monitor_mode.is_empty() {
                    command.monitor_mode.as_str()
                } else {
                    self.config.monitor_mode.as_str()
                };
                let per_monitor = monitor_mode == "per-monitor";
                if !command.output.is_empty()
                    && per_monitor
                    && matches!(self.config.kind.as_str(), "video" | "gif" | "image" | "web")
                {
                    let (resolved_monitor, resolved_identity) =
                        self.resolve_command_target(&outputs, &command.output, &command.identity);
                    let mut assignments = self.active_assignments(&outputs);
                    for existing in &mut assignments {
                        sync_global_behavior(
                            &mut existing.settings.behavior,
                            &command.settings.behavior,
                        );
                    }
                    let mut assignment = OutputAssignment::default();
                    assignment.monitor = if resolved_monitor.is_empty() {
                        command.output.clone()
                    } else {
                        resolved_monitor
                    };
                    assignment.identity = if resolved_identity.is_empty() {
                        command.identity.clone()
                    } else {
                        resolved_identity
                    };
                    assignment.path = command.path.clone();
                    assignment.poster = if command.verb != "set-video" && command.poster.is_empty()
                    {
                        command.path.clone()
                    } else {
                        command.poster.clone()
                    };
                    assignment.fit = command.fit.clone();
                    assignment.rotation = command.rotation;
                    assignment.settings = command.settings.clone();
                    merge_assignment_resolved(&mut assignments, assignment, &outputs);
                    require(assignments.len() <= 8, "Output assignment bound")?;
                    let mut assign = Command::default();
                    assign.verb = "assign".into();
                    assign.output = command.output;
                    assign.identity = command.identity;
                    assign.assignments = assignments;
                    assign.monitor_mode = command.monitor_mode;
                    return self.execute_inner(assign, None);
                }
                let mut cmd = command;
                if !per_monitor {
                    cmd.output.clear();
                    cmd.identity.clear();
                }
                self.execute_selection(&cmd, false)?;
                Ok(self.snapshot(false))
            }
            "fit" => {
                let outputs = self.ensure_topology_outputs();
                self.heal_current_config(&outputs);
                let (resolved_monitor, _) =
                    self.resolve_command_target(&outputs, &command.output, &command.identity);
                let broadcast =
                    command.output.is_empty() || self.config.monitor_mode != "per-monitor";
                let matches_monitor = |monitor: &str| -> bool {
                    broadcast
                        || monitor == command.output
                        || (!resolved_monitor.is_empty() && monitor == resolved_monitor)
                };
                if broadcast || self.config.assignments.len() <= 1 || self.targets.len() <= 1 {
                    self.config.fit = command.fit.clone();
                }
                let mut target_id = None;
                let mut posters_to_sync = Vec::new();
                for t in &mut self.targets {
                    if matches_monitor(&t.mapping.monitor) {
                        t.assignment.fit = command.fit.clone();
                        t.poster_verified = false;
                        posters_to_sync.push((t.mapping.clone(), t.assignment.clone()));
                        if !broadcast {
                            target_id = Some(t.media.identity);
                        }
                    }
                }
                for assignment in &mut self.config.assignments {
                    if matches_monitor(&assignment.monitor) {
                        assignment.fit = command.fit.clone();
                    }
                }
                self.persist_config();
                if let Some(media) = &self.media {
                    media.set_fit(target_id, &command.fit);
                }
                for (mapping, assignment) in posters_to_sync {
                    let res = self.poster_for(&mapping, &assignment);
                    if let Some(target) = self
                        .targets
                        .iter_mut()
                        .find(|t| t.mapping.monitor == mapping.monitor)
                    {
                        match res {
                            Ok(()) => {
                                target.poster_verified = true;
                                target.poster_error.clear();
                            }
                            Err(err) => {
                                target.poster_verified = false;
                                target.poster_error = capability_message(&err);
                            }
                        }
                    }
                }
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "rotation" => {
                let outputs = self.ensure_topology_outputs();
                self.heal_current_config(&outputs);
                let (resolved_monitor, _) =
                    self.resolve_command_target(&outputs, &command.output, &command.identity);
                let broadcast =
                    command.output.is_empty() || self.config.monitor_mode != "per-monitor";
                let matches_monitor = |monitor: &str| -> bool {
                    broadcast
                        || monitor == command.output
                        || (!resolved_monitor.is_empty() && monitor == resolved_monitor)
                };
                if broadcast || self.config.assignments.len() <= 1 || self.targets.len() <= 1 {
                    self.config.rotation = command.rotation;
                }
                let mut target_id = None;
                let mut posters_to_sync = Vec::new();
                for t in &mut self.targets {
                    if matches_monitor(&t.mapping.monitor) {
                        t.assignment.rotation = command.rotation;
                        posters_to_sync.push((t.mapping.clone(), t.assignment.clone()));
                        if !broadcast {
                            target_id = Some(t.media.identity);
                        }
                    }
                }
                for assignment in &mut self.config.assignments {
                    if matches_monitor(&assignment.monitor) {
                        assignment.rotation = command.rotation;
                    }
                }
                self.persist_config();
                if let Some(media) = &self.media {
                    media.set_rotation(target_id, command.rotation);
                }
                for (mapping, assignment) in posters_to_sync {
                    let _ = self.poster_for(&mapping, &assignment);
                }
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "monitor-mode" => {
                self.config.monitor_mode = command.monitor_mode.clone();
                self.persist_config();
                if self.config.active && !self.config.path.is_empty() {
                    let all_same_media = self.targets.len() == self.topology.outputs.len().min(8)
                        && !self.targets.is_empty()
                        && self
                            .targets
                            .iter()
                            .all(|t| t.dynamic && t.assignment.path == self.config.path);
                    if matches!(self.config.monitor_mode.as_str(), "span" | "duplicate")
                        && all_same_media
                    {
                        if let Some(media) = &self.media {
                            if self.config.monitor_mode == "span" {
                                let crops = self.compute_span_crops();
                                media.set_span_crops(crops);
                            } else {
                                let cleared: Vec<_> = self
                                    .targets
                                    .iter()
                                    .filter(|t| t.dynamic)
                                    .map(|t| (t.media.identity, None))
                                    .collect();
                                media.set_span_crops(cleared);
                            }
                        } else {
                            self.start_domain()?;
                        }
                    } else {
                        self.start_domain()?;
                    }
                }
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "settings" => {
                let outputs = self.ensure_topology_outputs();
                self.heal_current_config(&outputs);
                let prev_auto = {
                    let sig = auto_switch_signature(&self.config.settings.behavior);
                    (
                        sig.0.to_string(),
                        sig.1.to_string(),
                        sig.2.to_string(),
                        sig.3.to_string(),
                        sig.4.to_string(),
                        sig.5,
                        sig.6,
                    )
                };
                let (resolved_monitor, _) =
                    self.resolve_command_target(&outputs, &command.output, &command.identity);
                if !command.output.is_empty()
                    && self.config.assignments.is_empty()
                    && self.config.monitor_mode == "per-monitor"
                    && self.targets.len() > 1
                {
                    self.config.assignments = self.active_assignments(&outputs);
                }
                let broadcast =
                    command.output.is_empty() || self.config.monitor_mode != "per-monitor";
                let matches_monitor = |monitor: &str| -> bool {
                    broadcast
                        || monitor == command.output
                        || (!resolved_monitor.is_empty() && monitor == resolved_monitor)
                };
                if !self.config.assignments.is_empty() {
                    for assignment in &mut self.config.assignments {
                        if matches_monitor(&assignment.monitor) {
                            assignment.settings = command.settings.clone();
                        } else {
                            sync_global_behavior(
                                &mut assignment.settings.behavior,
                                &command.settings.behavior,
                            );
                        }
                    }
                    if broadcast || self.config.assignments.len() <= 1 || self.targets.len() <= 1
                    {
                        self.config.settings = command.settings.clone();
                    } else {
                        sync_global_behavior(
                            &mut self.config.settings.behavior,
                            &command.settings.behavior,
                        );
                    }
                } else {
                    self.config.settings = command.settings.clone();
                }
                for target in &mut self.targets {
                    if matches_monitor(&target.mapping.monitor) {
                        target.assignment.settings = command.settings.clone();
                    } else {
                        sync_global_behavior(
                            &mut target.assignment.settings.behavior,
                            &command.settings.behavior,
                        );
                    }
                }
                self.persist_config();
                self.sync_hotkeys();
                if self.config.settings.behavior.auto_switch_mode == "off" {
                    self.auto_switch_slot.clear();
                    self.last_auto_switch_applied_slot.clear();
                } else {
                    let next_auto = {
                        let sig = auto_switch_signature(&self.config.settings.behavior);
                        (
                            sig.0.to_string(),
                            sig.1.to_string(),
                            sig.2.to_string(),
                            sig.3.to_string(),
                            sig.4.to_string(),
                            sig.5,
                            sig.6,
                        )
                    };
                    if next_auto != prev_auto {
                        self.service_auto_switch(AutoSwitchTrigger::UserConfigChanged);
                    }
                }
                self.power_policy();
                self.publish_policy(true);
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "status" => Ok(self.snapshot(false)),
            "diagnostics" => Ok(self.snapshot(true)),
            "fix-fit" => {
                wallpaper::set_wallpaper_fit_fill()?;
                if self.config.active && self.media.is_none() && self.config.kind != "web" {
                    self.start_domain()?;
                } else if let Some(media) = &self.media {
                    media.native_state_changed();
                }
                Ok(self.snapshot(false))
            }
            "pause" => {
                self.preloader.clear();
                self.policy.set(PAUSED, true);
                self.publish_policy(true);
                self.state = if self.media.is_some() {
                    "quiescent-retained".to_string()
                } else {
                    self.state.clone()
                };
                Ok(self.snapshot(false))
            }
            "resume" => {
                self.invalidate_all_coverage();
                self.policy.set(PAUSED, false);
                self.clear_resource_restore();
                self.session_snapshot(true);
                if self.media.is_none()
                    && matches!(self.config.kind.as_str(), "video" | "gif" | "image" | "web")
                    && self.config.active
                    && !self
                        .policy
                        .has(SUSPENDING | SAVER | REMOTE | LOCKED | policy::DISPLAY_OFF)
                {
                    self.start_domain()?;
                } else {
                    self.publish_policy(true);
                    if let Some(media) = &self.media {
                        media.presentation_changed();
                        self.ensure_hosts_attached();
                        self.state = if self.config.kind == "image" {
                            "static-gpu"
                        } else if self.policy.eligible() {
                            "video"
                        } else {
                            "quiescent-retained"
                        }
                        .into();
                    }
                }
                Ok(self.snapshot(false))
            }
            "stop" | "restore" => {
                self.suspended_restore = false;
                self.hibernated = false;
                self.hibernate_due_at = None;
                self.clear_resource_restore();
                self.needs_rebuild = false;
                self.rebuild_at = None;
                self.config.active = false;
                self.persist_config();
                self.rotations.clear();
                self.shutdown = true;
                self.policy.set(STOPPING, true);
                self.taskbar_hud.restore();
                self.widgets.restore();
                self.stop_domain();
                self.state = "stopped".into();
                let mut value = self.snapshot(false);
                if command.verb == "restore" {
                    value.set(
                        "static_restore",
                        wallpaper::restore_managed_wallpapers("", false),
                    );
                }
                let _ = fileio::write_json(&self.directory.join("last-status.json"), &value);
                Ok(value)
            }
            "start" | "autostart" => {
                self.hibernated = false;
                self.hibernate_due_at = None;
                self.boot_boost_until = Some(Instant::now() + Duration::from_secs(15));
                let candidate = match restored {
                    Some(config) => config.clone(),
                    None => {
                        let cfg_path = self.directory.join("config.json");
                        if cfg_path.is_file() {
                            Config::parse(&fileio::read_json(&cfg_path, fileio::MESSAGE_LIMIT)?)?
                        } else {
                            Config::default()
                        }
                    }
                };
                let has_media = candidate.active
                    && matches!(candidate.kind.as_str(), "video" | "gif" | "image" | "web");
                if !has_media {
                    self.load_remaining_desktop_tools();
                }
                if command.verb == "autostart"
                    && !candidate.active
                    && !self.taskbar_settings.enabled
                    && !self.start_menu_settings.enabled
                    && !self.shell_panels_settings.enabled
                    && !self.explorer_settings.enabled
                    && !self.radial_settings.enabled
                    && !self.taskbar_hud_settings.enabled
                    && !self.widgets_settings.any_active()
                    && !self.top_bar_settings.enabled
                    && !self.cursor_settings.enabled
                    && !self.lock_screen_settings.sync_os_lock_wallpaper
                    && !self.lock_screen_settings.live_standby_enabled
                    && !self.lock_screen_settings.native_live_lock_enabled
                {
                    self.config = candidate;
                    self.state = "stopped".into();
                    self.shutdown = true;
                    return Ok(self.snapshot(false));
                }
                self.config = candidate;
                if !has_media {
                    self.state = "desktop-tools".into();
                    startup_trace().mark_desktop_tools_ready();
                    self.attach_tray();
                    self.sync_hotkeys();
                    if self.taskbar_settings.enabled {
                        self.sync_taskbar();
                    }
                    if self.start_menu_settings.enabled {
                        self.sync_start_menu();
                    }
                    if self.taskbar_hud_settings.enabled {
                        self.sync_taskbar_hud(true);
                    }
                    if self.widgets_settings.any_active() {
                        self.sync_widgets(true);
                    }
                    self.maybe_sync_lock_poster();
                    self.persist_status();
                    return Ok(self.snapshot(false));
                }
                self.clear_resource_restore();
                self.needs_rebuild = false;
                self.rebuild_at = None;
                self.recovery_attempts = 0;
                let topology = inspect_topology(true);
                let mut config_dirty = self.heal_current_config(&topology.outputs);
                if self.heal_config_posters() {
                    config_dirty = true;
                }
                if config_dirty {
                    self.persist_config();
                }
                self.apply_startup_auto_switch();
                self.advance_playlists_for_trigger("startup");
                self.generations.media_changed();
                self.generations.host += 1;
                self.generations.graphics += 1;
                self.session_snapshot(true);
                self.start_domain_with_options(
                    Some(topology),
                    false,
                    command.verb == "autostart",
                )?;
                if command.verb == "autostart" {
                    self.load_remaining_desktop_tools();
                    self.deferred_tools_due = None;
                    if !self.config.poster.is_empty() {
                        self.sync_adaptive_wallpaper_tint();
                        self.deferred_tint_due = None;
                    } else {
                        self.deferred_tint_due =
                            Some(Instant::now() + Duration::from_millis(40));
                    }
                } else {
                    self.load_remaining_desktop_tools();
                }
                if self.taskbar_settings.enabled && self.taskbar_status_sig.2 == 0 {
                    self.taskbar_dirty = true;
                }
                if self.start_menu_settings.enabled && self.start_menu_status_sig.2 == 0 {
                    self.start_menu_dirty = true;
                }
                self.record_recent();
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "taskbar-config" => {
                let next = TaskbarSettings::parse(&command.payload)?;
                let _ = fileio::write_json(&self.directory.join("taskbar.json"), &next.json());
                self.taskbar_settings = next;
                if self.taskbar_settings.enabled && !self.taskbar.is_tap_attached() {
                    self.taskbar.reset_tap_retries();
                }
                self.taskbar.apply(&self.taskbar_settings);
                if self.top_bar_settings.enabled {
                    self.top_bar.refresh_work_areas_and_reposition();
                }
                self.sync_shell_panels_island_integration();
                self.shell_panels.apply(&self.shell_panels_settings);
                self.start_menu.apply(&self.start_menu_settings);
                self.taskbar_last_eval = Some(Instant::now());
                self.taskbar_dirty = false;
                self.taskbar_dirty_at = None;
                let tb_sig = self.taskbar.status_signature();
                self.taskbar_status_sig = tb_sig;
                self.taskbar_recheck_until = if litewall_win::session::windows_build() >= 22000
                    && self.taskbar_status_sig.2 == 0
                {
                    Some(Instant::now() + Duration::from_secs(20))
                } else {
                    None
                };
                self.attach_tray();
                if self.taskbar_hud_settings.enabled {
                    self.sync_taskbar_hud(false);
                }
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "taskbar-restore" => {
                if command.payload.is_object() {
                    if let Ok(parsed) = TaskbarSettings::parse(&command.payload) {
                        self.taskbar_settings = parsed;
                    }
                }
                self.taskbar_settings.enabled = false;
                let _ = fileio::write_json(
                    &self.directory.join("taskbar.json"),
                    &self.taskbar_settings.json(),
                );
                self.taskbar.restore_live();
                self.taskbar.reset_tap_retries();
                self.taskbar_dirty = false;
                self.taskbar_dirty_at = None;
                self.taskbar_recheck_until = None;
                self.taskbar_status_sig = self.taskbar.status_signature();
                if self.taskbar_hud_settings.enabled {
                    self.sync_taskbar_hud(false);
                }
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "top-bar-config" => {
                let next = TopBarSettings::parse(&command.payload)?;
                let _ = fileio::write_json(&self.directory.join("top-bar.json"), &next.json());
                self.top_bar_settings = next;
                self.top_bar_capturing = false;
                let playing = self.config.active && !self.policy.has(PAUSED);
                self.top_bar.apply(&self.top_bar_settings, playing);
                self.sync_shell_panels_island_integration();
                self.shell_panels.apply(&self.shell_panels_settings);
                self.top_bar_fg_checked = None;
                self.sync_hotkeys();
                self.attach_tray();
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "top-bar-restore" => {
                if command.payload.is_object() {
                    if let Ok(parsed) = TopBarSettings::parse(&command.payload) {
                        self.top_bar_settings = parsed;
                    }
                }
                self.top_bar_settings.enabled = false;
                let _ = fileio::write_json(
                    &self.directory.join("top-bar.json"),
                    &self.top_bar_settings.json(),
                );
                self.top_bar.restore();
                self.sync_shell_panels_island_integration();
                self.shell_panels.apply(&self.shell_panels_settings);
                self.sync_hotkeys();
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "top-bar-capture" => {
                let capturing = command
                    .payload
                    .get("capturing")
                    .and_then(Json::as_bool)
                    .unwrap_or(false);
                self.top_bar_capturing = capturing;
                self.sync_hotkeys();
                Ok(self.snapshot(false))
            }
            "cursor-config" => {
                let next = CursorSettings::parse(&command.payload)?;
                let _ = fileio::write_json(&self.directory.join("cursor.json"), &next.json());
                self.cursor_settings = next;
                self.cursor.apply(&self.cursor_settings);
                self.attach_tray();
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "cursor-restore" => {
                if command.payload.is_object() {
                    if let Ok(parsed) = CursorSettings::parse(&command.payload) {
                        self.cursor_settings = parsed;
                    }
                }
                self.cursor_settings.enabled = false;
                let _ = fileio::write_json(
                    &self.directory.join("cursor.json"),
                    &self.cursor_settings.json(),
                );
                self.cursor.restore();
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "lock-screen-config" => {
                let next = LockScreenSettings::parse(&command.payload)?;
                let _ = fileio::write_json(&self.directory.join("lock-screen.json"), &next.json());
                self.lock_screen_settings = next;
                self.lock_screen.apply_settings(&self.lock_screen_settings);
                self.maybe_sync_lock_poster();
                self.sync_native_lock_engine();
                self.sync_hotkeys();
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "lock-screen-activate" => {
                let preview = command.payload.bool_field("preview").unwrap_or(false);
                self.activate_lock_screen(preview);
                Ok(self.snapshot(false))
            }
            "lock-screen-dismiss" => {
                self.dismiss_lock_screen_with_os(false);
                Ok(self.snapshot(false))
            }
            "lock-screen-sync-now" => {
                if let Some(p) = self.resolve_lock_poster_path() {
                    self.lock_screen.sync_os_poster_force(&p);
                    self.top_bar
                        .push_notification("Lock Screen", "Syncing Windows Lock Screen poster");
                } else {
                    self.lock_screen
                        .set_sync_status("Choose a wallpaper first to sync to Windows Lock Screen");
                }
                self.sync_native_lock_engine();
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "lock-screen-service-install" => {
                let exe = std::env::current_exe()
                    .map_err(|e| Error::new(format!("runtime executable path: {e}")))?;
                let install_dir = exe
                    .parent()
                    .ok_or_else(|| Error::new("runtime directory unavailable"))?;
                litewall_win::lock_service::install_service_elevated(install_dir, &exe)?;
                litewall_win::lock_service::invalidate_service_status_cache();
                self.lock_screen_settings.native_live_lock_enabled = true;
                let _ = fileio::write_json(
                    &self.directory.join("lock-screen.json"),
                    &self.lock_screen_settings.json(),
                );
                self.sync_native_lock_engine();
                self.top_bar
                    .push_notification("Lock Screen", "Win+L Live Engine installed & active");
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "lock-screen-service-uninstall" => {
                let exe = std::env::current_exe()
                    .map_err(|e| Error::new(format!("runtime executable path: {e}")))?;
                let install_dir = exe
                    .parent()
                    .ok_or_else(|| Error::new("runtime directory unavailable"))?;
                litewall_win::lock_service::uninstall_service_elevated(install_dir)?;
                litewall_win::lock_service::invalidate_service_status_cache();
                self.lock_screen_settings.native_live_lock_enabled = false;
                let _ = fileio::write_json(
                    &self.directory.join("lock-screen.json"),
                    &self.lock_screen_settings.json(),
                );
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "lock-screen-guard-reset" => {
                litewall_win::lock_service::reset_crash_guard()?;
                litewall_win::lock_service::invalidate_service_status_cache();
                self.sync_native_lock_engine();
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "taskbar-hud-config" => {
                let next = TaskbarHudSettings::parse(&command.payload)?;
                let _ = fileio::write_json(&self.directory.join("taskbar-hud.json"), &next.json());
                self.taskbar_hud_settings = next;
                self.sync_taskbar_hud(true);
                if self.taskbar_settings.enabled && self.taskbar.effective_style() == "islands" {
                    self.sync_taskbar();
                }
                self.attach_tray();
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "taskbar-hud-restore" => {
                if command.payload.is_object() {
                    if let Ok(parsed) = TaskbarHudSettings::parse(&command.payload) {
                        self.taskbar_hud_settings = parsed;
                    }
                }
                self.taskbar_hud_settings.enabled = false;
                let _ = fileio::write_json(
                    &self.directory.join("taskbar-hud.json"),
                    &self.taskbar_hud_settings.json(),
                );
                self.taskbar_hud.restore();
                self.taskbar_hud_dirty = false;
                if self.taskbar_settings.enabled && self.taskbar.effective_style() == "islands" {
                    self.sync_taskbar();
                }
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "widgets-config" => {
                let next = WidgetsSettings::parse(&command.payload)?;
                let _ = fileio::write_json(&self.directory.join("widgets.json"), &next.json());
                self.widgets_settings = next;
                self.sync_widgets(true);
                self.attach_tray();
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "widgets-restore" => {
                let wgt_path = self.directory.join("widgets.json");
                if command.payload.get("widgets").is_some() {
                    if let Ok(parsed) = WidgetsSettings::parse(&command.payload) {
                        self.widgets_settings = parsed;
                    }
                } else if wgt_path.is_file() {
                    if let Ok(parsed) = fileio::read_json(&wgt_path, fileio::MESSAGE_LIMIT)
                        .and_then(|v| WidgetsSettings::parse(&v))
                    {
                        self.widgets_settings = parsed;
                    }
                }
                self.widgets_settings.enabled = false;
                let _ = fileio::write_json(&wgt_path, &self.widgets_settings.json());
                self.widgets.restore();
                self.widgets_dirty = false;
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "widget-preset-apply" => {
                let name = command.payload.str_field("name").unwrap_or("").trim();
                if self.apply_named_widget_preset(name) {
                    self.persist_status_throttled();
                    Ok(self.snapshot(false))
                } else {
                    Err(Error::new("Widget preset not found"))
                }
            }
            "widgets-capture" => {
                let dir = command
                    .payload
                    .str_field("dir")
                    .filter(|s| !s.trim().is_empty())
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| self.directory.join("widget-captures"));
                let fps = self.current_wallpaper_fps();
                let poster = self.active_poster_path();
                let report = self.widgets.capture_all_widgets(
                    &dir,
                    &mut self.telemetry,
                    fps,
                    &self.state,
                    &poster,
                )?;
                Ok(report)
            }
            "start-menu-config" => {
                let next = StartMenuSettings::parse(&command.payload)?;
                let _ = fileio::write_json(&self.directory.join("start-menu.json"), &next.json());
                self.start_menu_settings = next;
                if self.start_menu_settings.enabled
                    && self.start_menu.status_signature().1 != TapStatus::Attached
                {
                    self.start_menu.reset_tap_retries();
                }
                self.start_menu.apply(&self.start_menu_settings);
                self.start_menu_last_eval = Some(Instant::now());
                self.start_menu_dirty = false;
                let sm_sig = self.start_menu.status_signature();
                self.start_menu_status_sig = sm_sig;
                self.start_menu_recheck_until = if self.start_menu_status_sig.2 == 0 {
                    Some(Instant::now() + Duration::from_secs(15))
                } else {
                    None
                };
                self.attach_tray();
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "start-menu-restore" => {
                if command.payload.is_object() {
                    if let Ok(parsed) = StartMenuSettings::parse(&command.payload) {
                        self.start_menu_settings = parsed;
                    }
                }
                self.start_menu_settings.enabled = false;
                let _ = fileio::write_json(
                    &self.directory.join("start-menu.json"),
                    &self.start_menu_settings.json(),
                );
                self.start_menu.restore_live();
                self.start_menu_dirty = false;
                self.start_menu_recheck_until = None;
                self.start_menu_status_sig = self.start_menu.status_signature();
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "shell-panels-config" => {
                let next = ShellPanelsSettings::parse(&command.payload)?;
                let _ = fileio::write_json(&self.directory.join("shell-panels.json"), &next.json());
                self.shell_panels_settings = next;
                if self.shell_panels_settings.enabled {
                    self.shell_panels.reset_retries();
                }
                self.taskbar.set_flyout_glass(&self.shell_panels_settings);
                self.sync_shell_panels_island_integration();
                self.shell_panels.apply(&self.shell_panels_settings);
                self.shell_panels_last_eval = Some(Instant::now());
                self.shell_panels_dirty = false;
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "shell-panels-restore" => {
                if command.payload.is_object() {
                    if let Ok(parsed) = ShellPanelsSettings::parse(&command.payload) {
                        self.shell_panels_settings = parsed;
                    }
                }
                self.shell_panels_settings.enabled = false;
                let _ = fileio::write_json(
                    &self.directory.join("shell-panels.json"),
                    &self.shell_panels_settings.json(),
                );
                self.taskbar.set_flyout_glass(&self.shell_panels_settings);
                self.shell_panels.restore();
                self.shell_panels_dirty = false;
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "explorer-config" => {
                let next = ExplorerSettings::parse(&command.payload)?;
                let _ = fileio::write_json(&self.directory.join("explorer.json"), &next.json());
                self.explorer_settings = next;
                if self.explorer_settings.enabled {
                    self.explorer.reset_retries();
                }
                self.explorer.apply(&self.explorer_settings);
                self.explorer_last_eval = Some(Instant::now());
                self.explorer_dirty = false;
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "explorer-restore" => {
                if command.payload.is_object() {
                    if let Ok(parsed) = ExplorerSettings::parse(&command.payload) {
                        self.explorer_settings = parsed;
                    }
                }
                self.explorer_settings.enabled = false;
                let _ = fileio::write_json(
                    &self.directory.join("explorer.json"),
                    &self.explorer_settings.json(),
                );
                self.explorer.restore();
                self.explorer_dirty = false;
                self.persist_status();
                Ok(self.snapshot(false))
            }
            "radial-config" => {
                let next = RadialSettings::parse(&command.payload)?;
                let _ = fileio::write_json(&self.directory.join("radial-wheel.json"), &next.json());
                self.radial_settings = next;
                self.radial.apply_settings(&self.radial_settings);
                self.sync_radial_visibility();
                self.sync_hotkeys();
                self.attach_tray();
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.persist_status_throttled();
                Ok(self.snapshot(false))
            }
            "radial-open" => {
                self.attach_tray();
                self.sync_hotkeys();
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                self.radial.open_at_cursor();
                Ok(self.snapshot(false))
            }
            "radial-close" => {
                self.radial.begin_close();
                Ok(self.snapshot(false))
            }
            "radial-toggle" => {
                self.attach_tray();
                self.sync_hotkeys();
                if self.state == "starting" {
                    self.state = "desktop-tools".into();
                }
                let own_pid = unsafe { GetCurrentProcessId() };
                self.radial
                    .toggle_at_cursor_checked(own_pid, exclusive_d3d_fullscreen_active());
                Ok(self.snapshot(false))
            }
            "radial-capture" => {
                let capturing = command
                    .payload
                    .get("capturing")
                    .and_then(Json::as_bool)
                    .unwrap_or(false);
                self.radial_capturing = capturing;
                self.sync_hotkeys();
                Ok(self.snapshot(false))
            }
            "hotkey" => {
                let action = HotkeyAction::from_name(&command.path)
                    .or_else(|| HotkeyAction::from_id(command.direction.max(0) as usize));
                if let Some(action) = action {
                    self.handle_hotkey_action(action);
                    Ok(self.snapshot(false))
                } else {
                    Err(Error::new(format!(
                        "unknown hotkey action (direction={}, path={})",
                        command.direction, command.path
                    )))
                }
            }
            "playlist" | "next" | "previous" => {
                self.execute_rotation(&command)?;
                Ok(self.snapshot(false))
            }
            other => Err(Error::new(format!("unknown command {other}"))),
        }
    }

    fn execute_selection(&mut self, command: &Command, _restore: bool) -> Result<()> {
        let previous_poster = self.config.poster.clone();
        let previous_config = self.config.clone();
        let mut candidate = Config::default();
        candidate.kind = match command.verb.as_str() {
            "set-video" => "video".into(),
            "set-gif" => "gif".into(),
            "set-web" => "web".into(),
            _ => "image".into(),
        };
        candidate.fit = command.fit.clone();
        candidate.rotation = command.rotation;
        candidate.monitor_mode = if command.monitor_mode.is_empty() {
            self.config.monitor_mode.clone()
        } else {
            command.monitor_mode.clone()
        };
        let outputs = self.ensure_topology_outputs();
        let (resolved_monitor, _) =
            self.resolve_command_target(&outputs, &command.output, &command.identity);
        candidate.output = if candidate.monitor_mode != "per-monitor" || command.output.is_empty() {
            String::new()
        } else if !resolved_monitor.is_empty() {
            resolved_monitor
        } else {
            command.output.clone()
        };
        candidate.settings = command.settings.clone();
        if candidate.kind == "web" {
            let parsed = parse_web_source(&command.path)?;
            candidate.path = parsed.raw_url;
            let copied_poster = if !command.poster.is_empty() {
                if let Ok(poster_source) = paths::absolute(std::path::Path::new(&command.poster)) {
                    if poster_source.is_file() && imaging::validate_image(&poster_source).is_ok() {
                        if let Ok(poster_dir) = paths::poster_directory() {
                            if std::fs::create_dir_all(&poster_dir).is_ok() {
                                let ext = poster_source
                                    .extension()
                                    .map(|v| v.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "png".into());
                                let target = poster_dir.join(format!("poster-{}.{ext}", guid_string()));
                                if fileio::copy_file(&poster_source, &target).is_ok() {
                                    Some(target.to_string_lossy().to_string())
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            candidate.poster = copied_poster.unwrap_or_default();
        } else {
            let absolute = paths::absolute(std::path::Path::new(&command.path))?;
            require(
                !absolute.to_string_lossy().starts_with(r"\\") && absolute.is_file(),
                "local asset file required",
            )?;
            candidate.path = absolute.to_string_lossy().to_string();
            if candidate.kind == "video" {
                let poster_source = paths::absolute(std::path::Path::new(&command.poster))?;
                imaging::validate_image(&poster_source)?;
                let poster_dir = paths::poster_directory()?;
                std::fs::create_dir_all(&poster_dir)
                    .map_err(|error| Error::new(format!("poster directory: {error}")))?;
                let id = guid_string();
                let extension = poster_source
                    .extension()
                    .map(|value| value.to_string_lossy().to_string())
                    .unwrap_or_default();
                let target = poster_dir.join(format!("poster-{id}.{extension}"));
                fileio::copy_file(&poster_source, &target)?;
                candidate.poster = target.to_string_lossy().to_string();
            } else {
                imaging::validate_image(&absolute)?;
                candidate.poster = candidate.path.clone();
            }
        }
        let can_hot_swap = self.media.is_some()
            && candidate.kind != "web"
            && previous_config.kind != "web"
            && candidate.monitor_mode == previous_config.monitor_mode
            && candidate.output == previous_config.output;
        if can_hot_swap {
            candidate.active = true;
            self.config = candidate.clone();
            if self.try_hot_swap_media() {
                self.persist_config();
                self.sync_hotkeys();
                self.maybe_sync_lock_poster();
                self.apply_linked_widget_preset_on_switch(&previous_config.path, &self.config.path.clone());
                self.record_manual_auto_switch_slot();
                self.retire_previous_poster(&previous_poster);
                self.record_recent();
                self.persist_status();
                return Ok(());
            }
            self.config = previous_config.clone();
        } else if candidate.kind == "web"
            && previous_config.kind == "web"
            && candidate.monitor_mode == previous_config.monitor_mode
            && candidate.output == previous_config.output
        {
            candidate.active = true;
            self.config = candidate.clone();
            if self.try_hot_swap_web() {
                self.persist_config();
                self.sync_hotkeys();
                self.maybe_sync_lock_poster();
                self.apply_linked_widget_preset_on_switch(&previous_config.path, &self.config.path.clone());
                self.record_manual_auto_switch_slot();
                self.retire_previous_poster(&previous_poster);
                self.record_recent();
                self.persist_status();
                return Ok(());
            }
            self.config = previous_config.clone();
        }
        self.pending_start_transition = if !previous_poster.is_empty()
            && std::path::Path::new(&previous_poster).is_file()
            && candidate.settings.behavior.transition_ms > 0
        {
            Some((previous_poster.clone(), candidate.settings.behavior.transition_ms))
        } else {
            None
        };
        self.stop_domain();
        self.clear_resource_restore();
        self.hibernated = false;
        self.hibernate_due_at = None;
        self.needs_rebuild = false;
        self.rebuild_at = None;
        self.recovery_attempts = 0;
        self.gpu_guard.reset_for_manual_apply();
        self.persist_gpu_guard();
        self.gpu_stable_since = None;
        self.generations.media_changed();
        self.generations.host += 1;
        self.generations.graphics += 1;
        let _ = wallpaper::restore_managed_wallpapers(
            &candidate.output,
            candidate.output.is_empty(),
        );
        let applied_path = candidate.path.clone();
        candidate.active = true;
        self.config = candidate;
        self.persist_config();
        self.sync_hotkeys();
        self.apply_linked_widget_preset_on_switch(&previous_config.path, &applied_path);
        self.record_manual_auto_switch_slot();
        self.session_snapshot(true);
        self.publish_policy(false);
        let start_res = self.start_domain();
        self.pending_start_transition = None;
        start_res?;
        self.retire_previous_poster(&previous_poster);
        self.record_recent();
        self.persist_status();
        Ok(())
    }

    fn retire_previous_poster(&self, previous: &str) {
        if previous.is_empty() || previous == self.config.poster || previous == self.config.path {
            return;
        }
        if self
            .config
            .assignments
            .iter()
            .any(|assignment| assignment.poster == previous)
        {
            return;
        }
        let path = std::path::Path::new(previous);
        let in_poster_dir = paths::poster_directory()
            .ok()
            .is_some_and(|dir| path.parent() == Some(&dir))
            || paths::legacy_poster_directory()
                .is_some_and(|dir| path.parent() == Some(&dir));
        if in_poster_dir
            && path
                .file_name()
                .map(|name| {
                    let name = name.to_string_lossy();
                    name.len() >= 46 && name.starts_with("poster-{")
                })
                .unwrap_or(false)
            && !wallpaper::poster_file_in_use(previous)
        {
            let _ = std::fs::remove_file(path);
        }
    }

    fn execute_rotation(&mut self, command: &Command) -> Result<()> {
        let outputs = self.ensure_topology_outputs();
        self.heal_current_config(&outputs);
        let (resolved_monitor, _) =
            self.resolve_command_target(&outputs, &command.output, &command.identity);
        let mut assignments = self.active_assignments(&outputs);
        if assignments.is_empty() && command.verb == "playlist" {
            let target_out = outputs
                .iter()
                .find(|o| o.supported)
                .or_else(|| outputs.first());
            if let Some(out) = target_out {
                let mut a = OutputAssignment::default();
                a.monitor = out.monitor.clone();
                a.identity = out.stable_identity.clone();
                a.fit = self.config.fit.clone();
                a.settings = self.config.settings.clone();
                assignments.push(a);
            }
        }
        require(
            !assignments.is_empty(),
            "Apply a wallpaper before starting a playlist",
        )?;
        let lists = playlists::load_playlists()?;
        for assignment in &mut assignments {
            if !command.output.is_empty()
                && command.output != assignment.monitor
                && (resolved_monitor.is_empty() || resolved_monitor != assignment.monitor)
            {
                continue;
            }
            if command.verb == "playlist" {
                let playlist = lists
                    .iter()
                    .find(|playlist| playlist.id == command.playlist)
                    .cloned()
                    .ok_or_else(|| Error::new("Choose a nonempty playlist"))?;
                require(!playlist.items.is_empty(), "Choose a nonempty playlist")?;
                let mut start_idx = 0usize;
                let mut last_err = None;
                for idx in 0..playlist.items.len() {
                    match self.select_playlist_item(assignment, &playlist, idx) {
                        Ok(()) => {
                            start_idx = idx;
                            last_err = None;
                            break;
                        }
                        Err(e) => last_err = Some(e),
                    }
                }
                if let Some(err) = last_err {
                    return Err(err);
                }
                let mut cursor = PlaylistCursor::default();
                cursor.reset(&playlist, start_idx, &mut self.rng);
                self.rotations.insert(
                    assignment.monitor.clone(),
                    Rotation {
                        playlist,
                        cursor,
                        due: None,
                        remaining: None,
                        eligible: false,
                    },
                );
            } else {
                let direction = if command.verb == "next" { 1 } else { -1 };
                if let Some(playlist_id) = self
                    .rotations
                    .get(&assignment.monitor)
                    .map(|rotation| rotation.playlist.id.clone())
                {
                    let playlist = lists
                        .iter()
                        .find(|playlist| playlist.id == playlist_id)
                        .cloned()
                        .ok_or_else(|| {
                            Error::new("Playlist was deleted; apply another wallpaper")
                        })?;
                    let mut chosen_ok = false;
                    let mut last_err: Option<Error> = None;
                    for _ in 0..playlist.items.len().max(1) {
                        let next_idx = {
                            let rotation = self.rotations.get_mut(&assignment.monitor).unwrap();
                            if playlist.json().dump() != rotation.playlist.json().dump() {
                                rotation.playlist = playlist.clone();
                                let mut cursor = PlaylistCursor::default();
                                cursor.reset(&playlist, assignment.playlist_index, &mut self.rng);
                                rotation.cursor = cursor;
                            }
                            match rotation.cursor.move_(&playlist, direction) {
                                Some(index) => {
                                    rotation.eligible = false;
                                    rotation.due = None;
                                    rotation.remaining = None;
                                    Some(index)
                                }
                                None => {
                                    rotation.due = None;
                                    rotation.remaining = None;
                                    rotation.eligible = false;
                                    None
                                }
                            }
                        };
                        let Some(index) = next_idx else {
                            break;
                        };
                        match self.select_playlist_item(assignment, &playlist, index) {
                            Ok(()) => {
                                chosen_ok = true;
                                break;
                            }
                            Err(e) => {
                                last_err = Some(e);
                            }
                        }
                    }
                    if !chosen_ok {
                        if let Some(err) = last_err {
                            return Err(err);
                        }
                        continue;
                    }
                } else {
                    let library = Self::library_media_entries();
                    let (next_path, next_poster) =
                        Self::cycle_library_items(&library, &assignment.path, direction)
                            .ok_or_else(|| {
                                Error::new(
                                    "No playlist or additional library wallpaper on this output",
                                )
                            })?;
                    assignment.path = next_path;
                    assignment.poster = next_poster;
                    assignment.playlist.clear();
                    assignment.playlist_index = 0;
                    *assignment = self.validate_assignment(assignment.clone())?;
                }
            }
        }
        playlists::save_playlists(&lists)?;
        let mut assign = Command::default();
        assign.verb = "assign".into();
        assign.assignments = assignments;
        self.execute_inner(assign, None)?;
        Ok(())
    }

    fn sync_adaptive_wallpaper_tint(&mut self) {
        let poster_path = if !self.config.poster.is_empty() {
            self.config.poster.as_str()
        } else {
            self.config
                .assignments
                .first()
                .map(|a| a.poster.as_str())
                .unwrap_or("")
        };
        if poster_path == self.adaptive_tint_poster {
            return;
        }
        self.adaptive_tint_poster = poster_path.to_string();
        let (rgb, is_light) = if !poster_path.is_empty() {
            imaging::sample_wallpaper_ambient_tint(std::path::Path::new(poster_path))
                .unwrap_or_else(|| (0, litewall_win::taskbar::read_system_uses_light_theme()))
        } else {
            (0, litewall_win::taskbar::read_system_uses_light_theme())
        };
        self.taskbar.set_adaptive_tint(rgb, is_light);
        self.start_menu.set_adaptive_tint(rgb, is_light);
        self.shell_panels.set_adaptive_tint(rgb, is_light);
        self.explorer.set_adaptive_tint(rgb, is_light);
        self.top_bar.set_adaptive_tint(rgb, is_light);
        self.taskbar_hud.set_adaptive_tint(rgb, is_light);
        self.widgets.set_wallpaper_is_light(is_light);
        if self.widgets_settings.any_active() {
            self.widgets_dirty = true;
        }
        if self.taskbar_settings.enabled {
            self.taskbar_dirty = true;
        }
        if self.start_menu_settings.enabled {
            self.start_menu_dirty = true;
        }
        if self.shell_panels_settings.enabled {
            self.shell_panels_dirty = true;
        }
        if self.explorer_settings.enabled {
            self.explorer_dirty = true;
        }
    }

    fn snapshot(&mut self, diagnostics: bool) -> Json {
        let mut value = Json::object();
        value
            .set("product", "Lite Wallpaper")
            .set("control_protocol", 3)
            .set("schema", 1)
            .set("version", build::VERSION)
            .set("build", build::metadata())
            .set("pid", f64::from(unsafe { GetCurrentProcessId() }))
            .set("state", self.state.clone())
            .set("startup", startup_trace().json())
            .set("control_qos", self.qos.json());
        let mut tray = Json::object();
        tray.set("owner", "runtime")
            .set("registered", self.tray.registered())
            .set("registrations", f64::from(self.tray.registrations()));
        value.set("tray", tray);
        value
            .set(
                "executable",
                paths::executable()
                    .map(|path| path.to_string_lossy().to_string())
                    .unwrap_or_default(),
            )
            .set(
                "data_directory",
                self.directory.to_string_lossy().to_string(),
            )
            .set("configuration", self.config.json())
            .set("topology", self.topology.json())
            .set(
                "windows_build",
                f64::from(litewall_win::session::windows_build()),
            )
            .set("ac_dc_source", f64::from(self.ac_dc))
            .set("energy_saver_active", self.energy_saver_active)
            .set("battery_saver_active", self.saver_active)
            .set("elapsed_seconds", self.started.elapsed().as_secs_f64());
        if diagnostics {
            value.set("restore_store", fileio::restore_store(&self.directory));
        }
        let mut resources = Json::object();
        resources
            .set("api", "QueryMemoryResourceNotification")
            .set("low_memory", self.memory_low_active)
            .set("kernel_low_memory", self.kernel_memory_low)
            .set(
                "memory_load_pct",
                f64::from(self.last_memory_pressure.memory_load_pct),
            )
            .set(
                "avail_phys_mb",
                (self.last_memory_pressure.avail_phys_bytes / (1024 * 1024)) as f64,
            )
            .set(
                "avail_commit_mb",
                (self.last_memory_pressure.avail_commit_bytes / (1024 * 1024)) as f64,
            )
            .set("query_ok", self.memory_query_ok)
            .set("transitions", self.memory_transitions as f64)
            .set("auto_resume_pending", self.resource_restore);
        value.set("resource_state", resources);
        let mut mask = self.policy.gates;
        let mut eligible = false;
        let mut rows = Json::array();
        let mut position_reason = String::new();
        let mut hosts = 0u32;
        for index in 0..self.targets.len() {
            let target = &self.targets[index];
            let gates = target.media.admission.read(true, None).effective(now_us());
            mask |= gates;
            eligible |= target.dynamic && gates == 0;
            let mut row = Json::object();
            row.set("id", target.media.identity.id as f64)
                .set("incarnation", target.media.identity.incarnation as f64)
                .set("monitor", target.mapping.monitor.clone())
                .set("adapter", target.mapping.adapter.to_string())
                .set("topology_generation", target.topology_id as f64)
                .set("host_generation", target.media.generations.host as f64)
                .set(
                    "device_generation",
                    target.media.generations.graphics as f64,
                )
                .set("dynamic", target.dynamic)
                .set("poster_verified", target.poster_verified)
                .set("gates", f64::from(gates))
                .set("coverage", target.coalescer.state.name())
                .set("policy_released", target.released)
                .set("primary", target.mapping.primary)
                .set("target", target.mapping.monitor.clone())
                .set("stable_identity", target.mapping.stable_identity.clone())
                .set(
                    "power_reduced",
                    self.conserving() && target.assignment.settings.behavior.power == "reduce",
                )
                .set(
                    "effective_rate_milli",
                    f64::from(target.assignment.settings.effective_rate(self.conserving())),
                )
                .set("assignment", target.assignment.json())
                .set("ready", target.ready)
                .set(
                    "presenting",
                    target.dynamic
                        && target.ready
                        && target.mapping.bounds.right > target.mapping.bounds.left
                        && !target.host.window().0.is_null()
                        && unsafe { IsWindowVisible(target.host.window()) }.as_bool()
                        && target.media.presentation_recent(now_us()),
                )
                .set(
                    "last_useful_present_us",
                    target.media.last_useful_present_us() as f64,
                )
                .set("presentation_blocked", target.media.presentation_blocked())
                .set("waiting_desktop", false)
                .set(
                    "width",
                    f64::from(target.mapping.bounds.right - target.mapping.bounds.left),
                )
                .set(
                    "height",
                    f64::from(target.mapping.bounds.bottom - target.mapping.bounds.top),
                )
                .set("left", f64::from(target.mapping.bounds.left))
                .set("top", f64::from(target.mapping.bounds.top))
                .set(
                    "certificate_positive",
                    target.certificate.positive && now_us() < target.certificate.expires_at,
                )
                .set("certificate_serial", target.certificate.serial as f64)
                .set(
                    "expires_at_us",
                    if target.certificate.positive {
                        Json::Number(target.certificate.expires_at as f64)
                    } else {
                        Json::Null
                    },
                )
                .set(
                    "media_lease_misses",
                    target.media.admission.snapshot().misses as f64,
                )
                .set("ack_current", target.media.admission.current_ack(None));
            hosts += u32::from(
                !target.host.window().0.is_null()
                    && unsafe { IsWindow(Some(target.host.window())) }.as_bool(),
            );
            let mut why = BlockerInput {
                gates,
                dynamic: target.dynamic,
                waiting_desktop: false,
                unresolved_display: false,
                unsupported_display: !target.mapping.supported,
                poster_verified: target.poster_verified,
                failure: String::new(),
                wallpaper_position: String::new(),
            };
            if let Some(media) = &self.media {
                why.failure = media.output_error(target.media.identity);
            }
            if why.failure.is_empty() && !target.poster_error.is_empty() {
                why.failure = target.poster_error.clone();
            }
            if !target.dynamic {
                let mut reason = String::new();
                if !wallpaper::targeted_poster_allowed(&mut reason) {
                    why.wallpaper_position = reason.clone();
                    if position_reason.is_empty() {
                        position_reason = reason;
                    }
                }
                row.set(
                    "fallback_reason",
                    if (self.global_mask() & policy::RESOURCE_PRESSURE) != 0 {
                        "low memory".to_string()
                    } else if !why.failure.is_empty() {
                        why.failure.clone()
                    } else if !target.mapping.supported {
                        "unsupported display".to_string()
                    } else if !target.poster_error.is_empty() {
                        target.poster_error.clone()
                    } else {
                        String::new()
                    },
                );
            } else {
                row.set("fallback_reason", "");
            }
            let blocker = playback_blocker(&why);
            row.set("blocker", blocker.code)
                .set("blocker_text", blocker.text);
            if !why.wallpaper_position.is_empty() {
                row.set("wallpaper_position_blocked", why.wallpaper_position);
            }
            rows.push(row);
        }
        value.set("outputs", rows);
        {
            let mut why = BlockerInput {
                gates: mask,
                dynamic: eligible,
                waiting_desktop: false,
                unresolved_display: false,
                unsupported_display: false,
                poster_verified: true,
                failure: self.error.clone(),
                wallpaper_position: position_reason,
            };
            if !eligible {
                why.dynamic = false;
                if self.policy.has(policy::RESOURCE_PRESSURE) {
                    why.gates |= policy::RESOURCE_PRESSURE;
                }
                if self.hibernated && self.error.is_empty() {
                    why.gates |= if self.policy.has(FULLSCREEN) {
                        FULLSCREEN
                    } else {
                        DESKTOP_COVERED
                    };
                }
            }
            let blocker = playback_blocker(&why);
            if !eligible && !(self.state == "desktop-tools" && self.error.is_empty()) {
                value
                    .set("blocker", blocker.code)
                    .set("blocker_text", blocker.text);
            }
        }
        let unresolved_json = {
            let mut arr = Json::array();
            for item in &self.unresolved_outputs {
                arr.push(Json::String(item.clone()));
            }
            arr
        };
        let audio_muted = self
            .media
            .as_ref()
            .map(|m| m.audio_muted_effective())
            .unwrap_or(self.config.settings.audio.muted);
        let agg_cover = if self.targets.is_empty()
            || self
                .targets
                .iter()
                .any(|t| t.dynamic && t.coalescer.state == CoverageState::Visible)
        {
            "VISIBLE"
        } else if self
            .targets
            .iter()
            .any(|t| t.dynamic && t.coalescer.state == CoverageState::Partial)
        {
            "PARTIAL"
        } else if self
            .targets
            .iter()
            .all(|t| !t.dynamic || t.coalescer.state == CoverageState::Covered)
        {
            "COVERED"
        } else {
            "UNKNOWN"
        };
        value
            .set("gates", f64::from(mask))
            .set("eligible", eligible)
            .set("own_host_count", f64::from(hosts))
            .set("retiring_host_count", 0)
            .set(
                "host_backend",
                if hosts > 0 {
                    match self.topology.backend {
                        litewall_core::host::HostBackend::RaisedProgman => "raised-progman",
                        litewall_core::host::HostBackend::ClassicWorkerW => "classic-workerw",
                        litewall_core::host::HostBackend::Unsupported => "static",
                    }
                } else {
                    "static"
                },
            )
            .set("error", self.error.clone())
            .set("last_recovery_reason", self.recovery_reason.clone())
            .set("recovery_count", self.recovery_count as f64)
            .set("monitor_mode", self.config.monitor_mode.clone())
            .set("fps_cap", f64::from(self.config.settings.fps_cap))
            .set("audio_muted", audio_muted)
            .set("audio_volume", f64::from(self.config.settings.audio.volume))
            .set("hotkeys_registered", self.hotkeys.active_count() as f64)
            .set("hotkeys", self.hotkeys.json())
            .set("foreground_app", self.foreground_app.clone())
            .set("paused_by_app_rule", self.paused_by_app_rule)
            .set("auto_switch_active_slot", self.auto_switch_slot.clone())
            .set("shipping_single_monitor_guard", false)
            .set("guarded_multimonitor_beta", true)
            .set("output_limit", 8)
            .set("unresolved_outputs", unresolved_json)
            .set("restoring", false);
        let mut cover = Json::object();
        cover
            .set("state", agg_cover)
            .set("reason", "")
            .set("desktop_covered_bit", 512)
            .set("enabled", !self.targets.is_empty())
            .set("hooks_ok", true)
            .set(
                "dirty",
                self.targets.iter().any(|target| target.coalescer.dirty),
            )
            .set("pending_work", 0)
            .set("recurring_timer", false)
            .set("renewal_lead_us", RENEWAL_LEAD_US as f64)
            .set("provisional_age_us", CERTIFICATE_AGE_US as f64)
            .set(
                "scope",
                "aggregate counters; proof and masks are per output",
            );
        value.set("coverage", cover);
        let video = match &self.media {
            Some(media) => media.snapshot(diagnostics),
            None => {
                let mut v = self.last_video.clone();
                if self.hibernated && v.is_object() {
                    let mut mem = Json::object();
                    mem.set("local_bytes", 0.0).set("nonlocal_bytes", 0.0);
                    v.set("gpu_memory", mem);
                }
                v
            }
        };
        let decoder_count = if self.media.is_some() {
            video.num_field("producer_count").unwrap_or(1.0)
        } else {
            0.0
        };
        let mut totals = Json::object();
        for key in [
            "frame_demand",
            "presents",
            "decoded_samples",
            "dropped_stale",
            "late_frames",
            "decode_requests",
            "loops",
        ] {
            let completed = self.completed_counters.num_field(key).unwrap_or(0.0);
            let current = video
                .get("counters")
                .and_then(|counters| counters.num_field(key))
                .unwrap_or(0.0);
            totals.set(key, completed + current);
        }
        value
            .set("video", video)
            .set("decoder_count", decoder_count)
            .set("lifetime_counters", totals);
        let memory = litewall_win::process::sample_current();
        if let Some(memory) = memory {
            value
                .set(
                    "gdi_objects",
                    f64::from(memory.gdi_objects),
                )
                .set(
                    "user_objects",
                    f64::from(memory.user_objects),
                )
                .set(
                    "handle_count",
                    f64::from(memory.handle_count),
                )
                .set(
                    "process_memory",
                    litewall_win::process::process_sample_json(&memory),
                );
        } else {
            value.set("process_memory", Json::Null);
        }
        let qos_json = self.qos.json();
        if let Some(t) = qos_json.num_field("transitions") {
            value.set("qos_transitions", t);
        }
        let mut attribution = Json::object();
        if self.media.is_some() {
            if let Some(video) = value.get("video") {
                for key in [
                    "gpu_memory",
                    "retained_distinct_frames",
                    "surface_budget",
                    "producer_count",
                    "adapter_domain_count",
                    "format",
                ] {
                    if let Some(item) = video.get(key) {
                        attribution.set(key, item.clone());
                    }
                }
            }
        }
        let mut swapchain_bytes = 0u64;
        let mut display_count = 0u32;
        for target in &self.targets {
            if !target.dynamic {
                continue;
            }
            let width =
                u64::from((target.mapping.bounds.right - target.mapping.bounds.left) as u32);
            let height =
                u64::from((target.mapping.bounds.bottom - target.mapping.bounds.top) as u32);
            if width != 0 && height != 0 {
                display_count += 1;
                swapchain_bytes += width * height * 4 * 2;
            }
        }
        attribution
            .set("process_counters", "see process_memory")
            .set("swapchain_buffers", 2)
            .set("swapchain_estimate_bytes", swapchain_bytes as f64)
            .set("display_count", f64::from(display_count))
            .set(
                "notes",
                "Runtime process only; the UI is separate. Integrated-GPU decoder surfaces are system memory and can appear in private working set; discrete-GPU surfaces live in VRAM. Swapchain bytes are arithmetic.",
            );
        value.set("memory_attribution", attribution);
        value.set(
            "limitations",
            "guarded beta: detected raised Progman or classic WorkerW, at most two unambiguous SDR outputs, <=4K pixel budget each, independent saved assignments; no cross-adapter surface sharing; physical multi-monitor qualification remains a release gate",
        );
        value.set("hibernated", self.hibernated);
        value.set("hibernated_count", self.hibernated_count as f64);
        value.set("notifications_sent", f64::from(self.notifications_sent));
        value.set("taskbar", self.taskbar.status_json());
        value.set("taskbar_hud", self.taskbar_hud.status_json());
        value.set("top_bar", self.top_bar.status_json());
        value.set("cursor", self.cursor.status_json());
        let mut ls_json = self.lock_screen.status_json();
        let svc_st = litewall_win::lock_service::query_service_status_cached();
        ls_json
            .set("native_service_installed", svc_st.installed)
            .set("native_service_running", svc_st.running)
            .set("native_service_auto_start", svc_st.auto_start)
            .set("native_crash_guard_tripped", svc_st.crash_guard_tripped)
            .set("native_last_inject_blocked", svc_st.last_inject_blocked)
            .set("native_pending_starts", f64::from(svc_st.pending_starts as u32));
        value.set("lock_screen", ls_json);
        value.set("widgets", self.widgets.status_json());
        value.set("start_menu", self.start_menu.status_json());
        value.set("shell_panels", self.shell_panels.status_json());
        value.set("explorer", self.explorer.status_json());
        value.set("radial", self.radial.status_json());
        let mut adaptive = Json::object();
        adaptive
            .set("tier", self.adaptive_tier.as_str())
            .set("tier_verified", self.adaptive_tier_verified)
            .set(
                "mode",
                AdaptiveMode::parse(&self.config.settings.behavior.adaptive_mode).as_str(),
            )
            .set(
                "governor_level",
                f64::from(self.adaptive_governor.level()),
            )
            .set("last_cpu_pct", f64::from(self.adaptive_governor.last_cpu_pct()))
            .set(
                "render_scale_pct",
                f64::from(self.adaptive_profile.render_scale_pct),
            )
            .set(
                "max_swapchain_width",
                f64::from(self.adaptive_profile.max_swapchain_size.0),
            )
            .set(
                "max_swapchain_height",
                f64::from(self.adaptive_profile.max_swapchain_size.1),
            )
            .set(
                "adaptive_fps_cap",
                f64::from(self.adaptive_profile.adaptive_fps_cap),
            )
            .set("allow_crossfade", self.adaptive_profile.allow_crossfade)
            .set(
                "partial_occlusion_pct",
                f64::from(self.adaptive_profile.partial_occlusion_pct),
            )
            .set(
                "hud_min_refresh_ms",
                f64::from(self.adaptive_profile.hud_min_refresh_ms),
            )
            .set("media_eco_qos", self.adaptive_profile.media_eco_qos);
        value.set("adaptive", adaptive);
        if self.state == "video" && startup_trace().presented() {
            if let Some(startup) = value.get_mut("startup") {
                if let Some(object) = startup.as_object_mut() {
                    object.insert("phase".into(), Json::String("Playing".into()));
                }
            }
        }
        value
    }

    pub fn run(&mut self, pipe: &mut PipeServer) -> Result<i32> {
        while !self.shutdown || pipe.writing() {
            let mut message = MSG::default();
            let mut count = 0;
            while count < 64
                && unsafe {
                    PeekMessageW(
                        &mut message,
                        None,
                        0,
                        0,
                        windows::Win32::UI::WindowsAndMessaging::PM_REMOVE,
                    )
                }
                .as_bool()
            {
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                count += 1;
            }
            self.drain_inbox();
            if self.radial.service() {
                let _ = self.open_ui();
            }
            if self.taskbar_dirty
                || self.taskbar_dirty_at.is_some_and(|at| Instant::now() >= at)
            {
                self.taskbar_dirty_at = None;
                self.sync_taskbar();
            }
            if self.start_menu_dirty {
                self.sync_start_menu();
            }
            if self.shell_panels_dirty {
                self.sync_shell_panels();
            }
            if self.explorer_dirty {
                self.sync_explorer();
            }
            self.tray.poll_async_attach();
            if self
                .deferred_tools_due
                .is_some_and(|at| Instant::now() >= at)
            {
                self.deferred_tools_due = None;
                self.load_remaining_desktop_tools();
            }
            if self
                .deferred_tint_due
                .is_some_and(|at| Instant::now() >= at)
            {
                self.deferred_tint_due = None;
                self.sync_adaptive_wallpaper_tint();
                self.schedule_neighbor_preload();
            }
            if !self.lock_screen.is_active()
                && (self.radial_vis_dirty
                    || self
                        .radial_vis_dirty_at
                        .is_some_and(|at| Instant::now() >= at))
            {
                self.sync_radial_visibility();
            }
            if self.taskbar_hud_settings.enabled && self.taskbar_settings.enabled {
                let metrics_seq = self.taskbar.live_metrics_seq();
                if metrics_seq != self.last_taskbar_metrics_seq {
                    self.last_taskbar_metrics_seq = metrics_seq;
                    self.taskbar_hud_dirty = true;
                }
                let now = Instant::now();
                if let Some(until) = self.smooth_hud_settle_until {
                    if now >= until {
                        self.smooth_hud_settle_until = None;
                        self.smooth_hud_next_poll = None;
                        self.taskbar_hud_dirty = true;
                    } else if self.smooth_hud_next_poll.is_none_or(|at| now >= at) {
                        self.taskbar_hud_dirty = true;
                        self.smooth_hud_next_poll = Some(now + Duration::from_millis(16));
                    }
                }
            }
            let session_blocked = self.policy.has(SUSPENDING | LOCKED | policy::DISPLAY_OFF);
            let overlay_blocked = session_blocked || self.lock_screen.is_active();
            let effective_hud = self.effective_hud_settings();
            if !overlay_blocked {
                let hud_due = self
                    .taskbar_hud
                    .next_deadline(&effective_hud, session_blocked)
                    .is_some_and(|at| Instant::now() >= at);
                if hud_due {
                    self.sync_taskbar_hud(true);
                } else if self.taskbar_hud_dirty {
                    self.sync_taskbar_hud(false);
                }
                let widgets_due = self
                    .widgets
                    .next_deadline(&self.widgets_settings, session_blocked)
                    .is_some_and(|at| Instant::now() >= at);
                if widgets_due || self.widgets_dirty {
                    self.sync_widgets(false);
                }
                self.sync_adaptive_wallpaper_tint();
                if self.cursor_settings.enabled {
                    self.cursor.tick();
                }
            }
            if self.top_bar_settings.enabled && !overlay_blocked {
                let playing = self.config.active && !self.policy.has(PAUSED);
                self.top_bar.set_wallpaper_playing(playing);
                let hud_fresh = self.taskbar_hud_settings.enabled
                    && self
                        .taskbar_hud
                        .last_sample_age()
                        .is_some_and(|age| age <= Duration::from_millis(1600))
                    && self.taskbar_hud.last_sample().ram_total_bytes > 0;
                if hud_fresh {
                    self.island_telemetry = self.taskbar_hud.last_sample();
                    self.island_telemetry_at = Some(Instant::now());
                    self.island_telemetry_primed = true;
                } else if self.top_bar.needs_live_telemetry() || !self.island_telemetry_primed {
                    let interval = if !self.island_telemetry_primed
                        && self.island_telemetry_at.is_some()
                    {
                        Duration::from_millis(250)
                    } else {
                        Duration::from_millis(1000)
                    };
                    if self
                        .island_telemetry_at
                        .is_none_or(|t| t.elapsed() >= interval)
                    {
                        if self.island_telemetry_at.is_some() {
                            self.island_telemetry_primed = true;
                        }
                        let want_gpu = self.top_bar.needs_live_telemetry();
                        self.island_telemetry =
                            self.telemetry.sample_mask(true, false, true, want_gpu, false, want_gpu, false);
                        self.island_telemetry_at = Some(Instant::now());
                    }
                }
                self.top_bar.set_telemetry(&self.island_telemetry);
                if self.top_bar_settings.hide_in_fullscreen {
                    let fs_iv = Duration::from_millis(if self.foreground_is_desktop() {
                        2000
                    } else {
                        400
                    });
                    let due_fs = self.visibility_dirty
                        || self
                            .top_bar_fs_checked
                            .is_none_or(|t| t.elapsed() >= fs_iv);
                    if due_fs {
                        let own_pid =
                            unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
                        let mut mons = self.top_bar.monitor_handles();
                        if mons.is_empty() {
                            mons = litewall_win::taskbar::enum_taskbars(true)
                                .into_iter()
                                .map(|bar| bar.monitor.0 as isize)
                                .collect();
                        }
                        self.top_bar_fs_mons = mons
                            .into_iter()
                            .filter(|&m| {
                                let hmon = windows::Win32::Graphics::Gdi::HMONITOR(
                                    m as *mut core::ffi::c_void,
                                );
                                litewall_win::taskbar::monitor_has_fullscreen(
                                    HWND::default(),
                                    hmon,
                                    own_pid,
                                )
                            })
                            .collect();
                        self.top_bar_fs_checked = Some(Instant::now());
                    }
                } else if !self.top_bar_fs_mons.is_empty() {
                    self.top_bar_fs_mons.clear();
                    self.top_bar_fs_checked = None;
                }
                if !self.top_bar_settings.hide_apps.is_empty()
                    || !self.top_bar_settings.reposition_apps.is_empty()
                {
                    let due_fg = self.visibility_dirty
                        || self
                            .top_bar_fg_checked
                            .is_none_or(|t| t.elapsed() >= Duration::from_millis(1500));
                    if due_fg {
                        let fg = unsafe { GetForegroundWindow() };
                        let fg_raw = fg.0 as isize;
                        if fg_raw != self.top_bar_fg_hwnd {
                            self.top_bar_fg_hwnd = fg_raw;
                            self.top_bar_fg_exe =
                                foreground_process_name(fg).unwrap_or_default();
                        }
                        self.top_bar_fg_checked = Some(Instant::now());
                    }
                    self.top_bar.set_foreground_app(Some(&self.top_bar_fg_exe));
                } else {
                    self.top_bar.set_foreground_app(None);
                }
                let bar_actions = self.top_bar.tick(&self.top_bar_fs_mons);
                for act in bar_actions {
                    match act {
                        TopBarAction::TogglePlayback => {
                            let mut cmd = Command::default();
                            cmd.verb = if self.policy.has(PAUSED) {
                                "resume".into()
                            } else {
                                "pause".into()
                            };
                            let _ = self.execute_inner(cmd, None);
                        }
                        TopBarAction::NextWallpaper => {
                            let mut cmd = Command::default();
                            cmd.verb = "next".into();
                            if self.execute_inner(cmd, None).is_ok() {
                                self.top_bar.push_notification("Wallpaper", "Switched to next");
                            } else {
                                self.top_bar.send_media_next();
                            }
                        }
                        TopBarAction::ActivateLockScreen => {
                            self.activate_lock_screen(false);
                        }
                        TopBarAction::OpenStudio => {
                            let _ = self.open_ui();
                        }
                        TopBarAction::SettingsChanged(updated) => {
                            self.top_bar_settings = *updated;
                            self.sync_hotkeys();
                            self.persist_status_throttled();
                        }
                    }
                }
            }
            self.reconcile_transient();
            self.check_terminate_gates();
            if self.needs_rebuild && self.rebuild_at.is_some_and(|at| Instant::now() >= at) {
                self.qos.set(QosMode::Deadline);
                self.needs_rebuild = false;
                self.rebuild_at = None;
                if let Err(error) = self.start_domain() {
                    let reason = capability_message(&error);
                    if Self::is_resource_pressure_reason(&reason) {
                        self.enter_resource_fallback(&reason);
                    } else if is_gpu_driver_crash_reason(&reason) {
                        self.handle_gpu_driver_crash(&reason);
                    } else {
                        self.fallback_internal(&reason);
                        let _ = self.schedule_auto_recovery("Automatic rebuild recovery", &reason);
                    }
                }
            }
            if self.visibility_dirty
                || self
                    .visibility_dirty_at
                    .is_some_and(|at| Instant::now() >= at)
            {
                self.visibility_dirty = false;
                self.visibility_dirty_at = None;
                self.publish_policy(false);
            }
            if self.gate_dirty {
                self.gate_dirty = false;
                self.publish_policy(false);
            }
            self.service_coverage();
            self.flush_pending_poster_sync(false);
            self.service_hibernation();
            self.sync_verbose_hooks();
            self.service_rotations();
            self.service_auto_switch(AutoSwitchTrigger::Periodic);
            self.service_update_check();
            self.service_adaptive_governor();
            self.service_gpu_guard();
            if self
                .run_deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
                && !self.shutdown
            {
                let mut stop = Command::default();
                stop.verb = "stop".into();
                let _ = self.execute_inner(stop, None);
            }
            if self.shutdown && !pipe.writing() {
                break;
            }
            let mut waits = [HANDLE::default(); 3];
            let mut wait_count = 0usize;
            waits[wait_count] = pipe.event();
            wait_count += 1;
            let shell_index = if let Some(shell) = &self.shell_process {
                let idx = wait_count;
                waits[wait_count] = shell.get();
                wait_count += 1;
                Some(idx)
            } else {
                None
            };
            let memory_char = if self.kernel_memory_low || self.memory_low_active {
                self.memory_high.as_ref()
            } else {
                self.memory_low.as_ref()
            };
            let memory_index = if self.memory_query_ok {
                if let Some(memory_char) = memory_char {
                    let idx = wait_count;
                    waits[wait_count] = memory_char.get();
                    wait_count += 1;
                    Some(idx)
                } else {
                    None
                }
            } else {
                None
            };
            let mut deadline: Option<Instant> = None;
            if let Some(run) = self.run_deadline {
                deadline = Some(deadline.map_or(run, |value| value.min(run)));
            }
            if self
                .post_boot_z_verify_at
                .is_some_and(|at| Instant::now() >= at)
            {
                self.post_boot_z_verify_at = None;
                self.ensure_hosts_attached();
            }
            if let Some(z_at) = self.post_boot_z_verify_at {
                deadline = Some(deadline.map_or(z_at, |value| value.min(z_at)));
            }
            if let Some(tools_at) = self.deferred_tools_due {
                deadline = Some(deadline.map_or(tools_at, |value| value.min(tools_at)));
            }
            if let Some(tint_at) = self.deferred_tint_due {
                deadline = Some(deadline.map_or(tint_at, |value| value.min(tint_at)));
            }
            if let Some(hib_at) = self.hibernate_due_at {
                deadline = Some(deadline.map_or(hib_at, |value| value.min(hib_at)));
            }
            if let Some((poster_at, _)) = self.pending_poster_sync.as_ref() {
                deadline = Some(deadline.map_or(*poster_at, |value| value.min(*poster_at)));
            }
            if let Some(pipe_deadline) = pipe.deadline() {
                deadline = Some(deadline.map_or(pipe_deadline, |value| value.min(pipe_deadline)));
            }
            if let Some(rotation) = self.rotation_deadline() {
                deadline = Some(deadline.map_or(rotation, |value| value.min(rotation)));
            }
            if let Some(auto_switch) = self.auto_switch_deadline() {
                deadline = Some(deadline.map_or(auto_switch, |value| value.min(auto_switch)));
            }
            if let Some(rebuild) = self.rebuild_at {
                deadline = Some(deadline.map_or(rebuild, |value| value.min(rebuild)));
            }
            if let Some(retry_at) = self.resource_retry_at {
                deadline = Some(deadline.map_or(retry_at, |value| value.min(retry_at)));
            }
            if let Some(soft_at) = self.soft_memory_recheck_at {
                deadline = Some(deadline.map_or(soft_at, |value| value.min(soft_at)));
            }
            if let Some(radial_due) = self.radial.next_frame_deadline() {
                deadline = Some(deadline.map_or(radial_due, |value| value.min(radial_due)));
            }
            if let Some(vis_at) = self.visibility_dirty_at {
                deadline = Some(deadline.map_or(vis_at, |value| value.min(vis_at)));
            }
            if let Some(rad_at) = self.radial_vis_dirty_at {
                deadline = Some(deadline.map_or(rad_at, |value| value.min(rad_at)));
            }
            if self.radial_settings.enabled && self.radial.is_suppressed_by_fullscreen() {
                let fs_poll = self
                    .radial_last_vis_eval
                    .unwrap_or_else(Instant::now)
                    + Duration::from_millis(250);
                if Instant::now() >= fs_poll {
                    self.radial_vis_dirty = true;
                } else {
                    deadline = Some(deadline.map_or(fs_poll, |value| value.min(fs_poll)));
                }
            }
            if self.radial_vis_dirty {
                deadline = Some(Instant::now());
            }
            let tap_fast_ms = if self.boot_boost_until.is_some() {
                20
            } else {
                50
            };
            let session_blocked = self.policy.has(SUSPENDING | LOCKED | policy::DISPLAY_OFF);
            if self.taskbar_settings.enabled {
                let circuit_paused = self.taskbar_recreate_times.len() >= 2
                    && self.taskbar_dirty_at.is_some_and(|at| Instant::now() < at);
                if let Some(tb_at) = self.taskbar_dirty_at {
                    deadline = Some(deadline.map_or(tb_at, |value| value.min(tb_at)));
                }
                let sig = self.taskbar.status_signature();
                let tap = sig.1;
                let fills = sig.2;
                if !circuit_paused && sig != self.taskbar_status_sig {
                    self.taskbar_dirty = true;
                } else if !circuit_paused
                    && (tap == TapStatus::Pending
                        || (tap == TapStatus::Attached
                            && fills == 0
                            && self.taskbar_recheck_until.is_some_and(|d| Instant::now() < d)))
                {
                    let effective_tap_poll_ms = if !self.taskbar.has_explorer_shell() {
                        3_000
                    } else {
                        tap_fast_ms
                    };
                    let tap_poll = self
                        .taskbar_last_eval
                        .unwrap_or_else(Instant::now)
                        + Duration::from_millis(effective_tap_poll_ms);
                    if Instant::now() >= tap_poll {
                        self.taskbar_dirty = true;
                    } else {
                        deadline = Some(deadline.map_or(tap_poll, |value| value.min(tap_poll)));
                    }
                } else if !circuit_paused
                    && !session_blocked
                    && litewall_win::session::windows_build() >= 22000
                {
                    let (needs_poll, fast_autohide) = self.taskbar.needs_recovery_poll();
                    if needs_poll {
                        let iv = if fast_autohide {
                            Duration::from_millis(400)
                        } else {
                            Duration::from_secs(10)
                        };
                        let poll_at = self.taskbar_last_eval.unwrap_or_else(Instant::now) + iv;
                        if Instant::now() >= poll_at {
                            self.taskbar_dirty = true;
                        } else {
                            deadline = Some(deadline.map_or(poll_at, |value| value.min(poll_at)));
                        }
                    }
                } else if !circuit_paused
                    && !session_blocked
                    && !self.policy.has(FULLSCREEN)
                    && litewall_win::session::windows_build() < 22000
                {
                    // Explorer on Windows 10 periodically resets taskbar composition on hover/flyouts.
                    let win10_keepalive = self
                        .taskbar_last_eval
                        .unwrap_or_else(Instant::now)
                        + Duration::from_millis(250);
                    if Instant::now() >= win10_keepalive {
                        self.taskbar_dirty = true;
                    } else {
                        deadline =
                            Some(deadline.map_or(win10_keepalive, |value| value.min(win10_keepalive)));
                    }
                }
                if self.taskbar_dirty {
                    deadline = Some(Instant::now());
                }
            }
            if self.start_menu_settings.enabled {
                let sm_poll_ms = if self.boot_boost_until.is_some() {
                    20
                } else {
                    80
                };
                let sig = self.start_menu.status_signature();
                let tap = sig.1;
                let surfaces = sig.2;
                if sig != self.start_menu_status_sig {
                    self.start_menu_dirty = true;
                } else if tap == TapStatus::Pending
                    || (tap == TapStatus::Attached
                        && surfaces == 0
                        && self.start_menu_recheck_until.is_some_and(|d| Instant::now() < d))
                {
                    let effective_sm_poll_ms = if !self.start_menu.has_live_host() {
                        3_000
                    } else {
                        sm_poll_ms
                    };
                    let tap_poll = self
                        .start_menu_last_eval
                        .unwrap_or_else(Instant::now)
                        + Duration::from_millis(effective_sm_poll_ms);
                    if Instant::now() >= tap_poll {
                        self.start_menu_dirty = true;
                    } else {
                        deadline = Some(deadline.map_or(tap_poll, |value| value.min(tap_poll)));
                    }
                } else if self.start_menu.needs_wakeup_poll() {
                    let wake_ms = if self.start_menu.has_dormant_host() {
                        350
                    } else {
                        10_000
                    };
                    let tap_poll = self
                        .start_menu_last_eval
                        .unwrap_or_else(Instant::now)
                        + Duration::from_millis(wake_ms);
                    if Instant::now() >= tap_poll {
                        self.start_menu_dirty = true;
                    } else {
                        deadline = Some(deadline.map_or(tap_poll, |value| value.min(tap_poll)));
                    }
                }
                if self.start_menu.tick_watchdog(self.visibility_dirty) {
                    self.start_menu_dirty = true;
                }
                if self.start_menu_dirty {
                    deadline = Some(Instant::now());
                } else if let Some(wd_due) = self.start_menu.next_deadline() {
                    deadline = Some(deadline.map_or(wd_due, |value| value.min(wd_due)));
                }
            }
            if !self.explorer_settings.custom_glass_apps.is_empty() {
                if let Some(glass_due) = self.explorer.tick_custom_glass_throttled(
                    &self.explorer_settings.custom_glass_apps,
                    self.visibility_dirty,
                ) {
                    deadline = Some(deadline.map_or(glass_due, |value| value.min(glass_due)));
                }
            }
            if self.shell_panels_settings.enabled {
                let sp_sig = self.shell_panels.status_signature();
                let terminal = |st: TapStatus| {
                    matches!(
                        st,
                        TapStatus::PolicyBlocked | TapStatus::DllMissing | TapStatus::NotNeeded
                    )
                };
                if !terminal(sp_sig.1) || !terminal(sp_sig.2) {
                    let wait_ms = if self.boot_boost_until.is_some() {
                        80
                    } else if sp_sig.1 == TapStatus::Pending
                        && self.shell_panels.has_dormant_host()
                        && sp_sig.2 != TapStatus::Pending
                    {
                        3000
                    } else if sp_sig.1 == TapStatus::Pending || sp_sig.2 == TapStatus::Pending {
                        350
                    } else {
                        8000
                    };
                    let poll = self
                        .shell_panels_last_eval
                        .unwrap_or_else(Instant::now)
                        + Duration::from_millis(wait_ms);
                    if Instant::now() >= poll {
                        self.shell_panels_dirty = true;
                    } else {
                        deadline = Some(deadline.map_or(poll, |v| v.min(poll)));
                    }
                }
                if self.shell_panels_dirty {
                    deadline = Some(Instant::now());
                }
            }
            if self.explorer_settings.enabled {
                let ex_sig = self.explorer.status_signature();
                let terminal = matches!(
                    ex_sig.1,
                    TapStatus::PolicyBlocked | TapStatus::DllMissing | TapStatus::NotNeeded
                );
                if !terminal {
                    let wait_ms = if self.boot_boost_until.is_some() {
                        80
                    } else if self.explorer.has_pending_attach() {
                        150
                    } else if ex_sig.1 == TapStatus::Disabled {
                        30_000
                    } else {
                        5_000
                    };
                    let poll = self
                        .explorer_last_eval
                        .unwrap_or_else(Instant::now)
                        + Duration::from_millis(wait_ms);
                    if Instant::now() >= poll {
                        if ex_sig.1 != TapStatus::Attached
                            || self.explorer.has_unattached_or_new_cabinets()
                            || self.explorer.has_pending_attach()
                        {
                            self.explorer_dirty = true;
                        } else {
                            self.explorer_last_eval = Some(Instant::now());
                        }
                    } else {
                        deadline = Some(deadline.map_or(poll, |v| v.min(poll)));
                    }
                }
                if self.explorer_dirty {
                    deadline = Some(Instant::now());
                }
            }
            if self.taskbar_hud_settings.enabled && self.taskbar_settings.enabled {
                let metrics_seq = self.taskbar.live_metrics_seq();
                if metrics_seq != self.last_taskbar_metrics_seq {
                    self.last_taskbar_metrics_seq = metrics_seq;
                    self.taskbar_hud_dirty = true;
                }
                if self.taskbar_hud_dirty {
                    deadline = Some(Instant::now());
                } else if let Some(at) = self.smooth_hud_next_poll {
                    deadline = Some(deadline.map_or(at, |v| v.min(at)));
                }
            }
            let session_blocked = self.policy.has(SUSPENDING | LOCKED | policy::DISPLAY_OFF);
            let lock_check_due = self.lock_screen.is_active()
                || self
                    .lock_screen
                    .next_deadline()
                    .is_some_and(|at| Instant::now() >= at);
            if lock_check_due {
                let need_idle_lock = self.lock_screen_settings.live_standby_enabled
                    && self.lock_screen_settings.idle_minutes > 0;
                let suppress_idle = if need_idle_lock {
                    session_blocked
                        || self.all_outputs_true_fullscreen
                        || self.user_busy_for_idle_lock()
                } else {
                    true
                };
                let outcome = self.lock_screen.tick(suppress_idle);
                if outcome.activate_idle {
                    self.activate_lock_screen(false);
                } else if outcome.dismiss {
                    self.dismiss_lock_screen_with_os(outcome.invoke_os_lock);
                }
            }
            let overlay_blocked = session_blocked || self.lock_screen.is_active();
            let effective_hud = self.effective_hud_settings();
            if let Some(hud_due) = self
                .taskbar_hud
                .next_deadline(&effective_hud, overlay_blocked)
            {
                deadline = Some(deadline.map_or(hud_due, |value| value.min(hud_due)));
            }
            if let Some(wgt_due) = self
                .widgets
                .next_deadline(&self.widgets_settings, overlay_blocked)
            {
                deadline = Some(deadline.map_or(wgt_due, |value| value.min(wgt_due)));
            }
            let web_deep_suspend = self.lock_screen.is_active()
                || self
                    .policy
                    .has(SUSPENDING | LOCKED | SAVER | policy::DISPLAY_OFF);
            let mut web_err: Option<String> = None;
            for target in &mut self.targets {
                if let Some(ref mut wv) = target.webview {
                    wv.poll_init();
                    if web_err.is_none() {
                        if let Some(err) = wv.init_error() {
                            web_err = Some(err);
                        }
                    }
                    let web_soft_pause = self.policy.has(PAUSED) || target.local_mask != 0;
                    let web_muted = target.assignment.settings.audio.muted
                        || web_soft_pause
                        || web_deep_suspend;
                    wv.set_muted(web_muted);
                    wv.set_deep_suspended(web_deep_suspend);
                    if !web_deep_suspend {
                        wv.set_playback_paused(web_soft_pause);
                    }
                }
            }
            if let Some(err) = web_err {
                if self.error != err {
                    self.error = err;
                    self.persist_status_throttled();
                    self.notify_ui();
                }
            }
            if overlay_blocked {
                self.top_bar.suspend_gpu_surfaces();
            } else {
                if let Some(tb_bar_due) = self.top_bar.next_deadline() {
                    deadline = Some(deadline.map_or(tb_bar_due, |value| value.min(tb_bar_due)));
                }
                let hud_fresh = self.taskbar_hud_settings.enabled
                    && self
                        .taskbar_hud
                        .last_sample_age()
                        .is_some_and(|age| age <= Duration::from_millis(1600))
                    && self.taskbar_hud.last_sample().ram_total_bytes > 0;
                if self.top_bar_settings.enabled
                    && !hud_fresh
                    && (self.top_bar.needs_live_telemetry() || !self.island_telemetry_primed)
                {
                    let iv = if !self.island_telemetry_primed && self.island_telemetry_at.is_some() {
                        Duration::from_millis(250)
                    } else {
                        Duration::from_millis(1000)
                    };
                    let telem_due = self
                        .island_telemetry_at
                        .map_or_else(Instant::now, |t| t + iv);
                    deadline = Some(deadline.map_or(telem_due, |value| value.min(telem_due)));
                }
                if self.top_bar_settings.enabled
                    && self.top_bar_settings.hide_in_fullscreen
                    && (!self.top_bar_fs_mons.is_empty() || !self.foreground_is_desktop())
                {
                    let fs_iv = Duration::from_millis(if self.foreground_is_desktop() {
                        2000
                    } else {
                        400
                    });
                    let fs_due = self
                        .top_bar_fs_checked
                        .map_or_else(Instant::now, |t| t + fs_iv);
                    deadline = Some(deadline.map_or(fs_due, |value| value.min(fs_due)));
                }
                if let Some(cur_due) = self.cursor.next_deadline() {
                    deadline = Some(deadline.map_or(cur_due, |value| value.min(cur_due)));
                }
            }
            if let Some(ls_due) = self.lock_screen.next_deadline() {
                deadline = Some(deadline.map_or(ls_due, |value| value.min(ls_due)));
            }
            for target in &self.targets {
                if target.dynamic {
                    if target.certificate.positive {
                        let due_us = target.certificate.expires_at - RENEWAL_LEAD_US;
                        let now = now_us();
                        let due = Instant::now()
                            + Duration::from_micros(due_us.saturating_sub(now).max(0) as u64);
                        deadline = Some(deadline.map_or(due, |value| value.min(due)));
                    }
                    if target.coalescer.dirty {
                        let due = Instant::now()
                            + Duration::from_micros(
                                target.coalescer.deadline.saturating_sub(now_us()).max(0) as u64,
                            );
                        deadline = Some(deadline.map_or(due, |value| value.min(due)));
                    }
                }
            }
            let session_due = self.session_gate.next_check_us();
            if session_due != i64::MAX {
                let due = Instant::now()
                    + Duration::from_micros(session_due.saturating_sub(now_us()).max(0) as u64);
                deadline = Some(deadline.map_or(due, |value| value.min(due)));
            }
            let resource_due = self.resource_gate.next_check_us();
            if resource_due != i64::MAX {
                let due = Instant::now()
                    + Duration::from_micros(resource_due.saturating_sub(now_us()).max(0) as u64);
                deadline = Some(deadline.map_or(due, |value| value.min(due)));
            }
            if let Some(boost_at) = self.boot_boost_until {
                deadline = Some(deadline.map_or(boost_at, |value| value.min(boost_at)));
            }
            if !self.tray.registered() {
                if self.tray_retry_at.is_some_and(|at| Instant::now() >= at) {
                    self.attach_tray();
                }
                if let Some(tray_at) = self.tray_retry_at {
                    deadline = Some(deadline.map_or(tray_at, |value| value.min(tray_at)));
                }
            }
            if self.governor_sampling_active() {
                let gov_due = self
                    .last_gov_sample_at
                    .map_or_else(Instant::now, |at| at + Duration::from_secs(4));
                deadline = Some(deadline.map_or(gov_due, |value| value.min(gov_due)));
            }
            let timeout = deadline
                .map(|deadline| {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    u32::try_from(remaining.as_millis().max(1)).unwrap_or(u32::MAX)
                })
                .unwrap_or(u32::MAX);
            // Controller stays on EcoQoS when settled, boosting temporarily only during active
            // rebuilds or early boot/startup initialization until taskbar + wallpaper are live.
            let taskbar_settled = !self.taskbar_settings.enabled
                || self.taskbar_status_sig.2 > 0
                || self.taskbar_recheck_until.is_none();
            let start_menu_settled = !self.start_menu_settings.enabled
                || self.start_menu_status_sig.1 != TapStatus::Pending
                || self.start_menu_recheck_until.is_none();
            let wallpaper_settled = !self.config.active
                || !matches!(self.config.kind.as_str(), "video" | "gif" | "image" | "web")
                || (!self.targets.is_empty()
                    && self
                        .targets
                        .iter()
                        .all(|t| !t.dynamic || t.ready || t.released));
            let boot_boost_active = if let Some(until) = self.boot_boost_until {
                if (taskbar_settled && start_menu_settled && wallpaper_settled)
                    || Instant::now() >= until
                {
                    self.boot_boost_until = None;
                    unsafe {
                        let _ = SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS);
                    }
                    if self.taskbar_hud_settings.enabled {
                        self.taskbar_hud_dirty = true;
                    }
                    if self.widgets_settings.any_active() {
                        self.widgets_dirty = true;
                    }
                    litewall_win::process::trim_working_set();
                    self.recompute_adaptive_profile(true);
                    false
                } else {
                    true
                }
            } else {
                false
            };
            let ui_animating = self.top_bar.is_interactive_animating() || self.radial.is_open();
            let deep_idle = self.hibernated
                || self.policy.has(PAUSED | SUSPENDING | LOCKED | policy::DISPLAY_OFF)
                || self.state == "desktop-tools";
            if !deep_idle {
                self.idle_trimmed = false;
            } else if should_run_idle_trim(
                deep_idle,
                ui_animating,
                self.idle_trimmed,
                self.last_idle_trim.map(|t| t.elapsed().as_secs()),
            ) {
                self.idle_trimmed = true;
                self.last_idle_trim = Some(Instant::now());
                if let Some(media) = &self.media {
                    media.trim_memory();
                }
                self.top_bar.trim_gpu();
                if litewall_win::d2d_shared::is_target_idle_for(Duration::from_secs(10)) {
                    self.release_all_d2d_targets();
                }
                litewall_win::process::trim_working_set();
            }
            let now_qos = Instant::now();
            if self.needs_rebuild || boot_boost_active || ui_animating {
                self.qos_deadline_until = Some(now_qos + Duration::from_millis(500));
            }
            let want_deadline = self.needs_rebuild
                || boot_boost_active
                || ui_animating
                || self.qos_deadline_until.is_some_and(|u| now_qos < u);
            if !want_deadline {
                self.qos_deadline_until = None;
            }
            self.qos.set(if want_deadline {
                QosMode::Deadline
            } else {
                QosMode::Eco
            });
            let result = unsafe {
                MsgWaitForMultipleObjectsEx(
                    Some(&waits[..wait_count]),
                    timeout,
                    QS_ALLINPUT,
                    windows::Win32::UI::WindowsAndMessaging::MWMO_INPUTAVAILABLE,
                )
            };
            let index = result.0 as usize;
            let base = WAIT_OBJECT_0.0 as usize;
            if index == base {
                if let Some(raw) = pipe.service() {
                    let response = match Command::parse(&raw) {
                        Ok(command) => {
                            let mut response = self.execute(command, None);
                            if response.bool_field("ok").is_none() {
                                response.set("ok", true);
                            }
                            response
                        }
                        Err(error) => {
                            let mut response = Json::object();
                            response.set("ok", false).set("error", error.to_string());
                            response
                        }
                    };
                    pipe.respond(&litewall_core::ipc::bounded_reply(response));
                }
            } else if Some(index) == shell_index.map(|value| base + value) {
                self.shell_process = None;
                self.invalidate_all_coverage();
                self.policy.set(INVALID_HOST, true);
                self.publish_policy(false);
                self.request_rebuild("Explorer/host invalidated");
            } else if Some(index) == memory_index.map(|value| base + value) {
                self.resource_snapshot(true);
            }
            pipe.expire();
        }
        self.stop_lock_media();
        self.stop_domain();
        if !self.disposed {
            self.disposed = true;
            self.taskbar_hud.restore();
            self.top_bar.restore();
            self.cursor.restore();
            self.lock_screen.dismiss(false);
            self.widgets.restore();
            self.taskbar.restore();
            self.start_menu.restore();
            self.shell_panels.restore();
            self.explorer.restore();
            self.radial.destroy();
        }
        self.state = "stopped".into();
        self.persist_status();
        Ok(0)
    }

    fn drain_inbox(&mut self) {
        let (msgs, events) = {
            let mut q = inbox().lock().unwrap();
            q.wake_posted = false;
            (
                q.msgs.drain(..).collect::<Vec<_>>(),
                q.events.drain(..).collect::<Vec<_>>(),
            )
        };
        for msg in msgs {
            self.handle_queued_msg(msg);
        }
        for ev in events {
            self.coverage_event(ev.event, HWND(ev.hwnd as *mut _), ev.object, ev.child);
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn recovery_backoff_ms(attempt: u32) -> u64 {
        (250u64 << attempt.min(3)).min(2_000)
    }

    fn display_topology_changed(&self) -> bool {
        let probe = inspect_topology(false);
        if probe.outputs.len() != self.topology.outputs.len() {
            return true;
        }
        for (a, b) in probe.outputs.iter().zip(self.topology.outputs.iter()) {
            if a.monitor != b.monitor || a.bounds != b.bounds || a.adapter != b.adapter {
                return true;
            }
        }
        false
    }

    fn handle_queued_msg(&mut self, msg: QueuedMsg) {
        match msg {
            QueuedMsg::TaskbarCreated => {
                if self.tray.registered() {
                    self.tray.recreate();
                } else {
                    self.attach_tray();
                }
                let now = Instant::now();
                let in_boot = self.boot_boost_until.is_some();
                if !in_boot {
                    self.taskbar_recreate_times.push_back(now);
                    while self
                        .taskbar_recreate_times
                        .front()
                        .is_some_and(|t| now.saturating_duration_since(*t) > Duration::from_secs(45))
                    {
                        self.taskbar_recreate_times.pop_front();
                    }
                }
                if self.taskbar_settings.enabled {
                    self.taskbar.reset_tap_retries();
                    self.taskbar.mark_force_reapply();
                    self.taskbar_recheck_until = Some(now + Duration::from_secs(15));
                    if !in_boot && self.taskbar_recreate_times.len() >= 3 {
                        if self.taskbar_settings.style != "clear" || self.taskbar_settings.floating {
                            self.taskbar_settings.style = "clear".into();
                            self.taskbar_settings.floating = false;
                            let _ = fileio::write_json(
                                &self.directory.join("taskbar.json"),
                                &self.taskbar_settings.json(),
                            );
                            self.error = "Recovered taskbar to Clear after Explorer restarts.".into();
                        } else {
                            self.taskbar_settings.enabled = false;
                            self.taskbar.restore_live();
                            self.error =
                                "Paused taskbar customization after repeated Explorer restarts."
                                    .into();
                        }
                        self.persist_status();
                        if self.taskbar_settings.enabled {
                            self.taskbar_dirty_at = Some(now + Duration::from_secs(8));
                        }
                    } else if self.taskbar_recreate_times.len() == 2 {
                        self.taskbar_dirty_at = Some(now + Duration::from_secs(3));
                    } else {
                        self.taskbar_dirty = true;
                    }
                }
                if self.start_menu_settings.enabled {
                    self.start_menu.reset_tap_retries();
                    self.start_menu.mark_force_reapply();
                    self.start_menu_recheck_until = Some(now + Duration::from_secs(15));
                    self.start_menu_dirty = true;
                }
                if self.shell_panels_settings.enabled {
                    self.shell_panels_dirty = true;
                }
                if self.explorer_settings.enabled {
                    self.explorer_dirty = true;
                }
                if self.taskbar_hud_settings.enabled {
                    self.taskbar_hud.invalidate_smooth_surfaces();
                    self.taskbar_hud_dirty = true;
                }
                if self.top_bar_settings.enabled {
                    self.top_bar.on_taskbar_created();
                }
                if self.widgets_settings.any_active() {
                    self.widgets_dirty = true;
                }
                self.invalidate_all_coverage();
                self.request_rebuild("Deskband/Taskbar recreated");
            }
            QueuedMsg::HostDestroyed { host } => {
                if self
                    .targets
                    .iter()
                    .any(|target| target.media.generations.host == host)
                {
                    self.request_rebuild("Explorer/host invalidated");
                }
            }
            QueuedMsg::VideoReady { host } => {
                if self.lock_media_hosts.contains(&host) {
                    if self.lock_screen.is_active() {
                        self.lock_screen.set_live_video_active(true);
                        self.lock_screen.set_video_error("");
                        self.persist_status();
                        self.notify_ui();
                    }
                    return;
                }
                let mut rebuild_for_host = false;
                if let Some(target) = self
                    .targets
                    .iter_mut()
                    .find(|target| target.media.generations.host == host)
                {
                    target.ready = true;
                    let attached = target.host.ensure_attached(&self.topology, true);
                    if attached {
                        unsafe {
                            let _ = ShowWindow(target.host.window(), SW_SHOWNOACTIVATE);
                        }
                    } else {
                        rebuild_for_host = true;
                    }
                    startup_trace().mark(Stage::Present);
                    if self.deferred_tools_due.is_some() {
                        self.deferred_tools_due = Some(Instant::now());
                    }
                    if self.boot_boost_until.is_some() && self.post_boot_z_verify_at.is_none() {
                        self.post_boot_z_verify_at = Some(Instant::now() + Duration::from_secs(2));
                    }
                    self.state = if self.config.kind == "image" {
                        "static-gpu"
                    } else if self.policy.eligible() {
                        "video"
                    } else {
                        "quiescent-retained"
                    }
                    .into();
                    self.error.clear();
                    self.recovery_attempts = 0;
                    self.clear_resource_restore();
                    let now_ready = Instant::now();
                    self.last_ready_at = Some(now_ready);
                    self.gpu_stable_since.get_or_insert(now_ready);
                    self.recompute_adaptive_profile(true);
                    self.notify_ui();
                }
                if rebuild_for_host {
                    self.request_rebuild("Explorer/host Z-order detached on first present");
                }
            }
            QueuedMsg::VideoFailed { host } => {
                if self.lock_media_hosts.contains(&host) {
                    let reason = if let Some(media) = &self.lock_media {
                        let err = self
                            .lock_media_outputs
                            .iter()
                            .map(|id| media.output_error(*id))
                            .find(|s| !s.is_empty())
                            .unwrap_or_else(|| media.error());
                        if err.is_empty() {
                            "Lock screen video failed to start".to_string()
                        } else {
                            err
                        }
                    } else {
                        "Lock screen video failed to start".to_string()
                    };
                    if !self.lock_media_sw_retried && self.lock_screen.is_active() {
                        self.lock_media_sw_retried = true;
                        self.stop_lock_media();
                        self.start_lock_media(true);
                    } else {
                        self.stop_lock_media();
                        self.lock_screen.set_video_error(&reason);
                        self.persist_status();
                        self.notify_ui();
                    }
                    return;
                }
                let Some(target_idx) = self
                    .targets
                    .iter()
                    .position(|target| target.media.generations.host == host && target.dynamic)
                else {
                    return;
                };
                let Some(media) = &self.media else {
                    return;
                };
                let output = self.targets[target_idx].media.identity;
                let output_err = media.output_error(output);
                let reason = if !output_err.is_empty() {
                    output_err
                } else {
                    media.error()
                };
                let reason = if reason.is_empty() {
                    "video could not start".to_string()
                } else {
                    reason
                };
                self.targets[target_idx].dynamic = false;
                let device_invalid = media.device_invalidated();
                if Self::is_resource_pressure_reason(&reason) {
                    self.enter_resource_fallback(&reason);
                } else if device_invalid || is_gpu_driver_crash_reason(&reason) {
                    self.handle_gpu_driver_crash(&reason);
                } else if !self.schedule_auto_recovery("Automatic GPU/decoder recovery", &reason) {
                    self.fallback_internal(&reason);
                }
            }
            QueuedMsg::VideoWaiting => {
                self.notify_ui();
            }
            QueuedMsg::VideoRetired => {}
            QueuedMsg::Visibility => {
                self.visibility_dirty = true;
                if self.shell_panels_settings.enabled {
                    self.shell_panels
                        .poll_aux_flyouts(&self.shell_panels_settings);
                    if self.shell_panels.has_dormant_host() {
                        self.shell_panels_dirty = true;
                    }
                }
                if self.taskbar_settings.enabled
                    && self.taskbar_settings.style == "islands"
                    && self.taskbar_hud_settings.enabled
                {
                    let now = Instant::now();
                    self.smooth_hud_settle_until = Some(now + Duration::from_millis(400));
                    self.smooth_hud_next_poll = Some(now + Duration::from_millis(16));
                    self.taskbar_hud_dirty = true;
                }
            }
            QueuedMsg::Coverage => {
                self.coverage_msg_posted = false;
                self.service_coverage();
            }
            QueuedMsg::TrayCallback { lparam } => {
                let l = LPARAM(lparam);
                if litewall_win::tray::is_open_event(l) {
                    let _ = self.open_ui();
                } else if litewall_win::tray::is_menu_event(l) {
                    let muted = self
                        .media
                        .as_ref()
                        .map(|m| m.audio_muted_effective())
                        .unwrap_or(self.config.settings.audio.muted);
                    let update_ver = self
                        .available_update
                        .as_ref()
                        .map(|u| litewall_core::updates::short_version(&u.version));
                    let action = self.tray.menu_with_options(
                        self.policy.has(PAUSED),
                        muted,
                        !self.rotations.is_empty(),
                        self.hotkeys.active_count() > 0,
                        update_ver.as_deref(),
                    );
                    if action != 0 {
                        self.tray_action(action);
                    }
                } else if litewall_win::tray::is_balloon_click_event(l) {
                    self.open_update_url();
                }
            }
            QueuedMsg::TrayCommand { id } => {
                self.tray_action(id);
            }
            QueuedMsg::Hotkey { id } => {
                if let Some(action) = HotkeyAction::from_id(id.max(0) as usize) {
                    self.handle_hotkey_action(action);
                }
            }
            QueuedMsg::RadialMouseTrigger => {
                if !self.radial_capturing && self.radial_settings.enabled && !self.lock_screen.is_active() {
                    let own_pid = unsafe { GetCurrentProcessId() };
                    self.radial
                        .toggle_at_cursor_checked(own_pid, exclusive_d3d_fullscreen_active());
                }
            }
            QueuedMsg::WorkAreaChanged => {
                if self.top_bar_settings.enabled {
                    self.top_bar.refresh_work_areas_and_reposition();
                }
            }
            QueuedMsg::ThemeChanged => {
                self.adaptive_tint_poster.clear();
                self.sync_adaptive_wallpaper_tint();
                if self.taskbar_settings.enabled {
                    self.taskbar.reset_tap_retries();
                    self.taskbar.mark_force_reapply();
                    self.taskbar_recheck_until = Some(Instant::now() + Duration::from_secs(15));
                    self.taskbar_dirty = true;
                }
                if self.start_menu_settings.enabled {
                    self.start_menu.reset_tap_retries();
                    self.start_menu.mark_force_reapply();
                    self.start_menu_recheck_until = Some(Instant::now() + Duration::from_secs(15));
                    self.start_menu_dirty = true;
                }
                if self.taskbar_hud_settings.enabled {
                    self.taskbar_hud_dirty = true;
                }
                if self.top_bar_settings.enabled {
                    self.top_bar.on_taskbar_created();
                }
                if self.widgets_settings.any_active() {
                    self.widgets_dirty = true;
                }
                self.service_auto_switch(AutoSwitchTrigger::SystemEvent);
            }
            QueuedMsg::Power(pwr) => match pwr {
                QueuedPower::Suspend => {
                    if self.lock_screen.is_active() {
                        self.dismiss_lock_screen_with_os(false);
                    }
                    let active = self.media.is_some();
                    let is_media = matches!(self.config.kind.as_str(), "video" | "gif" | "image");
                    self.suspended_restore |= active && self.config.active && is_media;
                    self.policy.set(SUSPENDING, true);
                    self.taskbar_hud.restore();
                    self.widgets.restore();
                    self.publish_policy(false);
                }
                QueuedPower::Resume => {
                    self.policy.set(SUSPENDING, false);
                    if self.taskbar_settings.enabled {
                        self.taskbar.mark_force_reapply();
                        self.taskbar_dirty = true;
                    }
                    if self.start_menu_settings.enabled {
                        self.start_menu.mark_force_reapply();
                        self.start_menu_dirty = true;
                    }
                    if self.taskbar_hud_settings.enabled {
                        self.taskbar_hud.invalidate_smooth_surfaces();
                        self.taskbar_hud_dirty = true;
                    }
                    if self.widgets_settings.any_active() {
                        self.widgets.invalidate_hardware_caches();
                        self.widgets_dirty = true;
                    }
                    self.session_snapshot(true);
                    self.publish_policy(false);
                    if let Some(media) = &self.media {
                        media.presentation_changed();
                    }
                    self.ensure_hosts_attached();
                    self.service_auto_switch(AutoSwitchTrigger::SystemEvent);
                }
                QueuedPower::Setting { guid, value } => {
                    if guid == GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS {
                        let pct = value.min(100) as u8;
                        self.top_bar.on_system_brightness_changed(pct);
                        if self.widgets_settings.any_active() {
                            self.widgets.on_system_brightness_changed(pct);
                            self.widgets_dirty = true;
                        }
                    } else {
                        let mut display_restored = false;
                        if guid == GUID_CONSOLE_DISPLAY_STATE {
                            self.policy.set(policy::DISPLAY_OFF, value == 0);
                            display_restored = value != 0;
                            if let Some(media) = &self.lock_media {
                                media.set_all_output_gates(if value == 0 {
                                    policy::DISPLAY_OFF
                                } else {
                                    0
                                });
                                if value != 0 {
                                    media.presentation_changed();
                                }
                            }
                            if value == 0 {
                                self.taskbar_hud.restore();
                                self.widgets.restore();
                            } else {
                                if self.taskbar_hud_settings.enabled {
                                    self.taskbar_hud_dirty = true;
                                }
                                if self.widgets_settings.any_active() {
                                    self.widgets_dirty = true;
                                }
                            }
                        } else if guid == GUID_POWER_SAVING_STATUS {
                            self.saver_active = value != 0;
                            self.energy_saver_active = self.saver_active;
                            if self.widgets_settings.any_active() {
                                self.widgets.invalidate_hardware_caches();
                                self.widgets_dirty = true;
                            }
                        } else if guid == GUID_ACDC_POWER_SOURCE {
                            self.ac_dc = value as u8;
                            if self.widgets_settings.any_active() {
                                self.widgets.invalidate_hardware_caches();
                                self.widgets_dirty = true;
                            }
                        }
                        self.resource_snapshot(true);
                        self.power_policy();
                        self.invalidate_all_coverage();
                        self.publish_policy(false);
                        if display_restored {
                            if let Some(media) = &self.media {
                                media.presentation_changed();
                            }
                            self.ensure_hosts_attached();
                        }
                    }
                }
            },
            QueuedMsg::WtsSessionChange => {
                let was_locked = self.policy.has(LOCKED);
                self.session_snapshot(true);
                let now_locked = self.policy.has(LOCKED);
                if now_locked {
                    self.widgets.on_session_locked();
                }
                if now_locked && self.lock_screen.is_active() {
                    self.dismiss_lock_screen_with_os(false);
                }
                if was_locked && !now_locked {
                    self.advance_playlists_for_trigger("logon");
                }
                if !now_locked {
                    self.boot_boost_until = Some(Instant::now() + Duration::from_secs(3));
                    unsafe {
                        let _ = SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
                    }
                }
                self.recompute_adaptive_profile(true);
                if self.taskbar_settings.enabled {
                    self.taskbar.reset_tap_retries();
                    self.taskbar.mark_force_reapply();
                    self.taskbar_recheck_until = Some(Instant::now() + Duration::from_secs(15));
                    self.taskbar_dirty = true;
                }
                if self.start_menu_settings.enabled {
                    self.start_menu.reset_tap_retries();
                    self.start_menu.mark_force_reapply();
                    self.start_menu_recheck_until = Some(Instant::now() + Duration::from_secs(15));
                    self.start_menu_dirty = true;
                }
                self.invalidate_all_coverage();
                self.session_snapshot(true);
                if self.taskbar_hud_settings.enabled {
                    self.taskbar_hud_dirty = true;
                }
                if self.widgets_settings.any_active() {
                    self.widgets.invalidate_hardware_caches();
                    self.widgets_dirty = true;
                }
                if self.radial_settings.enabled {
                    self.radial_vis_dirty = true;
                }
                self.publish_policy(false);
                if let Some(media) = &self.media {
                    media.presentation_changed();
                }
                self.ensure_hosts_attached();
            }
            QueuedMsg::DisplayChange => {
                if self.lock_screen.is_active() {
                    let prev_preview = self.lock_media_preview;
                    self.dismiss_lock_screen_with_os(false);
                    self.activate_lock_screen(prev_preview);
                }
                if self.taskbar_settings.enabled {
                    self.taskbar.reset_tap_retries();
                    self.taskbar.mark_force_reapply();
                    self.taskbar_recheck_until = Some(Instant::now() + Duration::from_secs(15));
                    self.taskbar_dirty = true;
                }
                if self.start_menu_settings.enabled {
                    self.start_menu.reset_tap_retries();
                    self.start_menu.mark_force_reapply();
                    self.start_menu_recheck_until = Some(Instant::now() + Duration::from_secs(15));
                    self.start_menu_dirty = true;
                }
                if self.radial_settings.enabled && self.radial_settings.floating_button {
                    self.radial.refresh_trigger_geometry();
                }
                if self.radial_settings.enabled {
                    self.radial_vis_dirty = true;
                }
                if self.taskbar_hud_settings.enabled {
                    self.taskbar_hud.invalidate_smooth_surfaces();
                    self.taskbar_hud_dirty = true;
                }
                if self.widgets_settings.any_active() {
                    self.widgets.invalidate_hardware_caches();
                    self.widgets_dirty = true;
                }
                self.request_rebuild_after("display topology changed", Duration::from_millis(350));
            }
            QueuedMsg::DeviceChange { event_type } => {
                // Filter out non-display USB/storage device storms (0x0007 = DBT_DEVNODES_CHANGED).
                if event_type == 0x0007 && self.widgets_settings.any_active() {
                    self.widgets.invalidate_hardware_caches();
                    self.widgets_dirty = true;
                }
                if event_type == 0x0007 && self.display_topology_changed() {
                    if self.taskbar_settings.enabled {
                        self.taskbar.mark_force_reapply();
                        self.taskbar_dirty = true;
                    }
                    if self.start_menu_settings.enabled {
                        self.start_menu.mark_force_reapply();
                        self.start_menu_dirty = true;
                    }
                    if self.widgets_settings.any_active() {
                        self.widgets.invalidate_hardware_caches();
                        self.widgets_dirty = true;
                    }
                    if self.radial_settings.enabled && self.radial_settings.floating_button {
                        self.radial.refresh_trigger_geometry();
                    }
                    if self.radial_settings.enabled {
                        self.radial_vis_dirty = true;
                    }
                    if self.taskbar_hud_settings.enabled {
                        self.taskbar_hud.invalidate_smooth_surfaces();
                        self.taskbar_hud_dirty = true;
                    }
                    self.request_rebuild_after("display topology changed", Duration::from_millis(350));
                }
            }
            QueuedMsg::WidgetsEvent => {
                if self.top_bar_settings.enabled {
                    self.top_bar.on_taskbar_created();
                }
                if self.widgets_settings.any_active() {
                    self.widgets_dirty = true;
                }
            }
            QueuedMsg::LockScreenSyncDone => {
                self.persist_status();
                self.notify_ui();
            }
            QueuedMsg::ExplorerEvent { is_cabinet_show } => {
                if self.explorer_settings.enabled {
                    if is_cabinet_show || self.explorer.has_unattached_or_new_cabinets() {
                        self.sync_explorer();
                    } else {
                        self.explorer.pulse_reassert();
                    }
                }
            }
            QueuedMsg::UpdateCheckDone { info } => {
                self.update_check_in_flight = false;
                self.available_update = info.clone();
                if let Some(ref update) = info {
                    let mut st = litewall_win::updates::load_state();
                    if st.last_notified_version != update.version && self.tray.registered() {
                        let short = litewall_core::updates::short_version(&update.version);
                        self.tray
                            .notify_update(&short, &update.notes, &update.details);
                        st.last_notified_version = update.version.clone();
                        litewall_win::updates::save_state(&st);
                    }
                }
            }
            QueuedMsg::Shutdown => {
                self.policy.set(STOPPING, true);
                self.publish_policy(false);
                self.shutdown = true;
            }
        }
    }

    fn tray_action(&mut self, action: u32) {
        match action {
            x if x == TrayAction::Open as u32 => {
                let _ = self.open_ui();
            }
            x if x == TrayAction::PauseResume as u32 => {
                let mut command = Command::default();
                command.verb = if self.policy.has(PAUSED) {
                    "resume".into()
                } else {
                    "pause".into()
                };
                let _ = self.execute_inner(command, None);
                self.tray.tooltip(self.policy.has(PAUSED));
            }
            x if x == TrayAction::MuteToggle as u32 => {
                let mut next_settings = self.config.settings.clone();
                next_settings.audio.muted = !next_settings.audio.muted;
                let mut command = Command::default();
                command.verb = "settings".into();
                command.settings = next_settings;
                let _ = self.execute_inner(command, None);
            }
            x if x == TrayAction::Next as u32 || x == TrayAction::Previous as u32 => {
                let target_monitor = self.rotations.keys().next().cloned().or_else(|| {
                    self.config.active.then(|| {
                        self.targets
                            .iter()
                            .find(|t| t.dynamic && t.mapping.primary)
                            .or_else(|| self.targets.iter().find(|t| t.dynamic))
                            .map(|t| t.mapping.monitor.clone())
                            .unwrap_or_default()
                    })
                });
                if let Some(monitor) = target_monitor {
                    let mut command = Command::default();
                    command.verb = if x == TrayAction::Next as u32 {
                        "next".into()
                    } else {
                        "previous".into()
                    };
                    command.output = monitor;
                    let _ = self.execute_inner(command, None);
                }
            }
            x if x == TrayAction::Restore as u32 || x == TrayAction::Exit as u32 => {
                let mut command = Command::default();
                command.verb = "restore".into();
                let _ = self.execute_inner(command, None);
            }
            x if x == TrayAction::OpenUpdate as u32 => {
                self.open_update_url();
            }
            x if x == TrayAction::OpenWheel as u32 => {
                self.radial.open_at_cursor();
            }
            x if x == TrayAction::LockScreen as u32 => {
                if !self.lock_screen.is_active() {
                    self.activate_lock_screen(false);
                }
            }
            x if x == TrayAction::ToggleTaskbar as u32 => {
                self.taskbar_settings.enabled = !self.taskbar_settings.enabled;
                let _ = fileio::write_json(
                    &self.directory.join("taskbar.json"),
                    &self.taskbar_settings.json(),
                );
                if self.taskbar_settings.enabled {
                    self.sync_taskbar();
                } else {
                    self.taskbar.restore_live();
                }
                if self.taskbar_hud_settings.enabled {
                    self.sync_taskbar_hud(false);
                }
                self.notify_ui();
            }
            _ => {}
        }
    }

    fn open_update_url(&self) {
        if let Some(ref info) = self.available_update {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    let ui = dir.join("LiteWallpaper.exe");
                    if ui.is_file() {
                        let args = strings::to_wide("--open-update");
                        let file = strings::to_wide(&ui.to_string_lossy());
                        let work = strings::to_wide(&dir.to_string_lossy());
                        let res = unsafe {
                            windows::Win32::UI::Shell::ShellExecuteW(
                                Some(self.window),
                                PCWSTR::null(),
                                PCWSTR(file.as_ptr()),
                                PCWSTR(args.as_ptr()),
                                PCWSTR(work.as_ptr()),
                                SW_SHOWNOACTIVATE,
                            )
                        };
                        if res.0 as isize > 32 {
                            return;
                        }
                    }
                }
            }
            let page = litewall_core::updates::release_page_url(&info.url, &info.version);
            let _ = litewall_win::updates::open_https_url(Some(self.window), &page);
        }
    }

    fn service_update_check(&mut self) {
        if self.shutdown || self.update_check_in_flight {
            return;
        }
        let now = Instant::now();
        let has_override = std::env::var_os("LITEWALLPAPER_UPDATE_URL").is_some();
        let due = match self.last_update_spawn {
            None => has_override || now.duration_since(self.started) >= Duration::from_secs(90),
            Some(prev) => {
                now.duration_since(prev)
                    >= Duration::from_secs(litewall_core::updates::CHECK_INTERVAL_SECS)
            }
        };
        if !due {
            return;
        }
        self.update_check_in_flight = true;
        self.last_update_spawn = Some(now);
        std::thread::spawn(|| {
            let info = litewall_win::updates::check_for_update(false);
            if SHUTDOWN_SIGNALED.load(Ordering::Acquire) {
                return;
            }
            let wake = {
                let mut q = inbox().lock().unwrap();
                if q.hwnd == 0 {
                    return;
                }
                q.msgs.push_back(QueuedMsg::UpdateCheckDone { info });
                q.hwnd
            };
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(wake as *mut _)),
                    INBOX_WAKE_MESSAGE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        SHUTDOWN_SIGNALED.store(true, Ordering::Release);
        {
            let mut box_q = inbox().lock().unwrap();
            box_q.hwnd = 0;
            box_q.msgs.clear();
            box_q.events.clear();
        }
        self.hotkeys.unregister();
        self.mouse_trigger.unregister();
        self.stop_lock_media();
        if !self.disposed {
            self.disposed = true;
            self.taskbar_hud.restore();
            self.top_bar.restore();
            self.cursor.restore();
            self.lock_screen.dismiss(false);
            self.widgets.restore();
            self.taskbar.restore();
            self.start_menu.restore();
            self.shell_panels.restore();
            self.explorer.restore();
            self.radial.destroy();
        }
        self.tray.remove();
        self.policy.set(STOPPING, true);
        self.stop_domain();
        for hook in &self.hooks {
            if !hook.0.is_null() {
                unsafe {
                    let _ = UnhookWinEvent(*hook);
                }
            }
        }
        self.hooks.clear();
        for notification in &self.power_notifications {
            unsafe {
                let _ = UnregisterPowerSettingNotification(*notification);
            }
        }
        self.power_notifications.clear();
        if self.wts {
            unsafe {
                let _ = WTSUnRegisterSessionNotification(self.window);
            }
        }
        if !self.window.0.is_null() && unsafe { IsWindow(Some(self.window)) }.as_bool() {
            let _ = unsafe { DestroyWindow(self.window) };
        }
        litewall_win::d2d_shared::release_all();
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_NCCREATE {
        return LRESULT(1);
    }
    if message == WM_NCDESTROY {
        return LRESULT(0);
    }
    if message == INBOX_WAKE_MESSAGE || message == TOP_BAR_EVENT_MSG || message == CURSOR_EVENT_MSG {
        return LRESULT(0);
    }
    let taskbar_msg = inbox().lock().unwrap().taskbar_message;
    let queued = if message == taskbar_msg && taskbar_msg != 0 {
        Some(QueuedMsg::TaskbarCreated)
    } else if message == HOST_DESTROYED_MESSAGE {
        Some(QueuedMsg::HostDestroyed { host: w.0 as u64 })
    } else if message == VIDEO_READY_MESSAGE {
        Some(QueuedMsg::VideoReady { host: w.0 as u64 })
    } else if message == VIDEO_FAILED_MESSAGE {
        Some(QueuedMsg::VideoFailed { host: w.0 as u64 })
    } else if message == VIDEO_WAITING_MESSAGE {
        Some(QueuedMsg::VideoWaiting)
    } else if message == VIDEO_RETIRED_MESSAGE {
        Some(QueuedMsg::VideoRetired)
    } else if message == VISIBILITY_MESSAGE {
        Some(QueuedMsg::Visibility)
    } else if message == COVERAGE_MESSAGE || message == STARTUP_HOUSEKEEPING_MESSAGE {
        Some(QueuedMsg::Coverage)
    } else if message == TRAY_CALLBACK {
        Some(QueuedMsg::TrayCallback { lparam: l.0 })
    } else if message == WM_COMMAND {
        let id = (w.0 as u32) & 0xFFFF;
        if (TrayAction::Open as u32..=TrayAction::LockScreen as u32).contains(&id) {
            Some(QueuedMsg::TrayCommand { id })
        } else {
            None
        }
    } else if message == WM_HOTKEY_MSG {
        Some(QueuedMsg::Hotkey { id: w.0 as i32 })
    } else if message == WM_RADIAL_MOUSE_TRIGGER {
        Some(QueuedMsg::RadialMouseTrigger)
    } else if message == 0x001E {
        // WM_TIMECHANGE: re-evaluate schedule slot immediately on clock/timezone changes.
        Some(QueuedMsg::ThemeChanged)
    } else if message == WM_SETTINGCHANGE {
        classify_setting_change_msg(w.0, l.0)
    } else if message == WM_POWERBROADCAST {
        let power = match w.0 as u32 {
            PBT_APMSUSPEND => Some(QueuedPower::Suspend),
            PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => Some(QueuedPower::Resume),
            PBT_POWERSETTINGCHANGE if l.0 != 0 => {
                let setting = unsafe { &*(l.0 as *const POWERBROADCAST_SETTING) };
                if setting.DataLength == 4 {
                    let value = unsafe {
                        std::ptr::read_unaligned(setting.Data.as_ptr() as *const u32)
                    };
                    Some(QueuedPower::Setting {
                        guid: setting.PowerSetting,
                        value,
                    })
                } else {
                    None
                }
            }
            _ => None,
        };
        power.map(QueuedMsg::Power)
    } else if message == WM_WTSSESSION_CHANGE {
        Some(QueuedMsg::WtsSessionChange)
    } else if message == WM_DISPLAYCHANGE || message == WM_DPICHANGED {
        Some(QueuedMsg::DisplayChange)
    } else if message == WM_DEVICECHANGE {
        Some(QueuedMsg::DeviceChange {
            event_type: w.0 as u32,
        })
    } else if message == WIDGETS_EVENT_MESSAGE {
        Some(QueuedMsg::WidgetsEvent)
    } else if message == LOCK_SCREEN_SYNC_DONE_MESSAGE {
        Some(QueuedMsg::LockScreenSyncDone)
    } else if message == EXPLORER_EVENT_MSG {
        Some(QueuedMsg::ExplorerEvent {
            is_cabinet_show: w.0 != 0,
        })
    } else if message == WM_QUERYENDSESSION || message == WM_ENDSESSION || message == WM_CLOSE {
        SHUTDOWN_SIGNALED.store(true, Ordering::Release);
        Some(QueuedMsg::Shutdown)
    } else {
        None
    };

    if let Some(msg) = queued {
        let mut q = inbox().lock().unwrap();
        if q.msgs.len() < 1024 {
            q.msgs.push_back(msg);
        }
        return if message == WM_POWERBROADCAST || message == WM_QUERYENDSESSION {
            LRESULT(1)
        } else {
            LRESULT(0)
        };
    }
    unsafe { DefWindowProcW(hwnd, message, w, l) }
}

fn classify_setting_change_msg(wparam: usize, lparam: isize) -> Option<QueuedMsg> {
    const SPI_SETWORKAREA_ID: usize = 0x002F;
    if wparam == SPI_SETWORKAREA_ID {
        return Some(QueuedMsg::WorkAreaChanged);
    }
    if lparam == 0 {
        return (wparam == 0).then_some(QueuedMsg::ThemeChanged);
    }
    if (lparam as usize) > 0x10000 {
        let mut len = 0usize;
        let ptr = lparam as *const u16;
        let is_theme = unsafe {
            while len < 64 && *ptr.add(len) != 0 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            text.eq_ignore_ascii_case("ImmersiveColorSet")
                || text.eq_ignore_ascii_case("WindowsThemeElement")
        };
        return is_theme.then_some(QueuedMsg::ThemeChanged);
    }
    None
}

unsafe extern "system" fn event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if SHUTDOWN_SIGNALED.load(Ordering::Acquire) {
        return;
    }
    if hwnd.0.is_null()
        || (event >= 0x8000 && (child != 0 || (object != 0 && !(event == 0x8004 && object == -4))))
    {
        return;
    }
    let wake_hwnd = {
        let mut q = inbox().lock().unwrap();
        if q.hwnd == 0 {
            return;
        }
        if q.events.len() < 4096 {
            q.events.push_back(QueuedWinEvent {
                event,
                hwnd: hwnd.0 as isize,
                object,
                child,
            });
        }
        if q.wake_posted {
            return;
        }
        q.wake_posted = true;
        q.hwnd
    };
    let _ = unsafe { PostMessageW(Some(HWND(wake_hwnd as *mut _)), INBOX_WAKE_MESSAGE, WPARAM(0), LPARAM(0)) };
}

fn is_desktop_shell_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut class = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut class) };
    if len <= 0 {
        return false;
    }
    let cname = strings::to_utf8_lossy(&class[..len as usize]);
    matches!(
        cname.as_str(),
        "Progman" | "WorkerW" | "SHELLDLL_DefView" | "SysListView32"
    )
}

fn is_control_ui_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut class = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut class) };
    if len <= 0 {
        return false;
    }
    strings::to_utf8_lossy(&class[..len as usize]) == CONTROL_CLASS
}

impl Controller {
    fn coverage_event(&mut self, event: u32, hwnd: HWND, object: i32, child: i32) {
        if self.shutdown {
            return;
        }
        let own_ui_hwnd = is_control_ui_window(hwnd);
        if self.taskbar_settings.enabled
            && !(own_ui_hwnd
                && matches!(
                    event,
                    litewall_win::event_hooks::EVENT_OBJECT_LOCATIONCHANGE
                        | litewall_win::event_hooks::EVENT_OBJECT_STATECHANGE
                        | litewall_win::event_hooks::EVENT_OBJECT_REORDER
                ))
            && (matches!(
                event,
                litewall_win::event_hooks::EVENT_SYSTEM_FOREGROUND
                    | litewall_win::event_hooks::EVENT_SYSTEM_MOVESIZEEND
                    | litewall_win::event_hooks::EVENT_SYSTEM_MINIMIZESTART
                    | litewall_win::event_hooks::EVENT_SYSTEM_MINIMIZEEND
                    | litewall_win::event_hooks::EVENT_OBJECT_DESTROY
            ) || (object == 0
                && (matches!(
                    event,
                    litewall_win::event_hooks::EVENT_OBJECT_LOCATIONCHANGE
                        | litewall_win::event_hooks::EVENT_OBJECT_SHOW
                        | litewall_win::event_hooks::EVENT_OBJECT_HIDE
                        | litewall_win::event_hooks::EVENT_OBJECT_CLOAKED
                        | litewall_win::event_hooks::EVENT_OBJECT_UNCLOAKED
                ) || ((self.taskbar_settings.maximized_style != "same"
                    || litewall_win::session::windows_build() < 22000)
                    && matches!(
                        event,
                        litewall_win::event_hooks::EVENT_OBJECT_STATECHANGE
                            | litewall_win::event_hooks::EVENT_OBJECT_REORDER
                    )))))
        {
            let delay_ms = if litewall_win::session::windows_build() < 22000 {
                30
            } else {
                80
            };
            self.taskbar_dirty_at
                .get_or_insert_with(|| Instant::now() + Duration::from_millis(delay_ms));
        }
        if self.start_menu_settings.enabled
            && event == litewall_win::event_hooks::EVENT_SYSTEM_FOREGROUND
        {
            let st = self.start_menu.status_signature().1;
            if matches!(st, TapStatus::Failed(_) | TapStatus::SlotBusy) {
                if let Some(exe) = foreground_process_name(hwnd) {
                    if exe.eq_ignore_ascii_case("StartMenuExperienceHost.exe")
                        || exe.eq_ignore_ascii_case("SearchHost.exe")
                    {
                        self.start_menu.reset_tap_retries();
                    }
                }
            }
            self.start_menu_dirty = true;
        }
        if self.taskbar_hud_settings.enabled
            && matches!(
                event,
                litewall_win::event_hooks::EVENT_SYSTEM_FOREGROUND
                    | litewall_win::event_hooks::EVENT_SYSTEM_MINIMIZEEND
                    | litewall_win::event_hooks::EVENT_OBJECT_DESTROY
                    | litewall_win::event_hooks::EVENT_OBJECT_HIDE
                    | litewall_win::event_hooks::EVENT_OBJECT_CLOAKED
            )
        {
            self.taskbar_hud_dirty = true;
        }
        if self.widgets_settings.any_active()
            && (matches!(
                event,
                litewall_win::event_hooks::EVENT_SYSTEM_FOREGROUND
                    | litewall_win::event_hooks::EVENT_SYSTEM_MINIMIZEEND
                    | litewall_win::event_hooks::EVENT_OBJECT_DESTROY
            ) || (object == 0
                && matches!(
                    event,
                    litewall_win::event_hooks::EVENT_OBJECT_HIDE
                        | litewall_win::event_hooks::EVENT_OBJECT_SHOW
                        | litewall_win::event_hooks::EVENT_OBJECT_REORDER
                )
                && (own_ui_hwnd || is_desktop_shell_window(hwnd))))
        {
            self.widgets_dirty = true;
        }
        if matches!(
            event,
            litewall_win::event_hooks::EVENT_SYSTEM_FOREGROUND
                | litewall_win::event_hooks::EVENT_SYSTEM_MINIMIZESTART
                | litewall_win::event_hooks::EVENT_SYSTEM_MINIMIZEEND
                | litewall_win::event_hooks::EVENT_SYSTEM_MOVESIZEEND
        ) || (self.hibernated
            && !own_ui_hwnd
            && object == 0
            && matches!(
                event,
                litewall_win::event_hooks::EVENT_OBJECT_DESTROY
                    | litewall_win::event_hooks::EVENT_OBJECT_HIDE
                    | litewall_win::event_hooks::EVENT_OBJECT_CLOAKED
                    | litewall_win::event_hooks::EVENT_OBJECT_UNCLOAKED
            ))
        {
            self.visibility_dirty = true;
            self.visibility_dirty_at = None;
            self.top_bar_fs_checked = None;
            self.hibernation_dirty = true;
        } else if !own_ui_hwnd
            && object == 0
            && (hwnd == self.foreground || hwnd == unsafe { GetForegroundWindow() })
        {
            self.visibility_dirty_at
                .get_or_insert_with(|| Instant::now() + Duration::from_millis(60));
            if matches!(
                event,
                litewall_win::event_hooks::EVENT_OBJECT_LOCATIONCHANGE
                    | litewall_win::event_hooks::EVENT_OBJECT_STATECHANGE
                    | litewall_win::event_hooks::EVENT_OBJECT_REORDER
            ) {
                self.top_bar_fs_checked = None;
            }
        }
        if self.radial_settings.enabled
            && (self.radial_settings.hide_on_overlap || self.radial_settings.hide_in_fullscreen)
        {
            if matches!(
                event,
                litewall_win::event_hooks::EVENT_SYSTEM_FOREGROUND
                    | litewall_win::event_hooks::EVENT_SYSTEM_MINIMIZESTART
                    | litewall_win::event_hooks::EVENT_SYSTEM_MINIMIZEEND
                    | litewall_win::event_hooks::EVENT_SYSTEM_MOVESIZEEND
                    | litewall_win::event_hooks::EVENT_OBJECT_DESTROY
                    | litewall_win::event_hooks::EVENT_OBJECT_HIDE
                    | litewall_win::event_hooks::EVENT_OBJECT_CLOAKED
                    | litewall_win::event_hooks::EVENT_OBJECT_UNCLOAKED
            ) {
                self.radial_vis_dirty = true;
                self.radial_vis_dirty_at = None;
            } else if object == 0
                && matches!(
                    event,
                    litewall_win::event_hooks::EVENT_OBJECT_LOCATIONCHANGE
                        | litewall_win::event_hooks::EVENT_OBJECT_SHOW
                        | litewall_win::event_hooks::EVENT_OBJECT_REORDER
                        | litewall_win::event_hooks::EVENT_OBJECT_STATECHANGE
                )
            {
                self.radial_vis_dirty_at
                    .get_or_insert_with(|| Instant::now() + Duration::from_millis(40));
            }
        }
        if event == litewall_win::event_hooks::EVENT_OBJECT_DESTROY
            && (hwnd == self.topology.progman
                || hwnd == self.topology.defview
                || hwnd == self.topology.host_parent
                || hwnd == self.topology.wallpaper_window
                || hwnd == self.topology.icon_owner)
        {
            self.request_rebuild("Explorer/host invalidated");
            return;
        }
        if event == litewall_win::event_hooks::EVENT_OBJECT_REORDER
            && (hwnd == self.topology.progman
                || hwnd == self.topology.host_parent
                || hwnd == self.topology.defview)
        {
            self.ensure_hosts_attached();
        }
        let mut wake = false;
        let global = self.global_mask();
        for index in 0..self.targets.len() {
            if !self.targets[index].dynamic {
                continue;
            }
            if !self.targets[index].certificate.positive
                && (global | self.targets[index].local_mask) != 0
            {
                continue;
            }
            let host = self.targets[index].host.window();
            let action = self.targets[index].classifier.event_action(
                event,
                hwnd,
                object,
                child,
                &self.topology,
                host,
            );
            match action {
                litewall_core::coverage::EventAction::Revoke => {
                    self.invalidate_target(
                        index,
                        event == litewall_win::event_hooks::EVENT_SYSTEM_MOVESIZEEND,
                    );
                    wake = true;
                }
                litewall_core::coverage::EventAction::Discover => {
                    self.targets[index].coalescer.discover(now_us());
                    wake = true;
                }
                litewall_core::coverage::EventAction::Ignore => {}
            }
        }
        if wake && !self.coverage_msg_posted {
            self.coverage_msg_posted = true;
            let _ =
                unsafe { PostMessageW(Some(self.window), COVERAGE_MESSAGE, WPARAM(0), LPARAM(0)) };
        }
    }
}

fn guid_string() -> String {
    let guid = unsafe { windows::Win32::System::Com::CoCreateGuid() }.unwrap_or_default();
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[0],
        guid.data4[1],
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7]
    )
}

fn capability_message(error: &Error) -> String {
    litewall_media::capability::describe(error)
}

fn accumulate_counters(totals: &mut Json, video: &Json) {
    let Some(counters) = video.get("counters") else {
        return;
    };
    for key in [
        "frame_demand",
        "presents",
        "decoded_samples",
        "dropped_stale",
        "late_frames",
        "decode_requests",
        "loops",
    ] {
        let previous = totals.num_field(key).unwrap_or(0.0);
        let add = counters.num_field(key).unwrap_or(0.0);
        totals.set(key, previous + add);
    }
}

trait BoundsRect {
    fn bounds_rect(&self) -> windows::Win32::Foundation::RECT;
}

impl BoundsRect for OutputMapping {
    fn bounds_rect(&self) -> windows::Win32::Foundation::RECT {
        windows::Win32::Foundation::RECT {
            left: self.bounds.left,
            top: self.bounds.top,
            right: self.bounds.right,
            bottom: self.bounds.bottom,
        }
    }
}

fn primary_logical_work_width() -> i32 {
    unsafe {
        let mut wa = windows::Win32::Foundation::RECT::default();
        let ok = windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            windows::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA,
            0,
            Some(&mut wa as *mut _ as *mut std::ffi::c_void),
            windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok();
        let px_w = if ok && wa.right > wa.left {
            wa.right - wa.left
        } else {
            windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                windows::Win32::UI::WindowsAndMessaging::SM_CXSCREEN,
            )
        };
        let dc = windows::Win32::Graphics::Gdi::GetDC(None);
        let dpi = if !dc.0.is_null() {
            let d = windows::Win32::Graphics::Gdi::GetDeviceCaps(
                Some(dc),
                windows::Win32::Graphics::Gdi::LOGPIXELSX,
            );
            let _ = windows::Win32::Graphics::Gdi::ReleaseDC(None, dc);
            d.max(96)
        } else {
            96
        };
        ((i64::from(px_w.max(640)) * 96) / i64::from(dpi)) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::Controller;

    #[test]
    fn gpu_recovery_backoff_caps_at_2s() {
        assert_eq!(Controller::recovery_backoff_ms(0), 250);
        assert_eq!(Controller::recovery_backoff_ms(1), 500);
        assert_eq!(Controller::recovery_backoff_ms(2), 1000);
        assert_eq!(Controller::recovery_backoff_ms(3), 2000);
        assert_eq!(Controller::recovery_backoff_ms(10), 2000);
    }

    #[test]
    fn resource_pressure_reason_detection_matches_memory_and_budget() {
        assert!(Controller::is_resource_pressure_reason(
            "system low-memory state; static poster required Win32=0"
        ));
        assert!(Controller::is_resource_pressure_reason(
            "graphics budget exceeded; static poster required"
        ));
        assert!(Controller::is_resource_pressure_reason(
            "Allocation Budget exceeded"
        ));
        assert!(Controller::is_resource_pressure_reason(
            "Windows memory pressure notification"
        ));
        assert!(!Controller::is_resource_pressure_reason(
            "video could not start"
        ));
        assert!(!Controller::is_resource_pressure_reason(
            "device removed HRESULT=0x887A0005"
        ));
    }

    #[test]
    fn resource_retry_backoff_caps_at_30s() {
        assert_eq!(Controller::resource_retry_backoff_secs(0), 10);
        assert_eq!(Controller::resource_retry_backoff_secs(1), 15);
        assert_eq!(Controller::resource_retry_backoff_secs(2), 30);
        assert_eq!(Controller::resource_retry_backoff_secs(10), 30);
    }

    #[test]
    fn transient_gpu_reason_detection_is_case_insensitive() {
        assert!(Controller::is_transient_gpu_reason("gpu driver reset"));
        assert!(Controller::is_transient_gpu_reason("Swapchain Timeout"));
        assert!(Controller::is_transient_gpu_reason(
            "D3D11 device removed"
        ));
        assert!(Controller::is_transient_gpu_reason("presenter capacity"));
        assert!(!Controller::is_transient_gpu_reason("unsupported codec"));
    }

    #[test]
    fn fast_host_wait_delay_backs_off_to_15s_cap() {
        assert_eq!(Controller::fast_host_wait_delay(0).as_millis(), 25);
        assert_eq!(Controller::fast_host_wait_delay(4).as_millis(), 50);
        assert_eq!(Controller::fast_host_wait_delay(9).as_millis(), 150);
        assert_eq!(Controller::fast_host_wait_delay(16).as_millis(), 500);
        assert_eq!(Controller::fast_host_wait_delay(26).as_millis(), 2_000);
        assert_eq!(Controller::fast_host_wait_delay(36).as_millis(), 5_000);
        assert_eq!(Controller::fast_host_wait_delay(46).as_millis(), 15_000);
        assert_eq!(Controller::fast_host_wait_delay(200).as_millis(), 15_000);
    }

    #[test]
    fn auto_recovery_delay_scales_and_caps_at_30s() {
        assert_eq!(Controller::auto_recovery_delay(0).as_millis(), 250);
        assert_eq!(Controller::auto_recovery_delay(1).as_millis(), 500);
        assert_eq!(Controller::auto_recovery_delay(2).as_millis(), 1_000);
        assert_eq!(Controller::auto_recovery_delay(3).as_millis(), 2_000);
        assert_eq!(Controller::auto_recovery_delay(4).as_millis(), 5_000);
        assert_eq!(Controller::auto_recovery_delay(5).as_millis(), 10_000);
        assert_eq!(Controller::auto_recovery_delay(6).as_millis(), 30_000);
        assert_eq!(Controller::auto_recovery_delay(20).as_millis(), 30_000);
    }

    #[test]
    fn terminal_media_reason_only_blocks_unrecoverable_errors() {
        assert!(Controller::is_terminal_media_reason(
            "Choose an existing local media file"
        ));
        assert!(Controller::is_terminal_media_reason(
            "HDR / 10-bit video is unsupported"
        ));
        assert!(Controller::is_terminal_media_reason(
            "Unsupported decoded format change"
        ));
        assert!(!Controller::is_terminal_media_reason(
            "visible media read timeout"
        ));
        assert!(!Controller::is_terminal_media_reason(
            "targeted poster/host attachment: host: mapped host behind icons"
        ));
        assert!(!Controller::is_terminal_media_reason(
            "bounded loop seek HRESULT=3221225477"
        ));
    }

    #[test]
    fn auto_switch_slot_name_handles_off_theme_and_wraparound_schedules() {
        let mut behavior = litewall_core::settings::BehaviorSettings::default();
        assert_eq!(Controller::auto_switch_slot_name(&behavior, true, 12), "");

        behavior.auto_switch_mode = "theme".into();
        assert_eq!(
            Controller::auto_switch_slot_name(&behavior, true, 12),
            "light"
        );
        assert_eq!(
            Controller::auto_switch_slot_name(&behavior, false, 12),
            "dark"
        );

        behavior.auto_switch_mode = "schedule".into();
        behavior.day_hour = 7;
        behavior.night_hour = 19;
        assert_eq!(
            Controller::auto_switch_slot_name(&behavior, false, 7),
            "day"
        );
        assert_eq!(
            Controller::auto_switch_slot_name(&behavior, true, 19),
            "night"
        );
        assert_eq!(
            Controller::auto_switch_slot_name(&behavior, true, 3),
            "night"
        );

        // Wrap-around window (e.g. Day starts 20:00, Night starts 06:00)
        behavior.day_hour = 20;
        behavior.night_hour = 6;
        assert_eq!(
            Controller::auto_switch_slot_name(&behavior, false, 22),
            "day"
        );
        assert_eq!(
            Controller::auto_switch_slot_name(&behavior, true, 2),
            "day"
        );
        assert_eq!(
            Controller::auto_switch_slot_name(&behavior, true, 10),
            "night"
        );
    }

    #[test]
    fn hibernation_respects_keep_for_fullscreen_and_covered() {
        let mut cfg = super::Config::default();
        cfg.settings.behavior.fullscreen = "pause".into();
        cfg.settings.behavior.covered = "pause".into();
        assert!(Controller::config_fullscreen_pauses(&cfg));
        assert!(Controller::config_covered_pauses(&cfg));

        cfg.settings.behavior.fullscreen = "keep".into();
        cfg.settings.behavior.covered = "keep".into();
        assert!(!Controller::config_fullscreen_pauses(&cfg));
        assert!(!Controller::config_covered_pauses(&cfg));

        let mut a_keep = super::OutputAssignment::default();
        a_keep.settings.behavior.fullscreen = "keep".into();
        a_keep.settings.behavior.covered = "keep".into();
        let mut a_pause = super::OutputAssignment::default();
        a_pause.settings.behavior.fullscreen = "pause".into();
        a_pause.settings.behavior.covered = "pause".into();

        // Assignments override root settings: any "keep" prevents pausing/hibernating all outputs.
        cfg.settings.behavior.fullscreen = "pause".into();
        cfg.settings.behavior.covered = "pause".into();
        cfg.assignments = vec![a_keep, a_pause.clone()];
        assert!(!Controller::config_fullscreen_pauses(&cfg));
        assert!(!Controller::config_covered_pauses(&cfg));

        cfg.assignments = vec![a_pause];
        assert!(Controller::config_fullscreen_pauses(&cfg));
        assert!(Controller::config_covered_pauses(&cfg));
    }

    #[test]
    fn host_fallback_reason_reports_unready_output_mapping_distinctly() {
        assert_eq!(
            Controller::host_fallback_reason(true, true, "detected Explorer host structure"),
            "display output mapping is not ready yet"
        );
        assert_eq!(
            Controller::host_fallback_reason(false, false, ""),
            "desktop host structure is not ready or unsupported"
        );
        assert_eq!(
            Controller::host_fallback_reason(
                false,
                false,
                "desktop icon layer does not cover virtual screen bounds"
            ),
            "desktop icon layer does not cover virtual screen bounds"
        );
    }

    #[test]
    fn cycle_library_items_wraps_forward_and_backward() {
        let entries = vec![
            ("C:/wall1.mp4".into(), "C:/p1.png".into()),
            ("C:/wall2.jpg".into(), "C:/wall2.jpg".into()),
            ("C:/wall3.gif".into(), "C:/wall3.gif".into()),
        ];
        assert_eq!(
            Controller::cycle_library_items(&entries, "c:/WALL1.mp4", 1),
            Some(("C:/wall2.jpg".into(), "C:/wall2.jpg".into()))
        );
        assert_eq!(
            Controller::cycle_library_items(&entries, "C:/wall3.gif", 1),
            Some(("C:/wall1.mp4".into(), "C:/p1.png".into()))
        );
        assert_eq!(
            Controller::cycle_library_items(&entries, "C:/wall1.mp4", -1),
            Some(("C:/wall3.gif".into(), "C:/wall3.gif".into()))
        );
        assert_eq!(
            Controller::cycle_library_items(&entries, "C:/missing.mp4", 1),
            Some(("C:/wall1.mp4".into(), "C:/p1.png".into()))
        );
        assert_eq!(
            Controller::cycle_library_items(&entries, "C:/missing.mp4", -1),
            Some(("C:/wall3.gif".into(), "C:/wall3.gif".into()))
        );
        assert!(Controller::cycle_library_items(&[], "C:/a.mp4", 1).is_none());
        assert!(Controller::cycle_library_items(&entries[..1], "C:/wall1.mp4", 1).is_none());
    }

    #[test]
    fn collect_preload_neighbors_selects_adjacent_unique_items() {
        let items = vec![
            "C:/a.mp4".into(),
            "C:/b.jpg".into(),
            "C:/c.gif".into(),
            "C:/d.png".into(),
        ];
        let neighbors = Controller::collect_preload_neighbors(&items, "c:/b.jpg");
        assert_eq!(
            neighbors,
            vec![
                ("C:/c.gif".into(), "gif".into()),
                ("C:/a.mp4".into(), "video".into()),
            ]
        );
        // Wrap-around on 2-item list yields only 1 unique neighbor (not self).
        let two = vec!["C:/x.mp4".into(), "C:/y.png".into()];
        assert_eq!(
            Controller::collect_preload_neighbors(&two, "C:/x.mp4"),
            vec![("C:/y.png".into(), "image".into())]
        );
        assert!(Controller::collect_preload_neighbors(&two[..1], "C:/x.mp4").is_empty());
    }

    #[test]
    fn effective_hud_refresh_scales_under_adaptive_profile() {
        let mut settings = super::TaskbarHudSettings::default();
        settings.refresh_ms = 1000;

        let modern_profile = super::compute_adaptive_profile(
            super::HardwareTier::Modern,
            super::AdaptiveMode::Auto,
            0,
            false,
        );
        assert_eq!(
            Controller::effective_hud_settings_for(&settings, &modern_profile).refresh_ms,
            1000
        );

        let standard_profile = super::compute_adaptive_profile(
            super::HardwareTier::Standard,
            super::AdaptiveMode::Auto,
            0,
            false,
        );
        assert_eq!(
            Controller::effective_hud_settings_for(&settings, &standard_profile).refresh_ms,
            3000
        );

        let legacy_profile = super::compute_adaptive_profile(
            super::HardwareTier::Legacy,
            super::AdaptiveMode::Auto,
            0,
            false,
        );
        assert_eq!(
            Controller::effective_hud_settings_for(&settings, &legacy_profile).refresh_ms,
            5000
        );

        let quality_legacy = super::compute_adaptive_profile(
            super::HardwareTier::Legacy,
            super::AdaptiveMode::Quality,
            0,
            false,
        );
        assert_eq!(
            Controller::effective_hud_settings_for(&settings, &quality_legacy).refresh_ms,
            1000
        );
    }

    #[test]
    fn adaptive_directive_reflects_profile_and_boot_boost() {
        let profile = super::compute_adaptive_profile(
            super::HardwareTier::Legacy,
            super::AdaptiveMode::Auto,
            2,
            false,
        );
        let d = Controller::build_adaptive_directive(&profile, true);
        assert_eq!(d.render_scale_pct, profile.render_scale_pct);
        assert_eq!(d.max_swapchain_size, (1280, 720));
        assert_eq!(d.adaptive_fps_cap, profile.adaptive_fps_cap);
        assert!(!d.allow_crossfade);
        assert!(d.media_eco_qos);
        assert!(d.boot_boost);
    }

    #[test]
    fn select_lock_media_source_prefers_custom_file_and_falls_back_to_desktop() {
        let tmp = std::env::temp_dir().join(format!("litewall_lock_src_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let desk_vid = tmp.join("desk.mp4");
        let custom_vid = tmp.join("custom.mp4");
        let custom_img = tmp.join("custom.png");
        std::fs::write(&desk_vid, b"x").unwrap();
        std::fs::write(&custom_vid, b"y").unwrap();
        std::fs::write(&custom_img, b"z").unwrap();

        let mut cfg = super::Config::default();
        cfg.path = desk_vid.to_string_lossy().into_owned();
        cfg.poster = custom_img.to_string_lossy().into_owned();

        let mut ls = super::LockScreenSettings::default();
        ls.sync_source = "current".into();
        let chosen = Controller::select_lock_media_source(&ls, &cfg).expect("desktop fallback");
        assert_eq!(chosen.0, cfg.path);
        assert_eq!(chosen.1, "video");

        ls.sync_source = "custom".into();
        ls.custom_path = custom_vid.to_string_lossy().into_owned();
        ls.custom_poster = custom_img.to_string_lossy().into_owned();
        let chosen_custom =
            Controller::select_lock_media_source(&ls, &cfg).expect("custom lock video");
        assert_eq!(chosen_custom.0, ls.custom_path);
        assert_eq!(chosen_custom.1, "video");
        assert_eq!(chosen_custom.2, ls.custom_poster);

        ls.custom_path = tmp.join("missing.mp4").to_string_lossy().into_owned();
        let fallback = Controller::select_lock_media_source(&ls, &cfg).expect("fallback to desk");
        assert_eq!(fallback.0, cfg.path);

        // Per-monitor assignment fallback when global cfg.path is empty
        let mut per_mon_cfg = super::Config::default();
        per_mon_cfg.assignments.push(super::OutputAssignment {
            path: desk_vid.to_string_lossy().into_owned(),
            poster: custom_img.to_string_lossy().into_owned(),
            ..Default::default()
        });
        ls.sync_source = "current".into();
        let from_assign =
            Controller::select_lock_media_source(&ls, &per_mon_cfg).expect("assignment fallback");
        assert_eq!(from_assign.0, desk_vid.to_string_lossy());
        assert_eq!(from_assign.2, custom_img.to_string_lossy());

        // Still-image poster resolution when poster field is empty
        let mut img_cfg = super::Config::default();
        img_cfg.path = custom_img.to_string_lossy().into_owned();
        let resolved_img =
            Controller::resolve_lock_poster_path_for(&ls, &img_cfg).expect("image path poster");
        assert_eq!(resolved_img, custom_img);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn session_gate_fast_recheck_beats_locked_hibernation_grace() {
        use super::SessionGate;
        const {
            let locked_grace_us = 10_000_000i64;
            assert!(SessionGate::FAST_LOGON_RECHECK_US < locked_grace_us);
            assert!(SessionGate::IDLE_RECHECK_US < locked_grace_us);
            assert!(SessionGate::FAST_LOGON_RECHECK_US <= 1_000_000);
        }
    }

    #[test]
    fn desktop_policy_mask_retains_pause_while_lock_screen_active() {
        use super::{DESKTOP_COVERED, FULLSCREEN, PAUSED};
        assert_eq!(
            Controller::desktop_policy_mask_for(0, 0, true) & PAUSED,
            PAUSED
        );
        assert_eq!(
            Controller::desktop_policy_mask_for(0, FULLSCREEN, true),
            FULLSCREEN | PAUSED
        );
        assert_eq!(
            Controller::desktop_policy_mask_for(0, FULLSCREEN, false),
            FULLSCREEN
        );
        assert_eq!(
            Controller::desktop_policy_mask_for(DESKTOP_COVERED, 0, true),
            DESKTOP_COVERED | PAUSED
        );
    }

    #[test]
    fn find_linked_widget_preset_supports_items_object_and_legacy_array() {
        let obj = super::Json::parse(
            r#"{"items":[{"path":"C:\\Walls\\Night.mp4","widget_preset":"Minimal Dark"}]}"#,
        )
        .unwrap();
        assert_eq!(
            Controller::find_linked_widget_preset(&obj, "c:/Walls/night.mp4"),
            Some("Minimal Dark".into())
        );
        assert_eq!(
            Controller::find_linked_widget_preset(&obj, "C:\\Walls\\Other.mp4"),
            None
        );

        let legacy = super::Json::parse(
            r#"[{"path":"D:/Media/Day.mp4","widget_preset":"  Clean Day  "}]"#,
        )
        .unwrap();
        assert_eq!(
            Controller::find_linked_widget_preset(&legacy, "d:\\media\\day.mp4"),
            Some("Clean Day".into())
        );
    }

    #[test]
    fn hibernation_blocks_maximized_and_covered_when_poster_unverified() {
        use super::{Duration, HibernateTrigger, TargetHibernateFacts};

        let base = TargetHibernateFacts {
            ready: true,
            poster_verified: false,
            fullscreen_pauses: true,
            covered_pauses: true,
            fullscreen_inhibited: true,
            true_fullscreen: false,
            covered_certified: false,
        };
        assert_eq!(Controller::decide_active_hibernation(&[base], false), None);

        let mut max_verified = base;
        max_verified.poster_verified = true;
        assert_eq!(
            Controller::decide_active_hibernation(&[max_verified], false),
            Some((HibernateTrigger::VisibleDesktop, Duration::from_secs(8)))
        );

        let mut true_fs_unverified = base;
        true_fs_unverified.true_fullscreen = true;
        assert_eq!(
            Controller::decide_active_hibernation(&[true_fs_unverified], false),
            Some((HibernateTrigger::TrueFullscreen, Duration::from_secs(8)))
        );

        let mut covered_unverified = base;
        covered_unverified.fullscreen_inhibited = false;
        covered_unverified.covered_certified = true;
        assert_eq!(
            Controller::decide_active_hibernation(&[covered_unverified], false),
            None
        );

        let mut covered_verified = covered_unverified;
        covered_verified.poster_verified = true;
        assert_eq!(
            Controller::decide_active_hibernation(&[covered_verified], false),
            Some((HibernateTrigger::VisibleDesktop, Duration::from_secs(12)))
        );

        let visible_mon = TargetHibernateFacts {
            ready: true,
            poster_verified: true,
            fullscreen_pauses: true,
            covered_pauses: true,
            fullscreen_inhibited: false,
            true_fullscreen: false,
            covered_certified: false,
        };
        assert_eq!(
            Controller::decide_active_hibernation(&[max_verified, visible_mon], false),
            None
        );

        assert_eq!(
            Controller::decide_active_hibernation(&[max_verified, covered_verified], false),
            Some((HibernateTrigger::VisibleDesktop, Duration::from_secs(12)))
        );
    }

    #[test]
    fn resolve_fallback_poster_source_recovers_missing_poster_from_library_and_prepared() {
        let tmp = std::env::temp_dir().join(format!(
            "litewall_poster_heal_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let prepared = tmp.join("Prepared");
        let library_dir = tmp.join("Library");
        let posters = tmp.join("posters");
        std::fs::create_dir_all(&prepared).unwrap();
        std::fs::create_dir_all(&library_dir).unwrap();
        std::fs::create_dir_all(&posters).unwrap();

        let guid = "{FE548A3C-A4A5-4BBA-BDD0-E16D76D35452}";
        let orig_video = tmp.join("samurai.mp4");
        let prep_video = prepared.join(format!("samurai-lite-{guid}.mp4"));
        let prep_poster = prepared.join(format!("{guid}.png"));
        let missing_poster = posters.join(format!("poster-{guid}.png"));
        let lib_poster = library_dir.join("{11111111-1111-1111-1111-111111111111}.png");
        let static_img = tmp.join("mountain.png");

        std::fs::write(&orig_video, b"vid").unwrap();
        std::fs::write(&prep_video, b"vid").unwrap();
        std::fs::write(&prep_poster, b"png").unwrap();
        std::fs::write(&lib_poster, b"png").unwrap();
        std::fs::write(&static_img, b"img").unwrap();

        let mut item = super::Json::object();
        item.set("path", orig_video.to_string_lossy().to_string())
            .set("prepared_path", prep_video.to_string_lossy().to_string())
            .set("poster", lib_poster.to_string_lossy().to_string());
        let mut arr = super::Json::array();
        arr.push(item);
        let mut lib_doc = super::Json::object();
        lib_doc.set("items", arr);

        // Library lookup via exact path.
        assert_eq!(
            Controller::resolve_fallback_poster_source(
                &tmp,
                Some(&lib_doc),
                &orig_video.to_string_lossy(),
                &missing_poster.to_string_lossy(),
            ),
            Some(lib_poster.clone())
        );

        // Library lookup via prepared_path.
        assert_eq!(
            Controller::resolve_fallback_poster_source(
                &tmp,
                Some(&lib_doc),
                &prep_video.to_string_lossy(),
                &missing_poster.to_string_lossy(),
            ),
            Some(lib_poster)
        );

        // Stem fallback in Prepared/ when library doc is unavailable.
        assert_eq!(
            Controller::resolve_fallback_poster_source(
                &tmp,
                None,
                &prep_video.to_string_lossy(),
                &missing_poster.to_string_lossy(),
            ),
            Some(prep_poster)
        );

        // Static image/gif falls back directly to its own media path.
        assert_eq!(
            Controller::resolve_fallback_poster_source(
                &tmp,
                None,
                &static_img.to_string_lossy(),
                &missing_poster.to_string_lossy(),
            ),
            Some(static_img)
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn idle_trim_runs_once_and_respects_cooldown() {
        use super::should_run_idle_trim;
        // Fires once when entering deep idle with no active animation.
        assert!(should_run_idle_trim(true, false, false, None));
        // Does NOT fire while animating or when not in deep idle.
        assert!(!should_run_idle_trim(true, true, false, None));
        assert!(!should_run_idle_trim(false, false, false, None));
        // Does NOT re-fire after animation flickers while already trimmed in deep idle.
        assert!(!should_run_idle_trim(true, false, true, Some(500)));
        // Enforces 120s cooldown even after leaving and re-entering deep idle.
        assert!(!should_run_idle_trim(true, false, false, Some(0)));
        assert!(!should_run_idle_trim(true, false, false, Some(119)));
        assert!(should_run_idle_trim(true, false, false, Some(120)));
    }

    #[test]
    fn linked_widget_preset_only_applies_on_wallpaper_switch() {
        assert!(!Controller::should_apply_linked_widget_preset("", r"C:\Walls\a.mp4"));
        assert!(!Controller::should_apply_linked_widget_preset(r"C:\Walls\a.mp4", ""));
        assert!(!Controller::should_apply_linked_widget_preset(r"C:\Walls\a.mp4", r"C:\Walls\a.mp4"));
        assert!(!Controller::should_apply_linked_widget_preset(r"C:\Walls\a.mp4", r"c:\walls\A.mp4"));
        assert!(Controller::should_apply_linked_widget_preset(r"C:\Walls\a.mp4", r"C:\Walls\b.mp4"));
    }

    #[test]
    fn setting_change_classifier_isolates_work_area_from_theme_changed() {
        use super::{classify_setting_change_msg, QueuedMsg};
        assert!(matches!(
            classify_setting_change_msg(0x002F, 0),
            Some(QueuedMsg::WorkAreaChanged)
        ));
        assert!(matches!(
            classify_setting_change_msg(0, 0),
            Some(QueuedMsg::ThemeChanged)
        ));
        assert!(classify_setting_change_msg(0x0071, 0).is_none());
        let theme_w: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
        assert!(matches!(
            classify_setting_change_msg(0, theme_w.as_ptr() as isize),
            Some(QueuedMsg::ThemeChanged)
        ));
    }
}
