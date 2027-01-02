//! Adjustable real-time GPU Gaussian Blur backdrop manager for Crystal File Explorer.
//!
//! Creates a lightweight click-through `WS_EX_NOREDIRECTIONBITMAP` `Windows.UI.Composition`
//! window directly behind each visible `CabinetWClass` window, painting a live
//! `HostBackdropBrush` -> `CLSID_D2D1_GAUSSIAN_BLUR(blur_amount)` -> `Saturation(1.42)` visual.
//! Because `CabinetWClass` itself stays pure Crystal (`DWMSBT_NONE` + `DwmEnableBlurBehindWindow`),
//! the GPU-blurred layer behind it shines straight through with continuous `0..=40` blur control,
//! zero `#686868` DWM Acrylic mud, zero static `dcomp.dll` imports, and zero idle VRAM/CPU when
//! `blur_amount == 0` or no Explorer windows are open.

use crate::comp_glass::{
    build_host_blur_brush, enable_host_backdrop_for_hwnd, ensure_dispatcher_queue,
};
use crate::strings::to_wide;
use crate::taskbar::dpi_for_window;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::UI::Composition::{
    CompositionBrush, CompositionColorBrush, CompositionEffectFactory, CompositionGeometricClip,
    CompositionLinearGradientBrush, CompositionMappingMode, CompositionRoundedRectangleGeometry,
    Compositor, ContainerVisual, Desktop::DesktopWindowTarget, SpriteVisual,
};
use windows::UI::Color;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, GetClassNameW,
    GetMessageW, GetWindow, GetWindowRect, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    KillTimer, PeekMessageW, PostMessageW, PostThreadMessageW, RegisterClassExW, SetTimer,
    SetWindowPos, ShowWindow, TranslateMessage, GW_HWNDNEXT, MA_NOACTIVATE, MSG, OBJID_WINDOW,
    PM_NOREMOVE, SET_WINDOW_POS_FLAGS, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_MOUSEACTIVATE, WM_NCHITTEST,
    WM_QUIT, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_numerics::Vector2;

const HTTRANSPARENT: isize = -1;

const BACKDROP_CLASS: &str = "LiteWallExplorerBlurBackdrop";
const WM_BLUR_SYNC: u32 = WM_APP + 0x41;
const WM_BLUR_EVENT: u32 = WM_APP + 0x42;
const TIMER_RECONCILE_MS: u32 = 1500;
const TIMER_RETRY_MS: u32 = 180;
const MAX_PENDING_CAB_RETRIES: u8 = 8;

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_REORDER: u32 = 0x8004;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;

#[derive(Clone, Copy, PartialEq, Eq)]
struct BlurConfig {
    enabled: bool,
    blur_amount: u8,
    corner_radius: u16,
    wallpaper_is_light: bool,
    opacity: u8,
}

impl Default for BlurConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            blur_amount: 0,
            corner_radius: 10,
            wallpaper_is_light: false,
            opacity: 14,
        }
    }
}

/// Computes full-window translucent tint alpha (`0..=140`) from Explorer's `opacity` slider (`0..=100`).
pub(crate) fn explorer_blur_uses_light_surface(wallpaper_is_light: bool, opacity_pct: u8) -> bool {
    wallpaper_is_light && opacity_pct < 70
}

pub(crate) fn compute_explorer_body_tint_alpha(opacity_pct: u8) -> u8 {
    let op = f32::from(opacity_pct.min(100)) / 100.0;
    (op * 140.0).round().clamp(0.0, 140.0) as u8
}

/// Computes the seamless top titlebar/tab-strip frosted band height in physical pixels
/// from `DWMWA_CAPTION_BUTTON_BOUNDS` mapped into extended-frame coordinates, falling back
/// cleanly when DWM reports empty/implausible bounds.
pub(crate) fn compute_explorer_header_height_px(
    cap_bounds_bottom: i32,
    ef_top_offset: i32,
    maximized: bool,
    scale: f32,
) -> f32 {
    let s = scale.max(1.0);
    let raw_h = (cap_bounds_bottom - ef_top_offset) as f32;
    if raw_h >= 26.0 * s && raw_h <= 52.0 * s {
        raw_h
    } else if maximized {
        32.0 * s
    } else {
        40.0 * s
    }
}

fn measure_explorer_titlebar_height_px(
    cab: HWND,
    ef_rect: RECT,
    maximized: bool,
    scale: f32,
) -> f32 {
    let mut cb = RECT::default();
    let mut wr = RECT::default();
    let cb_ok = unsafe {
        DwmGetWindowAttribute(
            cab,
            DWMWA_CAPTION_BUTTON_BOUNDS,
            (&mut cb as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
    };
    let wr_ok = unsafe { GetWindowRect(cab, &mut wr).is_ok() };
    if cb_ok && wr_ok && cb.bottom > cb.top {
        compute_explorer_header_height_px(cb.bottom, ef_rect.top - wr.top, maximized, scale)
    } else {
        compute_explorer_header_height_px(0, 0, maximized, scale)
    }
}

unsafe fn set_header_gradient_stops(
    compositor: &Compositor,
    brush: &CompositionLinearGradientBrush,
    wallpaper_is_light: bool,
) {
    let Ok(stops) = brush.ColorStops() else {
        return;
    };
    let _ = stops.Clear();
    let (r, g, b, list): (u8, u8, u8, &[(f32, u8)]) = if wallpaper_is_light {
        (244, 246, 250, &[(0.0, 128), (0.74, 96), (0.90, 44), (1.0, 0)])
    } else {
        (10, 12, 16, &[(0.0, 76), (0.74, 52), (1.0, 0)])
    };
    for &(off, a) in list {
        if let Ok(s) = compositor.CreateColorGradientStopWithOffsetAndColor(
            off,
            Color { A: a, R: r, G: g, B: b },
        ) {
            let _ = stops.Append(&s);
        }
    }
}

/// Computes the rounded corner radius in physical pixels for the Explorer backdrop clip.
pub(crate) fn compute_explorer_backdrop_corner_px(
    maximized: bool,
    corner_radius_dip: u16,
    scale: f32,
) -> f32 {
    if maximized || corner_radius_dip <= 3 {
        0.0
    } else {
        let base_dip = 8.0f32.min(f32::from(corner_radius_dip));
        (base_dip * scale.max(1.0)).round()
    }
}

fn is_cabinet_class_utf16(buf: &[u16]) -> bool {
    const CABINET_W: &[u8] = b"cabinetwclass";
    buf.len() == CABINET_W.len()
        && buf
            .iter()
            .zip(CABINET_W.iter())
            .all(|(&ch, &exp)| ch <= 0x7F && (ch as u8).to_ascii_lowercase() == exp)
}

fn is_cabinet_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut buf = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    n > 0 && is_cabinet_class_utf16(&buf[..n as usize])
}

fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
    }
}

