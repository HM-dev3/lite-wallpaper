//! Desktop layered-window manager (`DesktopWidgetsController`) hosting all 51 native widgets:
//! - Software Direct2D layered windows (`WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`)
//! - Strict `Lock in Place` (`WS_EX_TRANSPARENT` click-through on non-interactive widgets;
//!   interactive toggles/sliders/dock/calendar/media/spotlight work without accidental dragging)
//! - Smooth drag-to-move when unlocked + monitor work-area clamping + coordinate persistence
//! - Desktop Z-order (`above Progman/SHELLDLL_DefView, below normal app windows`, visible on `Win+D`)
//! - Adaptive per-widget refresh deadlines (`0%` CPU on silence/hidden/fullscreen/idle)
//! - Built-in `capture_all_widgets` offscreen live renderer + contact sheet exporter

use crate::dpi::{dpi_for_monitor, dpi_for_window};
use crate::imaging::save_png_from_bgra;
use crate::shell_icons::{shell_open, IconCache};
use crate::strings::to_wide;
use crate::taskbar::monitor_has_fullscreen;
use crate::telemetry::SystemTelemetry;
use crate::widget_providers::{
    dock_entry_to_radial, launch_dock_target, read_audio_and_quick_state, read_hardware_specs,
    read_power_snapshot, read_primary_display_mode, scan_fixed_drives, set_master_volume_pct,
    system_uptime_secs, toggle_desktop_icons, toggle_master_mute, toggle_mic_mute,
    toggle_power_saver_scheme, trigger_screenshot, trigger_sleep_display, AudioSpectrumWorker,
    AudioState, BrightnessController, DisplayInfo, DriveUsage, HardwareSpecs, MediaAction,
    MediaSessionWorker, NetFeedWorker, PhotoFrameCache, PingWorker, PowerAndBtSnapshot,
    SparklineHistory, SpotlightProvider, SpotlightResult, WorkerConsumer, SPECTRUM_BANDS,
};
use crate::widget_providers_v4::{
    list_audio_outputs, list_audio_sessions, open_drawer_path, read_clipboard_unicode,
    register_clipboard_listener, scan_drawer_folder, set_app_session_volume,
    set_default_audio_output, today_day_key, AmbientSynthWorker, AppAudioEntry, AudioOutputDevice,
    ClipboardVault, CpuCoreGridProvider, ExtendedNetWorker, FolderItem, ProcessEntry,
    ProcessMonitor, WidgetPersistentState,
};
use crate::widget_render::{
    base_widget_dimensions, render_widget, HitZone, PremulWidgetCanvas, WidgetAction, WidgetDib,
    WidgetRenderData,
};
use litewall_core::taskbar_hud::TelemetrySample;
use litewall_core::widgets::{
    compute_widget_auto_snap, eval_spotlight_math, find_catalog, format_math_result,
    parse_dock_entries, parse_sun_moon_param, SnapGuideLine, SnapRect, SunMoonParam,
    WidgetInstance, WidgetsSettings, CURATED_MINIMAL_QUOTES, WIDGET_CATALOG,
};
use litewall_core::{Json, Result};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetActiveWindow, SetCapture, SetFocus, TrackMouseEvent,
    TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, FindWindowW, GetClassNameW,
    GetCursorPos, GetForegroundWindow,
    GetTopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, LoadCursorW, PostMessageW, RegisterClassExW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, UpdateLayeredWindow, CS_DBLCLKS, GWLP_USERDATA,
    GWL_EXSTYLE, GW_HWNDNEXT, HWND_TOP, IDC_ARROW, MA_NOACTIVATE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, ULW_ALPHA,
    WA_INACTIVE, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCCREATE, WM_NCDESTROY,
    WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const WIDGET_WINDOW_CLASS: &str = "LiteWallDesktopWidget";
const SNAP_GUIDE_CLASS: &str = "LiteWallWidgetSnapGuide";
const BASE_EX_STYLE: u32 = WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;

#[derive(Default)]
struct SnapGuideOverlay {
    hwnd: HWND,
    dib: Option<WidgetDib>,
    visible: bool,
    last_bounds: (i32, i32, i32, i32),
}

impl SnapGuideOverlay {
    fn ensure_window(&mut self) -> bool {
        if !self.hwnd.0.is_null() && unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            return true;
        }
        static REG: OnceLock<bool> = OnceLock::new();
        let hinst = unsafe { GetModuleHandleW(None) }
            .map(|h| HINSTANCE(h.0))
            .unwrap_or_default();
        let cls_w = to_wide(SNAP_GUIDE_CLASS);
        let registered = *REG.get_or_init(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                hInstance: hinst,
                lpfnWndProc: Some(snap_guide_wnd_proc),
                lpszClassName: PCWSTR(cls_w.as_ptr()),
                ..Default::default()
            };
            unsafe { RegisterClassExW(&wc) != 0 }
        });
        if !registered {
            return false;
        }
        let ex = WS_EX_LAYERED.0
            | WS_EX_TRANSPARENT.0
            | WS_EX_TOOLWINDOW.0
            | WS_EX_NOACTIVATE.0
            | WS_EX_TOPMOST.0;
        let Ok(hwnd) = (unsafe {
            CreateWindowExW(
                windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(ex),
                PCWSTR(cls_w.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinst),
                None,
            )
        }) else {
            return false;
        };
        self.hwnd = hwnd;
        self.visible = false;
        true
    }

    fn show_guides(&mut self, guides: &[SnapGuideLine], work_area: SnapRect) {
        if guides.is_empty() || work_area.w <= 0 || work_area.h <= 0 {
            self.hide_and_release();
            return;
        }
        if !self.ensure_window() {
            return;
        }
        let bounds = (work_area.x, work_area.y, work_area.w, work_area.h);
        if self.last_bounds != bounds || self.dib.is_none() {
            self.dib = WidgetDib::new(work_area.w, work_area.h);
            self.last_bounds = bounds;
        }
        let Some(dib) = self.dib.as_mut() else {
            return;
        };
        dib.clear_transparent();
        let w = dib.width as usize;
        let h = dib.height as usize;
        let px = dib.bytes_mut();
        let put = |buf: &mut [u8], lx: i32, ly: i32, alpha: u8| {
            if lx >= 0 && ly >= 0 && (lx as usize) < w && (ly as usize) < h {
                let off = ((ly as usize) * w + (lx as usize)) * 4;
                if buf[off + 3] < alpha {
                    let v = alpha;
                    buf[off] = v;
                    buf[off + 1] = v;
                    buf[off + 2] = v;
                    buf[off + 3] = alpha;
                }
            }
        };
        let put_shadow = |buf: &mut [u8], lx: i32, ly: i32| {
            if lx >= 0 && ly >= 0 && (lx as usize) < w && (ly as usize) < h {
                let off = ((ly as usize) * w + (lx as usize)) * 4;
                if buf[off + 3] < 110 {
                    buf[off] = 0;
                    buf[off + 1] = 0;
                    buf[off + 2] = 0;
                    buf[off + 3] = 110;
                }
            }
        };
        for g in guides {
            if g.axis_x {
                let lx = g.pos - work_area.x;
                let y0 = (g.span_start - work_area.y).max(0);
                let y1 = (g.span_end - work_area.y).min(work_area.h - 1);
                for ly in y0..=y1 {
                    if ((ly - y0) % 11) < 6 {
                        put_shadow(px, lx - 1, ly);
                        put_shadow(px, lx + 1, ly);
                        put(px, lx, ly, 232);
                    }
                }
            } else {
                let ly = g.pos - work_area.y;
                let x0 = (g.span_start - work_area.x).max(0);
                let x1 = (g.span_end - work_area.x).min(work_area.w - 1);
                for lx in x0..=x1 {
                    if ((lx - x0) % 11) < 6 {
                        put_shadow(px, lx, ly - 1);
                        put_shadow(px, lx, ly + 1);
                        put(px, lx, ly, 232);
                    }
                }
            }
        }
        let src_pt = POINT { x: 0, y: 0 };
        let dst_pt = POINT {
            x: work_area.x,
            y: work_area.y,
        };
        let sz = SIZE {
            cx: work_area.w,
            cy: work_area.h,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&dst_pt),
                Some(&sz),
                Some(dib.dc),
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        };
        if !self.visible {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST),
                    work_area.x,
                    work_area.y,
                    work_area.w,
                    work_area.h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            self.visible = true;
        }
    }

    fn hide_and_release(&mut self) {
        if self.visible && !self.hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
        self.dib = None;
        self.last_bounds = (0, 0, 0, 0);
    }
}

