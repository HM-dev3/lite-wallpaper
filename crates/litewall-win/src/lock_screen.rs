//! Two-layer Lock Screen engine:
//! - Layer 1 (Real Windows `Win+L` lock screen): syncs the active wallpaper poster
//!   via WinRT `Windows.System.UserProfile.LockScreen::SetImageFileAsync` on a
//!   bounded background thread. Never bypasses `Winlogon` secure desktop boundaries.
//! - Layer 2 (Live Standby Lock Screen Overlay): borderless topmost monochrome
//!   overlay covering primary or all monitors with live backdrop playback hook +
//!   zero-AI-slop Lock Screen Widgets (clock, date, weather, interactive Now Playing,
//!   battery). Dismisses on key press, click, or >16px mouse movement; optionally
//!   calls `LockWorkStation()` on wake.

use crate::d2d_shared;
use crate::dpi::dpi_for_window;
use crate::imaging;
use crate::session::local_hour_minute;
use crate::strings::to_wide;
use crate::widget_providers::{
    read_power_snapshot, MediaAction, MediaSessionInfo, MediaSessionWorker, NetFeedWorker,
    WorkerConsumer,
};
use crate::widget_render::WidgetDib;
use litewall_core::lock_screen::LockScreenSettings;
use litewall_core::Json;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, PCWSTR};
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_LIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteTextFormat,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors,
    GetMonitorInfoW, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO, SRCCOPY,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::core::PCSTR;

fn lock_windows_workstation() {
    type LockFn = unsafe extern "system" fn() -> i32;
    let user32 = to_wide("user32.dll");
    if let Ok(module) = unsafe { GetModuleHandleW(PCWSTR(user32.as_ptr())) } {
        if let Some(proc) = unsafe {
            GetProcAddress(module, PCSTR(c"LockWorkStation".as_ptr().cast()))
        } {
            let f: LockFn = unsafe { std::mem::transmute::<usize, LockFn>(proc as usize) };
            unsafe {
                let _ = f();
            }
        }
    }
}
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, RegisterClassExW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, UpdateLayeredWindow,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HWND_TOPMOST, SWP_NOACTIVATE, SW_SHOW,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCHITTEST,
    WM_PAINT, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, HTCLIENT,
};
use windows_numerics::Vector2;

const LOCK_BACKDROP_CLASS: &str = "LiteWallpaper.LockBackdrop";
const LOCK_WIDGET_CLASS: &str = "LiteWallpaper.LockWidgets";
const DISMISS_DRAG_PX: i32 = 16;
const IDLE_CHECK_INTERVAL: Duration = Duration::from_secs(5);

fn mono(gray: u8, alpha: f32) -> D2D1_COLOR_F {
    let g = f32::from(gray) / 255.0;
    D2D1_COLOR_F {
        r: g,
        g,
        b: g,
        a: alpha.clamp(0.0, 1.0),
    }
}

pub(crate) fn format_lock_clock(hour: u8, minute: u8, use_24h: bool) -> String {
    if use_24h {
        format!("{hour:02}:{minute:02}")
    } else {
        let h12 = match hour % 12 {
            0 => 12,
            v => v,
        };
        format!("{h12}:{minute:02}")
    }
}

pub(crate) fn should_trigger_idle_lock(
    enabled: bool,
    idle_minutes: u16,
    idle_ms: u64,
    active: bool,
) -> bool {
    enabled && !active && idle_minutes > 0 && idle_ms >= u64::from(idle_minutes) * 60_000
}

pub(crate) fn exceeds_dismiss_distance(origin: (i32, i32), cur: (i32, i32)) -> bool {
    let dx = (cur.0 - origin.0).abs();
    let dy = (cur.1 - origin.1).abs();
    dx > DISMISS_DRAG_PX || dy > DISMISS_DRAG_PX
}