fn get_extended_frame_rect(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut r as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
    };
    if ok && r.right > r.left && r.bottom > r.top {
        return Some(r);
    }
    if unsafe { GetWindowRect(hwnd, &mut r) }.is_ok() && r.right > r.left && r.bottom > r.top {
        Some(r)
    } else {
        None
    }
}

fn find_visible_cabinets() -> Vec<HWND> {
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows::core::BOOL {
        let out = &mut *(lp.0 as *mut Vec<HWND>);
        if IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && is_cabinet_window(hwnd)
            && !is_window_cloaked(hwnd)
        {
            out.push(hwnd);
        }
        true.into()
    }
    let mut out = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM((&mut out as *mut Vec<HWND>) as isize));
    }
    out
}

/// Guards against placing our backdrop above an elevated Explorer window (UIPI prevents
/// `SetWindowPos(backdrop, elevated_cab, ...)` from dropping below it in Z-order).
fn is_backdrop_above_target(backdrop: HWND, target: HWND) -> bool {
    let mut cur = unsafe { GetWindow(backdrop, GW_HWNDNEXT) }.ok();
    for _ in 0..64 {
        let Some(w) = cur.filter(|h| !h.0.is_null()) else {
            break;
        };
        if w == target {
            return true;
        }
        cur = unsafe { GetWindow(w, GW_HWNDNEXT) }.ok();
    }
    false
}

fn is_immediately_below(target: HWND, backdrop: HWND) -> bool {
    unsafe { GetWindow(target, GW_HWNDNEXT) }.ok() == Some(backdrop)
}

#[inline]
fn apply_transient_dwm_fallback(cab: HWND, enable: bool) {
    let bt: i32 = if enable { 3 } else { 1 }; // DWMSBT_TRANSIENTWINDOW vs DWMSBT_NONE
    unsafe {
        let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            cab,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(38),
            (&bt as *const i32).cast(),
            4,
        );
    }
}

fn should_keep_blur_timer(active_backdrops: usize, unready_cabs: usize, pending_retries: u8) -> bool {
    active_backdrops > 0 || (unready_cabs > 0 && pending_retries < MAX_PENDING_CAB_RETRIES)
}

fn is_valid_screen_rect(rect: RECT) -> bool {
    rect.left > -16000 && rect.top > -16000 && rect.right - rect.left >= 16 && rect.bottom - rect.top >= 16
}

#[inline]
fn compute_backdrop_swp_flags(
    visible: bool,
    rect_unchanged: bool,
    already_below: bool,
) -> Option<SET_WINDOW_POS_FLAGS> {
    if visible && rect_unchanged && already_below {
        return None;
    }
    let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING;
    if already_below {
        flags |= SWP_NOZORDER;
    }
    if visible && rect_unchanged {
        flags |= SWP_NOMOVE | SWP_NOSIZE;
    }
    if !visible {
        flags |= SWP_SHOWWINDOW;
    }
    Some(flags)
}

struct BackdropEntry {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    clipped_body: ContainerVisual,
    clip_geo: CompositionRoundedRectangleGeometry,
    _clip: CompositionGeometricClip,
    sprite: SpriteVisual,
    body_tint: SpriteVisual,
    body_tint_brush: CompositionColorBrush,
    header_band: SpriteVisual,
    header_brush: CompositionLinearGradientBrush,
    last_rect: RECT,
    last_corner_px: f32,
    last_maximized: bool,
    last_header_h_px: f32,
    last_blur_vis: bool,
    last_tint_alpha: Option<u8>,
    last_header_light: Option<bool>,
    visible: bool,
}

impl Drop for BackdropEntry {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

struct WorkerState {
    compositor: Option<Compositor>,
    host_bd: Option<CompositionBrush>,
    _effect_factory: Option<CompositionEffectFactory>,
    active_brush: Option<CompositionBrush>,
    current_sigma: u8,
    backdrops: HashMap<isize, BackdropEntry>,
    reconcile_timer_id: usize,
    retry_timer_active: bool,
    pending_unready_retries: u8,
    empty_since: Option<Instant>,
    hook_loc: HWINEVENTHOOK,
}

impl WorkerState {
    fn new() -> Option<Self> {
        let mut s = Self {
            compositor: None,
            host_bd: None,
            _effect_factory: None,
            active_brush: None,
            current_sigma: 16,
            backdrops: HashMap::new(),
            reconcile_timer_id: 0,
            retry_timer_active: false,
            pending_unready_retries: 0,
            empty_since: Some(Instant::now()),
            hook_loc: HWINEVENTHOOK::default(),
        };
        if !s.ensure_compositor() {
            return None;
        }
        Some(s)
    }

    fn ensure_compositor(&mut self) -> bool {
        if self.compositor.is_some() && self.host_bd.is_some() && self.active_brush.is_some() {
            return true;
        }
        if !ensure_dispatcher_queue() {
            return false;
        }
        let Ok(compositor) = Compositor::new() else {
            return false;
        };
        let Ok(host_bd_raw) = compositor.CreateBackdropBrush() else {
            return false;
        };
        let Ok(host_bd) = host_bd_raw.cast::<CompositionBrush>() else {
            return false;
        };
        let sigma = if crate::comp_glass::is_low_end_graphics() {
            0
        } else {
            self.current_sigma.min(40)
        };
        let (fac, brush) = if sigma == 0 {
            (None, host_bd.clone())
        } else {
            unsafe { build_host_blur_brush(&compositor, &host_bd, f32::from(sigma), 1.42) }
                .and_then(|(f, b)| b.cast::<CompositionBrush>().ok().map(|bb| (Some(f), bb)))
                .unwrap_or((None, host_bd.clone()))
        };
        self.compositor = Some(compositor);
        self.host_bd = Some(host_bd);
        self._effect_factory = fac;
        self.active_brush = Some(brush);
        true
    }

