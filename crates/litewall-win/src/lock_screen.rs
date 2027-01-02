//! Two-layer Lock Screen engine:
//! - Layer 1 (Real Windows `Win+L` lock screen): syncs the active wallpaper poster
//!   via WinRT `Windows.System.UserProfile.LockScreen::SetImageFileAsync` on a
//!   bounded background thread, switching away from Spotlight/Slideshow when needed
//!   and respecting organization policy locks. Never bypasses `Winlogon`.
//! - Layer 2 (Live Standby / Screensaver Lock Screen Overlay): borderless topmost
//!   monochrome overlay covering primary or all monitors with a live DXGI backdrop
//!   window + full-bleed cover-fit poster fallback + Lock Screen Widgets (clock,
//!   date, weather, interactive Now Playing, battery).
//!
//! Dismissal safety: `tick()` never destroys backdrop windows internally. It
//! returns `LockTickOutcome` so the runtime stops `lock_media` (`VideoSession`)
//! BEFORE `dismiss()` destroys the HWNDs.

use crate::d2d_shared;
use crate::dpi::{dpi_for_window, set_thread_dpi_awareness_context};
use crate::imaging;
use crate::paths;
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
use windows::core::{HSTRING, PCSTR, PCWSTR};
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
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
    BeginPaint, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint,
    EnumDisplayMonitors, FillRect, GetMonitorInfoW, GetStockObject, InvalidateRect, ScreenToClient,
    SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt, ValidateRect, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLACK_BRUSH, BLENDFUNCTION, DIB_RGB_COLORS, HALFTONE, HBITMAP,
    HBRUSH, HDC, HGDIOBJ, HMONITOR, MONITORINFO, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_DWORD, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, SetFocus, LASTINPUTINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, LoadCursorW, PostMessageW,
    RegisterClassExW, SetCursor, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HTCLIENT, HTTRANSPARENT,
    HWND_TOPMOST, IDC_HAND, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
    SW_SHOW, SW_SHOWNOACTIVATE, ULW_ALPHA, WINDOW_EX_STYLE, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_PAINT,
    WM_RBUTTONDOWN, WM_SETCURSOR, WM_SYSKEYDOWN, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_numerics::Vector2;

const LOCK_BACKDROP_CLASS: &str = "LiteWallpaper.LockBackdrop";
const LOCK_VIDEO_CLASS: &str = "LiteWallpaper.LockVideo";
const LOCK_WIDGET_CLASS: &str = "LiteWallpaper.LockWidgets";
const DISMISS_DRAG_PX: i32 = 16;
const IDLE_CHECK_INTERVAL: Duration = Duration::from_secs(5);
const ACTIVE_TICK_INTERVAL: Duration = Duration::from_millis(60);
const GRACE_PERIOD: Duration = Duration::from_millis(850);
const MAX_LAUNCH_WAIT: Duration = Duration::from_millis(4000);

fn lock_windows_workstation() {
    type LockFn = unsafe extern "system" fn() -> i32;
    let user32 = to_wide("user32.dll");
    if let Ok(module) = unsafe { GetModuleHandleW(PCWSTR(user32.as_ptr())) } {
        if let Some(proc) =
            unsafe { GetProcAddress(module, PCSTR(c"LockWorkStation".as_ptr().cast())) }
        {
            let f: LockFn = unsafe { std::mem::transmute::<usize, LockFn>(proc as usize) };
            unsafe {
                let _ = f();
            }
        }
    }
}

struct DpiContextGuard(DPI_AWARENESS_CONTEXT);

impl DpiContextGuard {
    fn push(ctx: DPI_AWARENESS_CONTEXT) -> Self {
        Self(set_thread_dpi_awareness_context(ctx))
    }
}

impl Drop for DpiContextGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            let _ = set_thread_dpi_awareness_context(self.0);
        }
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

pub(crate) fn should_arm_grace(elapsed: Duration, launch_keys_held: bool) -> bool {
    elapsed >= GRACE_PERIOD && (!launch_keys_held || elapsed >= MAX_LAUNCH_WAIT)
}