fn current_system_idle_ms() -> u64 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        let now = unsafe { GetTickCount64() };
        let last = u64::from(info.dwTime);
        (now as u32).wrapping_sub(last as u32) as u64
    } else {
        0
    }
}

/// Layer 1: real Windows `Win+L` lock screen image sync on a bounded background thread.
fn sync_os_lock_screen_blocking(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err("Poster image file not found".into());
    }
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    // Strip Windows extended-length prefix for WinRT StorageFile compatibility.
    let raw = abs.to_string_lossy();
    let cleaned = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let hpath = HSTRING::from(cleaned);
    let file_op = StorageFile::GetFileFromPathAsync(&hpath)
        .map_err(|e| format!("Lock screen file access failed: {e}"))?;
    let file = file_op
        .join()
        .map_err(|e| format!("Lock screen file load failed: {e}"))?;
    let set_op = LockScreen::SetImageFileAsync(&file)
        .map_err(|e| format!("Windows Lock Screen API unavailable or blocked by policy: {e}"))?;
    set_op
        .join()
        .map_err(|e| format!("Windows Lock Screen update failed: {e}"))?;
    Ok("Synced to Windows Lock Screen".into())
}

#[derive(Clone, Copy, Debug)]
enum LockEvent {
    KeyPress,
    MouseDown(isize, f32, f32),
    MouseMove(i32, i32),
}

thread_local! {
    static LOCK_EVENTS: RefCell<VecDeque<LockEvent>> = const { RefCell::new(VecDeque::new()) };
}

fn push_lock_event(ev: LockEvent) {
    LOCK_EVENTS.with(|cell| {
        let mut q = cell.borrow_mut();
        if q.len() >= 64 {
            q.pop_front();
        }
        q.push_back(ev);
    });
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum LockHit {
    Prev,
    PlayPause,
    Next,
}

#[derive(Clone, Copy, Debug)]
struct Frect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Frect {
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

struct LockMonitorWindow {
    monitor: isize,
    rect: RECT,
    is_primary: bool,
    backdrop_hwnd: HWND,
    widget_hwnd: HWND,
    dpi: u32,
    dib: Option<WidgetDib>,
}

struct BackdropBitmap {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
}

impl BackdropBitmap {
    fn from_poster(path: &Path, dst_w: i32, dst_h: i32) -> Option<Self> {
        let still = imaging::read_still(path, dst_w.max(1) as u32, dst_h.max(1) as u32).ok()?;
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.0.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: still.width as i32,
                biHeight: -(still.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = (unsafe {
            CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)
        }) else {
            unsafe {
                let _ = DeleteDC(dc);
            }
            return None;
        };
        if bits.is_null() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(bmp.0));
                let _ = DeleteDC(dc);
            }
            return None;
        }
        let len = (still.width as usize) * (still.height as usize) * 4;
        if still.pixels.len() >= len {
            unsafe {
                std::ptr::copy_nonoverlapping(still.pixels.as_ptr(), bits as *mut u8, len);
            }
        }
        let old = unsafe { SelectObject(dc, HGDIOBJ(bmp.0)) };
        Some(Self {
            dc,
            bmp,
            old,
            w: still.width as i32,
            h: still.height as i32,
        })
    }
}

impl Drop for BackdropBitmap {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.0.is_null() {
                if !self.old.0.is_null() {
                    let _ = SelectObject(self.dc, self.old);
                }
                if !self.bmp.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.bmp.0));
                }
                let _ = DeleteDC(self.dc);
            }
        }
    }
}

thread_local! {
    static LOCK_BACKDROP_CACHE: RefCell<Option<(PathBuf, BackdropBitmap)>> = const { RefCell::new(None) };
}