impl Drop for SnapGuideOverlay {
    fn drop(&mut self) {
        self.hide_and_release();
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

unsafe extern "system" fn snap_guide_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[derive(Clone, Debug)]
enum WidgetWinInput {
    MouseMove { uid: String, x_px: i32, y_px: i32 },
    MouseLeave { uid: String },
    LeftDown { uid: String, x_px: i32, y_px: i32 },
    LeftUp { uid: String, x_px: i32, y_px: i32 },
    CaptureChanged { uid: String },
    KeyDown { uid: String, vk: u32 },
    Char { uid: String, ch: u16 },
    Deactivated { uid: String },
    ClipboardUpdate,
}

#[derive(Default)]
struct SharedEventSink {
    notify_hwnd: isize,
    notify_msg: u32,
    events: VecDeque<WidgetWinInput>,
}

struct WindowAtomPayload {
    uid: String,
    locked: AtomicBool,
    interactive: AtomicBool,
    spotlight_active: AtomicBool,
    dragging_now: AtomicBool,
    last_move_packed: AtomicU64,
    sink: Arc<Mutex<SharedEventSink>>,
}

struct WidgetWindow {
    hwnd: HWND,
    payload: *mut WindowAtomPayload,
    dib: Option<WidgetDib>,
    hits: Vec<HitZone>,
    last_sig: u64,
    last_render_at: Option<Instant>,
    visible: bool,
    last_px_rect: (i32, i32, i32, i32),
    last_dib_size: (i32, i32),
    last_spotlight_z: bool,
    current_dpi: u32,
    current_scale_pct: u16,

    hover_pt: Option<(f32, f32)>,
    hovered: bool,
    drag_start: Option<DragState>,
    slider_drag: Option<WidgetAction>,

    prev_hm: Option<(u32, u32)>,
    flip_started_at: Option<Instant>,

    focus_running: bool,
    focus_accum_sec: u32,
    focus_started_at: Option<Instant>,

    cal_year: i32,
    cal_month: u32,
    cal_custom: bool,

    photo_advance_requested: bool,
    last_photo_rotate_at: Option<Instant>,

    spotlight_active: bool,
    spotlight_query: String,
    spotlight_results: Vec<SpotlightResult>,
    spotlight_sel: usize,

    note_editing: bool,
    note_kind_is_quote: bool,
    note_draft: String,

    is_web_window: bool,
    web_host: Option<crate::webview::WebWidgetHost>,
    web_dir: String,
    last_web_bridge_at: Option<Instant>,
}

#[derive(Clone, Copy)]
struct DragState {
    start_cursor_x: i32,
    start_cursor_y: i32,
    start_win_x: i32,
    start_win_y: i32,
    dragging: bool,
}

impl WidgetWindow {
    fn destroy_win(&mut self) {
        if let Some(mut host) = self.web_host.take() {
            host.close();
        }
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
        if !self.payload.is_null() {
            unsafe {
                let _ = Box::from_raw(self.payload);
            }
            self.payload = std::ptr::null_mut();
        }
        self.dib = None;
        self.last_dib_size = (0, 0);
        self.visible = false;
    }
}

impl Drop for WidgetWindow {
    fn drop(&mut self) {
        self.destroy_win();
    }
}

pub struct DesktopWidgetsController {
    windows: HashMap<String, WidgetWindow>,
    snap_overlay: SnapGuideOverlay,
    sink: Arc<Mutex<SharedEventSink>>,
    canvas: PremulWidgetCanvas,

    sparkline: SparklineHistory,
    net_feed: NetFeedWorker,
    ping_worker: PingWorker,
    spectrum_worker: AudioSpectrumWorker,
    media_worker: MediaSessionWorker,
    spotlight_provider: SpotlightProvider,
    photo_cache: PhotoFrameCache,
    dock_icons: IconCache,
    brightness: BrightnessController,

    hw_specs: Option<HardwareSpecs>,
    last_sample: TelemetrySample,
    last_sample_at: Option<Instant>,
    drives_cache: Vec<DriveUsage>,
    drives_at: Option<Instant>,
    drives_filter: String,
    display_cache: DisplayInfo,
    display_at: Option<Instant>,
    power_cache: PowerAndBtSnapshot,
    power_at: Option<Instant>,
    audio_cache: AudioState,
    audio_at: Option<Instant>,

    pending_positions: HashMap<String, (i32, i32)>,
    pending_params: HashMap<String, String>,
    last_enabled: bool,
    wallpaper_is_light: bool,
    visible_count: u32,
    redraw_count: u64,
    last_fg_desktop: bool,
    last_insert_after: isize,
    force_z_refresh: bool,
    last_sync_at: Option<Instant>,
    last_sync_hm: Option<(u16, u16)>,
    retry_render_at: Option<Instant>,

    v4_state: WidgetPersistentState,
    v4_pomo_tick_at: Option<Instant>,
    v4_ext_net: ExtendedNetWorker,
    v4_ambient: AmbientSynthWorker,
    v4_clipboard: ClipboardVault,
    v4_clip_hwnds: HashSet<isize>,
    v4_proc_mon: ProcessMonitor,
    v4_cpu_cores: CpuCoreGridProvider,
    v4_app_sessions: Vec<AppAudioEntry>,
    v4_app_sessions_at: Option<Instant>,
    v4_audio_outputs: Vec<AudioOutputDevice>,
    v4_audio_outputs_at: Option<Instant>,
    v4_drawer_path: std::path::PathBuf,
    v4_drawer_title: String,
    v4_drawer_items: Vec<FolderItem>,
    v4_drawer_param: String,
    v4_drawer_at: Option<Instant>,
}

impl Default for DesktopWidgetsController {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopWidgetsController {
    pub fn new() -> Self {
        Self::with_shared_workers(MediaSessionWorker::new(), NetFeedWorker::new())
    }

    pub fn with_shared_workers(
        media_worker: MediaSessionWorker,
        net_feed: NetFeedWorker,
    ) -> Self {
        Self {
            windows: HashMap::new(),
            snap_overlay: SnapGuideOverlay::default(),
            sink: Arc::new(Mutex::new(SharedEventSink {
                notify_hwnd: 0,
                notify_msg: 0,
                events: VecDeque::with_capacity(64),
            })),
            canvas: PremulWidgetCanvas::new(),
            sparkline: SparklineHistory::default(),
            net_feed,
            ping_worker: PingWorker::new(),
            spectrum_worker: AudioSpectrumWorker::new(),
            media_worker,
            spotlight_provider: SpotlightProvider::default(),
            photo_cache: PhotoFrameCache::default(),
            dock_icons: IconCache::new(),
            brightness: BrightnessController::new(),
            hw_specs: None,
            last_sample: TelemetrySample::default(),
            last_sample_at: None,
            drives_cache: Vec::new(),
            drives_at: None,
            drives_filter: String::new(),
            display_cache: DisplayInfo::default(),
            display_at: None,
            power_cache: PowerAndBtSnapshot::default(),
            power_at: None,
            audio_cache: AudioState::default(),
            audio_at: None,
            pending_positions: HashMap::new(),
            pending_params: HashMap::new(),
            last_enabled: false,
            wallpaper_is_light: false,
            visible_count: 0,
            redraw_count: 0,
            last_fg_desktop: false,
            last_insert_after: 0,
            force_z_refresh: false,
            last_sync_at: None,
            last_sync_hm: None,
            retry_render_at: None,
            v4_state: WidgetPersistentState::load(),
            v4_pomo_tick_at: None,
            v4_ext_net: ExtendedNetWorker::new(),
            v4_ambient: AmbientSynthWorker::new(),
            v4_clipboard: ClipboardVault::default(),
            v4_clip_hwnds: HashSet::new(),
            v4_proc_mon: ProcessMonitor::default(),
            v4_cpu_cores: CpuCoreGridProvider::default(),
            v4_app_sessions: Vec::new(),
            v4_app_sessions_at: None,
            v4_audio_outputs: Vec::new(),
            v4_audio_outputs_at: None,
            v4_drawer_path: std::path::PathBuf::new(),
            v4_drawer_title: String::new(),
            v4_drawer_items: Vec::new(),
            v4_drawer_param: String::new(),
            v4_drawer_at: None,
        }
    }

    pub fn set_notify_target(&self, hwnd: HWND, msg: u32) {
        let mut s = self.sink.lock().unwrap();
        s.notify_hwnd = hwnd.0 as isize;
        s.notify_msg = msg;
    }

    pub fn invalidate_hardware_caches(&mut self) {
        self.power_at = None;
        self.drives_at = None;
        self.display_at = None;
        self.audio_at = None;
    }

    pub fn on_system_brightness_changed(&mut self, pct: u8) {
        let clamped = pct.min(100);
        self.brightness.sync_observed_pct(clamped);
        self.audio_cache.brightness_pct = clamped;
        self.audio_at = None;
        self.last_sync_at = None;
    }

    pub fn take_updates(&mut self, settings: &mut WidgetsSettings) -> bool {
        if self.pending_positions.is_empty() && self.pending_params.is_empty() {
            return false;
        }
        let mut changed = false;
        for w in &mut settings.widgets {
            if let Some(&(nx, ny)) = self.pending_positions.get(&w.uid) {
                if w.x != nx || w.y != ny {
                    w.x = nx;
                    w.y = ny;
                    changed = true;
                }
            }
            if let Some(np) = self.pending_params.get(&w.uid) {
                if &w.param != np {
                    w.param = np.clone();
                    changed = true;
                }
            }
        }
        self.pending_positions.clear();
        self.pending_params.clear();
        changed
    }

    pub fn release_surface_caches(&mut self) {
        self.canvas.release_surface_caches();
        for win in self.windows.values_mut() {
            if win.last_render_at.is_some()
                && !win.hovered
                && win.drag_start.is_none_or(|d| !d.dragging)
                && win.flip_started_at.is_none()
            {
                win.dib = None;
            }
        }
        if self.visible_count == 0 {
            self.photo_cache.release_stills();
        }
    }

    pub fn on_session_locked(&mut self) {
        self.v4_clipboard.clear_and_mask();
    }

    pub fn restore(&mut self) {
        self.snap_overlay.hide_and_release();
        self.windows.clear();
        self.canvas.release_surface_caches();
        self.photo_cache = PhotoFrameCache::default();
        self.dock_icons = IconCache::new();
        self.drives_cache.clear();
        self.drives_cache.shrink_to_fit();
        self.hw_specs = None;
        self.spectrum_worker.set_enabled(false);
        self.media_worker
            .set_enabled_for(WorkerConsumer::Widgets, false);
        self.ping_worker.configure(false, "1.1.1.1");
        self.net_feed
            .configure_for(WorkerConsumer::Widgets, false, "auto", false, "BTC,NVDA");
        self.v4_ambient.set_levels(false, 0, 0, 0);
        self.v4_ext_net.configure(None, None, None);
        self.v4_clip_hwnds.clear();
        self.v4_app_sessions.clear();
        self.v4_app_sessions_at = None;
        self.v4_audio_outputs.clear();
        self.v4_audio_outputs_at = None;
        self.v4_drawer_items.clear();
        self.v4_drawer_at = None;
        self.visible_count = 0;
        self.last_enabled = false;
        self.last_sync_at = None;
        self.last_sync_hm = None;
        self.retry_render_at = None;
    }

    pub fn set_wallpaper_is_light(&mut self, is_light: bool) {
        if self.wallpaper_is_light != is_light {
            self.wallpaper_is_light = is_light;
            self.last_sync_at = None;
        }
    }

    pub fn status_json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("enabled", self.last_enabled)
            .set("visible_count", f64::from(self.visible_count))
            .set("redraw_count", self.redraw_count as f64)
            .set("audio_reactive_active", self.spectrum_worker.is_active())
            .set("media_active", self.media_worker.info().active);
        obj
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        settings: &WidgetsSettings,
        telemetry: &mut SystemTelemetry,
        session_blocked: bool,
        light_theme: bool,
        wallpaper_fps: f32,
        wallpaper_state: &str,
        fg_is_desktop: bool,
        active_poster: &str,
        force_redraw: bool,
    ) {
        let z_order_refresh = fg_is_desktop != self.last_fg_desktop;
        self.last_fg_desktop = fg_is_desktop;

        // First drain any user interactions queued by widget window procs
        self.drain_inputs(settings);

        if !settings.any_active() || session_blocked {
            if session_blocked {
                self.v4_clipboard.clear_and_mask();
            }
            self.restore();
            return;
        }
        self.last_enabled = true;

        let active_kinds: HashSet<&str> = settings
            .widgets
            .iter()
            .filter(|w| w.enabled)
            .map(|w| w.kind.as_str())
            .collect();

        // Fullscreen gate check on primary monitor
        let own_pid = unsafe { GetCurrentProcessId() };
        let mon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let any_spotlight_active = self
            .windows
            .values()
            .any(|w| w.spotlight_active || w.note_editing);
        let is_fs = !any_spotlight_active && monitor_has_fullscreen(HWND::default(), mon, own_pid);
        if is_fs {
            for win in self.windows.values_mut() {
                if win.visible && !win.hwnd.0.is_null() {
                    if let Some(ref host) = win.web_host {
                        host.set_visible(false);
                    }
                    unsafe {
                        let _ = ShowWindow(win.hwnd, SW_HIDE);
                    }
                    win.visible = false;
                    win.dib = None;
                    win.last_dib_size = (0, 0);
                }
            }
            self.visible_count = 0;
            self.canvas.release_surface_caches();
            self.photo_cache.release_stills();
            self.last_sync_at = Some(Instant::now());
            return;
        }

        // Configure lazy background workers strictly for currently enabled widgets
        let mut weather_cities: Vec<String> = Vec::new();
        for w in settings.widgets.iter().filter(|w| w.enabled) {
            if w.kind == "nothing_weather" || w.kind == "smart_summary" {
                let q = if w.param.trim().is_empty() {
                    "auto".to_string()
                } else {
                    w.param.trim().to_string()
                };
                if !weather_cities
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(&q))
                {
                    weather_cities.push(q);
                }
            } else if w.kind == "sun_moon_arc" {
                match parse_sun_moon_param(&w.param) {
                    SunMoonParam::Auto => {
                        if !weather_cities.iter().any(|c| c.eq_ignore_ascii_case("auto")) {
                            weather_cities.push("auto".to_string());
                        }
                    }
                    SunMoonParam::City(city) => {
                        if !weather_cities
                            .iter()
                            .any(|c| c.eq_ignore_ascii_case(&city))
                        {
                            weather_cities.push(city);
                        }
                    }
                    SunMoonParam::Coords { .. } => {}
                }
            }
        }
        let need_ticker = active_kinds.contains("nothing_ticker");
        let ticker_syms = settings
            .widgets
            .iter()
            .find(|w| w.enabled && w.kind == "nothing_ticker")
            .map(|w| w.param.as_str())
            .unwrap_or("BTC,NVDA");
        self.net_feed.configure_for_cities(
            WorkerConsumer::Widgets,
            &weather_cities,
            need_ticker,
            ticker_syms,
        );

        let need_ping = active_kinds.contains("net_speed_ping");
        let ping_host = settings
            .widgets
            .iter()
            .find(|w| w.enabled && w.kind == "net_speed_ping")
            .map(|w| w.param.as_str())
            .unwrap_or("1.1.1.1");
        self.ping_worker.configure(need_ping, ping_host);

        let need_spectrum = active_kinds.contains("vis_bubble") || active_kinds.contains("monstercat_eq");
        self.spectrum_worker.set_enabled(need_spectrum);

        let need_media = active_kinds.contains("media_pill")
            || active_kinds.contains("vis_bubble")
            || active_kinds.contains("vinyl_player")
            || active_kinds.contains("lyrics_card")
            || settings
                .widgets
                .iter()
                .any(|w| w.enabled && w.visibility == "music");
        self.media_worker
            .set_enabled_for(WorkerConsumer::Widgets, need_media);

        // Phase 7 lazy providers (#50..=#69)
        if let Some(todo_w) = settings.widgets.iter().find(|w| w.enabled && w.kind == "todo_checklist") {
            self.v4_state.sync_todos_from_param(&todo_w.param);
        }
        if let Some(hab_w) = settings.widgets.iter().find(|w| w.enabled && w.kind == "habit_streak") {
            self.v4_state.sync_habits_from_param(&hab_w.param);
        }
        if active_kinds.contains("pomodoro_studio") && self.v4_state.pomo_running {
            let now = Instant::now();
            if let Some(prev) = self.v4_pomo_tick_at {
                let elapsed = now.saturating_duration_since(prev).as_secs() as u32;
                if elapsed > 0 {
                    self.v4_pomo_tick_at = Some(prev + Duration::from_secs(u64::from(elapsed)));
                    if self.v4_state.pomo_remaining_s <= elapsed {
                        let (work_m, brk_m) = pomo_minutes_for(settings);
                        self.v4_state.pomo_is_break = !self.v4_state.pomo_is_break;
                        self.v4_state.pomo_remaining_s =
                            (if self.v4_state.pomo_is_break { brk_m } else { work_m }) * 60;
                        self.v4_state.pomo_running = false;
                        self.v4_pomo_tick_at = None;
                    } else {
                        self.v4_state.pomo_remaining_s -= elapsed;
                    }
                }
            } else {
                self.v4_pomo_tick_at = Some(now);
            }
        } else {
            self.v4_pomo_tick_at = None;
        }
        if active_kinds.contains("ambient_mixer") {
            self.v4_ambient.set_levels(
                true,
                self.v4_state.ambient_rain,
                self.v4_state.ambient_brown,
                self.v4_state.ambient_wind,
            );
        } else {
            self.v4_ambient.set_levels(false, 0, 0, 0);
        }
        if active_kinds.contains("app_mixer")
            && self
                .v4_app_sessions_at
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.v4_app_sessions = list_audio_sessions(6);
            self.v4_app_sessions_at = Some(Instant::now());
        }
        if active_kinds.contains("audio_switcher")
            && self
                .v4_audio_outputs_at
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(4))
        {
            self.v4_audio_outputs = list_audio_outputs(5);
            self.v4_audio_outputs_at = Some(Instant::now());
        }
        if let Some(proc_w) = settings.widgets.iter().find(|w| w.enabled && w.kind == "process_monitor") {
            let sort_ram = self
                .pending_params
                .get(&proc_w.uid)
                .map(String::as_str)
                .unwrap_or(&proc_w.param)
                .trim()
                .eq_ignore_ascii_case("ram");
            let _ = self.v4_proc_mon.sample(sort_ram);
        }
        if active_kinds.contains("cpu_core_grid") {
            let _ = self.v4_cpu_cores.sample();
        }
        if let Some(drw_w) = settings.widgets.iter().find(|w| w.enabled && w.kind == "folder_drawer") {
            if self.v4_drawer_param != drw_w.param
                || self
                    .v4_drawer_at
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(10))
            {
                let (dir, items) = scan_drawer_folder(&drw_w.param, 5);
                self.v4_drawer_title = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Folder".into());
                self.v4_drawer_path = dir;
                self.v4_drawer_items = items;
                self.v4_drawer_param = drw_w.param.clone();
                self.v4_drawer_at = Some(Instant::now());
            }
        }
        if self
            .v4_clipboard
            .copied_flash_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.v4_clipboard.copied_flash_until = None;
        }
        let media_now = self.media_worker.info();
        let lyrics_req = if active_kinds.contains("lyrics_card")
            && media_now.active
            && !media_now.title.is_empty()
        {
            Some((media_now.title.as_str(), media_now.artist.as_str()))
        } else {
            None
        };
        let gh_user = settings
            .widgets
            .iter()
            .find(|w| w.enabled && w.kind == "github_heatmap")
            .map(|w| if w.param.trim().is_empty() { "HM-dev3" } else { w.param.trim() });
        let fx_param = settings
            .widgets
            .iter()
            .find(|w| w.enabled && w.kind == "currency_board")
            .map(|w| {
                if w.param.trim().is_empty() {
                    "USD:EUR,GBP,JPY,BTC"
                } else {
                    w.param.trim()
                }
            });
        self.v4_ext_net.configure(lyrics_req, gh_user, fx_param);

        // Poll only the hardware sensors needed by active widgets (shared SystemTelemetry!)
        let has_custom_web = active_kinds.contains("custom_web");
        let need_cpu = has_custom_web
            || active_kinds.iter().any(|k| {
                matches!(
                    *k,
                    "glass_pill_clock" | "nothing_twin_dials" | "smart_summary" | "orbital_telemetry"
                        | "sparkline_graph" | "thermal_power_pill" | "cpu_core_grid"
                )
            });
        let need_ghz = active_kinds.contains("thermal_power_pill");
        let need_ram = has_custom_web
            || active_kinds.iter().any(|k| {
                matches!(
                    *k,
                    "nothing_twin_dials" | "smart_summary" | "orbital_telemetry" | "sparkline_graph"
                )
            });
        let need_gpu = has_custom_web
            || active_kinds
                .iter()
                .any(|k| matches!(*k, "nothing_twin_dials" | "orbital_telemetry" | "sparkline_graph"));
        let need_net = has_custom_web
            || active_kinds.contains("net_speed_ping")
            || active_kinds.contains("sparkline_graph");

        if (need_cpu || need_ghz || need_ram || need_gpu || need_net)
            && self
                .last_sample_at
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(450))
        {
            self.last_sample =
                telemetry.sample_mask(need_cpu, need_ghz, need_ram, need_gpu, false, need_net, false);
            self.last_sample_at = Some(Instant::now());
            if active_kinds.contains("sparkline_graph") {
                self.sparkline.push(&self.last_sample);
            }
        }
        if active_kinds.contains("hw_spec_card") && self.hw_specs.is_none() {
            self.hw_specs = Some(read_hardware_specs(telemetry));
        }

        if let Some(drive_wgt) = settings.widgets.iter().find(|w| w.enabled && w.kind == "drive_vaults") {
            let filter = drive_wgt.param.clone();
            if self.drives_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
                || self.drives_filter != filter
            {
                self.drives_filter = filter.clone();
                self.drives_cache = scan_fixed_drives(&filter);
                self.drives_at = Some(Instant::now());
            }
        }

        if active_kinds.contains("display_fps_badge")
            && self.display_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.display_cache = read_primary_display_mode();
            self.display_at = Some(Instant::now());
        }

        let need_bt = active_kinds.contains("battery_ring");
        let need_battery_gate = settings
            .widgets
            .iter()
            .any(|w| w.enabled && w.visibility == "battery");
        let need_power = need_bt
            || need_battery_gate
            || active_kinds.contains("glass_pill_clock")
            || active_kinds.contains("thermal_power_pill")
            || active_kinds.contains("control_center");
        if need_power && self.power_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(4)) {
            self.power_cache = read_power_snapshot(need_bt);
            self.power_at = Some(Instant::now());
        }

        if (active_kinds.contains("nothing_toggles") || active_kinds.contains("control_center"))
            && self.audio_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.brightness.refresh();
            self.audio_cache = read_audio_and_quick_state(&self.brightness);
            self.audio_at = Some(Instant::now());
        }

        // Remove disabled or deleted widget windows
        let keep_uids: HashSet<String> = settings
            .widgets
            .iter()
            .filter(|w| w.enabled)
            .map(|w| w.uid.clone())
            .collect();
        self.windows.retain(|uid, _| keep_uids.contains(uid));

        let lt = unsafe { GetLocalTime() };
        let st = unsafe { GetSystemTime() };
        let uptime_secs = system_uptime_secs();
        let net_info = telemetry.net_adapter_info();
        let ping_ms = self.ping_worker.last_ms();
        let media_info = self.media_worker.info();
        let spec_active = self.spectrum_worker.is_active();
        let spectrum_bands = if spec_active {
            self.spectrum_worker.bands()
        } else {
            [0.0; SPECTRUM_BANDS]
        };

        let lyrics_lines = if active_kinds.contains("lyrics_card") {
            self.v4_ext_net.lyrics_lines()
        } else {
            Vec::new()
        };
        let github_cells = if active_kinds.contains("github_heatmap") {
            self.v4_ext_net.github_cells()
        } else {
            Vec::new()
        };
        let fx_rates = if active_kinds.contains("currency_board") {
            self.v4_ext_net.fx_rates()
        } else {
            Vec::new()
        };
        let clips_vec: Vec<String> = if active_kinds.contains("clipboard_vault") {
            self.v4_clipboard.clips.iter().cloned().collect()
        } else {
            Vec::new()
        };
        let clip_flash = self.v4_clipboard.copied_flash_until.is_some();

        let existing_hwnds: HashSet<isize> =
            self.windows.values().map(|w| w.hwnd.0 as isize).collect();
        let (insert_after, desktop_top) = desktop_insert_after(&existing_hwnds);
        let insert_after_raw = insert_after.0 as isize;
        let insert_after_changed = insert_after_raw != self.last_insert_after;
        self.last_insert_after = insert_after_raw;
        let force_z_refresh = std::mem::take(&mut self.force_z_refresh);
        let mut visible_now = 0u32;
        let mut any_render_failed = false;

        for inst in &settings.widgets {
            if !inst.enabled {
                continue;
            }
            let Some(entry) = find_catalog(&inst.kind) else {
                continue;
            };
            let cond_visible = match inst.visibility.as_str() {
                "music" => media_info.active && media_info.playing,
                "battery" => self.power_cache.has_battery && !self.power_cache.ac_online,
                _ => true,
            };
            if !cond_visible {
                if let Some(win) = self.windows.get_mut(&inst.uid) {
                    if win.visible && !win.hwnd.0.is_null() {
                        unsafe {
                            let _ = ShowWindow(win.hwnd, SW_HIDE);
                        }
                        win.visible = false;
                        win.dib = None;
                        win.last_dib_size = (0, 0);
                    }
                }
                continue;
            }
            let effective_locked = settings.global_locked || inst.locked;
            let eff_inst = if let Some(ov_param) = self.pending_params.get(&inst.uid) {
                let mut copy = inst.clone();
                copy.param = ov_param.clone();
                copy
            } else {
                inst.clone()
            };
            let (eff_x, eff_y) = self
                .pending_positions
                .get(&eff_inst.uid)
                .copied()
                .unwrap_or((eff_inst.x, eff_inst.y));

            if !self.windows.contains_key(&eff_inst.uid) {
                if desktop_owner_window().is_none() {
                    // Defer creating widget HWNDs until Progman exists so widgets are always
                    // owned by the desktop shell (preserves Win+D and prevents boot Z-order pops).
                    continue;
                }
                let is_web = eff_inst.kind == "custom_web";
                if let Some(win) = create_widget_window(
                    &eff_inst.uid,
                    effective_locked,
                    entry.interactive,
                    is_web,
                    &self.sink,
                    i32::from(lt.wYear),
                    u32::from(lt.wMonth),
                ) {
                    self.windows.insert(eff_inst.uid.clone(), win);
                } else {
                    continue;
                }
            }

            let Some(win) = self.windows.get_mut(&eff_inst.uid) else {
                continue;
            };

            if eff_inst.kind == "clipboard_vault" {
                let hval = win.hwnd.0 as isize;
                if self.v4_clip_hwnds.insert(hval) {
                    let _ = register_clipboard_listener(win.hwnd);
                    self.v4_clipboard.capture_from_os();
                }
            }

            // Update atomic flags used inside wndproc
            let wants_keyboard = should_accept_keyboard_input(win.spotlight_active, win.note_editing);
            if !win.payload.is_null() {
                unsafe {
                    (*win.payload).locked.store(effective_locked, Ordering::Release);
                    (*win.payload)
                        .interactive
                        .store(entry.interactive, Ordering::Release);
                    (*win.payload)
                        .spotlight_active
                        .store(wants_keyboard, Ordering::Release);
                }
            }
            apply_window_ex_style(
                win.hwnd,
                effective_locked && !entry.interactive,
                wants_keyboard,
                win.is_web_window,
            );

            if win.is_web_window {
                let dir_str = eff_inst.param.trim().to_string();
                let dir_path = std::path::Path::new(&dir_str);
                let Ok(manifest) = litewall_core::widgets::parse_custom_widget_manifest(dir_path) else {
                    if let Some(ref host) = win.web_host {
                        host.set_visible(false);
                    }
                    if win.visible && !win.hwnd.0.is_null() {
                        unsafe { let _ = ShowWindow(win.hwnd, SW_HIDE); }
                        win.visible = false;
                    }
                    continue;
                };
                let dpi = if win.visible {
                    dpi_for_window(win.hwnd)
                } else {
                    let target_pt = POINT { x: eff_x + 48, y: eff_y + 32 };
                    let target_mon = unsafe { MonitorFromPoint(target_pt, MONITOR_DEFAULTTONEAREST) };
                    dpi_for_monitor(target_mon).unwrap_or_else(|| dpi_for_window(win.hwnd))
                };
                let dpi_scale = dpi as f32 / 96.0;
                let total_scale = dpi_scale * (f32::from(eff_inst.scale_pct.clamp(60, 200)) / 100.0);
                let w_px = (f32::from(manifest.width) * total_scale).round().max(64.0) as i32;
                let h_px = (f32::from(manifest.height) * total_scale).round().max(48.0) as i32;
                let drag_h = if effective_locked {
                    0
                } else {
                    (18.0 * dpi_scale).round() as i32
                };
                let win_h = h_px + drag_h;
                let (mut x_px, mut y_px) = (
                    (eff_x as f32 * dpi_scale).round() as i32,
                    (eff_y as f32 * dpi_scale).round() as i32,
                );
                let clamped = clamp_to_monitor_work_area(x_px, y_px, w_px, win_h);
                x_px = clamped.0;
                y_px = clamped.1;
                let px_rect = (x_px, y_px, w_px, win_h);
                if !win.visible || win.last_px_rect != px_rect || z_order_refresh || force_z_refresh || insert_after_changed {
                    unsafe {
                        let _ = SetWindowPos(
                            win.hwnd,
                            Some(insert_after),
                            x_px,
                            y_px,
                            w_px,
                            win_h,
                            SWP_NOACTIVATE | if !win.visible { SWP_SHOWWINDOW } else { Default::default() },
                        );
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(
                            Some(win.hwnd),
                            None,
                            false,
                        );
                    }
                    win.visible = true;
                    win.last_px_rect = px_rect;
                }
                let web_bounds = RECT { left: 0, top: drag_h, right: w_px, bottom: win_h };
                if win.web_dir != dir_str || win.web_host.is_none() {
                    if let Some(mut old) = win.web_host.take() {
                        old.close();
                    }
                    if let Ok(host) = crate::webview::WebWidgetHost::create(
                        win.hwnd,
                        web_bounds,
                        &eff_inst.uid,
                        dir_path,
                        &manifest.entry_rel,
                    ) {
                        win.web_host = Some(host);
                        win.web_dir = dir_str;
                        win.last_web_bridge_at = None;
                    }
                }
                if let Some(ref mut host) = win.web_host {
                    host.poll_init();
                    host.resize(web_bounds);
                    host.set_visible(true);
                    if win.last_web_bridge_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                        win.last_web_bridge_at = Some(Instant::now());
                        let mut b = Json::object();
                        b.set("cpu", f64::from(self.last_sample.cpu_pct))
                            .set("ram", f64::from(self.last_sample.ram_pct))
                            .set("gpu", f64::from(self.last_sample.gpu_pct))
                            .set("netDown", self.last_sample.net_down_bps / 1024.0)
                            .set("netUp", self.last_sample.net_up_bps / 1024.0)
                            .set("time", format!("{:02}:{:02}", lt.wHour, lt.wMinute))
                            .set("date", format!("{:04}-{:02}-{:02}", lt.wYear, lt.wMonth, lt.wDay))
                            .set("mediaTitle", media_info.title.clone())
                            .set("mediaArtist", media_info.artist.clone())
                            .set("mediaPlaying", media_info.playing)
                            .set("lightWallpaper", self.wallpaper_is_light);
                        host.push_bridge_json(&b.dump());
                    }
                }
                visible_now += 1;
                continue;
            }

            // Flip clock animation check
            let hm = (u32::from(lt.wHour), u32::from(lt.wMinute));
            if eff_inst.kind == "flip_clock" {
                if let Some(prev) = win.prev_hm {
                    if prev != hm {
                        win.flip_started_at = Some(Instant::now());
                    }
                }
                win.prev_hm = Some(hm);
            }
            let flip_anim_t = if let Some(started) = win.flip_started_at {
                let el = started.elapsed().as_secs_f32() / 0.26;
                if el >= 1.0 {
                    win.flip_started_at = None;
                    1.0
                } else {
                    el
                }
            } else {
                1.0
            };

            if !win.cal_custom {
                win.cal_year = i32::from(lt.wYear);
                win.cal_month = u32::from(lt.wMonth);
            }

            // Focus timer computation
            let focus_elapsed_sec = if win.focus_running {
                win.focus_accum_sec
                    + win
                        .focus_started_at
                        .map(|t| t.elapsed().as_secs() as u32)
                        .unwrap_or(0)
            } else {
                win.focus_accum_sec
            };

            // Dock icons & Photo frame caching
            let mut dock_stills = Vec::new();
            if eff_inst.kind == "app_dock" {
                for (i, d) in parse_dock_entries(&eff_inst.param).iter().enumerate() {
                    let ri = dock_entry_to_radial(i, &d.label, &d.target);
                    dock_stills.push(self.dock_icons.get_or_load(&ri));
                }
            }
            let (photo_caption, photo_still) = if eff_inst.kind == "photo_frame" {
                let auto_adv = win
                    .last_photo_rotate_at
                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(300));
                if auto_adv || win.photo_advance_requested || win.last_photo_rotate_at.is_none() {
                    win.last_photo_rotate_at = Some(Instant::now());
                }
                let adv = std::mem::take(&mut win.photo_advance_requested) || auto_adv;
                self.photo_cache
                    .get_photo(&eff_inst.param, active_poster, adv)
            } else {
                (String::new(), None)
            };

            let wd = if eff_inst.kind == "sun_moon_arc" {
                match parse_sun_moon_param(&eff_inst.param) {
                    SunMoonParam::Auto => self.net_feed.weather("auto"),
                    SunMoonParam::City(ref city) => self.net_feed.weather(city),
                    SunMoonParam::Coords { .. } => None,
                }
            } else {
                self.net_feed.weather(&eff_inst.param)
            };
            let tickers = if eff_inst.kind == "nothing_ticker" {
                self.net_feed.tickers(&eff_inst.param)
            } else {
                Vec::new()
            };
            let hw_ref = self.hw_specs.as_ref();
            let empty_hw = HardwareSpecs::default();

            let rdata = WidgetRenderData {
                year: i32::from(lt.wYear),
                month: u32::from(lt.wMonth),
                day: u32::from(lt.wDay),
                dow: u32::from(lt.wDayOfWeek),
                hour24: u32::from(lt.wHour),
                minute: u32::from(lt.wMinute),
                second: u32::from(lt.wSecond),
                utc_hour24: u32::from(st.wHour),
                utc_minute: u32::from(st.wMinute),
                flip_anim_t,
                sample: &self.last_sample,
                sparkline: &self.sparkline,
                hw_specs: hw_ref.unwrap_or(&empty_hw),
                uptime_secs,
                net_info: &net_info,
                ping_ms,
                drives: &self.drives_cache,
                display: &self.display_cache,
                wallpaper_fps,
                wallpaper_state,
                power: &self.power_cache,
                audio: &self.audio_cache,
                weather: wd.as_ref(),
                tickers: &tickers,
                media: &media_info,
                spectrum: &spectrum_bands,
                spectrum_active: spec_active,
                focus_elapsed_sec,
                focus_running: win.focus_running,
                cal_year: win.cal_year,
                cal_month: win.cal_month,
                photo_caption: &photo_caption,
                photo_still: photo_still.as_ref(),
                dock_icons: &dock_stills,
                spotlight_active: win.spotlight_active,
                spotlight_query: &win.spotlight_query,
                spotlight_results: &win.spotlight_results,
                spotlight_sel: win.spotlight_sel,
                light_theme,
                wallpaper_is_light: self.wallpaper_is_light,
                is_hovered: win.hovered,
                is_dragging: win.drag_start.is_some_and(|d| d.dragging),
                effective_locked,
                hover_pt: win.hover_pt,
                todo_items: &self.v4_state.todo_items,
                sticky_text: &self.v4_state.sticky_text,
                note_editing: win.note_editing,
                note_draft: &win.note_draft,
                habit_masks: &self.v4_state.habit_masks,
                pomo_remaining_s: self.v4_state.pomo_remaining_s,
                pomo_running: self.v4_state.pomo_running,
                pomo_is_break: self.v4_state.pomo_is_break,
                quote_index: self.v4_state.quote_index,
                lyrics_lines: &lyrics_lines,
                app_sessions: &self.v4_app_sessions,
                audio_outputs: &self.v4_audio_outputs,
                clips: &clips_vec,
                clip_copied_flash: clip_flash,
                clip_masked: self.v4_clipboard.masked,
                clip_paused: self.v4_clipboard.paused,
                processes: &self.v4_proc_mon.entries,
                github_cells: &github_cells,
                cpu_cores: &self.v4_cpu_cores.cores_pct,
                drawer_title: &self.v4_drawer_title,
                drawer_items: &self.v4_drawer_items,
                ambient_levels: (
                    self.v4_state.ambient_rain,
                    self.v4_state.ambient_brown,
                    self.v4_state.ambient_wind,
                ),
                fx_rates: &fx_rates,
            };

            let dpi = if win.visible {
                dpi_for_window(win.hwnd)
            } else {
                // Resolve target monitor DPI before the initial placement so mixed-DPI
                // secondary monitors don't drift on restart (issue #90).
                let target_pt = POINT {
                    x: eff_x + 48,
                    y: eff_y + 32,
                };
                let target_mon = unsafe { MonitorFromPoint(target_pt, MONITOR_DEFAULTTONEAREST) };
                dpi_for_monitor(target_mon).unwrap_or_else(|| dpi_for_window(win.hwnd))
            };
            win.current_dpi = dpi;
            win.current_scale_pct = eff_inst.scale_pct;
            let dpi_scale = dpi as f32 / 96.0;
            let user_scale = f32::from(eff_inst.scale_pct.clamp(70, 180)) / 100.0;
            let total_scale = dpi_scale * user_scale;
            let (base_w, base_h) = base_widget_dimensions(&eff_inst, &rdata);
            let w_px = (base_w * total_scale).round().max(32.0) as i32;
            let h_px = (base_h * total_scale).round().max(24.0) as i32;

            let (mut x_px, mut y_px) = if win.drag_start.is_some_and(|d| d.dragging) {
                let mut rc = RECT::default();
                let _ = unsafe { GetWindowRect(win.hwnd, &mut rc) };
                (rc.left, rc.top)
            } else {
                (
                    (eff_x as f32 * dpi_scale).round() as i32,
                    (eff_y as f32 * dpi_scale).round() as i32,
                )
            };
            let clamped = clamp_to_monitor_work_area(x_px, y_px, w_px, h_px);
            x_px = clamped.0;
            y_px = clamped.1;

            let sig = compute_widget_sig(
                &eff_inst,
                entry.interactive,
                &rdata,
                w_px,
                h_px,
                dpi,
                self.net_feed.generation(),
                self.ping_worker.generation(),
                self.media_worker.generation(),
            );

            let size_changed = win.last_dib_size != (w_px, h_px);
            let need_redraw = force_redraw || size_changed || !win.visible || sig != win.last_sig;

            if need_redraw {
                if size_changed || win.dib.is_none() {
                    win.dib = WidgetDib::new(w_px, h_px);
                    win.last_dib_size = if win.dib.is_some() {
                        (w_px, h_px)
                    } else {
                        (0, 0)
                    };
                }
                if let Some(dib) = &win.dib {
                    if self.canvas.begin(dib, total_scale) {
                        win.hits = render_widget(&mut self.canvas, &eff_inst, base_w, base_h, &rdata);
                        self.canvas.end();

                        let src_pt = POINT { x: 0, y: 0 };
                        let dst_pt = POINT { x: x_px, y: y_px };
                        let sz = SIZE {
                            cx: w_px,
                            cy: h_px,
                        };
                        let blend = BLENDFUNCTION {
                            BlendOp: AC_SRC_OVER as u8,
                            BlendFlags: 0,
                            SourceConstantAlpha: 255,
                            AlphaFormat: AC_SRC_ALPHA as u8,
                        };
                        let ok = unsafe {
                            UpdateLayeredWindow(
                                win.hwnd,
                                None,
                                Some(&dst_pt),
                                Some(&sz),
                                Some(dib.dc),
                                Some(&src_pt),
                                COLORREF(0),
                                Some(&blend),
                                ULW_ALPHA,
                            )
                        }
                        .is_ok();
                        if ok {
                            win.last_sig = sig;
                            win.last_render_at = Some(Instant::now());
                            self.redraw_count = self.redraw_count.wrapping_add(1);
                        } else {
                            any_render_failed = true;
                        }
                    } else {
                        any_render_failed = true;
                    }
                } else {
                    any_render_failed = true;
                }
            }

            let px_rect = (x_px, y_px, w_px, h_px);
            let behind_desktop = desktop_top.is_some_and(|dt| is_window_behind_target(win.hwnd, dt));
            let wants_top_z = should_accept_keyboard_input(win.spotlight_active, win.note_editing);
            let need_z_or_pos = !win.visible
                || z_order_refresh
                || force_z_refresh
                || insert_after_changed
                || behind_desktop
                || win.last_px_rect != px_rect
                || win.last_spotlight_z != wants_top_z;
            if need_z_or_pos {
                let target_z = if wants_top_z {
                    HWND_TOP
                } else {
                    insert_after
                };
                unsafe {
                    let _ = SetWindowPos(
                        win.hwnd,
                        Some(target_z),
                        x_px,
                        y_px,
                        w_px,
                        h_px,
                        SWP_NOACTIVATE | if !win.visible { SWP_SHOWWINDOW } else { Default::default() },
                    );
                }
                win.visible = true;
                win.last_px_rect = px_rect;
                win.last_spotlight_z = wants_top_z;
            }
            visible_now += 1;
        }

        // Release large backing DIB RAM on settled widgets (keep small <256 KB DIBs for
        // minute-aligned clocks so they don't fault a fresh CreateDIBSection every 60 seconds).
        for win in self.windows.values_mut() {
            let (dw, dh) = win.last_dib_size;
            let dib_bytes = (dw.max(0) as u64) * (dh.max(0) as u64) * 4;
            if dib_bytes >= 256 * 1024
                && win.visible
                && !win.hovered
                && win.drag_start.is_none_or(|d| !d.dragging)
                && win.flip_started_at.is_none()
                && win
                    .last_render_at
                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(15))
            {
                win.dib = None;
            }
        }

        self.visible_count = visible_now;
        self.last_sync_at = Some(Instant::now());
        if any_render_failed {
            self.retry_render_at = Some(Instant::now() + Duration::from_millis(250));
        } else {
            self.retry_render_at = None;
            self.last_sync_hm = Some((lt.wHour, lt.wMinute));
        }
    }

    pub fn next_deadline(&self, settings: &WidgetsSettings, session_blocked: bool) -> Option<Instant> {
        if !settings.any_active() || session_blocked {
            return None;
        }
        let Some(base) = self.last_sync_at else {
            return Some(Instant::now());
        };
        if self.visible_count == 0 {
            return Some(base + Duration::from_millis(3000));
        }

        let mut min_periodic_ms: Option<u64> = None;
        let mut push_ms = |ms: u64| {
            min_periodic_ms = Some(min_periodic_ms.map_or(ms, |cur| cur.min(ms)));
        };
        let mut has_minute_aligned = false;

        for w in &settings.widgets {
            if !w.enabled {
                continue;
            }
            if let Some(win) = self.windows.get(&w.uid) {
                if win.flip_started_at.is_some() {
                    push_ms(28);
                    continue;
                }
                if win.focus_running {
                    push_ms(1000);
                }
            }
            match w.kind.as_str() {
                "vis_bubble" | "monstercat_eq" => {
                    if self.spectrum_worker.is_active() {
                        push_ms(33);
                    }
                }
                "swiss_analog" | "nothing_twin_dials" | "orbital_telemetry" | "sparkline_graph"
                | "net_speed_ping" | "thermal_power_pill" | "display_fps_badge" | "smart_summary"
                | "binary_clock" | "cpu_core_grid" => {
                    push_ms(1000);
                }
                "pomodoro_studio" => {
                    if self.v4_state.pomo_running {
                        push_ms(1000);
                    }
                }
                "media_pill" | "vinyl_player" | "lyrics_card" => {
                    if self.media_worker.info().playing {
                        push_ms(900);
                    } else {
                        push_ms(2000);
                    }
                }
                "control_center" | "nothing_toggles" | "app_mixer" | "process_monitor" => {
                    push_ms(2000);
                }
                "audio_switcher" => {
                    push_ms(4000);
                }
                "clipboard_vault" => {
                    if self.v4_clipboard.copied_flash_until.is_some() {
                        push_ms(300);
                    }
                }
                "folder_drawer" => {
                    push_ms(10_000);
                }
                "battery_ring" | "hw_spec_card" => {
                    push_ms(5000);
                }
                "drive_vaults" => {
                    push_ms(30_000);
                }
                _ => {
                    has_minute_aligned = true;
                }
            }
        }

        let mut out = min_periodic_ms.map(|ms| base + Duration::from_millis(ms));
        if let Some(retry_at) = self.retry_render_at {
            out = Some(out.map_or(retry_at, |cur| cur.min(retry_at)));
        }
        if has_minute_aligned {
            let lt = unsafe { GetLocalTime() };
            if self.last_sync_hm != Some((lt.wHour, lt.wMinute)) {
                return Some(Instant::now());
            }
            let secs_left = (60u64).saturating_sub(u64::from(lt.wSecond)).max(1);
            let minute_due = Instant::now() + Duration::from_millis(secs_left * 1000 + 50);
            out = Some(out.map_or(minute_due, |cur| cur.min(minute_due)));
        }
        out
    }

    fn drain_inputs(&mut self, settings: &WidgetsSettings) {
        let events: Vec<WidgetWinInput> = {
            let mut s = self.sink.lock().unwrap();
            s.events.drain(..).collect()
        };
        for ev in events {
            match ev {
                WidgetWinInput::MouseMove { uid, x_px, y_px } => {
                    self.handle_mouse_move(settings, &uid, x_px, y_px);
                }
                WidgetWinInput::MouseLeave { uid } => {
                    if let Some(win) = self.windows.get_mut(&uid) {
                        win.hovered = false;
                        win.hover_pt = None;
                    }
                }
                WidgetWinInput::LeftDown { uid, x_px, y_px } => {
                    let inst = settings.widgets.iter().find(|w| w.uid == uid);
                    let eff_locked = settings.global_locked || inst.is_some_and(|w| w.locked);
                    self.handle_left_down(&uid, x_px, y_px, eff_locked);
                }
                WidgetWinInput::LeftUp { uid, x_px, y_px } => {
                    self.handle_left_up(settings, &uid, x_px, y_px);
                }
                WidgetWinInput::CaptureChanged { uid } => {
                    if let Some(win) = self.windows.get_mut(&uid) {
                        win.drag_start = None;
                        win.slider_drag = None;
                    }
                    self.snap_overlay.hide_and_release();
                }
                WidgetWinInput::KeyDown { uid, vk } => {
                    self.handle_key_down(&uid, vk);
                }
                WidgetWinInput::Char { uid, ch } => {
                    self.handle_char(&uid, ch);
                }
                WidgetWinInput::Deactivated { uid } => {
                    let was_note = self
                        .windows
                        .get(&uid)
                        .is_some_and(|w| w.note_editing);
                    if was_note {
                        self.commit_note_edit(&uid);
                    }
                    if let Some(win) = self.windows.get_mut(&uid) {
                        if win.spotlight_active {
                            win.spotlight_active = false;
                            if !win.payload.is_null() {
                                unsafe {
                                    (*win.payload)
                                        .spotlight_active
                                        .store(false, Ordering::Release);
                                }
                            }
                            apply_window_ex_style(win.hwnd, false, false, win.is_web_window);
                        }
                    }
                }
                WidgetWinInput::ClipboardUpdate => {
                    self.v4_clipboard.capture_from_os();
                }
            }
        }
    }

    fn client_px_to_dip(win: &WidgetWindow, x_px: i32, y_px: i32) -> (f32, f32) {
        let scale = (win.current_dpi.max(96) as f32 / 96.0)
            * (f32::from(win.current_scale_pct.clamp(70, 180)) / 100.0);
        (x_px as f32 / scale, y_px as f32 / scale)
    }

    fn hit_test(win: &WidgetWindow, lx: f32, ly: f32) -> Option<(usize, &HitZone)> {
        win.hits
            .iter()
            .enumerate()
            .rev()
            .find(|(_, hz)| {
                lx >= hz.rect.left
                    && ly >= hz.rect.top
                    && lx < hz.rect.right
                    && ly < hz.rect.bottom
            })
    }

    fn handle_mouse_move(&mut self, settings: &WidgetsSettings, uid: &str, x_px: i32, y_px: i32) {
        let Some(win) = self.windows.get_mut(uid) else {
            return;
        };
        win.hovered = true;
        let (lx, ly) = Self::client_px_to_dip(win, x_px, y_px);
        win.hover_pt = Some((lx, ly));

        if let Some(ref act) = win.slider_drag.clone() {
            if let Some((_, hz)) = win.hits.iter().enumerate().find(|(_, z)| {
                matches!(
                    (&z.action, act),
                    (WidgetAction::SetVolumePct, WidgetAction::SetVolumePct)
                        | (WidgetAction::SetBrightnessPct, WidgetAction::SetBrightnessPct)
                ) || matches!(
                    (&z.action, act),
                    (WidgetAction::AppMixerSetVol(a, _), WidgetAction::AppMixerSetVol(b, _)) if a == b
                ) || matches!(
                    (&z.action, act),
                    (WidgetAction::AmbientSet(a1, a2, a3), WidgetAction::AmbientSet(b1, b2, b3))
                        if a1 == b1 && a2 == b2 && a3 == b3
                )
            }) {
                let is_v4_slider = matches!(
                    act,
                    WidgetAction::AppMixerSetVol(_, _) | WidgetAction::AmbientSet(_, _, _)
                );
                let pct = if is_v4_slider {
                    (((lx - hz.rect.left) / (hz.rect.right - hz.rect.left).max(12.0)) * 100.0)
                        .round()
                        .clamp(0.0, 100.0) as u8
                } else {
                    (((lx - hz.rect.left - 10.0)
                        / (hz.rect.right - hz.rect.left - 20.0).max(12.0))
                        * 100.0)
                        .round()
                        .clamp(0.0, 100.0) as u8
                };
                match act {
                    WidgetAction::SetVolumePct => {
                        set_master_volume_pct(pct);
                        self.audio_cache.volume_pct = pct;
                        self.audio_cache.muted = pct == 0;
                    }
                    WidgetAction::SetBrightnessPct => {
                        self.brightness.set_pct(pct.max(10));
                        self.audio_cache.brightness_pct = self.brightness.current_pct();
                    }
                    WidgetAction::AppMixerSetVol(pid, _) => {
                        set_app_session_volume(*pid, pct, false);
                        if let Some(s) = self.v4_app_sessions.iter_mut().find(|s| s.pid == *pid) {
                            s.volume_pct = pct;
                            s.muted = pct == 0;
                        }
                    }
                    WidgetAction::AmbientSet(mr, mb, mw) => {
                        if *mr != 0 {
                            self.v4_state.ambient_rain = pct;
                        } else if *mb != 0 {
                            self.v4_state.ambient_brown = pct;
                        } else if *mw != 0 {
                            self.v4_state.ambient_wind = pct;
                        }
                    }
                    _ => {}
                }
            }
            return;
        }

        if let Some(mut drag) = win.drag_start {
            let mut cur = POINT::default();
            let _ = unsafe { GetCursorPos(&mut cur) };
            let dx = cur.x - drag.start_cursor_x;
            let dy = cur.y - drag.start_cursor_y;
            if !drag.dragging && (dx.abs() >= 5 || dy.abs() >= 5) {
                drag.dragging = true;
            }
            let drag_now = drag.dragging;
            let hwnd = win.hwnd;
            win.drag_start = Some(drag);
            if drag_now {
                let mut rc = RECT::default();
                let _ = unsafe { GetWindowRect(hwnd, &mut rc) };
                let ww = rc.right - rc.left;
                let wh = rc.bottom - rc.top;
                let raw_x = drag.start_win_x + dx;
                let raw_y = drag.start_win_y + dy;
                let auto_snap_on = settings
                    .widgets
                    .iter()
                    .find(|w| w.uid == uid)
                    .is_none_or(|w| w.auto_snap);
                let alt_held = unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) < 0 };
                let (cx, cy) = if auto_snap_on && !alt_held {
                    let pt = POINT {
                        x: raw_x + ww / 2,
                        y: raw_y + wh / 2,
                    };
                    let mon: HMONITOR = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
                    let mut mi = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
                        let work = mi.rcWork;
                        let work_rect = SnapRect {
                            x: work.left,
                            y: work.top,
                            w: work.right - work.left,
                            h: work.bottom - work.top,
                        };
                        let others: Vec<SnapRect> = self
                            .windows
                            .iter()
                            .filter(|(other_uid, ow)| other_uid.as_str() != uid && ow.visible)
                            .map(|(_, ow)| {
                                let (ox, oy, ow_w, ow_h) = ow.last_px_rect;
                                SnapRect {
                                    x: ox,
                                    y: oy,
                                    w: ow_w,
                                    h: ow_h,
                                }
                            })
                            .filter(|r| {
                                let ocx = r.x + r.w / 2;
                                let ocy = r.y + r.h / 2;
                                ocx >= work.left
                                    && ocx <= work.right
                                    && ocy >= work.top
                                    && ocy <= work.bottom
                            })
                            .collect();
                        let dpi_scale = dpi_for_window(hwnd).max(96) as f32 / 96.0;
                        let threshold = (10.0 * dpi_scale).round().max(8.0) as i32;
                        let snap = compute_widget_auto_snap(
                            SnapRect {
                                x: raw_x,
                                y: raw_y,
                                w: ww,
                                h: wh,
                            },
                            &others,
                            work_rect,
                            threshold,
                        );
                        self.snap_overlay.show_guides(&snap.guides, work_rect);
                        (snap.x, snap.y)
                    } else {
                        self.snap_overlay.hide_and_release();
                        clamp_to_monitor_work_area(raw_x, raw_y, ww, wh)
                    }
                } else {
                    self.snap_overlay.hide_and_release();
                    clamp_to_monitor_work_area(raw_x, raw_y, ww, wh)
                };
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        cx,
                        cy,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                if let Some(win) = self.windows.get_mut(uid) {
                    win.last_px_rect = (cx, cy, ww, wh);
                }
            }
        }
    }

    fn handle_left_down(&mut self, uid: &str, x_px: i32, y_px: i32, eff_locked: bool) {
        let Some(win) = self.windows.get_mut(uid) else {
            return;
        };
        let (lx, ly) = Self::client_px_to_dip(win, x_px, y_px);
        if let Some((_, hz)) = Self::hit_test(win, lx, ly) {
            if matches!(
                hz.action,
                WidgetAction::SetVolumePct
                    | WidgetAction::SetBrightnessPct
                    | WidgetAction::AppMixerSetVol(_, _)
                    | WidgetAction::AmbientSet(_, _, _)
            ) {
                let act = hz.action.clone();
                let is_v4_slider = matches!(
                    act,
                    WidgetAction::AppMixerSetVol(_, _) | WidgetAction::AmbientSet(_, _, _)
                );
                let pct = if is_v4_slider {
                    (((lx - hz.rect.left) / (hz.rect.right - hz.rect.left).max(12.0)) * 100.0)
                        .round()
                        .clamp(0.0, 100.0) as u8
                } else {
                    (((lx - hz.rect.left - 10.0)
                        / (hz.rect.right - hz.rect.left - 20.0).max(12.0))
                        * 100.0)
                        .round()
                        .clamp(0.0, 100.0) as u8
                };
                win.slider_drag = Some(act.clone());
                unsafe {
                    let _ = SetCapture(win.hwnd);
                }
                match act {
                    WidgetAction::SetVolumePct => {
                        set_master_volume_pct(pct);
                        self.audio_cache.volume_pct = pct;
                        self.audio_cache.muted = pct == 0;
                    }
                    WidgetAction::SetBrightnessPct => {
                        self.brightness.set_pct(pct.max(10));
                        self.audio_cache.brightness_pct = self.brightness.current_pct();
                    }
                    WidgetAction::AppMixerSetVol(pid, _) => {
                        set_app_session_volume(pid, pct, false);
                        if let Some(s) = self.v4_app_sessions.iter_mut().find(|s| s.pid == pid) {
                            s.volume_pct = pct;
                            s.muted = pct == 0;
                        }
                    }
                    WidgetAction::AmbientSet(mr, mb, mw) => {
                        if mr != 0 {
                            self.v4_state.ambient_rain = pct;
                        } else if mb != 0 {
                            self.v4_state.ambient_brown = pct;
                        } else if mw != 0 {
                            self.v4_state.ambient_wind = pct;
                        }
                        self.v4_state.save();
                    }
                    _ => {}
                }
                return;
            }
        }

        if !eff_locked {
            let mut cur = POINT::default();
            let mut rc = RECT::default();
            let _ = unsafe { GetCursorPos(&mut cur) };
            let _ = unsafe { GetWindowRect(win.hwnd, &mut rc) };
            win.drag_start = Some(DragState {
                start_cursor_x: cur.x,
                start_cursor_y: cur.y,
                start_win_x: rc.left,
                start_win_y: rc.top,
                dragging: false,
            });
            unsafe {
                let _ = SetCapture(win.hwnd);
            }
        }
    }

    fn handle_left_up(&mut self, settings: &WidgetsSettings, uid: &str, x_px: i32, y_px: i32) {
        let (was_dragging, was_slider, hwnd, lx, ly, action) = {
            let Some(win) = self.windows.get_mut(uid) else {
                return;
            };
            unsafe {
                let _ = ReleaseCapture();
            }
            let was_slider = win.slider_drag.take().is_some();
            let drag = win.drag_start.take();
            let was_dragging = drag.is_some_and(|d| d.dragging);
            let (lx, ly) = Self::client_px_to_dip(win, x_px, y_px);
            let act = if !was_dragging && !was_slider {
                Self::hit_test(win, lx, ly).map(|(_, hz)| hz.action.clone())
            } else {
                None
            };
            (was_dragging, was_slider, win.hwnd, lx, ly, act)
        };

        let _ = (lx, ly);

        if was_dragging {
            self.snap_overlay.hide_and_release();
            let mut rc = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok() {
                let dpi_scale = dpi_for_window(hwnd).max(96) as f32 / 96.0;
                let nx = (rc.left as f32 / dpi_scale).round() as i32;
                let ny = (rc.top as f32 / dpi_scale).round() as i32;
                self.pending_positions.insert(uid.to_string(), (nx, ny));
            }
            return;
        }
        if was_slider {
            self.audio_at = None;
            self.v4_app_sessions_at = None;
            self.v4_state.save();
            return;
        }
        if let Some(act) = action {
            self.execute_action(settings, uid, act);
        }
    }

    fn execute_action(&mut self, settings: &WidgetsSettings, uid: &str, act: WidgetAction) {
        match act {
            WidgetAction::WeatherRefresh => {
                self.net_feed.refresh_weather();
            }
            WidgetAction::TickerRefresh => {
                self.net_feed.refresh_ticker();
            }
            WidgetAction::FocusToggle => {
                if let Some(win) = self.windows.get_mut(uid) {
                    if win.focus_running {
                        win.focus_accum_sec += win
                            .focus_started_at
                            .map(|t| t.elapsed().as_secs() as u32)
                            .unwrap_or(0);
                        win.focus_running = false;
                        win.focus_started_at = None;
                    } else {
                        win.focus_running = true;
                        win.focus_started_at = Some(Instant::now());
                    }
                }
            }
            WidgetAction::FocusReset => {
                if let Some(win) = self.windows.get_mut(uid) {
                    win.focus_running = false;
                    win.focus_accum_sec = 0;
                    win.focus_started_at = None;
                }
            }
            WidgetAction::ToggleMute | WidgetAction::ToggleOutputMute => {
                if let Some(m) = toggle_master_mute() {
                    self.audio_cache.muted = m;
                }
            }
            WidgetAction::ToggleMic => {
                if let Some(m) = toggle_mic_mute() {
                    self.audio_cache.mic_muted = m;
                }
            }
            WidgetAction::TakeScreenshot => {
                trigger_screenshot();
            }
            WidgetAction::SleepDisplay => {
                trigger_sleep_display();
            }
            WidgetAction::ToggleDesktopIcons => {
                if toggle_desktop_icons() {
                    self.audio_cache.desktop_icons_visible = !self.audio_cache.desktop_icons_visible;
                    self.force_z_refresh = true;
                }
            }
            WidgetAction::ToggleEcoPower => {
                if toggle_power_saver_scheme() {
                    self.power_cache.power_saver = !self.power_cache.power_saver;
                    self.power_at = None;
                }
            }
            WidgetAction::CalPrev => {
                if let Some(win) = self.windows.get_mut(uid) {
                    win.cal_custom = true;
                    if win.cal_month <= 1 {
                        win.cal_month = 12;
                        win.cal_year -= 1;
                    } else {
                        win.cal_month -= 1;
                    }
                }
            }
            WidgetAction::CalNext => {
                if let Some(win) = self.windows.get_mut(uid) {
                    win.cal_custom = true;
                    if win.cal_month >= 12 {
                        win.cal_month = 1;
                        win.cal_year += 1;
                    } else {
                        win.cal_month += 1;
                    }
                }
            }
            WidgetAction::CalToday => {
                if let Some(win) = self.windows.get_mut(uid) {
                    win.cal_custom = false;
                }
            }
            WidgetAction::PhotoNext => {
                if let Some(win) = self.windows.get_mut(uid) {
                    win.photo_advance_requested = true;
                }
            }
            WidgetAction::DockLaunch(idx) => {
                if let Some(inst) = settings.widgets.iter().find(|w| w.uid == uid) {
                    let entries = parse_dock_entries(&inst.param);
                    if let Some(entry) = entries.get(idx) {
                        launch_dock_target(&entry.label, &entry.target, HWND::default());
                    }
                }
            }
            WidgetAction::MediaPrev => self.media_worker.send_action(MediaAction::Prev),
            WidgetAction::MediaPlayPause => self.media_worker.send_action(MediaAction::PlayPause),
            WidgetAction::MediaNext => self.media_worker.send_action(MediaAction::Next),
            WidgetAction::SparklineCycle => {
                if let Some(inst) = settings.widgets.iter().find(|w| w.uid == uid) {
                    let cur = self
                        .pending_params
                        .get(uid)
                        .map(String::as_str)
                        .unwrap_or(&inst.param);
                    let next = match cur.to_ascii_lowercase().as_str() {
                        "cpu" => "gpu",
                        "gpu" => "ram",
                        "ram" => "net",
                        _ => "cpu",
                    };
                    self.pending_params.insert(uid.to_string(), next.into());
                }
            }
            WidgetAction::OpenDrive(root) => {
                let _ = shell_open(HWND::default(), "open", &root, "");
            }
            WidgetAction::PingRefresh => {
                self.ping_worker.trigger_now();
            }
            WidgetAction::SpotlightFocus => {
                let Some(win) = self.windows.get_mut(uid) else {
                    return;
                };
                win.spotlight_active = true;
                if !win.payload.is_null() {
                    unsafe {
                        (*win.payload).spotlight_active.store(true, Ordering::Release);
                    }
                }
                apply_window_ex_style(win.hwnd, false, true, win.is_web_window);
                win.spotlight_results = self.spotlight_provider.query(&win.spotlight_query);
                win.spotlight_sel = 0;
                focus_widget_window_for_typing(win.hwnd);
            }
            WidgetAction::SpotlightRun(idx) => {
                let chosen = self
                    .windows
                    .get(uid)
                    .and_then(|w| w.spotlight_results.get(idx).cloned());
                if let Some(res) = chosen {
                    if !res.is_math {
                        SpotlightProvider::execute(HWND::default(), &res);
                    }
                }
                if let Some(win) = self.windows.get_mut(uid) {
                    win.spotlight_active = false;
                    win.spotlight_query.clear();
                    win.spotlight_results.clear();
                    if !win.payload.is_null() {
                        unsafe {
                            (*win.payload).spotlight_active.store(false, Ordering::Release);
                        }
                    }
                    apply_window_ex_style(win.hwnd, false, false, win.is_web_window);
                }
            }
            WidgetAction::SetVolumePct | WidgetAction::SetBrightnessPct => {}
            WidgetAction::TodoToggle(idx) => {
                if let Some((done, _)) = self.v4_state.todo_items.get_mut(idx) {
                    *done = !*done;
                    self.v4_state.save();
                }
            }
            WidgetAction::TodoClearDone => {
                self.v4_state.todo_items.retain(|(d, _)| !*d);
                self.v4_state.save();
            }
            WidgetAction::StickyEditFocus => {
                self.begin_note_edit(settings, uid, false);
            }
            WidgetAction::StickyEditDone => {
                self.commit_note_edit(uid);
            }
            WidgetAction::StickyPasteClipboard => {
                if let Some(txt) = read_clipboard_unicode() {
                    let trimmed: String = txt.trim().chars().take(320).collect();
                    if !trimmed.is_empty() {
                        self.pending_params.insert(uid.to_string(), trimmed.clone());
                        if !self.v4_state.sticky_text.is_empty() {
                            self.v4_state.sticky_text.clear();
                            self.v4_state.save();
                        }
                        if let Some(win) = self.windows.get_mut(uid) {
                            if win.note_editing {
                                win.note_draft = trimmed;
                            }
                        }
                    }
                }
            }
            WidgetAction::PomoToggle => {
                self.v4_state.pomo_running = !self.v4_state.pomo_running;
                self.v4_pomo_tick_at = if self.v4_state.pomo_running {
                    Some(Instant::now())
                } else {
                    None
                };
            }
            WidgetAction::PomoReset => {
                let (work_m, brk_m) = pomo_minutes_for(settings);
                self.v4_state.pomo_running = false;
                self.v4_pomo_tick_at = None;
                self.v4_state.pomo_remaining_s =
                    (if self.v4_state.pomo_is_break { brk_m } else { work_m }) * 60;
            }
            WidgetAction::PomoModeToggle => {
                let (work_m, brk_m) = pomo_minutes_for(settings);
                self.v4_state.pomo_is_break = !self.v4_state.pomo_is_break;
                self.v4_state.pomo_running = false;
                self.v4_pomo_tick_at = None;
                self.v4_state.pomo_remaining_s =
                    (if self.v4_state.pomo_is_break { brk_m } else { work_m }) * 60;
            }
            WidgetAction::HabitToggle(idx) => {
                let lt = unsafe { GetLocalTime() };
                self.v4_state.toggle_habit_today(
                    idx,
                    today_day_key(i32::from(lt.wYear), u32::from(lt.wMonth), u32::from(lt.wDay)),
                );
            }
            WidgetAction::AppMixerSetVol(pid, pct) => {
                set_app_session_volume(pid, pct, false);
                if let Some(s) = self.v4_app_sessions.iter_mut().find(|s| s.pid == pid) {
                    s.volume_pct = pct;
                    s.muted = pct == 0;
                }
            }
            WidgetAction::AppMixerToggleMute(pid) => {
                set_app_session_volume(pid, 0, true);
                if let Some(s) = self.v4_app_sessions.iter_mut().find(|s| s.pid == pid) {
                    s.muted = !s.muted;
                }
                self.v4_app_sessions_at = None;
            }
            WidgetAction::AudioSwitchOutput(dev_id) => {
                if set_default_audio_output(&dev_id) {
                    for d in &mut self.v4_audio_outputs {
                        d.is_default = d.id == dev_id;
                    }
                    self.v4_audio_outputs_at = None;
                }
            }
            WidgetAction::QuoteCycle => {
                self.v4_state.quote_index =
                    (self.v4_state.quote_index + 1) % CURATED_MINIMAL_QUOTES.len();
                self.v4_state.save();
            }
            WidgetAction::QuoteEditFocus => {
                self.begin_note_edit(settings, uid, true);
            }
            WidgetAction::QuoteEditDone => {
                self.commit_note_edit(uid);
            }
            WidgetAction::ClipCopy(idx) => {
                let _ = self.v4_clipboard.copy_back(idx);
            }
            WidgetAction::ClipToggleMask => {
                self.v4_clipboard.toggle_mask();
            }
            WidgetAction::ClipTogglePause => {
                self.v4_clipboard.toggle_pause();
            }
            WidgetAction::ProcToggleSort => {
                if let Some(inst) = settings.widgets.iter().find(|w| w.uid == uid) {
                    let cur = self
                        .pending_params
                        .get(uid)
                        .map(String::as_str)
                        .unwrap_or(&inst.param);
                    let next = if cur.trim().eq_ignore_ascii_case("ram") {
                        "cpu"
                    } else {
                        "ram"
                    };
                    self.pending_params.insert(uid.to_string(), next.into());
                }
            }
            WidgetAction::GithubRefresh => {
                self.v4_ext_net.force_refresh_github();
            }
            WidgetAction::DrawerOpenHeader => {
                if !self.v4_drawer_path.as_os_str().is_empty() {
                    open_drawer_path(&self.v4_drawer_path, HWND::default());
                }
            }
            WidgetAction::DrawerOpenItem(idx) => {
                if let Some(it) = self.v4_drawer_items.get(idx) {
                    open_drawer_path(&it.path, HWND::default());
                }
            }
            WidgetAction::AmbientSet(r, b, w) => {
                self.v4_state.ambient_rain = r.min(100);
                self.v4_state.ambient_brown = b.min(100);
                self.v4_state.ambient_wind = w.min(100);
                self.v4_state.save();
            }
            WidgetAction::AmbientMuteAll => {
                self.v4_state.ambient_rain = 0;
                self.v4_state.ambient_brown = 0;
                self.v4_state.ambient_wind = 0;
                self.v4_state.save();
                self.v4_ambient.set_levels(false, 0, 0, 0);
            }
            WidgetAction::FxRefresh => {
                self.v4_ext_net.force_refresh_fx();
            }
        }
    }

    fn begin_note_edit(&mut self, settings: &WidgetsSettings, uid: &str, is_quote: bool) {
        let cur_param = self
            .pending_params
            .get(uid)
            .map(String::as_str)
            .or_else(|| {
                settings
                    .widgets
                    .iter()
                    .find(|w| w.uid == uid)
                    .map(|w| w.param.as_str())
            })
            .unwrap_or("")
            .trim()
            .to_string();
        let legacy_placeholder = "Notes · Double-click to paste from clipboard";
        let new_placeholder = "Click to write a note or quote...";
        let initial = if is_quote
            || (!cur_param.is_empty()
                && cur_param != legacy_placeholder
                && cur_param != new_placeholder)
        {
            cur_param
        } else {
            let legacy = self.v4_state.sticky_text.trim();
            if !legacy.is_empty()
                && legacy != legacy_placeholder
                && legacy != new_placeholder
            {
                legacy.to_string()
            } else {
                String::new()
            }
        };
        let Some(win) = self.windows.get_mut(uid) else {
            return;
        };
        if !win.note_editing {
            win.note_draft = initial.chars().take(320).collect();
        }
        win.note_editing = true;
        win.note_kind_is_quote = is_quote;
        if !win.payload.is_null() {
            unsafe {
                (*win.payload).spotlight_active.store(true, Ordering::Release);
            }
        }
        apply_window_ex_style(win.hwnd, false, true, win.is_web_window);
        focus_widget_window_for_typing(win.hwnd);
    }

    fn commit_note_edit(&mut self, uid: &str) {
        let (is_quote, draft) = {
            let Some(win) = self.windows.get_mut(uid) else {
                return;
            };
            if !win.note_editing {
                return;
            }
            win.note_editing = false;
            let keep_kbd = win.spotlight_active;
            if !win.payload.is_null() {
                unsafe {
                    (*win.payload)
                        .spotlight_active
                        .store(keep_kbd, Ordering::Release);
                }
            }
            apply_window_ex_style(win.hwnd, false, keep_kbd, win.is_web_window);
            (
                win.note_kind_is_quote,
                std::mem::take(&mut win.note_draft),
            )
        };
        let cleaned: String = draft.trim().chars().take(320).collect();
        self.pending_params.insert(uid.to_string(), cleaned);
        if !is_quote && !self.v4_state.sticky_text.is_empty() {
            self.v4_state.sticky_text.clear();
            self.v4_state.save();
        }
    }

    fn handle_key_down(&mut self, uid: &str, vk: u32) {
        let note_state = self
            .windows
            .get(uid)
            .map(|w| (w.note_editing, w.note_kind_is_quote));
        if let Some((true, is_quote)) = note_state {
            match vk as u16 {
                0x1B => {
                    // VK_ESCAPE commits note/quote cleanly.
                    self.commit_note_edit(uid);
                }
                0x0D => {
                    // VK_RETURN saves quote immediately, or inserts newline in sticky note.
                    if is_quote {
                        self.commit_note_edit(uid);
                    } else if let Some(win) = self.windows.get_mut(uid) {
                        if win.note_draft.chars().count() < 320
                            && win.note_draft.split('\n').count() < 7
                        {
                            win.note_draft.push('\n');
                        }
                    }
                }
                0x56 if unsafe { GetAsyncKeyState(i32::from(VK_CONTROL.0)) } < 0 => {
                    if let Some(txt) = read_clipboard_unicode() {
                        if let Some(win) = self.windows.get_mut(uid) {
                            let rem = 320usize.saturating_sub(win.note_draft.chars().count());
                            if rem > 0 {
                                let clean: String = txt
                                    .replace("\r\n", "\n")
                                    .replace('\r', "\n")
                                    .chars()
                                    .take(rem)
                                    .collect();
                                win.note_draft.push_str(&clean);
                            }
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        let Some(win) = self.windows.get_mut(uid) else {
            return;
        };
        if !win.spotlight_active {
            return;
        }
        match vk as u16 {
            0x1B => {
                // VK_ESCAPE
                win.spotlight_active = false;
                win.spotlight_query.clear();
                win.spotlight_results.clear();
                if !win.payload.is_null() {
                    unsafe {
                        (*win.payload).spotlight_active.store(false, Ordering::Release);
                    }
                }
                apply_window_ex_style(win.hwnd, false, false, win.is_web_window);
            }
            0x26 => {
                // VK_UP
                win.spotlight_sel = win.spotlight_sel.saturating_sub(1);
            }
            0x28 => {
                // VK_DOWN
                if !win.spotlight_results.is_empty() {
                    win.spotlight_sel = (win.spotlight_sel + 1).min(win.spotlight_results.len() - 1);
                }
            }
            0x0D => {
                // VK_RETURN
                let sel = win.spotlight_sel;
                if let Some(res) = win.spotlight_results.get(sel).cloned() {
                    if res.is_math {
                        if let Some(val) = eval_spotlight_math(&win.spotlight_query) {
                            win.spotlight_query = format_math_result(val);
                            win.spotlight_results = self.spotlight_provider.query(&win.spotlight_query);
                        }
                        return;
                    }
                    SpotlightProvider::execute(HWND::default(), &res);
                }
                win.spotlight_active = false;
                win.spotlight_query.clear();
                win.spotlight_results.clear();
                if !win.payload.is_null() {
                    unsafe {
                        (*win.payload).spotlight_active.store(false, Ordering::Release);
                    }
                }
                apply_window_ex_style(win.hwnd, false, false, win.is_web_window);
            }
            _ => {}
        }
    }

    fn handle_char(&mut self, uid: &str, ch: u16) {
        let Some(win) = self.windows.get_mut(uid) else {
            return;
        };
        if win.note_editing {
            if ch == 0x08 {
                if unsafe { GetAsyncKeyState(i32::from(VK_CONTROL.0)) } < 0 {
                    win.note_draft.clear();
                } else {
                    win.note_draft.pop();
                }
            } else if ch == 0x16 {
                // Ctrl+V handled in handle_key_down to avoid double paste.
            } else if ch >= 0x20 && ch != 0x7F {
                if let Some(c) = char::from_u32(u32::from(ch)) {
                    if win.note_draft.chars().count() < 320 {
                        win.note_draft.push(c);
                    }
                }
            }
            return;
        }
        if !win.spotlight_active {
            return;
        }
        if ch == 0x08 {
            // Backspace
            win.spotlight_query.pop();
        } else if ch >= 0x20 && ch != 0x7F {
            if let Some(c) = char::from_u32(u32::from(ch)) {
                if win.spotlight_query.len() < 80 {
                    win.spotlight_query.push(c);
                }
            }
        } else {
            return;
        }
        win.spotlight_results = self.spotlight_provider.query(&win.spotlight_query);
        win.spotlight_sel = 0;
    }

    /// Renders all 51 catalog widgets offscreen using live hardware/system data and exports
    /// individual PNGs + a combined `all_51_contact_sheet.png` for visual verification.
    pub fn capture_all_widgets(
        &mut self,
        dir: &Path,
        telemetry: &mut SystemTelemetry,
        wallpaper_fps: f32,
        wallpaper_state: &str,
        active_poster: &str,
    ) -> Result<Json> {
        std::fs::create_dir_all(dir)
            .map_err(|e| litewall_core::Error::new(format!("create capture dir: {e}")))?;

        self.net_feed.configure(true, "auto", true, "BTC,NVDA");
        self.ping_worker.configure(true, "1.1.1.1");
        self.media_worker.set_enabled(true);

        // Two quick samples (120ms apart) so CPU/GPU/Net rates are non-zero real numbers
        let _ = telemetry.sample_mask(true, true, true, true, true, true, false);
        std::thread::sleep(Duration::from_millis(150));
        let sample = telemetry.sample_mask(true, true, true, true, true, true, false);
        for _ in 0..3 {
            self.sparkline.cpu.push_back(sample.cpu_pct.max(8.0));
        }
        let mut spark = self.sparkline.clone();
        if spark.cpu.len() < 8 {
            for v in [12.0, 18.0, 15.0, 26.0, 21.0, 32.0, 24.0, sample.cpu_pct.max(14.0)] {
                spark.cpu.push_back(v);
            }
        }
        spark.push(&sample);

        // Give async feeds up to 1.4s to finish initial live fetch if needed
        let wait_start = Instant::now();
        while wait_start.elapsed() < Duration::from_millis(1400) {
            if self.net_feed.weather("auto").is_some()
                && !self.net_feed.tickers("BTC,NVDA").is_empty()
                && self.ping_worker.last_ms().is_some()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }

        let hw_specs = read_hardware_specs(telemetry);
        let drives = scan_fixed_drives("");
        let disp = read_primary_display_mode();
        let net_info = telemetry.net_adapter_info();
        let ping_ms = self.ping_worker.last_ms();
        let pwr = read_power_snapshot(true);
        self.brightness.refresh();
        let audio = read_audio_and_quick_state(&self.brightness);
        let wd = self.net_feed.weather("auto");
        let tickers = self.net_feed.tickers("BTC,NVDA");
        let media = self.media_worker.info();
        let lt = unsafe { GetLocalTime() };
        let st = unsafe { GetSystemTime() };
        let uptime_secs = system_uptime_secs();

        // Prepare Spotlight preview query
        let spot_res = self.spotlight_provider.query("=24*365");

        let scale = 1.25f32;
        let cols = 4usize;
        let cell_w = 450i32;
        let cell_h = 280i32;
        let rows = WIDGET_CATALOG.len().div_ceil(cols);
        let sheet_w = (cols as i32) * cell_w;
        let sheet_h = (rows as i32) * cell_h;
        let mut sheet = vec![0u8; (sheet_w as usize) * (sheet_h as usize) * 4];
        // Fill sheet background with neutral studio obsidian #070709 (BGRA: 0x09, 0x07, 0x07, 0xFF)
        for px in sheet.chunks_exact_mut(4) {
            px[0] = 0x09;
            px[1] = 0x07;
            px[2] = 0x07;
            px[3] = 0xFF;
        }

        let mut exported = Json::array();
        for (idx, entry) in WIDGET_CATALOG.iter().enumerate() {
            let inst = WidgetInstance::from_catalog(entry, format!("cap_{}", entry.number), 0, 0);
            let mut dock_stills = Vec::new();
            if entry.slug == "app_dock" {
                for (i, d) in parse_dock_entries(&inst.param).iter().enumerate() {
                    let ri = dock_entry_to_radial(i, &d.label, &d.target);
                    dock_stills.push(self.dock_icons.get_or_load(&ri));
                }
            }
            let (photo_caption, photo_still) = if entry.slug == "photo_frame" {
                self.photo_cache.get_photo("", active_poster, false)
            } else {
                (String::new(), None)
            };

            let demo_spec = [
                0.25, 0.42, 0.65, 0.78, 0.55, 0.88, 0.72, 0.48, 0.62, 0.81, 0.90, 0.68, 0.54,
                0.76, 0.85, 0.60, 0.44, 0.72, 0.66, 0.50, 0.38, 0.62, 0.79, 0.52, 0.41, 0.67,
                0.55, 0.48, 0.35, 0.46, 0.30, 0.22,
            ];
            let show_spot = entry.slug == "spotlight_pill";
            let sample_todos = [
                (false, "Ship v4.0".to_string()),
                (false, "Test multi-mon".to_string()),
                (true, "Clean desk".to_string()),
            ];
            let sample_habits = [
                ("Deep Work".to_string(), 0b0111011u8),
                ("Walk".to_string(), 0b0011101u8),
                ("Read".to_string(), 0b0101110u8),
            ];
            let sample_lyrics = [
                (0.0f32, "Silent frames in obsidian light".to_string()),
                (80.0f32, "Zero noise, only signal".to_string()),
                (160.0f32, "Every pixel earned".to_string()),
            ];
            let sample_apps = [
                AppAudioEntry { pid: 1, name: "Browser".into(), volume_pct: 72, muted: false },
                AppAudioEntry { pid: 2, name: "Spotify".into(), volume_pct: 55, muted: false },
                AppAudioEntry { pid: 3, name: "Discord".into(), volume_pct: 38, muted: true },
            ];
            let sample_outputs = [
                AudioOutputDevice { id: "1".into(), name: "Studio Speakers".into(), is_default: true },
                AudioOutputDevice { id: "2".into(), name: "Headphones".into(), is_default: false },
            ];
            let sample_clips = [
                "cargo clippy --workspace --all-targets -- -D warnings".to_string(),
                "https://github.com/HM-dev3/lite-wallpaper".to_string(),
            ];
            let sample_procs = [
                ProcessEntry { pid: 100, name: "chrome".into(), cpu_pct: 8.2, ram_mb: 642 },
                ProcessEntry { pid: 101, name: "rustc".into(), cpu_pct: 24.5, ram_mb: 488 },
                ProcessEntry { pid: 102, name: "explorer".into(), cpu_pct: 0.4, ram_mb: 142 },
            ];
            let sample_gh: Vec<u8> = (0..182).map(|i| ((i * 7 + (i / 7) * 3) % 5) as u8).collect();
            let sample_cores = [22.0f32, 18.0, 46.0, 12.0, 64.0, 28.0, 10.0, 35.0];
            let sample_drawer = [
                FolderItem { name: "Releases".into(), path: std::path::PathBuf::from("."), is_dir: true },
                FolderItem { name: "wallpaper.mp4".into(), path: std::path::PathBuf::from("."), is_dir: false },
            ];
            let sample_fx = [
                ("EUR".to_string(), 0.92),
                ("GBP".to_string(), 0.79),
                ("JPY".to_string(), 154.2),
                ("BTC".to_string(), 96420.0),
            ];
            let rdata = WidgetRenderData {
                year: i32::from(lt.wYear),
                month: u32::from(lt.wMonth),
                day: u32::from(lt.wDay),
                dow: u32::from(lt.wDayOfWeek),
                hour24: u32::from(lt.wHour),
                minute: u32::from(lt.wMinute),
                second: u32::from(lt.wSecond),
                utc_hour24: u32::from(st.wHour),
                utc_minute: u32::from(st.wMinute),
                flip_anim_t: 1.0,
                sample: &sample,
                sparkline: &spark,
                hw_specs: &hw_specs,
                uptime_secs,
                net_info: &net_info,
                ping_ms,
                drives: &drives,
                display: &disp,
                wallpaper_fps,
                wallpaper_state,
                power: &pwr,
                audio: &audio,
                weather: wd.as_ref(),
                tickers: &tickers,
                media: &media,
                spectrum: &demo_spec,
                spectrum_active: true,
                focus_elapsed_sec: 420,
                focus_running: true,
                cal_year: i32::from(lt.wYear),
                cal_month: u32::from(lt.wMonth),
                photo_caption: &photo_caption,
                photo_still: photo_still.as_ref(),
                dock_icons: &dock_stills,
                spotlight_active: false,
                spotlight_query: "=24*365",
                spotlight_results: if show_spot { &spot_res } else { &[] },
                spotlight_sel: 0,
                light_theme: false,
                wallpaper_is_light: false,
                is_hovered: false,
                is_dragging: false,
                effective_locked: true,
                hover_pt: None,
                todo_items: &sample_todos,
                sticky_text: "Notes · Pure monochrome workspace.",
                note_editing: false,
                note_draft: "",
                habit_masks: &sample_habits,
                pomo_remaining_s: 25 * 60,
                pomo_running: false,
                pomo_is_break: false,
                quote_index: 1,
                lyrics_lines: &sample_lyrics,
                app_sessions: &sample_apps,
                audio_outputs: &sample_outputs,
                clips: &sample_clips,
                clip_copied_flash: false,
                clip_masked: false,
                clip_paused: false,
                processes: &sample_procs,
                github_cells: &sample_gh,
                cpu_cores: &sample_cores,
                drawer_title: "Downloads",
                drawer_items: &sample_drawer,
                ambient_levels: (35, 20, 0),
                fx_rates: &sample_fx,
            };
            let (bw, bh) = base_widget_dimensions(&inst, &rdata);
            let pw = (bw * scale).round() as i32;
            let ph = (bh * scale).round() as i32;
            let Some(dib) = WidgetDib::new(pw, ph) else {
                continue;
            };
            if self.canvas.begin(&dib, scale) {
                let _ = render_widget(&mut self.canvas, &inst, bw, bh, &rdata);
                self.canvas.end();
                let pbgra = dib.copy_bgra();
                let mut straight = pbgra.clone();
                unpremultiply_bgra(&mut straight);
                let out_file = dir.join(format!("widget_{:02}_{}.png", entry.number, entry.slug));
                let _ = save_png_from_bgra(
                    &straight,
                    pw as u32,
                    ph as u32,
                    &out_file,
                    pw as u32,
                    ph as u32,
                );
                exported.push(out_file.to_string_lossy().to_string());

                // Alpha-composite onto contact sheet cell
                let col = (idx % cols) as i32;
                let row = (idx / cols) as i32;
                let ox = col * cell_w + (cell_w - pw).max(0) / 2;
                let oy = row * cell_h + (cell_h - ph).max(0) / 2;
                blit_premul_onto(&mut sheet, sheet_w, sheet_h, &pbgra, pw, ph, ox, oy);
            }
        }

        let sheet_path = dir.join("all_51_contact_sheet.png");
        save_png_from_bgra(
            &sheet,
            sheet_w as u32,
            sheet_h as u32,
            &sheet_path,
            sheet_w as u32,
            sheet_h as u32,
        )?;

        let mut res = Json::object();
        res.set("ok", true)
            .set("count", f64::from(WIDGET_CATALOG.len() as u32))
            .set("contact_sheet", sheet_path.to_string_lossy().to_string())
            .set("files", exported)
            .set("weather_ok", wd.is_some())
            .set("ticker_ok", tickers.iter().any(|t| t.ok))
            .set("ping_ms", ping_ms.map(f64::from).unwrap_or(-1.0))
            .set("drives_count", f64::from(drives.len() as u32));
        Ok(res)
    }
}

fn sample_photo_still() -> Arc<crate::imaging::Still> {
    static SAMPLE: OnceLock<Arc<crate::imaging::Still>> = OnceLock::new();
    SAMPLE
        .get_or_init(|| {
            let w = 96u32;
            let h = 96u32;
            let mut px = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                let fy = y as f32 / h as f32;
                for x in 0..w {
                    let fx = x as f32 / w as f32;
                    let ridge1 = 0.56 + 0.08 * (fx * 5.0).sin() + 0.04 * (fx * 11.0).cos();
                    let ridge2 = 0.72 + 0.06 * (fx * 3.8 + 1.4).cos();
                    let sun_dx = fx - 0.68;
                    let sun_dy = fy - 0.30;
                    let sun_r = (sun_dx * sun_dx + sun_dy * sun_dy).sqrt();
                    let (mut r, mut g, mut b) = if fy > ridge2 {
                        (18.0, 20.0, 25.0)
                    } else if fy > ridge1 {
                        (34.0, 38.0, 48.0)
                    } else {
                        let t = (fy / 0.65).clamp(0.0, 1.0);
                        (38.0 + 34.0 * t, 42.0 + 36.0 * t, 56.0 + 42.0 * t)
                    };
                    if sun_r < 0.22 {
                        let glow = (1.0 - sun_r / 0.22).powf(2.0);
                        r += glow * 95.0;
                        g += glow * 85.0;
                        b += glow * 72.0;
                    }
                    let i = ((y * w + x) * 4) as usize;
                    px[i] = b.clamp(0.0, 255.0) as u8;
                    px[i + 1] = g.clamp(0.0, 255.0) as u8;
                    px[i + 2] = r.clamp(0.0, 255.0) as u8;
                    px[i + 3] = 255;
                }
            }
            Arc::new(crate::imaging::Still::new(w, h, px))
        })
        .clone()
}

/// Renders an instant, zero-network, zero-telemetry studio preview Still for any widget
/// catalog entry or active widget customization state.
pub fn render_widget_preview_still(
    entry: &litewall_core::widgets::WidgetCatalogEntry,
    override_instance: Option<&WidgetInstance>,
) -> Option<crate::imaging::Still> {
    use crate::telemetry::NetAdapterInfo;
    use crate::widget_providers::{
        DisplayInfo, DriveUsage, HardwareSpecs, MediaSessionInfo, PowerAndBtSnapshot,
        SparklineHistory, TickerQuote, WeatherData,
    };
    use litewall_core::widgets::WeatherGlyphKind;

    let inst = match override_instance {
        Some(o) => o.clone(),
        None => WidgetInstance::from_catalog(entry, format!("prev_{}", entry.slug), 0, 0),
    };

    let sample = TelemetrySample {
        cpu_pct: 18.0,
        cpu_ghz: 4.2,
        ram_pct: 46.0,
        ram_used_bytes: 14_700_000_000,
        ram_total_bytes: 32_000_000_000,
        ram_avail_bytes: 17_300_000_000,
        gpu_available: true,
        gpu_pct: 12.0,
        gpu_vram_used_bytes: 1_800_000_000,
        gpu_vram_total_bytes: 8_000_000_000,
        net_down_bps: 5_325_000.0,
        net_up_bps: 1_425_000.0,
        ssd_available: true,
        ssd_read_bps: 185_000_000.0,
        ssd_write_bps: 42_000_000.0,
        ssd_active_pct: 9.0,
        ssd_drives: Vec::new(),
    };
    let mut spark = SparklineHistory::default();
    for (c, g, r, n) in [
        (14.0, 9.0, 44.0, 12.0),
        (22.0, 14.0, 45.0, 18.0),
        (17.0, 11.0, 45.0, 24.0),
        (28.0, 16.0, 46.0, 42.0),
        (24.0, 13.0, 46.0, 35.0),
        (31.0, 18.0, 47.0, 48.0),
        (21.0, 12.0, 46.0, 28.0),
        (18.0, 12.0, 46.0, 42.6),
    ] {
        spark.cpu.push_back(c);
        spark.gpu.push_back(g);
        spark.ram.push_back(r);
        spark.net_mbps.push_back(n);
    }
    let hw_specs = HardwareSpecs {
        cpu_name: "Ryzen 9 7950X".into(),
        cores: 16,
        threads: 32,
        gpu_name: "RTX 4070 Studio".into(),
        gpu_vram_gb: 8.0,
        ram_total_gb: 32.0,
        os_label: "Windows 11".into(),
    };
    let drives = [
        DriveUsage {
            letter: "C:".into(),
            label: "System".into(),
            root: "C:\\".into(),
            used_gb: 482,
            total_gb: 953,
            used_pct: 51,
        },
        DriveUsage {
            letter: "D:".into(),
            label: "Media".into(),
            root: "D:\\".into(),
            used_gb: 310,
            total_gb: 1000,
            used_pct: 31,
        },
    ];
    let net_info = NetAdapterInfo {
        kind: "Wi-Fi".into(),
        link_mbps: 1200,
    };
    let disp = DisplayInfo {
        width: 2560,
        height: 1440,
        hz: 165,
    };
    let pwr = PowerAndBtSnapshot {
        ac_online: true,
        has_battery: true,
        charging: false,
        battery_pct: 84,
        rate_watts: Some(14.2),
        power_saver: false,
        bt_name: "AirPods Pro".into(),
        bt_battery: Some(92),
    };
    let audio = AudioState {
        volume_pct: 64,
        muted: false,
        mic_muted: false,
        output_name: "Studio Speakers".into(),
        brightness_pct: 82,
        desktop_icons_visible: true,
    };
    let weather = WeatherData {
        city: "San Francisco".into(),
        temp_c: 22.0,
        condition: "PARTLY CLOUDY".into(),
        glyph: WeatherGlyphKind::PartlyCloudy,
        uv_index: 4.0,
        wind_kmh: 11.0,
        lat: Some(37.7749),
        lon: Some(-122.4194),
        fetched_epoch_s: 1,
    };
    let tickers = [
        TickerQuote {
            symbol: "BTC".into(),
            price: 96_420.0,
            change_pct: 2.4,
            ok: true,
        },
        TickerQuote {
            symbol: "NVDA".into(),
            price: 142.80,
            change_pct: 1.8,
            ok: true,
        },
    ];
    let media = MediaSessionInfo {
        active: true,
        playing: true,
        title: "Midnight Drive".into(),
        artist: "Synthwave Collective".into(),
        progress: 0.42,
        elapsed_sec: 88,
        duration_sec: 210,
        album_art: None,
        ..MediaSessionInfo::default()
    };
    let demo_spec = [
        0.24, 0.38, 0.56, 0.72, 0.64, 0.84, 0.76, 0.52, 0.48, 0.68, 0.88, 0.74, 0.58, 0.71, 0.82,
        0.62, 0.46, 0.69, 0.65, 0.50, 0.40, 0.58, 0.75, 0.54, 0.43, 0.63, 0.51, 0.44, 0.34, 0.42,
        0.29, 0.21,
    ];
    let spot_res = [SpotlightResult {
        title: "= 8760".into(),
        subtitle: "Expression result · 24*365".into(),
        target: "8760".into(),
        is_math: true,
    }];
    let photo = if entry.slug == "photo_frame" {
        Some(sample_photo_still())
    } else {
        None
    };

    let sample_todos = [
        (false, "Ship v4.0".to_string()),
        (false, "Test multi-mon".to_string()),
        (true, "Clean desk".to_string()),
    ];
    let sample_habits = [
        ("Deep Work".to_string(), 0b0111011u8),
        ("Walk".to_string(), 0b0011101u8),
        ("Read".to_string(), 0b0101110u8),
    ];
    let sample_lyrics = [
        (0.0f32, "Silent frames in obsidian light".to_string()),
        (80.0f32, "Zero noise, only signal".to_string()),
        (160.0f32, "Every pixel earned".to_string()),
    ];
    let sample_apps = [
        AppAudioEntry { pid: 1, name: "Browser".into(), volume_pct: 72, muted: false },
        AppAudioEntry { pid: 2, name: "Spotify".into(), volume_pct: 55, muted: false },
        AppAudioEntry { pid: 3, name: "Discord".into(), volume_pct: 38, muted: true },
    ];
    let sample_outputs = [
        AudioOutputDevice { id: "1".into(), name: "Studio Speakers".into(), is_default: true },
        AudioOutputDevice { id: "2".into(), name: "Headphones".into(), is_default: false },
    ];
    let sample_clips = [
        "cargo clippy --workspace --all-targets -- -D warnings".to_string(),
        "https://github.com/HM-dev3/lite-wallpaper".to_string(),
    ];
    let sample_procs = [
        ProcessEntry { pid: 100, name: "chrome".into(), cpu_pct: 8.2, ram_mb: 642 },
        ProcessEntry { pid: 101, name: "rustc".into(), cpu_pct: 24.5, ram_mb: 488 },
        ProcessEntry { pid: 102, name: "explorer".into(), cpu_pct: 0.4, ram_mb: 142 },
    ];
    let sample_gh: Vec<u8> = (0..182).map(|i| ((i * 7 + (i / 7) * 3) % 5) as u8).collect();
    let sample_cores = [22.0f32, 18.0, 46.0, 12.0, 64.0, 28.0, 10.0, 35.0];
    let sample_drawer = [
        FolderItem { name: "Releases".into(), path: std::path::PathBuf::from("."), is_dir: true },
        FolderItem { name: "wallpaper.mp4".into(), path: std::path::PathBuf::from("."), is_dir: false },
    ];
    let sample_fx = [
        ("EUR".to_string(), 0.92),
        ("GBP".to_string(), 0.79),
        ("JPY".to_string(), 154.2),
        ("BTC".to_string(), 96420.0),
    ];

    let rdata = WidgetRenderData {
        year: 2026,
        month: 12,
        day: 14,
        dow: 1,
        hour24: 10,
        minute: 9,
        second: 24,
        utc_hour24: 10,
        utc_minute: 9,
        flip_anim_t: 1.0,
        sample: &sample,
        sparkline: &spark,
        hw_specs: &hw_specs,
        uptime_secs: 18_420,
        net_info: &net_info,
        ping_ms: Some(12),
        drives: &drives,
        display: &disp,
        wallpaper_fps: 30.0,
        wallpaper_state: "desktop-tools",
        power: &pwr,
        audio: &audio,
        weather: Some(&weather),
        tickers: &tickers,
        media: &media,
        spectrum: &demo_spec,
        spectrum_active: true,
        focus_elapsed_sec: 420,
        focus_running: true,
        cal_year: 2026,
        cal_month: 12,
        photo_caption: "Kyoto Dusk",
        photo_still: photo.as_ref(),
        dock_icons: &[],
        spotlight_active: false,
        spotlight_query: "=24*365",
        spotlight_results: if entry.slug == "spotlight_pill" {
            &spot_res
        } else {
            &[]
        },
        spotlight_sel: 0,
        light_theme: false,
        wallpaper_is_light: false,
        is_hovered: false,
        is_dragging: false,
        effective_locked: true,
        hover_pt: None,
        todo_items: &sample_todos,
        sticky_text: "Notes · Pure monochrome workspace.",
        note_editing: false,
        note_draft: "",
        habit_masks: &sample_habits,
        pomo_remaining_s: 25 * 60,
        pomo_running: false,
        pomo_is_break: false,
        quote_index: 1,
        lyrics_lines: &sample_lyrics,
        app_sessions: &sample_apps,
        audio_outputs: &sample_outputs,
        clips: &sample_clips,
        clip_copied_flash: false,
        clip_masked: false,
        clip_paused: false,
        processes: &sample_procs,
        github_cells: &sample_gh,
        cpu_cores: &sample_cores,
        drawer_title: "Downloads",
        drawer_items: &sample_drawer,
        ambient_levels: (35, 20, 0),
        fx_rates: &sample_fx,
    };

    let (bw, bh) = base_widget_dimensions(&inst, &rdata);
    let pw = (bw.round() as i32).max(16);
    let ph = (bh.round() as i32).max(16);
    let dib = WidgetDib::new(pw, ph)?;

    let ok = PREVIEW_CANVAS.with(|cell| {
        let mut slot = cell.borrow_mut();
        let canvas = slot.get_or_insert_with(PremulWidgetCanvas::new);
        if canvas.begin(&dib, 1.0) {
            let _ = render_widget(canvas, &inst, bw, bh, &rdata);
            canvas.end();
            true
        } else {
            false
        }
    });
    if !ok {
        return None;
    }

    let pbgra = dib.copy_bgra();
    let _ = blit_premul_onto;
    Some(crate::imaging::Still::new_premultiplied(
        pw as u32,
        ph as u32,
        pbgra,
    ))
}

thread_local! {
    static PREVIEW_CANVAS: std::cell::RefCell<Option<PremulWidgetCanvas>> =
        const { std::cell::RefCell::new(None) };
}

/// Releases the thread-local widget preview D2D canvas caches and drops the
/// shared D2D software render target on the current thread.
pub fn release_widget_preview_canvas() {
    PREVIEW_CANVAS.with(|cell| {
        *cell.borrow_mut() = None;
    });
    crate::d2d_shared::release_target();
}

fn unpremultiply_bgra(buf: &mut [u8]) {
    for px in buf.chunks_exact_mut(4) {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = f32::from(a) / 255.0;
            px[0] = (f32::from(px[0]) / af).round().clamp(0.0, 255.0) as u8;
            px[1] = (f32::from(px[1]) / af).round().clamp(0.0, 255.0) as u8;
            px[2] = (f32::from(px[2]) / af).round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_premul_onto(
    dst: &mut [u8],
    dw: i32,
    dh: i32,
    src: &[u8],
    sw: i32,
    sh: i32,
    ox: i32,
    oy: i32,
) {
    for sy in 0..sh {
        let dy = oy + sy;
        if dy < 0 || dy >= dh {
            continue;
        }
        for sx in 0..sw {
            let dx = ox + sx;
            if dx < 0 || dx >= dw {
                continue;
            }
            let si = ((sy * sw + sx) as usize) * 4;
            let di = ((dy * dw + dx) as usize) * 4;
            let a = u16::from(src[si + 3]);
            if a == 0 {
                continue;
            }
            let inv = 255 - a;
            dst[di] = (u16::from(src[si]) + (u16::from(dst[di]) * inv + 127) / 255).min(255) as u8;
            dst[di + 1] =
                (u16::from(src[si + 1]) + (u16::from(dst[di + 1]) * inv + 127) / 255).min(255) as u8;
            dst[di + 2] =
                (u16::from(src[si + 2]) + (u16::from(dst[di + 2]) * inv + 127) / 255).min(255) as u8;
            dst[di + 3] = 0xFF;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_widget_sig(
    inst: &WidgetInstance,
    interactive: bool,
    data: &WidgetRenderData<'_>,
    w_px: i32,
    h_px: i32,
    dpi: u32,
    net_gen: u64,
    ping_gen: u64,
    media_gen: u64,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    inst.uid.hash(&mut h);
    inst.kind.hash(&mut h);
    inst.surface.hash(&mut h);
    inst.opacity_pct.hash(&mut h);
    inst.accent_rgb.hash(&mut h);
    inst.scale_pct.hash(&mut h);
    inst.text_mode.hash(&mut h);
    inst.param.hash(&mut h);
    w_px.hash(&mut h);
    h_px.hash(&mut h);
    dpi.hash(&mut h);
    data.light_theme.hash(&mut h);
    data.effective_locked.hash(&mut h);
    data.is_dragging.hash(&mut h);
    if interactive {
        data.is_hovered.hash(&mut h);
        if data.is_hovered {
            if let Some((hx, hy)) = data.hover_pt {
                ((hx / 4.0).round() as i32).hash(&mut h);
                ((hy / 4.0).round() as i32).hash(&mut h);
            }
        }
    }
    data.year.hash(&mut h);
    data.month.hash(&mut h);
    data.day.hash(&mut h);
    data.hour24.hash(&mut h);
    data.minute.hash(&mut h);

    match inst.kind.as_str() {
        "swiss_analog" | "nothing_twin_dials" => data.second.hash(&mut h),
        "flip_clock" => (data.flip_anim_t * 100.0).round().to_bits().hash(&mut h),
        "glass_pill_clock" => {
            data.power.battery_pct.hash(&mut h);
            data.power.charging.hash(&mut h);
            (data.sample.cpu_pct.round() as i32).hash(&mut h);
        }
        "nothing_weather" | "smart_summary" => {
            net_gen.hash(&mut h);
            if inst.kind == "smart_summary" {
                (data.sample.cpu_pct.round() as i32).hash(&mut h);
                (data.sample.ram_pct.round() as i32).hash(&mut h);
                data.power.battery_pct.hash(&mut h);
            }
        }
        "nothing_ticker" => net_gen.hash(&mut h),
        "nothing_uptime" => {
            (data.uptime_secs / 60).hash(&mut h);
            data.focus_running.hash(&mut h);
            data.focus_elapsed_sec.hash(&mut h);
        }
        "nothing_toggles" | "control_center" => {
            data.audio.muted.hash(&mut h);
            data.audio.mic_muted.hash(&mut h);
            data.audio.volume_pct.hash(&mut h);
            data.audio.brightness_pct.hash(&mut h);
            data.audio.desktop_icons_visible.hash(&mut h);
            data.audio.output_name.hash(&mut h);
            data.power.power_saver.hash(&mut h);
        }
        "battery_ring" => {
            data.power.ac_online.hash(&mut h);
            data.power.charging.hash(&mut h);
            data.power.battery_pct.hash(&mut h);
            data.power.bt_name.hash(&mut h);
            data.power.bt_battery.hash(&mut h);
        }
        "month_calendar" => {
            data.cal_year.hash(&mut h);
            data.cal_month.hash(&mut h);
        }
        "photo_frame" => {
            data.photo_caption.hash(&mut h);
            data.photo_still.map(|s| s.id).hash(&mut h);
        }
        "spotlight_pill" => {
            data.spotlight_active.hash(&mut h);
            data.spotlight_query.hash(&mut h);
            data.spotlight_results.len().hash(&mut h);
            data.spotlight_sel.hash(&mut h);
        }
        "app_dock" => {
            data.dock_icons.len().hash(&mut h);
        }
        "vis_bubble" | "monstercat_eq" => {
            media_gen.hash(&mut h);
            data.spectrum_active.hash(&mut h);
            if data.spectrum_active {
                for b in data.spectrum {
                    ((b * 200.0).round() as i32).hash(&mut h);
                }
            }
        }
        "media_pill" => {
            media_gen.hash(&mut h);
            (data.media.progress * 100.0).round().to_bits().hash(&mut h);
        }
        "orbital_telemetry" => {
            (data.sample.cpu_pct.round() as i32).hash(&mut h);
            (data.sample.ram_pct.round() as i32).hash(&mut h);
            (data.sample.gpu_pct.round() as i32).hash(&mut h);
        }
        "sparkline_graph" => {
            data.sparkline.cpu.len().hash(&mut h);
            (data.sample.cpu_pct.round() as i32).hash(&mut h);
            (data.sample.gpu_pct.round() as i32).hash(&mut h);
            (data.sample.ram_pct.round() as i32).hash(&mut h);
            (data.sample.net_down_bps.round() as u64).hash(&mut h);
        }
        "drive_vaults" => {
            for d in data.drives {
                d.letter.hash(&mut h);
                d.used_gb.hash(&mut h);
                d.used_pct.hash(&mut h);
            }
        }
        "net_speed_ping" => {
            ping_gen.hash(&mut h);
            (data.sample.net_down_bps.round() as u64).hash(&mut h);
            (data.sample.net_up_bps.round() as u64).hash(&mut h);
            data.net_info.kind.hash(&mut h);
        }
        "hw_spec_card" => {
            (data.uptime_secs / 60).hash(&mut h);
            data.hw_specs.cpu_name.hash(&mut h);
        }
        "thermal_power_pill" => {
            data.power.ac_online.hash(&mut h);
            data.power.battery_pct.hash(&mut h);
            data.power.power_saver.hash(&mut h);
            (data.sample.cpu_ghz * 100.0).round().to_bits().hash(&mut h);
            data.power.rate_watts.map(|w| (w * 10.0).round() as i32).hash(&mut h);
        }
        "display_fps_badge" => {
            data.display.width.hash(&mut h);
            data.display.height.hash(&mut h);
            data.display.hz.hash(&mut h);
            data.wallpaper_fps.round().to_bits().hash(&mut h);
            data.wallpaper_state.hash(&mut h);
        }
        "todo_checklist" => {
            for (d, t) in data.todo_items {
                d.hash(&mut h);
                t.hash(&mut h);
            }
        }
        "sticky_note" => {
            data.sticky_text.hash(&mut h);
            data.note_editing.hash(&mut h);
            data.note_draft.hash(&mut h);
        }
        "pomodoro_studio" => {
            data.pomo_remaining_s.hash(&mut h);
            data.pomo_running.hash(&mut h);
            data.pomo_is_break.hash(&mut h);
        }
        "habit_streak" => {
            for (n, m) in data.habit_masks {
                n.hash(&mut h);
                m.hash(&mut h);
            }
        }
        "vinyl_player" | "lyrics_card" => {
            media_gen.hash(&mut h);
            data.second.hash(&mut h);
            (data.media.progress * 100.0).round().to_bits().hash(&mut h);
            data.lyrics_lines.len().hash(&mut h);
        }
        "app_mixer" => {
            for s in data.app_sessions {
                s.pid.hash(&mut h);
                s.volume_pct.hash(&mut h);
                s.muted.hash(&mut h);
            }
        }
        "audio_switcher" => {
            for d in data.audio_outputs {
                d.id.hash(&mut h);
                d.is_default.hash(&mut h);
            }
        }
        "binary_clock" => data.second.hash(&mut h),
        "quote_banner" => {
            data.quote_index.hash(&mut h);
            data.note_editing.hash(&mut h);
            data.note_draft.hash(&mut h);
        }
        "clipboard_vault" => {
            data.clip_copied_flash.hash(&mut h);
            data.clip_masked.hash(&mut h);
            data.clip_paused.hash(&mut h);
            for cl in data.clips {
                cl.hash(&mut h);
            }
        }
        "process_monitor" => {
            for p in data.processes {
                p.pid.hash(&mut h);
                (p.cpu_pct * 10.0).round().to_bits().hash(&mut h);
                p.ram_mb.hash(&mut h);
            }
        }
        "github_heatmap" => data.github_cells.hash(&mut h),
        "cpu_core_grid" => {
            for &v in data.cpu_cores {
                (v.round() as i32).hash(&mut h);
            }
        }
        "folder_drawer" => {
            data.drawer_title.hash(&mut h);
            for it in data.drawer_items {
                it.name.hash(&mut h);
                it.is_dir.hash(&mut h);
            }
        }
        "ambient_mixer" => data.ambient_levels.hash(&mut h),
        "currency_board" => {
            for (sym, rate) in data.fx_rates {
                sym.hash(&mut h);
                (rate * 1000.0).round().to_bits().hash(&mut h);
            }
        }
        _ => {}
    }
    h.finish()
}

fn pomo_minutes_for(settings: &WidgetsSettings) -> (u32, u32) {
    let param = settings
        .widgets
        .iter()
        .find(|w| w.enabled && w.kind == "pomodoro_studio")
        .map(|w| w.param.as_str())
        .unwrap_or("25,5");
    let mut ps = param.split(',');
    let w = ps.next().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(25).clamp(1, 120);
    let b = ps.next().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(5).clamp(1, 60);
    (w, b)
}

fn clamp_to_monitor_work_area(x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    let pt = POINT {
        x: x + w / 2,
        y: y + h / 2,
    };
    let mon: HMONITOR = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
        let rc = mi.rcWork;
        let cx = x.clamp(rc.left, (rc.right - w).max(rc.left));
        let cy = y.clamp(rc.top, (rc.bottom - h).max(rc.top));
        (cx, cy)
    } else {
        (x, y)
    }
}

fn window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

#[derive(Clone, Debug)]
struct DesktopLayerCandidate {
    hwnd: isize,
    class_name: String,
    visible: bool,
    is_own: bool,
    is_topmost: bool,
    is_cloaked: bool,
    has_area: bool,
    has_defview: bool,
    has_wallpaper_host: bool,
}

fn is_shell_or_desktop_class(cls: &str) -> bool {
    matches!(
        cls,
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "MSTaskSwWClass"
    )
}

/// Pure Z-order resolver returning `(insert_after_hwnd, desktop_top_hwnd)`.
/// Recognizes Windows 10 `ClassicWorkerW` wallpaper hosts (`QuietWallProductionHost`)
/// even when `SHELLDLL_DefView` desktop icons are hidden.
fn resolve_desktop_z_order(layers: &[DesktopLayerCandidate]) -> (Option<isize>, Option<isize>) {
    let Some(desktop_idx) = layers.iter().position(|c| {
        c.visible
            && (c.class_name == "Progman"
                || (c.class_name == "WorkerW" && (c.has_defview || c.has_wallpaper_host)))
    }) else {
        return (None, None);
    };
    let desktop_top = layers[desktop_idx].hwnd;
    let insert_after = layers[..desktop_idx]
        .iter()
        .rev()
        .find(|c| {
            c.visible
                && !c.is_own
                && !c.is_topmost
                && !c.is_cloaked
                && c.has_area
                && !is_shell_or_desktop_class(&c.class_name)
        })
        .map(|c| c.hwnd);
    (insert_after, Some(desktop_top))
}

fn is_window_behind_target(widget: HWND, desktop_top: HWND) -> bool {
    let mut scan = unsafe { GetWindow(desktop_top, GW_HWNDNEXT) }.ok();
    for _ in 0..128 {
        let Some(next) = scan.filter(|h| !h.0.is_null()) else {
            return false;
        };
        if next == widget {
            return true;
        }
        scan = unsafe { GetWindow(next, GW_HWNDNEXT) }.ok();
    }
    false
}

/// Returns `(insert_after, desktop_top)` so desktop widgets always render directly above
/// Explorer's desktop / live wallpaper host and below normal application windows, staying
/// visible on `Win+D` and across desktop-icon toggles on both Windows 10 and Windows 11.
fn desktop_insert_after(own_hwnds: &HashSet<isize>) -> (HWND, Option<HWND>) {
    let mut layers = Vec::with_capacity(64);
    let mut cur = unsafe { GetTopWindow(None) }.ok();
    for _ in 0..512 {
        let Some(hwnd) = cur.filter(|h| !h.0.is_null()) else {
            break;
        };
        let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
        if visible {
            let class_name = window_class_name(hwnd);
            let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
            let is_topmost = (ex & WS_EX_TOPMOST.0) != 0;
            let mut cloaked = 0u32;
            let is_cloaked = unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED,
                    (&mut cloaked as *mut u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                )
            }
            .is_ok()
                && cloaked != 0;
            let mut rc = RECT::default();
            let has_area = unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok()
                && rc.right > rc.left
                && rc.bottom > rc.top;
            let is_worker = class_name == "WorkerW";
            let has_defview = is_worker
                && unsafe {
                    FindWindowExW(
                        Some(hwnd),
                        None,
                        windows::core::w!("SHELLDLL_DefView"),
                        None,
                    )
                }
                .is_ok();
            let has_wallpaper_host = is_worker
                && unsafe {
                    FindWindowExW(
                        Some(hwnd),
                        None,
                        windows::core::w!("QuietWallProductionHost"),
                        None,
                    )
                }
                .is_ok();
            let is_desktop_top =
                class_name == "Progman" || (is_worker && (has_defview || has_wallpaper_host));
            layers.push(DesktopLayerCandidate {
                hwnd: hwnd.0 as isize,
                class_name,
                visible,
                is_own: own_hwnds.contains(&(hwnd.0 as isize)),
                is_topmost,
                is_cloaked,
                has_area,
                has_defview,
                has_wallpaper_host,
            });
            if is_desktop_top {
                break;
            }
        }
        cur = unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok();
    }
    let (insert_after, desktop_top) = resolve_desktop_z_order(&layers);
    (
        insert_after.map_or(HWND_TOP, |raw| HWND(raw as *mut _)),
        desktop_top.map(|raw| HWND(raw as *mut _)),
    )
}

pub(crate) fn should_accept_keyboard_input(spotlight_active: bool, note_editing: bool) -> bool {
    spotlight_active || note_editing
}

fn focus_widget_window_for_typing(hwnd: HWND) {
    if hwnd.0.is_null() || !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return;
    }
    apply_window_ex_style(hwnd, false, true, false);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        let cur_tid = GetCurrentThreadId();
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let attached =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = SetForegroundWindow(hwnd);
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

fn apply_window_ex_style(hwnd: HWND, click_through: bool, spotlight_active: bool, is_web_window: bool) {
    if hwnd.0.is_null() || !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return;
    }
    let current = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let mut next = if is_web_window {
        WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0
    } else {
        BASE_EX_STYLE
    };
    if click_through && !spotlight_active {
        next |= WS_EX_TRANSPARENT.0;
    }
    if spotlight_active {
        next &= !WS_EX_NOACTIVATE.0;
    }
    if current != next {
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

fn ensure_widget_class_registered() -> bool {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    *REGISTERED.get_or_init(|| {
        let class_w = to_wide(WIDGET_WINDOW_CLASS);
        let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(widget_wndproc),
            hInstance: HINSTANCE(hinst.0),
            hCursor: cursor,
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        unsafe { RegisterClassExW(&wc) != 0 }
    })
}

/// Explorer's `Progman` window. Widget popups are created owned by it, so they stay above the
/// desktop layer and are hidden or minimized only together with the desktop, not with app windows
/// on Win+D / Show Desktop. Widgets remain top-level so `UpdateLayeredWindow` keeps working.
fn desktop_owner_window() -> Option<HWND> {
    let cls = to_wide("Progman");
    unsafe { FindWindowW(PCWSTR(cls.as_ptr()), None) }
        .ok()
        .filter(|hwnd| !hwnd.0.is_null())
}

fn create_widget_window(
    uid: &str,
    locked: bool,
    interactive: bool,
    is_web_window: bool,
    sink: &Arc<Mutex<SharedEventSink>>,
    year: i32,
    month: u32,
) -> Option<WidgetWindow> {
    if !ensure_widget_class_registered() {
        return None;
    }
    let class_w = to_wide(WIDGET_WINDOW_CLASS);
    let title_w = to_wide("");
    let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let base_ex = if is_web_window {
        WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0
    } else {
        BASE_EX_STYLE
    };
    let ex_style = if locked && !interactive {
        base_ex | WS_EX_TRANSPARENT.0
    } else {
        base_ex
    };
    let payload = Box::into_raw(Box::new(WindowAtomPayload {
        uid: uid.to_string(),
        locked: AtomicBool::new(locked),
        interactive: AtomicBool::new(interactive),
        spotlight_active: AtomicBool::new(false),
        dragging_now: AtomicBool::new(false),
        last_move_packed: AtomicU64::new(u64::MAX),
        sink: sink.clone(),
    }));
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(ex_style),
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP,
            0,
            0,
            64,
            64,
            desktop_owner_window(),
            None,
            Some(HINSTANCE(hinst.0)),
            Some(payload.cast()),
        )
    }) else {
        unsafe {
            let _ = Box::from_raw(payload);
        }
        return None;
    };
    if hwnd.0.is_null() {
        unsafe {
            let _ = Box::from_raw(payload);
        }
        return None;
    }
    if is_web_window {
        let margins = windows::Win32::UI::Controls::MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        unsafe {
            let _ = windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea(hwnd, &margins);
        }
    }
    Some(WidgetWindow {
        hwnd,
        payload,
        dib: None,
        hits: Vec::new(),
        last_sig: 0,
        last_render_at: None,
        visible: false,
        last_px_rect: (0, 0, 0, 0),
        last_dib_size: (0, 0),
        last_spotlight_z: false,
        current_dpi: dpi_for_window(hwnd),
        current_scale_pct: 100,
        hover_pt: None,
        hovered: false,
        drag_start: None,
        slider_drag: None,
        prev_hm: None,
        flip_started_at: None,
        focus_running: false,
        focus_accum_sec: 0,
        focus_started_at: None,
        cal_year: year,
        cal_month: month,
        cal_custom: false,
        photo_advance_requested: false,
        last_photo_rotate_at: None,
        spotlight_active: false,
        spotlight_query: String::new(),
        spotlight_results: Vec::new(),
        spotlight_sel: 0,
        note_editing: false,
        note_kind_is_quote: false,
        note_draft: String::new(),
        is_web_window,
        web_host: None,
        web_dir: String::new(),
        last_web_bridge_at: None,
    })
}

fn push_widget_event(payload: &WindowAtomPayload, ev: WidgetWinInput) {
    let (target, should_post) = {
        let mut s = payload.sink.lock().unwrap();
        let coalesced = if let WidgetWinInput::MouseMove { uid, x_px, y_px } = &ev {
            if let Some(WidgetWinInput::MouseMove {
                uid: prev_uid,
                x_px: px,
                y_px: py,
            }) = s.events.back_mut()
            {
                if prev_uid == uid {
                    *px = *x_px;
                    *py = *y_px;
                    true
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };
        if coalesced {
            return;
        }
        let was_empty = s.events.is_empty();
        if s.events.len() < 256 {
            s.events.push_back(ev);
        }
        ((s.notify_hwnd, s.notify_msg), was_empty)
    };
    if should_post && target.0 != 0 && target.1 != 0 {
        let _ = unsafe {
            PostMessageW(Some(HWND(target.0 as *mut _)), target.1, WPARAM(0), LPARAM(0))
        };
    }
}

unsafe extern "system" fn widget_wndproc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(l.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, w, l);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowAtomPayload;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, w, l);
    }
    let payload = &*ptr;

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => {
            if payload.spotlight_active.load(Ordering::Acquire) {
                DefWindowProcW(hwnd, msg, w, l)
            } else {
                LRESULT(MA_NOACTIVATE as isize)
            }
        }
        WM_SETCURSOR => {
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            windows::Win32::UI::WindowsAndMessaging::SetCursor(Some(cursor));
            LRESULT(1)
        }
        0x000F => {
            // Paint subtle monochrome drag-handle strip above unlocked custom WebView2 widgets (#107).
            use windows::Win32::Foundation::COLORREF;
            use windows::Win32::Graphics::Gdi::{
                BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, PAINTSTRUCT,
            };
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.0.is_null() {
                let mut rc = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rc);
                let ex = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
                );
                if (ex & (WS_EX_LAYERED.0 as isize)) == 0 && !payload.locked.load(Ordering::Acquire) {
                    let w = (rc.right - rc.left).max(1);
                    let h = ((18.0 * (dpi_for_window(hwnd).max(96) as f32 / 96.0)).round() as i32)
                        .min((rc.bottom - rc.top).max(1));
                    let strip = RECT { left: 0, top: 0, right: w, bottom: h };
                    let bg = CreateSolidBrush(COLORREF(0x0018_1818));
                    let _ = FillRect(hdc, &strip, bg);
                    let _ = DeleteObject(bg.into());
                    let gw = (36.min(w / 2)).max(12);
                    let gx = (w - gw) / 2;
                    let gy = (h / 2) - 1;
                    let grip = RECT { left: gx, top: gy, right: gx + gw, bottom: gy + 2 };
                    let gb = CreateSolidBrush(COLORREF(0x0078_7878));
                    let _ = FillRect(hdc, &grip, gb);
                    let _ = DeleteObject(gb.into());
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (l.0 & 0xFFFF) as i16 as i32;
            let y_px = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let is_down = payload.dragging_now.load(Ordering::Acquire);
            let packed = ((u64::from(x_px as i16 as u16)) << 16) | u64::from(y_px as i16 as u16);
            if !is_down && payload.last_move_packed.swap(packed, Ordering::AcqRel) == packed {
                return LRESULT(0);
            }
            if !is_down && !payload.interactive.load(Ordering::Acquire) {
                return LRESULT(0);
            }
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            push_widget_event(
                payload,
                WidgetWinInput::MouseMove {
                    uid: payload.uid.clone(),
                    x_px,
                    y_px,
                },
            );
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            payload.last_move_packed.store(u64::MAX, Ordering::Release);
            if !payload.interactive.load(Ordering::Acquire) {
                return LRESULT(0);
            }
            push_widget_event(
                payload,
                WidgetWinInput::MouseLeave {
                    uid: payload.uid.clone(),
                },
            );
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if !payload.locked.load(Ordering::Acquire) || payload.interactive.load(Ordering::Acquire)
            {
                payload.dragging_now.store(true, Ordering::Release);
            }
            let x_px = (l.0 & 0xFFFF) as i16 as i32;
            let y_px = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            push_widget_event(
                payload,
                WidgetWinInput::LeftDown {
                    uid: payload.uid.clone(),
                    x_px,
                    y_px,
                },
            );
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            payload.dragging_now.store(false, Ordering::Release);
            let x_px = (l.0 & 0xFFFF) as i16 as i32;
            let y_px = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            push_widget_event(
                payload,
                WidgetWinInput::LeftUp {
                    uid: payload.uid.clone(),
                    x_px,
                    y_px,
                },
            );
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            payload.dragging_now.store(false, Ordering::Release);
            push_widget_event(
                payload,
                WidgetWinInput::CaptureChanged {
                    uid: payload.uid.clone(),
                },
            );
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if payload.spotlight_active.load(Ordering::Acquire) {
                push_widget_event(
                    payload,
                    WidgetWinInput::KeyDown {
                        uid: payload.uid.clone(),
                        vk: w.0 as u32,
                    },
                );
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, w, l)
            }
        }
        WM_CHAR => {
            if payload.spotlight_active.load(Ordering::Acquire) {
                push_widget_event(
                    payload,
                    WidgetWinInput::Char {
                        uid: payload.uid.clone(),
                        ch: w.0 as u16,
                    },
                );
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, w, l)
            }
        }
        WM_ACTIVATE => {
            if (w.0 & 0xFFFF) as u32 == WA_INACTIVE && payload.spotlight_active.load(Ordering::Acquire)
            {
                push_widget_event(
                    payload,
                    WidgetWinInput::Deactivated {
                        uid: payload.uid.clone(),
                    },
                );
            }
            DefWindowProcW(hwnd, msg, w, l)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DefWindowProcW(hwnd, msg, w, l)
        }
        WM_CLIPBOARDUPDATE => {
            push_widget_event(payload, WidgetWinInput::ClipboardUpdate);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_51_widgets_offscreen_without_panics() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let mut ctrl = DesktopWidgetsController::new();
        let mut tel = SystemTelemetry::new();
        let temp_dir = std::env::temp_dir().join("litewall_widgets_unit_cap");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let res = ctrl
            .capture_all_widgets(&temp_dir, &mut tel, 60.0, "video", "")
            .expect("capture_all_widgets should succeed");
        assert_eq!(res.num_field("count"), Some(56.0));
        let sheet = Path::new(res.str_field("contact_sheet").unwrap());
        assert!(sheet.is_file());
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn renders_preview_still_for_all_55_widgets() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        assert_eq!(WIDGET_CATALOG.len(), 56);
        for entry in WIDGET_CATALOG {
            let still = render_widget_preview_still(entry, None)
                .unwrap_or_else(|| panic!("preview still missing for {}", entry.slug));
            assert!(still.width > 20 && still.height > 20);
            assert_eq!(
                still.pixels.len(),
                (still.width as usize) * (still.height as usize) * 4
            );
            let first = &still.pixels[..4];
            let has_detail = still.pixels.chunks_exact(4).any(|px| {
                px[0].abs_diff(first[0]) > 20
                    || px[1].abs_diff(first[1]) > 20
                    || px[2].abs_diff(first[2]) > 20
            });
            assert!(has_detail, "preview looks uniform for {}", entry.slug);
            if matches!(entry.number, 70..=73) {
                if let Ok(dir) = std::env::var("LITEWALL_WIDGET_AUDIT") {
                    let _ = std::fs::create_dir_all(&dir);
                    let fname = match entry.number {
                        70 => "widget-70-hero-clock.png",
                        71 => "widget-71-vinyl-glass.png",
                        72 => "widget-72-glass-rings.png",
                        _ => "mond-rainmeter.png",
                    };
                    let _ = crate::imaging::save_png_from_bgra(
                        &still.pixels,
                        still.width,
                        still.height,
                        &Path::new(&dir).join(fname),
                        still.width,
                        still.height,
                    );
                }
            }
        }
    }

    #[test]
    fn mond_rainmeter_renders_all_seven_weekdays_and_12h_24h() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let entry = find_catalog("mond_rainmeter").expect("mond_rainmeter catalog entry");
        let mut canvas = PremulWidgetCanvas::new();
        let sample = TelemetrySample::default();
        let spark = SparklineHistory::default();
        let hw = HardwareSpecs::default();
        let net = crate::telemetry::NetAdapterInfo::default();
        let disp = DisplayInfo::default();
        let power = PowerAndBtSnapshot::default();
        let audio = AudioState::default();
        let media = crate::widget_providers::MediaSessionInfo::default();
        let spec = [0.0f32; SPECTRUM_BANDS];
        for dow in 0..7u32 {
            for param in ["24h", "12h"] {
                let mut inst = WidgetInstance::from_catalog(entry, "mr_test".into(), 0, 0);
                inst.param = param.into();
                let (bw, bh) = (f32::from(entry.default_w), f32::from(entry.default_h));
                let mut dib = WidgetDib::new(bw as i32, bh as i32).expect("dib");
                dib.clear_transparent();
                let rdata = WidgetRenderData {
                    year: 2026,
                    month: 12,
                    day: 29,
                    dow,
                    hour24: 14,
                    minute: 57,
                    second: 0,
                    utc_hour24: 9,
                    utc_minute: 57,
                    flip_anim_t: 1.0,
                    sample: &sample,
                    sparkline: &spark,
                    hw_specs: &hw,
                    uptime_secs: 600,
                    net_info: &net,
                    ping_ms: None,
                    drives: &[],
                    display: &disp,
                    wallpaper_fps: 60.0,
                    wallpaper_state: "video",
                    power: &power,
                    audio: &audio,
                    weather: None,
                    tickers: &[],
                    media: &media,
                    spectrum: &spec,
                    spectrum_active: false,
                    focus_elapsed_sec: 0,
                    focus_running: false,
                    cal_year: 2026,
                    cal_month: 12,
                    photo_caption: "",
                    photo_still: None,
                    dock_icons: &[],
                    spotlight_active: false,
                    spotlight_query: "",
                    spotlight_results: &[],
                    spotlight_sel: 0,
                    light_theme: false,
                    wallpaper_is_light: false,
                    is_hovered: false,
                    is_dragging: false,
                    effective_locked: false,
                    hover_pt: None,
                    todo_items: &[],
                    sticky_text: "",
                    note_editing: false,
                    note_draft: "",
                    habit_masks: &[],
                    pomo_remaining_s: 1500,
                    pomo_running: false,
                    pomo_is_break: false,
                    quote_index: 0,
                    lyrics_lines: &[],
                    app_sessions: &[],
                    audio_outputs: &[],
                    clips: &[],
                    clip_copied_flash: false,
                    clip_masked: true,
                    clip_paused: false,
                    processes: &[],
                    github_cells: &[],
                    cpu_cores: &[],
                    drawer_title: "",
                    drawer_items: &[],
                    ambient_levels: (0, 0, 0),
                    fx_rates: &[],
                };
                assert!(canvas.begin(&dib, 1.0));
                let _ = render_widget(&mut canvas, &inst, bw, bh, &rdata);
                canvas.end();
                let bgra = dib.copy_bgra();
                let lit = bgra.chunks_exact(4).filter(|p| p[3] > 80).count();
                assert!(lit > 300, "dow={dow} param={param} rendered too few pixels: {lit}");
                if dow == 3 && param == "24h" {
                    if let Ok(dir) = std::env::var("LITEWALL_WIDGET_AUDIT") {
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = crate::imaging::save_png_from_bgra(
                            &bgra,
                            dib.width as u32,
                            dib.height as u32,
                            &Path::new(&dir).join("mond-rainmeter-wednesday.png"),
                            dib.width as u32,
                            dib.height as u32,
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn desktop_z_order_keeps_widgets_above_win10_workerw_when_icons_hidden() {
        let mk = |hwnd: isize, cls: &str| DesktopLayerCandidate {
            hwnd,
            class_name: cls.into(),
            visible: true,
            is_own: false,
            is_topmost: false,
            is_cloaked: false,
            has_area: true,
            has_defview: false,
            has_wallpaper_host: false,
        };
        let mut wall_worker = mk(30, "WorkerW");
        wall_worker.has_wallpaper_host = true;
        let mut cloaked_app = mk(20, "ApplicationFrameWindow");
        cloaked_app.is_cloaked = true;
        let mut tray = mk(10, "Shell_TrayWnd");
        tray.is_topmost = true;
        let mut own_widget = mk(25, WIDGET_WINDOW_CLASS);
        own_widget.is_own = true;
        let normal_app = mk(15, "Chrome_WidgetWin_1");
        let progman = mk(40, "Progman");

        let (after, top) =
            resolve_desktop_z_order(&[tray, normal_app, cloaked_app, own_widget, wall_worker.clone(), progman]);
        assert_eq!(after, Some(15));
        assert_eq!(top, Some(30));

        // When Studio UI closes and no normal app remains above the Win10 wallpaper WorkerW:
        let (after_empty, top_empty) = resolve_desktop_z_order(&[wall_worker]);
        assert_eq!(after_empty, None);
        assert_eq!(top_empty, Some(30));
    }

    #[test]
    fn quote_and_note_editing_keeps_keyboard_focus_flag_active() {
        assert!(should_accept_keyboard_input(false, true));
        assert!(should_accept_keyboard_input(true, false));
        assert!(should_accept_keyboard_input(true, true));
        assert!(!should_accept_keyboard_input(false, false));

        let sink = Arc::new(Mutex::new(SharedEventSink::default()));
        let mut win = create_widget_window("quote_test", false, true, false, &sink, 2026, 12)
            .expect("create quote widget window");
        win.spotlight_active = false;
        win.note_editing = true;
        win.note_kind_is_quote = true;
        let wants = should_accept_keyboard_input(win.spotlight_active, win.note_editing);
        unsafe {
            (*win.payload).spotlight_active.store(wants, Ordering::Release);
            let _ = widget_wndproc(win.hwnd, WM_CHAR, WPARAM('H' as usize), LPARAM(0));
            let _ = widget_wndproc(win.hwnd, WM_CHAR, WPARAM('i' as usize), LPARAM(0));
            let _ = widget_wndproc(win.hwnd, WM_KEYDOWN, WPARAM(0x0D), LPARAM(0));
        }
        assert!(unsafe { (*win.payload).spotlight_active.load(Ordering::Acquire) });
        let events: Vec<_> = sink.lock().unwrap().events.drain(..).collect();
        assert!(events.iter().any(|e| matches!(e, WidgetWinInput::Char { ch: 72, .. })));
        assert!(events.iter().any(|e| matches!(e, WidgetWinInput::Char { ch: 105, .. })));
        assert!(events.iter().any(|e| matches!(e, WidgetWinInput::KeyDown { vk: 0x0D, .. })));
        drop(win);
    }
}