fn any_launch_key_held(hotkey_spec: &str) -> bool {
    let is_down = |vk: i32| (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0;
    for vk in [0x01, 0x02, 0x04, 0x10, 0x11, 0x12, 0x5B, 0x5C] {
        if is_down(vk) {
            return true;
        }
    }
    if let Some(binding) = litewall_core::settings::parse_hotkey_binding(hotkey_spec) {
        if let Some(vk) = crate::hotkeys::vk_from_key_name(&binding.key) {
            if is_down(vk as i32) {
                return true;
            }
        }
    }
    false
}

fn poster_sync_key(path: &Path) -> Option<(PathBuf, u64, u64)> {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let facts = crate::fileio::file_facts(&abs).ok()?;
    Some((abs, facts.size, facts.modified))
}

/// Computes a centered cover-fit source rectangle `(sx, sy, sw, sh)` matching
/// `(dst_w, dst_h)` aspect ratio without distorting or leaving blank bars.
pub(crate) fn compute_cover_src_rect(
    src_w: i32,
    src_h: i32,
    dst_w: i32,
    dst_h: i32,
) -> (i32, i32, i32, i32) {
    if src_w <= 0 || src_h <= 0 || dst_w <= 0 || dst_h <= 0 {
        return (0, 0, src_w.max(1), src_h.max(1));
    }
    let lhs = i64::from(src_w) * i64::from(dst_h);
    let rhs = i64::from(dst_w) * i64::from(src_h);
    if lhs > rhs {
        let sw = ((i64::from(src_h) * i64::from(dst_w)) / i64::from(dst_h))
            .clamp(1, i64::from(src_w)) as i32;
        let sx = (src_w - sw) / 2;
        (sx, 0, sw, src_h)
    } else {
        let sh = ((i64::from(src_w) * i64::from(dst_h)) / i64::from(dst_w))
            .clamp(1, i64::from(src_h)) as i32;
        let sy = (src_h - sh) / 2;
        (0, sy, src_w, sh)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LockTickOutcome {
    pub activate_idle: bool,
    pub dismiss: bool,
    pub invoke_os_lock: bool,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_active_dismiss(
    grace_over: bool,
    key_or_click_dismiss: bool,
    move_origin: Option<(i32, i32)>,
    last_cursor_pos: Option<(i32, i32)>,
    cursor_now: Option<(i32, i32)>,
    baseline_input_tick: u32,
    current_input_tick: u32,
    handled_media_click: bool,
    preview_only: bool,
    lock_windows_on_wake: bool,
) -> LockTickOutcome {
    if !grace_over {
        return LockTickOutcome::default();
    }
    let moved = move_origin
        .zip(cursor_now)
        .is_some_and(|(o, c)| exceeds_dismiss_distance(o, c));
    let cursor_changed = last_cursor_pos.is_some() && cursor_now != last_cursor_pos;
    // Ignore input-tick advances caused solely by tiny mouse jitter inside the deadzone;
    // still wake on keyboard/touch/wheel input when the cursor stayed stationary.
    let non_mouse_input_advanced = !handled_media_click
        && !cursor_changed
        && baseline_input_tick != 0
        && current_input_tick != baseline_input_tick;
    if key_or_click_dismiss || moved || non_mouse_input_advanced {
        LockTickOutcome {
            activate_idle: false,
            dismiss: true,
            invoke_os_lock: !preview_only && lock_windows_on_wake,
        }
    } else {
        LockTickOutcome::default()
    }
}

fn current_last_input_tick() -> u32 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        info.dwTime
    } else {
        0
    }
}

fn current_system_idle_ms() -> u64 {
    let last = current_last_input_tick();
    if last == 0 {
        return 0;
    }
    let now = unsafe { GetTickCount64() };
    (now as u32).wrapping_sub(last) as u64
}

fn cursor_screen_pos() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
        Some((pt.x, pt.y))
    } else {
        None
    }
}

fn reg_read_dword(root: HKEY, subkey: &str, name: &str) -> Option<u32> {
    let sk = to_wide(subkey);
    let vn = to_wide(name);
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(sk.as_ptr()),
            PCWSTR(vn.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast()),
            Some(&mut size),
        )
    };
    (status.0 == 0).then_some(data)
}

fn reg_read_sz_nonempty(root: HKEY, subkey: &str, name: &str) -> bool {
    let sk = to_wide(subkey);
    let vn = to_wide(name);
    let mut buf = [0u16; 512];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(sk.as_ptr()),
            PCWSTR(vn.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.0 != 0 {
        return false;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    !String::from_utf16_lossy(&buf[..end]).trim().is_empty()
}

fn reg_write_dword_if_exists_nonzero(root: HKEY, subkey: &str, name: &str, val: u32) {
    let Some(cur) = reg_read_dword(root, subkey, name) else {
        return;
    };
    if cur == val {
        return;
    }
    let sk = to_wide(subkey);
    let vn = to_wide(name);
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(root, PCWSTR(sk.as_ptr()), None, KEY_SET_VALUE, &mut key) }.0 == 0
        && !key.is_invalid()
    {
        let bytes = val.to_le_bytes();
        let _ = unsafe { RegSetValueExW(key, PCWSTR(vn.as_ptr()), None, REG_DWORD, Some(&bytes)) };
        let _ = unsafe { RegCloseKey(key) };
    }
}

fn check_lock_screen_policy_blocked() -> bool {
    const POLICY_KEY: &str = r"Software\Policies\Microsoft\Windows\Personalization";
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if reg_read_dword(root, POLICY_KEY, "NoChangingLockScreen") == Some(1) {
            return true;
        }
        if reg_read_sz_nonempty(root, POLICY_KEY, "LockScreenImage") {
            return true;
        }
    }
    false
}

/// Ensures Windows Lock Screen is in Picture mode rather than Spotlight or Slideshow
/// so `LockScreen::SetImageFileAsync` actually displays on `Win+L`.
fn disable_os_spotlight_and_slideshow() {
    reg_write_dword_if_exists_nonzero(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        "RotatingLockScreenEnabled",
        0,
    );
    reg_write_dword_if_exists_nonzero(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Lock Screen",
        "SlideshowEnabled",
        0,
    );
}