pub struct LockScreenController {
    settings: LockScreenSettings,
    class_registered: bool,
    active: bool,
    live_video: bool,
    windows: Vec<LockMonitorWindow>,
    sync_status: Arc<Mutex<String>>,
    sync_in_flight: Arc<Mutex<bool>>,
    last_idle_check: Option<Instant>,
    last_paint_min: u32,
    move_origin: Option<(i32, i32)>,
    activated_at: Option<Instant>,
    media_worker: MediaSessionWorker,
    media_info: MediaSessionInfo,
    net_worker: NetFeedWorker,
    hits: Vec<(isize, Frect, LockHit)>,
    fmt_cache: HashMap<(u8, i32, u8), IDWriteTextFormat>,
}

impl Default for LockScreenController {
    fn default() -> Self {
        Self::new()
    }
}

impl LockScreenController {
    pub fn new() -> Self {
        Self::with_shared_workers(MediaSessionWorker::new(), NetFeedWorker::new())
    }

    pub fn with_shared_workers(
        media_worker: MediaSessionWorker,
        net_worker: NetFeedWorker,
    ) -> Self {
        Self {
            settings: LockScreenSettings::default(),
            class_registered: false,
            active: false,
            live_video: false,
            windows: Vec::new(),
            sync_status: Arc::new(Mutex::new(
                "Win+L shows synced poster · Live Standby runs live video + widgets".into(),
            )),
            sync_in_flight: Arc::new(Mutex::new(false)),
            last_idle_check: None,
            last_paint_min: u32::MAX,
            move_origin: None,
            activated_at: None,
            media_worker,
            media_info: MediaSessionInfo::default(),
            net_worker,
            hits: Vec::new(),
            fmt_cache: HashMap::new(),
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn backdrop_windows(&self) -> Vec<(HWND, RECT)> {
        self.windows
            .iter()
            .filter(|w| !w.backdrop_hwnd.0.is_null())
            .map(|w| (w.backdrop_hwnd, w.rect))
            .collect()
    }

    pub fn set_live_video_active(&mut self, live: bool) {
        self.live_video = live && self.active;
    }

    pub fn release_caches(&mut self) {
        if !self.active {
            self.fmt_cache.clear();
            LOCK_BACKDROP_CACHE.with(|cell| *cell.borrow_mut() = None);
        }
    }

    pub fn primary_backdrop_hwnd(&self) -> Option<HWND> {
        self.windows
            .iter()
            .find(|w| w.is_primary)
            .or_else(|| self.windows.first())
            .map(|w| w.backdrop_hwnd)
    }

    pub fn apply_settings(&mut self, settings: &LockScreenSettings) {
        self.settings = settings.clone();
        if self.active {
            self.render_widgets();
        }
    }

    pub fn sync_os_poster(&self, image_path: &Path) {
        if !image_path.is_file() {
            *self.sync_status.lock().unwrap() = "No poster image available for sync".into();
            return;
        }
        {
            let mut busy = self.sync_in_flight.lock().unwrap();
            if *busy {
                return;
            }
            *busy = true;
        }
        let p = image_path.to_path_buf();
        let status_out = self.sync_status.clone();
        let busy_out = self.sync_in_flight.clone();
        let _ = std::thread::Builder::new()
            .name("litewall-lock-sync".into())
            .spawn(move || {
                let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let msg = match sync_os_lock_screen_blocking(&p) {
                    Ok(ok) => ok,
                    Err(e) => e,
                };
                if hr.is_ok() {
                    unsafe {
                        CoUninitialize();
                    }
                }
                *status_out.lock().unwrap() = msg;
                *busy_out.lock().unwrap() = false;
            });
    }

    pub fn activate(&mut self, poster_path: Option<&Path>) {
        if self.active {
            return;
        }
        self.ensure_classes();
        LOCK_EVENTS.with(|c| c.borrow_mut().clear());
        self.move_origin = None;
        self.activated_at = Some(Instant::now());
        self.media_worker
            .set_enabled_for(WorkerConsumer::LockScreen, self.settings.show_media);
        if self.settings.show_weather && !self.settings.weather_city.trim().is_empty() {
            self.net_worker.configure_for(
                WorkerConsumer::LockScreen,
                true,
                &self.settings.weather_city,
                false,
                "",
            );
        }

        let mons = enum_monitors(self.settings.all_monitors);
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .map(Into::into)
            .unwrap_or_default();
        let bd_cls = to_wide(LOCK_BACKDROP_CLASS);
        let wg_cls = to_wide(LOCK_WIDGET_CLASS);

        if let Some(p) = poster_path.filter(|p| p.is_file()) {
            let (dw, dh) = mons
                .first()
                .map(|(_, r, _)| (r.right - r.left, r.bottom - r.top))
                .unwrap_or((1920, 1080));
            let bmp = BackdropBitmap::from_poster(p, dw, dh);
            LOCK_BACKDROP_CACHE.with(|cell| {
                *cell.borrow_mut() = bmp.map(|b| (p.to_path_buf(), b));
            });
        } else {
            LOCK_BACKDROP_CACHE.with(|cell| *cell.borrow_mut() = None);
        }

        for (mon, rect, is_primary) in mons {
            let w = (rect.right - rect.left).max(1);
            let h = (rect.bottom - rect.top).max(1);
            let bd_hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                    PCWSTR(bd_cls.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP,
                    rect.left,
                    rect.top,
                    w,
                    h,
                    None,
                    None,
                    Some(hinst),
                    None,
                )
            }
            .unwrap_or_default();
            if bd_hwnd.0.is_null() {
                continue;
            }
            let wg_hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    PCWSTR(wg_cls.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP,
                    rect.left,
                    rect.top,
                    w,
                    h,
                    Some(bd_hwnd),
                    None,
                    Some(hinst),
                    None,
                )
            }
            .unwrap_or_default();
            if !wg_hwnd.0.is_null() {
                unsafe {
                    SetWindowLongPtrW(wg_hwnd, GWLP_USERDATA, mon);
                    let _ = ShowWindow(bd_hwnd, SW_SHOW);
                    let _ = SetForegroundWindow(bd_hwnd);
                    let _ = ShowWindow(wg_hwnd, SW_SHOWNOACTIVATE);
                }
            }
            let dpi = dpi_for_window(bd_hwnd).max(96);
            self.windows.push(LockMonitorWindow {
                monitor: mon,
                rect,
                is_primary,
                backdrop_hwnd: bd_hwnd,
                widget_hwnd: wg_hwnd,
                dpi,
                dib: None,
            });
        }
        self.active = !self.windows.is_empty();
        self.last_paint_min = u32::MAX;
        self.render_widgets();
    }