    fn release_compositor(&mut self) {
        self.active_brush = None;
        self._effect_factory = None;
        self.host_bd = None;
        self.compositor = None;
    }

    fn set_blur_sigma(&mut self, sigma: u8) {
        let sigma = if crate::comp_glass::is_low_end_graphics() {
            0
        } else {
            sigma.min(40)
        };
        if self.current_sigma == sigma {
            return;
        }
        self.current_sigma = sigma;
        if sigma == 0 {
            return;
        }
        let (Some(ref compositor), Some(ref host_bd)) = (&self.compositor, &self.host_bd) else {
            return;
        };
        if let Some((fac, eb)) =
            unsafe { build_host_blur_brush(compositor, host_bd, f32::from(sigma), 1.42) }
        {
            if let Ok(brush) = eb.cast::<CompositionBrush>() {
                self._effect_factory = Some(fac);
                self.active_brush = Some(brush.clone());
                for entry in self.backdrops.values() {
                    let _ = entry.sprite.SetBrush(&brush);
                }
            }
        }
    }

    fn create_backdrop(&mut self, cab_hwnd: HWND) -> Option<BackdropEntry> {
        if !self.ensure_compositor() {
            return None;
        }
        let compositor = self.compositor.as_ref()?;
        let active_brush = self.active_brush.as_ref()?;
        let cls = to_wide(BACKDROP_CLASS);
        let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOREDIRECTIONBITMAP,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                16,
                16,
                None,
                None,
                Some(hinst.into()),
                None,
            )
        }
        .ok()?;
        if hwnd.0.is_null() {
            return None;
        }
        enable_host_backdrop_for_hwnd(hwnd);
        let desktop_interop: windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop =
            compositor.cast().ok()?;
        let target = unsafe { desktop_interop.CreateDesktopWindowTarget(hwnd, false) }.ok()?;
        let root = compositor.CreateContainerVisual().ok()?;
        let clipped_body = compositor.CreateContainerVisual().ok()?;
        let clip_geo = compositor.CreateRoundedRectangleGeometry().ok()?;
        let clip = compositor
            .CreateGeometricClipWithGeometry(&clip_geo)
            .ok()?;
        clipped_body.SetClip(&clip).ok()?;

        let sprite = compositor.CreateSpriteVisual().ok()?;
        sprite.SetBrush(active_brush).ok()?;

        let body_tint = compositor.CreateSpriteVisual().ok()?;
        let body_tint_brush = compositor
            .CreateColorBrushWithColor(Color {
                A: 0,
                R: 12,
                G: 14,
                B: 18,
            })
            .ok()?;
        body_tint.SetBrush(&body_tint_brush).ok()?;

        // Seamless edge-to-edge top titlebar frosted glass band inside clipped_body so it
        // matches Explorer's exact rounded top-left & top-right corners with zero floating pill.
        let header_band = compositor.CreateSpriteVisual().ok()?;
        let header_brush = compositor.CreateLinearGradientBrush().ok()?;
        header_brush
            .SetMappingMode(CompositionMappingMode::Relative)
            .ok()?;
        header_brush.SetStartPoint(Vector2::new(0.0, 0.0)).ok()?;
        header_brush.SetEndPoint(Vector2::new(0.0, 1.0)).ok()?;
        header_band.SetBrush(&header_brush).ok()?;

        let body_kids = clipped_body.Children().ok()?;
        body_kids.InsertAtTop(&sprite).ok()?;
        body_kids.InsertAtTop(&body_tint).ok()?;
        body_kids.InsertAtTop(&header_band).ok()?;