fn apply_winrt_lock_image(path_str: &str) -> Result<(), String> {
    let hpath = HSTRING::from(path_str);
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
    Ok(())
}

/// Layer 1: real Windows `Win+L` lock screen image sync on a bounded background thread.
fn sync_os_lock_screen_blocking(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err("Poster image file not found".into());
    }
    if check_lock_screen_policy_blocked() {
        return Err("Windows Lock Screen is locked by organization policy".into());
    }
    disable_os_spotlight_and_slideshow();
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    // Strip Windows extended-length prefix for WinRT StorageFile compatibility.
    let raw = abs.to_string_lossy();
    let cleaned = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let needs_copy = cleaned.starts_with(r"\\");
    if !needs_copy && apply_winrt_lock_image(cleaned).is_ok() {
        return Ok("Win+L poster synced · Live Lock: Ctrl+Alt+L".into());
    }
    // Materialize a clean local copy in our posters folder and retry.
    let ext = abs
        .extension()
        .and_then(|s| s.to_str())
        .filter(|s| matches!(s.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "bmp"))
        .unwrap_or("png");
    let dst_dir = paths::poster_directory()
        .unwrap_or_else(|_| std::env::temp_dir().join("LiteWallpaper"));
    let _ = std::fs::create_dir_all(&dst_dir);
    let dst = dst_dir.join(format!("win-lock-sync.{ext}"));
    if std::fs::copy(&abs, &dst).is_ok() {
        let d_raw = dst.to_string_lossy();
        let d_clean = d_raw.strip_prefix(r"\\?\").unwrap_or(&d_raw);
        match apply_winrt_lock_image(d_clean) {
            Ok(()) => return Ok("Win+L poster synced · Live Lock: Ctrl+Alt+L".into()),
            Err(e) => return Err(e),
        }
    }
    apply_winrt_lock_image(cleaned).map(|()| "Win+L poster synced · Live Lock: Ctrl+Alt+L".into())
}