    pub fn dismiss(&mut self, invoke_os_lock: bool) {
        if !self.active {
            return;
        }
        self.active = false;
        self.live_video = false;
        self.media_worker
            .set_enabled_for(WorkerConsumer::LockScreen, false);
        self.net_worker
            .configure_for(WorkerConsumer::LockScreen, false, "", false, "");
        self.fmt_cache.clear();
        self.hits.clear();
        for w in self.windows.drain(..) {
            unsafe {
                if !w.widget_hwnd.0.is_null() {
                    let _ = DestroyWindow(w.widget_hwnd);
                }
                if !w.backdrop_hwnd.0.is_null() {
                    let _ = DestroyWindow(w.backdrop_hwnd);
                }
            }
        }
        LOCK_BACKDROP_CACHE.with(|cell| *cell.borrow_mut() = None);
        if invoke_os_lock {
            lock_windows_workstation();
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        if self.active {
            return Some(now + Duration::from_secs(1));
        }
        if self.settings.live_standby_enabled && self.settings.idle_minutes > 0 {
            let next = self
                .last_idle_check
                .map_or(now, |t| t + IDLE_CHECK_INTERVAL);
            return Some(next);
        }
        None
    }

    /// Returns `(should_activate_idle, dismissed)`.
    pub fn tick(&mut self) -> (bool, bool) {
        let now = Instant::now();
        if !self.active {
            if self.settings.live_standby_enabled
                && self.settings.idle_minutes > 0
                && self
                    .last_idle_check
                    .is_none_or(|t| t.elapsed() >= IDLE_CHECK_INTERVAL)
            {
                self.last_idle_check = Some(now);
                let idle_ms = current_system_idle_ms();
                if should_trigger_idle_lock(
                    self.settings.live_standby_enabled,
                    self.settings.idle_minutes,
                    idle_ms,
                    false,
                ) {
                    return (true, false);
                }
            }
            return (false, false);
        }

        let grace_over = self
            .activated_at
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(650));
        let events: Vec<LockEvent> =
            LOCK_EVENTS.with(|c| c.borrow_mut().drain(..).collect());
        let mut dismissed = false;
        for ev in events {
            match ev {
                LockEvent::KeyPress if grace_over => {
                    dismissed = true;
                }
                LockEvent::MouseDown(mon, px, py) => {
                    if let Some((_, _, hit)) = self
                        .hits
                        .iter()
                        .find(|(m, r, _)| *m == mon && r.contains(px, py))
                    {
                        match hit {
                            LockHit::Prev => self.media_worker.send_action(MediaAction::Prev),
                            LockHit::PlayPause => {
                                self.media_worker.send_action(MediaAction::PlayPause)
                            }
                            LockHit::Next => self.media_worker.send_action(MediaAction::Next),
                        }
                    } else if grace_over {
                        dismissed = true;
                    }
                }
                LockEvent::MouseMove(x, y) if grace_over => {
                    if let Some(origin) = self.move_origin {
                        if exceeds_dismiss_distance(origin, (x, y)) {
                            dismissed = true;
                        }
                    } else {
                        self.move_origin = Some((x, y));
                    }
                }
                _ => {}
            }
        }
        if dismissed {
            let lock_os = self.settings.lock_windows_on_wake;
            self.dismiss(lock_os);
            return (false, true);
        }

        let (hour, min, _) = local_hour_minute();
        let min_key = u32::from(hour) * 60 + u32::from(min);
        let next_media = self.media_worker.info();
        let media_meta_changed = next_media.active != self.media_info.active
            || next_media.playing != self.media_info.playing
            || next_media.title != self.media_info.title
            || next_media.artist != self.media_info.artist;
        self.media_info = next_media;
        if min_key != self.last_paint_min || media_meta_changed {
            self.last_paint_min = min_key;
            self.render_widgets();
        }
        (false, false)
    }