        root.Children().ok()?.InsertAtTop(&clipped_body).ok()?;
        target.SetRoot(&root).ok()?;
        let _ = cab_hwnd;
        Some(BackdropEntry {
            hwnd,
            _target: target,
            root,
            clipped_body,
            clip_geo,
            _clip: clip,
            sprite,
            body_tint,
            body_tint_brush,
            header_band,
            header_brush,
            last_rect: RECT::default(),
            last_corner_px: -1.0,
            last_maximized: false,
            last_header_h_px: -1.0,
            last_blur_vis: true,
            last_tint_alpha: None,
            last_header_light: None,
            visible: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn update_entry_visuals(
        &self,
        entry: &mut BackdropEntry,
        cab: HWND,
        rect: RECT,
        corner_px: f32,
        maximized: bool,
        scale: f32,
        cfg: BlurConfig,
    ) {
        let w = (rect.right - rect.left).max(0) as f32;
        let h = (rect.bottom - rect.top).max(0) as f32;
        let sz = Vector2::new(w, h);
        let want_blur = cfg.blur_amount > 0 && !crate::comp_glass::is_low_end_graphics();
        if entry.last_blur_vis != want_blur {
            let _ = entry.sprite.SetIsVisible(want_blur);
            entry.last_blur_vis = want_blur;
        }
        let use_light_surface = explorer_blur_uses_light_surface(cfg.wallpaper_is_light, cfg.opacity);
        let tint_alpha = compute_explorer_body_tint_alpha(cfg.opacity);
        if entry.last_tint_alpha != Some(tint_alpha)
            || entry.last_header_light != Some(use_light_surface)
        {
            let _ = entry.body_tint.SetIsVisible(tint_alpha > 0);
            let (tr, tg, tb) = if use_light_surface {
                (240, 242, 246)
            } else {
                (12, 14, 18)
            };
            let _ = entry.body_tint_brush.SetColor(Color {
                A: tint_alpha,
                R: tr,
                G: tg,
                B: tb,
            });
            entry.last_tint_alpha = Some(tint_alpha);
        }
        if entry.last_header_light != Some(use_light_surface) {
            if let Some(ref compositor) = self.compositor {
                unsafe {
                    set_header_gradient_stops(
                        compositor,
                        &entry.header_brush,
                        use_light_surface,
                    );
                }
                entry.last_header_light = Some(use_light_surface);
            }
        }
        let header_h = measure_explorer_titlebar_height_px(cab, rect, maximized, scale);
        let header_total_h = (header_h + 8.0 * scale.max(1.0)).min(h);
        if entry.last_rect != rect
            || (entry.last_corner_px - corner_px).abs() >= 0.5
            || entry.last_maximized != maximized
            || (entry.last_header_h_px - header_total_h).abs() >= 0.5
        {
            let _ = entry.root.SetSize(sz);
            let _ = entry.clipped_body.SetSize(sz);
            let _ = entry.sprite.SetSize(sz);
            let _ = entry.body_tint.SetSize(sz);
            let _ = entry
                .header_band
                .SetOffset(windows_numerics::Vector3::new(0.0, 0.0, 0.0));
            let _ = entry
                .header_band
                .SetSize(Vector2::new(w, header_total_h.max(0.0)));
            let _ = entry.clip_geo.SetOffset(Vector2::new(0.0, 0.0));
            let _ = entry.clip_geo.SetSize(sz);
            let _ = entry
                .clip_geo
                .SetCornerRadius(Vector2::new(corner_px, corner_px));

            entry.last_rect = rect;
            entry.last_corner_px = corner_px;
            entry.last_maximized = maximized;
            entry.last_header_h_px = header_total_h;
        }
    }

    fn clear_backdrops(&mut self, active_count: &AtomicU32) {
        self.backdrops.clear();
        active_count.store(0, Ordering::Release);
        if self.reconcile_timer_id != 0 {
            unsafe {
                let _ = KillTimer(None, self.reconcile_timer_id);
            }
            self.reconcile_timer_id = 0;
        }
        self.retry_timer_active = false;
        self.pending_unready_retries = 0;
        if !self.hook_loc.0.is_null() {
            unsafe {
                let _ = UnhookWinEvent(self.hook_loc);
            }
            self.hook_loc = HWINEVENTHOOK::default();
        }
    }

    fn sync_all(&mut self, cfg: BlurConfig, active_count: &AtomicU32) {
        if !cfg.enabled {
            self.clear_backdrops(active_count);
            return;
        }
        self.set_blur_sigma(cfg.blur_amount);
        let cabs = find_visible_cabinets();
        let keep: HashSet<isize> = cabs.iter().map(|h| h.0 as isize).collect();
        self.backdrops.retain(|k, _| keep.contains(k));

        let mut visible_now = 0u32;
        let mut unready_cabs = 0usize;
        let low_end = crate::comp_glass::is_low_end_graphics();
        for cab in cabs {
            let key = cab.0 as isize;
            let Some(rect) = get_extended_frame_rect(cab) else {
                unready_cabs += 1;
                continue;
            };
            if !is_valid_screen_rect(rect) {
                unready_cabs += 1;
                if let Some(entry) = self.backdrops.get_mut(&key) {
                    if entry.visible {
                        unsafe {
                            let _ = ShowWindow(entry.hwnd, SW_HIDE);
                        }
                        entry.visible = false;
                    }
                }
                continue;
            }
            let w = (rect.right - rect.left).max(0);
            let h = (rect.bottom - rect.top).max(0);
            let dpi = dpi_for_window(cab);
            let scale = dpi as f32 / 96.0;
            let maximized = unsafe { IsZoomed(cab).as_bool() };
            let corner_px =
                compute_explorer_backdrop_corner_px(maximized, cfg.corner_radius, scale);

            if low_end && cfg.blur_amount > 0 {
                apply_transient_dwm_fallback(cab, true);
                continue;
            }
            if !self.backdrops.contains_key(&key) {
                if let Some(entry) = self.create_backdrop(cab) {
                    self.backdrops.insert(key, entry);
                } else {
                    if cfg.blur_amount > 0 {
                        apply_transient_dwm_fallback(cab, true);
                    }
                    unready_cabs += 1;
                    continue;
                }
            }
            let Some(mut entry) = self.backdrops.remove(&key) else {
                continue;
            };
            let prev_rect = entry.last_rect;
            self.update_entry_visuals(&mut entry, cab, rect, corner_px, maximized, scale, cfg);
            let entry_hwnd = entry.hwnd;
            let entry_vis = entry.visible;
            let already_below = is_immediately_below(cab, entry_hwnd);
            if let Some(flags) =
                compute_backdrop_swp_flags(entry_vis, prev_rect == rect, already_below)
            {
                unsafe {
                    let insert_after = (!already_below).then_some(cab);
                    let _ = SetWindowPos(entry_hwnd, insert_after, rect.left, rect.top, w, h, flags);
                    if is_backdrop_above_target(entry_hwnd, cab) {
                        // Never cover an elevated Explorer window when UIPI blocks Z-order placement.
                        let _ = SetWindowPos(
                            entry_hwnd,
                            None,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING | SWP_HIDEWINDOW,
                        );
                        let _ = ShowWindow(entry_hwnd, SW_HIDE);
                        entry.visible = false;
                        if cfg.blur_amount > 0 {
                            apply_transient_dwm_fallback(cab, true);
                        }
                        self.backdrops.insert(key, entry);
                        continue;
                    }
                }
            }
            entry.visible = true;
            self.backdrops.insert(key, entry);
            visible_now += 1;
        }
        active_count.store(visible_now, Ordering::Release);

        let need_fast_retry = unready_cabs > 0 && self.pending_unready_retries < MAX_PENDING_CAB_RETRIES;
        let want_timer = should_keep_blur_timer(
            self.backdrops.len(),
            unready_cabs,
            self.pending_unready_retries,
        );
        if want_timer {
            self.empty_since = None;
            let desired_ms = if need_fast_retry {
                self.pending_unready_retries = self.pending_unready_retries.saturating_add(1);
                TIMER_RETRY_MS
            } else {
                self.pending_unready_retries = 0;
                TIMER_RECONCILE_MS
            };
            if self.reconcile_timer_id == 0 || self.retry_timer_active != need_fast_retry {
                if self.reconcile_timer_id != 0 {
                    unsafe {
                        let _ = KillTimer(None, self.reconcile_timer_id);
                    }
                }
                let id = unsafe { SetTimer(None, 0, desired_ms, None) };
                self.reconcile_timer_id = id;
                self.retry_timer_active = need_fast_retry;
            }
            if !self.backdrops.is_empty() && self.hook_loc.0.is_null() {
                self.hook_loc = unsafe {
                    SetWinEventHook(
                        EVENT_OBJECT_LOCATIONCHANGE,
                        EVENT_OBJECT_LOCATIONCHANGE,
                        None,
                        Some(blur_win_event_proc),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    )
                };
            }
        } else {
            if unready_cabs == 0 {
                self.pending_unready_retries = 0;
            }
            if self.reconcile_timer_id != 0 {
                unsafe {
                    let _ = KillTimer(None, self.reconcile_timer_id);
                }
                self.reconcile_timer_id = 0;
            }
            self.retry_timer_active = false;
            if !self.hook_loc.0.is_null() {
                unsafe {
                    let _ = UnhookWinEvent(self.hook_loc);
                }
                self.hook_loc = HWINEVENTHOOK::default();
            }
            let empty_at = *self.empty_since.get_or_insert_with(Instant::now);
            if empty_at.elapsed() >= Duration::from_secs(30) {
                self.release_compositor();
            }
        }
    }

    fn sync_single_if_tracked(&mut self, cab: HWND, cfg: BlurConfig) {
        if !cfg.enabled {
            return;
        }
        let key = cab.0 as isize;
        let Some(mut entry) = self.backdrops.remove(&key) else {
            return;
        };
        if !unsafe { IsWindow(Some(cab)).as_bool() }
            || !unsafe { IsWindowVisible(cab).as_bool() }
            || unsafe { IsIconic(cab).as_bool() }
            || is_window_cloaked(cab)
        {
            unsafe {
                let _ = ShowWindow(entry.hwnd, SW_HIDE);
            }
            entry.visible = false;
            self.backdrops.insert(key, entry);
            return;
        }
        let Some(rect) = get_extended_frame_rect(cab) else {
            self.backdrops.insert(key, entry);
            return;
        };
        if !is_valid_screen_rect(rect) {
            if entry.visible {
                unsafe {
                    let _ = ShowWindow(entry.hwnd, SW_HIDE);
                }
                entry.visible = false;
            }
            self.backdrops.insert(key, entry);
            return;
        }
        let w = (rect.right - rect.left).max(0);
        let h = (rect.bottom - rect.top).max(0);
        let dpi = dpi_for_window(cab);
        let scale = dpi as f32 / 96.0;
        let maximized = unsafe { IsZoomed(cab).as_bool() };
        let corner_px = compute_explorer_backdrop_corner_px(maximized, cfg.corner_radius, scale);
        let prev_rect = entry.last_rect;
        self.update_entry_visuals(&mut entry, cab, rect, corner_px, maximized, scale, cfg);
        let already_below = is_immediately_below(cab, entry.hwnd);
        if let Some(flags) =
            compute_backdrop_swp_flags(entry.visible, prev_rect == rect, already_below)
        {
            unsafe {
                let insert_after = (!already_below).then_some(cab);
                let _ = SetWindowPos(entry.hwnd, insert_after, rect.left, rect.top, w, h, flags);
                if is_backdrop_above_target(entry.hwnd, cab) {
                    let _ = ShowWindow(entry.hwnd, SW_HIDE);
                    entry.visible = false;
                } else {
                    entry.visible = true;
                }
            }
        }
        self.backdrops.insert(key, entry);
    }
}

thread_local! {
    static HOOK_TID: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static TRACKED_CABS: RefCell<HashSet<isize>> = RefCell::new(HashSet::new());
    static HOOK_NOTIFY_TARGET: std::cell::Cell<(isize, u32)> = const { std::cell::Cell::new((0, 0)) };
}

unsafe extern "system" fn blur_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != OBJID_WINDOW.0 || hwnd.0.is_null() {
        return;
    }
    let tid = HOOK_TID.with(|c| c.get());
    if tid == 0 {
        return;
    }
    if event == EVENT_OBJECT_LOCATIONCHANGE {
        let tracked = TRACKED_CABS.with(|s| s.borrow().contains(&(hwnd.0 as isize)));
        if !tracked {
            return;
        }
        let _ = PostThreadMessageW(tid, WM_BLUR_EVENT, WPARAM(1), LPARAM(hwnd.0 as isize));
        return;
    }
    if matches!(
        event,
        EVENT_SYSTEM_FOREGROUND
            | EVENT_SYSTEM_MINIMIZESTART
            | EVENT_SYSTEM_MINIMIZEEND
            | EVENT_OBJECT_SHOW
            | EVENT_OBJECT_HIDE
            | EVENT_OBJECT_DESTROY
            | EVENT_OBJECT_REORDER
    ) {
        let (is_tracked, any_tracked) = TRACKED_CABS.with(|s| {
            let b = s.borrow();
            (b.contains(&(hwnd.0 as isize)), !b.is_empty())
        });
        let is_cab = is_cabinet_window(hwnd);
        if event == EVENT_OBJECT_REORDER {
            let drag_active = GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0
                || GetAsyncKeyState(i32::from(VK_RBUTTON.0)) < 0;
            // Do not churn Z-order behind Explorer while OLE DoDragDrop / mouse drag is active (issue #91.7).
            if drag_active && !is_cab {
                return;
            }
        }
        if is_tracked || (event == EVENT_SYSTEM_FOREGROUND && any_tracked) || is_cab {
            let _ = PostThreadMessageW(tid, WM_BLUR_SYNC, WPARAM(0), LPARAM(0));
        }
        let (notify_h, notify_msg) = HOOK_NOTIFY_TARGET.with(|c| c.get());
        if notify_h != 0 && notify_msg != 0 {
            let is_cab_show = is_cab && event == EVENT_OBJECT_SHOW;
            let should_notify = is_cab_show || (event == EVENT_SYSTEM_FOREGROUND && (any_tracked || is_cab));
            if should_notify {
                let _ = PostMessageW(
                    Some(HWND(notify_h as *mut _)),
                    notify_msg,
                    WPARAM(usize::from(is_cab_show)),
                    LPARAM(hwnd.0 as isize),
                );
            }
        }
    }
}

unsafe extern "system" fn backdrop_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn register_backdrop_class() {
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    if REGISTERED.swap(true, Ordering::AcqRel) {
        return;
    }
    let cls = to_wide(BACKDROP_CLASS);
    let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(backdrop_wndproc),
        hInstance: hinst.into(),
        lpszClassName: PCWSTR(cls.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassExW(&wc);
    }
}

fn run_worker(
    cfg_arc: Arc<Mutex<BlurConfig>>,
    active_count: Arc<AtomicU32>,
    notify_hwnd: Arc<AtomicIsize>,
    notify_msg: Arc<AtomicU32>,
    ready_tx: mpsc::SyncSender<(u32, bool)>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut msg = MSG::default();
        // Force creation of the thread message queue before advertising tid.
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        register_backdrop_class();

        let Some(mut state) = WorkerState::new() else {
            let _ = ready_tx.send((0, false));
            CoUninitialize();
            return;
        };
        let tid = windows::Win32::System::Threading::GetCurrentThreadId();
        HOOK_TID.with(|c| c.set(tid));
        HOOK_NOTIFY_TARGET.with(|c| {
            c.set((
                notify_hwnd.load(Ordering::Acquire),
                notify_msg.load(Ordering::Acquire),
            ));
        });

        let hook_fg = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(blur_win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_min = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(blur_win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_obj = SetWinEventHook(
            EVENT_OBJECT_DESTROY,
            EVENT_OBJECT_REORDER,
            None,
            Some(blur_win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        let _ = ready_tx.send((tid, true));

        let init_cfg = *cfg_arc.lock().unwrap();
        state.sync_all(init_cfg, &active_count);
        TRACKED_CABS.with(|s| {
            let mut set = s.borrow_mut();
            set.clear();
            set.extend(state.backdrops.keys().copied());
        });

        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            match msg.message {
                WM_BLUR_SYNC | WM_TIMER => {
                    HOOK_NOTIFY_TARGET.with(|c| {
                        c.set((
                            notify_hwnd.load(Ordering::Acquire),
                            notify_msg.load(Ordering::Acquire),
                        ));
                    });
                    let cfg = *cfg_arc.lock().unwrap();
                    state.sync_all(cfg, &active_count);
                    TRACKED_CABS.with(|s| {
                        let mut set = s.borrow_mut();
                        set.clear();
                        set.extend(state.backdrops.keys().copied());
                    });
                }
                WM_BLUR_EVENT => {
                    let cfg = *cfg_arc.lock().unwrap();
                    if msg.wParam.0 == 1 && msg.lParam.0 != 0 {
                        state.sync_single_if_tracked(HWND(msg.lParam.0 as *mut _), cfg);
                    }
                }
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }

        state.clear_backdrops(&active_count);
        TRACKED_CABS.with(|s| s.borrow_mut().clear());
        HOOK_NOTIFY_TARGET.with(|c| c.set((0, 0)));
        HOOK_TID.with(|c| c.set(0));
        for h in [hook_fg, hook_min, hook_obj] {
            if !h.0.is_null() {
                let _ = UnhookWinEvent(h);
            }
        }
        drop(state);
        CoUninitialize();
    }
}

pub struct ExplorerBlurController {
    cfg: Arc<Mutex<BlurConfig>>,
    active_count: Arc<AtomicU32>,
    notify_hwnd: Arc<AtomicIsize>,
    notify_msg: Arc<AtomicU32>,
    worker_tid: u32,
    worker: Option<JoinHandle<()>>,
    host_backdrop_unsupported: bool,
    last_cfg: BlurConfig,
}

impl Default for ExplorerBlurController {
    fn default() -> Self {
        Self::new()
    }
}

impl ExplorerBlurController {
    pub fn new() -> Self {
        Self {
            cfg: Arc::new(Mutex::new(BlurConfig::default())),
            active_count: Arc::new(AtomicU32::new(0)),
            notify_hwnd: Arc::new(AtomicIsize::new(0)),
            notify_msg: Arc::new(AtomicU32::new(0)),
            worker_tid: 0,
            worker: None,
            host_backdrop_unsupported: false,
            last_cfg: BlurConfig::default(),
        }
    }

    pub fn set_cabinet_notify(&self, hwnd: HWND, msg: u32) {
        self.notify_hwnd.store(hwnd.0 as isize, Ordering::Release);
        self.notify_msg.store(msg, Ordering::Release);
        if self.worker_tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.worker_tid, WM_BLUR_SYNC, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn is_host_backdrop_unsupported(&self) -> bool {
        self.host_backdrop_unsupported
    }

    pub fn active_backdrops(&self) -> u32 {
        self.active_count.load(Ordering::Acquire)
    }

    pub fn nudge_sync(&self) {
        if self.worker_tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(
                    self.worker_tid,
                    WM_BLUR_SYNC,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn sync(
        &mut self,
        enabled: bool,
        blur_amount: u8,
        corner_radius: u16,
        wallpaper_is_light: bool,
        opacity: u8,
    ) {
        let next = BlurConfig {
            enabled,
            blur_amount: blur_amount.min(40),
            corner_radius: corner_radius.min(20),
            wallpaper_is_light,
            opacity: opacity.min(100),
        };
        if !next.enabled {
            self.restore();
            return;
        }
        *self.cfg.lock().unwrap() = next;
        if self.worker.is_none() {
            if self.host_backdrop_unsupported {
                return;
            }
            let (tx, rx) = mpsc::sync_channel(1);
            let cfg_clone = Arc::clone(&self.cfg);
            let cnt_clone = Arc::clone(&self.active_count);
            let nh_clone = Arc::clone(&self.notify_hwnd);
            let nm_clone = Arc::clone(&self.notify_msg);
            let Ok(handle) = std::thread::Builder::new()
                .name("litewall-explorer-blur".into())
                .spawn(move || run_worker(cfg_clone, cnt_clone, nh_clone, nm_clone, tx))
            else {
                self.host_backdrop_unsupported = true;
                return;
            };
            match rx.recv_timeout(std::time::Duration::from_secs(3)) {
                Ok((tid, true)) if tid != 0 => {
                    self.worker_tid = tid;
                    self.worker = Some(handle);
                }
                _ => {
                    self.host_backdrop_unsupported = true;
                    let _ = handle.join();
                    return;
                }
            }
        } else if self.last_cfg != next && self.worker_tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(
                    self.worker_tid,
                    WM_BLUR_SYNC,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        self.last_cfg = next;
    }

    pub fn restore(&mut self) {
        *self.cfg.lock().unwrap() = BlurConfig::default();
        self.last_cfg = BlurConfig::default();
        if self.worker_tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.worker_tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            self.worker_tid = 0;
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        self.active_count.store(0, Ordering::Release);
    }
}

impl Drop for ExplorerBlurController {
    fn drop(&mut self) {
        self.restore();
    }
}

#[derive(Clone, Copy)]
struct SavedAppGlass {
    dwm_backdrop: u32,
    dwm_dark: u32,
    had_layered: bool,
    orig_alpha: u8,
    applied_backdrop: u32,
    applied_dark: u32,
    applied_alpha: u8,
}

fn is_protected_glass_exe(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        "explorer.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "searchhost.exe"
            | "lockapp.exe"
            | "dwm.exe"
            | "csrss.exe"
            | "litewallpaper.exe"
            | "litewallpaperruntime.exe"
            | "litewallpaper.runtime.exe"
    )
}

fn is_protected_glass_class(cls: &str) -> bool {
    matches!(
        cls,
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "CabinetWClass"
    )
}

fn dwm_backdrop_code(backdrop: &str) -> u32 {
    match backdrop {
        "mica" => 2,
        "acrylic" => 3,
        "tabbed" => 4,
        _ => 3,
    }
}

fn hwnd_process_basename_lower(hwnd: HWND) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .is_ok();
    unsafe {
        let _ = CloseHandle(handle);
    }
    if !ok || len == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    let base = full
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    (!base.is_empty()).then_some(base)
}

fn restore_single_app_glass(hwnd: HWND, saved: SavedAppGlass) {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetLayeredWindowAttributes, SetWindowLongW, GWL_EXSTYLE, LWA_ALPHA,
    };
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return;
    }
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(38),
            (&saved.dwm_backdrop as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(20),
            (&saved.dwm_dark as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if saved.had_layered {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), saved.orig_alpha, LWA_ALPHA);
        } else if (ex & WS_EX_LAYERED.0) != 0 {
            let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, (ex & !WS_EX_LAYERED.0) as i32);
        }
    }
}

/// Applies and cleanly restores per-app DWM backdrop + dark titlebar + optional alpha rules (#95).
#[derive(Default)]
pub struct CustomAppGlassController {
    applied: HashMap<isize, SavedAppGlass>,
    last_rules: Vec<litewall_core::explorer::CustomGlassAppRule>,
    last_light: bool,
    last_scan_at: Option<Instant>,
}

impl CustomAppGlassController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sync(
        &mut self,
        rules: &[litewall_core::explorer::CustomGlassAppRule],
        wallpaper_is_light: bool,
    ) {
        if rules.is_empty() {
            if !self.applied.is_empty() || !self.last_rules.is_empty() {
                self.restore();
            }
            return;
        }
        let changed = self.last_rules != rules || self.last_light != wallpaper_is_light;
        if !changed
            && self
                .last_scan_at
                .is_some_and(|t| t.elapsed() < Duration::from_millis(1900))
        {
            return;
        }
        self.last_scan_at = Some(Instant::now());
        self.last_rules = rules.to_vec();
        self.last_light = wallpaper_is_light;

        struct ScanCtx<'a> {
            rules: &'a [litewall_core::explorer::CustomGlassAppRule],
            matched: Vec<(HWND, u32, u8)>,
        }
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
            let ctx = &mut *(lparam.0 as *mut ScanCtx<'_>);
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return true.into();
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&mut cloaked as *mut u32).cast(),
                std::mem::size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
            {
                return true.into();
            }
            let mut cls_buf = [0u16; 96];
            let cls_len = GetClassNameW(hwnd, &mut cls_buf);
            if cls_len <= 0 {
                return true.into();
            }
            let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
            if is_protected_glass_class(&cls) {
                return true.into();
            }
            let Some(exe) = hwnd_process_basename_lower(hwnd) else {
                return true.into();
            };
            if is_protected_glass_exe(&exe) {
                return true.into();
            }
            if let Some(rule) = ctx.rules.iter().find(|r| r.exe == exe) {
                let alpha = ((u16::from(rule.opacity_pct.clamp(55, 100)) * 255) / 100) as u8;
                ctx.matched
                    .push((hwnd, dwm_backdrop_code(&rule.backdrop), alpha));
            }
            true.into()
        }