fn force_foreground_topmost(hwnd: HWND, rect: RECT) {
    let w = (rect.right - rect.left).max(1);
    let h = (rect.bottom - rect.top).max(1);
    let fg = unsafe { GetForegroundWindow() };
    let cur_tid = unsafe { GetCurrentThreadId() };
    let fg_tid = if !fg.0.is_null() {
        unsafe { GetWindowThreadProcessId(fg, None) }
    } else {
        0
    };
    let attached = fg_tid != 0
        && fg_tid != cur_tid
        && unsafe { AttachThreadInput(cur_tid, fg_tid, true) }.as_bool();
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            rect.left,
            rect.top,
            w,
            h,
            SWP_SHOWWINDOW,
        );
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
    }
    if attached {
        unsafe {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum LockEvent {
    KeyPress,
    MouseDown(isize, f32, f32),
    DismissInput,
}

thread_local! {
    static LOCK_EVENTS: RefCell<VecDeque<LockEvent>> = const { RefCell::new(VecDeque::new()) };
    static LOCK_MEDIA_HITS: RefCell<Vec<(isize, Frect)>> = const { RefCell::new(Vec::new()) };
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

fn point_in_media_hit(hwnd: HWND) -> bool {
    let mon = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return false;
    }
    if !unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
        return false;
    }
    let dpi = dpi_for_window(hwnd).max(96) as f32;
    let px = pt.x as f32 * 96.0 / dpi;
    let py = pt.y as f32 * 96.0 / dpi;
    LOCK_MEDIA_HITS.with(|cell| {
        cell.borrow()
            .iter()
            .any(|(m, r)| *m == mon && r.contains(px, py))
    })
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
    video_hwnd: HWND,
    widget_hwnd: HWND,
    dpi: u32,
    dib: Option<WidgetDib>,
    blank_cleared: bool,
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
    preview_only: bool,
    windows: Vec<LockMonitorWindow>,
    sync_status: Arc<Mutex<String>>,
    sync_in_flight: Arc<Mutex<bool>>,
    pending_sync: Arc<Mutex<Option<PathBuf>>>,
    last_synced_poster: Arc<Mutex<Option<(PathBuf, u64, u64)>>>,
    last_video_error: String,
    notify_hwnd: isize,
    notify_msg: u32,
    last_idle_check: Option<Instant>,
    last_paint_min: u32,
    last_net_gen: u64,
    last_battery_key: (bool, u8, bool),
    move_origin: Option<(i32, i32)>,
    last_cursor_pos: Option<(i32, i32)>,
    last_input_tick: u32,
    grace_armed: bool,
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
            preview_only: false,
            windows: Vec::new(),
            sync_status: Arc::new(Mutex::new(
                "Win+L sync ready · Live Lock: Ctrl+Alt+L".into(),
            )),
            sync_in_flight: Arc::new(Mutex::new(false)),
            pending_sync: Arc::new(Mutex::new(None)),
            last_synced_poster: Arc::new(Mutex::new(None)),
            last_video_error: String::new(),
            notify_hwnd: 0,
            notify_msg: 0,
            last_idle_check: None,
            last_paint_min: u32::MAX,
            last_net_gen: 0,
            last_battery_key: (false, 0, false),
            move_origin: None,
            last_cursor_pos: None,
            last_input_tick: 0,
            grace_armed: false,
            activated_at: None,
            media_worker,
            media_info: MediaSessionInfo::default(),
            net_worker,
            hits: Vec::new(),
            fmt_cache: HashMap::new(),
        }
    }

    pub fn set_notify_target(&mut self, hwnd: HWND, msg: u32) {
        self.notify_hwnd = hwnd.0 as isize;
        self.notify_msg = msg;
    }

    pub fn set_sync_status(&self, msg: &str) {
        *self.sync_status.lock().unwrap() = msg.to_string();
    }

    pub fn set_video_error(&mut self, msg: &str) {
        self.last_video_error = msg.to_string();
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn is_preview_only(&self) -> bool {
        self.preview_only
    }

    pub fn backdrop_windows(&self) -> Vec<(HWND, RECT)> {
        self.windows
            .iter()
            .filter_map(|w| {
                let target = if !w.video_hwnd.0.is_null() {
                    w.video_hwnd
                } else {
                    w.backdrop_hwnd
                };
                (!target.0.is_null()).then_some((target, w.rect))
            })
            .collect()
    }

    pub fn set_live_video_active(&mut self, live: bool) {
        let next = live && self.active;
        if self.live_video != next {
            self.live_video = next;
            for w in &self.windows {
                unsafe {
                    if next {
                        if !w.video_hwnd.0.is_null() {
                            let _ = ShowWindow(w.video_hwnd, SW_SHOWNOACTIVATE);
                        }
                        if !w.widget_hwnd.0.is_null() {
                            let _ = SetWindowPos(
                                w.widget_hwnd,
                                Some(HWND_TOPMOST),
                                0,
                                0,
                                0,
                                0,
                                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                            );
                        }
                    } else {
                        if !w.video_hwnd.0.is_null() {
                            let _ = ShowWindow(w.video_hwnd, SW_HIDE);
                        }
                        if !w.backdrop_hwnd.0.is_null() {
                            let _ = InvalidateRect(Some(w.backdrop_hwnd), None, false);
                        }
                    }
                }
            }
        }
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
            self.net_worker.configure_for(
                WorkerConsumer::LockScreen,
                self.settings.show_weather,
                &self.settings.weather_city,
                false,
                "",
            );
            self.media_worker
                .set_enabled_for(WorkerConsumer::LockScreen, self.settings.show_media);
            self.last_paint_min = u32::MAX;
            self.render_widgets();
        }
    }

    pub fn sync_os_poster_force(&self, image_path: &Path) {
        *self.last_synced_poster.lock().unwrap() = None;
        self.sync_os_poster(image_path);
    }

    pub fn sync_os_poster(&self, image_path: &Path) {
        if !image_path.is_file() {
            *self.sync_status.lock().unwrap() = "No poster image available for sync".into();
            return;
        }
        if let Some(key) = poster_sync_key(image_path) {
            if self.last_synced_poster.lock().unwrap().as_ref() == Some(&key) {
                return;
            }
        }
        {
            *self.pending_sync.lock().unwrap() = Some(image_path.to_path_buf());
            let mut busy = self.sync_in_flight.lock().unwrap();
            if *busy {
                return;
            }
            *busy = true;
        }
        let status_out = self.sync_status.clone();
        let busy_out = self.sync_in_flight.clone();
        let pending_out = self.pending_sync.clone();
        let synced_out = self.last_synced_poster.clone();
        let wake_hwnd = self.notify_hwnd;
        let wake_msg = self.notify_msg;
        let _ = std::thread::Builder::new()
            .name("litewall-lock-sync".into())
            .spawn(move || {
                let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                loop {
                    let next = pending_out.lock().unwrap().take();
                    let Some(p) = next else {
                        let mut busy = busy_out.lock().unwrap();
                        if pending_out.lock().unwrap().is_none() {
                            *busy = false;
                            break;
                        }
                        continue;
                    };
                    let key = poster_sync_key(&p);
                    let msg = match sync_os_lock_screen_blocking(&p) {
                        Ok(ok) => {
                            if let Some(k) = key {
                                *synced_out.lock().unwrap() = Some(k);
                            }
                            ok
                        }
                        Err(e) => e,
                    };
                    *status_out.lock().unwrap() = msg;
                    if wake_hwnd != 0 && wake_msg != 0 {
                        let hwnd = HWND(wake_hwnd as *mut core::ffi::c_void);
                        unsafe {
                            let _ = PostMessageW(Some(hwnd), wake_msg, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                if hr.is_ok() {
                    unsafe {
                        CoUninitialize();
                    }
                }
            });
    }

    pub fn activate(&mut self, poster_path: Option<&Path>, preview_only: bool) {
        if self.active {
            return;
        }
        let _dpi_guard = DpiContextGuard::push(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        self.ensure_classes();
        LOCK_EVENTS.with(|c| c.borrow_mut().clear());
        LOCK_MEDIA_HITS.with(|c| c.borrow_mut().clear());
        self.live_video = false;
        self.preview_only = preview_only;
        self.last_video_error.clear();
        self.move_origin = None;
        self.last_cursor_pos = None;
        self.last_input_tick = 0;
        self.grace_armed = false;
        self.activated_at = None;
        self.media_worker
            .set_enabled_for(WorkerConsumer::LockScreen, self.settings.show_media);
        self.net_worker.configure_for(
            WorkerConsumer::LockScreen,
            self.settings.show_weather,
            &self.settings.weather_city,
            false,
            "",
        );

        let mons = enum_monitors(self.settings.all_monitors);
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .map(Into::into)
            .unwrap_or_default();
        let bd_cls = to_wide(LOCK_BACKDROP_CLASS);
        let vid_cls = to_wide(LOCK_VIDEO_CLASS);
        let wg_cls = to_wide(LOCK_WIDGET_CLASS);

        if let Some(p) = poster_path.filter(|p| p.is_file()) {
            let max_w = mons
                .iter()
                .map(|(_, r, _)| r.right - r.left)
                .max()
                .unwrap_or(1920)
                .max(1);
            let max_h = mons
                .iter()
                .map(|(_, r, _)| r.bottom - r.top)
                .max()
                .unwrap_or(1080)
                .max(1);
            let bmp = BackdropBitmap::from_poster(p, max_w, max_h);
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
                    WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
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
            let vid_hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    PCWSTR(vid_cls.as_ptr()),
                    PCWSTR::null(),
                    WS_CHILD | WS_CLIPSIBLINGS,
                    0,
                    0,
                    w,
                    h,
                    Some(bd_hwnd),
                    None,
                    Some(hinst),
                    None,
                )
            }
            .unwrap_or_default();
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
                    let _ = SetWindowPos(
                        bd_hwnd,
                        Some(HWND_TOPMOST),
                        rect.left,
                        rect.top,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    let _ = ShowWindow(wg_hwnd, SW_SHOWNOACTIVATE);
                }
            }
            let dpi = dpi_for_window(bd_hwnd).max(96);
            self.windows.push(LockMonitorWindow {
                monitor: mon,
                rect,
                is_primary,
                backdrop_hwnd: bd_hwnd,
                video_hwnd: vid_hwnd,
                widget_hwnd: wg_hwnd,
                dpi,
                dib: None,
                blank_cleared: false,
            });
        }
        // Raise and focus primary backdrop last so Windows Taskbar drops behind and keys arrive.
        if let Some(primary) = self
            .windows
            .iter()
            .find(|w| w.is_primary)
            .or_else(|| self.windows.first())
        {
            force_foreground_topmost(primary.backdrop_hwnd, primary.rect);
        }
        for w in &self.windows {
            if !w.widget_hwnd.0.is_null() {
                let pw = (w.rect.right - w.rect.left).max(1);
                let ph = (w.rect.bottom - w.rect.top).max(1);
                unsafe {
                    let _ = SetWindowPos(
                        w.widget_hwnd,
                        Some(HWND_TOPMOST),
                        w.rect.left,
                        w.rect.top,
                        pw,
                        ph,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        }
        self.active = !self.windows.is_empty();
        self.last_paint_min = u32::MAX;
        self.last_net_gen = self.net_worker.generation();
        let pwr = read_power_snapshot(false);
        self.last_battery_key = (pwr.has_battery, pwr.battery_pct, pwr.charging);
        self.media_info = self.media_worker.info();
        self.render_widgets();
        // Start grace timer only after decode, window creation, raise, and initial widget paint.
        self.activated_at = Some(Instant::now());
    }

    /// Destroys Lock Screen windows and releases caches. Call `stop_lock_media()`
    /// BEFORE calling `dismiss()` so DXGI swapchains never race HWND destruction.
    pub fn dismiss(&mut self, invoke_os_lock: bool) {
        LOCK_MEDIA_HITS.with(|c| c.borrow_mut().clear());
        LOCK_EVENTS.with(|c| c.borrow_mut().clear());
        if !self.active && self.windows.is_empty() {
            return;
        }
        self.active = false;
        self.live_video = false;
        self.preview_only = false;
        self.grace_armed = false;
        self.move_origin = None;
        self.last_cursor_pos = None;
        self.last_input_tick = 0;
        self.activated_at = None;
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
                if !w.video_hwnd.0.is_null() {
                    let _ = DestroyWindow(w.video_hwnd);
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
            return Some(now + ACTIVE_TICK_INTERVAL);
        }
        if self.settings.live_standby_enabled && self.settings.idle_minutes > 0 {
            let next = self
                .last_idle_check
                .map_or(now, |t| t + IDLE_CHECK_INTERVAL);
            return Some(next);
        }
        None
    }

    /// Evaluates idle trigger (when inactive) or wake/dismiss input (when active).
    /// Never calls `dismiss()` internally so the caller can stop video sessions first.
    pub fn tick(&mut self, suppress_idle: bool) -> LockTickOutcome {
        let now = Instant::now();
        if !self.active {
            if self.settings.live_standby_enabled
                && self.settings.idle_minutes > 0
                && self
                    .last_idle_check
                    .is_none_or(|t| t.elapsed() >= IDLE_CHECK_INTERVAL)
            {
                self.last_idle_check = Some(now);
                if !suppress_idle {
                    let idle_ms = current_system_idle_ms();
                    if should_trigger_idle_lock(
                        self.settings.live_standby_enabled,
                        self.settings.idle_minutes,
                        idle_ms,
                        false,
                    ) {
                        return LockTickOutcome {
                            activate_idle: true,
                            dismiss: false,
                            invoke_os_lock: false,
                        };
                    }
                }
            }
            return LockTickOutcome::default();
        }

        let elapsed = self.activated_at.map_or(Duration::ZERO, |t| t.elapsed());
        let events: Vec<LockEvent> = LOCK_EVENTS.with(|c| c.borrow_mut().drain(..).collect());
        if !self.grace_armed {
            if !should_arm_grace(elapsed, any_launch_key_held(&self.settings.hotkey)) {
                return LockTickOutcome::default();
            }
            self.grace_armed = true;
            let pos = cursor_screen_pos();
            self.move_origin = pos;
            self.last_cursor_pos = pos;
            self.last_input_tick = current_last_input_tick();
            return LockTickOutcome::default();
        }

        let mut key_or_click_dismiss = false;
        let mut handled_media_click = false;
        for ev in events {
            match ev {
                LockEvent::KeyPress | LockEvent::DismissInput => {
                    key_or_click_dismiss = true;
                }
                LockEvent::MouseDown(mon, px, py) => {
                    if let Some((_, _, hit)) = self
                        .hits
                        .iter()
                        .find(|(m, r, _)| *m == mon && r.contains(px, py))
                    {
                        handled_media_click = true;
                        match hit {
                            LockHit::Prev => self.media_worker.send_action(MediaAction::Prev),
                            LockHit::PlayPause => {
                                self.media_worker.send_action(MediaAction::PlayPause)
                            }
                            LockHit::Next => self.media_worker.send_action(MediaAction::Next),
                        }
                    } else {
                        key_or_click_dismiss = true;
                    }
                }
            }
        }
        let cur_pos = cursor_screen_pos();
        let cur_tick = current_last_input_tick();
        if handled_media_click {
            self.move_origin = cur_pos;
            self.last_cursor_pos = cur_pos;
            self.last_input_tick = cur_tick;
        }
        let outcome = evaluate_active_dismiss(
            true,
            key_or_click_dismiss,
            self.move_origin,
            self.last_cursor_pos,
            cur_pos,
            self.last_input_tick,
            cur_tick,
            handled_media_click,
            self.preview_only,
            self.settings.lock_windows_on_wake,
        );
        if outcome.dismiss {
            return outcome;
        }
        if cur_pos != self.last_cursor_pos {
            self.last_cursor_pos = cur_pos;
            self.last_input_tick = cur_tick;
        }

        let (hour, min, _) = local_hour_minute();
        let min_key = u32::from(hour) * 60 + u32::from(min);
        let next_media = self.media_worker.info();
        let media_meta_changed = next_media.active != self.media_info.active
            || next_media.playing != self.media_info.playing
            || next_media.title != self.media_info.title
            || next_media.artist != self.media_info.artist;
        self.media_info = next_media;
        let net_gen = self.net_worker.generation();
        let pwr = read_power_snapshot(false);
        let bat_key = (pwr.has_battery, pwr.battery_pct, pwr.charging);
        if min_key != self.last_paint_min
            || media_meta_changed
            || net_gen != self.last_net_gen
            || bat_key != self.last_battery_key
        {
            self.last_paint_min = min_key;
            self.last_net_gen = net_gen;
            self.last_battery_key = bat_key;
            self.render_widgets();
        }
        LockTickOutcome::default()
    }

    pub fn status_json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("active", self.active)
            .set("live_video", self.live_video)
            .set("preview_only", self.preview_only)
            .set("sync_enabled", self.settings.sync_os_lock_wallpaper)
            .set("live_standby_enabled", self.settings.live_standby_enabled)
            .set("screensaver_mode", self.settings.screensaver_mode)
            .set("status_note", self.sync_status.lock().unwrap().clone())
            .set("last_video_error", self.last_video_error.clone());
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
        let vid_cls = to_wide(LOCK_VIDEO_CLASS);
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
            let vwc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(video_wnd_proc),
                hInstance: hinst,
                lpszClassName: PCWSTR(vid_cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&vwc);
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
        self.hits.clear();
        LOCK_MEDIA_HITS.with(|c| c.borrow_mut().clear());
        let (hour, min, _) = local_hour_minute();
        let clock_str = format_lock_clock(hour, min, self.settings.clock_24h);
        let date_str = format_today_date();
        let weather_str = if self.settings.show_weather {
            let city_key = if self.settings.weather_city.trim().is_empty() {
                "auto"
            } else {
                self.settings.weather_city.trim()
            };
            self.net_worker
                .weather(city_key)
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
        let show_media_ui = s.show_media && media.active && !media.title.is_empty();
        let pure_screensaver = s.screensaver_mode
            && !s.show_clock
            && !s.show_date
            && weather_str.is_empty()
            && bat_str.is_empty()
            && !show_media_ui;

        if pure_screensaver {
            for w in &mut self.windows {
                if w.widget_hwnd.0.is_null() || w.blank_cleared {
                    continue;
                }
                let px_w = (w.rect.right - w.rect.left).max(1);
                let px_h = (w.rect.bottom - w.rect.top).max(1);
                if w.dib
                    .as_ref()
                    .is_none_or(|d| d.width != px_w || d.height != px_h)
                {
                    w.dib = WidgetDib::new(px_w, px_h);
                }
                if let Some(ref mut dib) = w.dib {
                    dib.clear_transparent();
                    push_layered_surface(w.widget_hwnd, w.rect, px_w, px_h, dib.dc);
                    w.blank_cleared = true;
                }
            }
            return;
        }

        let Some((_factory, dwrite, rt, brush, _gen)) = d2d_shared::acquire() else {
            return;
        };
        let hint_text = if self.preview_only {
            "Preview · Move mouse or press any key to exit"
        } else {
            "Move mouse or press any key to unlock"
        };

        for w in &mut self.windows {
            if w.widget_hwnd.0.is_null() {
                continue;
            }
            w.blank_cleared = false;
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
                // Omit the readability scrim in Screensaver mode for full-vibrancy video.
                if !s.screensaver_mode {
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
            }

            let mut draw_text = |text: &str,
                                 r: Frect,
                                 size: f32,
                                 family: &str,
                                 weight_kind: u8,
                                 gray: u8,
                                 alpha: f32| {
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
            if (s.show_clock || s.show_date || !weather_str.is_empty() || !bat_str.is_empty())
                && (s.widget_surface == "glass" || s.widget_surface == "obsidian")
            {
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

            if show_media_ui {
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
                    (LockHit::PlayPause, if media.playing { "❚❚" } else { "▶" }),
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
                    LOCK_MEDIA_HITS.with(|c| c.borrow_mut().push((w.monitor, br)));
                }
            }

            if !s.screensaver_mode {
                draw_text(
                    hint_text,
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
            }

            unsafe {
                let _ = rt.EndDraw(None, None);
            }
            push_layered_surface(w.widget_hwnd, w.rect, px_w, px_h, dib.dc);
        }
    }
}

fn push_layered_surface(hwnd: HWND, rect: RECT, px_w: i32, px_h: i32, dc: HDC) {
    unsafe {
        let pt_src = POINT { x: 0, y: 0 };
        let pt_dst = POINT {
            x: rect.left,
            y: rect.top,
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
            hwnd,
            None,
            Some(&pt_dst),
            Some(&sz),
            Some(dc),
            Some(&pt_src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            rect.left,
            rect.top,
            px_w,
            px_h,
            SWP_NOACTIVATE,
        );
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
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            let _ = SetCursor(None);
            LRESULT(1)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let black = HBRUSH(GetStockObject(BLACK_BRUSH).0);
            let _ = FillRect(hdc, &rc, black);
            let dst_w = rc.right - rc.left;
            let dst_h = rc.bottom - rc.top;
            if dst_w > 0 && dst_h > 0 {
                LOCK_BACKDROP_CACHE.with(|cell| {
                    if let Some((_, ref bmp)) = *cell.borrow() {
                        let (sx, sy, sw, sh) =
                            compute_cover_src_rect(bmp.w, bmp.h, dst_w, dst_h);
                        let _ = SetStretchBltMode(hdc, HALFTONE);
                        let _ = SetBrushOrgEx(hdc, 0, 0, None);
                        let _ = StretchBlt(
                            hdc,
                            0,
                            0,
                            dst_w,
                            dst_h,
                            Some(bmp.dc),
                            sx,
                            sy,
                            sw,
                            sh,
                            SRCCOPY,
                        );
                    }
                });
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            push_lock_event(LockEvent::KeyPress);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL => {
            push_lock_event(LockEvent::DismissInput);
            LRESULT(0)
        }
        WM_MOUSEMOVE => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn video_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let _ = ValidateRect(Some(hwnd), None);
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_SETCURSOR => {
            let _ = SetCursor(None);
            LRESULT(1)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            push_lock_event(LockEvent::KeyPress);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL => {
            push_lock_event(LockEvent::DismissInput);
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
        WM_SETCURSOR => {
            if point_in_media_hit(hwnd) {
                if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                    let _ = SetCursor(Some(cur));
                    return LRESULT(1);
                }
            }
            let _ = SetCursor(None);
            LRESULT(1)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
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
        WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL => {
            push_lock_event(LockEvent::DismissInput);
            LRESULT(0)
        }
        WM_MOUSEMOVE => LRESULT(0),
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

    #[test]
    fn cover_src_rect_handles_landscape_portrait_ultrawide_and_exact_ratios() {
        // Exact 16:9 -> 16:9 upscale (720p poster -> 1440p monitor)
        assert_eq!(compute_cover_src_rect(1280, 720, 2560, 1440), (0, 0, 1280, 720));
        // Ultrawide source on 16:9 monitor crops sides evenly
        let (sx, sy, sw, sh) = compute_cover_src_rect(3440, 1440, 1920, 1080);
        assert_eq!(sy, 0);
        assert_eq!(sh, 1440);
        assert_eq!(sw, 2560);
        assert_eq!(sx, (3440 - 2560) / 2);
        // 16:9 source on portrait monitor crops left/right evenly
        let (sx, sy, sw, sh) = compute_cover_src_rect(1920, 1080, 1080, 1920);
        assert_eq!(sy, 0);
        assert_eq!(sh, 1080);
        assert_eq!(sw, 607);
        assert_eq!(sx, (1920 - 607) / 2);
        // Portrait source on landscape monitor crops top/bottom evenly
        let (sx, sy, sw, sh) = compute_cover_src_rect(1080, 1920, 1920, 1080);
        assert_eq!(sx, 0);
        assert_eq!(sw, 1080);
        assert_eq!(sh, 607);
        assert_eq!(sy, (1920 - 607) / 2);
        // Degenerate zero inputs never panic or yield zero dims
        assert_eq!(compute_cover_src_rect(0, 0, 1920, 1080), (0, 0, 1, 1));
    }

    #[test]
    fn evaluate_active_dismiss_handles_grace_preview_media_and_os_lock() {
        // Grace period never dismisses
        assert_eq!(
            evaluate_active_dismiss(false, true, Some((0, 0)), Some((0, 0)), Some((500, 500)), 1, 2, false, false, true),
            LockTickOutcome::default()
        );
        // Preview never invokes OS lock even when lock_windows_on_wake is true
        assert_eq!(
            evaluate_active_dismiss(true, true, Some((0, 0)), Some((0, 0)), Some((0, 0)), 10, 10, false, true, true),
            LockTickOutcome {
                activate_idle: false,
                dismiss: true,
                invoke_os_lock: false,
            }
        );
        // Real standby invokes OS lock when configured
        assert_eq!(
            evaluate_active_dismiss(true, true, Some((0, 0)), Some((0, 0)), Some((0, 0)), 10, 10, false, false, true),
            LockTickOutcome {
                activate_idle: false,
                dismiss: true,
                invoke_os_lock: true,
            }
        );
        // Media button click suppresses input-tick advance dismiss
        assert_eq!(
            evaluate_active_dismiss(true, false, Some((100, 100)), Some((100, 100)), Some((102, 101)), 10, 25, true, false, true),
            LockTickOutcome::default()
        );
        // 2px mouse micro-jitter advancing input tick does NOT dismiss (respects 16px deadzone)
        assert_eq!(
            evaluate_active_dismiss(true, false, Some((100, 100)), Some((100, 100)), Some((102, 100)), 10, 25, false, false, true),
            LockTickOutcome::default()
        );
        // Stationary input tick advance (keyboard/touch/wheel) wakes immediately
        assert_eq!(
            evaluate_active_dismiss(true, false, Some((100, 100)), Some((100, 100)), Some((100, 100)), 10, 25, false, false, false),
            LockTickOutcome {
                activate_idle: false,
                dismiss: true,
                invoke_os_lock: false,
            }
        );
        // Small cursor jitter stays locked
        assert_eq!(
            evaluate_active_dismiss(true, false, Some((100, 100)), Some((100, 100)), Some((110, 108)), 10, 10, false, false, true),
            LockTickOutcome::default()
        );
        // Large cursor drag wakes even if input tick already updated
        assert_eq!(
            evaluate_active_dismiss(true, false, Some((100, 100)), Some((100, 100)), Some((125, 100)), 10, 25, false, false, true),
            LockTickOutcome {
                activate_idle: false,
                dismiss: true,
                invoke_os_lock: true,
            }
        );
    }

    #[test]
    fn should_arm_grace_waits_for_grace_period_and_launch_key_release() {
        assert!(!should_arm_grace(Duration::from_millis(0), false));
        assert!(!should_arm_grace(Duration::from_millis(849), false));
        assert!(should_arm_grace(Duration::from_millis(850), false));
        assert!(!should_arm_grace(Duration::from_millis(1000), true));
        assert!(!should_arm_grace(Duration::from_millis(3999), true));
        assert!(should_arm_grace(Duration::from_millis(4000), true));
    }

    #[test]
    fn suppress_idle_tick_advances_next_deadline() {
        let mut ctrl = LockScreenController::new();
        ctrl.settings.live_standby_enabled = true;
        ctrl.settings.idle_minutes = 5;
        assert_eq!(ctrl.tick(true), LockTickOutcome::default());
        let due = ctrl.next_deadline().expect("expected idle deadline");
        assert!(
            due > Instant::now() + Duration::from_millis(100),
            "suppress_idle tick must advance last_idle_check to avoid 1ms spin loop"
        );
    }
}