    pub fn status_json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("active", self.active)
            .set("live_video", self.live_video)
            .set("sync_enabled", self.settings.sync_os_lock_wallpaper)
            .set("live_standby_enabled", self.settings.live_standby_enabled)
            .set("status_note", self.sync_status.lock().unwrap().clone());
        obj
    }

    fn ensure_classes(&mut self) {
        if self.class_registered {
            return;
        }
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .map(Into::into)
            .unwrap_or_default();
        let bd_cls = to_wide(LOCK_BACKDROP_CLASS);
        let wg_cls = to_wide(LOCK_WIDGET_CLASS);
        unsafe {
            let bwc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(backdrop_wnd_proc),
                hInstance: hinst,
                lpszClassName: PCWSTR(bd_cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&bwc);
            let wwc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(widget_wnd_proc),
                hInstance: hinst,
                lpszClassName: PCWSTR(wg_cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wwc);
        }
        self.class_registered = true;
    }

    fn render_widgets(&mut self) {
        let Some((_factory, dwrite, rt, brush, _gen)) = d2d_shared::acquire() else {
            return;
        };
        self.hits.clear();
        let (hour, min, _) = local_hour_minute();
        let clock_str = format_lock_clock(hour, min, self.settings.clock_24h);
        let date_str = format_today_date();
        let weather_str = if self.settings.show_weather && !self.settings.weather_city.trim().is_empty()
        {
            self.net_worker
                .weather(&self.settings.weather_city)
                .map(|w| format!("{:.0}° {}", w.temp_c, w.city))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let pwr = read_power_snapshot(false);
        let bat_str = if self.settings.show_battery && pwr.has_battery {
            format!(
                "{}%{}",
                pwr.battery_pct,
                if pwr.charging { "+" } else { "" }
            )
        } else {
            String::new()
        };
        let media = self.media_info.clone();
        let s = self.settings.clone();

        for w in &mut self.windows {
            if w.widget_hwnd.0.is_null() {
                continue;
            }
            let px_w = (w.rect.right - w.rect.left).max(1);
            let px_h = (w.rect.bottom - w.rect.top).max(1);
            let scale = w.dpi as f32 / 96.0;
            let dw = px_w as f32 / scale;
            let dh = px_h as f32 / scale;
            if w.dib
                .as_ref()
                .is_none_or(|d| d.width != px_w || d.height != px_h)
            {
                w.dib = WidgetDib::new(px_w, px_h);
            }
            let Some(ref mut dib) = w.dib else {
                continue;
            };
            dib.clear_transparent();
            let bind = RECT {
                left: 0,
                top: 0,
                right: px_w,
                bottom: px_h,
            };
            if !d2d_shared::prepare_dc_target(&rt, dib.dc, &bind, scale) {
                continue;
            }
            unsafe {
                rt.BeginDraw();
                rt.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));
                rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                // Subtle top-to-bottom readability scrim (zero box slop).
                brush.SetColor(&mono(0, 0.28));
                rt.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: dw,
                        bottom: dh,
                    },
                    &brush,
                );
            }

            let mut draw_text = |text: &str, r: Frect, size: f32, family: &str, weight_kind: u8, gray: u8, alpha: f32| {
                let fam_id = u8::from(family == "Consolas");
                let key = (fam_id, (size * 10.0).round() as i32, weight_kind);
                let fmt = if let Some(cached) = self.fmt_cache.get(&key) {
                    Some(cached.clone())
                } else {
                    let fam = to_wide(family);
                    let loc = to_wide("en-us");
                    let weight = match weight_kind {
                        0 => DWRITE_FONT_WEIGHT_LIGHT,
                        2 => DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        _ => DWRITE_FONT_WEIGHT_NORMAL,
                    };
                    let created = unsafe {
                        dwrite.CreateTextFormat(
                            PCWSTR(fam.as_ptr()),
                            None,
                            weight,
                            DWRITE_FONT_STYLE_NORMAL,
                            DWRITE_FONT_STRETCH_NORMAL,
                            size,
                            PCWSTR(loc.as_ptr()),
                        )
                    }
                    .ok();
                    if let Some(ref f) = created {
                        unsafe {
                            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                        }
                        self.fmt_cache.insert(key, f.clone());
                    }
                    created
                };
                if let Some(fmt) = fmt {
                    unsafe {
                        let wide: Vec<u16> = text.encode_utf16().collect();
                        brush.SetColor(&mono(gray, alpha));
                        rt.DrawText(
                            &wide,
                            &fmt,
                            &r.d2d(),
                            &brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            };

            let plate_w = 420.0f32.min(dw - 48.0);
            let plate_x = (dw - plate_w) * 0.5;
            let plate_y = dh * 0.20;
            if s.widget_surface == "glass" || s.widget_surface == "obsidian" {
                let (g, a, border_a) = if s.widget_surface == "obsidian" {
                    (10u8, 0.72, 0.24)
                } else {
                    (22u8, 0.42, 0.26)
                };
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: plate_x,
                        top: plate_y,
                        right: plate_x + plate_w,
                        bottom: plate_y + 188.0,
                    },
                    radiusX: 18.0,
                    radiusY: 18.0,
                };
                unsafe {
                    brush.SetColor(&mono(g, a));
                    rt.FillRoundedRectangle(&rr, &brush);
                    brush.SetColor(&mono(255, border_a));
                    rt.DrawRoundedRectangle(&rr, &brush, 1.0, None);
                }
            }

            if s.show_date {
                draw_text(
                    &date_str,
                    Frect {
                        x: plate_x,
                        y: plate_y + 18.0,
                        w: plate_w,
                        h: 22.0,
                    },
                    14.0,
                    "Segoe UI",
                    1,
                    232,
                    0.88,
                );
            }
            if s.show_clock {
                let (fam, weight_kind, sz) = match s.clock_style.as_str() {
                    "mono" => ("Consolas", 1, 92.0),
                    "minimal" => ("Segoe UI", 0, 108.0),
                    _ => ("Segoe UI", 2, 114.0),
                };
                draw_text(
                    &clock_str,
                    Frect {
                        x: plate_x,
                        y: plate_y + 34.0,
                        w: plate_w,
                        h: 122.0,
                    },
                    sz,
                    fam,
                    weight_kind,
                    255,
                    0.96,
                );
            }

            let mut meta_parts = Vec::new();
            if !weather_str.is_empty() {
                meta_parts.push(weather_str.clone());
            }
            if !bat_str.is_empty() {
                meta_parts.push(format!("BAT {bat_str}"));
            }
            if !meta_parts.is_empty() {
                draw_text(
                    &meta_parts.join("   ·   "),
                    Frect {
                        x: plate_x,
                        y: plate_y + 154.0,
                        w: plate_w,
                        h: 22.0,
                    },
                    12.5,
                    "Segoe UI",
                    1,
                    220,
                    0.82,
                );
            }

            if s.show_media && media.active && !media.title.is_empty() {
                let my = dh - 118.0;
                unsafe {
                    brush.SetColor(&mono(255, 0.16));
                    rt.DrawLine(
                        Vector2::new(dw * 0.5 - 120.0, my - 10.0),
                        Vector2::new(dw * 0.5 + 120.0, my - 10.0),
                        &brush,
                        0.75,
                        None,
                    );
                }
                let track = if media.artist.is_empty() {
                    media.title.clone()
                } else {
                    format!("{}  ·  {}", media.title, media.artist)
                };
                draw_text(
                    &track,
                    Frect {
                        x: dw * 0.5 - 240.0,
                        y: my,
                        w: 480.0,
                        h: 24.0,
                    },
                    13.0,
                    "Segoe UI",
                    2,
                    245,
                    0.92,
                );
                let btns = [
                    (LockHit::Prev, "‹"),
                    (
                        LockHit::PlayPause,
                        if media.playing { "❚❚" } else { "▶" },
                    ),
                    (LockHit::Next, "›"),
                ];
                let bx0 = dw * 0.5 - 54.0;
                for (i, (hit, glyph)) in btns.into_iter().enumerate() {
                    let br = Frect {
                        x: bx0 + i as f32 * 38.0,
                        y: my + 28.0,
                        w: 32.0,
                        h: 28.0,
                    };
                    draw_text(glyph, br, 16.0, "Segoe UI", 1, 250, 0.94);
                    self.hits.push((w.monitor, br, hit));
                }
            }

            draw_text(
                "Move mouse or press any key to unlock",
                Frect {
                    x: 0.0,
                    y: dh - 36.0,
                    w: dw,
                    h: 20.0,
                },
                11.0,
                "Segoe UI",
                1,
                215,
                0.58,
            );

            unsafe {
                let _ = rt.EndDraw(None, None);
                let pt_src = POINT { x: 0, y: 0 };
                let pt_dst = POINT {
                    x: w.rect.left,
                    y: w.rect.top,
                };
                let sz = SIZE {
                    cx: px_w,
                    cy: px_h,
                };
                let blend = BLENDFUNCTION {
                    BlendOp: 0,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: 1,
                };
                let _ = UpdateLayeredWindow(
                    w.widget_hwnd,
                    None,
                    Some(&pt_dst),
                    Some(&sz),
                    Some(dib.dc),
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                let _ = SetWindowPos(
                    w.widget_hwnd,
                    Some(HWND_TOPMOST),
                    w.rect.left,
                    w.rect.top,
                    px_w,
                    px_h,
                    SWP_NOACTIVATE,
                );
            }
        }
    }
}