        let mut ctx = ScanCtx {
            rules,
            matched: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_cb),
                LPARAM(&mut ctx as *mut ScanCtx<'_> as isize),
            );
        }

        let dark_val = u32::from(!wallpaper_is_light);
        let mut live_keys = HashSet::new();
        for (hwnd, bd, alpha) in ctx.matched {
            let key = hwnd.0 as isize;
            live_keys.insert(key);
            let saved = self.applied.entry(key).or_insert_with(|| unsafe {
                use windows::Win32::Foundation::COLORREF;
                use windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE;
                use windows::Win32::UI::WindowsAndMessaging::{
                    GetLayeredWindowAttributes, GetWindowLongW, GWL_EXSTYLE,
                };
                let mut orig_bd = 0u32;
                let _ = DwmGetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(38),
                    (&mut orig_bd as *mut u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                );
                let mut orig_dark = 0u32;
                let _ = DwmGetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(20),
                    (&mut orig_dark as *mut u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                );
                let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                let had_layered = (ex & WS_EX_LAYERED.0) != 0;
                let mut orig_alpha = 255u8;
                if had_layered {
                    let mut cr = COLORREF(0);
                    let mut fl = windows::Win32::UI::WindowsAndMessaging::LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
                    let _ = GetLayeredWindowAttributes(hwnd, Some(&mut cr), Some(&mut orig_alpha), Some(&mut fl));
                }
                SavedAppGlass {
                    dwm_backdrop: orig_bd,
                    dwm_dark: orig_dark,
                    had_layered,
                    orig_alpha,
                    applied_backdrop: u32::MAX,
                    applied_dark: u32::MAX,
                    applied_alpha: 0,
                }
            });
            if saved.applied_backdrop != bd
                || saved.applied_dark != dark_val
                || saved.applied_alpha != alpha
            {
                unsafe {
                    use windows::Win32::Foundation::COLORREF;
                    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
                    use windows::Win32::UI::WindowsAndMessaging::{
                        GetWindowLongW, SetLayeredWindowAttributes, SetWindowLongW, GWL_EXSTYLE,
                        LWA_ALPHA,
                    };
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWINDOWATTRIBUTE(38),
                        (&bd as *const u32).cast(),
                        std::mem::size_of::<u32>() as u32,
                    );
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWINDOWATTRIBUTE(20),
                        (&dark_val as *const u32).cast(),
                        std::mem::size_of::<u32>() as u32,
                    );
                    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                    if alpha < 255 {
                        if (ex & WS_EX_LAYERED.0) == 0 {
                            let _ = SetWindowLongW(
                                hwnd,
                                GWL_EXSTYLE,
                                (ex | WS_EX_LAYERED.0) as i32,
                            );
                        }
                        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
                    } else if saved.had_layered {
                        let _ = SetLayeredWindowAttributes(
                            hwnd,
                            COLORREF(0),
                            saved.orig_alpha,
                            LWA_ALPHA,
                        );
                    } else if (ex & WS_EX_LAYERED.0) != 0 {
                        let _ = SetWindowLongW(
                            hwnd,
                            GWL_EXSTYLE,
                            (ex & !WS_EX_LAYERED.0) as i32,
                        );
                    }
                }
                saved.applied_backdrop = bd;
                saved.applied_dark = dark_val;
                saved.applied_alpha = alpha;
            }
        }

        let stale: Vec<isize> = self
            .applied
            .keys()
            .copied()
            .filter(|k| !live_keys.contains(k))
            .collect();
        for k in stale {
            if let Some(saved) = self.applied.remove(&k) {
                restore_single_app_glass(HWND(k as *mut std::ffi::c_void), saved);
            }
        }
    }

    pub fn restore(&mut self) {
        for (k, saved) in self.applied.drain() {
            restore_single_app_glass(HWND(k as *mut std::ffi::c_void), saved);
        }
        self.last_rules.clear();
        self.last_scan_at = None;
    }
}

