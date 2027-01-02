//! Next-Gen Living Concave Notch, Dynamic Island & 5-Page Control Hub (`TopBarController`).
//!
//! - **Hardware-accelerated `Windows.UI.Composition` frosted liquid glass** on standalone
//!   desktop windows (`WS_EX_NOREDIRECTIONBITMAP`, zero static `dcomp.dll` / `CoreMessaging.dll`
//!   imports):
//!     - Layer 0 (`backdrop_visual`): live `CreateHostBackdropBrush()` blurred (`GaussianBlur
//!       sigma=24, BALANCED, HARD`) and vibrance-boosted (`ColorMatrix sat=1.38`), clipped via
//!       `CompositionGeometricClip` to the **exact** transformed concave notch / island path.
//!     - Layer 1 (`ui_visual`): GPU `ID2D1DeviceContext` drawing straight into a
//!       `CompositionDrawingSurface` with translucent tint veils, specular rim, and crisp typography.
//!       Automatically falls back to `WS_EX_LAYERED` + software `WidgetDib` if Composition is
//!       unavailable (older Windows 10, WARP, headless unit tests) and for `full` AppBar mode.
//! - **Silky spring physics (`k=300, d=27.5`, ~120 Hz while animating)** with smooth dual-direction
//!   expand/collapse crossfades (`spring_expand`), unified scale+Y-glide morph, inline volume
//!   slide (`vol_slider_p`), bottom-dots pill morph (`dots_p`), and page slide (`page_slide`).
//! - **Analytical `WM_NCHITTEST`**: click-through everywhere outside the live shape (and
//!   extended upward to `y=0` in `island` mode so moving to the top edge never flickers).

use crate::comp_glass::{
    build_host_blur_brush, create_d2d_geometry_source,
    enable_host_backdrop_for_hwnd, invalidate_ui_comp_device,
    UiCompD3dDevice,
};
use crate::d2d_shared;
use crate::dpi::dpi_for_window;
use crate::imaging::Still;
use crate::paths;
use crate::session::local_hour_minute;
use crate::shell_icons::extract_shell_icon;
use crate::strings::to_wide;
use crate::widget_providers::{
    phase_cos, phase_sin, read_power_snapshot, trigger_screenshot, AlbumArtThumb,
    AudioBeatEnvelope, BrightnessController, MasterPeakMeter, MasterVolumeWatcher, MediaAction,
    MediaSessionInfo, MediaSessionWorker, WorkerConsumer,
};
use crate::widget_render::WidgetDib;
use litewall_core::json::Json;
use litewall_core::taskbar_hud::TelemetrySample;
use litewall_core::top_bar::{
    classify_app_activity, compute_anchor_window_rect, compute_cursor_eye_gaze,
    format_top_bar_clock, glow_theme_rgb, is_bottom_position, next_idle_variety,
    normalize_top_bar_scale, spring_step, spring_step_eps, top_bar_app_matches, TopBarSettings,
    UserActivityKind, TOP_BAR_GLOW_THEMES,
};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::UI::Composition::{
    CompositionBrush, CompositionEffectFactory, CompositionGeometricClip,
    CompositionGraphicsDevice, CompositionPath, CompositionPathGeometry, Compositor,
    ContainerVisual, Desktop::DesktopWindowTarget, SpriteVisual,
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1Brush, ID2D1DeviceContext, ID2D1Factory,
    ID2D1Factory1, ID2D1Geometry, ID2D1LinearGradientBrush, ID2D1PathGeometry,
    ID2D1RadialGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_GAMMA_2_2, D2D1_LAYER_OPTIONS_NONE,
    D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, CreateRoundRectRgn,
    DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC, GetMonitorInfoW, GetPixel, ReleaseDC,
    ScreenToClient, SelectObject, SetWindowRgn, BLENDFUNCTION, HDC, HMONITOR, MONITORINFO, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, ReleaseCapture, SetCapture, TrackMouseEvent, LASTINPUTINFO,
    TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_LBUTTON, VK_MENU, VK_RBUTTON, VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, ShellExecuteW, HDROP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetGUIThreadInfo,
    GetWindowLongPtrW, PostMessageW, RegisterClassExW, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, UpdateLayeredWindow, UpdateLayeredWindowIndirect, CS_HREDRAW, CS_VREDRAW,
    GUITHREADINFO, GWLP_USERDATA, HTCLIENT, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOSIZE, SW_HIDE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, UPDATELAYEREDWINDOWINFO, WM_CAPTURECHANGED, WM_DROPFILES,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_RBUTTONDOWN,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows_numerics::{Matrix3x2, Vector2};

const WM_MOUSELEAVE: u32 = 0x02A3;
const HTTRANSPARENT: isize = -1;

const TOP_BAR_CLASS: &str = "LiteWallpaper.TopBar";
const CANVAS_W_DIP: f32 = 740.0;
const CANVAS_H_DIP: f32 = 312.0;
const AUTO_REVEAL_STRIP_W_DIP: f32 = 280.0;
const AUTO_REVEAL_STRIP_H_DIP: f32 = 8.0;
const CONCAVE_EAR_DIP: f32 = 17.0;
const MAX_SHELF_ITEMS: usize = 12;
const MAX_VISIBLE_SHELF: usize = 5;
const EXP_W: f32 = 468.0;
const EXP_H: f32 = 206.0;
const SPLIT_GAP_IDLE_DIP: f32 = 18.0;

const AUTO_REVEAL_DWELL: Duration = Duration::from_millis(160);
const AUTO_REVEAL_CLOSE_PEEK: Duration = Duration::from_millis(800);
const LEAVE_DWELL: Duration = Duration::from_millis(150);
const OSD_DURATION: Duration = Duration::from_millis(2200);
const TOAST_DURATION: Duration = Duration::from_secs(4);
const MEDIA_REFRESH_INTERVAL: Duration = Duration::from_millis(1500);
const SYSTEM_REFRESH_INTERVAL: Duration = Duration::from_secs(5);
const STIFFNESS_EXPAND: f32 = 410.0;
const DAMPING_EXPAND: f32 = 37.5;
const STIFFNESS_COLLAPSE: f32 = 480.0;
const DAMPING_COLLAPSE: f32 = 44.5;
const DEFAULT_GOALS: [&str; 3] = ["Deep work", "Review inbox", "Stretch break"];

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(0.0001)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn user_idle_info() -> (u32, u32) {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let ok = unsafe { GetLastInputInfo(&mut info).as_bool() };
    if !ok {
        return (0, 0);
    }
    let now_tick = unsafe { windows::Win32::System::SystemInformation::GetTickCount() };
    (now_tick.wrapping_sub(info.dwTime) / 1000, info.dwTime)
}

#[cfg(test)]
#[allow(dead_code)]
fn user_idle_secs() -> u32 {
    user_idle_info().0
}

fn current_caret_screen_pos() -> Option<(f32, f32)> {
    unsafe {
        let mut gui = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(0, &mut gui).is_err() || gui.hwndCaret.0.is_null() {
            return None;
        }
        let r = gui.rcCaret;
        if r.right <= r.left && r.bottom <= r.top {
            return None;
        }
        let mut pt = POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        };
        if ClientToScreen(gui.hwndCaret, &mut pt).as_bool() {
            Some((pt.x as f32, pt.y as f32))
        } else {
            None
        }
    }
}

const CURSOR_IDLE_TIMEOUT: Duration = Duration::from_secs(5);
const CURSOR_ACTIVE_POLL_INTERVAL: Duration = Duration::from_millis(50);
const CURSOR_ACTIVE_POLL_LOW_END: Duration = Duration::from_millis(120);
const CURSOR_IDLE_POLL_INTERVAL: Duration = Duration::from_millis(200);
const CURSOR_GAZE_RANGE_X: f32 = 4.6;
const CURSOR_GAZE_RANGE_Y: f32 = 2.5;
const CURSOR_GAZE_FALLOFF_PX: f32 = 240.0;
const TYPING_ACTIVE_WINDOW: Duration = Duration::from_millis(1800);
const TYPING_RATE_WINDOW: Duration = Duration::from_millis(1600);
const FAST_CURSOR_SPEED_PX_S: f32 = 1650.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CursorObserveResult {
    moved: bool,
    started: bool,
    became_idle: bool,
    shook: bool,
}

#[derive(Default)]
struct CursorActivityState {
    last_cursor: Option<(i32, i32)>,
    last_cursor_move_at: Option<Instant>,
    last_poll_at: Option<Instant>,
    cursor_velocity: f32,
    cursor_proximity: f32,
    shake_last_x: i32,
    shake_dir: i8,
    shake_count: u8,
    shake_window: Option<Instant>,
    last_input_tick: Option<u32>,
    key_times: VecDeque<Instant>,
    last_caret_screen: Option<(f32, f32, Instant)>,
    last_clipboard_seq: Option<u32>,
    tracking: bool,
    fg_category: &'static str,
    mic_active: bool,
    cam_active: bool,
    activity: UserActivityKind,
}

impl CursorActivityState {
    fn new() -> Self {
        Self {
            fg_category: "general",
            activity: UserActivityKind::Idle,
            ..Self::default()
        }
    }

    fn observe_cursor(&mut self, pos: (i32, i32), now: Instant) -> CursorObserveResult {
        let mut res = CursorObserveResult {
            moved: false,
            started: false,
            became_idle: false,
            shook: false,
        };
        let dt = self
            .last_poll_at
            .map(|t| now.saturating_duration_since(t).as_secs_f32())
            .unwrap_or(0.033)
            .clamp(0.008, 0.5);
        self.last_poll_at = Some(now);
        match self.last_cursor.replace(pos) {
            None => {
                self.shake_last_x = pos.0;
            }
            Some(prev) if prev != pos => {
                res.moved = true;
                let was_tracking = self.tracking;
                self.tracking = true;
                self.last_cursor_move_at = Some(now);
                res.started = !was_tracking;
                let dx = (pos.0 - prev.0) as f32;
                let dy = (pos.1 - prev.1) as f32;
                let inst_speed = dx.hypot(dy) / dt;
                self.cursor_velocity = self.cursor_velocity * 0.55 + inst_speed * 0.45;
                // Detect rapid left-right cursor shaking across desktop -> playful Dizzy!
                let sdx = pos.0 - self.shake_last_x;
                if sdx.abs() >= 75 {
                    let dir: i8 = if sdx > 0 { 1 } else { -1 };
                    self.shake_last_x = pos.0;
                    let in_win = self
                        .shake_window
                        .is_some_and(|w| now.saturating_duration_since(w) <= Duration::from_millis(950));
                    if !in_win {
                        self.shake_window = Some(now);
                        self.shake_dir = dir;
                        self.shake_count = 1;
                    } else if dir != self.shake_dir {
                        self.shake_dir = dir;
                        self.shake_count = self.shake_count.saturating_add(1);
                        if self.shake_count >= 5 {
                            self.shake_count = 0;
                            self.shake_window = None;
                            res.shook = true;
                        }
                    }
                }
            }
            Some(_) => {
                self.cursor_velocity *= 0.65;
                if self.cursor_velocity < 10.0 {
                    self.cursor_velocity = 0.0;
                }
                if self.tracking
                    && self
                        .last_cursor_move_at
                        .is_none_or(|t| now.saturating_duration_since(t) >= CURSOR_IDLE_TIMEOUT)
                {
                    self.tracking = false;
                    self.last_cursor_move_at = None;
                    res.became_idle = true;
                }
            }
        }
        res
    }

    fn observe_input_tick(
        &mut self,
        tick: u32,
        cursor_moved: bool,
        btn_down: bool,
        caret_screen: Option<(f32, f32)>,
        now: Instant,
    ) -> bool {
        let mut recorded_key = false;
        match self.last_input_tick.replace(tick) {
            Some(prev) if prev != tick && !cursor_moved && !btn_down => {
                while self
                    .key_times
                    .front()
                    .is_some_and(|&t| now.saturating_duration_since(t) > Duration::from_millis(2500))
                {
                    self.key_times.pop_front();
                }
                if self.key_times.len() >= 32 {
                    self.key_times.pop_front();
                }
                self.key_times.push_back(now);
                if let Some((cx, cy)) = caret_screen {
                    self.last_caret_screen = Some((cx, cy, now));
                }
                recorded_key = true;
            }
            _ => {}
        }
        recorded_key
    }

    fn observe_clipboard(&mut self, seq: u32) -> bool {
        matches!(self.last_clipboard_seq.replace(seq), Some(prev) if prev != seq)
    }

    fn typing_state(&self, now: Instant) -> (bool, f32) {
        let Some(&last) = self.key_times.back() else {
            return (false, 0.0);
        };
        if now.saturating_duration_since(last) > TYPING_ACTIVE_WINDOW {
            return (false, 0.0);
        }
        let recent = self
            .key_times
            .iter()
            .filter(|&&t| now.saturating_duration_since(t) <= TYPING_RATE_WINDOW)
            .count();
        let hz = recent as f32 / TYPING_RATE_WINDOW.as_secs_f32();
        (true, hz)
    }

    fn active_caret(&self, now: Instant) -> Option<(f32, f32)> {
        self.last_caret_screen.and_then(|(x, y, at)| {
            (now.saturating_duration_since(at) <= Duration::from_secs(3)).then_some((x, y))
        })
    }

    fn reset(&mut self) {
        self.last_cursor = None;
        self.last_cursor_move_at = None;
        self.last_poll_at = None;
        self.cursor_velocity = 0.0;
        self.cursor_proximity = 0.0;
        self.shake_count = 0;
        self.shake_dir = 0;
        self.shake_window = None;
        self.last_caret_screen = None;
        self.tracking = false;
        self.key_times.clear();
        self.activity = UserActivityKind::Idle;
    }
}

/// Shared handle guard so `PrivacyActivityWatcher::drop` signals the stop event
/// without closing it while the background thread may still be waiting on it.
struct EventHandleGuard(std::sync::atomic::AtomicUsize);

impl EventHandleGuard {
    fn new(handle: windows::Win32::Foundation::HANDLE) -> Self {
        Self(std::sync::atomic::AtomicUsize::new(handle.0 as usize))
    }

    fn raw(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }

    fn signal(&self) {
        let raw = self.0.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                let _ = windows::Win32::System::Threading::SetEvent(
                    windows::Win32::Foundation::HANDLE(raw as *mut c_void),
                );
            }
        }
    }
}

impl Drop for EventHandleGuard {
    fn drop(&mut self) {
        let raw = self.0.swap(0, Ordering::AcqRel);
        if raw != 0 {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(
                    windows::Win32::Foundation::HANDLE(raw as *mut c_void),
                );
            }
        }
    }
}

/// Zero-polling Windows camera/microphone ConsentStore watcher woken solely by
/// `RegNotifyChangeKeyValue` (0% idle CPU, zero hooks, zero background polling).
struct PrivacyActivityWatcher {
    mic_active: Arc<std::sync::atomic::AtomicBool>,
    cam_active: Arc<std::sync::atomic::AtomicBool>,
    stop_event: Option<Arc<EventHandleGuard>>,
    wake_hwnd: Arc<std::sync::atomic::AtomicIsize>,
    wake_msg: Arc<AtomicU32>,
    started: bool,
}

impl Default for PrivacyActivityWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl PrivacyActivityWatcher {
    fn new() -> Self {
        Self {
            mic_active: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cam_active: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            stop_event: None,
            wake_hwnd: Arc::new(std::sync::atomic::AtomicIsize::new(0)),
            wake_msg: Arc::new(AtomicU32::new(0)),
            started: false,
        }
    }

    fn set_wake_target(&mut self, hwnd: HWND, msg: u32) {
        self.wake_hwnd.store(hwnd.0 as isize, Ordering::Release);
        self.wake_msg.store(msg, Ordering::Release);
    }

    fn ensure_started(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        let stop_ev = unsafe {
            windows::Win32::System::Threading::CreateEventW(None, true, false, None).ok()
        };
        let Some(stop_ev) = stop_ev else {
            return;
        };
        let stop_guard = Arc::new(EventHandleGuard::new(stop_ev));
        self.stop_event = Some(Arc::clone(&stop_guard));
        let mic = Arc::clone(&self.mic_active);
        let cam = Arc::clone(&self.cam_active);
        let whwnd = Arc::clone(&self.wake_hwnd);
        let wmsg = Arc::clone(&self.wake_msg);
        let _ = std::thread::Builder::new()
            .name("litewall-privacy-watch".into())
            .spawn(move || unsafe {
                let stop_raw = stop_guard.raw();
                use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
                use windows::Win32::System::Registry::{
                    RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
                    KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
                };
                use windows::Win32::System::Threading::{
                    CreateEventW, WaitForMultipleObjects, INFINITE,
                };
                let keys_cfg = [
                    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone",
                    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged",
                    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam",
                    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam\NonPackaged",
                ];
                let mut open_keys: Vec<(HKEY, HANDLE)> = Vec::new();
                for path in keys_cfg {
                    let wp = to_wide(path);
                    let mut hk = HKEY::default();
                    if RegOpenKeyExW(
                        HKEY_CURRENT_USER,
                        PCWSTR(wp.as_ptr()),
                        Some(0),
                        KEY_READ | KEY_NOTIFY,
                        &mut hk,
                    )
                    .is_ok()
                    {
                        if let Ok(ev) = CreateEventW(None, false, false, None) {
                            open_keys.push((hk, ev));
                        } else {
                            let _ = RegCloseKey(hk);
                        }
                    }
                }
                let mut last_mic = read_consent_store_active("microphone");
                let mut last_cam = read_consent_store_active("webcam");
                mic.store(last_mic, Ordering::Release);
                cam.store(last_cam, Ordering::Release);
                if last_mic || last_cam {
                    let h = whwnd.load(Ordering::Acquire);
                    let m = wmsg.load(Ordering::Acquire);
                    if h != 0 && m != 0 {
                        let _ = PostMessageW(Some(HWND(h as *mut c_void)), m, WPARAM(0), LPARAM(0));
                    }
                }
                if !open_keys.is_empty() {
                    let mut handles: Vec<HANDLE> = Vec::with_capacity(open_keys.len() + 1);
                    handles.push(HANDLE(stop_raw as *mut c_void));
                    for &(hk, ev) in &open_keys {
                        let _ = RegNotifyChangeKeyValue(
                            hk,
                            true,
                            REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                            Some(ev),
                            true,
                        );
                        handles.push(ev);
                    }
                    loop {
                        let wait = WaitForMultipleObjects(&handles, false, INFINITE);
                        if wait == WAIT_OBJECT_0 {
                            break;
                        }
                        let idx = (wait.0.saturating_sub(WAIT_OBJECT_0.0)) as usize;
                        if idx == 0 || idx > open_keys.len() {
                            break;
                        }
                        let (hk, ev) = open_keys[idx - 1];
                        let _ = RegNotifyChangeKeyValue(
                            hk,
                            true,
                            REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                            Some(ev),
                            true,
                        );
                        let nm = read_consent_store_active("microphone");
                        let nc = read_consent_store_active("webcam");
                        if nm != last_mic || nc != last_cam {
                            last_mic = nm;
                            last_cam = nc;
                            mic.store(nm, Ordering::Release);
                            cam.store(nc, Ordering::Release);
                            let h = whwnd.load(Ordering::Acquire);
                            let m = wmsg.load(Ordering::Acquire);
                            if h != 0 && m != 0 {
                                let _ = PostMessageW(
                                    Some(HWND(h as *mut c_void)),
                                    m,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                    for (hk, ev) in open_keys {
                        let _ = RegCloseKey(hk);
                        let _ = windows::Win32::Foundation::CloseHandle(ev);
                    }
                }
            });
    }

    fn stop(&mut self) {
        if let Some(ev) = self.stop_event.take() {
            ev.signal();
        }
        self.started = false;
        self.mic_active.store(false, Ordering::Release);
        self.cam_active.store(false, Ordering::Release);
    }

    fn state(&self) -> (bool, bool) {
        (
            self.mic_active.load(Ordering::Acquire),
            self.cam_active.load(Ordering::Acquire),
        )
    }
}

impl Drop for PrivacyActivityWatcher {
    fn drop(&mut self) {
        if let Some(ev) = self.stop_event.take() {
            ev.signal();
        }
    }
}

fn read_consent_store_active(device: &str) -> bool {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_READ, REG_QWORD,
    };
    use windows::Win32::System::SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64};

    unsafe {
        let now_ft: FILETIME = GetSystemTimeAsFileTime();
        let now_100ns = (u64::from(now_ft.dwHighDateTime) << 32) | u64::from(now_ft.dwLowDateTime);
        let boot_100ns = now_100ns.saturating_sub(GetTickCount64().saturating_mul(10_000));

        let read_qword = |hk: HKEY, name: &str| -> Option<u64> {
            let wn = to_wide(name);
            let mut val = 0u64;
            let mut sz = std::mem::size_of::<u64>() as u32;
            let mut ty = REG_QWORD;
            if RegQueryValueExW(
                hk,
                PCWSTR(wn.as_ptr()),
                None,
                Some(&mut ty),
                Some((&mut val as *mut u64).cast()),
                Some(&mut sz),
            )
            .is_ok()
                && sz == 8
            {
                Some(val)
            } else {
                None
            }
        };

        let check_parent = |subpath: &str, skip_non_packaged: bool| -> bool {
            let wp = to_wide(subpath);
            let mut parent = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(wp.as_ptr()),
                Some(0),
                KEY_READ,
                &mut parent,
            )
            .is_err()
            {
                return false;
            }
            let mut found = false;
            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 256];
                let mut name_len = name_buf.len() as u32;
                if RegEnumKeyExW(
                    parent,
                    idx,
                    Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    None,
                    None,
                    None,
                )
                .is_err()
                {
                    break;
                }
                idx += 1;
                let sub = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if skip_non_packaged && sub.eq_ignore_ascii_case("NonPackaged") {
                    continue;
                }
                let ws = to_wide(&sub);
                let mut child = HKEY::default();
                if RegOpenKeyExW(parent, PCWSTR(ws.as_ptr()), Some(0), KEY_READ, &mut child).is_ok()
                {
                    let start = read_qword(child, "LastUsedTimeStart");
                    let stop = read_qword(child, "LastUsedTimeStop");
                    let _ = RegCloseKey(child);
                    if start.is_some_and(|s| s > boot_100ns) && stop == Some(0) {
                        found = true;
                        break;
                    }
                }
            }
            let _ = RegCloseKey(parent);
            found
        };

        let base = format!(
            r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{device}"
        );
        check_parent(&base, true) || check_parent(&format!(r"{base}\NonPackaged"), false)
    }
}

fn bar_mascot_screen_center(
    bar: &BarMonitor,
    island_rect: Frect,
    sc: f32,
    settings: &TopBarSettings,
    bottom_anchored: bool,
    is_media: bool,
) -> (f32, f32) {
    let scale = bar.dpi as f32 / 96.0;
    let sc_eff = sc.clamp(0.5, 2.0);
    let (local_x, local_y) = if is_media && settings.mascot != "off" && island_rect.w >= 190.0 {
        (island_rect.x + island_rect.w - 58.0, island_rect.y + island_rect.h * 0.5)
    } else if settings.mode == "split" {
        let half_w = ((island_rect.w - SPLIT_GAP_IDLE_DIP) * 0.5).max(32.0);
        (island_rect.x + half_w * 0.5, island_rect.y + island_rect.h * 0.5)
    } else if settings.mode == "orb" {
        let ox = if settings.minimal_notch {
            island_rect.x + island_rect.w * 0.5
        } else {
            island_rect.x + 22.0
        };
        (ox, island_rect.y + island_rect.h * 0.5)
    } else if settings.minimal_notch {
        (island_rect.x + island_rect.w * 0.5, island_rect.y + island_rect.h * 0.5)
    } else {
        (island_rect.x + 25.0, island_rect.y + island_rect.h * 0.5)
    };
    let cx_px = bar.canvas_w_dip * 0.5 * scale;
    let pivot_y_px = if bottom_anchored {
        CANVAS_H_DIP * scale
    } else {
        0.0
    };
    let sx = bar.win_left as f32 + cx_px + (local_x * scale - cx_px) * sc_eff;
    let sy = bar.win_top as f32 + pivot_y_px + (local_y * scale - pivot_y_px) * sc_eff;
    (sx, sy)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MascotMood {
    Calm,
    Happy,
    Love,
    Sleepy,
    Surprised,
    Vibing,
    Wink,
    Curious,
    Focused,
    Straining,
    Starry,
    LowBattery,
    Hush,
    Typing,
    Coding,
    Listening,
    CameraOn,
    Drowsy,
    Dizzy,
    Excited,
}

impl MascotMood {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Calm => "calm",
            Self::Happy => "happy",
            Self::Love => "love",
            Self::Sleepy => "sleepy",
            Self::Surprised => "surprised",
            Self::Vibing => "vibing",
            Self::Wink => "wink",
            Self::Curious => "curious",
            Self::Focused => "focused",
            Self::Straining => "straining",
            Self::Starry => "starry",
            Self::LowBattery => "low-battery",
            Self::Hush => "hush",
            Self::Typing => "typing",
            Self::Coding => "coding",
            Self::Listening => "listening",
            Self::CameraOn => "camera",
            Self::Drowsy => "drowsy",
            Self::Dizzy => "dizzy",
            Self::Excited => "excited",
        }
    }
}

unsafe fn add_rounded_rect_figure(
    sink: &windows::Win32::Graphics::Direct2D::ID2D1GeometrySink,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
) {
    let rr = r.min(w * 0.5).min(h * 0.5).max(0.0);
    if rr <= 0.1 {
        sink.BeginFigure(Vector2::new(x, y), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(Vector2::new(x + w, y));
        sink.AddLine(Vector2::new(x + w, y + h));
        sink.AddLine(Vector2::new(x, y + h));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        return;
    }
    let sz = D2D_SIZE_F { width: rr, height: rr };
    sink.BeginFigure(Vector2::new(x + rr, y), D2D1_FIGURE_BEGIN_FILLED);
    sink.AddLine(Vector2::new(x + w - rr, y));
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: Vector2::new(x + w, y + rr),
        size: sz,
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    });
    sink.AddLine(Vector2::new(x + w, y + h - rr));
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: Vector2::new(x + w - rr, y + h),
        size: sz,
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    });
    sink.AddLine(Vector2::new(x + rr, y + h));
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: Vector2::new(x, y + h - rr),
        size: sz,
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    });
    sink.AddLine(Vector2::new(x, y + rr));
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: Vector2::new(x + rr, y),
        size: sz,
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    });
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
}

unsafe fn build_split_pills_path(
    factory: &ID2D1Factory,
    rect: Frect,
    radius: f32,
    gap: f32,
) -> Option<ID2D1PathGeometry> {
    let g = factory.CreatePathGeometry().ok()?;
    let sink = g.Open().ok()?;
    let g_eff = gap.max(0.0);
    if g_eff <= 0.8 {
        add_rounded_rect_figure(&sink, rect.x, rect.y, rect.w, rect.h, radius);
    } else {
        let half_w = ((rect.w - g_eff) * 0.5).max(8.0);
        add_rounded_rect_figure(&sink, rect.x, rect.y, half_w, rect.h, radius);
        add_rounded_rect_figure(
            &sink,
            rect.x + half_w + g_eff,
            rect.y,
            half_w,
            rect.h,
            radius,
        );
    }
    sink.Close().ok()?;
    Some(g)
}

// ---------- Dynamic CoreMessaging & winmm loaders (zero forbidden static imports) ----------

type TimePeriodFn = unsafe extern "system" fn(u32) -> u32;
fn winmm_time_period_fns() -> Option<(TimePeriodFn, TimePeriodFn)> {
    static FNS: OnceLock<Option<(TimePeriodFn, TimePeriodFn)>> = OnceLock::new();
    *FNS.get_or_init(|| unsafe {
        let hmod = LoadLibraryW(windows::core::w!("winmm.dll")).ok()?;
        let begin = GetProcAddress(hmod, PCSTR(c"timeBeginPeriod".as_ptr().cast()))?;
        let end = GetProcAddress(hmod, PCSTR(c"timeEndPeriod".as_ptr().cast()))?;
        Some((
            std::mem::transmute::<usize, TimePeriodFn>(begin as usize),
            std::mem::transmute::<usize, TimePeriodFn>(end as usize),
        ))
    })
}

// ---------- GPU Windows.UI.Composition runtime (dedicated UI-only D3D11 device) ----------

struct TopBarCompRuntime {
    _base: Arc<crate::comp_glass::SharedUiCompBase>,
    shared_gpu: Arc<UiCompD3dDevice>,
    d2d_factory: ID2D1Factory1,
    compositor: Compositor,
    gfx_device: CompositionGraphicsDevice,
    _effect_factory: Option<CompositionEffectFactory>,
    backdrop_brush: CompositionBrush,
    generation: u64,
}

impl TopBarCompRuntime {
    fn new(generation: u64) -> Option<Self> {
        let base = crate::comp_glass::acquire_shared_ui_comp()?;
        unsafe {
            let bd = base.compositor.CreateBackdropBrush().ok()?;
            let (effect_factory, backdrop_brush) =
                match build_host_blur_brush(&base.compositor, &bd, 24.0, 1.38) {
                    Some((fac, eb)) => (Some(fac), eb.cast::<CompositionBrush>().ok()?),
                    None => (None, bd.cast::<CompositionBrush>().ok()?),
                };
            Some(Self {
                shared_gpu: Arc::clone(&base.shared_gpu),
                d2d_factory: base.d2d_factory.clone(),
                compositor: base.compositor.clone(),
                gfx_device: base.gfx_device.clone(),
                _base: base,
                _effect_factory: effect_factory,
                backdrop_brush,
                generation,
            })
        }
    }

    fn trim(&self) {
        crate::gpu_shared::trim_device_only(&self.shared_gpu.device);
    }
}

struct CompBarVisuals {
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
    backdrop_visual: SpriteVisual,
    clip_geo: CompositionPathGeometry,
    _clip: CompositionGeometricClip,
    _ui_visual: SpriteVisual,
    surface_interop: ICompositionDrawingSurfaceInterop,
    last_clip_key: [i32; 7],
    last_bd_opacity_q: i32,
}

impl CompBarVisuals {
    fn new(rt: &TopBarCompRuntime, hwnd: HWND, px_w: i32, px_h: i32) -> Option<Self> {
        unsafe {
            let desktop_interop: ICompositorDesktopInterop = rt.compositor.cast().ok()?;
            let target = desktop_interop.CreateDesktopWindowTarget(hwnd, false).ok()?;
            let root = rt.compositor.CreateContainerVisual().ok()?;
            root.SetSize(Vector2::new(px_w as f32, px_h as f32)).ok()?;
            target.SetRoot(&root).ok()?;

            // Layer 0: live frosted-glass HostBackdropBrush clipped to the exact live geometry.
            let backdrop_visual = rt.compositor.CreateSpriteVisual().ok()?;
            backdrop_visual
                .SetSize(Vector2::new(px_w as f32, px_h as f32))
                .ok()?;
            backdrop_visual.SetBrush(&rt.backdrop_brush).ok()?;
            backdrop_visual.SetOpacity(0.0).ok()?;

            let clip_geo = rt.compositor.CreatePathGeometry().ok()?;
            let clip = rt.compositor.CreateGeometricClipWithGeometry(&clip_geo).ok()?;
            backdrop_visual.SetClip(&clip).ok()?;

            // Layer 1: GPU Direct2D UI surface.
            let surface = rt
                .gfx_device
                .CreateDrawingSurface2(
                    SizeInt32 {
                        Width: px_w,
                        Height: px_h,
                    },
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    DirectXAlphaMode::Premultiplied,
                )
                .ok()?;
            let surface_brush = rt.compositor.CreateSurfaceBrushWithSurface(&surface).ok()?;
            let ui_visual = rt.compositor.CreateSpriteVisual().ok()?;
            ui_visual
                .SetSize(Vector2::new(px_w as f32, px_h as f32))
                .ok()?;
            ui_visual.SetBrush(&surface_brush).ok()?;
            let surface_interop: ICompositionDrawingSurfaceInterop = surface.cast().ok()?;

            let children = root.Children().ok()?;
            children.InsertAtTop(&backdrop_visual).ok()?;
            children.InsertAtTop(&ui_visual).ok()?;

            Some(Self {
                _target: target,
                _root: root,
                backdrop_visual,
                clip_geo,
                _clip: clip,
                _ui_visual: ui_visual,
                surface_interop,
                last_clip_key: [i32::MIN; 7],
                last_bd_opacity_q: -1,
            })
        }
    }
}

fn scale_to_base_dip_anchored(
    x_dip: f32,
    y_dip: f32,
    canvas_w_dip: f32,
    sc: f32,
    bottom_anchored: bool,
) -> (f32, f32) {
    let s = if sc.is_finite() && sc > 0.25 { sc } else { 1.0 };
    let cx = canvas_w_dip * 0.5;
    let pivot_y = if bottom_anchored { CANVAS_H_DIP } else { 0.0 };
    (cx + (x_dip - cx) / s, pivot_y + (y_dip - pivot_y) / s)
}

#[cfg(test)]
fn scale_to_base_dip(x_dip: f32, y_dip: f32, canvas_w_dip: f32, sc: f32) -> (f32, f32) {
    scale_to_base_dip_anchored(x_dip, y_dip, canvas_w_dip, sc, false)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TopBarAction {
    TogglePlayback,
    NextWallpaper,
    ActivateLockScreen,
    OpenStudio,
    SettingsChanged(Box<TopBarSettings>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotchPage {
    Media = 0,
    Shelf = 1,
    Focus = 2,
    Controls = 3,
    System = 4,
}

impl NotchPage {
    fn title(self) -> &'static str {
        match self {
            Self::Media => "NOW PLAYING",
            Self::Shelf => "SHELF",
            Self::Focus => "FOCUS",
            Self::Controls => "CONTROLS",
            Self::System => "SYSTEM",
        }
    }

    fn tab_label(self) -> &'static str {
        match self {
            Self::Media => "Media",
            Self::Shelf => "Shelf",
            Self::Focus => "Focus",
            Self::Controls => "Controls",
            Self::System => "System",
        }
    }
}

fn visible_hub_pages(settings: &TopBarSettings) -> Vec<NotchPage> {
    let mut pages = Vec::with_capacity(5);
    if settings.show_media {
        pages.push(NotchPage::Media);
    }
    if settings.show_shelf {
        pages.push(NotchPage::Shelf);
    }
    if settings.show_focus {
        pages.push(NotchPage::Focus);
    }
    pages.push(NotchPage::Controls);
    pages.push(NotchPage::System);
    pages
}

#[derive(Clone, Debug)]
struct ToastNotice {
    title: String,
    detail: String,
    expires_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OsdKind {
    Volume,
    Brightness,
}

#[derive(Clone, Copy, Debug)]
struct OsdNotice {
    kind: OsdKind,
    pct: u8,
    muted: bool,
    expires_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IslandState {
    Hidden,
    Idle,
    Media,
    Timer,
    Osd,
    Toast,
    Expanded,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum HitZone {
    None,
    ExpandToggle,
    Collapse,
    LockToggle,
    PinToggle,
    CycleGlow,
    PageSelect(NotchPage),
    QuickPlayPause,
    QuickNext,
    QuickLock,
    QuickShot,
    QuickStudio,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaSeek(f32, f32),
    VolumeIcon,
    VolumeSlider(f32, f32),
    BrightnessSlider(f32, f32),
    TimerPreset(u32),
    TimerTogglePause,
    TimerReset,
    GoalToggle(usize),
    ShelfOpen(usize),
    ShelfRemove(usize),
    ShelfClearAll,
    ToastDismiss,
}

#[derive(Clone, Copy, Debug, Default)]
struct Frect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Frect {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SpringVal {
    val: f32,
    vel: f32,
    target: f32,
}

impl SpringVal {
    fn new(v: f32) -> Self {
        Self {
            val: v,
            vel: 0.0,
            target: v,
        }
    }
    fn set_target(&mut self, t: f32) {
        self.target = t;
    }
    fn snap(&mut self, v: f32) {
        self.val = v;
        self.vel = 0.0;
        self.target = v;
    }
    fn step(&mut self, dt: f32, stiffness: f32, damping: f32) -> bool {
        let (nv, nvel) = spring_step(self.val, self.vel, self.target, dt, stiffness, damping);
        let changed = (nv - self.val).abs() > 0.002 || (nvel - self.vel).abs() > 0.005;
        self.val = nv;
        self.vel = nvel;
        changed
    }
    fn step_unit(&mut self, dt: f32, stiffness: f32, damping: f32) -> bool {
        let (nv, nvel) =
            spring_step_eps(self.val, self.vel, self.target, dt, stiffness, damping, 0.002, 0.01);
        let changed = (nv - self.val).abs() > 0.0005 || (nvel - self.vel).abs() > 0.001;
        self.val = nv;
        self.vel = nvel;
        changed
    }
    fn is_moving(&self) -> bool {
        (self.val - self.target).abs() > 0.004 || self.vel.abs() > 0.02
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DragTarget {
    Brightness(f32, f32),
    Volume(f32, f32),
    Seek(f32, f32),
    Reposition {
        start_cursor: (i32, i32),
        start_win_left: i32,
        start_win_top: i32,
        moved: bool,
    },
}

#[derive(Clone)]
struct ShelfItem {
    path: String,
    name: String,
    size_label: String,
    icon: Option<Arc<Still>>,
}

#[allow(clippy::too_many_arguments)]
fn compute_comp_rgn_px(
    mode: &str,
    state: IslandState,
    expand_p: f32,
    island_rect: Frect,
    expanded_rect: Frect,
    canvas_w_dip: f32,
    sc: f32,
    ear: f32,
    extra_top_dip: f32,
    scale: f32,
    px_w: i32,
    px_h: i32,
    bottom_anchored: bool,
) -> (RECT, i32) {
    let is_exp = state == IslandState::Expanded || expand_p > 0.02;
    let (left_dip, top_dip, right_dip, bottom_dip, r_dip) =
        if mode == "auto-reveal" && state == IslandState::Hidden && !is_exp {
            let sx0 = (canvas_w_dip - AUTO_REVEAL_STRIP_W_DIP) * 0.5 - 4.0;
            let (t, b) = if bottom_anchored {
                (CANVAS_H_DIP - AUTO_REVEAL_STRIP_H_DIP - 6.0, CANVAS_H_DIP)
            } else {
                (0.0, AUTO_REVEAL_STRIP_H_DIP + 6.0)
            };
            (sx0, t, sx0 + AUTO_REVEAL_STRIP_W_DIP + 8.0, b, 6.0)
        } else {
            let cx = canvas_w_dip * 0.5;
            let pivot_y = if bottom_anchored { CANVAS_H_DIP } else { 0.0 };
            let (pad_x, pad_b, env_l, env_r, env_t, env_b, rad) = if is_exp {
                (
                    ear + 10.0,
                    12.0,
                    island_rect.x.min(expanded_rect.x),
                    (island_rect.x + island_rect.w).max(expanded_rect.x + expanded_rect.w),
                    island_rect.y.min(expanded_rect.y),
                    (island_rect.y + island_rect.h).max(expanded_rect.y + expanded_rect.h),
                    24.0,
                )
            } else {
                // Keep split-mode horizontal envelope wide enough to span the idle split gap
                // so hovering the outer edge never shrinks SetWindowRgn under the cursor.
                let min_split_half = if mode == "split" {
                    (island_rect.w * 0.5) + SPLIT_GAP_IDLE_DIP * 0.5
                } else {
                    island_rect.w * 0.5
                };
                let icx = island_rect.x + island_rect.w * 0.5;
                (
                    ear + 10.0,
                    10.0,
                    island_rect.x.min(icx - min_split_half),
                    (island_rect.x + island_rect.w).max(icx + min_split_half),
                    (island_rect.y - extra_top_dip).max(0.0),
                    island_rect.y + island_rect.h,
                    (island_rect.h * 0.5 + 3.0).max(10.0),
                )
            };
            let sx0 = cx + (env_l - pad_x - cx) * sc;
            let sx1 = cx + (env_r + pad_x - cx) * sc;
            let sy0 = if bottom_anchored {
                pivot_y + (env_t - pad_b - pivot_y) * sc
            } else if mode == "notch" || (mode == "auto-reveal" && !is_exp) {
                0.0
            } else {
                (env_t - 3.0) * sc
            };
            let sy1 = if bottom_anchored {
                CANVAS_H_DIP
            } else {
                (env_b + pad_b) * sc
            };
            (sx0, sy0, sx1, sy1, rad * sc)
        };
    let left = (left_dip * scale).floor().clamp(0.0, px_w as f32) as i32;
    let top = (top_dip * scale).floor().clamp(0.0, px_h as f32) as i32;
    let right = (right_dip * scale).ceil().clamp(0.0, px_w as f32) as i32;
    let bottom = (bottom_dip * scale).ceil().clamp(0.0, px_h as f32) as i32;
    let rect = RECT {
        left,
        top: top.min(px_h - 1),
        right: right.max(left + 1).min(px_w),
        bottom: bottom.max(top + 1).min(px_h),
    };
    let diam = ((r_dip * 2.0 * scale).round() as i32).clamp(2, (rect.bottom - rect.top).max(2));
    (rect, diam)
}

struct BarMonitor {
    monitor: isize,
    mon_left: i32,
    mon_top: i32,
    mon_right: i32,
    mon_bottom: i32,
    work_bottom: i32,
    bar_hwnd: HWND,
    dpi: u32,
    canvas_w_dip: f32,
    win_left: i32,
    win_top: i32,
    shown: bool,
    hidden_for_fs: bool,
    has_painted: bool,
    last_dirty_px: RECT,
    last_rgn_px: RECT,
    dib: Option<WidgetDib>,
    comp: Option<CompBarVisuals>,
}

#[derive(Clone, Copy, Debug)]
struct HitShape {
    is_auto_reveal: bool,
    is_island: bool,
    bottom_anchored: bool,
    auto_reveal_hidden: bool,
    expanded_or_hovered: bool,
    rect_dip: Frect,
    expanded_rect_dip: Frect,
    canvas_w_dip: f32,
    scale_factor: f32,
    extra_ear_dip: f32,
}

enum BarEvent {
    MouseMove(isize, f32, f32),
    MouseLeave(isize),
    MouseDown(isize, f32, f32, bool),
    RightDown(isize, f32, f32),
    MouseUp(isize, f32, f32),
    MouseWheel(isize, i32, bool),
    FilesDropped(isize, Vec<String>),
    CaptureLost,
}

/// Computes the clamped `(win_left, win_top)` during Alt+drag so the visible pill can
/// travel all the way from the monitor top edge to `work_bottom - pill_h_px` (issue #65).
#[allow(clippy::too_many_arguments)]
fn compute_reposition_drag_window_pos(
    mon: (i32, i32, i32, i32),
    work_bottom: i32,
    start_win: (i32, i32),
    delta: (i32, i32),
    canvas_w_px: i32,
    pill_offset_y_px: i32,
    pill_h_px: i32,
) -> (i32, i32) {
    let (mon_l, mon_t, mon_r, mon_b) = mon;
    let eff_work_b = if work_bottom > mon_t && work_bottom <= mon_b {
        work_bottom
    } else {
        mon_b
    };
    let half_w = canvas_w_px / 2;
    let nx = (start_win.0 + delta.0).clamp(mon_l - half_w + 32, mon_r - half_w - 32);
    let min_win_y = mon_t - pill_offset_y_px;
    let max_pill_top = (eff_work_b - pill_h_px.max(1)).max(mon_t);
    let max_win_y = max_pill_top - pill_offset_y_px;
    let ny = (start_win.1 + delta.1).clamp(min_win_y.min(max_win_y), max_win_y);
    (nx, ny)
}

/// Inverts `compute_anchor_window_rect` for `"custom"` positioning so releasing an Alt+drag
/// leaves the visible pill exactly where the user dropped it with zero jump.
#[allow(clippy::too_many_arguments)]
fn compute_reposition_custom_pct(
    mon: (i32, i32, i32, i32),
    work_bottom: i32,
    win_pos: (i32, i32),
    scale: f32,
    sc: f32,
    canvas_w_dip: f32,
    exp_w_dip: f32,
    pill_offset_y_px: i32,
) -> (u8, u8) {
    let (mon_l, mon_t, mon_r, mon_b) = mon;
    let s = scale.max(0.5);
    let sc_eff = sc.clamp(0.5, 2.0);
    let pw = (canvas_w_dip * s).round() as i32;
    let half_exp_px = (exp_w_dip * 0.5 * sc_eff * s).round() as i32;
    let margin_px = (12.0 * s).round() as i32;
    let mid_cx = mon_l + (mon_r - mon_l) / 2;
    let min_cx = (mon_l + half_exp_px + margin_px).min(mid_cx);
    let max_cx = (mon_r - half_exp_px - margin_px).max(mid_cx);
    let cx = win_pos.0 + pw / 2;
    let x_pct = if max_cx > min_cx {
        (((cx - min_cx) as f32 / (max_cx - min_cx) as f32) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    } else {
        50
    };
    let eff_work_b = if work_bottom > mon_t && work_bottom <= mon_b {
        work_bottom
    } else {
        mon_b
    };
    let pill_min_y = mon_t + (8.0 * s).round() as i32;
    let pill_max_y = (eff_work_b - (42.0 * s).round() as i32).max(pill_min_y);
    let pill_y = win_pos.1 + pill_offset_y_px;
    let y_pct = if pill_max_y > pill_min_y {
        (((pill_y - pill_min_y) as f32 / (pill_max_y - pill_min_y) as f32) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    } else {
        0
    };
    (x_pct, y_pct)
}

struct TopBarSharedInput {
    notify_hwnd: isize,
    notify_msg: u32,
    pending_events: VecDeque<BarEvent>,
    hit_shapes: Vec<(isize, HitShape)>,
}

thread_local! {
    static TOP_BAR_INPUT: RefCell<TopBarSharedInput> = const {
        RefCell::new(TopBarSharedInput {
            notify_hwnd: 0,
            notify_msg: 0,
            pending_events: VecDeque::new(),
            hit_shapes: Vec::new(),
        })
    };
}

fn push_event(ev: BarEvent) {
    let wake = TOP_BAR_INPUT.with(|cell| {
        let mut s = cell.borrow_mut();
        if s.pending_events.len() >= 128 {
            s.pending_events.pop_front();
        }
        s.pending_events.push_back(ev);
        (s.notify_hwnd != 0 && s.notify_msg != 0).then_some((s.notify_hwnd, s.notify_msg))
    });
    if let Some((hwnd_raw, msg)) = wake {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_raw as *mut _)), msg, WPARAM(0), LPARAM(0));
        }
    }
}

fn rgb_c(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(((rgb >> 16) & 0xFF) as u8) / 255.0,
        g: f32::from(((rgb >> 8) & 0xFF) as u8) / 255.0,
        b: f32::from((rgb & 0xFF) as u8) / 255.0,
        a: alpha.clamp(0.0, 1.0),
    }
}

fn mono(gray: u8, alpha: f32) -> D2D1_COLOR_F {
    let g = f32::from(gray) / 255.0;
    D2D1_COLOR_F {
        r: g,
        g,
        b: g,
        a: alpha.clamp(0.0, 1.0),
    }
}

fn blend_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |ca: u32, cb: u32| {
        (ca as f32 * (1.0 - t) + cb as f32 * t)
            .round()
            .clamp(0.0, 255.0) as u32
    };
    (mix((a >> 16) & 0xFF, (b >> 16) & 0xFF) << 16)
        | (mix((a >> 8) & 0xFF, (b >> 8) & 0xFF) << 8)
        | mix(a & 0xFF, b & 0xFF)
}

fn resolve_glow_rgb(
    settings: &TopBarSettings,
    media: &MediaSessionInfo,
    adaptive_tint_rgb: u32,
) -> u32 {
    if settings.glow_theme == "auto" {
        if let Some(ref art) = media.album_art {
            if media.playing || media.active {
                return art.dominant_rgb;
            }
        }
        if adaptive_tint_rgb != 0 {
            return adaptive_tint_rgb;
        }
        return 0x6E78FF;
    }
    glow_theme_rgb(&settings.glow_theme)
}

fn island_ui_accent_rgb(glow_theme: &str, glow_rgb: u32, ink_rgb: u32) -> u32 {
    if glow_theme == "mono" {
        ink_rgb
    } else {
        glow_rgb
    }
}

fn should_preserve_drag_on_capture_lost(drag: DragTarget, lmb_down: bool) -> bool {
    lmb_down
        && matches!(
            drag,
            DragTarget::Reposition { .. }
                | DragTarget::Brightness(_, _)
                | DragTarget::Volume(_, _)
                | DragTarget::Seek(_, _)
        )
}

fn island_target_geom_for_mode_clock(
    mode: &str,
    state: IslandState,
    full_h_dip: f32,
    minimal_idle: bool,
    clock_24h: bool,
) -> (f32, f32, f32, f32) {
    let is_notch = mode == "notch";
    let h_base = full_h_dip.clamp(28.0, 44.0);
    let top_y = if is_notch { 0.0 } else { 8.0 };
    let extra_12h = if clock_24h { 0.0 } else { 32.0 };
    match state {
        IslandState::Hidden => (
            164.0,
            8.0,
            4.0,
            if is_notch { -44.0 } else { -48.0 },
        ),
        IslandState::Idle => {
            if mode == "orb" {
                let d = if minimal_idle { 38.0 } else { 34.0 };
                let w = if minimal_idle {
                    d
                } else {
                    78.0 + if clock_24h { 0.0 } else { 36.0 }
                };
                (w, d, d * 0.5, top_y)
            } else if mode == "split" {
                let w = if minimal_idle {
                    164.0
                } else {
                    228.0 + if clock_24h { 0.0 } else { 36.0 }
                };
                let h = h_base.max(32.0);
                (w, h, h * 0.5, top_y)
            } else if minimal_idle {
                (136.0 + extra_12h, 30.0, 15.0, top_y)
            } else {
                (
                    212.0 + extra_12h,
                    h_base.max(32.0),
                    if is_notch { 15.0 } else { h_base.max(32.0) * 0.5 },
                    top_y,
                )
            }
        }
        IslandState::Timer => (
            248.0 + extra_12h,
            h_base.max(34.0),
            if is_notch { 16.0 } else { 17.0 },
            top_y,
        ),
        IslandState::Media => (312.0, h_base.max(36.0), if is_notch { 17.0 } else { 18.0 }, top_y),
        IslandState::Osd => (308.0, 40.0, 20.0, top_y),
        IslandState::Toast => (408.0, 54.0, 22.0, top_y),
        IslandState::Expanded => (EXP_W, EXP_H, if is_notch { 24.0 } else { 28.0 }, top_y),
    }
}

#[cfg(test)]
fn island_target_geom_for_mode(
    mode: &str,
    state: IslandState,
    full_h_dip: f32,
    minimal_idle: bool,
) -> (f32, f32, f32, f32) {
    island_target_geom_for_mode_clock(mode, state, full_h_dip, minimal_idle, true)
}

fn island_target_geom_for_pos_clock(
    mode: &str,
    state: IslandState,
    full_h_dip: f32,
    minimal_idle: bool,
    bottom_anchored: bool,
    clock_24h: bool,
) -> (f32, f32, f32, f32) {
    let (w, h, r, top_y) =
        island_target_geom_for_mode_clock(mode, state, full_h_dip, minimal_idle, clock_24h);
    if !bottom_anchored {
        return (w, h, r, top_y);
    }
    let eff_r = if state == IslandState::Expanded {
        r
    } else {
        (h * 0.5).min(r.max(h * 0.5))
    };
    let y = if state == IslandState::Hidden {
        CANVAS_H_DIP + 48.0
    } else {
        CANVAS_H_DIP - 8.0 - h
    };
    (w, h, eff_r, y)
}

#[cfg(test)]
fn island_target_geom_for_pos(
    mode: &str,
    state: IslandState,
    full_h_dip: f32,
    minimal_idle: bool,
    bottom_anchored: bool,
) -> (f32, f32, f32, f32) {
    island_target_geom_for_pos_clock(mode, state, full_h_dip, minimal_idle, bottom_anchored, true)
}

fn island_target_geom(
    state: IslandState,
    full_h_dip: f32,
    is_notch: bool,
    minimal_idle: bool,
    _scale_pct: u16,
) -> (f32, f32, f32, f32) {
    island_target_geom_for_mode_clock(
        if is_notch { "notch" } else { "island" },
        state,
        full_h_dip,
        minimal_idle,
        true,
    )
}

fn point_hits_island_shape(x_dip: f32, y_dip: f32, shape: HitShape) -> bool {
    if shape.is_auto_reveal {
        let sx = (shape.canvas_w_dip - AUTO_REVEAL_STRIP_W_DIP) * 0.5;
        let strip_hit = if shape.bottom_anchored {
            (CANVAS_H_DIP - AUTO_REVEAL_STRIP_H_DIP..=CANVAS_H_DIP).contains(&y_dip)
        } else {
            (0.0..=AUTO_REVEAL_STRIP_H_DIP).contains(&y_dip)
        };
        if x_dip >= sx && x_dip <= sx + AUTO_REVEAL_STRIP_W_DIP && strip_hit {
            return true;
        }
        if shape.auto_reveal_hidden {
            return false;
        }
    } else if shape.auto_reveal_hidden {
        return false;
    }
    let (bx, by) = scale_to_base_dip_anchored(
        x_dip,
        y_dip,
        shape.canvas_w_dip,
        shape.scale_factor,
        shape.bottom_anchored,
    );
    let pad = if shape.expanded_or_hovered {
        12.0 + shape.extra_ear_dip
    } else {
        2.0 + shape.extra_ear_dip * 0.5
    };
    let r = shape.rect_dip;
    let (min_y, max_y) = if shape.bottom_anchored {
        (
            (r.y - pad).max(0.0),
            if shape.is_island {
                CANVAS_H_DIP
            } else {
                (r.y + r.h + pad).min(CANVAS_H_DIP)
            },
        )
    } else {
        (
            if shape.is_island {
                0.0
            } else {
                (r.y - pad).max(0.0)
            },
            (r.y + r.h + pad).max(10.0),
        )
    };
    if bx >= r.x - pad && bx <= r.x + r.w + pad && by >= min_y && by <= max_y {
        return true;
    }
    if shape.expanded_or_hovered && shape.expanded_rect_dip.w > 1.0 {
        let e = shape.expanded_rect_dip;
        let (emin_y, emax_y) = if shape.bottom_anchored {
            (
                (e.y - pad).max(0.0),
                if shape.is_island {
                    CANVAS_H_DIP
                } else {
                    (e.y + e.h + pad).min(CANVAS_H_DIP)
                },
            )
        } else {
            (
                if shape.is_island {
                    0.0
                } else {
                    (e.y - pad).max(0.0)
                },
                e.y + e.h + pad,
            )
        };
        return bx >= e.x - pad && bx <= e.x + e.w + pad && by >= emin_y && by <= emax_y;
    }
    false
}

/// Returns `(center_x, radius)` for the Island volume-slider knob.
///
/// The knob shrinks to half the track width while the track is narrower than
/// the full 9-unit knob (for example during the open animation, where the track
/// starts at 8 units). This keeps the clamp bounds from ever inverting —
/// `f32::clamp` panics when `min > max` (issue #117).
pub(crate) fn volume_knob_geometry(vx0: f32, vx1: f32, fx: f32) -> (f32, f32) {
    let span = (vx1 - vx0).max(0.0);
    let radius = (span * 0.5).min(4.5);
    let lo = vx0 + radius;
    let hi = (vx1 - radius).max(lo);
    (fx.clamp(lo, hi), radius)
}

pub(crate) fn slider_pct_from_x(px: f32, x0: f32, x1: f32, min_pct: u8) -> u8 {
    let span = (x1 - x0).max(1.0);
    let t = ((px - x0) / span).clamp(0.0, 1.0);
    let raw = (f32::from(min_pct) + t * f32::from(100u8.saturating_sub(min_pct))).round();
    raw.clamp(f32::from(min_pct), 100.0) as u8
}

pub(crate) fn format_timer_mmss(rem: Duration) -> String {
    let secs = rem.as_secs();
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn format_mmss_secs(sec: u32) -> String {
    if sec >= 3600 {
        format!("{}:{:02}:{:02}", sec / 3600, (sec % 3600) / 60, sec % 60)
    } else {
        format!("{}:{:02}", sec / 60, sec % 60)
    }
}

fn format_bytes_short(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.1} GB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

fn make_shelf_item(path_str: &str) -> Option<ShelfItem> {
    let p = Path::new(path_str);
    let meta = std::fs::metadata(p).ok()?;
    let is_dir = meta.is_dir();
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path_str.to_string());
    let size_label = if is_dir {
        "Folder".into()
    } else {
        format_bytes_short(meta.len())
    };
    let icon = extract_shell_icon(path_str).map(Arc::new);
    Some(ShelfItem {
        path: path_str.to_string(),
        name,
        size_label,
        icon,
    })
}

fn open_path_shell(path: &str) {
    let verb = to_wide("open");
    let target = to_wide(path);
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}

fn reveal_in_explorer(path: &str) {
    let exe = to_wide("explorer.exe");
    let args = to_wide(&format!("/select,\"{path}\""));
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR::null(),
            PCWSTR(exe.as_ptr()),
            PCWSTR(args.as_ptr()),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}

fn greeting_and_date(hour: u8) -> (&'static str, String) {
    let greet = if hour < 12 {
        "Good morning"
    } else if hour < 18 {
        "Good afternoon"
    } else {
        "Good evening"
    };
    let st = unsafe { GetLocalTime() };
    let dow = match st.wDayOfWeek {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        _ => "Sat",
    };
    let mon = match st.wMonth {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    };
    (greet, format!("{dow} {} {mon}", st.wDay))
}

fn hash_bytes_fast(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let step = (bytes.len() / 64).max(1);
    let mut i = 0;
    while i < bytes.len() {
        h ^= u64::from(bytes[i]);
        h = h.wrapping_mul(0x100000001b3);
        i += step;
    }
    h ^ bytes.len() as u64
}

#[allow(clippy::too_many_arguments)]
fn compute_notch_dirty_rect_px(
    island_rect: Frect,
    sc: f32,
    ear: f32,
    cat_ear_top_dip: f32,
    bottom_anchored: bool,
    collapsed: bool,
    scale: f32,
    px_w: i32,
    px_h: i32,
) -> RECT {
    let cx = CANVAS_W_DIP * 0.5;
    let pivot_y = if bottom_anchored { CANVAS_H_DIP } else { 0.0 };
    let (pad_x, pad_top, pad_bot) = if collapsed {
        (ear + 22.0, cat_ear_top_dip + 14.0, 22.0)
    } else {
        (ear + 36.0, cat_ear_top_dip + 20.0, 32.0)
    };
    let sx0 = cx + (island_rect.x - pad_x - cx) * sc;
    let sx1 = cx + (island_rect.x + island_rect.w + pad_x - cx) * sc;
    let sy0 = if bottom_anchored {
        pivot_y + (island_rect.y - pad_bot - pivot_y) * sc
    } else {
        (island_rect.y - pad_top).max(0.0)
    };
    let sy1 = if bottom_anchored {
        CANVAS_H_DIP
    } else {
        (island_rect.y + island_rect.h + pad_bot) * sc
    };
    let left = (sx0 * scale).floor().clamp(0.0, px_w as f32) as i32;
    let top = (sy0 * scale).floor().clamp(0.0, px_h as f32) as i32;
    let right = (sx1 * scale).ceil().clamp(0.0, px_w as f32) as i32;
    let bottom = (sy1 * scale).ceil().clamp(0.0, px_h as f32) as i32;
    RECT {
        left,
        top,
        right: right.max(left + 1).min(px_w),
        bottom: bottom.max(top + 1).min(px_h),
    }
}

pub struct TopBarController {
    settings: TopBarSettings,
    bars: Vec<BarMonitor>,
    comp_rt: Option<TopBarCompRuntime>,
    comp_gen_seq: u64,
    class_registered: bool,
    wallpaper_playing: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    backdrop_is_light: bool,
    last_backdrop_sample: Option<Instant>,
    hovered_monitor: Option<isize>,
    hover_zone: HitZone,
    pointer_inside: bool,
    expanded: bool,
    pinned: bool,
    page: NotchPage,
    dots_expanded: bool,
    vol_slider_open: bool,
    hover_expand_at: Option<Instant>,
    leave_deadline: Option<Instant>,
    dragging: Option<(isize, DragTarget)>,
    spring_w: SpringVal,
    spring_h: SpringVal,
    spring_r: SpringVal,
    spring_y: SpringVal,
    spring_alpha: SpringVal,
    spring_expand: SpringVal,
    spring_split_gap: SpringVal,
    vol_slider_p: SpringVal,
    osd_p: SpringVal,
    osd_fill_p: SpringVal,
    vol_fill_p: SpringVal,
    dots_p: SpringVal,
    hover_lift: SpringVal,
    page_slide: SpringVal,
    squiggle_amp: SpringVal,
    last_anim_step: Option<Instant>,
    last_island_state: IslandState,
    last_compact_state: IslandState,
    eq_time_sec: f64,
    audio_meter: MasterPeakMeter,
    beat_env: AudioBeatEnvelope,
    gaze_x: f32,
    gaze_y: f32,
    spring_gaze_x: SpringVal,
    spring_gaze_y: SpringVal,
    spring_ear_perk: SpringVal,
    spring_eye_open: SpringVal,
    activity: CursorActivityState,
    privacy: PrivacyActivityWatcher,
    blink_next_at: Instant,
    blink_until: Option<Instant>,
    blink_seq: u32,
    mood_cycle_next_at: Instant,
    idle_variety_idx: u8,
    transient_mood: Option<(MascotMood, Instant)>,
    was_sleepy: bool,
    pet_last_x: f32,
    pet_last_dir: i8,
    pet_wiggle_count: u8,
    pet_window_start: Option<Instant>,
    sessions_done: u32,
    last_idle_check: Option<Instant>,
    cached_idle_secs: u32,
    current_mood: MascotMood,
    toast: Option<ToastNotice>,
    osd: Option<OsdNotice>,
    last_osd: Option<OsdNotice>,
    timer_end: Option<Instant>,
    timer_total_secs: u32,
    timer_paused_rem: Option<Duration>,
    last_timer_sec: u64,
    water_count: u8,
    goals_done: [bool; 3],
    shelf_items: Vec<ShelfItem>,
    shelf_loaded: bool,
    telemetry: TelemetrySample,
    cpu_history: VecDeque<f32>,
    brightness: BrightnessController,
    brightness_pct: u8,
    brightness_fill_p: SpringVal,
    brightness_initialized: bool,
    last_brightness_seq: u64,
    last_local_brightness_set: Option<Instant>,
    last_brightness_hw_set: Option<Instant>,
    media_worker: MediaSessionWorker,
    media_info: MediaSessionInfo,
    last_media_gen: u64,
    media_seek_hold_until: Option<Instant>,
    vol_watcher: MasterVolumeWatcher,
    volume_pct: u8,
    volume_muted: bool,
    vol_initialized: bool,
    battery_pct: Option<u8>,
    battery_charging: bool,
    last_media_poll: Option<Instant>,
    last_sys_poll: Option<Instant>,
    last_wave_step: Option<Instant>,
    last_telemetry_push: Option<Instant>,
    last_gaze_redraw: Option<Instant>,
    last_gpu_trim: Option<Instant>,
    last_hover_sanity_at: Option<Instant>,
    expanded_at: Option<Instant>,
    auto_reveal_peek_until: Option<Instant>,
    collapsed_by_click: bool,
    user_picked_page: bool,
    hi_res_timer_active: bool,
    last_clock_minute: u32,
    dirty: bool,
    hidden_for_fs: bool,
    hidden_for_app: bool,
    repositioned_for_app: bool,
    hotkey_open: bool,
    active_position: String,
    bottom_anchored: bool,
    fs_hidden_since: Option<Instant>,
    comp_suspended: bool,
    low_end_mode: bool,
    actions: VecDeque<TopBarAction>,
    hit_zones: Vec<(isize, Frect, HitZone)>,
    fmt_cache: HashMap<(i32, bool, i32), IDWriteTextFormat>,
    cached_d2d_gen: u64,
    cached_round_stroke: Option<ID2D1StrokeStyle>,
    cached_notch_fill: Option<([i32; 6], ID2D1PathGeometry)>,
    cached_notch_rim: Option<([i32; 6], ID2D1PathGeometry)>,
    cached_art_bmp: Option<(u64, u64, ID2D1Bitmap)>,
    cached_shelf_bmps: HashMap<(String, u64), ID2D1Bitmap>,
}

impl Default for TopBarController {
    fn default() -> Self {
        Self::new()
    }
}

impl TopBarController {
    pub fn new() -> Self {
        Self::with_shared_media(MediaSessionWorker::new())
    }

    pub fn with_shared_media(media_worker: MediaSessionWorker) -> Self {
        let now = Instant::now();
        let (w, h, r, y) = island_target_geom(IslandState::Idle, 32.0, true, false, 100);
        Self {
            settings: TopBarSettings::default(),
            bars: Vec::new(),
            comp_rt: None,
            comp_gen_seq: 1,
            class_registered: false,
            wallpaper_playing: false,
            adaptive_tint_rgb: 0,
            wallpaper_is_light: false,
            backdrop_is_light: false,
            last_backdrop_sample: None,
            hovered_monitor: None,
            hover_zone: HitZone::None,
            pointer_inside: false,
            expanded: false,
            pinned: false,
            page: NotchPage::Media,
            dots_expanded: false,
            vol_slider_open: false,
            hover_expand_at: None,
            leave_deadline: None,
            dragging: None,
            spring_w: SpringVal::new(w),
            spring_h: SpringVal::new(h),
            spring_r: SpringVal::new(r),
            spring_y: SpringVal::new(y),
            spring_alpha: SpringVal::new(1.0),
            spring_expand: SpringVal::new(0.0),
            spring_split_gap: SpringVal::new(0.0),
            vol_slider_p: SpringVal::new(0.0),
            osd_p: SpringVal::new(0.0),
            osd_fill_p: SpringVal::new(50.0),
            vol_fill_p: SpringVal::new(50.0),
            dots_p: SpringVal::new(0.0),
            hover_lift: SpringVal::new(0.0),
            page_slide: SpringVal::new(0.0),
            squiggle_amp: SpringVal::new(0.0),
            last_anim_step: None,
            last_island_state: IslandState::Idle,
            last_compact_state: IslandState::Idle,
            eq_time_sec: 0.0,
            audio_meter: MasterPeakMeter::new(),
            beat_env: AudioBeatEnvelope::new(),
            gaze_x: 0.0,
            gaze_y: 0.0,
            spring_gaze_x: SpringVal::new(0.0),
            spring_gaze_y: SpringVal::new(0.0),
            spring_ear_perk: SpringVal::new(0.0),
            spring_eye_open: SpringVal::new(1.0),
            activity: CursorActivityState::new(),
            privacy: PrivacyActivityWatcher::new(),
            blink_next_at: now + Duration::from_secs(4),
            blink_until: None,
            blink_seq: 0,
            mood_cycle_next_at: now + Duration::from_secs(10),
            idle_variety_idx: 0,
            transient_mood: None,
            was_sleepy: false,
            pet_last_x: 0.0,
            pet_last_dir: 0,
            pet_wiggle_count: 0,
            pet_window_start: None,
            sessions_done: 0,
            last_idle_check: None,
            cached_idle_secs: 0,
            current_mood: MascotMood::Calm,
            toast: None,
            osd: None,
            last_osd: None,
            timer_end: None,
            timer_total_secs: 25 * 60,
            timer_paused_rem: None,
            last_timer_sec: u64::MAX,
            water_count: 2,
            goals_done: [false; 3],
            shelf_items: Vec::new(),
            shelf_loaded: false,
            telemetry: TelemetrySample::default(),
            cpu_history: VecDeque::with_capacity(16),
            brightness: BrightnessController::new(),
            brightness_pct: 80,
            brightness_fill_p: SpringVal::new(80.0),
            brightness_initialized: false,
            last_brightness_seq: 0,
            last_local_brightness_set: None,
            last_brightness_hw_set: None,
            media_worker,
            media_info: MediaSessionInfo::default(),
            last_media_gen: 0,
            media_seek_hold_until: None,
            vol_watcher: MasterVolumeWatcher::new(),
            volume_pct: 50,
            volume_muted: false,
            vol_initialized: false,
            battery_pct: None,
            battery_charging: false,
            last_media_poll: None,
            last_sys_poll: None,
            last_wave_step: None,
            last_telemetry_push: None,
            last_gaze_redraw: None,
            last_gpu_trim: None,
            last_hover_sanity_at: None,
            expanded_at: None,
            auto_reveal_peek_until: None,
            collapsed_by_click: false,
            user_picked_page: false,
            hi_res_timer_active: false,
            last_clock_minute: u32::MAX,
            dirty: false,
            hidden_for_fs: false,
            hidden_for_app: false,
            repositioned_for_app: false,
            hotkey_open: false,
            active_position: "top-center".into(),
            bottom_anchored: false,
            fs_hidden_since: None,
            comp_suspended: false,
            low_end_mode: false,
            actions: VecDeque::new(),
            hit_zones: Vec::new(),
            fmt_cache: HashMap::new(),
            cached_d2d_gen: 0,
            cached_round_stroke: None,
            cached_notch_fill: None,
            cached_notch_rim: None,
            cached_art_bmp: None,
            cached_shelf_bmps: HashMap::new(),
        }
    }

    pub fn monitor_handles(&self) -> Vec<isize> {
        self.bars.iter().map(|b| b.monitor).collect()
    }

    fn all_comp_mode(&self) -> bool {
        !self.bars.is_empty() && self.bars.iter().all(|b| b.comp.is_some())
    }

    /// Drops GPU Composition surfaces, software DIBs, and bitmaps during sustained fullscreen or session lock.
    pub fn suspend_gpu_surfaces(&mut self) {
        if self.comp_rt.is_none() && self.bars.iter().all(|b| b.comp.is_none() && b.dib.is_none()) {
            return;
        }
        for bar in &mut self.bars {
            bar.comp = None;
            bar.dib = None;
            bar.has_painted = false;
            if bar.shown && !bar.bar_hwnd.0.is_null() {
                unsafe {
                    let _ = ShowWindow(bar.bar_hwnd, SW_HIDE);
                }
                bar.shown = false;
            }
        }
        self.comp_rt = None;
        self.cached_art_bmp = None;
        self.cached_shelf_bmps.clear();
        d2d_shared::release_target();
        self.comp_suspended = true;
    }

    pub fn set_notify_target(&mut self, hwnd: HWND, msg: u32) {
        TOP_BAR_INPUT.with(|cell| {
            let mut s = cell.borrow_mut();
            s.notify_hwnd = hwnd.0 as isize;
            s.notify_msg = msg;
        });
        self.vol_watcher.set_wake_target(hwnd, msg);
        self.brightness.set_wake_target(hwnd, msg);
        self.privacy.set_wake_target(hwnd, msg);
    }

    /// Updates the Dynamic Island immediately when Windows broadcasts a display brightness change.
    pub fn on_system_brightness_changed(&mut self, pct: u8) {
        let clamped = pct.min(100);
        self.brightness.sync_observed_pct(clamped);
        self.apply_observed_brightness(clamped, Instant::now());
    }

    fn apply_observed_brightness(&mut self, pct: u8, now: Instant) {
        let clamped = pct.min(100);
        if !self.brightness_initialized {
            self.brightness_pct = clamped;
            self.brightness_fill_p.snap(f32::from(clamped));
            self.brightness_initialized = true;
            if self.settings.enabled && self.expanded {
                self.dirty = true;
            }
            return;
        }
        if matches!(self.dragging, Some((_, DragTarget::Brightness(_, _)))) {
            return;
        }
        if self
            .last_local_brightness_set
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(350))
        {
            return;
        }
        if clamped == self.brightness_pct {
            return;
        }
        self.brightness_pct = clamped;
        self.brightness_fill_p.set_target(f32::from(clamped));
        if self.settings.enabled && self.settings.show_brightness && !self.effectively_hidden() {
            if !self.expanded && self.dragging.is_none() {
                self.trigger_osd(OsdKind::Brightness, clamped, false, now);
            } else {
                if self.last_anim_step.is_none() {
                    self.last_anim_step = Some(now);
                }
                self.dirty = true;
            }
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.settings.enabled
    }

    pub fn send_media_next(&self) {
        self.media_worker.send_action(MediaAction::Next);
        self.media_worker.request_refresh();
    }

    pub fn is_busy_animating(&self) -> bool {
        self.is_animating() || self.hover_expand_at.is_some() || self.leave_deadline.is_some()
    }

    pub fn trim_gpu(&self) {
        if let Some(ref rt) = self.comp_rt {
            rt.trim();
        }
    }

    fn trim_gpu_throttled(&mut self) {
        if self.comp_rt.is_some()
            && self
                .last_gpu_trim
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(3))
        {
            self.last_gpu_trim = Some(Instant::now());
            self.trim_gpu();
        }
    }

    pub fn set_adaptive_tint(&mut self, rgb: u32, is_light: bool) {
        if self.adaptive_tint_rgb != rgb || self.wallpaper_is_light != is_light {
            self.adaptive_tint_rgb = rgb;
            self.wallpaper_is_light = is_light;
            if self.settings.enabled {
                self.dirty = true;
            }
        }
    }

    fn maybe_sample_backdrop_luminance(&mut self, now: Instant) {
        if !matches!(self.settings.surface.as_str(), "adaptive" | "clear" | "glass")
            || self.effectively_hidden()
            || self.is_busy_animating()
            || self.dragging.is_some()
        {
            return;
        }
        if self
            .last_backdrop_sample
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(2))
        {
            return;
        }
        self.last_backdrop_sample = Some(now);
        let Some(bar) = self.bars.first() else {
            return;
        };
        let scale = bar.dpi as f32 / 96.0;
        let sc = f32::from(normalize_top_bar_scale(self.settings.scale_pct)) / 100.0;
        let pill_w = (self.spring_w.val * sc * scale).round() as i32;
        let pill_h = (self.spring_h.val * sc * scale).round() as i32;
        let cx = bar.win_left + ((bar.canvas_w_dip * scale).round() as i32) / 2;
        let top_y = bar.win_top + (self.spring_y.val * sc * scale).round() as i32;
        let mid_y = (top_y + pill_h / 2).clamp(bar.mon_top, bar.mon_bottom - 1);
        let outside_y = if self.bottom_anchored {
            (top_y - 10).clamp(bar.mon_top, bar.mon_bottom - 1)
        } else {
            (top_y + pill_h + 10).clamp(bar.mon_top, bar.mon_bottom - 1)
        };
        let pts = [
            ((cx - pill_w / 2 - 12).clamp(bar.mon_left, bar.mon_right - 1), mid_y),
            ((cx + pill_w / 2 + 12).clamp(bar.mon_left, bar.mon_right - 1), mid_y),
            (cx.clamp(bar.mon_left, bar.mon_right - 1), outside_y),
        ];
        let mut bright = 0u32;
        let mut valid = 0u32;
        unsafe {
            let screen_dc = GetDC(None);
            if !screen_dc.0.is_null() {
                let mem_dc = CreateCompatibleDC(Some(screen_dc));
                if !mem_dc.0.is_null() {
                    let bmp = CreateCompatibleBitmap(screen_dc, 1, 1);
                    if !bmp.0.is_null() {
                        let old = SelectObject(mem_dc, bmp.into());
                        for (sx, sy) in pts {
                            if BitBlt(mem_dc, 0, 0, 1, 1, Some(screen_dc), sx, sy, SRCCOPY).is_ok()
                            {
                                let cr = GetPixel(mem_dc, 0, 0);
                                if cr.0 != 0xFFFF_FFFF {
                                    let r = (cr.0 & 0xFF) as f32;
                                    let g = ((cr.0 >> 8) & 0xFF) as f32;
                                    let b = ((cr.0 >> 16) & 0xFF) as f32;
                                    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                                    valid += 1;
                                    if lum >= 165.0 {
                                        bright += 1;
                                    }
                                }
                            }
                        }
                        SelectObject(mem_dc, old);
                        let _ = DeleteObject(bmp.into());
                    }
                    let _ = DeleteDC(mem_dc);
                }
                let _ = ReleaseDC(None, screen_dc);
            }
        }
        let next = valid > 0 && bright * 2 >= valid;
        if next != self.backdrop_is_light {
            self.backdrop_is_light = next;
            self.dirty = true;
        }
    }

    pub fn needs_live_telemetry(&self) -> bool {
        self.settings.enabled && self.expanded && self.page == NotchPage::System
    }

    pub fn is_visible_for_telemetry(&self) -> bool {
        self.settings.enabled && !self.bars.is_empty()
    }

    pub fn set_telemetry(&mut self, sample: &TelemetrySample) {
        let changed = (sample.cpu_pct - self.telemetry.cpu_pct).abs() >= 1.0
            || (sample.ram_pct - self.telemetry.ram_pct).abs() >= 1.0
            || (sample.gpu_pct - self.telemetry.gpu_pct).abs() >= 1.0
            || (sample.net_down_bps - self.telemetry.net_down_bps).abs() >= 1024.0
            || sample.gpu_available != self.telemetry.gpu_available
            || sample.ram_total_bytes != self.telemetry.ram_total_bytes;
        self.telemetry = sample.clone();
        let mut pushed_hist = false;
        if self
            .last_telemetry_push
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(900))
        {
            self.last_telemetry_push = Some(Instant::now());
            if self.cpu_history.len() >= 16 {
                self.cpu_history.pop_front();
            }
            self.cpu_history.push_back(sample.cpu_pct.clamp(0.0, 100.0));
            pushed_hist = true;
        }
        if (changed || pushed_hist)
            && self.settings.enabled
            && self.expanded
            && self.page == NotchPage::System
        {
            self.dirty = true;
        }
    }

    pub fn push_notification(&mut self, title: &str, detail: &str) {
        if !self.settings.enabled || !self.settings.show_notifications {
            return;
        }
        let t = title.trim();
        let d = detail.trim();
        if t.is_empty() && d.is_empty() {
            return;
        }
        self.toast = Some(ToastNotice {
            title: t.chars().take(64).collect(),
            detail: d.chars().take(96).collect(),
            expires_at: Instant::now() + TOAST_DURATION,
        });
        self.transient_mood = Some((MascotMood::Surprised, Instant::now() + Duration::from_millis(2000)));
        self.sync_island_targets(false);
        self.dirty = true;
    }

    pub fn start_focus_timer(&mut self, minutes: u32) {
        let secs = minutes.max(1) * 60;
        self.timer_total_secs = secs;
        self.timer_end = Some(Instant::now() + Duration::from_secs(u64::from(secs)));
        self.timer_paused_rem = None;
        self.last_timer_sec = u64::MAX;
        self.dirty = true;
    }

    fn load_persistent_state(&mut self) {
        if self.shelf_loaded {
            return;
        }
        self.shelf_loaded = true;
        let Ok(dir) = paths::data_directory() else {
            return;
        };
        let shelf_path = dir.join("notch-shelf.json");
        if let Ok(json) = crate::fileio::read_json(&shelf_path, crate::fileio::MESSAGE_LIMIT) {
            if let Some(arr) = json.get("items").and_then(Json::as_array) {
                for v in arr.iter().take(MAX_SHELF_ITEMS) {
                    if let Some(p) = v.as_str() {
                        if !self
                            .shelf_items
                            .iter()
                            .any(|i| i.path.eq_ignore_ascii_case(p))
                        {
                            if let Some(item) = make_shelf_item(p) {
                                self.shelf_items.push(item);
                            }
                        }
                    }
                }
            }
        }
        let state_path = dir.join("notch-state.json");
        if let Ok(json) = crate::fileio::read_json(&state_path, crate::fileio::MESSAGE_LIMIT) {
            if let Some(w) = json.num_field("water") {
                self.water_count = (w.round() as i32).clamp(0, 8) as u8;
            }
            if let Some(s) = json.num_field("sessions") {
                self.sessions_done = (s.round() as i64).clamp(0, 9999) as u32;
            }
            if let Some(arr) = json.get("goals").and_then(Json::as_array) {
                for (idx, v) in arr.iter().take(3).enumerate() {
                    if let Some(b) = v.as_bool() {
                        self.goals_done[idx] = b;
                    }
                }
            }
        }
    }

    fn save_shelf(&self) {
        if let Ok(dir) = paths::data_directory() {
            let mut items = Vec::with_capacity(self.shelf_items.len());
            for it in &self.shelf_items {
                items.push(Json::from(it.path.clone()));
            }
            let mut obj = Json::object();
            obj.set("items", Json::Array(items));
            let _ = crate::fileio::write_json(&dir.join("notch-shelf.json"), &obj);
        }
    }

    fn save_hub_state(&self) {
        if let Ok(dir) = paths::data_directory() {
            let goals = self.goals_done.iter().copied().map(Json::Bool).collect();
            let mut obj = Json::object();
            obj.set("water", f64::from(self.water_count))
                .set("sessions", f64::from(self.sessions_done))
                .set("goals", Json::Array(goals));
            let _ = crate::fileio::write_json(&dir.join("notch-state.json"), &obj);
        }
    }

    fn save_glow_theme(&self) {
        self.save_settings_file();
    }

    fn save_settings_file(&self) {
        if let Ok(dir) = paths::data_directory() {
            let _ = crate::fileio::write_json(&dir.join("top-bar.json"), &self.settings.json());
        }
    }

    fn effectively_hidden(&self) -> bool {
        self.hidden_for_fs || (self.hidden_for_app && !self.hotkey_open)
    }

    fn effective_pos_spec(&self) -> &str {
        if self.repositioned_for_app {
            self.settings.reposition_position.as_str()
        } else {
            self.settings.position.as_str()
        }
    }

    fn trigger_allows_hover(&self) -> bool {
        match self.settings.trigger_mode.as_str() {
            "click" => false,
            "ctrl-hover" => unsafe { GetAsyncKeyState(i32::from(VK_CONTROL.0)) < 0 },
            "alt-hover" => unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) < 0 },
            "shift-hover" => unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) < 0 },
            _ => true,
        }
    }

    pub fn toggle_by_hotkey(&mut self) {
        if !self.settings.enabled || self.hidden_for_fs {
            return;
        }
        let now = Instant::now();
        if self.expanded || self.hotkey_open {
            self.expanded = false;
            self.pinned = false;
            self.hotkey_open = false;
            self.expanded_at = None;
            self.dots_expanded = false;
            self.vol_slider_open = false;
            self.hover_expand_at = None;
            self.leave_deadline = None;
            if self.settings.mode == "auto-reveal" && !self.effectively_hidden() {
                self.auto_reveal_peek_until = Some(now + AUTO_REVEAL_CLOSE_PEEK);
            }
            self.sync_island_targets(false);
            self.dirty = true;
        } else {
            if self.comp_suspended && self.settings.enabled {
                self.comp_suspended = false;
                self.rebuild_windows();
            }
            self.hotkey_open = true;
            self.collapsed_by_click = false;
            self.leave_deadline = None;
            self.hover_expand_at = None;
            self.open_expanded(now);
        }
    }

    pub fn set_foreground_app(&mut self, exe_name: Option<&str>) {
        if !self.settings.enabled {
            return;
        }
        let next_cat = exe_name.map_or("general", classify_app_activity);
        if next_cat != self.activity.fg_category {
            self.activity.fg_category = next_cat;
            self.dirty = true;
        }
        let next_hide = exe_name
            .is_some_and(|exe| top_bar_app_matches(&self.settings.hide_apps, exe));
        let next_repo = exe_name
            .is_some_and(|exe| top_bar_app_matches(&self.settings.reposition_apps, exe));
        if next_hide != self.hidden_for_app {
            self.hidden_for_app = next_hide;
            if next_hide && !self.hotkey_open {
                self.expanded = false;
                self.pinned = false;
                self.pointer_inside = false;
                self.hover_expand_at = None;
                self.leave_deadline = None;
                self.auto_reveal_peek_until = None;
                self.dragging = None;
                self.sync_island_targets(true);
            }
            self.dirty = true;
        }
        if next_repo != self.repositioned_for_app {
            self.repositioned_for_app = next_repo;
            if !matches!(self.dragging, Some((_, DragTarget::Reposition { .. }))) {
                self.reposition_bars();
            }
        }
    }

    fn reposition_bars(&mut self) {
        if self.bars.is_empty() {
            return;
        }
        let pos = self.effective_pos_spec().to_string();
        let sc = f32::from(normalize_top_bar_scale(self.settings.scale_pct)) / 100.0;
        let mut any_bot = is_bottom_position(&pos, self.settings.custom_y_pct);
        for bar in &mut self.bars {
            let scale = bar.dpi as f32 / 96.0;
            let (wl, wt, bot) = compute_anchor_window_rect(
                (bar.mon_left, bar.mon_top, bar.mon_right, bar.mon_bottom),
                (bar.mon_left, bar.mon_top, bar.mon_right, bar.work_bottom),
                &pos,
                self.settings.custom_x_pct,
                self.settings.custom_y_pct,
                scale,
                sc,
                bar.canvas_w_dip,
                CANVAS_H_DIP,
                EXP_W,
                EXP_H,
            );
            any_bot = bot;
            if wl != bar.win_left || wt != bar.win_top {
                bar.win_left = wl;
                bar.win_top = wt;
                bar.has_painted = false;
                if !bar.bar_hwnd.0.is_null() {
                    unsafe {
                        let _ = SetWindowPos(
                            bar.bar_hwnd,
                            Some(HWND_TOPMOST),
                            wl,
                            wt,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOSIZE,
                        );
                    }
                }
            }
            if let Some(ref mut c) = bar.comp {
                c.last_clip_key = [i32::MIN; 7];
            }
            bar.last_rgn_px = RECT::default();
        }
        let changed = self.active_position != pos || self.bottom_anchored != any_bot;
        self.active_position = pos;
        self.bottom_anchored = any_bot;
        if changed {
            self.cached_notch_fill = None;
            self.cached_notch_rim = None;
            self.sync_island_targets(true);
            self.dirty = true;
        }
    }

    pub fn add_shelf_paths(&mut self, paths_in: &[String]) {
        if !self.settings.show_shelf {
            return;
        }
        let mut changed = false;
        for raw in paths_in {
            let trimmed = raw.trim();
            if trimmed.is_empty()
                || self
                    .shelf_items
                    .iter()
                    .any(|i| i.path.eq_ignore_ascii_case(trimmed))
            {
                continue;
            }
            if let Some(item) = make_shelf_item(trimmed) {
                if self.shelf_items.len() >= MAX_SHELF_ITEMS {
                    self.shelf_items.remove(0);
                }
                self.shelf_items.push(item);
                changed = true;
            }
        }
        if changed {
            self.save_shelf();
            self.transient_mood = Some((MascotMood::Love, Instant::now() + Duration::from_millis(3500)));
            self.page = NotchPage::Shelf;
            self.expanded = true;
            self.sync_island_targets(false);
            self.dirty = true;
        }
    }

    pub fn apply(&mut self, settings: &TopBarSettings, wallpaper_playing: bool) {
        self.wallpaper_playing = wallpaper_playing;
        let pos_changed = self.settings.position != settings.position
            || self.settings.custom_x_pct != settings.custom_x_pct
            || self.settings.custom_y_pct != settings.custom_y_pct
            || self.settings.reposition_position != settings.reposition_position
            || self.settings.scale_pct != settings.scale_pct;
        let was_enabled = self.settings.enabled;
        let old_wants_bd = matches!(self.settings.surface.as_str(), "glass" | "adaptive" | "clear");
        let new_wants_bd = matches!(settings.surface.as_str(), "glass" | "adaptive" | "clear");
        let need_rebuild = !was_enabled
            || self.bars.is_empty()
            || old_wants_bd != new_wants_bd
            || self.settings.all_monitors != settings.all_monitors;
        self.settings = settings.clone();
        if !settings.enabled {
            self.restore();
            return;
        }
        if settings.reactive_eyes && settings.mascot != "off" {
            self.privacy.ensure_started();
        } else {
            self.privacy.stop();
        }
        self.active_position = self.effective_pos_spec().to_string();
        self.bottom_anchored =
            is_bottom_position(&self.active_position, self.settings.custom_y_pct);
        self.load_persistent_state();
        self.media_worker
            .set_enabled_for(WorkerConsumer::TopBar, settings.show_media && !self.effectively_hidden());
        if !settings.show_focus {
            self.timer_end = None;
            self.timer_paused_rem = None;
        }
        let allowed = visible_hub_pages(&self.settings);
        if !allowed.contains(&self.page) {
            self.page = if self.settings.show_media
                && (self.media_info.playing
                    || (!self.settings.media_only_when_playing && self.media_info.active))
                && allowed.contains(&NotchPage::Media)
            {
                NotchPage::Media
            } else {
                NotchPage::Controls
            };
        }
        if need_rebuild {
            self.rebuild_windows();
            self.sync_island_targets(true);
        } else {
            if pos_changed {
                self.reposition_bars();
            }
            for bar in &mut self.bars {
                bar.has_painted = false;
                if let Some(ref mut c) = bar.comp {
                    c.last_clip_key = [i32::MIN; 7];
                    c.last_bd_opacity_q = -1;
                }
            }
            self.sync_island_targets(false);
        }
        self.refresh_system_state(true);
        self.dirty = true;
        self.render_all();
    }

    pub fn set_wallpaper_playing(&mut self, playing: bool) {
        if self.wallpaper_playing != playing {
            self.wallpaper_playing = playing;
            if self.settings.enabled {
                self.dirty = true;
            }
        }
    }

    pub fn on_taskbar_created(&mut self) {}

    pub fn restore(&mut self) {
        self.privacy.stop();
        self.media_worker
            .set_enabled_for(WorkerConsumer::TopBar, false);
        self.set_hi_res_timer(false);
        self.destroy_windows();
        self.comp_rt = None;
        self.comp_suspended = false;
        self.fs_hidden_since = None;
        self.fmt_cache.clear();
        self.cached_d2d_gen = 0;
        self.cached_round_stroke = None;
        self.cached_notch_fill = None;
        self.cached_notch_rim = None;
        self.cached_art_bmp = None;
        self.cached_shelf_bmps.clear();
        self.last_wave_step = None;
        self.last_telemetry_push = None;
        self.last_gaze_redraw = None;
        self.activity.reset();
        self.gaze_x = 0.0;
        self.gaze_y = 0.0;
        self.spring_gaze_x.snap(0.0);
        self.spring_gaze_y.snap(0.0);
        self.spring_ear_perk.snap(0.0);
        self.spring_eye_open.snap(1.0);
        self.expanded_at = None;
        self.auto_reveal_peek_until = None;
        self.collapsed_by_click = false;
        self.user_picked_page = false;
        TOP_BAR_INPUT.with(|cell| {
            cell.borrow_mut().hit_shapes.clear();
        });
        self.toast = None;
        self.osd = None;
        self.last_osd = None;
        self.pointer_inside = false;
        self.expanded = false;
        self.pinned = false;
        self.hotkey_open = false;
        self.hidden_for_app = false;
        self.repositioned_for_app = false;
        self.dots_expanded = false;
        self.vol_slider_open = false;
        self.hover_expand_at = None;
        self.hovered_monitor = None;
        self.hover_zone = HitZone::None;
        self.leave_deadline = None;
        self.dragging = None;
        self.spring_expand.snap(0.0);
        self.spring_split_gap.snap(0.0);
        self.vol_slider_p.snap(0.0);
        self.osd_p.snap(0.0);
        self.dots_p.snap(0.0);
        self.hover_lift.snap(0.0);
        self.page_slide.snap(0.0);
        self.last_anim_step = None;
        self.hit_zones.clear();
        self.dirty = false;
    }

    fn current_timer_remaining(&self) -> Option<Duration> {
        if let Some(end) = self.timer_end {
            let now = Instant::now();
            (end > now).then(|| end.duration_since(now))
        } else {
            self.timer_paused_rem
        }
    }

    fn desired_island_state(&self) -> IslandState {
        if self.effectively_hidden() {
            return IslandState::Hidden;
        }
        if self.expanded || self.pinned {
            return IslandState::Expanded;
        }
        if self.osd.is_some() {
            return IslandState::Osd;
        }
        if self.toast.is_some() {
            return IslandState::Toast;
        }
        if self.settings.mode == "auto-reveal"
            && !self.pointer_inside
            && !self.auto_reveal_peek_until.is_some_and(|t| Instant::now() < t)
        {
            return IslandState::Hidden;
        }
        if self.current_timer_remaining().is_some() {
            return IslandState::Timer;
        }
        if self.settings.show_media
            && (self.media_info.playing
                || (!self.settings.media_only_when_playing && self.media_info.active))
            && !self.media_info.title.is_empty()
        {
            return IslandState::Media;
        }
        IslandState::Idle
    }

    fn is_notch_mode(&self) -> bool {
        self.settings.mode == "notch" && !self.bottom_anchored && self.active_position != "custom"
    }

    pub fn set_low_end_mode(&mut self, low_end: bool) {
        self.low_end_mode = low_end;
    }

    pub fn is_interactive_animating(&self) -> bool {
        self.spring_w.is_moving()
            || self.spring_h.is_moving()
            || self.spring_r.is_moving()
            || self.spring_y.is_moving()
            || self.spring_alpha.is_moving()
            || self.spring_expand.is_moving()
            || self.spring_split_gap.is_moving()
            || self.vol_slider_p.is_moving()
            || self.osd_p.is_moving()
            || self.osd_fill_p.is_moving()
            || self.vol_fill_p.is_moving()
            || self.brightness_fill_p.is_moving()
            || self.dots_p.is_moving()
            || self.hover_lift.is_moving()
            || self.page_slide.is_moving()
    }

    pub fn is_animating(&self) -> bool {
        self.is_interactive_animating()
            || self.squiggle_amp.is_moving()
            || self.spring_gaze_x.is_moving()
            || self.spring_gaze_y.is_moving()
            || self.spring_ear_perk.is_moving()
            || self.spring_eye_open.is_moving()
    }

    fn compute_mood(&self, now: Instant) -> MascotMood {
        if let Some((tm, until)) = self.transient_mood {
            if now < until {
                return tm;
            }
        }
        if self.activity.cam_active {
            return MascotMood::CameraOn;
        }
        if self.activity.mic_active {
            return MascotMood::Listening;
        }
        if self.telemetry.cpu_pct >= 75.0
            || (self.telemetry.gpu_available && self.telemetry.gpu_pct >= 75.0)
        {
            return MascotMood::Straining;
        }
        if self.pointer_inside || self.expanded {
            return MascotMood::Happy;
        }
        let (is_typing, typing_hz) = self.activity.typing_state(now);
        if is_typing && self.settings.reactive_eyes {
            return if self.activity.fg_category == "coding" || typing_hz >= 3.8 {
                MascotMood::Coding
            } else {
                MascotMood::Typing
            };
        }
        if self.settings.reactive_eyes
            && self.activity.tracking
            && (self.activity.cursor_velocity >= FAST_CURSOR_SPEED_PX_S
                || self.activity.cursor_proximity >= 0.72)
        {
            return MascotMood::Excited;
        }
        // Keep eyes open and actively tracking whenever the cursor moved within the last 5s,
        // overriding passive states like Sleepy, Drowsy, and Starry (100% battery).
        if self.settings.reactive_eyes && self.activity.tracking {
            return if self.timer_end.is_some() {
                MascotMood::Focused
            } else if self.settings.show_media && self.media_info.playing {
                MascotMood::Vibing
            } else {
                MascotMood::Calm
            };
        }
        if self.cached_idle_secs >= 45 && !self.pointer_inside && !self.expanded {
            return MascotMood::Sleepy;
        }
        if self.cached_idle_secs >= 20 && !self.pointer_inside && !self.expanded {
            return MascotMood::Drowsy;
        }
        if self.timer_end.is_some()
            || (self.telemetry.gpu_available && self.telemetry.gpu_pct >= 40.0)
        {
            return MascotMood::Focused;
        }
        if self.settings.show_media && self.media_info.playing {
            return MascotMood::Vibing;
        }
        if let Some(pct) = self.battery_pct {
            if self.battery_charging || pct >= 100 {
                return MascotMood::Starry;
            }
            if pct <= 20 {
                return MascotMood::LowBattery;
            }
        }
        if self.volume_muted {
            return MascotMood::Hush;
        }
        match self.idle_variety_idx {
            1 => MascotMood::Curious,
            2 => MascotMood::Wink,
            _ => MascotMood::Calm,
        }
    }

    fn compute_activity_kind(&self, now: Instant) -> UserActivityKind {
        if let Some((tm, until)) = self.transient_mood {
            if now < until {
                return match tm {
                    MascotMood::Love => UserActivityKind::Petting,
                    MascotMood::Dizzy => UserActivityKind::Alert,
                    MascotMood::Wink => UserActivityKind::Copied,
                    MascotMood::Surprised => UserActivityKind::Alert,
                    _ => UserActivityKind::Idle,
                };
            }
        }
        if self.activity.cam_active {
            return UserActivityKind::Camera;
        }
        if self.activity.mic_active {
            return UserActivityKind::Listening;
        }
        let (is_typing, typing_hz) = self.activity.typing_state(now);
        if is_typing {
            return if self.activity.fg_category == "coding" || typing_hz >= 3.8 {
                UserActivityKind::Coding
            } else {
                UserActivityKind::Typing
            };
        }
        if self.activity.tracking {
            return if self.activity.cursor_velocity >= FAST_CURSOR_SPEED_PX_S {
                UserActivityKind::MouseFast
            } else {
                UserActivityKind::Tracking
            };
        }
        if self.telemetry.gpu_available && self.telemetry.gpu_pct >= 40.0 {
            return UserActivityKind::Gaming;
        }
        if self.settings.show_media && self.media_info.playing {
            return UserActivityKind::Media;
        }
        if self.cached_idle_secs >= 45 {
            return UserActivityKind::Sleepy;
        }
        if self.cached_idle_secs >= 20 {
            return UserActivityKind::Drowsy;
        }
        UserActivityKind::Idle
    }

    fn reactive_tracking_eligible(&self) -> bool {
        self.settings.enabled
            && self.settings.reactive_eyes
            && !self.effectively_hidden()
            && !self.expanded
            && self.spring_expand.val < 0.08
            && !self.bars.is_empty()
            && matches!(self.settings.mascot.as_str(), "eyes" | "cat" | "pulse")
            && matches!(
                self.last_island_state,
                IslandState::Idle | IslandState::Media | IslandState::Timer
            )
    }

    fn target_bar_for_cursor(&self, cursor: (i32, i32)) -> Option<&BarMonitor> {
        if let Some(b) = self.bars.iter().find(|b| {
            !b.hidden_for_fs
                && cursor.0 >= b.mon_left
                && cursor.0 < b.mon_right
                && cursor.1 >= b.mon_top
                && cursor.1 < b.mon_bottom
        }) {
            return Some(b);
        }
        self.bars
            .iter()
            .filter(|b| !b.hidden_for_fs)
            .min_by_key(|b| {
                let cx = (b.mon_left + b.mon_right) / 2;
                let cy = (b.mon_top + b.mon_bottom) / 2;
                let dx = i64::from(cursor.0 - cx);
                let dy = i64::from(cursor.1 - cy);
                dx * dx + dy * dy
            })
    }

    fn sync_mascot_springs_for_mood(&mut self, mood: MascotMood, now: Instant) {
        let ear_target = match mood {
            MascotMood::Listening => -2.1,
            MascotMood::Excited | MascotMood::Surprised => -1.7,
            MascotMood::Happy | MascotMood::Love => -1.2,
            MascotMood::Coding => -0.9,
            MascotMood::Typing => -0.5,
            MascotMood::Drowsy => 0.9,
            MascotMood::Sleepy | MascotMood::LowBattery => 1.6,
            _ => 0.0,
        };
        let eye_target = match mood {
            MascotMood::Excited | MascotMood::Surprised | MascotMood::CameraOn => 1.24,
            MascotMood::Listening => 1.12,
            MascotMood::Focused | MascotMood::Coding => 0.86,
            MascotMood::Typing => 0.90,
            MascotMood::Drowsy => 0.56,
            MascotMood::Sleepy => 0.25,
            _ => 1.0,
        };
        if (self.spring_ear_perk.target - ear_target).abs() > 0.02 {
            self.spring_ear_perk.set_target(ear_target);
            if self.last_anim_step.is_none() {
                self.last_anim_step = Some(now);
            }
        }
        if (self.spring_eye_open.target - eye_target).abs() > 0.02 {
            self.spring_eye_open.set_target(eye_target);
            if self.last_anim_step.is_none() {
                self.last_anim_step = Some(now);
            }
        }
    }

    fn poll_global_activity(&mut self, now: Instant) {
        let (mic, cam) = self.privacy.state();
        if mic != self.activity.mic_active || cam != self.activity.cam_active {
            self.activity.mic_active = mic;
            self.activity.cam_active = cam;
            self.dirty = true;
        }
        let clip_seq = unsafe {
            windows::Win32::System::DataExchange::GetClipboardSequenceNumber()
        };
        if self.activity.observe_clipboard(clip_seq)
            && self.settings.reactive_eyes
            && matches!(self.settings.mascot.as_str(), "eyes" | "cat" | "pulse")
            && !self.effectively_hidden()
        {
            self.transient_mood = Some((MascotMood::Wink, now + Duration::from_millis(1600)));
            self.dirty = true;
        }

        if !self.reactive_tracking_eligible() {
            return;
        }
        let (is_typing, _) = self.activity.typing_state(now);
        let poll_iv = if self.activity.tracking
            || is_typing
            || self.pointer_inside
            || self.spring_gaze_x.is_moving()
            || self.spring_gaze_y.is_moving()
        {
            if self.low_end_mode {
                CURSOR_ACTIVE_POLL_LOW_END
            } else {
                CURSOR_ACTIVE_POLL_INTERVAL
            }
        } else if self.cached_idle_secs >= 5 {
            Duration::from_millis(1500)
        } else {
            CURSOR_IDLE_POLL_INTERVAL
        };
        if self
            .activity
            .last_poll_at
            .is_some_and(|t| now.saturating_duration_since(t) < poll_iv)
        {
            return;
        }

        let mut pt = POINT::default();
        let got_cursor = unsafe { GetCursorPos(&mut pt) }.is_ok();
        let cursor = (pt.x, pt.y);
        let cur_res = if got_cursor {
            self.activity.observe_cursor(cursor, now)
        } else {
            CursorObserveResult {
                moved: false,
                started: false,
                became_idle: false,
                shook: false,
            }
        };
        if cur_res.shook {
            self.transient_mood = Some((MascotMood::Dizzy, now + Duration::from_millis(1900)));
            self.dirty = true;
        }

        let (idle_s, input_tick) = user_idle_info();
        let btn_down = unsafe {
            GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0
                || GetAsyncKeyState(i32::from(VK_RBUTTON.0)) < 0
        };
        let tick_changed = self.activity.last_input_tick.is_some_and(|p| p != input_tick);
        let caret = if tick_changed && !cur_res.moved && !btn_down {
            current_caret_screen_pos()
        } else {
            None
        };
        let _ = self
            .activity
            .observe_input_tick(input_tick, cur_res.moved, btn_down, caret, now);
        if idle_s != self.cached_idle_secs {
            let sleepy_now = idle_s >= 45 && !self.pointer_inside && !self.expanded;
            if self.was_sleepy && !sleepy_now && idle_s < 5 {
                self.transient_mood =
                    Some((MascotMood::Surprised, now + Duration::from_millis(1700)));
                self.dirty = true;
            }
            self.was_sleepy = sleepy_now;
            self.cached_idle_secs = idle_s;
        }

        let (typing_now, _) = self.activity.typing_state(now);
        let target_gaze = if self.pointer_inside {
            // Let local hover tracking handle direct pointer interaction over the island.
            (self.spring_gaze_x.target, self.spring_gaze_y.target)
        } else if cur_res.became_idle && !typing_now {
            self.activity.cursor_proximity = 0.0;
            (0.0, 0.0)
        } else if got_cursor {
            let look_pt = if typing_now && !self.activity.tracking {
                self.activity
                    .active_caret(now)
                    .unwrap_or((cursor.0 as f32, cursor.1 as f32))
            } else {
                (cursor.0 as f32, cursor.1 as f32)
            };
            if let Some(bar) = self.target_bar_for_cursor(cursor) {
                let sc = f32::from(normalize_top_bar_scale(self.settings.scale_pct)) / 100.0;
                let island_rect = Frect::new(
                    (bar.canvas_w_dip - self.spring_w.val) * 0.5,
                    self.spring_y.val,
                    self.spring_w.val,
                    self.spring_h.val,
                );
                let eye_center = bar_mascot_screen_center(
                    bar,
                    island_rect,
                    sc,
                    &self.settings,
                    self.bottom_anchored,
                    self.last_island_state == IslandState::Media,
                );
                let (gx, gy, prox) = compute_cursor_eye_gaze(
                    eye_center,
                    look_pt,
                    CURSOR_GAZE_RANGE_X,
                    CURSOR_GAZE_RANGE_Y,
                    CURSOR_GAZE_FALLOFF_PX,
                );
                self.activity.cursor_proximity = prox;
                if self.activity.tracking || typing_now {
                    (gx, gy)
                } else {
                    (0.0, 0.0)
                }
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };

        let gaze_eps = if self.low_end_mode { 0.40 } else { 0.22 };
        if (target_gaze.0 - self.spring_gaze_x.target).abs() > gaze_eps
            || (target_gaze.1 - self.spring_gaze_y.target).abs() > gaze_eps
        {
            self.spring_gaze_x.set_target(target_gaze.0);
            self.spring_gaze_y.set_target(target_gaze.1);
            if self.last_anim_step.is_none() {
                self.last_anim_step = Some(now);
            }
        }
        if cur_res.started || cur_res.became_idle {
            self.dirty = true;
        }
    }

    fn trigger_osd(&mut self, kind: OsdKind, pct: u8, muted: bool, now: Instant) {
        let switching_kind = self.last_osd.is_some_and(|o| o.kind != kind);
        let was_hidden = self.osd.is_none();
        let notice = OsdNotice {
            kind,
            pct,
            muted,
            expires_at: now + OSD_DURATION,
        };
        self.osd = Some(notice);
        self.last_osd = Some(notice);
        self.osd_p.set_target(1.0);
        if switching_kind || was_hidden {
            self.osd_fill_p.snap(f32::from(pct));
        } else {
            self.osd_fill_p.set_target(f32::from(pct));
        }
        if self.last_anim_step.is_none() {
            self.last_anim_step = Some(now);
        }
        self.sync_island_targets(false);
        self.dirty = true;
    }

    fn sync_island_targets(&mut self, snap: bool) {
        let state = self.desired_island_state();
        if state != IslandState::Expanded
            && state != IslandState::Hidden
            && state != IslandState::Osd
        {
            self.last_compact_state = state;
        }
        self.last_island_state = state;
        let (tw, th, tr, ty) = island_target_geom_for_pos_clock(
            &self.settings.mode,
            state,
            f32::from(self.settings.height_px),
            self.settings.minimal_notch,
            self.bottom_anchored,
            self.settings.clock_24h,
        );
        let ta = if state == IslandState::Hidden { 0.0 } else { 1.0 };
        let te = if state == IslandState::Expanded { 1.0 } else { 0.0 };
        let tosd = if self.osd.is_some() && !self.expanded { 1.0 } else { 0.0 };
        let tgap = if self.settings.mode == "split" && state == IslandState::Idle && !self.pointer_inside {
            SPLIT_GAP_IDLE_DIP
        } else {
            0.0
        };
        let tv = if self.vol_slider_open || matches!(self.dragging, Some((_, DragTarget::Volume(_, _)))) {
            1.0
        } else {
            0.0
        };
        let td = if self.dots_expanded { 1.0 } else { 0.0 };
        let thov = if self.pointer_inside { 1.0 } else { 0.0 };
        let sq = if self.media_info.playing { 2.8 } else { 0.0 };
        if snap {
            self.spring_w.snap(tw);
            self.spring_h.snap(th);
            self.spring_r.snap(tr);
            self.spring_y.snap(ty);
            self.spring_alpha.snap(ta);
            self.spring_expand.snap(te);
            self.spring_split_gap.snap(tgap);
            self.vol_slider_p.snap(tv);
            self.osd_p.snap(tosd);
            self.dots_p.snap(td);
            self.hover_lift.snap(thov);
            self.page_slide.snap(0.0);
            self.squiggle_amp.snap(sq);
            self.last_anim_step = None;
        } else {
            self.spring_w.set_target(tw);
            self.spring_h.set_target(th);
            self.spring_r.set_target(tr);
            self.spring_y.set_target(ty);
            self.spring_alpha.set_target(ta);
            self.spring_expand.set_target(te);
            self.spring_split_gap.set_target(tgap);
            self.vol_slider_p.set_target(tv);
            self.osd_p.set_target(tosd);
            self.dots_p.set_target(td);
            self.hover_lift.set_target(thov);
            self.squiggle_amp.set_target(sq);
            if self.last_anim_step.is_none() {
                self.last_anim_step = Some(Instant::now());
            }
        }
    }

    fn should_poll_media(&self) -> bool {
        !self.effectively_hidden()
            && (self.settings.mode != "auto-reveal"
                || self.pointer_inside
                || self.expanded
                || self.pinned
                || self.toast.is_some())
    }

    fn wave_interval(&self) -> Option<Duration> {
        if self.effectively_hidden() {
            return None;
        }
        if self.settings.show_media && self.media_info.playing {
            let comp = self.all_comp_mode();
            if self.spring_expand.val > 0.5 && self.page == NotchPage::Media {
                return Some(Duration::from_millis(if self.low_end_mode {
                    33
                } else if comp {
                    16
                } else {
                    20
                }));
            }
            if (self.last_island_state == IslandState::Media
                || (self.last_island_state == IslandState::Idle && self.settings.mode == "split"))
                && self.spring_expand.val <= 0.1
            {
                return Some(Duration::from_millis(if self.low_end_mode {
                    85
                } else if comp {
                    33
                } else {
                    50
                }));
            }
        }
        if matches!(
            self.current_mood,
            MascotMood::Love
                | MascotMood::Typing
                | MascotMood::Coding
                | MascotMood::Listening
                | MascotMood::CameraOn
                | MascotMood::Dizzy
                | MascotMood::Excited
                | MascotMood::Drowsy
        ) && self.spring_expand.val <= 0.08
            && matches!(self.settings.mascot.as_str(), "eyes" | "cat" | "pulse")
        {
            return Some(Duration::from_millis(match self.current_mood {
                MascotMood::Dizzy => {
                    if self.low_end_mode {
                        66
                    } else {
                        40
                    }
                }
                MascotMood::Typing | MascotMood::Coding | MascotMood::Listening => {
                    if self.low_end_mode {
                        280
                    } else if self.all_comp_mode() {
                        140
                    } else {
                        160
                    }
                }
                MascotMood::Excited | MascotMood::CameraOn => {
                    if self.low_end_mode {
                        220
                    } else {
                        120
                    }
                }
                MascotMood::Drowsy => {
                    if self.low_end_mode {
                        320
                    } else {
                        180
                    }
                }
                _ => {
                    if self.low_end_mode {
                        320
                    } else {
                        160
                    }
                }
            }));
        }
        None
    }

    fn set_hi_res_timer(&mut self, active: bool) {
        if active == self.hi_res_timer_active {
            return;
        }
        if let Some((begin_fn, end_fn)) = winmm_time_period_fns() {
            unsafe {
                if active {
                    let _ = begin_fn(1);
                } else {
                    let _ = end_fn(1);
                }
            }
            self.hi_res_timer_active = active;
        }
    }

    fn choose_default_page(&mut self) {
        let allowed = visible_hub_pages(&self.settings);
        if !allowed.contains(&self.page) {
            self.page = NotchPage::Controls;
        }
        if !self.user_picked_page {
            self.page = if self.settings.show_media
                && (self.media_info.playing
                    || (!self.settings.media_only_when_playing && self.media_info.active))
            {
                NotchPage::Media
            } else {
                NotchPage::Controls
            };
        }
    }

    fn sync_media_from_worker(&mut self, now: Instant, force: bool) {
        if matches!(self.dragging, Some((_, DragTarget::Seek(_, _)))) {
            return;
        }
        let gen = self.media_worker.generation();
        let due = force
            || gen != self.last_media_gen
            || self
                .last_media_poll
                .is_none_or(|t| t.elapsed() >= MEDIA_REFRESH_INTERVAL);
        if !due {
            return;
        }
        let next = self.media_worker.info();
        self.last_media_gen = gen;
        self.last_media_poll = Some(now);

        if let Some(until) = self.media_seek_hold_until {
            if now < until {
                let meta_changed = next.active != self.media_info.active
                    || next.playing != self.media_info.playing
                    || next.title != self.media_info.title
                    || next.artist != self.media_info.artist;
                let caught_up = (next.resolved_timeline(now).1 as i32
                    - self.media_info.resolved_timeline(now).1 as i32)
                    .abs()
                    <= 2;
                if !meta_changed && !caught_up {
                    return;
                }
            }
            self.media_seek_hold_until = None;
        }

        let art_changed = match (&self.media_info.album_art, &next.album_art) {
            (None, None) => false,
            (Some(a), Some(b)) => {
                !(Arc::ptr_eq(a, b)
                    || (a.width == b.width
                        && a.height == b.height
                        && a.dominant_rgb == b.dominant_rgb))
            }
            _ => true,
        };
        let meta_changed = next.active != self.media_info.active
            || next.playing != self.media_info.playing
            || next.title != self.media_info.title
            || next.artist != self.media_info.artist
            || art_changed;
        let timeline_changed = next != self.media_info;

        if timeline_changed || meta_changed {
            self.media_info = next;
            self.squiggle_amp
                .set_target(if self.media_info.playing { 3.0 } else { 0.0 });
            if meta_changed
                || (self.expanded && self.page == NotchPage::Media)
                || self.spring_expand.val > 0.05
            {
                self.dirty = true;
            }
        }
    }

    fn open_expanded(&mut self, now: Instant) {
        if !self.expanded {
            if self.settings.show_media && !self.hidden_for_fs {
                self.media_worker.request_refresh();
                self.sync_media_from_worker(now, false);
            }
            if self.settings.show_brightness
                && !matches!(self.dragging, Some((_, DragTarget::Brightness(_, _))))
            {
                self.brightness.refresh_if_stale(Duration::from_millis(600));
            }
            self.choose_default_page();
            self.auto_reveal_peek_until = None;
            self.leave_deadline = None;
            self.hover_expand_at = None;
            self.expanded = true;
            self.expanded_at = Some(now);
            self.page_slide.snap(0.0);
            self.sync_island_targets(false);
            self.dirty = true;
        }
    }

    fn switch_page(&mut self, next: NotchPage) {
        if next != self.page {
            let dir = if (next as i32) > (self.page as i32) {
                1.0
            } else {
                -1.0
            };
            self.page = next;
            self.user_picked_page = true;
            if self.settings.show_brightness
                && !matches!(self.dragging, Some((_, DragTarget::Brightness(_, _))))
            {
                self.brightness.refresh_if_stale(Duration::from_millis(600));
            }
            self.page_slide.snap(dir * 22.0);
            self.page_slide.set_target(0.0);
            if self.last_anim_step.is_none() {
                self.last_anim_step = Some(Instant::now());
            }
            self.dirty = true;
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        if !self.settings.enabled || self.bars.is_empty() {
            return None;
        }
        let now = Instant::now();
        let mut due: Option<Instant> = None;
        let mut take = |t: Instant| {
            due = Some(due.map_or(t, |cur| cur.min(t)));
        };
        if self.dragging.is_some() {
            take(now + Duration::from_millis(8));
        }
        if self.is_animating() && !self.effectively_hidden() {
            let interactive = self.is_interactive_animating();
            let step_ms = if !interactive {
                if self.low_end_mode {
                    80
                } else if self.all_comp_mode() {
                    33
                } else {
                    50
                }
            } else if self.all_comp_mode() {
                12
            } else {
                16
            };
            take(self.last_anim_step.map_or(now, |t| t + Duration::from_millis(step_ms)));
        }
        if let Some(iv) = self.wave_interval() {
            take(self.last_wave_step.map_or(now, |t| t + iv));
        }
        if !self.hidden_for_fs
            && !self.was_sleepy
            && self.cached_idle_secs < 45
            && matches!(self.settings.mascot.as_str(), "eyes" | "cat")
            && self.spring_expand.val < 0.05
            && self.last_island_state == IslandState::Idle
        {
            if self.current_mood == MascotMood::Calm {
                if let Some(bu) = self.blink_until {
                    take(bu);
                } else {
                    take(self.blink_next_at.max(now));
                }
            }
            take(self.mood_cycle_next_at.max(now));
        }
        if let Some((_, until)) = self.transient_mood {
            take(until);
        }
        if self.reactive_tracking_eligible() {
            let (is_typing, _) = self.activity.typing_state(now);
            let iv = if self.activity.tracking || is_typing || self.pointer_inside {
                if self.low_end_mode {
                    CURSOR_ACTIVE_POLL_LOW_END
                } else {
                    CURSOR_ACTIVE_POLL_INTERVAL
                }
            } else if self.cached_idle_secs >= 5 {
                Duration::from_millis(1500)
            } else {
                CURSOR_IDLE_POLL_INTERVAL
            };
            take(self.activity.last_poll_at.map_or(now, |t| t + iv));
        }
        if !self.hidden_for_fs && !self.is_busy_animating() {
            take(self.last_idle_check.map_or(now, |t| t + Duration::from_secs(5)));
        }
        if let Some(hd) = self.hover_expand_at {
            take(hd);
        }
        if self.pointer_inside
            && !self.expanded
            && !self.collapsed_by_click
            && !self.effectively_hidden()
            && matches!(
                self.settings.trigger_mode.as_str(),
                "ctrl-hover" | "alt-hover" | "shift-hover"
            )
        {
            take(now + Duration::from_millis(75));
        }
        if self.pointer_inside
            && !self.pinned
            && !self.hotkey_open
            && self.dragging.is_none()
            && self.leave_deadline.is_none()
            && self.hover_expand_at.is_none()
            && !self.effectively_hidden()
        {
            let iv = if self.expanded {
                Duration::from_millis(250)
            } else {
                Duration::from_millis(120)
            };
            take(self.last_hover_sanity_at.map_or(now, |t| t + iv));
        }
        if let Some(leave) = self.leave_deadline {
            take(leave);
        }
        if let Some(peek) = self.auto_reveal_peek_until {
            take(peek);
        }
        if let Some(ref toast) = self.toast {
            take(toast.expires_at);
        }
        if let Some(ref osd) = self.osd {
            take(osd.expires_at);
        }
        if self.timer_end.is_some() {
            take(now + Duration::from_millis(500));
        }
        if let Some(until) = self.media_seek_hold_until {
            take(until);
        }
        if self.should_poll_media() && !self.is_busy_animating() {
            if self.settings.show_media && !matches!(self.dragging, Some((_, DragTarget::Seek(..)))) {
                take(
                    self.last_media_poll
                        .map_or(now, |t| t + MEDIA_REFRESH_INTERVAL),
                );
            }
            take(
                self.last_sys_poll
                    .map_or(now, |t| t + SYSTEM_REFRESH_INTERVAL),
            );
        }
        due
    }

    pub fn tick(&mut self, fullscreen_monitors: &[isize]) -> Vec<TopBarAction> {
        if !self.settings.enabled {
            return Vec::new();
        }
        self.process_events();
        if self.dragging.is_some() {
            self.service_active_drag(Instant::now());
        } else {
            self.maybe_sample_backdrop_luminance(Instant::now());
        }

        let now = Instant::now();
        let can_blink = matches!(self.settings.mascot.as_str(), "eyes" | "cat")
            && self.spring_expand.val < 0.05
            && self.last_island_state == IslandState::Idle
            && self.current_mood == MascotMood::Calm;
        if let Some(until) = self.blink_until {
            if !can_blink || now >= until {
                self.blink_until = None;
                self.blink_seq = self.blink_seq.wrapping_add(1);
                let delay_ms = 3600 + (self.blink_seq % 5) as u64 * 520;
                self.blink_next_at = now + Duration::from_millis(delay_ms);
                self.dirty = true;
            }
        } else if now >= self.blink_next_at {
            if can_blink {
                self.blink_until = Some(now + Duration::from_millis(135));
                self.dirty = true;
            } else {
                // Keep blink_next_at in the future so Starry/Sleepy/Pulse never busy-spin.
                self.blink_next_at = now + Duration::from_secs(4);
            }
        }

        if let Some((_, until)) = self.transient_mood {
            if now >= until {
                self.transient_mood = None;
                self.dirty = true;
            }
        }
        if !self.is_busy_animating()
            && self
                .last_idle_check
                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(5))
        {
            self.last_idle_check = Some(now);
            let (idle_s, _) = user_idle_info();
            let sleepy_now = idle_s >= 45 && !self.pointer_inside && !self.expanded;
            if self.was_sleepy && !sleepy_now && idle_s < 5 {
                self.transient_mood =
                    Some((MascotMood::Surprised, now + Duration::from_millis(1700)));
                self.dirty = true;
            }
            self.was_sleepy = sleepy_now;
            if idle_s != self.cached_idle_secs {
                self.cached_idle_secs = idle_s;
            }
        }
        self.poll_global_activity(now);
        if now >= self.mood_cycle_next_at {
            if matches!(self.settings.mascot.as_str(), "eyes" | "cat")
                && self.spring_expand.val < 0.05
                && self.last_island_state == IslandState::Idle
                && !self.activity.tracking
            {
                self.idle_variety_idx = next_idle_variety(self.idle_variety_idx);
                let hold_secs = if self.idle_variety_idx == 2 {
                    2
                } else if self.idle_variety_idx == 1 {
                    4
                } else {
                    9
                };
                self.mood_cycle_next_at = now + Duration::from_secs(hold_secs);
                self.dirty = true;
            } else {
                self.mood_cycle_next_at = now + Duration::from_secs(5);
            }
        }
        let next_mood = self.compute_mood(now);
        if next_mood != self.current_mood {
            self.current_mood = next_mood;
            self.dirty = true;
        }
        self.activity.activity = self.compute_activity_kind(now);
        self.sync_mascot_springs_for_mood(self.current_mood, now);

        if let Some(end) = self.timer_end {
            if now >= end {
                self.timer_end = None;
                self.timer_paused_rem = None;
                self.last_timer_sec = u64::MAX;
                self.sessions_done = self.sessions_done.saturating_add(1);
                self.save_hub_state();
                self.transient_mood =
                    Some((MascotMood::Starry, now + Duration::from_millis(3200)));
                self.push_notification("Focus complete", "Nice work — session logged");
            } else {
                let sec = end.duration_since(now).as_secs();
                if sec != self.last_timer_sec {
                    self.last_timer_sec = sec;
                    self.dirty = true;
                }
            }
        }
        if let Some(osd) = self.osd {
            if now >= osd.expires_at {
                self.osd = None;
                self.osd_p.set_target(0.0);
                self.sync_island_targets(false);
                if self.last_anim_step.is_none() {
                    self.last_anim_step = Some(now);
                }
                self.dirty = true;
            }
        }
        if let Some(ref t) = self.toast {
            if now >= t.expires_at {
                self.toast = None;
                self.dirty = true;
            }
        }
        if self.pointer_inside
            && !self.expanded
            && !self.collapsed_by_click
            && !self.effectively_hidden()
            && matches!(
                self.settings.trigger_mode.as_str(),
                "ctrl-hover" | "alt-hover" | "shift-hover"
            )
        {
            if self.trigger_allows_hover() {
                if self.hover_expand_at.is_none() {
                    self.hover_expand_at =
                        Some(now + Duration::from_millis(u64::from(self.settings.hover_delay_ms)));
                }
            } else {
                self.hover_expand_at = None;
            }
        }
        if let Some(hd) = self.hover_expand_at {
            if now >= hd {
                self.hover_expand_at = None;
                if self.pointer_inside
                    && !self.expanded
                    && self.trigger_allows_hover()
                {
                    self.open_expanded(now);
                }
            }
        }
        if let Some(leave_at) = self.leave_deadline {
            if now >= leave_at {
                if self.cursor_still_inside_any_bar() {
                    self.pointer_inside = true;
                    self.leave_deadline = Some(now + LEAVE_DWELL);
                    self.rearm_hover_expand_if_eligible(now);
                } else {
                    self.leave_deadline = None;
                    self.hover_expand_at = None;
                    self.pointer_inside = false;
                    self.collapsed_by_click = false;
                    self.dots_expanded = false;
                    self.vol_slider_open = false;
                    self.hover_zone = HitZone::None;
                    self.gaze_x = 0.0;
                    self.gaze_y = 0.0;
                    self.spring_gaze_x.set_target(0.0);
                    self.spring_gaze_y.set_target(0.0);
                    self.pet_wiggle_count = 0;
                    self.pet_last_dir = 0;
                    self.hover_lift.set_target(0.0);
                    if self.dragging.is_none() && !self.pinned {
                        let was_expanded = self.expanded;
                        self.expanded = false;
                        self.hotkey_open = false;
                        self.expanded_at = None;
                        self.user_picked_page = false;
                        if was_expanded
                            && self.settings.mode == "auto-reveal"
                            && !self.effectively_hidden()
                        {
                            self.auto_reveal_peek_until = Some(now + AUTO_REVEAL_CLOSE_PEEK);
                        }
                    }
                    self.sync_island_targets(false);
                    self.last_anim_step = Some(now);
                    self.dirty = true;
                }
            }
        }
        // Self-healing guard against out-of-order or dropped WM_MOUSELEAVE messages after
        // rapid hover sweeps / SetWindowRgn transitions.
        if self.pointer_inside
            && !self.pinned
            && !self.hotkey_open
            && self.dragging.is_none()
            && self.leave_deadline.is_none()
            && self.hover_expand_at.is_none()
            && !self.effectively_hidden()
        {
            let sanity_iv = if self.expanded {
                Duration::from_millis(250)
            } else {
                Duration::from_millis(120)
            };
            if self
                .last_hover_sanity_at
                .is_none_or(|t| now.saturating_duration_since(t) >= sanity_iv)
            {
                self.last_hover_sanity_at = Some(now);
                if self.cursor_still_inside_any_bar() {
                    if !self.expanded {
                        self.rearm_hover_expand_if_eligible(now);
                    }
                } else {
                    self.leave_deadline = Some(now + LEAVE_DWELL);
                }
            }
        }
        if let Some(peek_until) = self.auto_reveal_peek_until {
            if now >= peek_until {
                self.auto_reveal_peek_until = None;
                self.sync_island_targets(false);
                self.last_anim_step = Some(now);
                self.dirty = true;
            }
        }

        let mut any_bar_fs_changed = false;
        let mut hidden_monitors: Vec<isize> = Vec::new();
        let hide_for_app_now = self.hidden_for_app && !self.hotkey_open;
        for bar in &mut self.bars {
            let bar_fs = (self.settings.hide_in_fullscreen
                && fullscreen_monitors.contains(&bar.monitor))
                || hide_for_app_now;
            if bar_fs != bar.hidden_for_fs {
                bar.hidden_for_fs = bar_fs;
                any_bar_fs_changed = true;
                self.dirty = true;
            }
            if bar_fs {
                hidden_monitors.push(bar.monitor);
                if bar.shown && !bar.bar_hwnd.0.is_null() {
                    unsafe {
                        let _ = ShowWindow(bar.bar_hwnd, SW_HIDE);
                    }
                    bar.shown = false;
                }
            }
        }
        if !hidden_monitors.is_empty() {
            TOP_BAR_INPUT.with(|cell| {
                cell.borrow_mut()
                    .hit_shapes
                    .retain(|(m, _)| !hidden_monitors.contains(m));
            });
        }
        let all_fs = !self.bars.is_empty()
            && self.bars.iter().all(|b| {
                self.settings.hide_in_fullscreen && fullscreen_monitors.contains(&b.monitor)
            });
        let all_hidden = !self.bars.is_empty() && self.bars.iter().all(|b| b.hidden_for_fs);
        let hovered_fs = self
            .hovered_monitor
            .is_some_and(|m| self.settings.hide_in_fullscreen && fullscreen_monitors.contains(&m));
        if any_bar_fs_changed && (all_hidden || hovered_fs) {
            self.expanded = false;
            self.pinned = false;
            self.hotkey_open = false;
            self.pointer_inside = false;
            self.collapsed_by_click = false;
            self.dots_expanded = false;
            self.vol_slider_open = false;
            self.hover_expand_at = None;
            self.leave_deadline = None;
            self.auto_reveal_peek_until = None;
            self.dragging = None;
            self.osd = None;
            self.last_osd = None;
            self.toast = None;
            self.hover_zone = HitZone::None;
            self.set_hi_res_timer(false);
            self.sync_island_targets(true);
            self.last_anim_step = None;
        }
        if all_fs != self.hidden_for_fs {
            self.hidden_for_fs = all_fs;
            self.dirty = true;
        }
        if all_hidden {
            if self.fs_hidden_since.is_none() {
                self.fs_hidden_since = Some(now);
                self.trim_gpu_throttled();
            } else if !self.comp_suspended
                && self
                    .fs_hidden_since
                    .is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_secs(3))
            {
                self.suspend_gpu_surfaces();
            }
        } else {
            self.fs_hidden_since = None;
            if self.comp_suspended && self.settings.enabled {
                self.comp_suspended = false;
                self.rebuild_windows();
                self.dirty = true;
            }
        }

        // Defer blocking OS sensor polls while mid-animation so frames stay locked at 60–120 FPS.
        let active_poll = self.should_poll_media() && !self.is_busy_animating();
        self.media_worker.set_enabled_for(
            WorkerConsumer::TopBar,
            self.settings.show_media && !self.effectively_hidden() && self.should_poll_media(),
        );
        if self.settings.show_media && !self.effectively_hidden() && self.should_poll_media() {
            self.sync_media_from_worker(now, false);
        }
        if self.settings.show_volume && !self.effectively_hidden() {
            if let Some((vp, vm)) = self.vol_watcher.poll_change(now, active_poll) {
                if !self.vol_initialized {
                    self.volume_pct = vp;
                    self.volume_muted = vm;
                    self.vol_fill_p.snap(f32::from(vp));
                    self.osd_fill_p.snap(f32::from(vp));
                    self.vol_initialized = true;
                    if self.expanded {
                        self.dirty = true;
                    }
                } else if vp != self.volume_pct || vm != self.volume_muted {
                    self.volume_pct = vp;
                    self.volume_muted = vm;
                    if !matches!(self.dragging, Some((_, DragTarget::Volume(_, _)))) {
                        self.vol_fill_p.set_target(f32::from(vp));
                    }
                    if !self.expanded && self.dragging.is_none() {
                        self.trigger_osd(OsdKind::Volume, vp, vm, now);
                    } else {
                        if self.last_anim_step.is_none() {
                            self.last_anim_step = Some(now);
                        }
                        self.dirty = true;
                    }
                }
            }
        }
        if let Some(bp) = self.brightness.poll_change(&mut self.last_brightness_seq) {
            self.apply_observed_brightness(bp, now);
        }
        if active_poll
            && self
                .last_sys_poll
                .is_none_or(|t| t.elapsed() >= SYSTEM_REFRESH_INTERVAL)
        {
            self.refresh_system_state(false);
        }

        {
            let desired = self.desired_island_state();
            if desired != self.last_island_state {
                self.sync_island_targets(false);
            }
            let media_wave_hi_res = self.settings.show_media
                && self.media_info.playing
                && self.spring_expand.val > 0.5
                && self.page == NotchPage::Media;
            if self.is_animating() && !self.effectively_hidden() {
                let interactive = self.is_interactive_animating();
                self.set_hi_res_timer(interactive && self.all_comp_mode());
                let dt = self
                    .last_anim_step
                    .map_or(1.0 / 60.0, |p| now.saturating_duration_since(p).as_secs_f32())
                    .clamp(0.002, 0.025);
                self.last_anim_step = Some(now);
                let collapsing = !self.expanded && self.spring_expand.target < 0.5;
                let (k_main, d_main) = if collapsing {
                    (STIFFNESS_COLLAPSE, DAMPING_COLLAPSE)
                } else {
                    (STIFFNESS_EXPAND, DAMPING_EXPAND)
                };
                let mut moved = false;
                moved |= self.spring_w.step(dt, k_main, d_main);
                moved |= self.spring_h.step(dt, k_main, d_main);
                moved |= self.spring_r.step(dt, k_main, d_main);
                moved |= self.spring_y.step(dt, k_main, d_main);
                moved |= self.spring_alpha.step_unit(dt, 360.0, 38.0);
                moved |= self.spring_expand.step_unit(dt, k_main, d_main);
                moved |= self.spring_split_gap.step(dt, k_main, d_main);
                moved |= self.vol_slider_p.step_unit(dt, 440.0, 38.0);
                moved |= self.osd_p.step_unit(dt, 440.0, 40.0);
                moved |= self.osd_fill_p.step(dt, 480.0, 43.0);
                moved |= self.vol_fill_p.step(dt, 480.0, 43.0);
                moved |= self.brightness_fill_p.step(dt, 480.0, 43.0);
                moved |= self.dots_p.step_unit(dt, 440.0, 38.0);
                moved |= self.hover_lift.step_unit(dt, 380.0, 35.0);
                moved |= self.page_slide.step(dt, 410.0, 38.0);
                moved |= self.squiggle_amp.step_unit(dt, 240.0, 26.0);
                moved |= self.spring_gaze_x.step(dt, 360.0, 30.0);
                moved |= self.spring_gaze_y.step(dt, 360.0, 30.0);
                moved |= self.spring_ear_perk.step(dt, 320.0, 26.0);
                moved |= self.spring_eye_open.step(dt, 340.0, 28.0);
                self.gaze_x = self.spring_gaze_x.val;
                self.gaze_y = self.spring_gaze_y.val;
                if self.osd.is_none() && self.osd_p.val < 0.02 {
                    self.last_osd = None;
                }
                if moved {
                    self.dirty = true;
                }
                if !self.is_animating() {
                    self.last_anim_step = None;
                    self.set_hi_res_timer(self.all_comp_mode() && media_wave_hi_res);
                    self.trim_gpu_throttled();
                }
            } else {
                if self.is_animating() && self.effectively_hidden() {
                    self.spring_w.snap(self.spring_w.target);
                    self.spring_h.snap(self.spring_h.target);
                    self.spring_r.snap(self.spring_r.target);
                    self.spring_y.snap(self.spring_y.target);
                    self.spring_alpha.snap(self.spring_alpha.target);
                    self.spring_expand.snap(self.spring_expand.target);
                    self.spring_split_gap.snap(self.spring_split_gap.target);
                    self.vol_slider_p.snap(self.vol_slider_p.target);
                    self.osd_p.snap(self.osd_p.target);
                    self.osd_fill_p.snap(self.osd_fill_p.target);
                    self.vol_fill_p.snap(self.vol_fill_p.target);
                    self.brightness_fill_p.snap(self.brightness_fill_p.target);
                    self.dots_p.snap(self.dots_p.target);
                    self.hover_lift.snap(self.hover_lift.target);
                    self.page_slide.snap(self.page_slide.target);
                    self.squiggle_amp.snap(self.squiggle_amp.target);
                    self.spring_gaze_x.snap(self.spring_gaze_x.target);
                    self.spring_gaze_y.snap(self.spring_gaze_y.target);
                    self.spring_ear_perk.snap(self.spring_ear_perk.target);
                    self.spring_eye_open.snap(self.spring_eye_open.target);
                    self.last_anim_step = None;
                }
                self.set_hi_res_timer(
                    self.all_comp_mode() && !self.effectively_hidden() && media_wave_hi_res,
                );
            }
            if let Some(iv) = self.wave_interval() {
                let elapsed = self.last_wave_step.map(|t| now.saturating_duration_since(t));
                if elapsed.is_none_or(|d| d >= iv) {
                    let dt_sec = elapsed
                        .map_or(iv.as_secs_f64(), |d| d.as_secs_f64())
                        .clamp(0.004, 0.25);
                    self.last_wave_step = Some(now);
                    self.eq_time_sec += dt_sec;
                    if self.settings.show_media && self.media_info.playing {
                        let sample = if self.volume_muted {
                            Some((0.0, 0.0, 0.0))
                        } else {
                            self.audio_meter.sample(now)
                        };
                        self.beat_env
                            .step(dt_sec as f32, self.eq_time_sec, sample, self.volume_muted);
                    } else {
                        self.beat_env.reset();
                    }
                    self.dirty = true;
                }
            } else {
                self.last_wave_step = None;
                if !self.media_info.playing || self.hidden_for_fs {
                    self.beat_env.reset();
                    self.audio_meter.release();
                }
            }
        }

        if self.dirty {
            self.render_all();
        }
        self.actions.drain(..).collect()
    }

    pub fn status_json(&self) -> Json {
        let state_label = match self.last_island_state {
            IslandState::Hidden => "hidden",
            IslandState::Idle => "idle",
            IslandState::Media => "media",
            IslandState::Timer => "timer",
            IslandState::Osd => "osd",
            IslandState::Toast => "toast",
            IslandState::Expanded => "expanded",
        };
        let gpu_backdrop = self.bars.iter().any(|b| b.comp.is_some());
        let (media_progress, media_elapsed_sec, media_duration_sec) =
            self.media_info.resolved_timeline(Instant::now());
        let mut obj = Json::object();
        obj.set("enabled", self.settings.enabled)
            .set("mode", self.settings.mode.clone())
            .set("surface", self.settings.surface.clone())
            .set("mascot", self.settings.mascot.clone())
            .set("glow_theme", self.settings.glow_theme.clone())
            .set("scale_pct", f64::from(self.settings.scale_pct))
            .set("position", self.settings.position.clone())
            .set("effective_position", self.active_position.clone())
            .set("trigger_mode", self.settings.trigger_mode.clone())
            .set("hover_delay_ms", f64::from(self.settings.hover_delay_ms))
            .set("hotkey", self.settings.hotkey.clone())
            .set("hidden_for_app", self.hidden_for_app)
            .set("repositioned_for_app", self.repositioned_for_app)
            .set("state", state_label)
            .set("mood", self.current_mood.as_str())
            .set("activity", self.activity.activity.as_str())
            .set("reactive_eyes", self.settings.reactive_eyes)
            .set("gaze_x", f64::from((self.gaze_x * 100.0).round() / 100.0))
            .set("gaze_y", f64::from((self.gaze_y * 100.0).round() / 100.0))
            .set("mic_active", self.activity.mic_active)
            .set("cam_active", self.activity.cam_active)
            .set("typing", self.activity.typing_state(Instant::now()).0)
            .set("page", f64::from(self.page as u32))
            .set("shelf_count", f64::from(self.shelf_items.len() as u32))
            .set("gpu_backdrop", gpu_backdrop)
            .set("media_active", self.media_info.active)
            .set("media_playing", self.media_info.playing)
            .set("media_elapsed_sec", f64::from(media_elapsed_sec))
            .set("media_duration_sec", f64::from(media_duration_sec))
            .set("media_progress", f64::from(media_progress))
            .set("beat_live", self.beat_env.using_live_audio())
            .set("beat_energy", f64::from(self.beat_env.beat_energy()))
            .set("brightness_pct", f64::from(self.brightness_pct))
            .set("visible", self.spring_alpha.val > 0.02 && !self.effectively_hidden())
            .set("expanded", self.expanded || self.pinned)
            .set("monitors", self.bars.len() as f64)
            .set(
                "status_note",
                if !self.settings.enabled {
                    "Off".to_string()
                } else if self.hidden_for_fs {
                    "Hidden in fullscreen".to_string()
                } else if self.hidden_for_app && !self.hotkey_open {
                    "Hidden for active app".to_string()
                } else {
                    format!(
                        "Active · {} · {} · {} ({}{}{})",
                        self.settings.mode,
                        self.settings.surface,
                        self.active_position,
                        state_label,
                        if self.repositioned_for_app { " · moved" } else { "" },
                        if gpu_backdrop { " · GPU" } else { "" }
                    )
                },
            );
        obj
    }

    fn rearm_hover_expand_if_eligible(&mut self, now: Instant) {
        let mouse_btn_held = unsafe {
            GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0
                || GetAsyncKeyState(i32::from(VK_RBUTTON.0)) < 0
        };
        let alt_held = unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) < 0 };
        if !self.expanded
            && !alt_held
            && !self.collapsed_by_click
            && !mouse_btn_held
            && self.hover_expand_at.is_none()
            && self.trigger_allows_hover()
        {
            let delay_ms = u64::from(self.settings.hover_delay_ms);
            let dwell = if delay_ms == 0 {
                Duration::ZERO
            } else if self.settings.mode == "auto-reveal"
                && self.last_island_state == IslandState::Hidden
            {
                Duration::from_millis(delay_ms.min(AUTO_REVEAL_DWELL.as_millis() as u64))
            } else {
                Duration::from_millis(delay_ms)
            };
            self.hover_expand_at = Some(now + dwell);
        }
    }

    fn cursor_still_inside_any_bar(&self) -> bool {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        TOP_BAR_INPUT.with(|cell| {
            let s = cell.borrow();
            for bar in &self.bars {
                let mut local = pt;
                if unsafe { ScreenToClient(bar.bar_hwnd, &mut local) }.as_bool() {
                    let scale = bar.dpi as f32 / 96.0;
                    let lx = local.x as f32 / scale;
                    let ly = local.y as f32 / scale;
                    if let Some((_, shape)) = s.hit_shapes.iter().find(|(m, _)| *m == bar.monitor) {
                        if point_hits_island_shape(lx, ly, *shape) {
                            return true;
                        }
                    }
                }
            }
            false
        })
    }

    fn refresh_system_state(&mut self, force: bool) {
        let now = Instant::now();
        self.last_sys_poll = Some(now);
        if self.settings.show_volume || force {
            if let Some((vol_pct, muted)) = self.vol_watcher.poll_change(now, true) {
                if force || !self.vol_initialized {
                    self.volume_pct = vol_pct;
                    self.volume_muted = muted;
                    self.vol_fill_p.snap(f32::from(vol_pct));
                    self.osd_fill_p.snap(f32::from(vol_pct));
                    self.vol_initialized = true;
                    self.dirty = true;
                }
            }
        }
        if self.settings.show_battery || force {
            let pwr = read_power_snapshot(false);
            let bat = pwr.has_battery.then_some(pwr.battery_pct);
            if force || bat != self.battery_pct || pwr.charging != self.battery_charging {
                self.battery_pct = bat;
                self.battery_charging = pwr.charging;
                self.dirty = true;
            }
        }
        if self.settings.show_brightness && force {
            self.brightness.refresh();
        }
        let (hour, minute, _sec) = local_hour_minute();
        let minute_key = u32::from(hour) * 60 + u32::from(minute);
        if force || minute_key != self.last_clock_minute {
            self.last_clock_minute = minute_key;
            self.dirty = true;
        }
    }

    fn process_events(&mut self) {
        let events: Vec<BarEvent> =
            TOP_BAR_INPUT.with(|cell| cell.borrow_mut().pending_events.drain(..).collect());
        let now = Instant::now();
        let sc = f32::from(normalize_top_bar_scale(self.settings.scale_pct)) / 100.0;
        for ev in events {
            match ev {
                BarEvent::MouseMove(mon, raw_px, raw_py) => {
                    let canvas_w = self
                        .bars
                        .iter()
                        .find(|b| b.monitor == mon)
                        .map_or(CANVAS_W_DIP, |b| b.canvas_w_dip);
                    let (px, py) = scale_to_base_dip_anchored(raw_px, raw_py, canvas_w, sc, self.bottom_anchored);
                    let was_inside = self.pointer_inside;
                    self.hovered_monitor = Some(mon);
                    self.pointer_inside = true;
                    self.leave_deadline = None;
                    if !was_inside {
                        if self.was_sleepy {
                            self.was_sleepy = false;
                            self.transient_mood =
                                Some((MascotMood::Surprised, now + Duration::from_millis(1500)));
                        }
                        self.hover_lift.set_target(1.0);
                        if self.last_anim_step.is_none() {
                            self.last_anim_step = Some(now);
                        }
                        self.dirty = true;
                    }
                    // Pet-wiggle detector: quick back-and-forth horizontal stroke triggers Love heart eyes!
                    let dx_pet = px - self.pet_last_x;
                    if dx_pet.abs() >= 14.0 {
                        let dir: i8 = if dx_pet > 0.0 { 1 } else { -1 };
                        self.pet_last_x = px;
                        let in_window = self
                            .pet_window_start
                            .is_some_and(|t| now.saturating_duration_since(t) <= Duration::from_millis(1300));
                        if !in_window {
                            self.pet_window_start = Some(now);
                            self.pet_wiggle_count = 1;
                            self.pet_last_dir = dir;
                        } else if dir != self.pet_last_dir {
                            self.pet_last_dir = dir;
                            self.pet_wiggle_count = self.pet_wiggle_count.saturating_add(1);
                            if self.pet_wiggle_count >= 4 {
                                self.pet_wiggle_count = 0;
                                self.pet_window_start = None;
                                self.transient_mood =
                                    Some((MascotMood::Love, now + Duration::from_millis(3500)));
                                self.dirty = true;
                            }
                        }
                    }
                    let cx = canvas_w * 0.5;
                    let ngx = ((px - cx) / 55.0).clamp(-1.0, 1.0) * CURSOR_GAZE_RANGE_X;
                    let ngy = ((py - (self.spring_y.val + 16.0)) / 36.0).clamp(-1.0, 1.0)
                        * CURSOR_GAZE_RANGE_Y;
                    if (ngx - self.spring_gaze_x.target).abs() > 0.15
                        || (ngy - self.spring_gaze_y.target).abs() > 0.15
                    {
                        self.spring_gaze_x.set_target(ngx);
                        self.spring_gaze_y.set_target(ngy);
                        self.gaze_x = ngx;
                        self.gaze_y = ngy;
                        if matches!(self.settings.mascot.as_str(), "eyes" | "cat")
                            && self.spring_expand.val < 0.05
                            && self.last_island_state == IslandState::Idle
                            && self
                                .last_gaze_redraw
                                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(33))
                        {
                            self.last_gaze_redraw = Some(now);
                            if self.last_anim_step.is_none() {
                                self.last_anim_step = Some(now);
                            }
                            self.dirty = true;
                        }
                    }
                    if let Some((dmon, drag)) = self.dragging {
                        if dmon == mon {
                            match drag {
                                DragTarget::Brightness(x0, x1) => {
                                    let pct = slider_pct_from_x(px, x0, x1, 0);
                                    if pct != self.brightness_pct {
                                        self.brightness_pct = pct;
                                        self.brightness_initialized = true;
                                        self.brightness_fill_p.snap(f32::from(pct));
                                        self.last_local_brightness_set = Some(now);
                                        if self.last_brightness_hw_set.is_none_or(|t| {
                                            now.saturating_duration_since(t)
                                                >= Duration::from_millis(35)
                                        }) {
                                            self.last_brightness_hw_set = Some(now);
                                            self.brightness.set_pct_for_monitor(
                                                Some(dmon),
                                                self.settings.all_monitors,
                                                pct,
                                            );
                                        }
                                        self.dirty = true;
                                    }
                                }
                                DragTarget::Volume(x0, x1) => {
                                    let pct = slider_pct_from_x(px, x0, x1, 0);
                                    if pct != self.volume_pct {
                                        self.volume_pct = pct;
                                        self.volume_muted = pct == 0;
                                        self.vol_fill_p.snap(f32::from(pct));
                                        let _ = self.vol_watcher.set_pct(now, pct);
                                        self.dirty = true;
                                    }
                                }
                                DragTarget::Seek(x0, x1) => {
                                    let ratio = ((px - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
                                    self.media_info.set_seek_ratio(ratio, None);
                                    self.dirty = true;
                                }
                                DragTarget::Reposition {
                                    start_cursor,
                                    start_win_left,
                                    start_win_top,
                                    moved,
                                } => {
                                    let mut pt = POINT::default();
                                    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                                        let dx = pt.x - start_cursor.0;
                                        let dy = pt.y - start_cursor.1;
                                        let next_moved = moved || dx.abs() >= 6 || dy.abs() >= 6;
                                        if let Some(bar) = self.bars.iter_mut().find(|b| b.monitor == mon) {
                                            let scale = bar.dpi as f32 / 96.0;
                                            let pw = (bar.canvas_w_dip * scale).round() as i32;
                                            let pill_offset_y_px = (self.spring_y.val * sc * scale).round() as i32;
                                            let pill_h_px = (34.0 * sc * scale).round() as i32;
                                            let (nx, ny) = compute_reposition_drag_window_pos(
                                                (bar.mon_left, bar.mon_top, bar.mon_right, bar.mon_bottom),
                                                bar.work_bottom,
                                                (start_win_left, start_win_top),
                                                (dx, dy),
                                                pw,
                                                pill_offset_y_px,
                                                pill_h_px,
                                            );
                                            if nx != bar.win_left || ny != bar.win_top {
                                                bar.win_left = nx;
                                                bar.win_top = ny;
                                                unsafe {
                                                    let _ = SetWindowPos(
                                                        bar.bar_hwnd,
                                                        Some(HWND_TOPMOST),
                                                        nx,
                                                        ny,
                                                        0,
                                                        0,
                                                        SWP_NOACTIVATE | SWP_NOSIZE,
                                                    );
                                                }
                                            }
                                        }
                                        self.dragging = Some((
                                            mon,
                                            DragTarget::Reposition {
                                                start_cursor,
                                                start_win_left,
                                                start_win_top,
                                                moved: next_moved,
                                            },
                                        ));
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    let mouse_btn_held = unsafe {
                        GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0
                            || GetAsyncKeyState(i32::from(VK_RBUTTON.0)) < 0
                    };
                    let alt_held = unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) < 0 };
                    if !self.expanded
                        && !alt_held
                        && !self.collapsed_by_click
                        && !mouse_btn_held
                        && self.hover_expand_at.is_none()
                        && self.trigger_allows_hover()
                    {
                        let delay_ms = u64::from(self.settings.hover_delay_ms);
                        let dwell = if delay_ms == 0 {
                            Duration::ZERO
                        } else if self.settings.mode == "auto-reveal"
                            && (!was_inside || self.last_island_state == IslandState::Hidden)
                        {
                            Duration::from_millis(delay_ms.min(AUTO_REVEAL_DWELL.as_millis() as u64))
                        } else {
                            Duration::from_millis(delay_ms)
                        };
                        self.hover_expand_at = Some(now + dwell);
                    }
                    let zone = self.hit_test(mon, px, py);
                    if self.expanded {
                        let rx = (canvas_w - EXP_W) * 0.5;
                        let ry = self.spring_y.val;
                        let bx = rx + 22.0;
                        let bw = EXP_W - 44.0;
                        let ty = ry + 34.0 + 108.0;
                        let in_vol_corridor = self.page == NotchPage::Media
                            && px >= bx + bw - 126.0
                            && px <= bx + bw + 4.0
                            && py >= ty - 16.0
                            && py <= ty + 16.0;
                        let in_vol = matches!(zone, HitZone::VolumeIcon | HitZone::VolumeSlider(_, _))
                            || (self.vol_slider_open && in_vol_corridor);
                        if self.vol_slider_open != in_vol {
                            self.vol_slider_open = in_vol;
                            self.vol_slider_p.set_target(if in_vol { 1.0 } else { 0.0 });
                            if self.last_anim_step.is_none() {
                                self.last_anim_step = Some(now);
                            }
                            self.dirty = true;
                        }
                        let in_dots = px >= rx + 12.0
                            && px <= rx + EXP_W - 12.0
                            && py >= ry + EXP_H - 42.0
                            && py <= ry + EXP_H + 2.0;
                        if self.dots_expanded != in_dots {
                            self.dots_expanded = in_dots;
                            self.dots_p.set_target(if in_dots { 1.0 } else { 0.0 });
                            if self.last_anim_step.is_none() {
                                self.last_anim_step = Some(now);
                            }
                            self.dirty = true;
                        }
                    }
                        let anim_fresh = self.is_animating()
                            && self
                                .last_anim_step
                                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(6));
                        if zone != self.hover_zone {
                            self.hover_zone = zone;
                            self.dirty = true;
                        } else if !anim_fresh && !self.is_animating() {
                            // Avoid redundant sub-6ms repaints while spring loop is running.
                        }
                }
                BarEvent::MouseLeave(_mon) => {
                    if self.dragging.is_none() {
                        if self.cursor_still_inside_any_bar() {
                            // Ignore synthetic/out-of-order WM_MOUSELEAVE while the cursor is
                            // still over the pill (e.g. rapid sweep or SetWindowRgn update).
                            // Never call TrackMouseEvent(TME_LEAVE) here — if Win32 considers
                            // the cursor outside the HWND, TME_LEAVE immediately re-posts
                            // WM_MOUSELEAVE in a 100% CPU loop. WM_MOUSEMOVE and the bounded
                            // 120ms/250ms hover sanity guard handle subsequent tracking safely.
                            self.pointer_inside = true;
                            self.leave_deadline = None;
                            self.rearm_hover_expand_if_eligible(now);
                            continue;
                        }
                        self.leave_deadline = Some(now + LEAVE_DWELL);
                        self.hover_expand_at = None;
                    }
                    if self.hover_zone != HitZone::None {
                        self.hover_zone = HitZone::None;
                        self.dirty = true;
                    }
                }
                BarEvent::RightDown(mon, raw_px, raw_py) => {
                    let canvas_w = self
                        .bars
                        .iter()
                        .find(|b| b.monitor == mon)
                        .map_or(CANVAS_W_DIP, |b| b.canvas_w_dip);
                    let (px, py) = scale_to_base_dip_anchored(raw_px, raw_py, canvas_w, sc, self.bottom_anchored);
                    if let HitZone::ShelfOpen(idx) = self.hit_test(mon, px, py) {
                        if let Some(it) = self.shelf_items.get(idx) {
                            reveal_in_explorer(&it.path);
                        }
                    }
                }
                BarEvent::MouseDown(mon, raw_px, raw_py, ev_alt) => {
                    let canvas_w = self
                        .bars
                        .iter()
                        .find(|b| b.monitor == mon)
                        .map_or(CANVAS_W_DIP, |b| b.canvas_w_dip);
                    let (px, py) = scale_to_base_dip_anchored(raw_px, raw_py, canvas_w, sc, self.bottom_anchored);
                    self.hovered_monitor = Some(mon);
                    self.pointer_inside = true;
                    self.leave_deadline = None;
                    self.hover_expand_at = None;
                    let alt_held = ev_alt || unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) < 0 };
                    if alt_held {
                        if self.settings.position_locked {
                            self.push_notification("Island Locked", "Unlock position to drag");
                            continue;
                        }
                        // Alt+drag repositions the pill even after hover-expand or pin (issue #65).
                        if self.expanded || self.pinned || self.hotkey_open {
                            self.expanded = false;
                            self.pinned = false;
                            self.hotkey_open = false;
                            self.expanded_at = None;
                            self.dots_expanded = false;
                            self.vol_slider_open = false;
                            self.user_picked_page = false;
                            self.hover_expand_at = None;
                            self.sync_island_targets(false);
                            self.dirty = true;
                        }
                        let mut pt = POINT::default();
                        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                            if let Some(bar) = self.bars.iter().find(|b| b.monitor == mon) {
                                self.dragging = Some((
                                    mon,
                                    DragTarget::Reposition {
                                        start_cursor: (pt.x, pt.y),
                                        start_win_left: bar.win_left,
                                        start_win_top: bar.win_top,
                                        moved: false,
                                    },
                                ));
                                unsafe {
                                    SetCapture(bar.bar_hwnd);
                                }
                            }
                        }
                        continue;
                    }
                    let zone = self.hit_test(mon, px, py);
                    match zone {
                        HitZone::ExpandToggle => {
                            if !self.expanded {
                                if self.settings.position_locked {
                                    self.collapsed_by_click = false;
                                    self.open_expanded(now);
                                } else {
                                    let mut pt = POINT::default();
                                    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                                        if let Some(bar) = self.bars.iter().find(|b| b.monitor == mon) {
                                            self.dragging = Some((
                                                mon,
                                                DragTarget::Reposition {
                                                    start_cursor: (pt.x, pt.y),
                                                    start_win_left: bar.win_left,
                                                    start_win_top: bar.win_top,
                                                    moved: false,
                                                },
                                            ));
                                            unsafe {
                                                SetCapture(bar.bar_hwnd);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        HitZone::Collapse => {
                            self.expanded = false;
                            self.pinned = false;
                            self.hotkey_open = false;
                            self.expanded_at = None;
                            self.collapsed_by_click = true;
                            self.dots_expanded = false;
                            self.vol_slider_open = false;
                            self.user_picked_page = false;
                            self.hover_expand_at = None;
                            self.sync_island_targets(false);
                            self.dirty = true;
                        }
                        HitZone::LockToggle => {
                            self.settings.position_locked = !self.settings.position_locked;
                            self.save_settings_file();
                            self.actions.push_back(TopBarAction::SettingsChanged(
                                Box::new(self.settings.clone()),
                            ));
                            self.push_notification(
                                if self.settings.position_locked {
                                    "Island Locked"
                                } else {
                                    "Island Unlocked"
                                },
                                if self.settings.position_locked {
                                    "Drag disabled until unlocked"
                                } else {
                                    "Drag anywhere on the pill to move"
                                },
                            );
                            self.dirty = true;
                        }
                        HitZone::PinToggle => {
                            self.pinned = !self.pinned;
                            if self.pinned {
                                self.open_expanded(now);
                            }
                            self.dirty = true;
                        }
                        HitZone::CycleGlow => {
                            let idx = TOP_BAR_GLOW_THEMES
                                .iter()
                                .position(|&(id, _, _)| id == self.settings.glow_theme)
                                .unwrap_or(0);
                            let next = TOP_BAR_GLOW_THEMES[(idx + 1) % TOP_BAR_GLOW_THEMES.len()].0;
                            self.settings.glow_theme = next.into();
                            self.save_glow_theme();
                            self.dirty = true;
                        }
                        HitZone::PageSelect(pg) => {
                            self.dots_expanded = false;
                            self.dots_p.set_target(0.0);
                            self.switch_page(pg);
                        }
                        HitZone::ToastDismiss => {
                            self.toast = None;
                            self.dirty = true;
                        }
                        HitZone::QuickPlayPause => {
                            self.transient_mood = Some((MascotMood::Wink, now + Duration::from_millis(1400)));
                            self.actions.push_back(TopBarAction::TogglePlayback);
                        }
                        HitZone::QuickNext => {
                            self.transient_mood = Some((MascotMood::Wink, now + Duration::from_millis(1600)));
                            self.actions.push_back(TopBarAction::NextWallpaper);
                        }
                        HitZone::QuickLock => {
                            self.actions.push_back(TopBarAction::ActivateLockScreen)
                        }
                        HitZone::QuickShot => trigger_screenshot(),
                        HitZone::QuickStudio => self.actions.push_back(TopBarAction::OpenStudio),
                        HitZone::MediaPrev => {
                            self.media_worker.send_action(MediaAction::Prev);
                            self.media_worker.request_refresh();
                            self.dirty = true;
                        }
                        HitZone::MediaPlayPause => {
                            self.media_worker.send_action(MediaAction::PlayPause);
                            self.media_worker.request_refresh();
                            self.dirty = true;
                        }
                        HitZone::MediaNext => {
                            self.media_worker.send_action(MediaAction::Next);
                            self.media_worker.request_refresh();
                            self.dirty = true;
                        }
                        HitZone::MediaSeek(x0, x1) => {
                            let ratio = ((px - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
                            self.media_info.set_seek_ratio(ratio, None);
                            self.dragging = Some((mon, DragTarget::Seek(x0, x1)));
                            if let Some(bar) = self.bars.iter().find(|b| b.monitor == mon) {
                                unsafe {
                                    SetCapture(bar.bar_hwnd);
                                }
                            }
                            self.dirty = true;
                        }
                        HitZone::TimerPreset(mins) => self.start_focus_timer(mins),
                        HitZone::TimerTogglePause => {
                            if let Some(end) = self.timer_end.take() {
                                self.timer_paused_rem =
                                    (end > now).then(|| end.duration_since(now));
                            } else if let Some(rem) = self.timer_paused_rem.take() {
                                self.timer_end = Some(now + rem);
                            }
                            self.dirty = true;
                        }
                        HitZone::TimerReset => {
                            self.timer_end = None;
                            self.timer_paused_rem = None;
                            self.last_timer_sec = u64::MAX;
                            self.dirty = true;
                        }
                        HitZone::GoalToggle(idx) => {
                            if idx < 3 {
                                self.goals_done[idx] = !self.goals_done[idx];
                                self.save_hub_state();
                                self.dirty = true;
                            }
                        }
                        HitZone::ShelfOpen(idx) => {
                            if let Some(it) = self.shelf_items.get(idx) {
                                open_path_shell(&it.path);
                            }
                        }
                        HitZone::ShelfRemove(idx) => {
                            if idx < self.shelf_items.len() {
                                self.shelf_items.remove(idx);
                                self.save_shelf();
                                self.dirty = true;
                            }
                        }
                        HitZone::ShelfClearAll => {
                            self.shelf_items.clear();
                            self.save_shelf();
                            self.dirty = true;
                        }
                        HitZone::VolumeIcon => {
                            if let Some(m) = self.vol_watcher.toggle_mute(now) {
                                self.volume_muted = m;
                                if !self.expanded {
                                    self.trigger_osd(OsdKind::Volume, self.volume_pct, m, now);
                                } else {
                                    self.dirty = true;
                                }
                            }
                        }
                        HitZone::BrightnessSlider(x0, x1) => {
                            let pct = slider_pct_from_x(px, x0, x1, 0);
                            self.brightness_pct = pct;
                            self.brightness_initialized = true;
                            self.brightness_fill_p.snap(f32::from(pct));
                            self.last_local_brightness_set = Some(now);
                            self.brightness.set_pct_for_monitor(
                                Some(mon),
                                self.settings.all_monitors,
                                pct,
                            );
                            self.dragging = Some((mon, DragTarget::Brightness(x0, x1)));
                            if let Some(bar) = self.bars.iter().find(|b| b.monitor == mon) {
                                unsafe {
                                    SetCapture(bar.bar_hwnd);
                                }
                            }
                            self.dirty = true;
                        }
                        HitZone::VolumeSlider(x0, x1) => {
                            let pct = slider_pct_from_x(px, x0, x1, 0);
                            self.volume_pct = pct;
                            self.volume_muted = pct == 0;
                            self.vol_fill_p.snap(f32::from(pct));
                            let _ = self.vol_watcher.set_pct(now, pct);
                            self.dragging = Some((mon, DragTarget::Volume(x0, x1)));
                            if let Some(bar) = self.bars.iter().find(|b| b.monitor == mon) {
                                unsafe {
                                    SetCapture(bar.bar_hwnd);
                                }
                            }
                            self.dirty = true;
                        }
                        HitZone::None => {
                            if !self.expanded {
                                if self.settings.position_locked {
                                    self.open_expanded(now);
                                } else {
                                    let mut pt = POINT::default();
                                    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                                        if let Some(bar) = self.bars.iter().find(|b| b.monitor == mon) {
                                            self.dragging = Some((
                                                mon,
                                                DragTarget::Reposition {
                                                    start_cursor: (pt.x, pt.y),
                                                    start_win_left: bar.win_left,
                                                    start_win_top: bar.win_top,
                                                    moved: false,
                                                },
                                            ));
                                            unsafe {
                                                SetCapture(bar.bar_hwnd);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                BarEvent::MouseUp(mon, raw_px, _raw_py) => {
                    let canvas_w = self
                        .bars
                        .iter()
                        .find(|b| b.monitor == mon)
                        .map_or(CANVAS_W_DIP, |b| b.canvas_w_dip);
                    let (px, _) = scale_to_base_dip_anchored(raw_px, 0.0, canvas_w, sc, self.bottom_anchored);
                    self.finish_active_drag(now, Some(px));
                }
                BarEvent::MouseWheel(mon, delta, shift) => {
                    let step_sign = if delta > 0 { 1i32 } else { -1i32 };
                    if shift {
                        let next = (i32::from(self.brightness_pct) + step_sign * 5)
                            .clamp(0, 100) as u8;
                        self.brightness_pct = next;
                        self.brightness_initialized = true;
                        self.brightness_fill_p.set_target(f32::from(next));
                        self.last_local_brightness_set = Some(now);
                        self.brightness.set_pct_for_monitor(
                            Some(mon),
                            self.settings.all_monitors,
                            next,
                        );
                        if !self.expanded {
                            self.trigger_osd(OsdKind::Brightness, next, false, now);
                        } else {
                            if self.last_anim_step.is_none() {
                                self.last_anim_step = Some(now);
                            }
                            self.dirty = true;
                        }
                    } else {
                        let next = (i32::from(self.volume_pct) + step_sign * 4).clamp(0, 100) as u8;
                        self.volume_pct = next;
                        self.volume_muted = next == 0;
                        self.vol_fill_p.set_target(f32::from(next));
                        let _ = self.vol_watcher.set_pct(now, next);
                        if !self.expanded {
                            self.trigger_osd(OsdKind::Volume, next, self.volume_muted, now);
                        } else {
                            if self.last_anim_step.is_none() {
                                self.last_anim_step = Some(now);
                            }
                            self.dirty = true;
                        }
                    }
                }
                BarEvent::FilesDropped(_mon, paths_in) => {
                    self.add_shelf_paths(&paths_in);
                }
                BarEvent::CaptureLost => {
                    // `WS_EX_NOACTIVATE` windows drop Win32 capture immediately once the pointer
                    // leaves their pill/track hit region; keep active drags alive while LMB is down.
                    let lmb_down = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0 };
                    let keep_drag = self
                        .dragging
                        .is_some_and(|(_, d)| should_preserve_drag_on_capture_lost(d, lmb_down));
                    if !keep_drag && self.dragging.take().is_some() {
                        self.dirty = true;
                    }
                }
            }
        }
    }

    fn finish_active_drag(&mut self, now: Instant, last_px_dip: Option<f32>) {
        let Some((dmon, drag)) = self.dragging.take() else {
            return;
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        let sc = f32::from(normalize_top_bar_scale(self.settings.scale_pct)) / 100.0;
        match drag {
            DragTarget::Seek(x0, x1) => {
                if let Some(px) = last_px_dip {
                    let ratio = ((px - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
                    self.media_info
                        .set_seek_ratio(ratio, self.media_info.playing.then_some(now));
                    self.media_seek_hold_until = Some(now + Duration::from_millis(900));
                    self.media_worker.send_action(MediaAction::Seek(ratio));
                }
            }
            DragTarget::Brightness(_, _) => {
                // Flush final brightness value in case rapid drag events were DDC/CI-throttled.
                self.last_local_brightness_set = Some(now);
                self.last_brightness_hw_set = Some(now);
                self.brightness.set_pct_for_monitor(
                    Some(dmon),
                    self.settings.all_monitors,
                    self.brightness_pct,
                );
            }
            DragTarget::Reposition { moved: false, .. } => {
                if !self.expanded {
                    self.collapsed_by_click = false;
                    self.open_expanded(now);
                }
            }
            DragTarget::Reposition { moved: true, .. } => {
                if let Some(bar) = self.bars.iter().find(|b| b.monitor == dmon) {
                    let scale = bar.dpi as f32 / 96.0;
                    let pill_offset_y_px = (self.spring_y.val * sc * scale).round() as i32;
                    let (x_pct, y_pct) = compute_reposition_custom_pct(
                        (bar.mon_left, bar.mon_top, bar.mon_right, bar.mon_bottom),
                        bar.work_bottom,
                        (bar.win_left, bar.win_top),
                        scale,
                        sc,
                        bar.canvas_w_dip,
                        EXP_W,
                        pill_offset_y_px,
                    );
                    self.settings.position = "custom".into();
                    self.settings.custom_x_pct = x_pct;
                    self.settings.custom_y_pct = y_pct;
                    self.repositioned_for_app = false;
                    self.save_settings_file();
                    self.reposition_bars();
                    self.actions.push_back(TopBarAction::SettingsChanged(
                        Box::new(self.settings.clone()),
                    ));
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn service_active_drag(&mut self, now: Instant) {
        let Some((dmon, drag)) = self.dragging else {
            return;
        };
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return;
        }
        let lmb_down = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0 };
        let sc = f32::from(normalize_top_bar_scale(self.settings.scale_pct)) / 100.0;
        let bar_meta = self.bars.iter().find(|b| b.monitor == dmon).map(|b| {
            (
                b.bar_hwnd,
                b.dpi,
                b.canvas_w_dip,
                b.win_left,
                b.win_top,
                (b.mon_left, b.mon_top, b.mon_right, b.mon_bottom),
                b.work_bottom,
            )
        });
        let Some((hwnd, dpi, canvas_w, win_left, win_top, mon_rect, work_bottom)) = bar_meta else {
            self.finish_active_drag(now, None);
            return;
        };
        let scale = dpi as f32 / 96.0;
        let raw_px = (pt.x - win_left) as f32 / scale.max(0.5);
        let raw_py = (pt.y - win_top) as f32 / scale.max(0.5);
        let (px, _) = scale_to_base_dip_anchored(raw_px, raw_py, canvas_w, sc, self.bottom_anchored);

        match drag {
            DragTarget::Brightness(x0, x1) => {
                let pct = slider_pct_from_x(px, x0, x1, 0);
                if pct != self.brightness_pct {
                    self.brightness_pct = pct;
                    self.brightness_initialized = true;
                    self.brightness_fill_p.snap(f32::from(pct));
                    self.last_local_brightness_set = Some(now);
                    if self.last_brightness_hw_set.is_none_or(|t| {
                        now.saturating_duration_since(t) >= Duration::from_millis(35)
                    }) {
                        self.last_brightness_hw_set = Some(now);
                        self.brightness
                            .set_pct_for_monitor(Some(dmon), self.settings.all_monitors, pct);
                    }
                    self.dirty = true;
                }
            }
            DragTarget::Volume(x0, x1) => {
                let pct = slider_pct_from_x(px, x0, x1, 0);
                if pct != self.volume_pct {
                    self.volume_pct = pct;
                    self.volume_muted = pct == 0;
                    self.vol_fill_p.snap(f32::from(pct));
                    let _ = self.vol_watcher.set_pct(now, pct);
                    self.dirty = true;
                }
            }
            DragTarget::Seek(x0, x1) => {
                let ratio = ((px - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
                self.media_info.set_seek_ratio(ratio, None);
                self.dirty = true;
            }
            DragTarget::Reposition {
                start_cursor,
                start_win_left,
                start_win_top,
                moved,
            } => {
                let dx = pt.x - start_cursor.0;
                let dy = pt.y - start_cursor.1;
                let next_moved = moved || dx.abs() >= 6 || dy.abs() >= 6;
                let pw = (canvas_w * scale).round() as i32;
                let pill_offset_y_px = (self.spring_y.val * sc * scale).round() as i32;
                let pill_h_px = (34.0 * sc * scale).round() as i32;
                let (nx, ny) = compute_reposition_drag_window_pos(
                    mon_rect,
                    work_bottom,
                    (start_win_left, start_win_top),
                    (dx, dy),
                    pw,
                    pill_offset_y_px,
                    pill_h_px,
                );
                if nx != win_left || ny != win_top {
                    if let Some(bar) = self.bars.iter_mut().find(|b| b.monitor == dmon) {
                        bar.win_left = nx;
                        bar.win_top = ny;
                    }
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            Some(HWND_TOPMOST),
                            nx,
                            ny,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOSIZE,
                        );
                    }
                }
                self.dragging = Some((
                    dmon,
                    DragTarget::Reposition {
                        start_cursor,
                        start_win_left,
                        start_win_top,
                        moved: next_moved,
                    },
                ));
            }
        }
        if !lmb_down {
            self.finish_active_drag(now, Some(px));
        }
    }

    fn hit_test(&self, mon: isize, px: f32, py: f32) -> HitZone {
        for &(m, rect, zone) in self.hit_zones.iter().rev() {
            if m == mon && rect.contains(px, py) {
                return zone;
            }
        }
        HitZone::None
    }

    fn ensure_classes(&mut self) {
        if self.class_registered {
            return;
        }
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .map(Into::into)
            .unwrap_or_default();
        let bar_cls = to_wide(TOP_BAR_CLASS);
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(top_bar_wnd_proc),
                hInstance: hinst,
                lpszClassName: PCWSTR(bar_cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        }
        self.class_registered = true;
    }

    fn destroy_windows(&mut self) {
        for mut bar in self.bars.drain(..) {
            bar.comp = None;
            bar.dib = None;
            unsafe {
                if !bar.bar_hwnd.0.is_null() {
                    let _ = DestroyWindow(bar.bar_hwnd);
                }
            }
        }
    }

    fn rebuild_windows(&mut self) {
        self.destroy_windows();
        self.ensure_classes();
        let wants_backdrop = matches!(self.settings.surface.as_str(), "glass" | "adaptive" | "clear");
        if wants_backdrop {
            if self.comp_rt.is_none() {
                self.comp_gen_seq = self.comp_gen_seq.wrapping_add(1).max(1);
                self.comp_rt = TopBarCompRuntime::new(self.comp_gen_seq);
                self.cached_art_bmp = None;
                self.cached_shelf_bmps.clear();
            }
        } else {
            self.comp_rt = None;
            self.cached_art_bmp = None;
            self.cached_shelf_bmps.clear();
        }
        let use_comp = wants_backdrop && self.comp_rt.is_some();
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .map(Into::into)
            .unwrap_or_default();
        let monitors = enum_monitors(self.settings.all_monitors);
        let bar_cls = to_wide(TOP_BAR_CLASS);
        let pos_spec = self.effective_pos_spec().to_string();
        let sc = f32::from(normalize_top_bar_scale(self.settings.scale_pct)) / 100.0;
        let mut any_bot = false;
        for (mon, rect, work_rect, _is_primary) in monitors {
            let ex = if use_comp {
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
            } else {
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE
            };
            let bar_hwnd = unsafe {
                CreateWindowExW(
                    ex,
                    PCWSTR(bar_cls.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP,
                    rect.left,
                    rect.top,
                    1,
                    1,
                    None,
                    None,
                    Some(hinst),
                    None,
                )
            }
            .unwrap_or_default();
            if bar_hwnd.0.is_null() {
                continue;
            }
            unsafe {
                SetWindowLongPtrW(bar_hwnd, GWLP_USERDATA, mon);
                DragAcceptFiles(bar_hwnd, true);
            }
            let dpi = dpi_for_window(bar_hwnd).max(96);
            let scale = dpi as f32 / 96.0;
            let (wl, wt, bot) = compute_anchor_window_rect(
                (rect.left, rect.top, rect.right, rect.bottom),
                (work_rect.left, work_rect.top, work_rect.right, work_rect.bottom),
                &pos_spec,
                self.settings.custom_x_pct,
                self.settings.custom_y_pct,
                scale,
                sc,
                CANVAS_W_DIP,
                CANVAS_H_DIP,
                EXP_W,
                EXP_H,
            );
            let (canvas_w_dip, canvas_h_dip, win_left, win_top, bot_anch) =
                (CANVAS_W_DIP, CANVAS_H_DIP, wl, wt, bot);
            any_bot = bot_anch;
            let px_w = (canvas_w_dip * scale).round().max(1.0) as i32;
            let px_h = (canvas_h_dip * scale).round().max(1.0) as i32;
            let comp = if use_comp {
                enable_host_backdrop_for_hwnd(bar_hwnd);
                self.comp_rt
                    .as_ref()
                    .and_then(|rt| CompBarVisuals::new(rt, bar_hwnd, px_w, px_h))
            } else {
                None
            };
            let (final_hwnd, final_comp) = if use_comp && comp.is_none() {
                // Composition failed for this HWND; recreate as classic WS_EX_LAYERED fallback.
                unsafe {
                    let _ = DestroyWindow(bar_hwnd);
                }
                let fb = unsafe {
                    CreateWindowExW(
                        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                        PCWSTR(bar_cls.as_ptr()),
                        PCWSTR::null(),
                        WS_POPUP,
                        rect.left,
                        rect.top,
                        1,
                        1,
                        None,
                        None,
                        Some(hinst),
                        None,
                    )
                }
                .unwrap_or_default();
                if fb.0.is_null() {
                    continue;
                }
                unsafe {
                    SetWindowLongPtrW(fb, GWLP_USERDATA, mon);
                    DragAcceptFiles(fb, true);
                }
                (fb, None)
            } else {
                (bar_hwnd, comp)
            };
            let dib = if final_comp.is_none() {
                WidgetDib::new(px_w, px_h)
            } else {
                None
            };
            let mut bm = BarMonitor {
                monitor: mon,
                mon_left: rect.left,
                mon_top: rect.top,
                mon_right: rect.right,
                mon_bottom: rect.bottom,
                work_bottom: work_rect.bottom,
                bar_hwnd: final_hwnd,
                dpi,
                canvas_w_dip,
                win_left,
                win_top,
                shown: false,
                hidden_for_fs: false,
                has_painted: false,
                last_dirty_px: RECT {
                    left: 0,
                    top: 0,
                    right: px_w,
                    bottom: px_h,
                },
                last_rgn_px: RECT::default(),
                dib,
                comp: final_comp,
            };
            unsafe {
                let _ = SetWindowPos(
                    final_hwnd,
                    Some(HWND_TOPMOST),
                    win_left,
                    win_top,
                    px_w,
                    px_h,
                    SWP_NOACTIVATE,
                );
                let _ = ShowWindow(final_hwnd, SW_SHOWNOACTIVATE);
                bm.shown = true;
            }
            self.bars.push(bm);
        }
        self.active_position = pos_spec;
        self.bottom_anchored = any_bot;
    }

    fn render_all(&mut self) {
        self.dirty = false;
        let all_comp = !self.bars.is_empty() && self.bars.iter().all(|b| b.comp.is_some());
        let (sw_bundle, dwrite, comp_fac_opt, comp_gen) = if all_comp {
            let Some(dw) = d2d_shared::dwrite_factory() else {
                return;
            };
            let cf = self.comp_rt.as_ref().map(|rt| rt.d2d_factory.clone());
            let cg = self.comp_rt.as_ref().map_or(0, |rt| rt.generation);
            if cg != self.cached_d2d_gen {
                self.cached_d2d_gen = cg;
                self.fmt_cache.clear();
                self.cached_notch_fill = None;
                self.cached_notch_rim = None;
                self.cached_round_stroke = None;
            }
            (None, dw, cf, cg)
        } else {
            let Some((factory, dw, sw_rt, sw_brush, gen)) = d2d_shared::acquire() else {
                return;
            };
            if gen != self.cached_d2d_gen {
                self.cached_d2d_gen = gen;
                self.fmt_cache.clear();
                self.cached_notch_fill = None;
                self.cached_notch_rim = None;
                self.cached_round_stroke = unsafe {
                    factory
                        .CreateStrokeStyle(
                            &D2D1_STROKE_STYLE_PROPERTIES {
                                lineJoin: D2D1_LINE_JOIN_ROUND,
                                startCap: D2D1_CAP_STYLE_ROUND,
                                endCap: D2D1_CAP_STYLE_ROUND,
                                ..Default::default()
                            },
                            None,
                        )
                        .ok()
                };
            }
            let cf = self.comp_rt.as_ref().map(|rt| rt.d2d_factory.clone());
            let cg = self.comp_rt.as_ref().map_or(0, |rt| rt.generation);
            (Some((factory, sw_rt, sw_brush, gen)), dw, cf, cg)
        };
        let (hour, minute, _sec) = local_hour_minute();
        let clock_text = format_top_bar_clock(hour, minute, self.settings.clock_24h);
        let (_, date_label) = greeting_and_date(hour);
        let timer_rem = self.current_timer_remaining();
        let timer_running = self.timer_end.is_some();
        let is_notch = self.is_notch_mode();
        let is_split = self.settings.mode == "split";
        let split_gap = if is_split {
            self.spring_split_gap.val.max(0.0)
        } else {
            0.0
        };
        let live_media = self.media_info.with_live_timeline(Instant::now());
        let glow_rgb = resolve_glow_rgb(&self.settings, &live_media, self.adaptive_tint_rgb);
        let light_mode = matches!(self.settings.surface.as_str(), "adaptive" | "clear" | "glass")
            && (self.wallpaper_is_light || self.backdrop_is_light);
        let blinking = self.blink_until.is_some();
        let sc = f32::from(normalize_top_bar_scale(self.settings.scale_pct)) / 100.0;
        let is_cat_form = !is_notch
            && !is_split
            && self.settings.mascot == "cat"
            && self.spring_expand.val < 0.15
            && !matches!(self.last_island_state, IslandState::Osd | IslandState::Toast | IslandState::Expanded);
        let rect_x = (CANVAS_W_DIP - self.spring_w.val) * 0.5;
        let base_y = if is_cat_form && !self.bottom_anchored {
            self.spring_y.val.max(8.5)
        } else {
            self.spring_y.val
        };
        let island_rect = Frect::new(rect_x, base_y, self.spring_w.val, self.spring_h.val);
        let cat_ear_top_dip = if is_cat_form { 8.0 } else { 0.0 };
        let ear = if is_notch { CONCAVE_EAR_DIP } else { 0.0 };
        if let Some((ref factory, _, _, _)) = sw_bundle {
            if is_notch || (is_split && split_gap > 0.8) {
                let geom_key = [
                    (island_rect.x * 10.0) as i32,
                    (island_rect.y * 10.0) as i32,
                    (island_rect.w * 10.0) as i32,
                    (island_rect.h * 10.0) as i32,
                    (self.spring_r.val * 10.0) as i32,
                    if is_split {
                        -(split_gap * 10.0) as i32 - 1
                    } else {
                        (ear * 10.0) as i32
                    },
                ];
                let needs_rebuild = self
                    .cached_notch_fill
                    .as_ref()
                    .is_none_or(|(k, _)| *k != geom_key);
                if needs_rebuild {
                    if is_split {
                        self.cached_notch_fill = unsafe {
                            build_split_pills_path(factory, island_rect, self.spring_r.val, split_gap)
                        }
                        .map(|g| (geom_key, g));
                        self.cached_notch_rim = None;
                    } else {
                        self.cached_notch_fill = unsafe {
                            build_concave_notch_fill_path(factory, island_rect, self.spring_r.val, ear)
                        }
                        .map(|g| (geom_key, g));
                        self.cached_notch_rim = unsafe {
                            build_concave_notch_rim_path(factory, island_rect, self.spring_r.val, ear)
                        }
                        .map(|g| (geom_key, g));
                    }
                }
            }
        }
        let cached_fill_geo = if (is_notch || (is_split && split_gap > 0.8)) && sw_bundle.is_some() {
            self.cached_notch_fill.as_ref().map(|(_, g)| g)
        } else {
            None
        };
        let cached_rim_geo = if is_notch && sw_bundle.is_some() {
            self.cached_notch_rim.as_ref().map(|(_, g)| g)
        } else {
            None
        };
        let round_stroke = self.cached_round_stroke.as_ref();
        let auto_hidden = self.effectively_hidden()
            || (self.settings.mode == "auto-reveal" && self.spring_alpha.val < 0.08);
        let wants_backdrop = matches!(self.settings.surface.as_str(), "glass" | "adaptive" | "clear");

        let mut new_hits: Vec<(isize, Frect, HitZone)> = Vec::new();
        let mut new_shapes: Vec<(isize, HitShape)> = Vec::new();
        let mut device_lost_luid: Option<u64> = None;
        let comp_factory = comp_fac_opt;
        let (exp_w, exp_h, _, exp_y) = island_target_geom_for_pos_clock(
            &self.settings.mode,
            IslandState::Expanded,
            f32::from(self.settings.height_px),
            self.settings.minimal_notch,
            self.bottom_anchored,
            self.settings.clock_24h,
        );
        let exp_rect = Frect::new((CANVAS_W_DIP - exp_w) * 0.5, exp_y, exp_w, exp_h);
        let is_anim = self.is_busy_animating();

        for bar in &mut self.bars {
            let scale = bar.dpi as f32 / 96.0;
            if bar.hidden_for_fs {
                if bar.shown && !bar.bar_hwnd.0.is_null() {
                    unsafe {
                        let _ = ShowWindow(bar.bar_hwnd, SW_HIDE);
                    }
                    bar.shown = false;
                }
                continue;
            }
            if bar.comp.is_none() && bar.dib.is_none() {
                let px_w = (bar.canvas_w_dip * scale).round().max(1.0) as i32;
                let px_h = (CANVAS_H_DIP * scale).round().max(1.0) as i32;
                bar.dib = WidgetDib::new(px_w, px_h);
                bar.has_painted = false;
            }
            let (px_w, px_h) = if let Some(ref dib) = bar.dib {
                (dib.width, dib.height)
            } else if bar.comp.is_some() {
                (
                    (bar.canvas_w_dip * scale).round().max(1.0) as i32,
                    (CANVAS_H_DIP * scale).round().max(1.0) as i32,
                )
            } else {
                continue;
            };
            if !bar.shown {
                unsafe {
                    let _ = ShowWindow(bar.bar_hwnd, SW_SHOWNOACTIVATE);
                }
                bar.shown = true;
                bar.last_dirty_px = RECT {
                    left: 0,
                    top: 0,
                    right: px_w,
                    bottom: px_h,
                };
            }
            let full_px = RECT {
                left: 0,
                top: 0,
                right: px_w,
                bottom: px_h,
            };
            let mut cur_dirty_px = if !bar.has_painted {
                full_px
            } else {
                compute_notch_dirty_rect_px(
                    island_rect,
                    sc,
                    ear,
                    cat_ear_top_dip,
                    self.bottom_anchored,
                    self.spring_expand.val < 0.05
                        && !matches!(
                            self.last_island_state,
                            IslandState::Expanded | IslandState::Toast
                        ),
                    scale,
                    px_w,
                    px_h,
                )
            };
            if self.settings.mode == "auto-reveal" {
                let sx0 = (CANVAS_W_DIP - AUTO_REVEAL_STRIP_W_DIP) * 0.5 - 4.0;
                let sx1 = sx0 + AUTO_REVEAL_STRIP_W_DIP + 8.0;
                let strip_l = (sx0 * scale).floor().clamp(0.0, px_w as f32) as i32;
                let strip_r = (sx1 * scale).ceil().clamp(1.0, px_w as f32) as i32;
                cur_dirty_px.left = cur_dirty_px.left.min(strip_l);
                cur_dirty_px.right = cur_dirty_px.right.max(strip_r);
                if self.bottom_anchored {
                    let strip_t = ((CANVAS_H_DIP - AUTO_REVEAL_STRIP_H_DIP - 4.0) * scale)
                        .floor()
                        .clamp(0.0, px_h as f32) as i32;
                    cur_dirty_px.top = cur_dirty_px.top.min(strip_t);
                    cur_dirty_px.bottom = px_h;
                } else {
                    let strip_b = ((AUTO_REVEAL_STRIP_H_DIP + 4.0) * scale)
                        .ceil()
                        .clamp(1.0, px_h as f32) as i32;
                    cur_dirty_px.top = 0;
                    cur_dirty_px.bottom = cur_dirty_px.bottom.max(strip_b);
                }
            }
            let union_px = RECT {
                left: cur_dirty_px.left.min(bar.last_dirty_px.left).clamp(0, px_w),
                top: cur_dirty_px.top.min(bar.last_dirty_px.top).clamp(0, px_h),
                right: cur_dirty_px
                    .right
                    .max(bar.last_dirty_px.right)
                    .clamp(1, px_w),
                bottom: cur_dirty_px
                    .bottom
                    .max(bar.last_dirty_px.bottom)
                    .clamp(1, px_h),
            };
            let has_live_backdrop = bar.comp.is_some() && wants_backdrop;

            let bar_hits = if let Some(ref mut comp) = bar.comp {
                // Clamp the WS_EX_NOREDIRECTIONBITMAP HWND window region strictly to the live
                // shape (never expanding to EXP_H on idle/media gaze animations) so cross-process
                // clicks in browsers/apps pass straight through outside the pill.
                let (rgn_px, rgn_diam) = compute_comp_rgn_px(
                    &self.settings.mode,
                    self.last_island_state,
                    self.spring_expand.val,
                    island_rect,
                    exp_rect,
                    bar.canvas_w_dip,
                    sc,
                    ear,
                    cat_ear_top_dip,
                    scale,
                    px_w,
                    px_h,
                    self.bottom_anchored,
                );
                if rgn_px != bar.last_rgn_px {
                    unsafe {
                        let hrgn = CreateRoundRectRgn(
                            rgn_px.left,
                            rgn_px.top,
                            rgn_px.right + 1,
                            rgn_px.bottom + 1,
                            rgn_diam,
                            rgn_diam,
                        );
                        if !hrgn.is_invalid() {
                            if SetWindowRgn(bar.bar_hwnd, Some(hrgn), false) == 0 {
                                let _ = DeleteObject(hrgn.into());
                            } else {
                                bar.last_rgn_px = rgn_px;
                            }
                        }
                    }
                }
                // Update Layer 0 geometric clip + opacity for live GPU frosted-glass backdrop.
                let bd_op = if wants_backdrop {
                    self.spring_alpha.val.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let bd_q = (bd_op * 1000.0).round() as i32;
                if bd_q != comp.last_bd_opacity_q {
                    let _ = comp.backdrop_visual.SetOpacity(bd_op);
                    comp.last_bd_opacity_q = bd_q;
                }
                if wants_backdrop {
                    let clip_key = [
                        (island_rect.x * 10.0) as i32,
                        (island_rect.y * 10.0) as i32,
                        (island_rect.w * 10.0) as i32,
                        (island_rect.h * 10.0) as i32,
                        (self.spring_r.val * 10.0) as i32,
                        (sc * 100.0) as i32,
                        if is_cat_form {
                            9000 + (self.spring_ear_perk.val * 10.0) as i32
                                + ((self.gaze_x * 10.0).round() as i32 * 64)
                        } else if is_notch {
                            1
                        } else if is_split {
                            2 + (split_gap * 10.0) as i32
                        } else {
                            0
                        },
                    ];
                    if clip_key != comp.last_clip_key {
                        if let Some(ref cfac) = comp_factory {
                            let cx_px = CANVAS_W_DIP * 0.5 * scale;
                            let pivot_y_px = if self.bottom_anchored {
                                CANVAS_H_DIP * scale
                            } else {
                                0.0
                            };
                            let px_xform = Matrix3x2 {
                                M11: scale * sc,
                                M12: 0.0,
                                M21: 0.0,
                                M22: scale * sc,
                                M31: cx_px * (1.0 - sc),
                                M32: pivot_y_px * (1.0 - sc),
                            };
                            unsafe {
                                let base_geo: Option<ID2D1Geometry> = if is_cat_form {
                                    build_cat_island_fill_path(
                                        cfac,
                                        island_rect,
                                        self.spring_r.val,
                                        self.spring_ear_perk.val,
                                        (self.gaze_x / CURSOR_GAZE_RANGE_X).clamp(-1.0, 1.0) * 0.9,
                                    )
                                    .map(Into::into)
                                } else if is_notch {
                                    build_concave_notch_fill_path(
                                        cfac,
                                        island_rect,
                                        self.spring_r.val,
                                        ear,
                                    )
                                    .map(Into::into)
                                } else if is_split && split_gap > 0.8 {
                                    build_split_pills_path(
                                        cfac,
                                        island_rect,
                                        self.spring_r.val,
                                        split_gap,
                                    )
                                    .map(Into::into)
                                } else {
                                    let rr = D2D1_ROUNDED_RECT {
                                        rect: island_rect.d2d(),
                                        radiusX: self.spring_r.val,
                                        radiusY: self.spring_r.val,
                                    };
                                    cfac.CreateRoundedRectangleGeometry(&rr)
                                        .ok()
                                        .map(Into::into)
                                };
                                if let Some(bg) = base_geo {
                                    if let Ok(tgeo) = cfac.CreateTransformedGeometry(&bg, &px_xform) {
                                        let src = create_d2d_geometry_source(tgeo.into());
                                        if let Ok(cpath) = CompositionPath::Create(&src) {
                                            let _ = comp.clip_geo.SetPath(&cpath);
                                            comp.last_clip_key = clip_key;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // Hold the dedicated UI-device context guard and redraw full surface (`None`)
                // so partial atlas dirty rects can never leave stale white/green VRAM tiles.
                let ui_alive = self
                    .comp_rt
                    .as_ref()
                    .is_some_and(|rt| rt.shared_gpu.is_alive());
                if !ui_alive {
                    if let Some(ref rt) = self.comp_rt {
                        device_lost_luid = Some(rt.shared_gpu.adapter_luid);
                    }
                    Vec::new()
                } else {
                    let _ctx_guard = self
                        .comp_rt
                        .as_ref()
                        .map(|rt| rt.shared_gpu.lock_context());
                    let mut offset = POINT::default();
                    let dc_res: windows::core::Result<ID2D1DeviceContext> = unsafe {
                        comp.surface_interop.BeginDraw(None, &mut offset)
                    };
                    if let Ok(dc) = dc_res {
                        let rt_base: ID2D1RenderTarget = match dc.cast() {
                            Ok(r) => r,
                            Err(_) => {
                                unsafe { let _ = comp.surface_interop.EndDraw(); }
                                continue;
                            }
                        };
                        let Ok(gpu_brush) = (unsafe {
                            dc.CreateSolidColorBrush(&mono(255, 1.0), None)
                        }) else {
                            unsafe { let _ = comp.surface_interop.EndDraw(); }
                            continue;
                        };
                        let Some(gpu_fac) = comp_factory
                            .as_ref()
                            .and_then(|f| f.cast::<ID2D1Factory>().ok())
                            .or_else(|| sw_bundle.as_ref().map(|(f, _, _, _)| f.clone()))
                        else {
                            unsafe { let _ = comp.surface_interop.EndDraw(); }
                            continue;
                        };
                        let off_x = offset.x as f32;
                        let off_y = offset.y as f32;
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                        }
                        let ctx = NotchDrawCtx {
                            rect: island_rect,
                            radius: self.spring_r.val,
                            scale_factor: sc,
                            alpha_scale: self.spring_alpha.val.clamp(0.0, 1.0),
                            expand_p: self.spring_expand.val.clamp(0.0, 1.2),
                            vol_slider_p: self.vol_slider_p.val.clamp(0.0, 1.0),
                            osd_p: self.osd_p.val.clamp(0.0, 1.0),
                            osd_fill_p: self.osd_fill_p.val.clamp(0.0, 100.0),
                            vol_fill_p: self.vol_fill_p.val.clamp(0.0, 100.0),
                            dots_p: self.dots_p.val.clamp(0.0, 1.0),
                            hover_lift: self.hover_lift.val.clamp(0.0, 1.0),
                            page_slide: self.page_slide.val,
                            state: self.last_island_state,
                            compact_state: self.last_compact_state,
                            is_notch,
                            bottom_anchored: self.bottom_anchored,
                            has_live_backdrop,
                            light_mode,
                            glow_rgb,
                            settings: &self.settings,
                            media: &live_media,
                            toast: self.toast.as_ref(),
                            osd: self.osd.as_ref().or(self.last_osd.as_ref()),
                            page: self.page,
                            timer_rem,
                            timer_total_secs: self.timer_total_secs,
                            timer_running,
                            pinned: self.pinned,
                            date_label: &date_label,
                            clock_text: &clock_text,
                            battery_pct: self.battery_pct,
                            brightness_pct: self.brightness_pct,
                            brightness_fill_p: self.brightness_fill_p.val.clamp(0.0, 100.0),
                            volume_pct: self.volume_pct,
                            volume_muted: self.volume_muted,
                            wallpaper_playing: self.wallpaper_playing,
                            eq_time_sec: self.eq_time_sec,
                            eq_bars: self.beat_env.bars(),
                            beat_energy: self.beat_env.beat_energy(),
                            squiggle_beat_scale: self.beat_env.squiggle_scale(),
                            squiggle_amp: self.squiggle_amp.val,
                            gaze_x: self.gaze_x,
                            gaze_y: self.gaze_y,
                            ear_perk: self.spring_ear_perk.val,
                            eye_open: self.spring_eye_open.val.clamp(0.2, 1.35),
                            blinking,
                            happy_smile: self.pointer_inside,
                            mood: self.current_mood,
                            split_gap,
                            sessions_done: self.sessions_done,
                            goals_done: self.goals_done,
                            shelf_items: &self.shelf_items,
                            telemetry: &self.telemetry,
                            cpu_history: &self.cpu_history,
                            hover_zone: self.hover_zone,
                        };
                        let hits = paint_living_notch_rt(
                            &gpu_fac,
                            &dwrite,
                            &rt_base,
                            &gpu_brush,
                            &mut self.fmt_cache,
                            &mut self.cached_art_bmp,
                            &mut self.cached_shelf_bmps,
                            comp_gen,
                            scale,
                            (off_x, off_y),
                            &ctx,
                            None,
                            None,
                            None,
                            None,
                            false,
                        );
                        let end_res = unsafe { comp.surface_interop.EndDraw() };
                        if end_res.is_err() {
                            if let Some(ref rt) = self.comp_rt {
                                device_lost_luid = Some(rt.shared_gpu.adapter_luid);
                            }
                        }
                        bar.has_painted = true;
                        bar.last_dirty_px = full_px;
                        hits
                    } else {
                        if let Some(ref rt) = self.comp_rt {
                            device_lost_luid = Some(rt.shared_gpu.adapter_luid);
                        }
                        Vec::new()
                    }
                }
            } else {
                let Some((ref factory, ref sw_rt, ref sw_brush, gen)) = sw_bundle else { continue };
                let Some(ref dib) = bar.dib else { continue };
                let bind_rect = if bar.has_painted
                    && union_px.right > union_px.left
                    && union_px.bottom > union_px.top
                {
                    union_px
                } else {
                    full_px
                };
                if !d2d_shared::prepare_dc_target(sw_rt, dib.dc, &bind_rect, scale) {
                    continue;
                }
                let rt_base: ID2D1RenderTarget = match sw_rt.cast() {
                    Ok(r) => r,
                    Err(_) => continue,
                };
                let ctx = NotchDrawCtx {
                    rect: island_rect,
                    radius: self.spring_r.val,
                    scale_factor: sc,
                    alpha_scale: self.spring_alpha.val.clamp(0.0, 1.0),
                    expand_p: self.spring_expand.val.clamp(0.0, 1.2),
                    vol_slider_p: self.vol_slider_p.val.clamp(0.0, 1.0),
                    osd_p: self.osd_p.val.clamp(0.0, 1.0),
                    osd_fill_p: self.osd_fill_p.val.clamp(0.0, 100.0),
                    vol_fill_p: self.vol_fill_p.val.clamp(0.0, 100.0),
                    dots_p: self.dots_p.val.clamp(0.0, 1.0),
                    hover_lift: self.hover_lift.val.clamp(0.0, 1.0),
                    page_slide: self.page_slide.val,
                    state: self.last_island_state,
                    compact_state: self.last_compact_state,
                    is_notch,
                    bottom_anchored: self.bottom_anchored,
                    has_live_backdrop: false,
                    light_mode,
                    glow_rgb,
                    settings: &self.settings,
                    media: &live_media,
                    toast: self.toast.as_ref(),
                    osd: self.osd.as_ref().or(self.last_osd.as_ref()),
                    page: self.page,
                    timer_rem,
                    timer_total_secs: self.timer_total_secs,
                    timer_running,
                    pinned: self.pinned,
                    date_label: &date_label,
                    clock_text: &clock_text,
                    battery_pct: self.battery_pct,
                    brightness_pct: self.brightness_pct,
                    brightness_fill_p: self.brightness_fill_p.val.clamp(0.0, 100.0),
                    volume_pct: self.volume_pct,
                    volume_muted: self.volume_muted,
                    wallpaper_playing: self.wallpaper_playing,
                    eq_time_sec: self.eq_time_sec,
                    eq_bars: self.beat_env.bars(),
                    beat_energy: self.beat_env.beat_energy(),
                    squiggle_beat_scale: self.beat_env.squiggle_scale(),
                    squiggle_amp: self.squiggle_amp.val,
                    gaze_x: self.gaze_x,
                    gaze_y: self.gaze_y,
                    ear_perk: self.spring_ear_perk.val,
                    eye_open: self.spring_eye_open.val.clamp(0.2, 1.35),
                    blinking,
                    happy_smile: self.pointer_inside,
                    mood: self.current_mood,
                    split_gap,
                    sessions_done: self.sessions_done,
                    goals_done: self.goals_done,
                    shelf_items: &self.shelf_items,
                    telemetry: &self.telemetry,
                    cpu_history: &self.cpu_history,
                    hover_zone: self.hover_zone,
                };
                let sub_offset = (-(bind_rect.left as f32), -(bind_rect.top as f32));
                let hits = paint_living_notch_rt(
                    factory,
                    &dwrite,
                    &rt_base,
                    sw_brush,
                    &mut self.fmt_cache,
                    &mut self.cached_art_bmp,
                    &mut self.cached_shelf_bmps,
                    gen,
                    scale,
                    sub_offset,
                    &ctx,
                    None,
                    round_stroke,
                    cached_fill_geo,
                    cached_rim_geo,
                    true,
                );
                let (rgn_px, rgn_diam) = compute_comp_rgn_px(
                    &self.settings.mode,
                    self.last_island_state,
                    self.spring_expand.val,
                    island_rect,
                    exp_rect,
                    bar.canvas_w_dip,
                    sc,
                    ear,
                    cat_ear_top_dip,
                    scale,
                    px_w,
                    px_h,
                    self.bottom_anchored,
                );
                if rgn_px != bar.last_rgn_px {
                    unsafe {
                        let hrgn = CreateRoundRectRgn(
                            rgn_px.left,
                            rgn_px.top,
                            rgn_px.right + 1,
                            rgn_px.bottom + 1,
                            rgn_diam,
                            rgn_diam,
                        );
                        if !hrgn.is_invalid() {
                            if SetWindowRgn(bar.bar_hwnd, Some(hrgn), false) == 0 {
                                let _ = DeleteObject(hrgn.into());
                            } else {
                                bar.last_rgn_px = rgn_px;
                            }
                        }
                    }
                }
                let src_pt = POINT { x: 0, y: 0 };
                let dst_pt = POINT { x: bar.win_left, y: bar.win_top };
                let sz = SIZE { cx: dib.width, cy: dib.height };
                let blend = BLENDFUNCTION {
                    BlendOp: 0,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: 1,
                };
                unsafe {
                    if !bar.has_painted {
                        let _ = UpdateLayeredWindow(
                            bar.bar_hwnd,
                            None,
                            Some(&dst_pt),
                            Some(&sz),
                            Some(dib.dc),
                            Some(&src_pt),
                            COLORREF(0),
                            Some(&blend),
                            ULW_ALPHA,
                        );
                        bar.has_painted = true;
                    } else {
                        let ulwi = UPDATELAYEREDWINDOWINFO {
                            cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                            hdcDst: HDC::default(),
                            pptDst: &dst_pt,
                            psize: &sz,
                            hdcSrc: dib.dc,
                            pptSrc: &src_pt,
                            crKey: COLORREF(0),
                            pblend: &blend,
                            dwFlags: ULW_ALPHA,
                            prcDirty: &union_px,
                        };
                        if !UpdateLayeredWindowIndirect(bar.bar_hwnd, &ulwi).as_bool() {
                            let _ = UpdateLayeredWindow(
                                bar.bar_hwnd,
                                None,
                                Some(&dst_pt),
                                Some(&sz),
                                Some(dib.dc),
                                Some(&src_pt),
                                COLORREF(0),
                                Some(&blend),
                                ULW_ALPHA,
                            );
                        }
                    }
                    bar.last_dirty_px = cur_dirty_px;
                }
                hits
            };
            for (r, z) in bar_hits {
                new_hits.push((bar.monitor, r, z));
            }
            let (ew, eh, _, ey) = island_target_geom(
                IslandState::Expanded,
                f32::from(self.settings.height_px),
                is_notch,
                self.settings.minimal_notch,
                self.settings.scale_pct,
            );
            let expanded_rect_dip = if self.expanded || self.pinned {
                Frect::new((bar.canvas_w_dip - ew) * 0.5, exp_y, ew, eh)
            } else {
                Frect::default()
            };
            let _ = (ew, eh, ey);
            new_shapes.push((
                bar.monitor,
                HitShape {
                    is_auto_reveal: self.settings.mode == "auto-reveal",
                    is_island: matches!(self.settings.mode.as_str(), "island" | "split" | "orb")
                        || self.bottom_anchored
                        || self.active_position == "custom",
                    bottom_anchored: self.bottom_anchored,
                    auto_reveal_hidden: auto_hidden,
                    expanded_or_hovered: self.expanded || self.pinned || self.pointer_inside,
                    rect_dip: island_rect,
                    expanded_rect_dip,
                    canvas_w_dip: bar.canvas_w_dip,
                    scale_factor: sc,
                    extra_ear_dip: if is_notch { CONCAVE_EAR_DIP } else { 0.0 },
                },
            ));
        }
        if let Some(luid) = device_lost_luid {
            invalidate_ui_comp_device(luid);
            self.comp_rt = None;
            self.cached_art_bmp = None;
            self.cached_shelf_bmps.clear();
            self.rebuild_windows();
            self.dirty = true;
            return;
        }
        self.hit_zones = new_hits;
        TOP_BAR_INPUT.with(|cell| {
            cell.borrow_mut().hit_shapes = new_shapes;
        });
        if all_comp && !is_anim {
            self.trim_gpu_throttled();
        }
    }
}

impl Drop for TopBarController {
    fn drop(&mut self) {
        self.restore();
    }
}

struct NotchDrawCtx<'a> {
    rect: Frect,
    radius: f32,
    scale_factor: f32,
    alpha_scale: f32,
    expand_p: f32,
    vol_slider_p: f32,
    osd_p: f32,
    osd_fill_p: f32,
    vol_fill_p: f32,
    #[allow(dead_code)]
    dots_p: f32,
    hover_lift: f32,
    page_slide: f32,
    state: IslandState,
    compact_state: IslandState,
    is_notch: bool,
    bottom_anchored: bool,
    has_live_backdrop: bool,
    light_mode: bool,
    glow_rgb: u32,
    settings: &'a TopBarSettings,
    media: &'a MediaSessionInfo,
    toast: Option<&'a ToastNotice>,
    osd: Option<&'a OsdNotice>,
    page: NotchPage,
    timer_rem: Option<Duration>,
    timer_total_secs: u32,
    timer_running: bool,
    pinned: bool,
    date_label: &'a str,
    clock_text: &'a str,
    battery_pct: Option<u8>,
    brightness_pct: u8,
    brightness_fill_p: f32,
    volume_pct: u8,
    volume_muted: bool,
    wallpaper_playing: bool,
    eq_time_sec: f64,
    eq_bars: [f32; 5],
    beat_energy: f32,
    #[allow(dead_code)]
    squiggle_beat_scale: f32,
    #[allow(dead_code)]
    squiggle_amp: f32,
    gaze_x: f32,
    gaze_y: f32,
    ear_perk: f32,
    eye_open: f32,
    blinking: bool,
    happy_smile: bool,
    mood: MascotMood,
    split_gap: f32,
    sessions_done: u32,
    goals_done: [bool; 3],
    shelf_items: &'a [ShelfItem],
    telemetry: &'a TelemetrySample,
    cpu_history: &'a VecDeque<f32>,
    hover_zone: HitZone,
}

fn get_cached_fmt(
    dwrite: &IDWriteFactory,
    cache: &mut HashMap<(i32, bool, i32), IDWriteTextFormat>,
    size: f32,
    bold: bool,
    align: i32,
) -> Option<IDWriteTextFormat> {
    let key = ((size * 10.0).round() as i32, bold, align);
    if let Some(f) = cache.get(&key) {
        return Some(f.clone());
    }
    let fam = to_wide("Segoe UI");
    let loc = to_wide("en-us");
    let fmt = unsafe {
        dwrite.CreateTextFormat(
            PCWSTR(fam.as_ptr()),
            None,
            if bold {
                DWRITE_FONT_WEIGHT_SEMI_BOLD
            } else {
                DWRITE_FONT_WEIGHT_NORMAL
            },
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size.max(7.0),
            PCWSTR(loc.as_ptr()),
        )
    }
    .ok()?;
    unsafe {
        let _ = fmt.SetTextAlignment(match align {
            1 => DWRITE_TEXT_ALIGNMENT_CENTER,
            2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
            _ => DWRITE_TEXT_ALIGNMENT_LEADING,
        });
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let trim = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        let _ = fmt.SetTrimming(&trim, None);
    }
    cache.insert(key, fmt.clone());
    Some(fmt)
}

fn vgrad_brush(
    rt: &ID2D1RenderTarget,
    y0: f32,
    y1: f32,
    stops: &[(f32, D2D1_COLOR_F)],
) -> Option<ID2D1LinearGradientBrush> {
    let gs: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|&(pos, col)| D2D1_GRADIENT_STOP {
            position: pos,
            color: col,
        })
        .collect();
    unsafe {
        let col = rt
            .CreateGradientStopCollection(&gs, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            .ok()?;
        rt.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2::new(0.0, y0),
                endPoint: Vector2::new(0.0, y1),
            },
            None,
            &col,
        )
        .ok()
    }
}

fn rgrad_brush(
    rt: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    stops: &[(f32, D2D1_COLOR_F)],
) -> Option<ID2D1RadialGradientBrush> {
    let gs: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|&(pos, col)| D2D1_GRADIENT_STOP {
            position: pos,
            color: col,
        })
        .collect();
    unsafe {
        let col = rt
            .CreateGradientStopCollection(&gs, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            .ok()?;
        rt.CreateRadialGradientBrush(
            &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: Vector2::new(cx, cy),
                gradientOriginOffset: Vector2::new(0.0, 0.0),
                radiusX: rx.max(1.0),
                radiusY: ry.max(1.0),
            },
            None,
            &col,
        )
        .ok()
    }
}

/// Closed concave-eared Apple/Nusa notch silhouette flush at `y = 0` (for fills & clip masks).
unsafe fn build_concave_notch_fill_path(
    factory: &ID2D1Factory,
    rect: Frect,
    br: f32,
    ear: f32,
) -> Option<ID2D1PathGeometry> {
    let ear = ear.clamp(4.0, 22.0);
    let br = br.clamp(4.0, (rect.h - 2.0).max(4.0)).min(rect.w * 0.45);
    let x0 = rect.x;
    let x1 = rect.x + rect.w;
    let y0 = rect.y.max(0.0);
    let y1 = rect.y + rect.h;
    let geom = factory.CreatePathGeometry().ok()?;
    let sink = geom.Open().ok()?;
    sink.BeginFigure(Vector2::new(x0 - ear, y0), D2D1_FIGURE_BEGIN_FILLED);
    add_notch_contour(&sink, x0, x1, y0, y1, br, ear);
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close().ok()?;
    Some(geom)
}

/// **OPEN** concave notch rim path that follows ears + walls + bottom corners ONLY —
/// never drawing a harsh bright line across the top monitor bezel at `y = 0`.
unsafe fn build_concave_notch_rim_path(
    factory: &ID2D1Factory,
    rect: Frect,
    br: f32,
    ear: f32,
) -> Option<ID2D1PathGeometry> {
    let ear = ear.clamp(4.0, 22.0);
    let br = br.clamp(4.0, (rect.h - 2.0).max(4.0)).min(rect.w * 0.45);
    let x0 = rect.x;
    let x1 = rect.x + rect.w;
    let y0 = rect.y.max(0.0);
    let y1 = rect.y + rect.h;
    let geom = factory.CreatePathGeometry().ok()?;
    let sink = geom.Open().ok()?;
    sink.BeginFigure(Vector2::new(x0 - ear, y0), D2D1_FIGURE_BEGIN_HOLLOW);
    add_notch_contour(&sink, x0, x1, y0, y1, br, ear);
    sink.EndFigure(D2D1_FIGURE_END_OPEN);
    sink.Close().ok()?;
    Some(geom)
}

unsafe fn add_notch_contour(
    sink: &windows::Win32::Graphics::Direct2D::ID2D1GeometrySink,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    br: f32,
    ear: f32,
) {
    sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
        point1: Vector2::new(x0 - ear * 0.34, y0),
        point2: Vector2::new(x0, y0 + ear * 0.28),
        point3: Vector2::new(x0, y0 + ear),
    });
    sink.AddLine(Vector2::new(x0, (y1 - br).max(y0 + ear)));
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: Vector2::new(x0 + br, y1),
        size: D2D_SIZE_F { width: br, height: br },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    });
    sink.AddLine(Vector2::new(x1 - br, y1));
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: Vector2::new(x1, (y1 - br).max(y0 + ear)),
        size: D2D_SIZE_F { width: br, height: br },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    });
    sink.AddLine(Vector2::new(x1, y0 + ear));
    sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
        point1: Vector2::new(x1, y0 + ear * 0.28),
        point2: Vector2::new(x1 + ear * 0.34, y0),
        point3: Vector2::new(x1 + ear, y0),
    });
}

/// Sculpted floating Cat-form island silhouette (#46 item 6): the pill/orb body itself sprouts
/// sleek curved cat ears along the upper shoulders reacting to `ear_perk` and gaze `ear_tilt`.
unsafe fn build_cat_island_fill_path(
    factory: &ID2D1Factory,
    rect: Frect,
    br: f32,
    ear_perk: f32,
    ear_tilt: f32,
) -> Option<ID2D1PathGeometry> {
    let x0 = rect.x;
    let x1 = rect.x + rect.w;
    let y0 = rect.y;
    let y1 = rect.y + rect.h;
    let br = br.clamp(4.0, rect.h * 0.5).min(rect.w * 0.45);
    let compact_s = (rect.w / 78.0).clamp(0.62, 1.0);
    let ear_h = ((6.8 - ear_perk * 0.9) * compact_s).clamp(4.0, 8.2);
    let ear_w = (10.5 * compact_s).min(rect.w * 0.26);
    let l_base = x0 + (br * 0.55).clamp(4.0, rect.w * 0.18);
    let r_base = x1 - (br * 0.55).clamp(4.0, rect.w * 0.18);
    let l_tip_x = l_base + 1.5 + ear_tilt * 0.7;
    let r_tip_x = r_base - 1.5 + ear_tilt * 0.7;
    let l_tip_y = (y0 - ear_h).max(0.5);
    let r_tip_y = (y0 - ear_h - ear_tilt * 0.35).max(0.5);

    let geom = factory.CreatePathGeometry().ok()?;
    let sink = geom.Open().ok()?;
    // Start on bottom-left arc end -> left wall -> left ear -> crown -> right ear -> right wall -> bottom.
    sink.BeginFigure(Vector2::new(x0, y1 - br), D2D1_FIGURE_BEGIN_FILLED);
    sink.AddLine(Vector2::new(x0, y0 + br * 0.75));
    sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
        point1: Vector2::new(x0, y0 + br * 0.15),
        point2: Vector2::new(l_base - 1.2, y0 - ear_h * 0.35),
        point3: Vector2::new(l_tip_x, l_tip_y),
    });
    sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
        point1: Vector2::new(l_tip_x + 2.6, l_tip_y - 1.1),
        point2: Vector2::new(l_base + ear_w * 0.75, y0 - ear_h * 0.15),
        point3: Vector2::new(l_base + ear_w, y0),
    });
    sink.AddLine(Vector2::new(r_base - ear_w, y0));
    sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
        point1: Vector2::new(r_base - ear_w * 0.75, y0 - ear_h * 0.15),
        point2: Vector2::new(r_tip_x - 2.6, r_tip_y - 1.1),
        point3: Vector2::new(r_tip_x, r_tip_y),
    });
    sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
        point1: Vector2::new(r_base + 1.2, y0 - ear_h * 0.35),
        point2: Vector2::new(x1, y0 + br * 0.15),
        point3: Vector2::new(x1, y0 + br * 0.75),
    });
    sink.AddLine(Vector2::new(x1, y1 - br));
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: Vector2::new(x1 - br, y1),
        size: D2D_SIZE_F { width: br, height: br },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    });
    sink.AddLine(Vector2::new(x0 + br, y1));
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: Vector2::new(x0, y1 - br),
        size: D2D_SIZE_F { width: br, height: br },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    });
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close().ok()?;
    Some(geom)
}

unsafe fn create_d2d_bitmap(
    rt: &ID2D1RenderTarget,
    w: u32,
    h: u32,
    pbgra: &[u8],
) -> Option<ID2D1Bitmap> {
    if w == 0 || h == 0 || pbgra.len() < (w * h * 4) as usize {
        return None;
    }
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    rt.CreateBitmap(
        D2D_SIZE_U { width: w, height: h },
        Some(pbgra.as_ptr() as *const _),
        w * 4,
        &props,
    )
    .ok()
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_album_art_tile(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    rect: Frect,
    radius: f32,
    art: Option<&AlbumArtThumb>,
    art_cache: &mut Option<(u64, u64, ID2D1Bitmap)>,
    cache_gen: u64,
    glow_rgb: u32,
    alpha: f32,
) {
    let rr = D2D1_ROUNDED_RECT {
        rect: rect.d2d(),
        radiusX: radius,
        radiusY: radius,
    };
    if let Some(thumb) = art {
        let key = hash_bytes_fast(&thumb.pbgra) ^ ((thumb.width as u64) << 32) ^ thumb.height as u64;
        let bmp = if let Some((cg, ck, ref cached)) = art_cache {
            if *cg == cache_gen && *ck == key {
                Some(cached.clone())
            } else {
                None
            }
        } else {
            None
        }
        .or_else(|| {
            let created = create_d2d_bitmap(rt, thumb.width, thumb.height, &thumb.pbgra)?;
            *art_cache = Some((cache_gen, key, created.clone()));
            Some(created)
        });
        if let Some(bmp) = bmp {
            if let Ok(layer) = rt.CreateLayer(None) {
                if let Ok(geo) = factory.CreateRoundedRectangleGeometry(&rr) {
                    let params = D2D1_LAYER_PARAMETERS {
                        contentBounds: rect.d2d(),
                        geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: alpha,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS_NONE,
                    };
                    rt.PushLayer(&params, &layer);
                    rt.DrawBitmap(
                        &bmp,
                        Some(&rect.d2d()),
                        alpha,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                    rt.PopLayer();
                    let mut mask_drop = params.geometricMask;
                    std::mem::ManuallyDrop::drop(&mut mask_drop);
                    brush.SetColor(&mono(255, 0.24 * alpha));
                    rt.DrawRoundedRectangle(&rr, brush, 0.9, None);
                    return;
                }
            }
        }
    }
    if let Some(grad) = vgrad_brush(
        rt,
        rect.y,
        rect.y + rect.h,
        &[
            (0.0, rgb_c(0x1E1E1E, 0.98 * alpha)),
            (1.0, rgb_c(0x0E0E0E, 0.98 * alpha)),
        ],
    ) {
        let b: ID2D1Brush = grad.into();
        rt.FillRoundedRectangle(&rr, &b);
    } else {
        brush.SetColor(&rgb_c(0x161616, 0.96 * alpha));
        rt.FillRoundedRectangle(&rr, brush);
    }
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let r = rect.w.min(rect.h) * 0.36;
    // Refined brushed obsidian vinyl / acoustic sleeve fallback (strict monochrome).
    brush.SetColor(&mono(255, 0.08 * alpha));
    rt.DrawEllipse(
        &D2D1_ELLIPSE {
            point: Vector2::new(cx, cy),
            radiusX: r,
            radiusY: r,
        },
        brush,
        0.9,
        None,
    );
    brush.SetColor(&mono(255, 0.06 * alpha));
    rt.DrawEllipse(
        &D2D1_ELLIPSE {
            point: Vector2::new(cx, cy),
            radiusX: r * 0.72,
            radiusY: r * 0.72,
        },
        brush,
        0.75,
        None,
    );
    brush.SetColor(&mono(255, 0.22 * alpha));
    rt.DrawEllipse(
        &D2D1_ELLIPSE {
            point: Vector2::new(cx, cy),
            radiusX: r * 0.42,
            radiusY: r * 0.42,
        },
        brush,
        0.9,
        None,
    );
    brush.SetColor(&mono(255, 0.78 * alpha));
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: Vector2::new(cx, cy),
            radiusX: (r * 0.16).max(1.8),
            radiusY: (r * 0.16).max(1.8),
        },
        brush,
    );
    brush.SetColor(&mono(255, 0.14 * alpha));
    rt.DrawRoundedRectangle(&rr, brush, 0.75, None);
    let _ = glow_rgb;
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_heart(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    sz: f32,
    rgb: u32,
    alpha: f32,
) {
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            s.BeginFigure(Vector2::new(cx, cy + sz * 0.95), D2D1_FIGURE_BEGIN_FILLED);
            s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                point1: Vector2::new(cx - sz * 1.18, cy + sz * 0.28),
                point2: Vector2::new(cx - sz * 1.12, cy - sz * 0.88),
                point3: Vector2::new(cx, cy - sz * 0.22),
            });
            s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                point1: Vector2::new(cx + sz * 1.12, cy - sz * 0.88),
                point2: Vector2::new(cx + sz * 1.18, cy + sz * 0.28),
                point3: Vector2::new(cx, cy + sz * 0.95),
            });
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            if s.Close().is_ok() {
                brush.SetColor(&rgb_c(rgb, alpha));
                rt.FillGeometry(&g, brush, None);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_four_star(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    r: f32,
    rgb: u32,
    alpha: f32,
) {
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            let k = r * 0.28;
            s.BeginFigure(Vector2::new(cx, cy - r), D2D1_FIGURE_BEGIN_FILLED);
            s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                point1: Vector2::new(cx + k * 0.5, cy - k * 0.5),
                point2: Vector2::new(cx + k * 0.5, cy - k * 0.5),
                point3: Vector2::new(cx + r, cy),
            });
            s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                point1: Vector2::new(cx + k * 0.5, cy + k * 0.5),
                point2: Vector2::new(cx + k * 0.5, cy + k * 0.5),
                point3: Vector2::new(cx, cy + r),
            });
            s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                point1: Vector2::new(cx - k * 0.5, cy + k * 0.5),
                point2: Vector2::new(cx - k * 0.5, cy + k * 0.5),
                point3: Vector2::new(cx - r, cy),
            });
            s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                point1: Vector2::new(cx - k * 0.5, cy - k * 0.5),
                point2: Vector2::new(cx - k * 0.5, cy - k * 0.5),
                point3: Vector2::new(cx, cy - r),
            });
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            if s.Close().is_ok() {
                brush.SetColor(&rgb_c(rgb, alpha));
                rt.FillGeometry(&g, brush, None);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_mascot(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    mascot: &str,
    glow_rgb: u32,
    gaze_x: f32,
    gaze_y: f32,
    ear_perk: f32,
    eye_open: f32,
    blinking: bool,
    happy_smile: bool,
    mood: MascotMood,
    t_sec: f64,
    beat_energy: f32,
    light_mode: bool,
    alpha: f32,
) {
    draw_mascot_ex(
        factory, rt, brush, cx, cy, mascot, glow_rgb, gaze_x, gaze_y, ear_perk, eye_open,
        blinking, happy_smile, mood, t_sec, beat_energy, light_mode, alpha, false,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_mascot_ex(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    mascot: &str,
    glow_rgb: u32,
    gaze_x: f32,
    gaze_y: f32,
    ear_perk: f32,
    eye_open: f32,
    blinking: bool,
    happy_smile: bool,
    mood: MascotMood,
    t_sec: f64,
    beat_energy: f32,
    light_mode: bool,
    alpha: f32,
    integrated_cat_face: bool,
) {
    let eff_mood = if happy_smile && mood == MascotMood::Calm {
        MascotMood::Happy
    } else {
        mood
    };
    let eye_rgb = if mascot == "cat" && light_mode {
        0xF5F7FF
    } else if light_mode {
        0x161820
    } else {
        0xF5F7FF
    };
    let is_cat = mascot == "cat";
    match mascot {
        "off" => {}
        "pulse" => {
            let pulse_boost = match eff_mood {
                MascotMood::Vibing => {
                    1.0 + 0.06 * phase_sin(t_sec, 4.8, 0.0).abs() + 0.22 * beat_energy.clamp(0.0, 1.0)
                }
                MascotMood::Listening => 1.12 + 0.14 * phase_sin(t_sec, 7.2, 0.0).abs(),
                MascotMood::Typing | MascotMood::Coding => 1.04 + 0.09 * phase_sin(t_sec, 9.0, 0.0).abs(),
                MascotMood::CameraOn | MascotMood::Excited => 1.18,
                MascotMood::Love | MascotMood::Starry => 1.15,
                MascotMood::Drowsy => 0.84,
                MascotMood::Sleepy | MascotMood::Hush => 0.72,
                _ => 1.0,
            };
            let pr = 8.8 * pulse_boost;
            let pcol = match eff_mood {
                MascotMood::Love => 0xFF6B9A,
                MascotMood::LowBattery => 0xFF5A65,
                MascotMood::Straining => 0xFFB020,
                MascotMood::Starry => 0xFFE27A,
                MascotMood::CameraOn => 0xE8F6FF,
                MascotMood::Listening => 0x4CE4A8,
                MascotMood::Coding => 0x67C8FF,
                _ => glow_rgb,
            };
            if let Some(halo) = rgrad_brush(
                rt,
                cx + gaze_x * 0.22,
                cy + gaze_y * 0.22,
                pr,
                pr,
                &[
                    (0.0, rgb_c(blend_rgb(pcol, 0xFFFFFF, 0.30), 0.44 * alpha)),
                    (0.55, rgb_c(pcol, 0.16 * alpha)),
                    (1.0, rgb_c(pcol, 0.0)),
                ],
            ) {
                let hb: ID2D1Brush = halo.into();
                rt.FillEllipse(
                    &D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: pr, radiusY: pr },
                    &hb,
                );
            }
            brush.SetColor(&rgb_c(pcol, 0.52 * alpha));
            rt.DrawEllipse(
                &D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: 5.8 * pulse_boost, radiusY: 5.8 * pulse_boost },
                brush,
                1.0,
                None,
            );
            brush.SetColor(&rgb_c(blend_rgb(pcol, 0xFFFFFF, 0.55), 0.96 * alpha));
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2::new(cx + gaze_x * 0.32, cy + gaze_y * 0.32),
                    radiusX: 2.9 * pulse_boost,
                    radiusY: 2.9 * pulse_boost,
                },
                brush,
            );
        }
        "cat" | "eyes" => {
            let bob_y = match eff_mood {
                MascotMood::Vibing => {
                    phase_sin(t_sec, 4.8, 0.0) * (0.45 + 0.95 * beat_energy.clamp(0.0, 1.0))
                }
                MascotMood::Typing | MascotMood::Coding => {
                    phase_sin(t_sec, 9.5, 0.0) * 0.35
                }
                MascotMood::Listening => phase_sin(t_sec, 6.2, 0.0) * 0.40,
                MascotMood::Excited => phase_sin(t_sec, 10.0, 0.0).abs() * -0.9,
                MascotMood::Drowsy => 0.45 + phase_sin(t_sec, 1.8, 0.0) * 0.25,
                MascotMood::Sleepy => 0.8 + phase_sin(t_sec, 1.4, 0.0) * 0.4,
                _ => 0.0,
            };
            let cy = cy + bob_y;
            let ear_twitch = if eff_mood == MascotMood::Listening {
                phase_sin(t_sec, 9.5, 0.4) * 0.75
            } else {
                0.0
            };
            let ear_perk = if ear_perk.abs() > 0.05 {
                ear_perk + ear_twitch
            } else {
                match eff_mood {
                    MascotMood::Listening => -2.0 + ear_twitch,
                    MascotMood::Excited | MascotMood::Surprised => -1.7,
                    MascotMood::Happy | MascotMood::Love => -1.3,
                    MascotMood::Coding => -0.9,
                    MascotMood::Typing => -0.5,
                    MascotMood::Drowsy => 0.9,
                    MascotMood::Sleepy | MascotMood::LowBattery => 1.5,
                    _ => 0.0,
                }
            };
            let ear_tilt = (gaze_x / CURSOR_GAZE_RANGE_X).clamp(-1.0, 1.0) * 0.9;
            if is_cat && !integrated_cat_face {
                let cap_rgb = if light_mode { 0x1D222B } else { 0x050507 };
                let rim_rgb = if light_mode {
                    0xFFFFFF
                } else {
                    blend_rgb(glow_rgb, 0xFFFFFF, 0.45)
                };
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(s) = g.Open() {
                        let l_perk = ear_perk - ear_tilt * 0.45;
                        let r_perk = ear_perk + ear_tilt * 0.45;
                        s.BeginFigure(Vector2::new(cx - 11.4, cy + 5.8), D2D1_FIGURE_BEGIN_FILLED);
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx - 11.8, cy + 1.0),
                            point2: Vector2::new(cx - 11.6, cy - 3.6 + l_perk * 0.5),
                            point3: Vector2::new(cx - 10.6 + ear_tilt * 0.5, cy - 8.2 + l_perk),
                        });
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx - 10.2 + ear_tilt * 0.5, cy - 10.2 + l_perk),
                            point2: Vector2::new(cx - 8.4 + ear_tilt * 0.4, cy - 10.2 + l_perk),
                            point3: Vector2::new(cx - 7.1, cy - 8.5 + l_perk * 0.7),
                        });
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx - 5.9, cy - 7.0),
                            point2: Vector2::new(cx - 4.7, cy - 6.3),
                            point3: Vector2::new(cx - 3.2, cy - 6.4),
                        });
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx - 1.1, cy - 6.7),
                            point2: Vector2::new(cx + 1.1, cy - 6.7),
                            point3: Vector2::new(cx + 3.2, cy - 6.4),
                        });
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx + 4.7, cy - 6.3),
                            point2: Vector2::new(cx + 5.9, cy - 7.0),
                            point3: Vector2::new(cx + 7.1, cy - 8.5 + r_perk * 0.7),
                        });
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx + 8.4 + ear_tilt * 0.4, cy - 10.2 + r_perk),
                            point2: Vector2::new(cx + 10.2 + ear_tilt * 0.5, cy - 10.2 + r_perk),
                            point3: Vector2::new(cx + 10.6 + ear_tilt * 0.5, cy - 8.2 + r_perk),
                        });
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx + 11.6, cy - 3.6 + r_perk * 0.5),
                            point2: Vector2::new(cx + 11.8, cy + 1.0),
                            point3: Vector2::new(cx + 11.4, cy + 5.8),
                        });
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx + 6.0, cy + 7.8),
                            point2: Vector2::new(cx - 6.0, cy + 7.8),
                            point3: Vector2::new(cx - 11.4, cy + 5.8),
                        });
                        s.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if s.Close().is_ok() {
                            brush.SetColor(&rgb_c(cap_rgb, 0.96 * alpha));
                            rt.FillGeometry(&g, brush, None);
                            brush.SetColor(&rgb_c(rim_rgb, if light_mode { 0.34 } else { 0.42 } * alpha));
                            rt.DrawGeometry(&g, brush, 0.95, None);
                        }
                    }
                }
                if matches!(
                    eff_mood,
                    MascotMood::Happy | MascotMood::Love | MascotMood::Typing | MascotMood::Coding
                ) {
                    brush.SetColor(&rgb_c(rim_rgb, 0.28 * alpha));
                    rt.DrawLine(Vector2::new(cx - 11.8, cy + 1.8), Vector2::new(cx - 14.2, cy + 1.2), brush, 0.75, None);
                    rt.DrawLine(Vector2::new(cx - 11.8, cy + 3.4), Vector2::new(cx - 14.0, cy + 3.8), brush, 0.75, None);
                    rt.DrawLine(Vector2::new(cx + 11.8, cy + 1.8), Vector2::new(cx + 14.2, cy + 1.2), brush, 0.75, None);
                    rt.DrawLine(Vector2::new(cx + 11.8, cy + 3.4), Vector2::new(cx + 14.0, cy + 3.8), brush, 0.75, None);
                }
            }
            if is_cat && integrated_cat_face {
                let rim_rgb = if light_mode {
                    0x14171D
                } else {
                    blend_rgb(glow_rgb, 0xFFFFFF, 0.55)
                };
                brush.SetColor(&rgb_c(rim_rgb, 0.34 * alpha));
                rt.DrawLine(Vector2::new(cx - 12.0, cy + 2.0), Vector2::new(cx - 16.0, cy + 1.0), brush, 0.85, None);
                rt.DrawLine(Vector2::new(cx - 12.0, cy + 4.0), Vector2::new(cx - 15.6, cy + 4.8), brush, 0.85, None);
                rt.DrawLine(Vector2::new(cx + 12.0, cy + 2.0), Vector2::new(cx + 16.0, cy + 1.0), brush, 0.85, None);
                rt.DrawLine(Vector2::new(cx + 12.0, cy + 4.0), Vector2::new(cx + 15.6, cy + 4.8), brush, 0.85, None);
                // Tiny cat nose triangle centered between the cheeks.
                brush.SetColor(&rgb_c(0xFF8AA8, 0.78 * alpha));
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2::new(cx + gaze_x * 0.25, cy + 3.6 + gaze_y * 0.2),
                        radiusX: 1.5,
                        radiusY: 1.0,
                    },
                    brush,
                );
            }
            if matches!(
                eff_mood,
                MascotMood::Happy | MascotMood::Love | MascotMood::Starry | MascotMood::Excited
            ) {
                brush.SetColor(&rgb_c(0xFF7CA3, 0.36 * alpha));
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx - 9.2, cy + 4.5), radiusX: 2.0, radiusY: 1.0 }, brush);
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 9.2, cy + 4.5), radiusX: 2.0, radiusY: 1.0 }, brush);
            }
            let ex_off = 5.8;
            let typing_scan = if matches!(eff_mood, MascotMood::Typing | MascotMood::Coding) {
                phase_sin(t_sec, 7.2, 0.0) * 1.15
            } else {
                0.0
            };
            let (ox, oy) = match eff_mood {
                MascotMood::Curious => (2.4, -0.8),
                MascotMood::Sleepy | MascotMood::Hush => (0.0, 0.9),
                MascotMood::Typing | MascotMood::Coding => (
                    (gaze_x * 0.40 + typing_scan).clamp(-2.8, 2.8),
                    (gaze_y * 0.45 + 0.55).clamp(-1.0, 2.2),
                ),
                MascotMood::CameraOn => (gaze_x * 0.18, gaze_y * 0.18),
                _ => (gaze_x * 0.55, gaze_y * 0.55),
            };
            let pupil_dx = (gaze_x / CURSOR_GAZE_RANGE_X).clamp(-1.0, 1.0) * 0.95;
            let pupil_dy = (gaze_y / CURSOR_GAZE_RANGE_Y).clamp(-1.0, 1.0) * 1.05;
            let draw_arc_smile = |ex: f32, ey: f32, rx: f32, ry: f32, col: u32, stroke: f32| {
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(s) = g.Open() {
                        s.BeginFigure(Vector2::new(ex - rx, ey + ry * 0.55), D2D1_FIGURE_BEGIN_HOLLOW);
                        s.AddArc(&D2D1_ARC_SEGMENT {
                            point: Vector2::new(ex + rx, ey + ry * 0.55),
                            size: D2D_SIZE_F { width: rx, height: ry },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        s.EndFigure(D2D1_FIGURE_END_OPEN);
                        if s.Close().is_ok() {
                            brush.SetColor(&rgb_c(col, 0.96 * alpha));
                            rt.DrawGeometry(&g, brush, stroke, None);
                        }
                    }
                }
            };
            let draw_pill_eye = |ex: f32, ey: f32, w: f32, h: f32, col: u32, glow: bool, show_pupil: bool, slit: bool| {
                let h_eff = h * eye_open.clamp(0.45, 1.25);
                if glow {
                    if let Some(eg) = rgrad_brush(
                        rt,
                        ex,
                        ey,
                        w * 1.15,
                        h_eff * 0.85,
                        &[
                            (0.0, rgb_c(glow_rgb, 0.36 * alpha)),
                            (1.0, rgb_c(glow_rgb, 0.0)),
                        ],
                    ) {
                        let eb: ID2D1Brush = eg.into();
                        rt.FillEllipse(
                            &D2D1_ELLIPSE { point: Vector2::new(ex, ey), radiusX: w * 1.15, radiusY: h_eff * 0.85 },
                            &eb,
                        );
                    }
                }
                brush.SetColor(&rgb_c(col, 0.98 * alpha));
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: ex - w * 0.5,
                            top: ey - h_eff * 0.5,
                            right: ex + w * 0.5,
                            bottom: ey + h_eff * 0.5,
                        },
                        radiusX: (w * 0.5).min(h_eff * 0.5),
                        radiusY: (w * 0.5).min(h_eff * 0.5),
                    },
                    brush,
                );
                if show_pupil && h_eff >= 4.2 {
                    let prx = if slit { 0.85 } else { (w * 0.25).max(1.05) };
                    let pry = (h_eff * if slit { 0.30 } else { 0.22 }).max(1.25);
                    let px_c = ex + pupil_dx;
                    let py_c = ey + pupil_dy;
                    let pupil_col = if light_mode && !is_cat { 0xEEF1FA } else { 0x0B0C12 };
                    brush.SetColor(&rgb_c(pupil_col, 0.72 * alpha));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE { point: Vector2::new(px_c, py_c), radiusX: prx, radiusY: pry },
                        brush,
                    );
                    let glint_col = if light_mode && !is_cat { 0x0E1016 } else { 0xFFFFFF };
                    brush.SetColor(&rgb_c(glint_col, 0.92 * alpha));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE { point: Vector2::new(px_c - 0.65, py_c - pry * 0.45), radiusX: 0.72, radiusY: 0.72 },
                        brush,
                    );
                }
            };
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let ex = cx + side * ex_off + ox;
                let ey = cy + oy;
                match eff_mood {
                    MascotMood::Happy | MascotMood::Vibing => {
                        if eff_mood == MascotMood::Vibing && (gaze_x.abs() > 0.4 || gaze_y.abs() > 0.3) {
                            draw_pill_eye(ex, ey, 4.5, 7.6, eye_rgb, true, true, is_cat);
                        } else {
                            draw_arc_smile(ex, ey, 3.3, 3.0, eye_rgb, 1.85);
                        }
                    }
                    MascotMood::Love => {
                        let hsz = 3.2 + 0.45 * phase_sin(t_sec, 5.2, 0.0).abs();
                        draw_heart(factory, rt, brush, ex, ey, hsz, 0xFF6B9A, 0.98 * alpha);
                    }
                    MascotMood::Sleepy => {
                        if let Ok(g) = factory.CreatePathGeometry() {
                            if let Ok(s) = g.Open() {
                                s.BeginFigure(Vector2::new(ex - 2.9, ey - 0.5), D2D1_FIGURE_BEGIN_HOLLOW);
                                s.AddArc(&D2D1_ARC_SEGMENT {
                                    point: Vector2::new(ex + 2.9, ey - 0.5),
                                    size: D2D_SIZE_F { width: 3.1, height: 2.0 },
                                    rotationAngle: 0.0,
                                    sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                                    arcSize: D2D1_ARC_SIZE_SMALL,
                                });
                                s.EndFigure(D2D1_FIGURE_END_OPEN);
                                if s.Close().is_ok() {
                                    brush.SetColor(&rgb_c(eye_rgb, 0.80 * alpha));
                                    rt.DrawGeometry(&g, brush, 1.45, None);
                                }
                            }
                        }
                    }
                    MascotMood::Drowsy => {
                        let lid = 0.55 + 0.12 * phase_sin(t_sec, 1.6, 0.0);
                        draw_pill_eye(ex, ey + 0.8, 4.7, 4.6 * lid + 2.0, eye_rgb, false, true, false);
                        brush.SetColor(&rgb_c(eye_rgb, 0.86 * alpha));
                        rt.DrawLine(
                            Vector2::new(ex - 2.7, ey - 0.6),
                            Vector2::new(ex + 2.7, ey - 0.6),
                            brush,
                            1.25,
                            None,
                        );
                    }
                    MascotMood::Surprised => {
                        draw_pill_eye(ex, ey - 0.3, 5.4, 8.8, eye_rgb, true, true, false);
                    }
                    MascotMood::Excited => {
                        draw_pill_eye(ex, ey - 0.3, 5.4, 9.0, eye_rgb, true, true, is_cat);
                        brush.SetColor(&rgb_c(0xFFFFFF, 0.96 * alpha));
                        rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(ex + 1.0, ey + 1.2), radiusX: 0.55, radiusY: 0.55 }, brush);
                    }
                    MascotMood::CameraOn => {
                        draw_pill_eye(ex, ey - 0.1, 5.2, 8.4, eye_rgb, true, true, false);
                        brush.SetColor(&rgb_c(0xFFFFFF, 0.50 * alpha));
                        rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(ex, ey - 0.1), radiusX: 3.1, radiusY: 4.5 }, brush, 0.8, None);
                    }
                    MascotMood::Listening => {
                        draw_pill_eye(ex, ey, 4.8, 8.2, eye_rgb, true, true, is_cat);
                    }
                    MascotMood::Wink => {
                        if idx == 0 {
                            draw_pill_eye(ex, ey, 4.6, 8.2, eye_rgb, true, true, is_cat);
                        } else {
                            draw_arc_smile(ex, ey + 0.5, 3.1, 2.4, eye_rgb, 1.85);
                        }
                    }
                    MascotMood::Curious => {
                        if idx == 0 {
                            draw_pill_eye(ex, ey + 0.4, 4.2, 6.2, eye_rgb, true, true, is_cat);
                        } else {
                            draw_pill_eye(ex, ey - 0.4, 5.2, 9.2, eye_rgb, true, true, is_cat);
                        }
                    }
                    MascotMood::Typing => {
                        draw_pill_eye(ex, ey + 0.4, 4.6, 6.8, eye_rgb, true, true, is_cat);
                    }
                    MascotMood::Coding => {
                        draw_pill_eye(ex, ey + 0.5, 4.8, 6.4, eye_rgb, true, true, is_cat);
                        brush.SetColor(&rgb_c(eye_rgb, 0.94 * alpha));
                        rt.DrawLine(
                            Vector2::new(ex - side * 2.8, ey - 3.6),
                            Vector2::new(ex + side * 2.6, ey - 4.7),
                            brush,
                            1.35,
                            None,
                        );
                        let gx = ex - 1.6 + 3.2 * (0.5 + 0.5 * phase_sin(t_sec, 6.0, 0.0));
                        brush.SetColor(&rgb_c(0xFFFFFF, 0.85 * alpha));
                        rt.DrawLine(Vector2::new(gx - 0.9, ey - 0.8), Vector2::new(gx + 0.9, ey - 0.8), brush, 0.9, None);
                    }
                    MascotMood::Focused => {
                        draw_pill_eye(ex, ey + 0.6, 4.8, 6.8, eye_rgb, true, true, is_cat);
                        brush.SetColor(&rgb_c(eye_rgb, 0.94 * alpha));
                        rt.DrawLine(
                            Vector2::new(ex - side * 2.8, ey - 3.6),
                            Vector2::new(ex + side * 2.6, ey - 4.8),
                            brush,
                            1.35,
                            None,
                        );
                    }
                    MascotMood::Straining => {
                        brush.SetColor(&rgb_c(eye_rgb, 0.96 * alpha));
                        let sx = if idx == 0 { 1.0 } else { -1.0 };
                        rt.DrawLine(Vector2::new(ex - sx * 2.6, ey - 2.5), Vector2::new(ex + sx * 2.2, ey), brush, 1.65, None);
                        rt.DrawLine(Vector2::new(ex + sx * 2.2, ey), Vector2::new(ex - sx * 2.6, ey + 2.5), brush, 1.65, None);
                    }
                    MascotMood::Dizzy => {
                        if let Ok(g) = factory.CreatePathGeometry() {
                            if let Ok(s) = g.Open() {
                                let base = t_sec * 11.0 * if idx == 0 { 1.0 } else { -1.0 };
                                for k in 0..=10 {
                                    let ang = base + k as f64 * 0.58;
                                    let rad = 0.4 + k as f32 * 0.30;
                                    let px_s = ex + ang.cos() as f32 * rad;
                                    let py_s = ey + ang.sin() as f32 * rad;
                                    if k == 0 {
                                        s.BeginFigure(Vector2::new(px_s, py_s), D2D1_FIGURE_BEGIN_HOLLOW);
                                    } else {
                                        s.AddLine(Vector2::new(px_s, py_s));
                                    }
                                }
                                s.EndFigure(D2D1_FIGURE_END_OPEN);
                                if s.Close().is_ok() {
                                    brush.SetColor(&rgb_c(eye_rgb, 0.96 * alpha));
                                    rt.DrawGeometry(&g, brush, 1.15, None);
                                }
                            }
                        }
                    }
                    MascotMood::Starry => {
                        let sr = 4.6 + 0.5 * phase_sin(t_sec, 4.4, 0.0).abs();
                        draw_four_star(factory, rt, brush, ex, ey, sr, 0xFFE99A, 0.98 * alpha);
                    }
                    MascotMood::LowBattery => {
                        draw_pill_eye(ex, ey + 0.8, 4.6, 5.6, 0xFFB5BC, false, false, false);
                        brush.SetColor(&rgb_c(0xFF6B78, 0.92 * alpha));
                        rt.DrawLine(
                            Vector2::new(ex - side * 2.4, ey - 4.2),
                            Vector2::new(ex + side * 2.8, ey - 2.4),
                            brush,
                            1.25,
                            None,
                        );
                    }
                    MascotMood::Hush => {
                        brush.SetColor(&rgb_c(eye_rgb, 0.62 * alpha));
                        rt.DrawLine(Vector2::new(ex - 2.8, ey), Vector2::new(ex + 2.8, ey), brush, 1.5, None);
                    }
                    MascotMood::Calm => {
                        if blinking {
                            draw_pill_eye(ex, ey, 5.4, 1.35, eye_rgb, false, false, false);
                        } else {
                            draw_pill_eye(ex, ey, 4.7, 8.4, eye_rgb, true, true, is_cat);
                        }
                    }
                }
            }
            match eff_mood {
                MascotMood::Straining => {
                    brush.SetColor(&rgb_c(0x5BD4FF, 0.95 * alpha));
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 11.6, cy - 3.0), radiusX: 1.4, radiusY: 2.2 }, brush);
                }
                MascotMood::Typing | MascotMood::Coding => {
                    for i in 0..3 {
                        let pulse = 0.35 + 0.65 * (0.5 + 0.5 * phase_sin(t_sec, 10.5, i as f64 * 1.1));
                        brush.SetColor(&rgb_c(eye_rgb, pulse * 0.85 * alpha));
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: Vector2::new(cx - 3.6 + i as f32 * 3.6, cy + 7.2 - pulse * 0.8),
                                radiusX: 0.95,
                                radiusY: 0.95,
                            },
                            brush,
                        );
                    }
                }
                MascotMood::Listening => {
                    let wave = 0.5 + 0.5 * phase_sin(t_sec, 8.0, 0.0);
                    brush.SetColor(&rgb_c(0x4CE4A8, (0.55 + 0.40 * wave) * alpha));
                    rt.DrawLine(Vector2::new(cx + 12.2, cy - 2.0 - wave * 1.8), Vector2::new(cx + 12.2, cy + 2.0 + wave * 1.8), brush, 1.15, None);
                    rt.DrawLine(Vector2::new(cx + 14.3, cy - 1.2 - (1.0 - wave) * 2.2), Vector2::new(cx + 14.3, cy + 1.2 + (1.0 - wave) * 2.2), brush, 1.15, None);
                }
                MascotMood::CameraOn => {
                    brush.SetColor(&rgb_c(0xFFFFFF, 0.92 * alpha));
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 11.8, cy - 5.2), radiusX: 1.9, radiusY: 1.9 }, brush);
                    brush.SetColor(&rgb_c(0x0A0A0D, 0.85 * alpha));
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 11.8, cy - 5.2), radiusX: 0.9, radiusY: 0.9 }, brush);
                }
                MascotMood::Sleepy => {
                    let drift = phase_sin(t_sec, 2.0, 0.0) * 1.2;
                    brush.SetColor(&rgb_c(eye_rgb, 0.68 * alpha));
                    rt.DrawLine(Vector2::new(cx + 10.0, cy - 7.5 + drift), Vector2::new(cx + 13.0, cy - 7.5 + drift), brush, 0.95, None);
                    rt.DrawLine(Vector2::new(cx + 13.0, cy - 7.5 + drift), Vector2::new(cx + 10.0, cy - 4.8 + drift), brush, 0.95, None);
                    rt.DrawLine(Vector2::new(cx + 10.0, cy - 4.8 + drift), Vector2::new(cx + 13.0, cy - 4.8 + drift), brush, 0.95, None);
                }
                MascotMood::Vibing => {
                    let ny = cy - 6.0 + phase_cos(t_sec, 4.8, 0.0) * (0.8 + 0.8 * beat_energy.clamp(0.0, 1.0));
                    brush.SetColor(&rgb_c(blend_rgb(glow_rgb, 0xFFFFFF, 0.45), 0.90 * alpha));
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 11.2, ny), radiusX: 1.2, radiusY: 0.95 }, brush);
                    rt.DrawLine(Vector2::new(cx + 12.2, ny), Vector2::new(cx + 12.2, ny - 3.6), brush, 0.95, None);
                }
                _ => {}
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_dot_eq(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    x: f32,
    cy: f32,
    bars: [f32; 3],
    playing: bool,
    rgb: u32,
    alpha: f32,
) {
    for col in 0..3 {
        let level = if playing {
            bars[col].clamp(0.0, 1.0) * 3.0
        } else {
            1.05
        };
        for row in 0..3 {
            let row_from_bottom = (2 - row) as f32;
            let fill = (level - row_from_bottom).clamp(0.0, 1.0);
            let dot_a = 0.18 + 0.80 * fill;
            brush.SetColor(&rgb_c(rgb, dot_a * alpha));
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2::new(x + col as f32 * 4.4, cy - 4.0 + row as f32 * 4.0),
                    radiusX: 1.45,
                    radiusY: 1.45,
                },
                brush,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_bar_waveform(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    x: f32,
    cy: f32,
    bars: [f32; 5],
    playing: bool,
    rgb: u32,
    alpha: f32,
) {
    for (i, idx) in [0usize, 1, 2, 4].into_iter().enumerate() {
        let h = if playing {
            3.2 + 11.0 * bars[idx].clamp(0.0, 1.0)
        } else {
            3.0
        };
        brush.SetColor(&rgb_c(rgb, (if playing { 0.86 } else { 0.28 }) * alpha));
        let bx = x + i as f32 * 4.0;
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bx,
                    top: cy - h * 0.5,
                    right: bx + 2.0,
                    bottom: cy + h * 0.5,
                },
                radiusX: 1.0,
                radiusY: 1.0,
            },
            brush,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_squiggle_progress(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    x0: f32,
    x1: f32,
    cy: f32,
    progress: f32,
    amp: f32,
    t_sec: f64,
    hovered: bool,
    round_stroke: Option<&ID2D1StrokeStyle>,
    accent_rgb: u32,
    ink_rgb: u32,
    alpha: f32,
) {
    let w = (x1 - x0).max(20.0);
    let p = progress.clamp(0.0, 1.0);
    let px = x0 + w * p;
    let wave_shift = (t_sec * 8.4).rem_euclid(std::f64::consts::TAU) as f32;
    let track_h = if hovered { 2.4 } else { 1.9 };
    brush.SetColor(&rgb_c(ink_rgb, 0.22 * alpha));
    rt.DrawLine(Vector2::new(px, cy), Vector2::new(x1, cy), brush, track_h, round_stroke);
    if p > 0.002 {
        if amp.abs() < 0.05 {
            brush.SetColor(&rgb_c(blend_rgb(accent_rgb, 0xFFFFFF, 0.26), 0.96 * alpha));
            rt.DrawLine(Vector2::new(x0, cy), Vector2::new(px, cy), brush, 2.2, round_stroke);
        } else if let Ok(geom) = factory.CreatePathGeometry() {
            if let Ok(sink) = geom.Open() {
                let seg_len = (px - x0).max(0.0);
                let steps = ((seg_len / 2.2).ceil() as usize).clamp(2, 180);
                for i in 0..=steps {
                    let t = i as f32 / steps as f32;
                    let xx = x0 + seg_len * t;
                    let env = (t * 8.0).min(1.0).min(((1.0 - t) * 8.0).min(1.0));
                    let yy = cy + (xx * 0.34 - wave_shift).sin() * amp * env;
                    if i == 0 {
                        sink.BeginFigure(Vector2::new(xx, yy), D2D1_FIGURE_BEGIN_HOLLOW);
                    } else {
                        sink.AddLine(Vector2::new(xx, yy));
                    }
                }
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                if sink.Close().is_ok() {
                    brush.SetColor(&rgb_c(blend_rgb(accent_rgb, 0xFFFFFF, 0.30), 0.96 * alpha));
                    rt.DrawGeometry(&geom, brush, 2.2, round_stroke);
                }
            }
        }
    }
    let thumb_h = if hovered { 6.2 } else { 5.2 };
    brush.SetColor(&rgb_c(ink_rgb, 0.98 * alpha));
    rt.FillRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: px - 2.0,
                top: cy - thumb_h,
                right: px + 2.0,
                bottom: cy + thumb_h,
            },
            radiusX: 2.0,
            radiusY: 2.0,
        },
        brush,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_ring(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    r: f32,
    thickness: f32,
    ratio: f32,
    rgb: u32,
    track_rgb: u32,
    alpha: f32,
) {
    brush.SetColor(&rgb_c(track_rgb, 0.18 * alpha));
    rt.DrawEllipse(
        &D2D1_ELLIPSE {
            point: Vector2::new(cx, cy),
            radiusX: r,
            radiusY: r,
        },
        brush,
        thickness,
        None,
    );
    let ratio = ratio.clamp(0.0, 1.0);
    if ratio <= 0.01 {
        return;
    }
    if ratio >= 0.999 {
        brush.SetColor(&rgb_c(rgb, 0.95 * alpha));
        rt.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2::new(cx, cy),
                radiusX: r,
                radiusY: r,
            },
            brush,
            thickness,
            None,
        );
        return;
    }
    let start_ang = -std::f32::consts::FRAC_PI_2;
    let end_ang = start_ang + ratio * std::f32::consts::TAU;
    let sx = cx + start_ang.cos() * r;
    let sy = cy + start_ang.sin() * r;
    let ex = cx + end_ang.cos() * r;
    let ey = cy + end_ang.sin() * r;
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            s.BeginFigure(Vector2::new(sx, sy), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2::new(ex, ey),
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if ratio > 0.5 {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            if s.Close().is_ok() {
                let stroke = factory
                    .CreateStrokeStyle(
                        &D2D1_STROKE_STYLE_PROPERTIES {
                            startCap: D2D1_CAP_STYLE_ROUND,
                            endCap: D2D1_CAP_STYLE_ROUND,
                            ..Default::default()
                        },
                        None,
                    )
                    .ok();
                brush.SetColor(&rgb_c(rgb, 0.95 * alpha));
                rt.DrawGeometry(&g, brush, thickness, stroke.as_ref());
            }
        }
    }
}

unsafe fn draw_icon_play(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    r: f32,
) {
    let ox = cx + r * 0.12;
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            s.BeginFigure(Vector2::new(ox - r * 0.56, cy - r * 0.80), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(Vector2::new(ox + r * 0.78, cy));
            s.AddLine(Vector2::new(ox - r * 0.56, cy + r * 0.80));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            if s.Close().is_ok() {
                rt.FillGeometry(&g, brush, None);
            }
        }
    }
}

unsafe fn draw_icon_pause(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    r: f32,
) {
    let bw = (r * 0.42).max(1.8);
    let bh = r * 1.56;
    let gap = r * 0.24;
    for dx in [-gap - bw, gap] {
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + dx,
                    top: cy - bh * 0.5,
                    right: cx + dx + bw,
                    bottom: cy + bh * 0.5,
                },
                radiusX: bw * 0.45,
                radiusY: bw * 0.45,
            },
            brush,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_icon_skip(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    r: f32,
    next: bool,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    let s = if next { 1.0 } else { -1.0 };
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(sk) = g.Open() {
            sk.BeginFigure(Vector2::new(cx - s * r * 0.72, cy - r * 0.72), D2D1_FIGURE_BEGIN_FILLED);
            sk.AddLine(Vector2::new(cx + s * r * 0.34, cy));
            sk.AddLine(Vector2::new(cx - s * r * 0.72, cy + r * 0.72));
            sk.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sk.Close().is_ok() {
                rt.FillGeometry(&g, brush, None);
            }
        }
    }
    rt.DrawLine(
        Vector2::new(cx + s * r * 0.58, cy - r * 0.68),
        Vector2::new(cx + s * r * 0.58, cy + r * 0.68),
        brush,
        1.55,
        round_stroke,
    );
}

unsafe fn draw_icon_speaker(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    muted: bool,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            s.BeginFigure(Vector2::new(cx - 4.8, cy - 1.7), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(Vector2::new(cx - 2.3, cy - 1.7));
            s.AddLine(Vector2::new(cx + 0.4, cy - 4.1));
            s.AddLine(Vector2::new(cx + 0.4, cy + 4.1));
            s.AddLine(Vector2::new(cx - 2.3, cy + 1.7));
            s.AddLine(Vector2::new(cx - 4.8, cy + 1.7));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            if s.Close().is_ok() {
                rt.FillGeometry(&g, brush, None);
            }
        }
    }
    if muted {
        rt.DrawLine(Vector2::new(cx + 2.4, cy - 2.1), Vector2::new(cx + 5.6, cy + 2.1), brush, 1.3, round_stroke);
        rt.DrawLine(Vector2::new(cx + 5.6, cy - 2.1), Vector2::new(cx + 2.4, cy + 2.1), brush, 1.3, round_stroke);
    } else {
        for rad in [2.6f32, 4.7f32] {
            if let Ok(g) = factory.CreatePathGeometry() {
                if let Ok(s) = g.Open() {
                    s.BeginFigure(Vector2::new(cx + 1.3 + rad * 0.42, cy - rad * 0.72), D2D1_FIGURE_BEGIN_HOLLOW);
                    s.AddArc(&D2D1_ARC_SEGMENT {
                        point: Vector2::new(cx + 1.3 + rad * 0.42, cy + rad * 0.72),
                        size: D2D_SIZE_F { width: rad, height: rad },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    s.EndFigure(D2D1_FIGURE_END_OPEN);
                    if s.Close().is_ok() {
                        rt.DrawGeometry(&g, brush, 1.15, round_stroke);
                    }
                }
            }
        }
    }
}

unsafe fn draw_icon_sun(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: 2.3, radiusY: 2.3 }, brush, 1.2, round_stroke);
    for i in 0..8 {
        let ang = i as f32 * std::f32::consts::FRAC_PI_4;
        let (s, c) = ang.sin_cos();
        rt.DrawLine(
            Vector2::new(cx + c * 3.8, cy + s * 3.8),
            Vector2::new(cx + c * 5.3, cy + s * 5.3),
            brush,
            1.15,
            round_stroke,
        );
    }
}

unsafe fn draw_icon_close(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    r: f32,
    stroke_w: f32,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    rt.DrawLine(Vector2::new(cx - r, cy - r), Vector2::new(cx + r, cy + r), brush, stroke_w, round_stroke);
    rt.DrawLine(Vector2::new(cx + r, cy - r), Vector2::new(cx - r, cy + r), brush, stroke_w, round_stroke);
}

unsafe fn draw_icon_check(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    r: f32,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            s.BeginFigure(Vector2::new(cx - r * 0.65, cy + r * 0.05), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddLine(Vector2::new(cx - r * 0.14, cy + r * 0.56));
            s.AddLine(Vector2::new(cx + r * 0.70, cy - r * 0.48));
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            if s.Close().is_ok() {
                rt.DrawGeometry(&g, brush, 1.45, round_stroke);
            }
        }
    }
}

unsafe fn draw_icon_lock(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    rt.DrawRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: cx - 4.4, top: cy - 0.6, right: cx + 4.4, bottom: cy + 5.2 },
            radiusX: 1.5,
            radiusY: 1.5,
        },
        brush,
        1.25,
        round_stroke,
    );
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            s.BeginFigure(Vector2::new(cx - 2.6, cy - 0.6), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddLine(Vector2::new(cx - 2.6, cy - 2.6));
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2::new(cx + 2.6, cy - 2.6),
                size: D2D_SIZE_F { width: 2.6, height: 2.6 },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            s.AddLine(Vector2::new(cx + 2.6, cy - 0.6));
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            if s.Close().is_ok() {
                rt.DrawGeometry(&g, brush, 1.25, round_stroke);
            }
        }
    }
    rt.FillEllipse(
        &D2D1_ELLIPSE { point: Vector2::new(cx, cy + 2.3), radiusX: 0.9, radiusY: 0.9 },
        brush,
    );
}

unsafe fn draw_icon_shot(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    let s = 4.9f32;
    let l = 2.6f32;
    for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        if let Ok(g) = factory.CreatePathGeometry() {
            if let Ok(sk) = g.Open() {
                sk.BeginFigure(Vector2::new(cx + sx * s, cy + sy * (s - l)), D2D1_FIGURE_BEGIN_HOLLOW);
                sk.AddLine(Vector2::new(cx + sx * s, cy + sy * s));
                sk.AddLine(Vector2::new(cx + sx * (s - l), cy + sy * s));
                sk.EndFigure(D2D1_FIGURE_END_OPEN);
                if sk.Close().is_ok() {
                    rt.DrawGeometry(&g, brush, 1.25, round_stroke);
                }
            }
        }
    }
    rt.FillEllipse(
        &D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: 1.5, radiusY: 1.5 },
        brush,
    );
}

unsafe fn draw_icon_studio(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
) {
    for (dx, dy) in [(-2.6f32, -2.6f32), (2.6, -2.6), (-2.6, 2.6), (2.6, 2.6)] {
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + dx - 1.85,
                    top: cy + dy - 1.85,
                    right: cx + dx + 1.85,
                    bottom: cy + dy + 1.85,
                },
                radiusX: 0.9,
                radiusY: 0.9,
            },
            brush,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_icon_doc(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    ink_rgb: u32,
    alpha: f32,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    let l = cx - 10.5;
    let r = cx + 10.5;
    let t = cy - 13.0;
    let b = cy + 13.0;
    let fold = 6.5;
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            s.BeginFigure(Vector2::new(l + 2.0, t), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(Vector2::new(r - fold, t));
            s.AddLine(Vector2::new(r, t + fold));
            s.AddLine(Vector2::new(r, b - 2.0));
            s.AddLine(Vector2::new(r - 2.0, b));
            s.AddLine(Vector2::new(l + 2.0, b));
            s.AddLine(Vector2::new(l, b - 2.0));
            s.AddLine(Vector2::new(l, t + 2.0));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            if s.Close().is_ok() {
                brush.SetColor(&rgb_c(ink_rgb, 0.08 * alpha));
                rt.FillGeometry(&g, brush, None);
                brush.SetColor(&rgb_c(ink_rgb, 0.42 * alpha));
                rt.DrawGeometry(&g, brush, 1.05, round_stroke);
            }
        }
    }
    if let Ok(fg) = factory.CreatePathGeometry() {
        if let Ok(s) = fg.Open() {
            s.BeginFigure(Vector2::new(r - fold, t), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddLine(Vector2::new(r - fold, t + fold));
            s.AddLine(Vector2::new(r, t + fold));
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            if s.Close().is_ok() {
                brush.SetColor(&rgb_c(ink_rgb, 0.36 * alpha));
                rt.DrawGeometry(&fg, brush, 0.95, round_stroke);
            }
        }
    }
}

unsafe fn draw_page_icon(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    pg: NotchPage,
    cx: f32,
    cy: f32,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    match pg {
        NotchPage::Media => {
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx - 2.3, cy + 2.3), radiusX: 1.65, radiusY: 1.3 }, brush);
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 2.2, cy + 1.4), radiusX: 1.65, radiusY: 1.3 }, brush);
            rt.DrawLine(Vector2::new(cx - 0.9, cy + 2.1), Vector2::new(cx - 0.9, cy - 3.6), brush, 1.15, round_stroke);
            rt.DrawLine(Vector2::new(cx - 0.9, cy - 3.6), Vector2::new(cx + 3.6, cy - 2.6), brush, 1.35, round_stroke);
            rt.DrawLine(Vector2::new(cx + 3.6, cy - 2.6), Vector2::new(cx + 3.6, cy + 1.2), brush, 1.15, round_stroke);
        }
        NotchPage::Shelf => {
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: cx - 4.4, top: cy - 2.2, right: cx + 4.4, bottom: cy + 3.6 }, radiusX: 1.3, radiusY: 1.3 },
                brush,
                1.15,
                round_stroke,
            );
            rt.DrawLine(Vector2::new(cx, cy - 4.4), Vector2::new(cx, cy + 0.6), brush, 1.15, round_stroke);
            rt.DrawLine(Vector2::new(cx - 1.9, cy - 1.2), Vector2::new(cx, cy + 0.8), brush, 1.15, round_stroke);
            rt.DrawLine(Vector2::new(cx + 1.9, cy - 1.2), Vector2::new(cx, cy + 0.8), brush, 1.15, round_stroke);
        }
        NotchPage::Focus => {
            rt.DrawLine(Vector2::new(cx - 1.6, cy - 4.8), Vector2::new(cx + 1.6, cy - 4.8), brush, 1.15, round_stroke);
            rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx, cy + 0.4), radiusX: 3.9, radiusY: 3.9 }, brush, 1.15, round_stroke);
            rt.DrawLine(Vector2::new(cx, cy + 0.4), Vector2::new(cx, cy - 1.8), brush, 1.15, round_stroke);
            rt.DrawLine(Vector2::new(cx, cy + 0.4), Vector2::new(cx + 1.7, cy + 1.3), brush, 1.15, round_stroke);
        }
        NotchPage::Controls => {
            rt.DrawLine(Vector2::new(cx - 4.5, cy - 2.0), Vector2::new(cx + 4.5, cy - 2.0), brush, 1.1, round_stroke);
            rt.DrawLine(Vector2::new(cx - 4.5, cy + 2.0), Vector2::new(cx + 4.5, cy + 2.0), brush, 1.1, round_stroke);
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx - 1.6, cy - 2.0), radiusX: 1.5, radiusY: 1.5 }, brush);
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 1.8, cy + 2.0), radiusX: 1.5, radiusY: 1.5 }, brush);
        }
        NotchPage::System => {
            if let Ok(g) = factory.CreatePathGeometry() {
                if let Ok(s) = g.Open() {
                    s.BeginFigure(Vector2::new(cx - 4.8, cy + 0.8), D2D1_FIGURE_BEGIN_HOLLOW);
                    s.AddLine(Vector2::new(cx - 2.4, cy + 0.8));
                    s.AddLine(Vector2::new(cx - 0.9, cy - 3.6));
                    s.AddLine(Vector2::new(cx + 1.1, cy + 3.4));
                    s.AddLine(Vector2::new(cx + 2.5, cy - 0.2));
                    s.AddLine(Vector2::new(cx + 4.8, cy - 0.2));
                    s.EndFigure(D2D1_FIGURE_END_OPEN);
                    if s.Close().is_ok() {
                        rt.DrawGeometry(&g, brush, 1.2, round_stroke);
                    }
                }
            }
        }
    }
}

unsafe fn draw_palette_icon(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    ink_rgb: u32,
    alpha: f32,
) {
    let r = 4.4f32;
    brush.SetColor(&rgb_c(ink_rgb, alpha));
    rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: r, radiusY: r }, brush, 1.1, None);
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            s.BeginFigure(Vector2::new(cx, cy - r + 0.2), D2D1_FIGURE_BEGIN_FILLED);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2::new(cx, cy + r - 0.2),
                size: D2D_SIZE_F { width: r - 0.2, height: r - 0.2 },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            if s.Close().is_ok() {
                rt.FillGeometry(&g, brush, None);
            }
        }
    }
}

unsafe fn draw_lock_icon_state(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    locked: bool,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    rt.DrawRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - 3.6,
                top: cy - 0.5,
                right: cx + 3.6,
                bottom: cy + 4.3,
            },
            radiusX: 1.2,
            radiusY: 1.2,
        },
        brush,
        1.1,
        round_stroke,
    );
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            let x_shift = if locked { 0.0 } else { -1.2 };
            s.BeginFigure(
                Vector2::new(cx - 2.2, cy - 0.5),
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            s.AddLine(Vector2::new(cx - 2.2, cy - 2.3));
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2::new(cx + 2.2, cy - 2.3),
                size: D2D_SIZE_F { width: 2.2, height: 2.2 },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            if locked {
                s.AddLine(Vector2::new(cx + 2.2, cy - 0.5));
            } else {
                s.AddLine(Vector2::new(cx + 2.2, cy - 1.5));
            }
            let _ = x_shift;
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            if s.Close().is_ok() {
                rt.DrawGeometry(&g, brush, 1.1, round_stroke);
            }
        }
    }
    if locked {
        rt.FillEllipse(
            &D2D1_ELLIPSE { point: Vector2::new(cx, cy + 1.9), radiusX: 0.8, radiusY: 0.8 },
            brush,
        );
    }
}

unsafe fn draw_pin_icon(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    active: bool,
    round_stroke: Option<&ID2D1StrokeStyle>,
) {
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            // Angled precision thumbtack silhouette
            s.BeginFigure(Vector2::new(cx - 0.6, cy - 4.4), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(Vector2::new(cx + 3.8, cy - 0.4));
            s.AddLine(Vector2::new(cx + 2.2, cy + 1.0));
            s.AddLine(Vector2::new(cx + 1.0, cy + 0.4));
            s.AddLine(Vector2::new(cx - 0.6, cy + 2.0));
            s.AddLine(Vector2::new(cx - 2.2, cy + 0.4));
            s.AddLine(Vector2::new(cx - 0.6, cy - 1.2));
            s.AddLine(Vector2::new(cx - 1.2, cy - 2.6));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            if s.Close().is_ok() {
                if active {
                    rt.FillGeometry(&g, brush, None);
                } else {
                    rt.DrawGeometry(&g, brush, 1.05, round_stroke);
                }
            }
        }
    }
    rt.DrawLine(
        Vector2::new(cx - 1.4, cy + 1.2),
        Vector2::new(cx - 3.6, cy + 3.9),
        brush,
        1.15,
        round_stroke,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_compact_content(
    factory: &ID2D1Factory,
    dwrite: &IDWriteFactory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    fmt_cache: &mut HashMap<(i32, bool, i32), IDWriteTextFormat>,
    art_cache: &mut Option<(u64, u64, ID2D1Bitmap)>,
    cache_gen: u64,
    ctx: &NotchDrawCtx<'_>,
    cr: Frect,
    alpha: f32,
    ink_rgb: u32,
    sub_rgb: u32,
    chip_bg: u32,
    glow_rgb: u32,
    st: IslandState,
    hits: &mut Vec<(Frect, HitZone)>,
    emit_hits: bool,
) {
    let ccy = cr.y + cr.h * 0.5;
    let expand_rect = Frect::new(cr.x - CONCAVE_EAR_DIP * 0.4, cr.y, cr.w + CONCAVE_EAR_DIP * 0.8, cr.h);
    let mut text = |s: &str, frect: Frect, size: f32, bold: bool, align: i32, rgb: u32, ta: f32| {
        if let Some(fmt) = get_cached_fmt(dwrite, fmt_cache, size, bold, align) {
            let wide: Vec<u16> = s.encode_utf16().collect();
            unsafe {
                brush.SetColor(&rgb_c(rgb, ta * alpha));
                rt.DrawText(&wide, &fmt, &frect.d2d(), brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            }
        }
    };
    match st {
        IslandState::Osd => {
            if let Some(o) = ctx.osd {
                let is_vol = o.kind == OsdKind::Volume;
                let fill_frac = (ctx.osd_fill_p / 100.0).clamp(0.0, 1.0);
                let disp_pct = if (ctx.osd_fill_p - f32::from(o.pct)).abs() <= 0.6 {
                    o.pct
                } else {
                    ctx.osd_fill_p.round().clamp(0.0, 100.0) as u8
                };
                unsafe {
                    brush.SetColor(&rgb_c(ink_rgb, 0.92 * alpha));
                    if is_vol {
                        draw_icon_speaker(factory, rt, brush, cr.x + 24.0, ccy, o.muted, None);
                    } else {
                        draw_icon_sun(rt, brush, cr.x + 24.0, ccy, None);
                    }
                    let tx0 = cr.x + 44.0;
                    let tx1 = cr.x + cr.w - 48.0;
                    let tw = (tx1 - tx0).max(40.0);
                    let fw = tw * fill_frac;
                    brush.SetColor(&rgb_c(chip_bg, 0.18 * alpha));
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: tx0, top: ccy - 4.0, right: tx1, bottom: ccy + 4.0 }, radiusX: 4.0, radiusY: 4.0 },
                        brush,
                    );
                    if fw > 1.0 {
                        brush.SetColor(&rgb_c(if o.muted { sub_rgb } else { blend_rgb(glow_rgb, ink_rgb, 0.50) }, 0.96 * alpha));
                        let r_fill = (fw * 0.5).min(4.0);
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: tx0, top: ccy - 4.0, right: (tx0 + fw).min(tx1), bottom: ccy + 4.0 }, radiusX: r_fill, radiusY: 4.0 },
                            brush,
                        );
                    }
                }
                text(&format!("{disp_pct}%"), Frect::new(cr.x + cr.w - 44.0, cr.y, 34.0, cr.h), 11.0, true, 2, ink_rgb, 0.96);
                if emit_hits {
                    hits.push((expand_rect, HitZone::ExpandToggle));
                }
            }
        }
        IslandState::Toast => {
            if let Some(t) = ctx.toast {
                unsafe {
                    brush.SetColor(&rgb_c(glow_rgb, 0.96 * alpha));
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cr.x + 20.0, ccy), radiusX: 4.2, radiusY: 4.2 }, brush);
                }
                text(&t.title, Frect::new(cr.x + 34.0, cr.y + 8.0, cr.w - 72.0, 20.0), 11.5, true, 0, ink_rgb, 0.96);
                text(&t.detail, Frect::new(cr.x + 34.0, cr.y + 28.0, cr.w - 72.0, 18.0), 10.0, false, 0, sub_rgb, 0.85);
                let xr = Frect::new(cr.x + cr.w - 32.0, ccy - 12.0, 24.0, 24.0);
                text("×", xr, 13.0, false, 1, sub_rgb, 0.88);
                if emit_hits {
                    hits.push((xr, HitZone::ToastDismiss));
                    hits.push((Frect::new(cr.x, cr.y, cr.w - 36.0, cr.h), HitZone::ExpandToggle));
                }
            }
        }
        IslandState::Media => {
            let art_r = Frect::new(cr.x + 12.0, ccy - 11.0, 22.0, 22.0);
            let show_media_mascot = ctx.settings.mascot != "off" && cr.w >= 190.0;
            unsafe {
                let dot_bars = [ctx.eq_bars[0], ctx.eq_bars[2], ctx.eq_bars[4]];
                draw_album_art_tile(factory, rt, brush, art_r, 6.0, ctx.media.album_art.as_deref(), art_cache, cache_gen, glow_rgb, alpha);
                if show_media_mascot {
                    draw_mascot(
                        factory, rt, brush,
                        cr.x + cr.w - 58.0,
                        ccy + 0.5,
                        &ctx.settings.mascot, glow_rgb,
                        ctx.gaze_x, ctx.gaze_y, ctx.ear_perk, ctx.eye_open, ctx.blinking, ctx.happy_smile,
                        ctx.mood, ctx.eq_time_sec, ctx.beat_energy, ctx.light_mode, alpha,
                    );
                }
                draw_dot_eq(rt, brush, cr.x + cr.w - 28.0, ccy, dot_bars, ctx.media.playing, glow_rgb, alpha);
            }
            let title_w = if show_media_mascot { cr.w - 114.0 } else { cr.w - 78.0 };
            text(&ctx.media.title, Frect::new(cr.x + 42.0, cr.y, title_w, cr.h), 10.8, true, 0, ink_rgb, 0.96);
            if emit_hits {
                hits.push((expand_rect, HitZone::ExpandToggle));
            }
        }
        IslandState::Timer => {
            let rem_s = ctx.timer_rem.map_or_else(|| "00:00".into(), format_timer_mmss);
            let ratio = ctx.timer_rem.map_or(0.0, |rem| rem.as_secs_f32() / ctx.timer_total_secs.max(1) as f32);
            unsafe {
                draw_ring(factory, rt, brush, cr.x + 22.0, ccy, 8.0, 2.0, ratio, glow_rgb, ink_rgb, alpha);
            }
            text(&rem_s, Frect::new(cr.x + 38.0, cr.y, 90.0, cr.h), 12.0, true, 0, ink_rgb, 0.96);
            let cw_tmr = if ctx.clock_text.len() > 5 { 72.0 } else { 52.0 };
            text(ctx.clock_text, Frect::new(cr.x + cr.w - cw_tmr - 14.0, cr.y, cw_tmr, cr.h), 10.5, false, 2, sub_rgb, 0.85);
            if emit_hits {
                hits.push((expand_rect, HitZone::ExpandToggle));
            }
        }
        _ => {
            if ctx.settings.mode == "split" && ctx.split_gap > 1.5 {
                // Twin floating pills: Left = reactive Mascot (+ live wave), Right = crisp Clock (+ battery dot).
                let half_w = ((cr.w - ctx.split_gap) * 0.5).max(32.0);
                let l_cx = cr.x + half_w * 0.5;
                let r_x = cr.x + half_w + ctx.split_gap;
                let dot_bars = [ctx.eq_bars[0], ctx.eq_bars[2], ctx.eq_bars[4]];
                if ctx.settings.mascot != "off" {
                    unsafe {
                        draw_mascot(
                            factory, rt, brush,
                            l_cx - if ctx.media.playing { 10.0 } else { 0.0 },
                            ccy + 0.5,
                            &ctx.settings.mascot, glow_rgb,
                            ctx.gaze_x, ctx.gaze_y, ctx.ear_perk, ctx.eye_open, ctx.blinking, ctx.happy_smile,
                            ctx.mood, ctx.eq_time_sec, ctx.beat_energy, ctx.light_mode, alpha,
                        );
                        if ctx.media.playing {
                            draw_dot_eq(rt, brush, l_cx + 12.0, ccy, dot_bars, true, glow_rgb, alpha);
                        }
                    }
                } else {
                    unsafe {
                        draw_dot_eq(rt, brush, l_cx - 6.0, ccy, dot_bars, ctx.media.playing, glow_rgb, alpha);
                    }
                }
                if ctx.settings.show_clock {
                    let clk_right_pad = if ctx.settings.show_battery && ctx.battery_pct.is_some() {
                        30.0
                    } else {
                        14.0
                    };
                    text(
                        ctx.clock_text,
                        Frect::new(r_x + 6.0, cr.y, (half_w - clk_right_pad - 6.0).max(40.0), cr.h),
                        if ctx.clock_text.len() > 5 { 10.4 } else { 11.0 },
                        true,
                        1,
                        ink_rgb,
                        0.96,
                    );
                }
                if ctx.settings.show_battery {
                    if let Some(pct) = ctx.battery_pct {
                        let dot_col = if pct <= 15 { 0xFF4757 } else { ink_rgb };
                        unsafe {
                            draw_ring(factory, rt, brush, r_x + half_w - 18.0, ccy, 5.8, 1.8, f32::from(pct) / 100.0, dot_col, ink_rgb, alpha);
                        }
                    }
                }
            } else if ctx.settings.mode == "orb" {
                // Ultra-minimal floating Companion Jewel Orb.
                if ctx.settings.mascot == "off" {
                    text(ctx.clock_text, cr, 10.6, true, 1, ink_rgb, 0.96);
                } else if ctx.settings.minimal_notch {
                    let integrated = !ctx.is_notch && ctx.settings.mascot == "cat" && ctx.expand_p < 0.15;
                    unsafe {
                        draw_mascot_ex(
                            factory, rt, brush,
                            cr.x + cr.w * 0.5, ccy + 0.5,
                            &ctx.settings.mascot, glow_rgb,
                            ctx.gaze_x, ctx.gaze_y, ctx.ear_perk, ctx.eye_open, ctx.blinking, ctx.happy_smile,
                            ctx.mood, ctx.eq_time_sec, ctx.beat_energy, ctx.light_mode, alpha,
                            integrated,
                        );
                    }
                } else {
                    let integrated = !ctx.is_notch && ctx.settings.mascot == "cat" && ctx.expand_p < 0.15;
                    unsafe {
                        draw_mascot_ex(
                            factory, rt, brush,
                            cr.x + 22.0, ccy + 0.5,
                            &ctx.settings.mascot, glow_rgb,
                            ctx.gaze_x, ctx.gaze_y, ctx.ear_perk, ctx.eye_open, ctx.blinking, ctx.happy_smile,
                            ctx.mood, ctx.eq_time_sec, ctx.beat_energy, ctx.light_mode, alpha,
                            integrated,
                        );
                    }
                    text(
                        ctx.clock_text,
                        Frect::new(cr.x + 34.0, cr.y, (cr.w - 40.0).max(36.0), cr.h),
                        if ctx.clock_text.len() > 5 { 9.8 } else { 10.2 },
                        true,
                        1,
                        ink_rgb,
                        0.92,
                    );
                }
            } else if ctx.settings.minimal_notch {
                if ctx.settings.mascot == "off" {
                    text(ctx.clock_text, cr, 11.2, true, 1, ink_rgb, 0.96);
                } else {
                    let integrated = !ctx.is_notch && ctx.settings.mascot == "cat" && ctx.expand_p < 0.15;
                    unsafe {
                        draw_mascot_ex(
                            factory, rt, brush,
                            cr.x + cr.w * 0.5, ccy + 0.5,
                            &ctx.settings.mascot, glow_rgb,
                            ctx.gaze_x, ctx.gaze_y, ctx.ear_perk, ctx.eye_open, ctx.blinking, ctx.happy_smile,
                            ctx.mood, ctx.eq_time_sec, ctx.beat_energy, ctx.light_mode, alpha,
                            integrated,
                        );
                    }
                }
            } else {
                let left_end = if ctx.settings.mascot != "off" {
                    let integrated = !ctx.is_notch && ctx.settings.mascot == "cat" && ctx.expand_p < 0.15;
                    unsafe {
                        draw_mascot_ex(
                            factory, rt, brush,
                            cr.x + 25.0, ccy + 0.5,
                            &ctx.settings.mascot, glow_rgb,
                            ctx.gaze_x, ctx.gaze_y, ctx.ear_perk, ctx.eye_open, ctx.blinking, ctx.happy_smile,
                            ctx.mood, ctx.eq_time_sec, ctx.beat_energy, ctx.light_mode, alpha,
                            integrated,
                        );
                    }
                    cr.x + 44.0
                } else {
                    cr.x + 16.0
                };
                if ctx.settings.show_clock {
                    let cw_clk = if ctx.clock_text.len() > 5 { 98.0 } else { 70.0 };
                    text(ctx.clock_text, Frect::new(left_end, cr.y, cw_clk, cr.h), 11.4, true, 0, ink_rgb, 0.96);
                }
                if ctx.settings.show_battery {
                    if let Some(pct) = ctx.battery_pct {
                        let dot_col = if pct <= 15 { 0xFF4757 } else { island_ui_accent_rgb(&ctx.settings.glow_theme, glow_rgb, ink_rgb) };
                        unsafe {
                            draw_ring(factory, rt, brush, cr.x + cr.w - 50.0, ccy, 5.8, 1.8, f32::from(pct) / 100.0, dot_col, ink_rgb, alpha);
                        }
                        text(&format!("{pct}%"), Frect::new(cr.x + cr.w - 40.0, cr.y, 30.0, cr.h), 9.6, false, 2, sub_rgb, 0.88);
                    }
                }
            }
            if emit_hits {
                hits.push((expand_rect, HitZone::ExpandToggle));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_living_notch_rt(
    factory: &ID2D1Factory,
    dwrite: &IDWriteFactory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    fmt_cache: &mut HashMap<(i32, bool, i32), IDWriteTextFormat>,
    art_cache: &mut Option<(u64, u64, ID2D1Bitmap)>,
    shelf_bmps: &mut HashMap<(String, u64), ID2D1Bitmap>,
    cache_gen: u64,
    scale: f32,
    offset_px: (f32, f32),
    ctx: &NotchDrawCtx<'_>,
    clip_px: Option<RECT>,
    round_stroke: Option<&ID2D1StrokeStyle>,
    cached_fill_geo: Option<&ID2D1PathGeometry>,
    cached_rim_geo: Option<&ID2D1PathGeometry>,
    manage_begin_end: bool,
) -> Vec<(Frect, HitZone)> {
    let mut hits = Vec::new();
    let sc = if ctx.scale_factor.is_finite() && ctx.scale_factor > 0.25 {
        ctx.scale_factor
    } else {
        1.0
    };
    let cx_px = CANVAS_W_DIP * 0.5 * scale;
    let pivot_y_px = if ctx.bottom_anchored {
        CANVAS_H_DIP * scale
    } else {
        0.0
    };
    let base_xform = Matrix3x2 {
        M11: scale * sc,
        M12: 0.0,
        M21: 0.0,
        M22: scale * sc,
        M31: cx_px * (1.0 - sc) + offset_px.0,
        M32: pivot_y_px * (1.0 - sc) + offset_px.1,
    };
    let clip_xform = Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: offset_px.0,
        M32: offset_px.1,
    };

    unsafe {
        if manage_begin_end {
            rt.BeginDraw();
        }
        rt.SetTransform(&clip_xform);
        if let Some(clip) = clip_px {
            rt.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: clip.left as f32 / scale - offset_px.0 / scale,
                    top: clip.top as f32 / scale - offset_px.1 / scale,
                    right: clip.right as f32 / scale - offset_px.0 / scale,
                    bottom: clip.bottom as f32 / scale - offset_px.1 / scale,
                },
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
        }
        rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        rt.SetTransform(&base_xform);
        if ctx.settings.mode == "auto-reveal" {
            let sx = (CANVAS_W_DIP - AUTO_REVEAL_STRIP_W_DIP) * 0.5;
            let (st_top, st_bot, bar_top, bar_bot) = if ctx.bottom_anchored {
                (
                    CANVAS_H_DIP - AUTO_REVEAL_STRIP_H_DIP,
                    CANVAS_H_DIP,
                    CANVAS_H_DIP - 4.0,
                    CANVAS_H_DIP - 1.5,
                )
            } else {
                (0.0, AUTO_REVEAL_STRIP_H_DIP, 1.5, 4.0)
            };
            brush.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.006 });
            rt.FillRectangle(
                &D2D_RECT_F {
                    left: sx,
                    top: st_top,
                    right: sx + AUTO_REVEAL_STRIP_W_DIP,
                    bottom: st_bot,
                },
                brush,
            );
            if ctx.state == IslandState::Hidden {
                let gx = (CANVAS_W_DIP - 44.0) * 0.5;
                brush.SetColor(&mono(255, 0.28));
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: gx, top: bar_top, right: gx + 44.0, bottom: bar_bot },
                        radiusX: 1.25,
                        radiusY: 1.25,
                    },
                    brush,
                );
            }
        }
    }

    let geom_rect = ctx.rect;
    let r = ctx.radius;
    let a = ctx.alpha_scale;
    let op = f32::from(ctx.settings.opacity.min(100)) / 100.0;
    let ear = CONCAVE_EAR_DIP;
    let glow_rgb = ctx.glow_rgb;

    let ink_rgb = if ctx.light_mode { 0x111111 } else { 0xF5F5F5 };
    let sub_rgb = if ctx.light_mode { 0x5E5E5E } else { 0x9A9A9A };
    let chip_bg = if ctx.light_mode { 0x000000 } else { 0xFFFFFF };
    let exp_blend = smoothstep(0.18, 0.72, ctx.expand_p.clamp(0.0, 1.0));
    let ui_accent = island_ui_accent_rgb(&ctx.settings.glow_theme, glow_rgb, ink_rgb);
    let is_mono_theme = ctx.settings.glow_theme == "mono";
    let eff_glow_rgb = if exp_blend > 0.01 && is_mono_theme {
        let neut = if ctx.light_mode { 0x808080 } else { 0x2A2A2A };
        blend_rgb(glow_rgb, neut, exp_blend)
    } else {
        glow_rgb
    };
    if a <= 0.005 {
        unsafe {
            rt.SetTransform(&clip_xform);
            if clip_px.is_some() {
                rt.PopAxisAlignedClip();
            }
            if manage_begin_end {
                let _ = rt.EndDraw(None, None);
            }
        }
        return hits;
    }

    // 1. Ambient bottom underglow + surface veil + open-top specular rim (ZERO white top line at y=0!)
    let rr = D2D1_ROUNDED_RECT { rect: geom_rect.d2d(), radiusX: r, radiusY: r };
    let is_split_active = ctx.settings.mode == "split" && ctx.split_gap > 0.8;
    let is_cat_form = !ctx.is_notch
        && !is_split_active
        && ctx.settings.mascot == "cat"
        && ctx.expand_p < 0.15
        && !matches!(ctx.state, IslandState::Osd | IslandState::Toast | IslandState::Expanded);
    let owned_fill = if cached_fill_geo.is_none() {
        if is_cat_form {
            unsafe {
                build_cat_island_fill_path(
                    factory,
                    geom_rect,
                    r,
                    ctx.ear_perk,
                    (ctx.gaze_x / CURSOR_GAZE_RANGE_X).clamp(-1.0, 1.0) * 0.9,
                )
            }
        } else if ctx.is_notch {
            unsafe { build_concave_notch_fill_path(factory, geom_rect, r, ear) }
        } else if is_split_active {
            unsafe { build_split_pills_path(factory, geom_rect, r, ctx.split_gap) }
        } else {
            None
        }
    } else {
        None
    };
    let owned_rim = if ctx.is_notch && cached_rim_geo.is_none() {
        unsafe { build_concave_notch_rim_path(factory, geom_rect, r, ear) }
    } else {
        None
    };
    let fill_geo: Option<&ID2D1PathGeometry> = cached_fill_geo.or(owned_fill.as_ref());
    let rim_geo: Option<&ID2D1PathGeometry> = cached_rim_geo.or(owned_rim.as_ref());

    unsafe {
        let aura_boost = 1.0 + 0.35 * ctx.hover_lift;
        let aura_scale = if ctx.settings.surface == "clear" { 0.35 } else { 1.0 } * aura_boost;
        let glow_cx = geom_rect.x + geom_rect.w * 0.5;
        let glow_cy = if ctx.bottom_anchored {
            geom_rect.y
        } else {
            geom_rect.y + geom_rect.h
        };
        let glow_rx = (geom_rect.w * 0.54).max(34.0);
        let expand_p_raw = ctx.expand_p.clamp(0.0, 1.0);
        let collapsed_ry = 12.0;
        let expanded_ry = if ctx.settings.surface == "obsidian" { 22.0 } else { 19.0 };
        let glow_ry = collapsed_ry + (expanded_ry - collapsed_ry) * expand_p_raw;
        if let Some(underglow) = rgrad_brush(
            rt,
            glow_cx,
            glow_cy,
            glow_rx,
            glow_ry,
            &[
                (0.0, rgb_c(eff_glow_rgb, 0.30 * a * aura_scale)),
                (0.45, rgb_c(eff_glow_rgb, 0.12 * a * aura_scale)),
                (1.0, rgb_c(eff_glow_rgb, 0.0)),
            ],
        ) {
            let ub: ID2D1Brush = underglow.into();
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2::new(glow_cx, glow_cy),
                    radiusX: glow_rx,
                    radiusY: glow_ry,
                },
                &ub,
            );
        }

        // Translucent frosted veil when backed by live GPU HostBackdropBrush; anodized neutral fallback otherwise.
        let (top_rgb, bot_rgb, base_a, rim_top_a, rim_bot_a, rim_w) = if ctx.has_live_backdrop {
            match ctx.settings.surface.as_str() {
                "adaptive" if ctx.light_mode => (0xF2F2F2u32, 0xE5E5E5u32, (0.62 + 0.18 * op).min(0.84), 0.60, 0.34, 0.9),
                "adaptive" => (blend_rgb(0x161616, eff_glow_rgb, 0.14 * (1.0 - exp_blend)), 0x0B0B0Bu32, 0.22 + 0.24 * op, 0.34, 0.16, 0.9),
                "glass" if ctx.light_mode => (0xF4F4F6u32, 0xE8E8ECu32, (0.60 + 0.18 * op).min(0.84), 0.56, 0.30, 0.9),
                "clear" if ctx.light_mode => (0xF2F2F2u32, 0xE5E5E5u32, (0.56 + 0.20 * op).min(0.80), 0.50, 0.24, 0.85),
                "clear" => (0x121212u32, 0x0A0A0Au32, 0.10 + 0.14 * op, 0.24, 0.12, 0.85),
                _ => (blend_rgb(0x161616, eff_glow_rgb, 0.18 * (1.0 - exp_blend)), 0x0C0C0Cu32, 0.14 + 0.24 * op, 0.36, 0.18, 0.9),
            }
        } else {
            match ctx.settings.surface.as_str() {
                "adaptive" if ctx.light_mode => (0xF2F2F2u32, 0xE6E6E6u32, (0.94 + 0.04 * op).min(0.98), 0.68, 0.36, 0.9),
                "adaptive" => (blend_rgb(0x121212, eff_glow_rgb, 0.16 * (1.0 - exp_blend)), 0x090909u32, (0.92 + 0.05 * op).min(0.97), 0.22, 0.12, 0.85),
                "glass" if ctx.light_mode => (0xF4F4F6u32, 0xE8E8ECu32, (0.86 + 0.08 * op).min(0.95), 0.62, 0.32, 0.9),
                "obsidian" => (0x000000u32, 0x050505u32, 0.992, 0.0, 0.14, 0.8),
                "frame" => (0x0E0E0Eu32, 0x080808u32, (0.80 + 0.14 * op).min(0.95), 0.68, 0.44, 1.05),
                "clear" if ctx.light_mode => (0xF2F2F2u32, 0xE6E6E6u32, (0.60 + 0.18 * op).min(0.80), 0.48, 0.24, 0.85),
                "clear" => (0x121212u32, 0x0A0A0Au32, (0.38 + 0.22 * op).min(0.60), 0.22, 0.12, 0.85),
                _ => (blend_rgb(0x121212, eff_glow_rgb, 0.18 * (1.0 - exp_blend)), 0x090909u32, (0.90 + 0.06 * op).min(0.96), 0.24, 0.12, 0.85),
            }
        };

        let fill_b: Option<ID2D1Brush> = vgrad_brush(
            rt,
            geom_rect.y,
            geom_rect.y + geom_rect.h,
            &[(0.0, rgb_c(top_rgb, base_a * a)), (1.0, rgb_c(bot_rgb, base_a * a))],
        )
        .map(Into::into);
        let rim_b: Option<ID2D1Brush> = if ctx.settings.surface == "obsidian" {
            // Nusa 1.1: pure jet-black OLED seamless into top bezel, subtle monochrome rim along bottom lip.
            vgrad_brush(
                rt,
                geom_rect.y,
                geom_rect.y + geom_rect.h,
                &[
                    (0.0, rgb_c(0x000000, 0.0)),
                    (0.68, rgb_c(eff_glow_rgb, 0.0)),
                    (1.0, rgb_c(blend_rgb(eff_glow_rgb, 0xFFFFFF, 0.30), 0.20 * a * aura_boost)),
                ],
            )
            .map(Into::into)
        } else {
            vgrad_brush(
                rt,
                geom_rect.y,
                geom_rect.y + geom_rect.h,
                &[
                    (0.0, rgb_c(if ctx.light_mode { 0x000000 } else { 0xFFFFFF }, if ctx.light_mode { 0.10 * a } else { rim_top_a * a })),
                    (0.55, rgb_c(if ctx.light_mode { 0x000000 } else { 0xFFFFFF }, if ctx.light_mode { 0.08 * a } else { rim_top_a * 0.45 * a })),
                    (1.0, rgb_c(if ctx.light_mode { 0x000000 } else { 0xFFFFFF }, if ctx.light_mode { 0.14 * a } else { rim_bot_a * a })),
                ],
            )
            .map(Into::into)
        };

        if let Some(geo) = fill_geo {
            if let Some(ref b) = fill_b {
                rt.FillGeometry(geo, b, None);
            } else {
                brush.SetColor(&rgb_c(top_rgb, base_a * a));
                rt.FillGeometry(geo, brush, None);
            }
            if matches!(ctx.settings.surface.as_str(), "glass" | "adaptive") && !ctx.light_mode {
                if let Some(sheen) = vgrad_brush(
                    rt,
                    geom_rect.y,
                    geom_rect.y + geom_rect.h.min(54.0),
                    &[
                        (0.0, rgb_c(0xFFFFFF, if ctx.has_live_backdrop { 0.18 } else { 0.09 } * a)),
                        (1.0, rgb_c(0xFFFFFF, 0.0)),
                    ],
                ) {
                    let sb: ID2D1Brush = sheen.into();
                    rt.FillGeometry(geo, &sb, None);
                }
            }
            // Stroke the OPEN rim geometry for concave notch; closed subtle rim for split/cat-form pills.
            if let (Some(rgeo), Some(ref rb)) = (rim_geo, &rim_b) {
                rt.DrawGeometry(rgeo, rb, rim_w, None);
            } else if is_split_active || is_cat_form {
                if let Some(ref rb) = rim_b {
                    rt.DrawGeometry(geo, rb, rim_w, None);
                }
            }
        } else {
            if let Some(ref b) = fill_b {
                rt.FillRoundedRectangle(&rr, b);
            } else {
                brush.SetColor(&rgb_c(top_rgb, base_a * a));
                rt.FillRoundedRectangle(&rr, brush);
            }
            if matches!(ctx.settings.surface.as_str(), "glass" | "adaptive") && !ctx.light_mode {
                if let Some(sheen) = vgrad_brush(
                    rt,
                    geom_rect.y,
                    geom_rect.y + geom_rect.h.min(54.0),
                    &[
                        (0.0, rgb_c(0xFFFFFF, if ctx.has_live_backdrop { 0.20 } else { 0.11 } * a)),
                        (1.0, rgb_c(0xFFFFFF, 0.0)),
                    ],
                ) {
                    let sb: ID2D1Brush = sheen.into();
                    rt.FillRoundedRectangle(&rr, &sb);
                }
            }
            if let Some(ref rb) = rim_b {
                rt.DrawRoundedRectangle(&rr, rb, rim_w, None);
            }
        }
    }

    // 2. Smooth phase-locked, ZERO-squish morph choreography (ZERO per-frame CreateLayer allocs!).
    let morph_t = ctx.expand_p.clamp(0.0, 1.0);
    let compact_a = a * (1.0 - smoothstep(0.04, 0.36, morph_t));
    let exp_a = a * smoothstep(0.52, 0.92, morph_t);
    let push_expanded_hits = ctx.state == IslandState::Expanded && exp_a >= 0.45;
    let is_morphing = morph_t > 0.005 && morph_t < 0.995;

    let morph_clipped = if is_morphing {
        unsafe {
            rt.PushAxisAlignedClip(&geom_rect.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        true
    } else {
        false
    };

    // Draw compact content smoothly during both idle AND expand/collapse transitions.
    if compact_a > 0.02 {
        let osd_t = ctx.osd_p.clamp(0.0, 1.0);
        if osd_t > 0.01 && ctx.osd.is_some() {
            let mut clipped_osd = false;
            if !is_morphing {
                unsafe {
                    rt.PushAxisAlignedClip(&geom_rect.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                clipped_osd = true;
            }
            let under_st = if ctx.compact_state == IslandState::Osd {
                IslandState::Idle
            } else {
                ctx.compact_state
            };
            let base_a = compact_a * (1.0 - smoothstep(0.0, 0.52, osd_t));
            if base_a > 0.02 {
                let (bw_t, bh_t, _, by_t) = island_target_geom_for_pos_clock(
                    &ctx.settings.mode,
                    under_st,
                    f32::from(ctx.settings.height_px),
                    ctx.settings.minimal_notch,
                    ctx.bottom_anchored,
                    ctx.settings.clock_24h,
                );
                let br = Frect::new((CANVAS_W_DIP - bw_t) * 0.5, by_t, bw_t, bh_t);
                let s_base = 0.94 + 0.06 * (1.0 - osd_t);
                let bcx = br.x + br.w * 0.5;
                let bcy = br.y + br.h * 0.5;
                let bxform = Matrix3x2 {
                    M11: s_base * base_xform.M11,
                    M12: 0.0,
                    M21: 0.0,
                    M22: s_base * base_xform.M22,
                    M31: bcx * (1.0 - s_base) * base_xform.M11 + base_xform.M31,
                    M32: bcy * (1.0 - s_base) * base_xform.M22 + base_xform.M32,
                };
                unsafe { rt.SetTransform(&bxform); }
                draw_compact_content(
                    factory, dwrite, rt, brush, fmt_cache, art_cache, cache_gen, ctx, br, base_a,
                    ink_rgb, sub_rgb, chip_bg, glow_rgb, under_st, &mut hits, false,
                );
                unsafe { rt.SetTransform(&base_xform); }
            }
            let osd_a = compact_a * smoothstep(0.22, 0.85, osd_t);
            if osd_a > 0.02 {
                let (ow, oh, _, oy) = island_target_geom_for_pos_clock(
                    &ctx.settings.mode,
                    IslandState::Osd,
                    f32::from(ctx.settings.height_px),
                    ctx.settings.minimal_notch,
                    ctx.bottom_anchored,
                    ctx.settings.clock_24h,
                );
                let or = Frect::new((CANVAS_W_DIP - ow) * 0.5, oy, ow, oh);
                let s_osd = 0.94 + 0.06 * osd_t;
                let ocx = or.x + or.w * 0.5;
                let ocy = or.y + or.h * 0.5;
                let oxform = Matrix3x2 {
                    M11: s_osd * base_xform.M11,
                    M12: 0.0,
                    M21: 0.0,
                    M22: s_osd * base_xform.M22,
                    M31: ocx * (1.0 - s_osd) * base_xform.M11 + base_xform.M31,
                    M32: ocy * (1.0 - s_osd) * base_xform.M22 + base_xform.M32,
                };
                unsafe { rt.SetTransform(&oxform); }
                draw_compact_content(
                    factory, dwrite, rt, brush, fmt_cache, art_cache, cache_gen, ctx, or, osd_a,
                    ink_rgb, sub_rgb, chip_bg, glow_rgb, IslandState::Osd, &mut hits,
                    ctx.state != IslandState::Expanded,
                );
                unsafe { rt.SetTransform(&base_xform); }
            }
            if clipped_osd {
                unsafe { rt.PopAxisAlignedClip(); }
            }
        } else {
            let st_compact = if ctx.state == IslandState::Expanded {
                ctx.compact_state
            } else {
                ctx.state
            };
            let (cw, ch, _, cy_t) = island_target_geom_for_pos_clock(
                &ctx.settings.mode,
                st_compact,
                f32::from(ctx.settings.height_px),
                ctx.settings.minimal_notch,
                ctx.bottom_anchored,
                ctx.settings.clock_24h,
            );
            let cr = if is_morphing {
                Frect::new((CANVAS_W_DIP - cw) * 0.5, cy_t, cw, ch)
            } else {
                geom_rect
            };
            let s_compact = 0.94 + 0.06 * (1.0 - morph_t);
            if is_morphing {
                let ccx = cr.x + cr.w * 0.5;
                let ccy = cr.y + cr.h * 0.5;
                let compact_xform = Matrix3x2 {
                    M11: s_compact * base_xform.M11,
                    M12: 0.0,
                    M21: 0.0,
                    M22: s_compact * base_xform.M22,
                    M31: ccx * (1.0 - s_compact) * base_xform.M11 + base_xform.M31,
                    M32: ccy * (1.0 - s_compact) * base_xform.M22 + base_xform.M32,
                };
                unsafe { rt.SetTransform(&compact_xform); }
            }
            draw_compact_content(
                factory, dwrite, rt, brush, fmt_cache, art_cache, cache_gen, ctx, cr, compact_a,
                ink_rgb, sub_rgb, chip_bg, glow_rgb, st_compact, &mut hits,
                ctx.state != IslandState::Expanded,
            );
            if is_morphing {
                unsafe { rt.SetTransform(&base_xform); }
            }
        }
    }

    // Draw frameless expanded 5-page hub with gentle scale + Y-glide (NEVER squishes to 56%!).
    if exp_a > 0.02 {
        let ease = smoothstep(0.45, 1.0, morph_t);
        let s_inner = 0.93 + 0.07 * ease;
        let y_glide = if ctx.bottom_anchored {
            7.0 * (1.0 - ease)
        } else {
            -7.0 * (1.0 - ease)
        };
        let rect = Frect::new((CANVAS_W_DIP - EXP_W) * 0.5, geom_rect.y, EXP_W, EXP_H);
        let cx_e = rect.x + rect.w * 0.5;
        let cy_e = rect.y + rect.h * 0.44;
        let inner_xform = Matrix3x2 {
            M11: s_inner,
            M12: 0.0,
            M21: 0.0,
            M22: s_inner,
            M31: cx_e * (1.0 - s_inner),
            M32: cy_e * (1.0 - s_inner) + y_glide,
        };
        unsafe {
            let combined = Matrix3x2 {
                M11: inner_xform.M11 * base_xform.M11,
                M12: 0.0,
                M21: 0.0,
                M22: inner_xform.M22 * base_xform.M22,
                M31: inner_xform.M31 * base_xform.M11 + base_xform.M31,
                M32: inner_xform.M32 * base_xform.M22 + base_xform.M32,
            };
            rt.SetTransform(&combined);
        }

        let mut text = |s: &str, frect: Frect, size: f32, bold: bool, align: i32, rgb: u32, ta: f32| {
            if let Some(fmt) = get_cached_fmt(dwrite, fmt_cache, size, bold, align) {
                let wide: Vec<u16> = s.encode_utf16().collect();
                unsafe {
                    brush.SetColor(&rgb_c(rgb, ta * exp_a));
                    rt.DrawText(&wide, &fmt, &frect.d2d(), brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
            }
        };

        // Studio-grade monochrome header: micro-label left, date·clock·battery center, precision icon controls right.
        let top_y = rect.y + 10.0;
        let hdr_h = 22.0;
        let card_fill_a = if ctx.light_mode { 0.045 } else { 0.048 };
        let card_rim_a = if ctx.light_mode { 0.10 } else { 0.09 };
        let page_title = ctx.page.title();
        if !page_title.is_empty() {
            text(page_title, Frect::new(rect.x + 22.0, top_y, 96.0, hdr_h), 8.2, true, 0, sub_rgb, 0.72);
        }
        let hdr_rect = Frect::new(rect.x + 122.0, top_y, rect.w - 244.0, hdr_h);
        let hdr_text = format!("{} · {}", ctx.date_label, ctx.clock_text);
        if let Some(pct) = ctx.battery_pct {
            let pct_s = format!("{pct}%");
            let est_dt_w = (hdr_text.chars().count() as f32 * 4.55).clamp(58.0, 118.0);
            let est_bat_w = 16.0 + 4.0 + (pct_s.len() as f32 * 4.8);
            let total_w = est_dt_w + 13.0 + est_bat_w;
            let gx = (rect.x + rect.w * 0.5 - total_w * 0.5).max(hdr_rect.x);
            text(&hdr_text, Frect::new(gx, top_y, est_dt_w + 4.0, hdr_h), 9.6, true, 0, ink_rgb, 0.90);
            unsafe {
                brush.SetColor(&rgb_c(sub_rgb, 0.52 * exp_a));
                rt.FillEllipse(
                    &D2D1_ELLIPSE { point: Vector2::new(gx + est_dt_w + 5.5, top_y + hdr_h * 0.5), radiusX: 1.1, radiusY: 1.1 },
                    brush,
                );
                let bat_col = if pct <= 15 { 0xFF4757 } else { ui_accent };
                draw_ring(
                    factory,
                    rt,
                    brush,
                    gx + est_dt_w + 17.5,
                    top_y + hdr_h * 0.5,
                    5.4,
                    1.65,
                    f32::from(pct) / 100.0,
                    bat_col,
                    ink_rgb,
                    exp_a,
                );
            }
            text(&pct_s, Frect::new(gx + est_dt_w + 27.5, top_y, 34.0, hdr_h), 8.8, false, 0, sub_rgb, 0.78);
        } else {
            text(&hdr_text, hdr_rect, 9.6, true, 1, ink_rgb, 0.90);
        }

        // Right ghost circular icon controls (22x22, close × shown ONLY when pinned).
        let ctrl_a = if ctx.hover_lift > 0.5 || ctx.pinned { 0.78 } else { 0.44 };
        let locked = ctx.settings.position_locked;
        let pal_r = Frect::new(rect.x + rect.w - if ctx.pinned { 109.0 } else { 87.0 }, top_y, 22.0, 22.0);
        let lock_r = Frect::new(rect.x + rect.w - if ctx.pinned { 84.0 } else { 62.0 }, top_y, 22.0, 22.0);
        let pin_r = Frect::new(rect.x + rect.w - if ctx.pinned { 59.0 } else { 37.0 }, top_y, 22.0, 22.0);
        unsafe {
            if ctx.hover_zone == HitZone::CycleGlow {
                brush.SetColor(&rgb_c(chip_bg, 0.12 * exp_a));
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(pal_r.x + 11.0, pal_r.y + 11.0), radiusX: 10.0, radiusY: 10.0 }, brush);
            }
            draw_palette_icon(factory, rt, brush, pal_r.x + 11.0, pal_r.y + 11.0, ink_rgb, ctrl_a * exp_a);
            if locked || ctx.hover_zone == HitZone::LockToggle {
                brush.SetColor(&rgb_c(chip_bg, (if locked { 0.16 } else { 0.11 }) * exp_a));
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(lock_r.x + 11.0, lock_r.y + 11.0), radiusX: 10.0, radiusY: 10.0 }, brush);
            }
            brush.SetColor(&rgb_c(if locked { ui_accent } else { ink_rgb }, (if locked { 0.94 } else { ctrl_a }) * exp_a));
            draw_lock_icon_state(factory, rt, brush, lock_r.x + 11.0, lock_r.y + 11.0, locked, round_stroke);
            if ctx.pinned || ctx.hover_zone == HitZone::PinToggle {
                brush.SetColor(&rgb_c(chip_bg, (if ctx.pinned { 0.16 } else { 0.11 }) * exp_a));
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(pin_r.x + 11.0, pin_r.y + 11.0), radiusX: 10.0, radiusY: 10.0 }, brush);
            }
            brush.SetColor(&rgb_c(ink_rgb, (if ctx.pinned { 0.94 } else { ctrl_a }) * exp_a));
            draw_pin_icon(factory, rt, brush, pin_r.x + 11.0, pin_r.y + 11.0, ctx.pinned, round_stroke);
        }
        if push_expanded_hits {
            hits.push((pal_r, HitZone::CycleGlow));
            hits.push((lock_r, HitZone::LockToggle));
            hits.push((pin_r, HitZone::PinToggle));
        }
        if ctx.pinned {
            let cls_r = Frect::new(rect.x + rect.w - 34.0, top_y, 22.0, 22.0);
            unsafe {
                if ctx.hover_zone == HitZone::Collapse {
                    brush.SetColor(&rgb_c(chip_bg, 0.14 * exp_a));
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cls_r.x + 11.0, cls_r.y + 11.0), radiusX: 10.0, radiusY: 10.0 }, brush);
                }
                brush.SetColor(&rgb_c(ink_rgb, (if ctx.hover_zone == HitZone::Collapse { 0.98 } else { ctrl_a }) * exp_a));
                draw_icon_close(rt, brush, cls_r.x + 11.0, cls_r.y + 11.0, 3.6, 1.35, round_stroke);
            }
            if push_expanded_hits {
                hits.push((cls_r, HitZone::Collapse));
            }
        }

        // Body content with smooth horizontal `page_slide`
        let bx = rect.x + 22.0 + ctx.page_slide;
        let by = rect.y + 36.0;
        let bw = rect.w - 44.0;
        let bh = rect.h - 76.0;
        let mut content_hits: Vec<(Frect, HitZone)> = Vec::new();
        let bx_hit = rect.x + 22.0;

        match ctx.page {
            NotchPage::Media => {
                let art_r = Frect::new(bx, by + 2.0, 66.0, 66.0);
                unsafe {
                    draw_album_art_tile(factory, rt, brush, art_r, 12.0, ctx.media.album_art.as_deref(), art_cache, cache_gen, ink_rgb, exp_a);
                }
                let tx0 = bx + 80.0;
                let tw = (bw - 110.0).max(60.0);
                let title = if !ctx.media.title.is_empty() {
                    ctx.media.title.as_str()
                } else {
                    "No Media Playing"
                };
                let artist = if !ctx.media.artist.is_empty() {
                    ctx.media.artist.as_str()
                } else if ctx.media.active {
                    "Paused"
                } else if ctx.wallpaper_playing {
                    "Controls linked to wallpaper"
                } else {
                    "Play audio or control wallpaper"
                };
                text(title, Frect::new(tx0, by + 13.0, tw, 24.0), 14.0, true, 0, ink_rgb, 0.98);
                text(artist, Frect::new(tx0, by + 37.0, tw, 18.0), 10.2, false, 0, sub_rgb, 0.76);
                unsafe {
                    draw_bar_waveform(rt, brush, bx + bw - 16.0, by + 35.0, ctx.eq_bars, ctx.media.playing, ink_rgb, exp_a);
                }

                // Precision straight capsule scrub track + crisp circular playhead thumb.
                let sy = by + 82.0;
                let is_long = ctx.media.duration_sec >= 3600;
                let elapsed_w = if is_long { 46.0 } else { 32.0 };
                let rem_w = if is_long { 50.0 } else { 36.0 };
                let bar_pad_l = elapsed_w + 6.0;
                let bar_pad_r = rem_w + 6.0;
                let elapsed = format_mmss_secs(ctx.media.elapsed_sec);
                let rem = if ctx.media.duration_sec >= ctx.media.elapsed_sec {
                    format!("-{}", format_mmss_secs(ctx.media.duration_sec - ctx.media.elapsed_sec))
                } else {
                    "-0:00".into()
                };
                text(&elapsed, Frect::new(bx, sy - 8.0, elapsed_w, 16.0), 8.6, false, 0, sub_rgb, 0.68);
                let sx0 = bx_hit + bar_pad_l;
                let sx1 = bx_hit + bw - bar_pad_r;
                let seek_hov = matches!(ctx.hover_zone, HitZone::MediaSeek(_, _));
                unsafe {
                    draw_squiggle_progress(
                        factory,
                        rt,
                        brush,
                        bx + bar_pad_l,
                        bx + bw - bar_pad_r,
                        sy,
                        ctx.media.progress,
                        if ctx.media.playing { ctx.squiggle_amp.max(2.1) } else { 0.0 },
                        ctx.eq_time_sec,
                        seek_hov,
                        round_stroke,
                        ui_accent,
                        ink_rgb,
                        exp_a,
                    );
                }
                text(&rem, Frect::new(bx + bw - rem_w, sy - 8.0, rem_w, 16.0), 8.6, false, 2, sub_rgb, 0.68);
                content_hits.push((Frect::new(sx0 - 4.0, sy - 10.0, sx1 - sx0 + 8.0, 20.0), HitZone::MediaSeek(sx0, sx1)));

                // Tactile monochrome transport deck + sleek hairline volume capsule.
                let has_media = ctx.media.active || !ctx.media.title.is_empty();
                let ty = by + 107.0;
                let mid_x = bx + bw * 0.5;
                let prev_r = Frect::new(mid_x - 63.0, ty - 15.0, 34.0, 30.0);
                let play_r = Frect::new(mid_x - 19.0, ty - 15.0, 38.0, 30.0);
                let next_r = Frect::new(mid_x + 29.0, ty - 15.0, 34.0, 30.0);
                let is_playing = if has_media { ctx.media.playing } else { ctx.wallpaper_playing };
                let prev_hov = ctx.hover_zone == HitZone::MediaPrev;
                let play_hov = matches!(ctx.hover_zone, HitZone::MediaPlayPause | HitZone::QuickPlayPause);
                let next_hov = matches!(ctx.hover_zone, HitZone::MediaNext | HitZone::QuickNext);
                unsafe {
                    if prev_hov {
                        brush.SetColor(&rgb_c(chip_bg, 0.12 * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: prev_r.d2d(), radiusX: 15.0, radiusY: 15.0 }, brush);
                    }
                    brush.SetColor(&rgb_c(ink_rgb, if prev_hov { 1.0 } else { 0.84 } * exp_a));
                    draw_icon_skip(factory, rt, brush, prev_r.x + 17.0, prev_r.y + 15.0, 5.2, false, round_stroke);

                    let pill_fill = if ctx.light_mode { 0x141414 } else { 0xF2F2F2 };
                    let pill_fg = if ctx.light_mode { 0xF5F5F5 } else { 0x0A0A0A };
                    let p_pad = if play_hov { -1.0 } else { 0.0 };
                    let pr_draw = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: play_r.x + p_pad,
                            top: play_r.y + p_pad,
                            right: play_r.x + play_r.w - p_pad,
                            bottom: play_r.y + play_r.h - p_pad,
                        },
                        radiusX: 15.0 - p_pad,
                        radiusY: 15.0 - p_pad,
                    };
                    brush.SetColor(&rgb_c(pill_fill, if play_hov { 1.0 } else { 0.94 } * exp_a));
                    rt.FillRoundedRectangle(&pr_draw, brush);
                    brush.SetColor(&rgb_c(pill_fg, 0.98 * exp_a));
                    if is_playing {
                        draw_icon_pause(rt, brush, play_r.x + 19.0, play_r.y + 15.0, 5.2);
                    } else {
                        draw_icon_play(factory, rt, brush, play_r.x + 19.0, play_r.y + 15.0, 5.4);
                    }

                    if next_hov {
                        brush.SetColor(&rgb_c(chip_bg, 0.12 * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: next_r.d2d(), radiusX: 15.0, radiusY: 15.0 }, brush);
                    }
                    brush.SetColor(&rgb_c(ink_rgb, if next_hov { 1.0 } else { 0.84 } * exp_a));
                    draw_icon_skip(factory, rt, brush, next_r.x + 17.0, next_r.y + 15.0, 5.2, true, round_stroke);
                }
                let mid_hit_x = bx_hit + bw * 0.5;
                content_hits.push((Frect::new(mid_hit_x - 63.0, ty - 15.0, 34.0, 30.0), HitZone::MediaPrev));
                content_hits.push((
                    Frect::new(mid_hit_x - 19.0, ty - 15.0, 38.0, 30.0),
                    if has_media { HitZone::MediaPlayPause } else { HitZone::QuickPlayPause },
                ));
                content_hits.push((
                    Frect::new(mid_hit_x + 29.0, ty - 15.0, 34.0, 30.0),
                    if has_media { HitZone::MediaNext } else { HitZone::QuickNext },
                ));

                let spk_r = Frect::new(bx + bw - 28.0, ty - 14.0, 28.0, 28.0);
                let spk_hov = ctx.hover_zone == HitZone::VolumeIcon;
                unsafe {
                    if spk_hov {
                        brush.SetColor(&rgb_c(chip_bg, 0.12 * exp_a));
                        rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(spk_r.x + 14.0, spk_r.y + 14.0), radiusX: 12.0, radiusY: 12.0 }, brush);
                    }
                    brush.SetColor(&rgb_c(ink_rgb, if ctx.volume_muted { 0.38 } else { 0.86 } * exp_a));
                    draw_icon_speaker(factory, rt, brush, spk_r.x + 14.0, spk_r.y + 14.0, ctx.volume_muted, round_stroke);
                }
                content_hits.push((Frect::new(bx_hit + bw - 28.0, ty - 14.0, 28.0, 28.0), HitZone::VolumeIcon));
                if ctx.vol_slider_p > 0.02 {
                    let full_vw = 78.0f32;
                    let vw = (full_vw * ctx.vol_slider_p.clamp(0.0, 1.0)).max(8.0);
                    let vx1 = spk_r.x - 4.0;
                    let vx0 = vx1 - vw;
                    let frac = (ctx.vol_fill_p / 100.0).clamp(0.0, 1.0);
                    let fx = vx0 + vw * frac;
                    let va = exp_a * ctx.vol_slider_p.clamp(0.0, 1.0);
                    let (knob_cx, knob_r) = volume_knob_geometry(vx0, vx1, fx);
                    unsafe {
                        brush.SetColor(&rgb_c(ink_rgb, 0.15 * va));
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: vx0, top: ty - 2.5, right: vx1, bottom: ty + 2.5 }, radiusX: 2.5, radiusY: 2.5 },
                            brush,
                        );
                        if frac > 0.01 {
                            brush.SetColor(&rgb_c(ink_rgb, if ctx.volume_muted { 0.35 * va } else { 0.90 * va }));
                            rt.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: vx0, top: ty - 2.5, right: fx.max(vx0 + 5.0).min(vx1), bottom: ty + 2.5 }, radiusX: 2.5, radiusY: 2.5 },
                                brush,
                            );
                        }
                        brush.SetColor(&rgb_c(ink_rgb, 0.98 * va));
                        rt.FillEllipse(
                            &D2D1_ELLIPSE { point: Vector2::new(knob_cx, ty), radiusX: knob_r, radiusY: knob_r },
                            brush,
                        );
                    }
                    let hx1 = bx_hit + bw - 32.0;
                    let hx0 = hx1 - full_vw;
                    if ctx.vol_slider_p > 0.35 {
                        content_hits.push((Frect::new(hx0 - 4.0, ty - 12.0, full_vw + 10.0, 24.0), HitZone::VolumeSlider(hx0, hx1)));
                    }
                }
            }
            NotchPage::Shelf => {
                if !ctx.shelf_items.is_empty() {
                    let clr_r = Frect::new(bx + bw - 48.0, by, 48.0, 19.0);
                    let hov_clr = ctx.hover_zone == HitZone::ShelfClearAll;
                    unsafe {
                        brush.SetColor(&rgb_c(chip_bg, (if hov_clr { 0.14 } else { card_fill_a }) * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: clr_r.d2d(), radiusX: 9.5, radiusY: 9.5 }, brush);
                        brush.SetColor(&rgb_c(ink_rgb, (if hov_clr { 0.22 } else { card_rim_a }) * exp_a));
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: clr_r.d2d(), radiusX: 9.5, radiusY: 9.5 }, brush, 0.75, None);
                    }
                    text("Clear", clr_r, 8.2, true, 1, ink_rgb, if hov_clr { 0.98 } else { 0.72 });
                    content_hits.push((Frect::new(bx_hit + bw - 48.0, by, 48.0, 19.0), HitZone::ShelfClearAll));
                }
                let drop_r = Frect::new(bx, by + 6.0, bw, bh - 12.0);
                if ctx.shelf_items.is_empty() {
                    unsafe {
                        brush.SetColor(&rgb_c(chip_bg, card_fill_a * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: drop_r.d2d(), radiusX: 12.0, radiusY: 12.0 }, brush);
                        brush.SetColor(&rgb_c(ink_rgb, card_rim_a * exp_a));
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: drop_r.d2d(), radiusX: 12.0, radiusY: 12.0 }, brush, 0.75, None);
                        let badge_cx = drop_r.x + drop_r.w * 0.5;
                        let badge_cy = drop_r.y + 34.0;
                        brush.SetColor(&rgb_c(chip_bg, 0.08 * exp_a));
                        rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(badge_cx, badge_cy), radiusX: 15.0, radiusY: 15.0 }, brush);
                        brush.SetColor(&rgb_c(ink_rgb, 0.14 * exp_a));
                        rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(badge_cx, badge_cy), radiusX: 15.0, radiusY: 15.0 }, brush, 0.75, None);
                        brush.SetColor(&rgb_c(ink_rgb, 0.84 * exp_a));
                        draw_page_icon(factory, rt, brush, NotchPage::Shelf, badge_cx, badge_cy, round_stroke);
                    }
                    text("Drop files to hold", Frect::new(drop_r.x, drop_r.y + 56.0, drop_r.w, 20.0), 11.2, true, 1, ink_rgb, 0.92);
                    text("Click to open · Right-click to reveal", Frect::new(drop_r.x, drop_r.y + 76.0, drop_r.w, 16.0), 8.8, false, 1, sub_rgb, 0.72);
                } else {
                    let shown = ctx.shelf_items.len().min(MAX_VISIBLE_SHELF);
                    let gap = 8.0;
                    let cw = (bw - gap * (MAX_VISIBLE_SHELF as f32 - 1.0)) / MAX_VISIBLE_SHELF as f32;
                    for (i, item) in ctx.shelf_items.iter().take(shown).enumerate() {
                        let cr = Frect::new(bx + i as f32 * (cw + gap), by + 24.0, cw, 92.0);
                        let hov = ctx.hover_zone == HitZone::ShelfOpen(i) || ctx.hover_zone == HitZone::ShelfRemove(i);
                        unsafe {
                            brush.SetColor(&rgb_c(chip_bg, (if hov { 0.11 } else { card_fill_a }) * exp_a));
                            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr.d2d(), radiusX: 11.0, radiusY: 11.0 }, brush);
                            brush.SetColor(&rgb_c(ink_rgb, (if hov { 0.20 } else { card_rim_a }) * exp_a));
                            rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr.d2d(), radiusX: 11.0, radiusY: 11.0 }, brush, 0.75, None);
                            let ic_r = Frect::new(cr.x + (cr.w - 36.0) * 0.5, cr.y + 13.0, 36.0, 36.0);
                            if let Some(ref still) = item.icon {
                                let bmp = shelf_bmps.get(&(item.path.clone(), cache_gen)).cloned().or_else(|| {
                                    let created = create_d2d_bitmap(rt, still.width, still.height, &still.pixels)?;
                                    if shelf_bmps.len() > 24 {
                                        shelf_bmps.clear();
                                    }
                                    shelf_bmps.insert((item.path.clone(), cache_gen), created.clone());
                                    Some(created)
                                });
                                if let Some(bmp) = bmp {
                                    rt.DrawBitmap(&bmp, Some(&ic_r.d2d()), exp_a, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                                }
                            } else {
                                draw_icon_doc(factory, rt, brush, cr.x + cr.w * 0.5, cr.y + 31.0, ink_rgb, exp_a, round_stroke);
                                let ext = item.name.rsplit('.').next().unwrap_or("").to_ascii_uppercase();
                                let ext_short: String = ext.chars().take(4).collect();
                                if !ext_short.is_empty() && ext_short.len() < item.name.len() {
                                    text(&ext_short, Frect::new(cr.x + (cr.w - 22.0) * 0.5, cr.y + 28.0, 22.0, 12.0), 6.2, true, 1, ink_rgb, 0.68);
                                }
                            }
                        }
                        text(&item.name, Frect::new(cr.x + 5.0, cr.y + 55.0, cr.w - 10.0, 16.0), 8.4, true, 1, ink_rgb, 0.92);
                        text(&item.size_label, Frect::new(cr.x + 5.0, cr.y + 71.0, cr.w - 10.0, 14.0), 7.6, false, 1, sub_rgb, 0.68);
                        let hr = Frect::new(bx_hit + i as f32 * (cw + gap), by + 24.0, cw, 92.0);
                        content_hits.push((hr, HitZone::ShelfOpen(i)));
                        if hov {
                            let xr = Frect::new(cr.x + cr.w - 19.0, cr.y + 4.0, 15.0, 15.0);
                            unsafe {
                                brush.SetColor(&rgb_c(if ctx.light_mode { 0x141414 } else { 0x262626 }, 0.92 * exp_a));
                                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(xr.x + 7.5, xr.y + 7.5), radiusX: 7.5, radiusY: 7.5 }, brush);
                                brush.SetColor(&rgb_c(0xFFFFFF, 0.94 * exp_a));
                                draw_icon_close(rt, brush, xr.x + 7.5, xr.y + 7.5, 2.8, 1.2, round_stroke);
                            }
                            content_hits.push((Frect::new(hr.x + hr.w - 19.0, hr.y + 4.0, 15.0, 15.0), HitZone::ShelfRemove(i)));
                        }
                    }
                }
            }
            NotchPage::Focus => {
                // Precision monochrome chronometer with subtle 12-tick bezel dial.
                let ring_cx = bx + 44.0;
                let ring_cy = by + 48.0;
                let ratio = ctx.timer_rem.map_or(0.0, |rem| (rem.as_secs_f32() / ctx.timer_total_secs.max(1) as f32).clamp(0.0, 1.0));
                unsafe {
                    for ti in 0..12 {
                        let ang = ti as f32 * (std::f32::consts::TAU / 12.0) - std::f32::consts::FRAC_PI_2;
                        let (s, c) = ang.sin_cos();
                        let len = if ti % 3 == 0 { 3.2 } else { 1.8 };
                        brush.SetColor(&rgb_c(ink_rgb, (if ti % 3 == 0 { 0.28 } else { 0.14 }) * exp_a));
                        rt.DrawLine(
                            Vector2::new(ring_cx + c * (32.5 - len), ring_cy + s * (32.5 - len)),
                            Vector2::new(ring_cx + c * 32.5, ring_cy + s * 32.5),
                            brush,
                            0.9,
                            round_stroke,
                        );
                    }
                    draw_ring(
                        factory, rt, brush, ring_cx, ring_cy, 37.0, 3.0,
                        if ctx.timer_rem.is_some() { ratio } else { 0.0 },
                        ui_accent, ink_rgb, exp_a,
                    );
                }
                let t_label = ctx.timer_rem.map_or_else(|| "25:00".into(), format_timer_mmss);
                text(&t_label, Frect::new(ring_cx - 32.0, ring_cy - 13.0, 64.0, 22.0), 15.8, true, 1, ink_rgb, 0.98);
                let st_lbl = if ctx.timer_running { "RUNNING" } else if ctx.timer_rem.is_some() { "PAUSED" } else { "READY" };
                text(st_lbl, Frect::new(ring_cx - 28.0, ring_cy + 9.0, 56.0, 12.0), 7.0, true, 1, sub_rgb, 0.68);

                // Stacked tactile pill actions beside the chronometer when a timer is active.
                if ctx.timer_rem.is_some() {
                    for (idx, (dy, lbl, z)) in [
                        (21.0, if ctx.timer_running { "Pause" } else { "Resume" }, HitZone::TimerTogglePause),
                        (51.0, "Reset", HitZone::TimerReset),
                    ].into_iter().enumerate() {
                        let zr = Frect::new(bx + 94.0, by + dy, 68.0, 24.0);
                        let hov = ctx.hover_zone == z;
                        let is_primary = idx == 0;
                        unsafe {
                            if is_primary {
                                let fill_c = if ctx.light_mode { 0x141414 } else { 0xF2F2F2 };
                                brush.SetColor(&rgb_c(fill_c, (if hov { 1.0 } else { 0.90 }) * exp_a));
                                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: zr.d2d(), radiusX: 8.0, radiusY: 8.0 }, brush);
                            } else {
                                brush.SetColor(&rgb_c(chip_bg, (if hov { 0.14 } else { 0.06 }) * exp_a));
                                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: zr.d2d(), radiusX: 8.0, radiusY: 8.0 }, brush);
                                brush.SetColor(&rgb_c(ink_rgb, (if hov { 0.22 } else { card_rim_a }) * exp_a));
                                rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: zr.d2d(), radiusX: 8.0, radiusY: 8.0 }, brush, 0.75, None);
                            }
                        }
                        let fg = if is_primary {
                            if ctx.light_mode { 0xF5F5F5 } else { 0x0A0A0A }
                        } else {
                            ink_rgb
                        };
                        text(lbl, zr, 8.8, true, 1, fg, if is_primary || hov { 0.98 } else { 0.80 });
                        content_hits.push((Frect::new(bx_hit + 94.0, by + dy, 68.0, 24.0), z));
                    }
                }

                // Segmented preset selector pill well (15m | 25m | 45m).
                let pw_rect = Frect::new(bx + 4.0, by + 98.0, 158.0, 22.0);
                unsafe {
                    brush.SetColor(&rgb_c(chip_bg, card_fill_a * exp_a));
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: pw_rect.d2d(), radiusX: 8.0, radiusY: 8.0 }, brush);
                    brush.SetColor(&rgb_c(ink_rgb, card_rim_a * exp_a));
                    rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: pw_rect.d2d(), radiusX: 8.0, radiusY: 8.0 }, brush, 0.75, None);
                }
                for (i, mins) in [15u32, 25, 45].into_iter().enumerate() {
                    let sw = (pw_rect.w - 4.0) / 3.0;
                    let cr = Frect::new(pw_rect.x + 2.0 + i as f32 * sw, pw_rect.y + 2.0, sw, pw_rect.h - 4.0);
                    let hov = ctx.hover_zone == HitZone::TimerPreset(mins);
                    let active = ctx.timer_total_secs == mins * 60;
                    unsafe {
                        if active || hov {
                            brush.SetColor(&rgb_c(chip_bg, (if active { 0.14 } else { 0.08 }) * exp_a));
                            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr.d2d(), radiusX: 6.0, radiusY: 6.0 }, brush);
                        }
                    }
                    text(&format!("{mins}m"), cr, 8.4, active, 1, if active || hov { ink_rgb } else { sub_rgb }, if active || hov { 0.96 } else { 0.76 });
                    content_hits.push((Frect::new(bx_hit + 6.0 + i as f32 * sw, by + 98.0, sw, 22.0), HitZone::TimerPreset(mins)));
                }

                // Hairline vertical divider + Session Goals checklist.
                let rx = bx + 194.0;
                let rx_hit = bx_hit + 194.0;
                let rw = bw - 194.0;
                unsafe {
                    brush.SetColor(&rgb_c(ink_rgb, 0.09 * exp_a));
                    rt.DrawLine(Vector2::new(bx + 178.0, by + 10.0), Vector2::new(bx + 178.0, by + 118.0), brush, 0.75, None);
                }
                text("SESSION GOALS", Frect::new(rx, by + 10.0, rw - 54.0, 16.0), 7.8, true, 0, sub_rgb, 0.72);
                let badge_r = Frect::new(rx + rw - 48.0, by + 10.0, 48.0, 16.0);
                unsafe {
                    brush.SetColor(&rgb_c(chip_bg, 0.07 * exp_a));
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: badge_r.d2d(), radiusX: 8.0, radiusY: 8.0 }, brush);
                    brush.SetColor(&rgb_c(ink_rgb, 0.11 * exp_a));
                    rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: badge_r.d2d(), radiusX: 8.0, radiusY: 8.0 }, brush, 0.75, None);
                }
                text(&format!("{} done", ctx.sessions_done), badge_r, 7.6, true, 1, ink_rgb, 0.82);
                for (i, goal) in DEFAULT_GOALS.into_iter().enumerate() {
                    let done = ctx.goals_done[i];
                    let gy = by + 33.0 + i as f32 * 29.0;
                    let gr = Frect::new(rx, gy, rw, 26.0);
                    let hov = ctx.hover_zone == HitZone::GoalToggle(i);
                    unsafe {
                        brush.SetColor(&rgb_c(chip_bg, (if hov { 0.10 } else if done { 0.025 } else { card_fill_a }) * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: gr.d2d(), radiusX: 7.0, radiusY: 7.0 }, brush);
                        brush.SetColor(&rgb_c(ink_rgb, (if hov { 0.16 } else { 0.07 }) * exp_a));
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: gr.d2d(), radiusX: 7.0, radiusY: 7.0 }, brush, 0.75, None);
                        let circ = D2D1_ELLIPSE { point: Vector2::new(gr.x + 12.0, gr.y + 13.0), radiusX: 5.5, radiusY: 5.5 };
                        if done {
                            let ck_bg = if is_mono_theme {
                                if ctx.light_mode { 0x141414 } else { 0xF0F0F0 }
                            } else {
                                ui_accent
                            };
                            let ck_fg = if is_mono_theme {
                                if ctx.light_mode { 0xF5F5F5 } else { 0x0A0A0A }
                            } else {
                                let r_c = ((ck_bg >> 16) & 0xFF) as f32;
                                let g_c = ((ck_bg >> 8) & 0xFF) as f32;
                                let b_c = (ck_bg & 0xFF) as f32;
                                if 0.2126 * r_c + 0.7152 * g_c + 0.0722 * b_c > 155.0 { 0x0A0A0A } else { 0xFFFFFF }
                            };
                            brush.SetColor(&rgb_c(ck_bg, 0.94 * exp_a));
                            rt.FillEllipse(&circ, brush);
                            brush.SetColor(&rgb_c(ck_fg, 0.98 * exp_a));
                            draw_icon_check(factory, rt, brush, gr.x + 12.0, gr.y + 13.0, 3.8, round_stroke);
                        } else {
                            brush.SetColor(&rgb_c(ink_rgb, 0.28 * exp_a));
                            rt.DrawEllipse(&circ, brush, 1.1, None);
                        }
                    }
                    text(goal, Frect::new(gr.x + 25.0, gr.y, gr.w - 30.0, gr.h), 10.0, false, 0, if done { sub_rgb } else { ink_rgb }, if done { 0.50 } else { 0.92 });
                    content_hits.push((Frect::new(rx_hit, gy, rw, 26.0), HitZone::GoalToggle(i)));
                }
            }
            NotchPage::Controls => {
                // Architectural monochrome capsule sliders (h=26, r=10, recessed well + leading grip tick).
                let mut capsule_slider = |sy: f32, pct: u8, fill_pct: f32, muted: bool, is_vol: bool| {
                    let ch = 26.0;
                    let cap_r = Frect::new(bx, sy, bw, ch);
                    let fill_frac = (fill_pct / 100.0).clamp(0.0, 1.0);
                    let fill_w = (bw * fill_frac).max(ch);
                    let fill_end = (bx + fill_w).min(bx + bw);
                    unsafe {
                        brush.SetColor(&rgb_c(chip_bg, (if ctx.light_mode { 0.08 } else { 0.075 }) * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cap_r.d2d(), radiusX: 10.0, radiusY: 10.0 }, brush);
                        let fill_col = if muted {
                            0x4A4A4A
                        } else if !is_mono_theme {
                            ui_accent
                        } else if ctx.light_mode {
                            0x1A1A1A
                        } else {
                            0xEDEDED
                        };
                        let fg_on_fill = if muted {
                            0xEAEAEA
                        } else {
                            let r_c = ((fill_col >> 16) & 0xFF) as f32;
                            let g_c = ((fill_col >> 8) & 0xFF) as f32;
                            let b_c = (fill_col & 0xFF) as f32;
                            if 0.2126 * r_c + 0.7152 * g_c + 0.0722 * b_c > 155.0 { 0x111111 } else { 0xF5F5F5 }
                        };
                        brush.SetColor(&rgb_c(fill_col, (if muted { 0.55 } else { 0.90 }) * exp_a));
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F { left: bx, top: sy, right: fill_end, bottom: sy + ch },
                                radiusX: 10.0,
                                radiusY: 10.0,
                            },
                            brush,
                        );
                        brush.SetColor(&rgb_c(ink_rgb, card_rim_a * exp_a));
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cap_r.d2d(), radiusX: 10.0, radiusY: 10.0 }, brush, 0.75, None);
                        let ic_col = fg_on_fill;
                        if fill_w > 36.0 && !muted {
                            brush.SetColor(&rgb_c(ic_col, 0.24 * exp_a));
                            rt.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F { left: fill_end - 8.5, top: sy + 7.5, right: fill_end - 6.7, bottom: sy + ch - 7.5 },
                                    radiusX: 0.9,
                                    radiusY: 0.9,
                                },
                                brush,
                            );
                        }
                        brush.SetColor(&rgb_c(ic_col, 0.92 * exp_a));
                        if is_vol {
                            draw_icon_speaker(factory, rt, brush, bx + 15.0, sy + ch * 0.5, muted, round_stroke);
                        } else {
                            draw_icon_sun(rt, brush, bx + 15.0, sy + ch * 0.5, round_stroke);
                        }
                    }
                    let txt_col = if pct >= 88 && !muted {
                        let fill_col = if !is_mono_theme {
                            ui_accent
                        } else if ctx.light_mode {
                            0x1A1A1A
                        } else {
                            0xEDEDED
                        };
                        let r_c = ((fill_col >> 16) & 0xFF) as f32;
                        let g_c = ((fill_col >> 8) & 0xFF) as f32;
                        let b_c = (fill_col & 0xFF) as f32;
                        if 0.2126 * r_c + 0.7152 * g_c + 0.0722 * b_c > 155.0 { 0x111111 } else { 0xF5F5F5 }
                    } else {
                        ink_rgb
                    };
                    text(&format!("{pct}%"), Frect::new(bx + bw - 48.0, sy, 36.0, ch), 9.4, true, 2, txt_col, 0.88);
                    if is_vol {
                        content_hits.push((Frect::new(bx_hit, sy, 30.0, ch), HitZone::VolumeIcon));
                        content_hits.push((Frect::new(bx_hit + 30.0, sy, bw - 30.0, ch), HitZone::VolumeSlider(bx_hit, bx_hit + bw)));
                    } else {
                        content_hits.push((Frect::new(bx_hit, sy, bw, ch), HitZone::BrightnessSlider(bx_hit, bx_hit + bw)));
                    }
                };
                let mut cur_y = by + 6.0;
                if ctx.settings.show_brightness {
                    capsule_slider(cur_y, ctx.brightness_pct, ctx.brightness_fill_p, false, false);
                    cur_y += 34.0;
                }
                if ctx.settings.show_volume {
                    capsule_slider(cur_y, ctx.volume_pct, ctx.vol_fill_p, ctx.volume_muted, true);
                    cur_y += 34.0;
                }
                if !ctx.settings.show_brightness && !ctx.settings.show_volume {
                    text("Sliders hidden in Studio", Frect::new(bx, cur_y + 8.0, bw, 20.0), 9.2, false, 1, sub_rgb, 0.68);
                    cur_y += 36.0;
                }
                if ctx.settings.show_quick_actions {
                    let row_y = (cur_y + 4.0).min(by + 78.0);
                    let has_media = ctx.settings.show_media
                        && (ctx.media.active || !ctx.media.title.is_empty());
                    let is_playing = if has_media {
                        ctx.media.playing
                    } else {
                        ctx.wallpaper_playing
                    };
                    let actions: [(&str, HitZone, u8); 5] = [
                        (
                            if is_playing { "Pause" } else { "Play" },
                            if has_media { HitZone::MediaPlayPause } else { HitZone::QuickPlayPause },
                            0,
                        ),
                        (
                            "Next",
                            if has_media { HitZone::MediaNext } else { HitZone::QuickNext },
                            1,
                        ),
                        ("Lock", HitZone::QuickLock, 2),
                        ("Shot", HitZone::QuickShot, 3),
                        ("Studio", HitZone::QuickStudio, 4),
                    ];
                    let gap = 8.0;
                    let cw = (bw - gap * 4.0) / 5.0;
                    let tile_h = 46.0;
                    for (i, (lbl, z, kind)) in actions.into_iter().enumerate() {
                        let cr = Frect::new(bx + i as f32 * (cw + gap), row_y, cw, tile_h);
                        let hov = ctx.hover_zone == z;
                        unsafe {
                            brush.SetColor(&rgb_c(chip_bg, (if hov { 0.13 } else { 0.05 }) * exp_a));
                            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr.d2d(), radiusX: 10.0, radiusY: 10.0 }, brush);
                            brush.SetColor(&rgb_c(ink_rgb, (if hov { 0.22 } else { card_rim_a }) * exp_a));
                            rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr.d2d(), radiusX: 10.0, radiusY: 10.0 }, brush, 0.75, None);
                            brush.SetColor(&rgb_c(ink_rgb, (if hov { 0.98 } else { 0.84 }) * exp_a));
                            let icx = cr.x + cr.w * 0.5;
                            let icy = cr.y + 16.5;
                            match kind {
                                0 => {
                                    if is_playing { draw_icon_pause(rt, brush, icx, icy, 4.4); }
                                    else { draw_icon_play(factory, rt, brush, icx, icy, 4.6); }
                                }
                                1 => draw_icon_skip(factory, rt, brush, icx, icy, 4.4, true, round_stroke),
                                2 => draw_icon_lock(factory, rt, brush, icx, icy, round_stroke),
                                3 => draw_icon_shot(factory, rt, brush, icx, icy, round_stroke),
                                _ => draw_icon_studio(rt, brush, icx, icy),
                            }
                        }
                        text(lbl, Frect::new(cr.x, cr.y + 27.5, cr.w, 14.0), 8.4, hov, 1, if hov { ink_rgb } else { sub_rgb }, if hov { 0.98 } else { 0.80 });
                        content_hits.push((Frect::new(bx_hit + i as f32 * (cw + gap), row_y, cw, tile_h), z));
                    }
                }
            }
            NotchPage::System => {
                // Strict monochrome instrument cards + smooth Catmull-Rom cubic Bezier telemetry curve.
                let cols: [(&str, String, f32); 4] = [
                    ("CPU", format!("{:.0}%", ctx.telemetry.cpu_pct), ctx.telemetry.cpu_pct / 100.0),
                    ("GPU", if ctx.telemetry.gpu_available { format!("{:.0}%", ctx.telemetry.gpu_pct) } else { "—".into() }, ctx.telemetry.gpu_pct / 100.0),
                    ("RAM", format!("{:.0}%", ctx.telemetry.ram_pct), ctx.telemetry.ram_pct / 100.0),
                    ("NET ↓", format_bytes_short(ctx.telemetry.net_down_bps as u64), (ctx.telemetry.net_down_bps / 5_000_000.0) as f32),
                ];
                let gap = 8.0;
                let cw = (bw - gap * 3.0) / 4.0;
                for (i, (lbl, val, ratio)) in cols.into_iter().enumerate() {
                    let card_r = Frect::new(bx + i as f32 * (cw + gap), by + 3.0, cw, 54.0);
                    unsafe {
                        brush.SetColor(&rgb_c(chip_bg, card_fill_a * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: card_r.d2d(), radiusX: 10.0, radiusY: 10.0 }, brush);
                        brush.SetColor(&rgb_c(ink_rgb, card_rim_a * exp_a));
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: card_r.d2d(), radiusX: 10.0, radiusY: 10.0 }, brush, 0.75, None);
                        brush.SetColor(&rgb_c(ink_rgb, 0.12 * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: card_r.x + 10.0, top: card_r.y + 42.5, right: card_r.x + card_r.w - 10.0, bottom: card_r.y + 45.0 }, radiusX: 1.25, radiusY: 1.25 }, brush);
                        let bar_w = card_r.w - 20.0;
                        brush.SetColor(&rgb_c(ui_accent, 0.86 * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: card_r.x + 10.0, top: card_r.y + 42.5, right: card_r.x + 10.0 + (bar_w * ratio.clamp(0.05, 1.0)), bottom: card_r.y + 45.0 }, radiusX: 1.25, radiusY: 1.25 }, brush);
                    }
                    text(lbl, Frect::new(card_r.x + 10.0, card_r.y + 7.0, card_r.w - 20.0, 12.0), 7.8, true, 0, sub_rgb, 0.72);
                    text(&val, Frect::new(card_r.x + 10.0, card_r.y + 18.0, card_r.w - 20.0, 22.0), 15.2, true, 0, ink_rgb, 0.96);
                }

                // Precision sparkline telemetry card
                let sp_card = Frect::new(bx, by + 65.0, bw, 56.0);
                let px0 = sp_card.x + 12.0;
                let px1 = sp_card.x + sp_card.w - 12.0;
                let sp_top = sp_card.y + 20.0;
                let sp_bot = sp_card.y + sp_card.h - 9.0;
                unsafe {
                    brush.SetColor(&rgb_c(chip_bg, card_fill_a * exp_a));
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sp_card.d2d(), radiusX: 10.0, radiusY: 10.0 }, brush);
                    brush.SetColor(&rgb_c(ink_rgb, card_rim_a * exp_a));
                    rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sp_card.d2d(), radiusX: 10.0, radiusY: 10.0 }, brush, 0.75, None);
                    brush.SetColor(&rgb_c(ink_rgb, 0.06 * exp_a));
                    let mid_y = (sp_top + sp_bot) * 0.5;
                    rt.DrawLine(Vector2::new(px0, sp_top), Vector2::new(px1, sp_top), brush, 0.65, None);
                    rt.DrawLine(Vector2::new(px0, mid_y), Vector2::new(px1, mid_y), brush, 0.65, None);
                    rt.DrawLine(Vector2::new(px0, sp_bot), Vector2::new(px1, sp_bot), brush, 0.65, None);
                }
                text("CPU LOAD", Frect::new(sp_card.x + 12.0, sp_card.y + 5.0, 96.0, 12.0), 7.2, true, 0, sub_rgb, 0.66);
                text(&format!("{:.0}%", ctx.telemetry.cpu_pct), Frect::new(sp_card.x + sp_card.w - 48.0, sp_card.y + 5.0, 36.0, 12.0), 7.4, true, 2, ink_rgb, 0.78);
                unsafe {
                    if ctx.cpu_history.len() >= 2 {
                        let min_v = ctx.cpu_history.iter().copied().fold(100.0f32, f32::min);
                        let max_v = ctx.cpu_history.iter().copied().fold(0.0f32, f32::max);
                        let span = (max_v - min_v).max(20.0);
                        let base_v = (min_v - 4.0).max(0.0);
                        let pw = (px1 - px0).max(10.0);
                        let n = ctx.cpu_history.len();
                        let step = pw / (n - 1) as f32;
                        let pts: Vec<Vector2> = ctx
                            .cpu_history
                            .iter()
                            .enumerate()
                            .map(|(idx, &v)| {
                                let norm = ((v - base_v) / span).clamp(0.0, 1.0);
                                Vector2::new(px0 + idx as f32 * step, sp_bot - 1.0 - norm * (sp_bot - sp_top - 2.0))
                            })
                            .collect();
                        if let (Ok(line_g), Ok(area_g)) = (factory.CreatePathGeometry(), factory.CreatePathGeometry()) {
                            if let (Ok(ls), Ok(ars)) = (line_g.Open(), area_g.Open()) {
                                ls.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_HOLLOW);
                                ars.BeginFigure(Vector2::new(pts[0].X, sp_bot), D2D1_FIGURE_BEGIN_FILLED);
                                ars.AddLine(pts[0]);
                                for i in 0..(n - 1) {
                                    let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
                                    let p1 = pts[i];
                                    let p2 = pts[i + 1];
                                    let p3 = if i + 2 < n { pts[i + 2] } else { pts[n - 1] };
                                    let seg = windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                                        point1: Vector2::new(p1.X + (p2.X - p0.X) / 6.0, (p1.Y + (p2.Y - p0.Y) / 6.0).clamp(sp_top, sp_bot)),
                                        point2: Vector2::new(p2.X - (p3.X - p1.X) / 6.0, (p2.Y - (p3.Y - p1.Y) / 6.0).clamp(sp_top, sp_bot)),
                                        point3: p2,
                                    };
                                    ls.AddBezier(&seg);
                                    ars.AddBezier(&seg);
                                }
                                ars.AddLine(Vector2::new(pts[n - 1].X, sp_bot));
                                ars.EndFigure(D2D1_FIGURE_END_CLOSED);
                                ls.EndFigure(D2D1_FIGURE_END_OPEN);
                                if ars.Close().is_ok() {
                                    if let Some(gb) = vgrad_brush(
                                        rt, sp_top, sp_bot,
                                        &[(0.0, rgb_c(ui_accent, 0.16 * exp_a)), (1.0, rgb_c(ui_accent, 0.0))],
                                    ) {
                                        let b: ID2D1Brush = gb.into();
                                        rt.FillGeometry(&area_g, &b, None);
                                    }
                                }
                                if ls.Close().is_ok() {
                                    brush.SetColor(&rgb_c(ui_accent, 0.90 * exp_a));
                                    rt.DrawGeometry(&line_g, brush, 1.55, round_stroke);
                                }
                                let last = pts[n - 1];
                                brush.SetColor(&rgb_c(ui_accent, 0.22 * exp_a));
                                rt.FillEllipse(&D2D1_ELLIPSE { point: last, radiusX: 4.8, radiusY: 4.8 }, brush);
                                brush.SetColor(&rgb_c(ui_accent, 0.98 * exp_a));
                                rt.FillEllipse(&D2D1_ELLIPSE { point: last, radiusX: 2.3, radiusY: 2.3 }, brush);
                            }
                        }
                    }
                }
            }
        }
        if push_expanded_hits {
            hits.extend(content_hits);
        }

        // Morphing dot indicator pill -> full icon+label bar on hover (`dots_p`).
        let pages = visible_hub_pages(ctx.settings);
        let dp = ctx.dots_p.clamp(0.0, 1.0);
        let tab_count = pages.len().max(1);
        let bar_h = 28.0;
        let bar_y = rect.y + rect.h - 37.0;
        let compact_gap = 6.0;
        let active_dot_w = 16.0;
        let inactive_dot_w = 5.5;
        let compact_inner_w = active_dot_w + (tab_count.saturating_sub(1)) as f32 * (inactive_dot_w + compact_gap);
        let compact_w = compact_inner_w + 18.0;
        let full_w = rect.w - 36.0;
        let morph_w = compact_w + (full_w - compact_w) * dp;
        let bar_x = rect.x + (rect.w - morph_w) * 0.5;
        let morph_h = 18.0 + (bar_h - 18.0) * dp;
        let morph_y = bar_y + (bar_h - morph_h) * 0.5;
        let bar_r = Frect::new(bar_x, morph_y, morph_w, morph_h);
        unsafe {
            brush.SetColor(&rgb_c(chip_bg, (0.04 + 0.02 * dp) * exp_a));
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: bar_r.d2d(), radiusX: morph_h * 0.5, radiusY: morph_h * 0.5 },
                brush,
            );
            brush.SetColor(&rgb_c(ink_rgb, (card_rim_a * (0.65 + 0.35 * dp)) * exp_a));
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: bar_r.d2d(), radiusX: morph_h * 0.5, radiusY: morph_h * 0.5 },
                brush,
                0.75,
                None,
            );
        }
        if dp <= 0.25 {
            let dot_a = (1.0 - dp / 0.25).clamp(0.0, 1.0) * exp_a;
            let mut dx = bar_x + 9.0;
            let dy = morph_y + morph_h * 0.5;
            for pg in pages {
                let active = ctx.page == pg;
                let dw = if active { active_dot_w } else { inactive_dot_w };
                let dh = 5.5;
                let dr = Frect::new(dx, dy - dh * 0.5, dw, dh);
                unsafe {
                    brush.SetColor(&rgb_c(
                        if active { ui_accent } else { ink_rgb },
                        (if active { 0.94 } else { 0.34 }) * dot_a,
                    ));
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: dr.d2d(), radiusX: dh * 0.5, radiusY: dh * 0.5 },
                        brush,
                    );
                }
                if push_expanded_hits {
                    hits.push((Frect::new(dx - 3.0, morph_y - 3.0, dw + 6.0, morph_h + 6.0), HitZone::PageSelect(pg)));
                }
                dx += dw + compact_gap;
            }
        } else {
            let pill_a = ((dp - 0.15) / 0.85).clamp(0.0, 1.0) * exp_a;
            let inset = 2.5;
            let gap = 3.0;
            let tab_h = morph_h - inset * 2.0;
            let tab_w = (morph_w - inset * 2.0 - gap * (tab_count.saturating_sub(1)) as f32) / tab_count as f32;
            for (i, pg) in pages.into_iter().enumerate() {
                let tx = bar_x + inset + i as f32 * (tab_w + gap);
                let ty = morph_y + inset;
                let tr = Frect::new(tx, ty, tab_w, tab_h);
                let active = ctx.page == pg;
                let hov = ctx.hover_zone == HitZone::PageSelect(pg);
                let label = pg.tab_label();
                let est_lbl_w = match pg {
                    NotchPage::Media => 27.0f32,
                    NotchPage::Shelf => 22.0,
                    NotchPage::Focus => 25.0,
                    NotchPage::Controls => 36.0,
                    NotchPage::System => 31.0,
                }
                .min((tab_w - 22.0).max(16.0));
                let pair_w = 10.0 + 5.0 + est_lbl_w;
                let start_x = tr.x + ((tr.w - pair_w) * 0.5).max(5.0);
                let icon_cx = start_x + 5.0;
                let icon_cy = tr.y + tr.h * 0.5;
                unsafe {
                    if active {
                        let fill_c = if is_mono_theme {
                            0xFFFFFF
                        } else {
                            ui_accent
                        };
                        let fill_a = if is_mono_theme {
                            if ctx.light_mode { 0.88 } else { 0.14 }
                        } else {
                            0.20
                        };
                        brush.SetColor(&rgb_c(fill_c, fill_a * pill_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tr.d2d(), radiusX: 11.5, radiusY: 11.5 }, brush);
                        brush.SetColor(&rgb_c(
                            if is_mono_theme {
                                if ctx.light_mode { 0x000000 } else { 0xFFFFFF }
                            } else {
                                ui_accent
                            },
                            (if is_mono_theme { if ctx.light_mode { 0.10 } else { 0.18 } } else { 0.55 }) * pill_a,
                        ));
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tr.d2d(), radiusX: 11.5, radiusY: 11.5 }, brush, 0.75, None);
                    } else if hov {
                        brush.SetColor(&rgb_c(chip_bg, 0.08 * pill_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tr.d2d(), radiusX: 11.5, radiusY: 11.5 }, brush);
                    }
                    let fg_rgb = if active {
                        if !is_mono_theme {
                            ui_accent
                        } else if ctx.light_mode {
                            0x111111
                        } else {
                            0xFFFFFF
                        }
                    } else {
                        ink_rgb
                    };
                    let fg_a = if active { 0.98 } else if hov { 0.88 } else { 0.58 };
                    brush.SetColor(&rgb_c(fg_rgb, fg_a * pill_a));
                    draw_page_icon(factory, rt, brush, pg, icon_cx, icon_cy, round_stroke);
                }
                let lbl_rgb = if active {
                    if ctx.light_mode { 0x111111 } else { 0xFFFFFF }
                } else {
                    ink_rgb
                };
                let lbl_a = (if active { 0.98 } else if hov { 0.88 } else { 0.62 }) * (pill_a / exp_a.max(0.01));
                let lbl_x = start_x + 15.0;
                if pill_a > 0.15 {
                    text(
                        label,
                        Frect::new(lbl_x, tr.y, (tr.x + tr.w - lbl_x - 3.0).max(16.0), tr.h),
                        8.9,
                        active,
                        0,
                        lbl_rgb,
                        lbl_a,
                    );
                }
                if push_expanded_hits {
                    hits.push((tr, HitZone::PageSelect(pg)));
                }
            }
        }
    }

    unsafe {
        if morph_clipped {
            rt.PopAxisAlignedClip();
        }
        rt.SetTransform(&clip_xform);
        if clip_px.is_some() {
            rt.PopAxisAlignedClip();
        }
        if manage_begin_end {
            let _ = rt.EndDraw(None, None);
        }
    }
    hits
}

fn enum_monitors(all_monitors: bool) -> Vec<(isize, RECT, RECT, bool)> {
    struct Ctx {
        all: bool,
        list: Vec<(isize, RECT, RECT, bool)>,
    }
    unsafe extern "system" fn cb(mon: HMONITOR, _hdc: HDC, _rc: *mut RECT, lparam: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info).as_bool() {
            let primary = (info.dwFlags & 1) != 0;
            if ctx.all || primary {
                ctx.list
                    .push((mon.0 as isize, info.rcMonitor, info.rcWork, primary));
            }
        }
        true.into()
    }
    let mut ctx = Ctx {
        all: all_monitors,
        list: Vec::new(),
    };
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.list
}

fn unpack_xy(lp: LPARAM) -> (f32, f32) {
    let raw = lp.0 as i32;
    ((raw as i16) as f32, ((raw >> 16) as i16) as f32)
}

unsafe extern "system" fn top_bar_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            let mon = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            let (sx, sy) = unpack_xy(lp);
            let mut pt = POINT { x: sx as i32, y: sy as i32 };
            if !ScreenToClient(hwnd, &mut pt).as_bool() {
                return LRESULT(HTTRANSPARENT);
            }
            let dpi = dpi_for_window(hwnd).max(96) as f32;
            let lx = pt.x as f32 * 96.0 / dpi;
            let ly = pt.y as f32 * 96.0 / dpi;
            let hit = TOP_BAR_INPUT.with(|cell| {
                cell.borrow()
                    .hit_shapes
                    .iter()
                    .find(|(m, _)| *m == mon)
                    .is_some_and(|(_, shape)| point_hits_island_shape(lx, ly, *shape))
            });
            LRESULT(if hit { HTCLIENT as isize } else { HTTRANSPARENT })
        }
        WM_MOUSEMOVE => {
            let mon = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            let dpi = dpi_for_window(hwnd).max(96) as f32;
            let (px, py) = unpack_xy(lp);
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            push_event(BarEvent::MouseMove(mon, px * 96.0 / dpi, py * 96.0 / dpi));
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mon = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            push_event(BarEvent::MouseLeave(mon));
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let mon = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            let dpi = dpi_for_window(hwnd).max(96) as f32;
            let (px, py) = unpack_xy(lp);
            let alt_held = GetAsyncKeyState(i32::from(VK_MENU.0)) < 0;
            push_event(BarEvent::MouseDown(
                mon,
                px * 96.0 / dpi,
                py * 96.0 / dpi,
                alt_held,
            ));
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let mon = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            let dpi = dpi_for_window(hwnd).max(96) as f32;
            let (px, py) = unpack_xy(lp);
            push_event(BarEvent::RightDown(mon, px * 96.0 / dpi, py * 96.0 / dpi));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mon = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            let dpi = dpi_for_window(hwnd).max(96) as f32;
            let (px, py) = unpack_xy(lp);
            push_event(BarEvent::MouseUp(mon, px * 96.0 / dpi, py * 96.0 / dpi));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let mon = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            let delta = ((wp.0 >> 16) as u16) as i16 as i32;
            let shift = GetAsyncKeyState(i32::from(VK_SHIFT.0)) < 0;
            push_event(BarEvent::MouseWheel(mon, delta, shift));
            LRESULT(0)
        }
        WM_DROPFILES => {
            let mon = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            let hdrop = HDROP(wp.0 as *mut _);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut dropped = Vec::new();
            for i in 0..count.min(MAX_SHELF_ITEMS as u32) {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; len as usize + 1];
                    let got = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if got > 0 {
                        dropped.push(String::from_utf16_lossy(&buf[..got as usize]));
                    }
                }
            }
            DragFinish(hdrop);
            if !dropped.is_empty() {
                push_event(BarEvent::FilesDropped(mon, dropped));
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            push_event(BarEvent::CaptureLost);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_knob_never_panics_on_narrow_tracks() {
        // Regression (#117): the Island media volume slider animates in from an
        // 8-unit track while the knob is 9 units across. The old
        // `fx.clamp(vx0 + 4.5, vx1 - 4.5)` inverted its bounds and panicked on hover.
        for step in [0.0f32, 0.02, 0.05, 0.1, 0.115, 0.3, 1.0] {
            let vw = (78.0 * step).max(8.0);
            let vx1 = 500.0f32;
            let vx0 = vx1 - vw;
            for frac in [0.0f32, 0.5, 1.0] {
                let (cx, r) = volume_knob_geometry(vx0, vx1, vx0 + vw * frac);
                assert!((0.0..=4.5).contains(&r));
                assert!(cx >= vx0 + r - 0.001 && cx <= vx1 - r + 0.001);
            }
        }
        // Degenerate zero-width track must not panic either.
        let (cx, r) = volume_knob_geometry(10.0, 10.0, 10.0);
        assert!(r == 0.0 && cx == 10.0);
    }

    #[test]
    fn island_states_and_top_edge_hittest_work() {
        let (iw, ih, ir, iy) = island_target_geom(IslandState::Idle, 32.0, false, false, 100);
        let (mw, mh, _, _) = island_target_geom(IslandState::Media, 32.0, false, false, 100);
        let (ew, eh, er, _) = island_target_geom(IslandState::Expanded, 32.0, false, false, 100);
        assert!(iw < mw && mw < ew && ih <= mh && mh < eh && ir < er && iy > 0.0);

        let (_, _, _, ny) = island_target_geom(IslandState::Idle, 32.0, true, false, 100);
        assert_eq!(ny, 0.0, "concave notch must sit flush at y=0");
        let (min_w, _, _, _) = island_target_geom(IslandState::Idle, 32.0, true, true, 100);
        assert!(min_w < iw);

        // Floating `island` mode extends upward to y=0 so top bezel never drops hover.
        let shape_island = HitShape {
            is_auto_reveal: false,
            is_island: true,
            bottom_anchored: false,
            auto_reveal_hidden: false,
            expanded_or_hovered: false,
            rect_dip: Frect::new(262.0, 6.0, 216.0, 32.0),
            expanded_rect_dip: Frect::default(),
            canvas_w_dip: CANVAS_W_DIP,
            scale_factor: 1.0,
            extra_ear_dip: 0.0,
        };
        assert!(point_hits_island_shape(370.0, 0.0, shape_island));
        assert!(point_hits_island_shape(370.0, 18.0, shape_island));
        assert!(!point_hits_island_shape(40.0, 16.0, shape_island));
        assert!(!point_hits_island_shape(370.0, 140.0, shape_island));
    }

    #[test]
    fn auto_reveal_hit_stability_and_clean_header() {
        let strip_cx = CANVAS_W_DIP * 0.5;
        let hidden = HitShape {
            is_auto_reveal: true,
            is_island: false,
            bottom_anchored: false,
            auto_reveal_hidden: true,
            expanded_or_hovered: false,
            rect_dip: Frect::new(strip_cx - 82.0, -10.0, 164.0, 8.0),
            expanded_rect_dip: Frect::default(),
            canvas_w_dip: CANVAS_W_DIP,
            scale_factor: 1.0,
            extra_ear_dip: CONCAVE_EAR_DIP,
        };
        assert!(point_hits_island_shape(strip_cx, 4.0, hidden));
        assert!(!point_hits_island_shape(strip_cx, 20.0, hidden));
        assert!(!point_hits_island_shape(40.0, 4.0, hidden));

        let revealed = HitShape {
            auto_reveal_hidden: false,
            rect_dip: Frect::new(strip_cx - 108.0, 0.0, 216.0, 32.0),
            ..hidden
        };
        assert!(point_hits_island_shape(strip_cx, 2.0, revealed));
        assert!(point_hits_island_shape(strip_cx, 8.0, revealed));
        assert!(point_hits_island_shape(strip_cx, 24.0, revealed));

        // Collapse hit zone is ONLY the dedicated × button (never the center clock header!).
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let (factory, dwrite, rt, brush, gen) = d2d_shared::acquire().expect("d2d");
        let rt_base: ID2D1RenderTarget = rt.cast().expect("rt cast");
        let mut cache = HashMap::new();
        let mut art_cache = None;
        let mut shelf_bmps = HashMap::new();
        let dib = WidgetDib::new(CANVAS_W_DIP as i32, CANVAS_H_DIP as i32).expect("dib");
        assert!(d2d_shared::prepare_dc_target(
            &rt,
            dib.dc,
            &RECT { left: 0, top: 0, right: CANVAS_W_DIP as i32, bottom: CANVAS_H_DIP as i32 },
            1.0
        ));
        let settings = TopBarSettings { enabled: true, mode: "island".into(), ..TopBarSettings::default() };
        let media = MediaSessionInfo::default();
        let hist = VecDeque::new();
        let sample = TelemetrySample::default();
        let (tw, th, tr, ty) = island_target_geom(IslandState::Expanded, 32.0, false, false, 100);
        let ctx = NotchDrawCtx {
            rect: Frect::new((CANVAS_W_DIP - tw) * 0.5, ty, tw, th),
            radius: tr,
            scale_factor: 1.0,
            alpha_scale: 1.0,
            expand_p: 1.0,
            vol_slider_p: 0.0,
            osd_p: 0.0,
            osd_fill_p: 50.0,
            vol_fill_p: 50.0,
            dots_p: 0.0,
            hover_lift: 1.0,
            page_slide: 0.0,
            state: IslandState::Expanded,
            compact_state: IslandState::Idle,
            is_notch: false,
            bottom_anchored: false,
            has_live_backdrop: false,
            light_mode: false,
            glow_rgb: 0x6E78FF,
            settings: &settings,
            media: &media,
            toast: None,
            osd: None,
            page: NotchPage::Controls,
            timer_rem: None,
            timer_total_secs: 1500,
            timer_running: false,
            pinned: false,
            date_label: "Fri 25 Dec",
            clock_text: "16:10",
            battery_pct: Some(80),
            brightness_pct: 80,
            brightness_fill_p: 80.0,
            volume_pct: 50,
            volume_muted: false,
            wallpaper_playing: false,
            eq_time_sec: 0.0,
            eq_bars: [0.22, 0.45, 0.72, 0.48, 0.25],
            beat_energy: 0.0,
            squiggle_beat_scale: 1.0,
            squiggle_amp: 0.0,
            gaze_x: 0.0,
            gaze_y: 0.0,
            ear_perk: 0.0,
            eye_open: 1.0,
            blinking: false,
            happy_smile: false,
            mood: MascotMood::Calm,
            split_gap: 0.0,
            sessions_done: 0,
            goals_done: [false; 3],
            shelf_items: &[],
            telemetry: &sample,
            cpu_history: &hist,
            hover_zone: HitZone::None,
        };
        let hits = paint_living_notch_rt(
            &factory, &dwrite, &rt_base, &brush, &mut cache, &mut art_cache, &mut shelf_bmps, gen,
            1.0, (0.0, 0.0), &ctx, None, None, None, None, true,
        );
        // Unpinned hub keeps header clean (0 × button); pinned hub shows 1 × button.
        assert_eq!(hits.iter().filter(|(_, z)| *z == HitZone::Collapse).count(), 0);
        let mut ctx_pinned = ctx;
        ctx_pinned.pinned = true;
        let hits_p = paint_living_notch_rt(
            &factory, &dwrite, &rt_base, &brush, &mut cache, &mut art_cache, &mut shelf_bmps, gen,
            1.0, (0.0, 0.0), &ctx_pinned, None, None, None, None, true,
        );
        assert_eq!(hits_p.iter().filter(|(_, z)| *z == HitZone::Collapse).count(), 1);
    }

    #[test]
    fn collapsed_by_click_resets_after_leave_dwell() {
        let mut ctrl = TopBarController::new();
        ctrl.settings.enabled = true;
        ctrl.settings.mode = "island".into();
        ctrl.collapsed_by_click = true;
        ctrl.pointer_inside = true;
        ctrl.leave_deadline = Some(Instant::now() - Duration::from_secs(1));
        let _ = ctrl.tick(&[]);
        assert!(!ctrl.collapsed_by_click);
        assert!(!ctrl.pointer_inside);
    }

    #[test]
    fn auto_reveal_collapse_peeks_compact_pill_before_hiding() {
        let mut ctrl = TopBarController::new();
        ctrl.settings.enabled = true;
        ctrl.settings.mode = "auto-reveal".into();
        ctrl.settings.mascot = "cat".into();
        ctrl.expanded = true;
        ctrl.pointer_inside = true;
        ctrl.sync_island_targets(true);
        assert_eq!(ctrl.desired_island_state(), IslandState::Expanded);

        ctrl.leave_deadline = Some(Instant::now() - Duration::from_millis(10));
        let _ = ctrl.tick(&[]);
        assert!(!ctrl.expanded);
        assert!(!ctrl.pointer_inside);
        assert!(ctrl.auto_reveal_peek_until.is_some());
        assert_eq!(ctrl.desired_island_state(), IslandState::Idle);
        assert_eq!(ctrl.last_island_state, IslandState::Idle);

        ctrl.auto_reveal_peek_until = Some(Instant::now() - Duration::from_millis(10));
        let _ = ctrl.tick(&[]);
        assert!(ctrl.auto_reveal_peek_until.is_none());
        assert_eq!(ctrl.desired_island_state(), IslandState::Hidden);
        assert_eq!(ctrl.last_island_state, IslandState::Hidden);
    }

    #[test]
    fn spring_collapse_is_critically_damped_with_zero_overshoot() {
        let mut ctrl = TopBarController::new();
        ctrl.settings.enabled = true;
        ctrl.settings.mode = "notch".into();
        ctrl.last_compact_state = IslandState::Idle;
        let (_, idle_h, _, _) = island_target_geom_for_mode("notch", IslandState::Idle, 32.0, false);
        ctrl.expanded = true;
        ctrl.sync_island_targets(true);
        assert_eq!(ctrl.spring_expand.val, 1.0);

        ctrl.expanded = false;
        ctrl.sync_island_targets(false);
        assert_eq!(ctrl.spring_expand.target, 0.0);
        // Simulate 100 frames at 120Hz collapsing from expanded -> compact: height must NEVER crush below idle_h!
        let mut min_h = f32::INFINITY;
        for _ in 0..100 {
            let _ = ctrl.spring_h.step(1.0 / 120.0, STIFFNESS_COLLAPSE, DAMPING_COLLAPSE);
            let _ = ctrl.spring_expand.step(1.0 / 120.0, STIFFNESS_COLLAPSE, DAMPING_COLLAPSE);
            min_h = min_h.min(ctrl.spring_h.val);
        }
        assert!(min_h >= idle_h - 0.15, "collapse crushed below resting height: min_h={min_h} idle_h={idle_h}");
        assert!((ctrl.spring_h.val - idle_h).abs() < 0.25, "did not settle cleanly: h={}", ctrl.spring_h.val);
    }

    #[test]
    fn mascot_moods_and_split_mode_geom_are_distinct() {
        let (nw, _, _, ny) = island_target_geom_for_mode("notch", IslandState::Idle, 32.0, false);
        let (sw, _, _, sy) = island_target_geom_for_mode("split", IslandState::Idle, 32.0, false);
        let (ow, oh, _, oy) = island_target_geom_for_mode("orb", IslandState::Idle, 32.0, true);
        assert_eq!(ny, 0.0);
        assert!(sy > 0.0 && oy > 0.0);
        assert!(sw > nw && ow <= oh + 0.5);

        let all_moods = [
            MascotMood::Calm, MascotMood::Happy, MascotMood::Love, MascotMood::Sleepy,
            MascotMood::Surprised, MascotMood::Vibing, MascotMood::Wink, MascotMood::Curious,
            MascotMood::Focused, MascotMood::Straining, MascotMood::Starry, MascotMood::LowBattery,
            MascotMood::Hush,
        ];
        assert!(all_moods.len() >= 13);
        for m in all_moods {
            assert!(!m.as_str().is_empty());
        }
    }

    #[test]
    fn concave_rim_path_is_open_along_top_bezel() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let (factory, _, _, _, _) = d2d_shared::acquire().expect("d2d");
        let rect = Frect::new(260.0, 0.0, 220.0, 32.0);
        let fill = unsafe { build_concave_notch_fill_path(&factory, rect, 15.0, CONCAVE_EAR_DIP) }
            .expect("fill path");
        let rim = unsafe { build_concave_notch_rim_path(&factory, rect, 15.0, CONCAVE_EAR_DIP) }
            .expect("rim path");
        // Fill encloses area; open rim has strictly shorter total stroke length (no top edge line).
        let fill_len = unsafe { fill.ComputeLength(None, 0.25) }.expect("fill len");
        let rim_len = unsafe { rim.ComputeLength(None, 0.25) }.expect("rim len");
        assert!(
            rim_len + rect.w < fill_len + 2.0,
            "rim_len={rim_len} fill_len={fill_len} w={}",
            rect.w
        );
    }

    #[test]
    fn slider_pct_and_timer_format_clamp_cleanly() {
        assert_eq!(slider_pct_from_x(0.0, 10.0, 110.0, 0), 0);
        assert_eq!(slider_pct_from_x(60.0, 10.0, 110.0, 0), 50);
        assert_eq!(slider_pct_from_x(200.0, 10.0, 110.0, 10), 100);
        assert_eq!(format_timer_mmss(Duration::from_secs(14 * 60 + 5)), "14:05");
        assert_eq!(format_bytes_short(2_500_000), "2.4 MB");
    }

    #[test]
    fn living_notch_all_pages_and_modes_render_at_150_dpi() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let (factory, dwrite, rt, brush, gen) = d2d_shared::acquire().expect("d2d");
        let rt_base: ID2D1RenderTarget = rt.cast().expect("rt cast");
        let mut cache = HashMap::new();
        let mut art_cache = None;
        let mut shelf_bmps = HashMap::new();
        let scale = 1.5f32;
        let px_w = (CANVAS_W_DIP * scale).round() as i32;
        let px_h = (CANVAS_H_DIP * scale).round() as i32;
        let dib = WidgetDib::new(px_w, px_h).expect("dib");
        let settings = TopBarSettings {
            enabled: true,
            mode: "notch".into(),
            surface: "adaptive".into(),
            mascot: "cat".into(),
            glow_theme: "auto".into(),
            minimal_notch: false,
            ..TopBarSettings::default()
        };
        let media = MediaSessionInfo {
            active: true,
            playing: true,
            title: "Seaside Line".into(),
            artist: "Aoi Harbor".into(),
            progress: 0.42,
            elapsed_sec: 104,
            duration_sec: 218,
            album_art: None,
            ..MediaSessionInfo::default()
        };
        let cpu_hist: VecDeque<f32> = [18.0, 24.0, 32.0, 29.0, 44.0, 39.0, 35.0].into();
        let sample = TelemetrySample {
            cpu_pct: 35.0,
            ram_pct: 64.0,
            gpu_available: true,
            gpu_pct: 22.0,
            net_down_bps: 1_800_000.0,
            ..Default::default()
        };
        let shelf = [ShelfItem {
            path: "C:\\demo\\poster.png".into(),
            name: "poster.png".into(),
            size_label: "1.8 MB".into(),
            icon: None,
        }];
        let out_dir = std::env::var("LITEWALL_NOTCH_AUDIT").ok();
        let save = |name: &str, dib: &WidgetDib| {
            if let Some(ref d) = out_dir {
                let _ = std::fs::create_dir_all(d);
                let p = Path::new(d).join(name);
                let _ = crate::imaging::save_png_from_bgra(
                    &dib.copy_bgra(),
                    dib.width as u32,
                    dib.height as u32,
                    &p,
                    dib.width as u32,
                    dib.height as u32,
                );
            }
        };

        for (st, pg, light, name, mode_id, mood, sg) in [
            (IslandState::Idle, NotchPage::Media, false, "notch-idle-cat.png", "notch", MascotMood::Calm, 0.0),
            (IslandState::Idle, NotchPage::Media, false, "split-idle-twin.png", "split", MascotMood::Love, SPLIT_GAP_IDLE_DIP),
            (IslandState::Idle, NotchPage::Media, false, "orb-idle-starry.png", "orb", MascotMood::Starry, 0.0),
            (IslandState::Media, NotchPage::Media, false, "notch-media-compact.png", "notch", MascotMood::Vibing, 0.0),
            (IslandState::Expanded, NotchPage::Media, false, "notch-p0-media.png", "notch", MascotMood::Happy, 0.0),
            (IslandState::Expanded, NotchPage::Media, true, "notch-p0-media-light.png", "notch", MascotMood::Happy, 0.0),
            (IslandState::Expanded, NotchPage::Shelf, false, "notch-p1-shelf.png", "notch", MascotMood::Love, 0.0),
            (IslandState::Expanded, NotchPage::Focus, false, "notch-p2-focus.png", "notch", MascotMood::Focused, 0.0),
            (IslandState::Expanded, NotchPage::Controls, false, "notch-p3-controls.png", "notch", MascotMood::Happy, 0.0),
            (IslandState::Expanded, NotchPage::System, false, "notch-p4-system.png", "notch", MascotMood::Straining, 0.0),
        ] {
            assert!(d2d_shared::prepare_dc_target(
                &rt,
                dib.dc,
                &RECT { left: 0, top: 0, right: px_w, bottom: px_h },
                scale
            ));
            let mut s_case = settings.clone();
            s_case.mode = mode_id.into();
            let (tw, th, tr, ty) = island_target_geom_for_mode(mode_id, st, 32.0, false);
            let rect = Frect::new((CANVAS_W_DIP - tw) * 0.5, ty, tw, th);
            let ctx = NotchDrawCtx {
                rect,
                radius: tr,
                scale_factor: 1.0,
                alpha_scale: 1.0,
                expand_p: if st == IslandState::Expanded { 1.0 } else { 0.0 },
                vol_slider_p: if pg == NotchPage::Media && !light { 1.0 } else { 0.0 },
                osd_p: 0.0,
                osd_fill_p: 62.0,
                vol_fill_p: 62.0,
                dots_p: if pg == NotchPage::Shelf { 1.0 } else { 0.0 },
                hover_lift: 1.0,
                page_slide: 0.0,
                state: st,
                compact_state: IslandState::Idle,
                is_notch: mode_id == "notch",
                bottom_anchored: false,
                has_live_backdrop: false,
                light_mode: light,
                glow_rgb: if light { 0x4A88FF } else { 0x6E78FF },
                settings: &s_case,
                media: &media,
                toast: None,
                osd: None,
                page: pg,
                timer_rem: Some(Duration::from_secs(18 * 60 + 42)),
                timer_total_secs: 25 * 60,
                timer_running: true,
                pinned: false,
                date_label: "Fri 25 Dec",
                clock_text: "16:10",
                battery_pct: Some(76),
                brightness_pct: 84,
                brightness_fill_p: 84.0,
                volume_pct: 62,
                volume_muted: false,
                wallpaper_playing: true,
                eq_time_sec: 1.2,
                eq_bars: [0.35, 0.62, 0.88, 0.54, 0.31],
                beat_energy: 0.65,
                squiggle_beat_scale: 1.05,
                squiggle_amp: 2.8,
                gaze_x: 1.6,
                gaze_y: 0.4,
                ear_perk: 0.0,
                eye_open: 1.0,
                blinking: false,
                happy_smile: false,
                mood,
                split_gap: sg,
                sessions_done: 3,
                goals_done: [true, false, false],
                shelf_items: &shelf,
                telemetry: &sample,
                cpu_history: &cpu_hist,
                hover_zone: HitZone::None,
            };
            let hits = paint_living_notch_rt(
                &factory, &dwrite, &rt_base, &brush, &mut cache, &mut art_cache, &mut shelf_bmps,
                gen, scale, (0.0, 0.0), &ctx, None, None, None, None, true,
            );
            assert!(!hits.is_empty(), "{name} should expose hit zones");
            save(name, &dib);
        }
    }

    #[test]
    fn wave_interval_gates_only_visible_media_states() {
        let mut ctrl = TopBarController::new();
        ctrl.settings.enabled = true;
        ctrl.settings.show_media = true;
        ctrl.settings.mode = "notch".into();
        ctrl.media_info.playing = true;
        ctrl.media_info.active = true;

        ctrl.last_island_state = IslandState::Idle;
        assert_eq!(ctrl.wave_interval(), None);

        ctrl.last_island_state = IslandState::Media;
        let collapsed_iv = ctrl.wave_interval().expect("collapsed media wave");
        assert!(collapsed_iv <= Duration::from_millis(50));

        ctrl.spring_expand.snap(1.0);
        ctrl.last_island_state = IslandState::Expanded;
        ctrl.page = NotchPage::Media;
        let expanded_iv = ctrl.wave_interval().expect("expanded media wave");
        assert!(expanded_iv <= Duration::from_millis(20));

        for pg in [
            NotchPage::Shelf,
            NotchPage::Focus,
            NotchPage::Controls,
            NotchPage::System,
        ] {
            ctrl.page = pg;
            assert_eq!(ctrl.wave_interval(), None);
        }

        ctrl.spring_expand.snap(0.0);
        ctrl.last_island_state = IslandState::Media;
        ctrl.hidden_for_fs = true;
        assert_eq!(ctrl.wave_interval(), None);
        ctrl.hidden_for_fs = false;
        ctrl.media_info.playing = false;
        assert_eq!(ctrl.wave_interval(), None);

        // Low-end mode throttles wave & mood cadence cleanly without disabling animations.
        ctrl.media_info.playing = true;
        ctrl.low_end_mode = true;
        assert_eq!(ctrl.wave_interval(), Some(Duration::from_millis(85)));
        ctrl.spring_expand.snap(1.0);
        ctrl.last_island_state = IslandState::Expanded;
        ctrl.page = NotchPage::Media;
        assert_eq!(ctrl.wave_interval(), Some(Duration::from_millis(33)));
        ctrl.media_info.playing = false;
        ctrl.spring_expand.snap(0.0);
        ctrl.last_island_state = IslandState::Idle;
        ctrl.current_mood = MascotMood::Coding;
        ctrl.settings.mascot = "cat".into();
        assert_eq!(ctrl.wave_interval(), Some(Duration::from_millis(280)));
    }

    #[test]
    fn collapsed_dirty_rect_is_tight_under_25_pct_of_full_canvas() {
        let scale = 1.5f32;
        let px_w = (CANVAS_W_DIP * scale).round() as i32;
        let px_h = (CANVAS_H_DIP * scale).round() as i32;
        let full_area = (px_w as i64) * (px_h as i64);
        let pill = Frect::new((CANVAS_W_DIP - 148.0) * 0.5, 11.0, 148.0, 29.0);
        let r = compute_notch_dirty_rect_px(pill, 1.0, 0.0, 10.5, false, true, scale, px_w, px_h);
        let area = ((r.right - r.left) as i64) * ((r.bottom - r.top) as i64);
        assert!(
            area * 4 < full_area,
            "dirty rect too large: {area} / {full_area} ({}%)",
            area * 100 / full_area
        );
        // Pill interior + cat ears + shadow margin remain fully covered.
        assert!(r.left <= ((pill.x - 20.0) * scale) as i32);
        assert!(r.right >= ((pill.x + pill.w + 20.0) * scale) as i32);
        assert_eq!(r.top, 0);
        assert!(r.bottom >= ((pill.y + pill.h + 22.0) * scale) as i32);
    }

    #[test]
    fn comp_window_region_bounds_collapsed_and_auto_reveal_tightly() {
        let collapsed = Frect::new((CANVAS_W_DIP - 196.0) * 0.5, 0.0, 196.0, 32.0);
        let expanded = Frect::new((CANVAS_W_DIP - 520.0) * 0.5, 0.0, 520.0, 224.0);
        let (r_col, d_col) = compute_comp_rgn_px(
            "notch",
            IslandState::Idle,
            0.0,
            collapsed,
            expanded,
            CANVAS_W_DIP,
            1.0,
            CONCAVE_EAR_DIP,
            0.0,
            1.0,
            CANVAS_W_DIP as i32,
            CANVAS_H_DIP as i32,
            false,
        );
        assert!(r_col.right - r_col.left < 320, "collapsed width={}", r_col.right - r_col.left);
        assert!(r_col.bottom < 60, "collapsed height={}", r_col.bottom);
        assert!(d_col >= 2);

        // Split mode collapsed region keeps outer envelope covering idle split_gap so hover never drops out.
        let split_collapsed = Frect::new((CANVAS_W_DIP - 228.0) * 0.5, 8.0, 228.0, 32.0);
        let (r_split, _) = compute_comp_rgn_px(
            "split",
            IslandState::Idle,
            0.0,
            split_collapsed,
            expanded,
            CANVAS_W_DIP,
            1.0,
            0.0,
            0.0,
            1.0,
            CANVAS_W_DIP as i32,
            CANVAS_H_DIP as i32,
            false,
        );
        let expected_split_w = (228.0 + SPLIT_GAP_IDLE_DIP + 20.0).ceil() as i32;
        assert!(r_split.right - r_split.left >= expected_split_w - 2);
        assert!(r_split.bottom <= 64);

        // Even while Media EQ/gaze animations run, expand_p == 0.0 must NEVER grow region to EXP_H.
        let (r_media, _) = compute_comp_rgn_px(
            "island",
            IslandState::Media,
            0.0,
            Frect::new((CANVAS_W_DIP - 312.0) * 0.5, 8.0, 312.0, 36.0),
            expanded,
            CANVAS_W_DIP,
            1.0,
            0.0,
            0.0,
            1.0,
            CANVAS_W_DIP as i32,
            CANVAS_H_DIP as i32,
            false,
        );
        assert!(r_media.bottom <= 60, "media collapsed height must not swallow clicks: {}", r_media.bottom);

        let (r_hidden, _) = compute_comp_rgn_px(
            "auto-reveal",
            IslandState::Hidden,
            0.0,
            collapsed,
            expanded,
            CANVAS_W_DIP,
            1.0,
            CONCAVE_EAR_DIP,
            0.0,
            1.0,
            CANVAS_W_DIP as i32,
            CANVAS_H_DIP as i32,
            false,
        );
        assert!(r_hidden.bottom <= 20, "hidden strip height={}", r_hidden.bottom);

        let (r_exp, _) = compute_comp_rgn_px(
            "notch",
            IslandState::Expanded,
            1.0,
            expanded,
            expanded,
            CANVAS_W_DIP,
            1.0,
            CONCAVE_EAR_DIP,
            0.0,
            1.0,
            CANVAS_W_DIP as i32,
            CANVAS_H_DIP as i32,
            false,
        );
        assert!(r_exp.right - r_exp.left >= 520);
        assert!(r_exp.bottom >= 224);
    }

    #[test]
    fn reposition_drag_does_not_force_expanded_state() {
        let mut ctl = TopBarController::new();
        ctl.settings.enabled = true;
        ctl.settings.mode = "island".into();
        ctl.expanded = false;
        ctl.pinned = false;
        ctl.dragging = Some((
            0,
            DragTarget::Reposition {
                start_cursor: (500, 20),
                start_win_left: 300,
                start_win_top: 0,
                moved: true,
            },
        ));
        assert_ne!(ctl.desired_island_state(), IslandState::Expanded);
    }

    #[test]
    fn reposition_drag_clamps_full_vertical_range_and_roundtrips_custom_pct() {
        let mon = (0, 0, 1920, 1080);
        let work_b = 1032;
        let canvas_w = CANVAS_W_DIP;
        let scale = 1.0f32;
        let sc = 1.0f32;
        let pill_h = 34;

        // Top-anchored drag can reach both top edge (0) and bottom edge (work_b - pill_h).
        let (_nx, ny_top) =
            compute_reposition_drag_window_pos(mon, work_b, (400, 0), (0, -200), canvas_w as i32, 8, pill_h);
        assert_eq!(ny_top + 8, 0);
        let (_nx, ny_bot) =
            compute_reposition_drag_window_pos(mon, work_b, (400, 0), (0, 1500), canvas_w as i32, 8, pill_h);
        assert_eq!(ny_bot + 8, work_b - pill_h);

        // Round-trip top-left, center, mid-screen, and bottom-right with compute_anchor_window_rect.
        for (tx, ty) in [(0u8, 0u8), (50, 0), (50, 40), (100, 100), (20, 75)] {
            let (wl, wt, bot) = compute_anchor_window_rect(
                mon,
                (0, 0, 1920, work_b),
                "custom",
                tx,
                ty,
                scale,
                sc,
                canvas_w,
                CANVAS_H_DIP,
                EXP_W,
                EXP_H,
            );
            let pill_offset_y = if bot {
                (CANVAS_H_DIP as i32) - 8 - 34
            } else {
                8
            };
            let (rx, ry) = compute_reposition_custom_pct(
                mon,
                work_b,
                (wl, wt),
                scale,
                sc,
                canvas_w,
                EXP_W,
                pill_offset_y,
            );
            assert!(rx.abs_diff(tx) <= 1, "x roundtrip {tx} -> {rx}");
            assert!(ry.abs_diff(ty) <= 1, "y roundtrip {ty} -> {ry}");
        }
    }

    #[test]
    fn alt_mousedown_event_starts_reposition_even_when_expanded_and_pinned() {
        let mut ctl = TopBarController::new();
        ctl.settings.enabled = true;
        ctl.settings.mode = "island".into();
        ctl.expanded = true;
        ctl.pinned = true;
        ctl.bars.push(BarMonitor {
            monitor: 42,
            mon_left: 0,
            mon_top: 0,
            mon_right: 1920,
            mon_bottom: 1080,
            work_bottom: 1032,
            bar_hwnd: HWND::default(),
            dpi: 96,
            canvas_w_dip: CANVAS_W_DIP,
            win_left: 400,
            win_top: 0,
            shown: true,
            hidden_for_fs: false,
            has_painted: false,
            last_dirty_px: RECT::default(),
            last_rgn_px: RECT::default(),
            dib: None,
            comp: None,
        });
        TOP_BAR_INPUT.with(|cell| {
            cell.borrow_mut()
                .pending_events
                .push_back(BarEvent::MouseDown(42, 100.0, 20.0, true));
        });
        ctl.process_events();
        assert!(!ctl.expanded);
        assert!(!ctl.pinned);
        assert!(matches!(
            ctl.dragging,
            Some((42, DragTarget::Reposition { .. }))
        ));
    }

    #[test]
    fn expanded_media_transport_hit_zones_are_non_overlapping_across_scales() {
        let (factory, dwrite, rt_dc, brush, gen) = d2d_shared::acquire().expect("d2d");
        let rt_base: ID2D1RenderTarget = rt_dc.cast().expect("rt cast");
        let mut cache = HashMap::new();
        let mut art_cache = None;
        let mut shelf_bmps = HashMap::new();
        let shelf: Vec<ShelfItem> = Vec::new();
        let sample = TelemetrySample::default();
        let cpu_hist = VecDeque::new();
        let media = MediaSessionInfo {
            active: true,
            playing: true,
            title: "Test Track".into(),
            artist: "Test Artist".into(),
            duration_sec: 180,
            elapsed_sec: 45,
            progress: 0.25,
            ..Default::default()
        };
        for pct in [85u16, 100, 115, 130] {
            let dib = WidgetDib::new(CANVAS_W_DIP as i32, CANVAS_H_DIP as i32).unwrap();
            let bounds = dib.bounds_rect();
            assert!(d2d_shared::prepare_dc_target(&rt_dc, dib.dc, &bounds, 1.0));
            let mut settings = TopBarSettings::default();
            settings.scale_pct = pct;
            let sc = f32::from(pct) / 100.0;
            let ctx = NotchDrawCtx {
                rect: Frect::new((CANVAS_W_DIP - EXP_W) * 0.5, 0.0, EXP_W, EXP_H),
                radius: 26.0,
                scale_factor: sc,
                alpha_scale: 1.0,
                expand_p: 1.0,
                vol_slider_p: 1.0,
                osd_p: 0.0,
                osd_fill_p: 62.0,
                vol_fill_p: 62.0,
                dots_p: 1.0,
                hover_lift: 1.0,
                page_slide: 0.0,
                state: IslandState::Expanded,
                compact_state: IslandState::Media,
                is_notch: true,
                bottom_anchored: false,
                has_live_backdrop: false,
                light_mode: false,
                glow_rgb: 0xA86BFF,
                settings: &settings,
                media: &media,
                toast: None,
                osd: None,
                page: NotchPage::Media,
                timer_rem: None,
                timer_total_secs: 1500,
                timer_running: false,
                pinned: false,
                date_label: "Sat 26 Dec",
                clock_text: "05:00",
                battery_pct: Some(80),
                brightness_pct: 80,
                brightness_fill_p: 80.0,
                volume_pct: 62,
                volume_muted: false,
                wallpaper_playing: true,
                eq_time_sec: 0.5,
                eq_bars: [0.4, 0.6, 0.8, 0.5, 0.3],
                beat_energy: 0.5,
                squiggle_beat_scale: 1.0,
                squiggle_amp: 2.0,
                gaze_x: 0.0,
                gaze_y: 0.0,
                ear_perk: 0.0,
                eye_open: 1.0,
                blinking: false,
                happy_smile: false,
                mood: MascotMood::Calm,
                split_gap: 0.0,
                sessions_done: 0,
                goals_done: [false; 3],
                shelf_items: &shelf,
                telemetry: &sample,
                cpu_history: &cpu_hist,
                hover_zone: HitZone::None,
            };
            let hits = paint_living_notch_rt(
                &factory, &dwrite, &rt_base, &brush, &mut cache, &mut art_cache, &mut shelf_bmps,
                gen, 1.0, (0.0, 0.0), &ctx, None, None, None, None, true,
            );
            let rect_of = |pred: &dyn Fn(HitZone) -> bool| -> Frect {
                hits.iter().find(|(_, z)| pred(*z)).map(|(r, _)| *r).expect("hit zone missing")
            };
            let prev = rect_of(&|z| z == HitZone::MediaPrev);
            let play = rect_of(&|z| z == HitZone::MediaPlayPause);
            let next = rect_of(&|z| z == HitZone::MediaNext);
            let vol_icon = rect_of(&|z| z == HitZone::VolumeIcon);
            let vol_sld = rect_of(&|z| matches!(z, HitZone::VolumeSlider(_, _)));
            let tabs: Vec<(Frect, HitZone)> = hits
                .iter()
                .filter(|(_, z)| matches!(z, HitZone::PageSelect(_)))
                .copied()
                .collect();
            assert_eq!(tabs.len(), 5, "scale={pct} expected 5 permanent hub tabs");
            let overlaps = |a: Frect, b: Frect| {
                a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
            };
            for (name, other) in [
                ("prev", prev),
                ("play", play),
                ("vol_icon", vol_icon),
                ("vol_sld", vol_sld),
            ] {
                assert!(!overlaps(next, other), "scale={pct} next overlaps {name}");
            }
            for (tr, tz) in &tabs {
                assert!(tr.w >= 72.0 && tr.h >= 22.0, "scale={pct} tab {tz:?} too small: {tr:?}");
                assert!(!overlaps(next, *tr), "scale={pct} next overlaps tab {tz:?}");
                assert!(!overlaps(vol_sld, *tr), "scale={pct} vol_sld overlaps tab {tz:?}");
            }
            assert!(next.w >= 32.0 && next.h >= 28.0);
            // Verify center of MediaNext maps cleanly through scale_to_base_dip.
            let ncx = next.x + next.w * 0.5;
            let ncy = next.y + next.h * 0.5;
            let raw_x = CANVAS_W_DIP * 0.5 + (ncx - CANVAS_W_DIP * 0.5) * sc;
            let raw_y = ncy * sc;
            let (bx, by) = scale_to_base_dip(raw_x, raw_y, CANVAS_W_DIP, sc);
            assert!(next.contains(bx, by), "scale={pct} inverse-scaled center misses next");
        }
    }

    #[test]
    fn next_deadline_never_spins_in_past_when_starry_sleepy_or_pulse() {
        let mut ctrl = TopBarController::new();
        ctrl.settings.enabled = true;
        ctrl.bars.push(BarMonitor {
            monitor: 1,
            mon_left: 0,
            mon_top: 0,
            mon_right: 1920,
            mon_bottom: 1080,
            work_bottom: 1032,
            bar_hwnd: HWND::default(),
            dpi: 96,
            canvas_w_dip: CANVAS_W_DIP,
            win_left: 0,
            win_top: 0,
            shown: false,
            hidden_for_fs: false,
            has_painted: false,
            last_dirty_px: RECT::default(),
            last_rgn_px: RECT::default(),
            dib: None,
            comp: None,
        });
        let past = Instant::now() - Duration::from_secs(10);
        ctrl.last_sys_poll = Some(Instant::now());
        ctrl.last_media_poll = Some(Instant::now());
        ctrl.last_idle_check = Some(Instant::now());
        ctrl.blink_next_at = past;
        ctrl.mood_cycle_next_at = past;
        for mood in [MascotMood::Starry, MascotMood::Sleepy, MascotMood::Calm] {
            ctrl.current_mood = mood;
            ctrl.settings.mascot = "eyes".into();
            let due = ctrl.next_deadline().expect("deadline");
            assert!(
                due + Duration::from_millis(5) >= Instant::now(),
                "mood={mood:?} returned past deadline"
            );
        }
        ctrl.settings.mascot = "pulse".into();
        ctrl.current_mood = MascotMood::Calm;
        let due_pulse = ctrl.next_deadline().expect("pulse deadline");
        assert!(due_pulse + Duration::from_millis(5) >= Instant::now());
    }

    #[test]
    fn sleepy_mood_uses_zero_wave_animation_interval() {
        let mut ctrl = TopBarController::new();
        ctrl.current_mood = MascotMood::Sleepy;
        ctrl.settings.mascot = "eyes".into();
        assert!(ctrl.wave_interval().is_none());
        ctrl.current_mood = MascotMood::Love;
        assert!(ctrl.wave_interval().is_some());
    }

    #[test]
    fn bottom_anchored_geometry_region_and_hit_testing_work() {
        let (bw, bh, _, by) =
            island_target_geom_for_pos("island", IslandState::Idle, 32.0, false, true);
        let (_, eh, _, ey) =
            island_target_geom_for_pos("island", IslandState::Expanded, 32.0, false, true);
        assert!((by + bh + 8.0 - CANVAS_H_DIP).abs() < 0.01);
        assert!((ey + eh + 8.0 - CANVAS_H_DIP).abs() < 0.01);
        assert!(ey < by, "expanded hub must grow upward from bottom anchor");

        let bot_rect = Frect::new((CANVAS_W_DIP - bw) * 0.5, by, bw, bh);
        let exp_rect = Frect::new((CANVAS_W_DIP - EXP_W) * 0.5, ey, EXP_W, eh);
        let (r_bot, _) = compute_comp_rgn_px(
            "island",
            IslandState::Idle,
            0.0,
            bot_rect,
            exp_rect,
            CANVAS_W_DIP,
            1.0,
            0.0,
            0.0,
            1.0,
            CANVAS_W_DIP as i32,
            CANVAS_H_DIP as i32,
            true,
        );
        assert!(r_bot.top > 200 && r_bot.bottom == CANVAS_H_DIP as i32);

        let shape_bot = HitShape {
            is_auto_reveal: false,
            is_island: true,
            bottom_anchored: true,
            auto_reveal_hidden: false,
            expanded_or_hovered: false,
            rect_dip: bot_rect,
            expanded_rect_dip: Frect::default(),
            canvas_w_dip: CANVAS_W_DIP,
            scale_factor: 1.0,
            extra_ear_dip: 0.0,
        };
        assert!(point_hits_island_shape(CANVAS_W_DIP * 0.5, CANVAS_H_DIP - 2.0, shape_bot));
        assert!(!point_hits_island_shape(CANVAS_W_DIP * 0.5, 10.0, shape_bot));

        // Verify bottom-pivot inverse scaling matches forward scaling.
        let (bx, by_inv) = scale_to_base_dip_anchored(CANVAS_W_DIP * 0.5 + 30.0, CANVAS_H_DIP - 26.0, CANVAS_W_DIP, 1.3, true);
        let expected_y = CANVAS_H_DIP - 26.0 / 1.3;
        assert!((bx - (CANVAS_W_DIP * 0.5 + 30.0 / 1.3)).abs() < 0.01);
        assert!((by_inv - expected_y).abs() < 0.01);
    }

    #[test]
    fn system_brightness_updates_init_osd_and_echo_suppression() {
        let mut ctl = TopBarController::new();
        ctl.settings.enabled = true;
        ctl.settings.show_brightness = true;
        ctl.settings.mode = "island".into();

        // First OS brightness report initializes without popping OSD.
        ctl.on_system_brightness_changed(62);
        assert_eq!(ctl.brightness_pct, 62);
        assert!((ctl.brightness_fill_p.val - 62.0).abs() < 0.01);
        assert!(ctl.brightness_initialized);
        assert!(ctl.osd.is_none());

        // Subsequent external change updates target and pops brightness OSD when collapsed.
        ctl.on_system_brightness_changed(45);
        assert_eq!(ctl.brightness_pct, 45);
        assert!((ctl.brightness_fill_p.target - 45.0).abs() < 0.01);
        let osd = ctl.osd.expect("expected brightness OSD on external change");
        assert_eq!(osd.kind, OsdKind::Brightness);
        assert_eq!(osd.pct, 45);

        // When expanded, external change updates slider target silently without popping OSD.
        ctl.osd = None;
        ctl.expanded = true;
        ctl.on_system_brightness_changed(73);
        assert_eq!(ctl.brightness_pct, 73);
        assert!((ctl.brightness_fill_p.target - 73.0).abs() < 0.01);
        assert!(ctl.osd.is_none());

        // Echo within 350ms of a local slider change is ignored.
        ctl.expanded = false;
        ctl.osd = None;
        ctl.last_local_brightness_set = Some(Instant::now());
        ctl.on_system_brightness_changed(20);
        assert_eq!(ctl.brightness_pct, 73);
        assert!(ctl.osd.is_none());
    }

    #[test]
    fn telemetry_marks_system_tab_dirty_and_tracks_cpu_history() {
        let mut ctl = TopBarController::new();
        ctl.settings.enabled = true;
        assert!(!ctl.needs_live_telemetry());

        ctl.expanded = true;
        ctl.page = NotchPage::System;
        assert!(ctl.needs_live_telemetry());

        ctl.dirty = false;
        let sample = TelemetrySample {
            cpu_pct: 23.0,
            ram_pct: 58.0,
            ram_total_bytes: 16 * 1024 * 1024 * 1024,
            gpu_available: true,
            gpu_pct: 12.0,
            net_down_bps: 4096.0,
            ..TelemetrySample::default()
        };
        ctl.set_telemetry(&sample);
        assert!(ctl.dirty);
        assert_eq!(ctl.cpu_history.len(), 1);
        assert!((ctl.cpu_history[0] - 23.0).abs() < 0.01);

        // Even identical values trigger redraw once history advances past 900ms.
        ctl.dirty = false;
        ctl.last_telemetry_push = Some(Instant::now() - Duration::from_secs(1));
        ctl.set_telemetry(&sample);
        assert!(ctl.dirty);
        assert_eq!(ctl.cpu_history.len(), 2);
    }

    #[test]
    fn activity_tracker_typing_shake_clipboard_and_cursor_idle() {
        let t0 = Instant::now();
        let mut act = CursorActivityState::new();
        assert!(!act.observe_cursor((500, 300), t0).moved);
        let r1 = act.observe_cursor((620, 340), t0 + Duration::from_millis(50));
        assert!(r1.moved && r1.started && act.tracking);
        assert!(!act.observe_cursor((620, 340), t0 + Duration::from_secs(4)).became_idle);
        assert!(act.observe_cursor((620, 340), t0 + Duration::from_secs(6)).became_idle);
        assert!(!act.tracking);

        let mut shook = false;
        let base = t0 + Duration::from_secs(10);
        for i in 0..8 {
            let x = if i % 2 == 0 { 200 } else { 420 };
            shook |= act.observe_cursor((x, 300), base + Duration::from_millis(i * 90)).shook;
        }
        assert!(shook, "rapid cursor shake must trigger dizzy");

        let t_type = t0 + Duration::from_secs(20);
        act.observe_input_tick(100, false, false, None, t_type);
        for k in 1..=6 {
            assert!(act.observe_input_tick(
                100 + k * 50,
                false,
                false,
                Some((700.0, 500.0)),
                t_type + Duration::from_millis(u64::from(k) * 180),
            ));
        }
        let (typing, hz) = act.typing_state(t_type + Duration::from_millis(1200));
        assert!(typing && hz > 3.0);
        assert!(act.active_caret(t_type + Duration::from_millis(1200)).is_some());
        assert!(!act.typing_state(t_type + Duration::from_secs(4)).0);

        assert!(!act.observe_clipboard(41));
        assert!(!act.observe_clipboard(41));
        assert!(act.observe_clipboard(42));
    }

    #[test]
    fn compute_mood_prioritizes_active_tracking_typing_privacy_and_idle() {
        let mut ctl = TopBarController::new();
        let now = Instant::now();
        ctl.settings.enabled = true;
        ctl.settings.reactive_eyes = true;
        ctl.battery_pct = Some(100);
        ctl.battery_charging = true;
        assert_eq!(ctl.compute_mood(now), MascotMood::Starry);
        ctl.cached_idle_secs = 60;
        ctl.activity.tracking = true;
        assert_eq!(ctl.compute_mood(now), MascotMood::Calm);
        ctl.activity.cursor_velocity = 2200.0;
        assert_eq!(ctl.compute_mood(now), MascotMood::Excited);
        ctl.activity.cursor_velocity = 0.0;
        ctl.activity.key_times.push_back(now);
        ctl.activity.fg_category = "general";
        assert_eq!(ctl.compute_mood(now), MascotMood::Typing);
        ctl.activity.fg_category = "coding";
        assert_eq!(ctl.compute_mood(now), MascotMood::Coding);
        ctl.activity.mic_active = true;
        assert_eq!(ctl.compute_mood(now), MascotMood::Listening);
        ctl.activity.cam_active = true;
        assert_eq!(ctl.compute_mood(now), MascotMood::CameraOn);
        ctl.activity.cam_active = false;
        ctl.activity.mic_active = false;
        ctl.activity.tracking = false;
        ctl.activity.key_times.clear();
        ctl.cached_idle_secs = 25;
        assert_eq!(ctl.compute_mood(now), MascotMood::Drowsy);
        ctl.cached_idle_secs = 50;
        assert_eq!(ctl.compute_mood(now), MascotMood::Sleepy);
    }

    #[test]
    fn draw_all_mascot_moods_for_eyes_and_cat() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let (factory, _, rt, brush, _) = d2d_shared::acquire().expect("d2d");
        let rt_base: ID2D1RenderTarget = rt.cast().expect("rt cast");
        let dib = WidgetDib::new(64, 48).expect("dib");
        let bind = RECT { left: 0, top: 0, right: 64, bottom: 48 };
        assert!(d2d_shared::prepare_dc_target(&rt, dib.dc, &bind, 1.0));
        let all = [
            MascotMood::Calm, MascotMood::Happy, MascotMood::Love, MascotMood::Sleepy,
            MascotMood::Surprised, MascotMood::Vibing, MascotMood::Wink, MascotMood::Curious,
            MascotMood::Focused, MascotMood::Straining, MascotMood::Starry, MascotMood::LowBattery,
            MascotMood::Hush, MascotMood::Typing, MascotMood::Coding, MascotMood::Listening,
            MascotMood::CameraOn, MascotMood::Drowsy, MascotMood::Dizzy, MascotMood::Excited,
        ];
        unsafe {
            rt_base.BeginDraw();
            for mascot in ["eyes", "cat", "pulse"] {
                for mood in all {
                    draw_mascot(
                        &factory, &rt_base, &brush, 32.0, 24.0, mascot, 0x8899FF,
                        2.5, 0.8, -1.0, 1.0, false, false, mood, 1.25, 0.5, false, 1.0,
                    );
                }
            }
            let _ = rt_base.EndDraw(None, None);
        }
    }

    #[test]
    fn subrect_bind_dc_matches_full_canvas_pixel_for_pixel() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let scale = 1.5f32;
        let px_w = (CANVAS_W_DIP * scale).round() as i32;
        let px_h = (CANVAS_H_DIP * scale).round() as i32;
        let full_px = RECT { left: 0, top: 0, right: px_w, bottom: px_h };
        let mut settings = TopBarSettings::default();
        settings.mode = "split".into();
        settings.surface = "obsidian".into();
        settings.mascot = "cat".into();
        let (tw, th, tr, ty) = island_target_geom_for_mode("split", IslandState::Idle, 29.0, false);
        let rect = Frect::new((CANVAS_W_DIP - tw) * 0.5, ty, tw, th);
        let dirty = compute_notch_dirty_rect_px(rect, 1.0, 0.0, 0.0, false, true, scale, px_w, px_h);
        let full_area = (px_w as i64) * (px_h as i64);
        let dirty_area = ((dirty.right - dirty.left) as i64) * ((dirty.bottom - dirty.top) as i64);
        assert!(
            dirty_area * 100 < full_area * 12,
            "collapsed dirty rect too large: {dirty_area} / {full_area} ({}%)",
            dirty_area * 100 / full_area
        );

        let (factory, dwrite, rt, brush, gen) = d2d_shared::acquire().expect("d2d");
        let rt_base: ID2D1RenderTarget = rt.cast().expect("rt cast");
        let media = MediaSessionInfo::default();
        let telemetry = TelemetrySample::default();
        let cpu_hist = VecDeque::new();
        let shelf: Vec<ShelfItem> = Vec::new();
        let ctx = NotchDrawCtx {
            rect,
            radius: tr,
            scale_factor: 1.0,
            alpha_scale: 1.0,
            expand_p: 0.0,
            vol_slider_p: 0.0,
            osd_p: 0.0,
            osd_fill_p: 0.0,
            vol_fill_p: 0.0,
            dots_p: 0.0,
            hover_lift: 0.0,
            page_slide: 0.0,
            state: IslandState::Idle,
            compact_state: IslandState::Idle,
            is_notch: false,
            bottom_anchored: false,
            has_live_backdrop: false,
            light_mode: false,
            glow_rgb: 0x6E78FF,
            settings: &settings,
            media: &media,
            toast: None,
            osd: None,
            page: NotchPage::Controls,
            timer_rem: None,
            timer_total_secs: 25 * 60,
            timer_running: false,
            pinned: false,
            date_label: "Mon 28 Dec",
            clock_text: "02:30",
            battery_pct: Some(80),
            brightness_pct: 100,
            brightness_fill_p: 100.0,
            volume_pct: 50,
            volume_muted: false,
            wallpaper_playing: true,
            eq_time_sec: 0.0,
            eq_bars: [0.0; 5],
            beat_energy: 0.0,
            squiggle_beat_scale: 1.0,
            squiggle_amp: 0.0,
            gaze_x: 0.0,
            gaze_y: 0.0,
            ear_perk: 0.0,
            eye_open: 1.0,
            blinking: false,
            happy_smile: false,
            mood: MascotMood::Calm,
            split_gap: SPLIT_GAP_IDLE_DIP,
            sessions_done: 0,
            goals_done: [false; 3],
            shelf_items: &shelf,
            telemetry: &telemetry,
            cpu_history: &cpu_hist,
            hover_zone: HitZone::None,
        };

        let mut dib_full = WidgetDib::new(px_w, px_h).expect("dib_full");
        let mut dib_sub = WidgetDib::new(px_w, px_h).expect("dib_sub");
        dib_full.clear_transparent();
        dib_sub.clear_transparent();

        let mut fmt_a = HashMap::new();
        let mut art_a = None;
        let mut shelf_a = HashMap::new();
        assert!(d2d_shared::prepare_dc_target(&rt, dib_full.dc, &full_px, scale));
        paint_living_notch_rt(
            &factory, &dwrite, &rt_base, &brush, &mut fmt_a, &mut art_a, &mut shelf_a,
            gen, scale, (0.0, 0.0), &ctx, None, None, None, None, true,
        );

        let mut fmt_b = HashMap::new();
        let mut art_b = None;
        let mut shelf_b = HashMap::new();
        assert!(d2d_shared::prepare_dc_target(&rt, dib_sub.dc, &dirty, scale));
        let sub_offset = (-(dirty.left as f32), -(dirty.top as f32));
        paint_living_notch_rt(
            &factory, &dwrite, &rt_base, &brush, &mut fmt_b, &mut art_b, &mut shelf_b,
            gen, scale, sub_offset, &ctx, None, None, None, None, true,
        );

        let full_px_bytes = dib_full.copy_bgra();
        let sub_px_bytes = dib_sub.copy_bgra();
        assert_eq!(full_px_bytes.len(), sub_px_bytes.len());
        let nz_bbox = |buf: &[u8]| -> Option<(i32, i32, i32, i32)> {
            let mut b: Option<(i32, i32, i32, i32)> = None;
            for y in 0..px_h {
                for x in 0..px_w {
                    let i = ((y * px_w + x) * 4) as usize;
                    if buf[i] | buf[i + 1] | buf[i + 2] | buf[i + 3] != 0 {
                        b = Some(match b {
                            None => (x, y, x + 1, y + 1),
                            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)),
                        });
                    }
                }
            }
            b
        };
        assert_eq!(nz_bbox(&full_px_bytes), nz_bbox(&sub_px_bytes), "non-zero bbox mismatch (clipping or offset error)");
        let mut diff_pixels = 0usize;
        let mut max_delta = 0u8;
        for (a, b) in full_px_bytes.chunks_exact(4).zip(sub_px_bytes.chunks_exact(4)) {
            let d = (0..4).map(|k| a[k].abs_diff(b[k])).max().unwrap_or(0);
            if d > 0 {
                diff_pixels += 1;
                max_delta = max_delta.max(d);
            }
        }
        assert!(
            max_delta <= 1 && diff_pixels <= 128,
            "subrect BindDC diverged: diff_pixels={diff_pixels}, max_delta={max_delta}"
        );
    }

    #[test]
    fn visible_hub_pages_hides_focus_and_shelf_when_disabled() {
        let mut s = TopBarSettings::default();
        assert_eq!(
            visible_hub_pages(&s),
            vec![
                NotchPage::Media,
                NotchPage::Shelf,
                NotchPage::Focus,
                NotchPage::Controls,
                NotchPage::System,
            ]
        );
        s.show_focus = false;
        assert_eq!(
            visible_hub_pages(&s),
            vec![
                NotchPage::Media,
                NotchPage::Shelf,
                NotchPage::Controls,
                NotchPage::System,
            ]
        );
        s.show_shelf = false;
        assert_eq!(
            visible_hub_pages(&s),
            vec![NotchPage::Media, NotchPage::Controls, NotchPage::System]
        );

        let mut ctl = TopBarController::new();
        ctl.settings.show_focus = true;
        ctl.page = NotchPage::Focus;
        let mut off = ctl.settings.clone();
        off.show_focus = false;
        ctl.settings = off.clone();
        ctl.choose_default_page();
        assert_ne!(ctl.page, NotchPage::Focus);
        assert!(visible_hub_pages(&off).contains(&ctl.page));
    }

    #[test]
    fn redesigned_hub_tab_bar_has_large_non_overlapping_targets() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let (factory, dwrite, rt, brush, gen) = d2d_shared::acquire().expect("shared d2d");
        let rt_base: ID2D1RenderTarget = rt.clone().cast().expect("rt base");
        let scale = 1.5f32;
        let px_w = (CANVAS_W_DIP * scale).round() as i32;
        let px_h = (CANVAS_H_DIP * scale).round() as i32;
        let dib = WidgetDib::new(px_w, px_h).expect("dib");
        let mut cache = HashMap::new();
        let mut art_cache = None;
        let mut shelf_bmps = HashMap::new();
        let media = MediaSessionInfo {
            active: true,
            playing: true,
            title: "Obsidian Nocturne".into(),
            artist: "Lite Wallpaper".into(),
            duration_sec: 215,
            elapsed_sec: 68,
            progress: 0.32,
            ..Default::default()
        };
        let sample = TelemetrySample::default();
        let cpu_hist: VecDeque<f32> = vec![12.0, 24.0, 18.0, 32.0].into();
        let shelf = Vec::new();
        let overlaps = |a: Frect, b: Frect| {
            a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
        };
        for show_focus in [true, false] {
            let mut s = TopBarSettings::default();
            s.mode = "notch".into();
            s.show_focus = show_focus;
            let expected_pages = visible_hub_pages(&s);
            for &pg in &expected_pages {
                assert!(d2d_shared::prepare_dc_target(
                    &rt,
                    dib.dc,
                    &RECT { left: 0, top: 0, right: px_w, bottom: px_h },
                    scale,
                ));
                let rect = Frect::new((CANVAS_W_DIP - EXP_W) * 0.5, 0.0, EXP_W, EXP_H);
                let ctx = NotchDrawCtx {
                    rect,
                    radius: 24.0,
                    scale_factor: 1.0,
                    alpha_scale: 1.0,
                    expand_p: 1.0,
                    vol_slider_p: 0.0,
                    osd_p: 0.0,
                    osd_fill_p: 50.0,
                    vol_fill_p: 50.0,
                    dots_p: 1.0,
                    hover_lift: 1.0,
                    page_slide: 0.0,
                    state: IslandState::Expanded,
                    compact_state: IslandState::Idle,
                    is_notch: true,
                    bottom_anchored: false,
                    has_live_backdrop: false,
                    light_mode: false,
                    glow_rgb: 0x6E78FF,
                    settings: &s,
                    media: &media,
                    toast: None,
                    osd: None,
                    page: pg,
                    timer_rem: Some(Duration::from_secs(900)),
                    timer_total_secs: 1500,
                    timer_running: true,
                    pinned: false,
                    date_label: "Tue 29 Dec",
                    clock_text: "15:00",
                    battery_pct: Some(80),
                    brightness_pct: 70,
                    brightness_fill_p: 70.0,
                    volume_pct: 50,
                    volume_muted: false,
                    wallpaper_playing: true,
                    eq_time_sec: 1.0,
                    eq_bars: [0.3, 0.5, 0.7, 0.4, 0.2],
                    beat_energy: 0.5,
                    squiggle_beat_scale: 1.0,
                    squiggle_amp: 2.5,
                    gaze_x: 0.0,
                    gaze_y: 0.0,
                    ear_perk: 0.0,
                    eye_open: 1.0,
                    blinking: false,
                    happy_smile: false,
                    mood: MascotMood::Calm,
                    split_gap: 0.0,
                    sessions_done: 1,
                    goals_done: [true, false, false],
                    shelf_items: &shelf,
                    telemetry: &sample,
                    cpu_history: &cpu_hist,
                    hover_zone: HitZone::None,
                };
                let hits = paint_living_notch_rt(
                    &factory, &dwrite, &rt_base, &brush, &mut cache, &mut art_cache, &mut shelf_bmps,
                    gen, scale, (0.0, 0.0), &ctx, None, None, None, None, true,
                );
                let tabs: Vec<(Frect, NotchPage)> = hits
                    .iter()
                    .filter_map(|(r, z)| match *z {
                        HitZone::PageSelect(p) => Some((*r, p)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(tabs.len(), expected_pages.len());
                if !show_focus {
                    assert!(tabs.iter().all(|(_, p)| *p != NotchPage::Focus));
                }
                let others: Vec<(Frect, HitZone)> = hits
                    .iter()
                    .filter(|(_, z)| !matches!(z, HitZone::PageSelect(_)))
                    .copied()
                    .collect();
                for (tr, tp) in &tabs {
                    assert!(tr.w >= 72.0 && tr.h >= 22.0, "tab {tp:?} too small: {tr:?}");
                    for (or, oz) in &others {
                        assert!(
                            !overlaps(*tr, *or),
                            "show_focus={show_focus} page={pg:?} tab {tp:?} ({tr:?}) overlaps {oz:?} ({or:?})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn rapid_hover_unhover_cycles_never_lock_out_expansion() {
        let mut ctrl = TopBarController::new();
        ctrl.settings.enabled = true;
        ctrl.settings.mode = "split".into();
        ctrl.settings.trigger_mode = "hover".into();
        ctrl.settings.hover_delay_ms = 0;

        for i in 0..50u32 {
            // Simulate rapid pointer entry + immediate out-of-order leave + leave_deadline firing.
            ctrl.pointer_inside = true;
            ctrl.leave_deadline = Some(Instant::now() - Duration::from_millis(5));
            ctrl.hover_expand_at = None;
            // Direct rearm path used both when leave_deadline sees cursor inside and by sanity guard.
            let now = Instant::now();
            ctrl.rearm_hover_expand_if_eligible(now);
            assert!(
                ctrl.hover_expand_at.is_some(),
                "cycle {i}: hover_expand_at must be re-armed"
            );
            let _ = ctrl.tick(&[]);
            assert!(ctrl.expanded, "cycle {i}: island must expand reliably");
            // Collapse cleanly as pointer sweeps off.
            ctrl.expanded = false;
            ctrl.pointer_inside = false;
            ctrl.hover_expand_at = None;
            ctrl.leave_deadline = None;
            ctrl.collapsed_by_click = false;
        }
    }

    #[test]
    fn auto_reveal_hotspot_hit_passes_while_hidden() {
        let shape_top = HitShape {
            is_auto_reveal: true,
            is_island: false,
            bottom_anchored: false,
            auto_reveal_hidden: true,
            expanded_or_hovered: false,
            rect_dip: Frect::new((CANVAS_W_DIP - 220.0) * 0.5, -36.0, 220.0, 32.0),
            expanded_rect_dip: Frect::default(),
            canvas_w_dip: CANVAS_W_DIP,
            scale_factor: 1.0,
            extra_ear_dip: 0.0,
        };
        assert!(point_hits_island_shape(CANVAS_W_DIP * 0.5, 2.0, shape_top));
        assert!(!point_hits_island_shape(CANVAS_W_DIP * 0.5, 40.0, shape_top));
        assert!(!point_hits_island_shape(10.0, 2.0, shape_top));

        let mut shape_bot = shape_top;
        shape_bot.bottom_anchored = true;
        assert!(point_hits_island_shape(
            CANVAS_W_DIP * 0.5,
            CANVAS_H_DIP - 2.0,
            shape_bot
        ));
        assert!(!point_hits_island_shape(
            CANVAS_W_DIP * 0.5,
            CANVAS_H_DIP - 40.0,
            shape_bot
        ));
    }

    #[test]
    fn controls_tab_targets_media_when_active_and_wallpaper_when_idle() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let (factory, dwrite, rt, brush, gen) = d2d_shared::acquire().expect("d2d");
        let rt_base: ID2D1RenderTarget = rt.cast().expect("rt cast");
        let mut cache = HashMap::new();
        let mut art_cache = None;
        let mut shelf_bmps = HashMap::new();
        let scale = 1.0f32;
        let dib = WidgetDib::new(CANVAS_W_DIP as i32, CANVAS_H_DIP as i32).expect("dib");
        assert!(d2d_shared::prepare_dc_target(
            &rt,
            dib.dc,
            &RECT { left: 0, top: 0, right: CANVAS_W_DIP as i32, bottom: CANVAS_H_DIP as i32 },
            scale,
        ));
        let settings = TopBarSettings {
            enabled: true,
            show_media: true,
            show_quick_actions: true,
            ..TopBarSettings::default()
        };
        let sample = TelemetrySample::default();
        let cpu_hist = VecDeque::new();
        let rect = Frect::new((CANVAS_W_DIP - EXP_W) * 0.5, 8.0, EXP_W, EXP_H);

        let idle_media = MediaSessionInfo::default();
        let ctx_idle = NotchDrawCtx {
            rect, radius: 24.0, scale_factor: 1.0, alpha_scale: 1.0, expand_p: 1.0,
            vol_slider_p: 0.0, osd_p: 0.0, osd_fill_p: 50.0, vol_fill_p: 50.0, dots_p: 0.0,
            hover_lift: 1.0, page_slide: 0.0, state: IslandState::Expanded,
            compact_state: IslandState::Idle, is_notch: false, bottom_anchored: false,
            has_live_backdrop: false, light_mode: false, glow_rgb: 0xFFFFFF,
            settings: &settings, media: &idle_media, toast: None, osd: None,
            page: NotchPage::Controls, timer_rem: None, timer_total_secs: 1500,
            timer_running: false, pinned: false, date_label: "Mon", clock_text: "12:00",
            battery_pct: Some(80), brightness_pct: 80, brightness_fill_p: 80.0,
            volume_pct: 50, volume_muted: false, wallpaper_playing: true,
            eq_time_sec: 0.0, eq_bars: [0.0; 5], beat_energy: 0.0, squiggle_beat_scale: 1.0,
            squiggle_amp: 0.0, gaze_x: 0.0, gaze_y: 0.0, ear_perk: 0.0, eye_open: 1.0,
            blinking: false, happy_smile: false, mood: MascotMood::Calm, split_gap: 0.0,
            sessions_done: 0, goals_done: [false; 3], shelf_items: &[],
            telemetry: &sample, cpu_history: &cpu_hist, hover_zone: HitZone::None,
        };
        let idle_hits = paint_living_notch_rt(
            &factory, &dwrite, &rt_base, &brush, &mut cache, &mut art_cache, &mut shelf_bmps,
            gen, scale, (0.0, 0.0), &ctx_idle, None, None, None, None, true,
        );
        assert!(idle_hits.iter().any(|(_, z)| *z == HitZone::QuickPlayPause));
        assert!(idle_hits.iter().any(|(_, z)| *z == HitZone::QuickNext));

        let active_media = MediaSessionInfo {
            active: true,
            playing: true,
            title: "Track".into(),
            ..MediaSessionInfo::default()
        };
        let ctx_media = NotchDrawCtx { media: &active_media, ..ctx_idle };
        let media_hits = paint_living_notch_rt(
            &factory, &dwrite, &rt_base, &brush, &mut cache, &mut art_cache, &mut shelf_bmps,
            gen, scale, (0.0, 0.0), &ctx_media, None, None, None, None, true,
        );
        assert!(media_hits.iter().any(|(_, z)| *z == HitZone::MediaPlayPause));
        assert!(media_hits.iter().any(|(_, z)| *z == HitZone::MediaNext));
    }

    #[test]
    fn v415_island_accent_drag_capture_hidden_and_12h_clock_invariants() {
        // #101.1: mono theme stays strictly monochrome; colored themes propagate.
        assert_eq!(island_ui_accent_rgb("mono", 0xA86BFF, 0xF5F5F5), 0xF5F5F5);
        assert_eq!(island_ui_accent_rgb("violet", 0xA86BFF, 0xF5F5F5), 0xA86BFF);
        assert_eq!(island_ui_accent_rgb("cyan", 0x38D9FF, 0x111111), 0x38D9FF);

        // #114.2: Brightness, Volume, Seek, and Reposition drags survive CaptureLost while LMB is down.
        let repo = DragTarget::Reposition {
            start_cursor: (10, 10),
            start_win_left: 0,
            start_win_top: 0,
            moved: false,
        };
        assert!(should_preserve_drag_on_capture_lost(repo, true));
        assert!(!should_preserve_drag_on_capture_lost(repo, false));
        assert!(should_preserve_drag_on_capture_lost(DragTarget::Brightness(0.0, 100.0), true));
        assert!(should_preserve_drag_on_capture_lost(DragTarget::Volume(0.0, 100.0), true));
        assert!(should_preserve_drag_on_capture_lost(DragTarget::Seek(0.0, 100.0), true));
        assert!(!should_preserve_drag_on_capture_lost(DragTarget::Volume(0.0, 100.0), false));

        // #104: Hidden island sits fully off-canvas on both top and bottom anchors.
        let (_, _, _, top_hid_y) =
            island_target_geom_for_pos_clock("island", IslandState::Hidden, 32.0, false, false, true);
        let (_, _, _, bot_hid_y) =
            island_target_geom_for_pos_clock("island", IslandState::Hidden, 32.0, false, true, true);
        assert!(top_hid_y <= -40.0, "top hidden y={top_hid_y}");
        assert!(bot_hid_y >= CANVAS_H_DIP + 40.0, "bottom hidden y={bot_hid_y}");

        // #101.5: 12-hour clocks widen split, orb, and island pills to avoid clipping AM/PM.
        for mode in ["split", "orb", "island", "notch"] {
            let (w24, _, _, _) =
                island_target_geom_for_pos_clock(mode, IslandState::Idle, 32.0, false, false, true);
            let (w12, _, _, _) =
                island_target_geom_for_pos_clock(mode, IslandState::Idle, 32.0, false, false, false);
            assert!(w12 >= w24 + 32.0, "mode={mode} w12={w12} w24={w24}");
        }
    }

    #[test]
    fn v415_collapsed_dot_nav_and_lock_button_emit_valid_hit_zones() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let (factory, dwrite, rt_dc, brush, _) = d2d_shared::acquire().expect("d2d");
        let rt_base: ID2D1RenderTarget = rt_dc.cast().expect("rt");
        let Some(dib) = WidgetDib::new(CANVAS_W_DIP as i32, CANVAS_H_DIP as i32) else {
            return;
        };
        assert!(d2d_shared::prepare_dc_target(
            &rt_dc,
            dib.dc,
            &dib.bounds_rect(),
            1.0
        ));
        let mut cache = HashMap::new();
        let mut art_cache = None;
        let mut shelf_bmps = HashMap::new();
        let sample = TelemetrySample::default();
        let cpu_hist = VecDeque::new();
        let media = MediaSessionInfo::default();
        let settings = TopBarSettings::default();
        let ctx = NotchDrawCtx {
            rect: Frect::new((CANVAS_W_DIP - EXP_W) * 0.5, 0.0, EXP_W, EXP_H),
            radius: 26.0,
            scale_factor: 1.0,
            alpha_scale: 1.0,
            expand_p: 1.0,
            vol_slider_p: 0.0,
            osd_p: 0.0,
            osd_fill_p: 50.0,
            vol_fill_p: 50.0,
            dots_p: 0.0,
            hover_lift: 1.0,
            page_slide: 0.0,
            state: IslandState::Expanded,
            compact_state: IslandState::Idle,
            is_notch: true,
            bottom_anchored: false,
            has_live_backdrop: false,
            light_mode: false,
            glow_rgb: 0xA86BFF,
            settings: &settings,
            media: &media,
            toast: None,
            osd: None,
            page: NotchPage::Media,
            timer_rem: None,
            timer_total_secs: 1500,
            timer_running: false,
            pinned: false,
            date_label: "Sat 26 Dec",
            clock_text: "05:00 PM",
            battery_pct: Some(72),
            brightness_pct: 60,
            brightness_fill_p: 60.0,
            volume_pct: 50,
            volume_muted: false,
            wallpaper_playing: true,
            eq_time_sec: 1.0,
            eq_bars: [0.3, 0.5, 0.7, 0.4, 0.2],
            beat_energy: 0.4,
            squiggle_beat_scale: 1.0,
            squiggle_amp: 2.5,
            gaze_x: 0.0,
            gaze_y: 0.0,
            ear_perk: 0.0,
            eye_open: 1.0,
            blinking: false,
            happy_smile: false,
            mood: MascotMood::Calm,
            split_gap: 0.0,
            sessions_done: 0,
            goals_done: [false; 3],
            shelf_items: &[],
            telemetry: &sample,
            cpu_history: &cpu_hist,
            hover_zone: HitZone::None,
        };
        let hits = paint_living_notch_rt(
            &factory, &dwrite, &rt_base, &brush, &mut cache, &mut art_cache, &mut shelf_bmps,
            1, 1.0, (0.0, 0.0), &ctx, None, None, None, None, true,
        );
        assert!(hits.iter().any(|(_, z)| *z == HitZone::LockToggle));
        let dot_hits: Vec<Frect> = hits
            .iter()
            .filter_map(|(r, z)| matches!(z, HitZone::PageSelect(_)).then_some(*r))
            .collect();
        assert_eq!(dot_hits.len(), 5);
        assert!(dot_hits.iter().all(|r| r.w < 30.0));
    }
}