impl Drop for LockScreenController {
    fn drop(&mut self) {
        self.dismiss(false);
    }
}

fn format_today_date() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    let dow = match st.wDayOfWeek {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        _ => "Saturday",
    };
    let mon = match st.wMonth {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    };
    format!("{dow}, {mon} {}", st.wDay)
}

fn enum_monitors(all_monitors: bool) -> Vec<(isize, RECT, bool)> {
    struct Ctx {
        all: bool,
        list: Vec<(isize, RECT, bool)>,
    }
    unsafe extern "system" fn cb(
        mon: HMONITOR,
        _hdc: HDC,
        _rc: *mut RECT,
        lparam: LPARAM,
    ) -> windows::core::BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info).as_bool() {
            let is_primary = (info.dwFlags & 1) != 0;
            if ctx.all || is_primary {
                ctx.list.push((mon.0 as isize, info.rcMonitor, is_primary));
            }
        }
        windows::core::BOOL(1)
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

unsafe extern "system" fn backdrop_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, FillRect, GetStockObject, BLACK_BRUSH, HBRUSH, PAINTSTRUCT};
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
            LOCK_BACKDROP_CACHE.with(|cell| {
                if let Some((_, ref bmp)) = *cell.borrow() {
                    let _ = BitBlt(hdc, 0, 0, rc.right.min(bmp.w), rc.bottom.min(bmp.h), Some(bmp.dc), 0, 0, SRCCOPY);
                } else {
                    let black = HBRUSH(GetStockObject(BLACK_BRUSH).0);
                    let _ = FillRect(hdc, &rc, black);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            push_lock_event(LockEvent::KeyPress);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            push_lock_event(LockEvent::MouseDown(0, -1.0, -1.0));
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let raw = lp.0 as i32;
            push_lock_event(LockEvent::MouseMove((raw as i16) as i32, ((raw >> 16) as i16) as i32));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn widget_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_KEYDOWN => {
            push_lock_event(LockEvent::KeyPress);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let mon = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            let dpi = dpi_for_window(hwnd).max(96) as f32;
            let raw = lp.0 as i32;
            let px = (raw as i16) as f32 * 96.0 / dpi;
            let py = ((raw >> 16) as i16) as f32 * 96.0 / dpi;
            push_lock_event(LockEvent::MouseDown(mon, px, py));
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let raw = lp.0 as i32;
            push_lock_event(LockEvent::MouseMove((raw as i16) as i32, ((raw >> 16) as i16) as i32));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_idle_dismiss_and_monochrome_helpers_work() {
        assert_eq!(format_lock_clock(0, 5, false), "12:05");
        assert_eq!(format_lock_clock(13, 9, false), "1:09");
        assert_eq!(format_lock_clock(13, 9, true), "13:09");
        assert!(!should_trigger_idle_lock(false, 5, 999_999, false));
        assert!(!should_trigger_idle_lock(true, 0, 999_999, false));
        assert!(!should_trigger_idle_lock(true, 5, 299_999, false));
        assert!(should_trigger_idle_lock(true, 5, 300_000, false));
        assert!(!should_trigger_idle_lock(true, 5, 300_000, true));
        assert!(!exceeds_dismiss_distance((100, 100), (112, 110)));
        assert!(exceeds_dismiss_distance((100, 100), (120, 100)));
        let c = mono(210, 0.7);
        assert_eq!(c.r, c.g);
        assert_eq!(c.g, c.b);
    }
}