impl Drop for CustomAppGlassController {
    fn drop(&mut self) {
        self.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_backdrop_corner_radius_matches_window_state() {
        assert_eq!(compute_explorer_backdrop_corner_px(true, 10, 1.5), 0.0);
        assert_eq!(compute_explorer_backdrop_corner_px(false, 2, 1.5), 0.0);
        assert_eq!(compute_explorer_backdrop_corner_px(false, 3, 1.5), 0.0);
        assert_eq!(compute_explorer_backdrop_corner_px(false, 10, 1.0), 8.0);
        assert_eq!(compute_explorer_backdrop_corner_px(false, 10, 1.5), 12.0);
        assert_eq!(compute_explorer_backdrop_corner_px(false, 6, 1.5), 9.0);
    }

    #[test]
    fn backdrop_swp_flags_skip_redundant_zorder_churn() {
        assert_eq!(compute_backdrop_swp_flags(true, true, true), None);
        let f_move = compute_backdrop_swp_flags(true, false, true).unwrap();
        assert!(f_move.contains(SWP_NOZORDER));
        assert!(f_move.contains(SWP_NOOWNERZORDER));
        assert!(f_move.contains(SWP_NOSENDCHANGING));
        assert!(!f_move.contains(SWP_SHOWWINDOW));
        let f_z = compute_backdrop_swp_flags(true, true, false).unwrap();
        assert!(f_z.contains(SWP_NOMOVE) && f_z.contains(SWP_NOSIZE));
        assert!(!f_z.contains(SWP_NOZORDER));
        let f_show = compute_backdrop_swp_flags(false, false, false).unwrap();
        assert!(f_show.contains(SWP_SHOWWINDOW));
        assert!(!is_valid_screen_rect(RECT { left: -32000, top: -32000, right: -31840, bottom: -31972 }));
        assert!(is_valid_screen_rect(RECT { left: 100, top: 80, right: 1200, bottom: 780 }));
    }

    #[test]
    fn explorer_header_height_and_body_tint_alpha() {
        assert!(explorer_blur_uses_light_surface(true, 0));
        assert!(explorer_blur_uses_light_surface(true, 14));
        assert!(explorer_blur_uses_light_surface(true, 69));
        assert!(!explorer_blur_uses_light_surface(true, 70));
        assert!(!explorer_blur_uses_light_surface(false, 14));
        assert_eq!(compute_explorer_body_tint_alpha(0), 0);
        assert_eq!(compute_explorer_body_tint_alpha(100), 140);
        assert!(compute_explorer_body_tint_alpha(14) > 0 && compute_explorer_body_tint_alpha(14) < 30);

        // Exact caption bounds mapped from window-rect coords into extended-frame coords.
        assert!((compute_explorer_header_height_px(60, 0, false, 1.5) - 60.0).abs() < 0.01);
        assert!((compute_explorer_header_height_px(48, 8, false, 1.0) - 40.0).abs() < 0.01);
        // Fallback when DWM returns empty/implausible bounds.
        assert!((compute_explorer_header_height_px(0, 0, false, 1.5) - 60.0).abs() < 0.01);
        assert!((compute_explorer_header_height_px(0, 0, true, 1.5) - 48.0).abs() < 0.01);
        assert!((compute_explorer_header_height_px(120, 0, false, 1.0) - 40.0).abs() < 0.01);
    }

    #[test]
    fn zero_alloc_cabinet_class_matcher_is_case_insensitive_and_exact() {
        let ok1: Vec<u16> = "CabinetWClass".encode_utf16().collect();
        let ok2: Vec<u16> = "cabinetwclass".encode_utf16().collect();
        let bad1: Vec<u16> = "CabinetWClass2".encode_utf16().collect();
        let bad2: Vec<u16> = "Shell_TrayWnd".encode_utf16().collect();
        assert!(is_cabinet_class_utf16(&ok1));
        assert!(is_cabinet_class_utf16(&ok2));
        assert!(!is_cabinet_class_utf16(&bad1));
        assert!(!is_cabinet_class_utf16(&bad2));
        assert!(!is_cabinet_class_utf16(&[]));
    }

    #[test]
    fn backdrop_wndproc_is_strictly_hit_test_transparent_for_drag_drop() {
        unsafe {
            assert_eq!(
                backdrop_wndproc(HWND::default(), WM_NCHITTEST, WPARAM(0), LPARAM(0)).0,
                HTTRANSPARENT
            );
            assert_eq!(
                backdrop_wndproc(HWND::default(), WM_MOUSEACTIVATE, WPARAM(0), LPARAM(0)).0,
                MA_NOACTIVATE as isize
            );
        }
    }

    #[test]
    fn blur_timer_retries_unready_cabinets_and_stops_when_idle() {
        assert!(!should_keep_blur_timer(0, 0, 0));
        assert!(should_keep_blur_timer(0, 1, 0));
        assert!(should_keep_blur_timer(0, 1, MAX_PENDING_CAB_RETRIES - 1));
        assert!(!should_keep_blur_timer(0, 1, MAX_PENDING_CAB_RETRIES));
        assert!(should_keep_blur_timer(1, 0, MAX_PENDING_CAB_RETRIES));
    }
}
