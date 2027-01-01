//! Pure-Rust Liquid-Glass Radial App & Shortcut Wheel + optional Floating Trigger.
//! Renders via software Direct2D (`D2D1_RENDER_TARGET_TYPE_SOFTWARE`) with
//! premultiplied alpha + `D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE` into a 32bpp DIB pushed
//! with `UpdateLayeredWindow`. Uses ZERO GPU 3D engine, ZERO VRAM, 0 KB DIB when hidden,
//! and ZERO timers/CPU ticks when hidden or settled.

use crate::imaging::{save_png_from_bgra, Still};
use crate::session::power_snapshot;
use crate::shell_icons::{launch_radial_item, IconCache, RadialLaunchOutcome};
use crate::strings::to_wide;
use litewall_core::radial::{
    hit_test_wheel, node_angle_rad, normalize_angle_rad, spring_params, step_angle,
    RadialSettings, Spring, MAX_RADIAL_ITEMS,
};
use litewall_core::{Error, Json, Result};
use std::collections::{HashMap, VecDeque};
use std::f32::consts::FRAC_PI_2;
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC,
    GetDeviceCaps, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ, HMONITOR, LOGPIXELSX, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetLayeredWindowAttributes, GetTopWindow, GetWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, LoadCursorW,
    RegisterClassExW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, UpdateLayeredWindow,
    CS_DBLCLKS, GWLP_USERDATA, GWL_EXSTYLE, GW_HWNDNEXT, IDC_ARROW, LAYERED_WINDOW_ATTRIBUTES_FLAGS,
    LWA_ALPHA, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, ULW_ALPHA, WA_INACTIVE, WM_ACTIVATE,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCCREATE, WM_NCDESTROY, WM_RBUTTONDOWN,
    WNDCLASSEXW, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const OPEN_GRACE_MS: u64 = 160;
const INNER_DEAD_DIP: f32 = 42.0;

#[derive(Clone, Debug)]
enum WheelInput {
    MouseMove { x_px: f32, y_px: f32 },
    LeftDown { x_px: f32, y_px: f32 },
    RightDown,
    KeyDown(u32),
    FocusLost,
}

#[derive(Clone, Debug)]
enum TriggerInput {
    Hover { monitor: isize, hovered: bool },
    Click,
}

struct TriggerInstance {
    monitor: isize,
    hwnd: HWND,
    rect: RECT,
    scale: f32,
    dib: Option<LayeredDib>,
    hovered: bool,
    suppressed: bool,
    suppressed_fullscreen: bool,
    suppressed_overlap: bool,
}

type TriggerUserData = (isize, Arc<Mutex<VecDeque<TriggerInput>>>);

struct LayeredDib {
    dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl LayeredDib {
    fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.0.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(bitmap) = (unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) })
        else {
            unsafe {
                let _ = DeleteDC(dc);
            }
            return None;
        };
        if bits.is_null() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(dc);
            }
            return None;
        }
        let old_obj = unsafe { SelectObject(dc, HGDIOBJ(bitmap.0)) };
        Some(Self {
            dc,
            bitmap,
            old_obj,
            bits: bits as *mut u8,
            width,
            height,
        })
    }

    fn bounds_rect(&self) -> RECT {
        RECT {
            left: 0,
            top: 0,
            right: self.width,
            bottom: self.height,
        }
    }

    fn copy_bgra(&self) -> Vec<u8> {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts(self.bits, len) }.to_vec()
    }
}

impl Drop for LayeredDib {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.0.is_null() {
                if !self.old_obj.0.is_null() {
                    let _ = SelectObject(self.dc, self.old_obj);
                }
                if !self.bitmap.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
                }
                let _ = DeleteDC(self.dc);
            }
        }
    }
}

struct PremulCanvas {
    factory: Option<ID2D1Factory>,
    dwrite: Option<IDWriteFactory>,
    target: Option<ID2D1DCRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    fonts: HashMap<(i32, bool), IDWriteTextFormat>,
    icons: HashMap<u64, ID2D1Bitmap>,
    target_gen: u64,
}

impl PremulCanvas {
    fn new() -> Self {
        Self {
            factory: None,
            dwrite: None,
            target: None,
            brush: None,
            fonts: HashMap::new(),
            icons: HashMap::new(),
            target_gen: 0,
        }
    }

    fn release_surface_caches(&mut self) {
        self.icons.clear();
        self.brush = None;
        self.target = None;
        self.target_gen = 0;
    }

    fn ensure_resources(&mut self) -> bool {
        let Some((factory, dwrite, target, brush, gen)) = crate::d2d_shared::acquire() else {
            return false;
        };
        if self.target_gen != gen {
            self.icons.clear();
            self.target_gen = gen;
        }
        self.factory = Some(factory);
        self.dwrite = Some(dwrite);
        self.target = Some(target);
        self.brush = Some(brush);
        true
    }

    fn begin(&mut self, dib: &LayeredDib, scale: f32) -> bool {
        if !self.ensure_resources() {
            return false;
        }
        let Some(t) = &self.target else {
            return false;
        };
        let bounds = dib.bounds_rect();
        if !crate::d2d_shared::prepare_dc_target(t, dib.dc, &bounds, scale) {
            self.release_surface_caches();
            return false;
        }
        unsafe {
            t.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            t.BeginDraw();
            t.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
        true
    }

    fn end(&mut self) {
        if let Some(t) = &self.target {
            if unsafe { t.EndDraw(None, None) }.is_err() {
                self.release_surface_caches();
                crate::d2d_shared::invalidate_target();
            }
        }
    }

    fn rgba(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
            g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
            b: (rgb & 0xFF) as f32 / 255.0,
            a: alpha.clamp(0.0, 1.0),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, rgb: u32, alpha: f32, width: f32) {
        let (Some(t), Some(b)) = (&self.target, &self.brush) else {
            return;
        };
        unsafe {
            b.SetColor(&Self::rgba(rgb, alpha));
            t.DrawLine(
                windows_numerics::Vector2 { X: x1, Y: y1 },
                windows_numerics::Vector2 { X: x2, Y: y2 },
                b,
                width,
                None::<&ID2D1StrokeStyle>,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rounded_rect(&self, x: f32, y: f32, w: f32, h: f32, rad: f32, rgb: u32, alpha: f32) {
        let (Some(t), Some(b)) = (&self.target, &self.brush) else {
            return;
        };
        unsafe {
            b.SetColor(&Self::rgba(rgb, alpha));
            t.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    radiusX: rad,
                    radiusY: rad,
                },
                b,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stroke_rounded_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rad: f32,
        rgb: u32,
        alpha: f32,
        stroke_w: f32,
    ) {
        let (Some(t), Some(b)) = (&self.target, &self.brush) else {
            return;
        };
        unsafe {
            b.SetColor(&Self::rgba(rgb, alpha));
            t.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    radiusX: rad,
                    radiusY: rad,
                },
                b,
                stroke_w,
                None::<&ID2D1StrokeStyle>,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn label(&mut self, text: &str, x: f32, y: f32, w: f32, h: f32, size: f32, rgb: u32, alpha: f32, bold: bool) {
        if text.is_empty() {
            return;
        }
        let key = ((size * 10.0).round() as i32, bold);
        if !self.fonts.contains_key(&key) {
            if let Some(dw) = &self.dwrite {
                let family = to_wide("Segoe UI Variable Text");
                let locale = to_wide("en-US");
                if let Ok(fmt) = unsafe {
                    dw.CreateTextFormat(
                        PCWSTR(family.as_ptr()),
                        None,
                        if bold {
                            DWRITE_FONT_WEIGHT_SEMI_BOLD
                        } else {
                            DWRITE_FONT_WEIGHT_NORMAL
                        },
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        PCWSTR(locale.as_ptr()),
                    )
                } {
                    unsafe {
                        let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                        let trimming = DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            delimiter: 0,
                            delimiterCount: 0,
                        };
                        let _ = fmt.SetTrimming(&trimming, None);
                    }
                    self.fonts.insert(key, fmt);
                }
            }
        }
        let (Some(t), Some(b), Some(fmt)) = (&self.target, &self.brush, self.fonts.get(&key)) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            b.SetColor(&Self::rgba(rgb, alpha));
            t.DrawText(
                &wide,
                fmt,
                &D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn draw_still(&mut self, still: &Still, x: f32, y: f32, w: f32, h: f32, opacity: f32) {
        let Some(t) = &self.target else {
            return;
        };
        if !self.icons.contains_key(&still.id) {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            if let Ok(bmp) = unsafe {
                t.CreateBitmap(
                    D2D_SIZE_U {
                        width: still.width,
                        height: still.height,
                    },
                    Some(still.pixels.as_ptr().cast()),
                    still.width * 4,
                    &props,
                )
            } {
                if self.icons.len() >= 32 {
                    self.icons.clear();
                }
                self.icons.insert(still.id, bmp);
            }
        }
        if let Some(bmp) = self.icons.get(&still.id) {
            unsafe {
                t.DrawBitmap(
                    bmp,
                    Some(&D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    }),
                    opacity.clamp(0.0, 1.0),
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
    }
}

fn dpi_for_point(pt: POINT) -> u32 {
    static GET_DPI_MON: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    let addr = *GET_DPI_MON.get_or_init(|| unsafe {
        let shcore =
            windows::Win32::System::LibraryLoader::LoadLibraryW(windows::core::w!("shcore.dll"))
                .ok()?;
        let proc = GetProcAddress(
            shcore,
            windows::core::PCSTR(c"GetDpiForMonitor".as_ptr().cast()),
        )?;
        Some(proc as usize)
    });
    if let Some(p) = addr {
        type GetDpiForMonitorFn = unsafe extern "system" fn(
            windows::Win32::Graphics::Gdi::HMONITOR,
            i32,
            *mut u32,
            *mut u32,
        ) -> windows::core::HRESULT;
        let mon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        let mut dx = 0u32;
        let mut dy = 0u32;
        let f: GetDpiForMonitorFn = unsafe { std::mem::transmute(p) };
        if unsafe { f(mon, 0, &mut dx, &mut dy) }.is_ok() && dx >= 96 {
            return dx;
        }
    }
    unsafe {
        let dc = GetDC(None);
        if !dc.0.is_null() {
            let dpi = GetDeviceCaps(Some(dc), LOGPIXELSX);
            let _ = ReleaseDC(None, dc);
            if dpi >= 96 {
                return dpi as u32;
            }
        }
    }
    96
}

fn work_area_at_point(pt: POINT) -> RECT {
    let mon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
        mi.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        }
    }
}

fn adaptive_frame_interval(settings: &RadialSettings) -> Duration {
    if settings.anim_speed == "instant" {
        return Duration::from_millis(16);
    }
    let (saver, ac_dc) = power_snapshot();
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    if saver || ac_dc == 1 || cores <= 4 {
        Duration::from_micros(16_666) // 60 Hz power/legacy balanced
    } else {
        Duration::from_micros(8_333) // 120 Hz on AC high-core desktop
    }
}

struct WheelSim {
    open_x: i32,
    open_y: i32,
    size_px: i32,
    size_dip: f32,
    scale: f32,
    opened_at: Instant,
    last_tick: Instant,
    last_draw: Instant,
    bloom: Spring,
    opacity: Spring,
    spot_angle: f32,
    spot_vel: f32,
    spot_alpha: Spring,
    item_scales: Vec<Spring>,
    hovered: Option<usize>,
    dwell_started: Option<Instant>,
    ripple: Option<(usize, f32)>,
    closing: bool,
    settled: bool,
}

impl WheelSim {
    fn new(
        origin_x: i32,
        origin_y: i32,
        size_px: i32,
        size_dip: f32,
        scale: f32,
        count: usize,
        instant_motion: bool,
    ) -> Self {
        let now = Instant::now();
        let initial = if instant_motion { 1.0 } else { 0.56 };
        let initial_alpha = if instant_motion { 1.0 } else { 0.0 };
        Self {
            open_x: origin_x,
            open_y: origin_y,
            size_px,
            size_dip,
            scale,
            opened_at: now,
            last_tick: now,
            last_draw: now - Duration::from_millis(20),
            bloom: Spring::new(initial),
            opacity: Spring::new(initial_alpha),
            spot_angle: -FRAC_PI_2,
            spot_vel: 0.0,
            spot_alpha: Spring::new(0.0),
            item_scales: (0..count).map(|_| Spring::new(if instant_motion { 1.0 } else { 0.2 })).collect(),
            hovered: None,
            dwell_started: None,
            ripple: None,
            closing: false,
            settled: instant_motion,
        }
    }
}

fn draw_wheel_scene(
    canvas: &mut PremulCanvas,
    dib: &LayeredDib,
    settings: &RadialSettings,
    icons: &mut IconCache,
    sim: &WheelSim,
    dwell_progress: f32,
) {
    if !canvas.begin(dib, sim.scale) {
        return;
    }
    let cx = sim.size_dip * 0.5;
    let cy = sim.size_dip * 0.5;
    let base_r = f32::from(settings.radius_dip);
    let bloom = sim.bloom.value.clamp(0.35, 1.08);
    let ring_r = base_r * bloom;
    let global_a = sim.opacity.value.clamp(0.0, 1.0);
    let glass_a = (f32::from(settings.glass_opacity) / 100.0) * global_a;

    // Frameless, zero-circle floating Liquid-Glass squircle tiles.
    let count = settings.items.len().min(MAX_RADIAL_ITEMS);
    if count > 0 {
        for (i, item) in settings.items.iter().take(count).enumerate() {
            let angle = node_angle_rad(i, count);
            let pop = sim
                .item_scales
                .get(i)
                .map(|s| s.value)
                .unwrap_or(1.0)
                .clamp(0.0, 1.32);
            let is_hov = sim.hovered == Some(i);
            let pull = if is_hov { 6.0 } else { 0.0 };
            let nx = cx + (ring_r + pull) * angle.cos();
            let ny = cy + (ring_r + pull) * angle.sin();
            let tile_sz = 48.0 * pop;
            let rad = 12.0 * pop;
            let x = nx - tile_sz * 0.5;
            let y = ny - tile_sz * 0.5;

            // Soft layered elevation shadow (rounded rect only, zero circles)
            canvas.fill_rounded_rect(
                x - 3.0,
                y - 2.0,
                tile_sz + 6.0,
                tile_sz + 8.0,
                rad + 3.0,
                0x000000,
                if is_hov { 0.34 * global_a } else { 0.22 * global_a },
            );
            canvas.fill_rounded_rect(
                x - 1.0,
                y - 1.0,
                tile_sz + 2.0,
                tile_sz + 4.0,
                rad + 1.0,
                0x000000,
                0.34 * global_a,
            );

            // Liquid-Glass squircle surface
            canvas.fill_rounded_rect(
                x,
                y,
                tile_sz,
                tile_sz,
                rad,
                if is_hov { 0x1E1E1E } else { 0x0E0E0E },
                if is_hov {
                    0.94 * global_a
                } else {
                    0.82 * glass_a
                },
            );
            canvas.line(
                x + rad * 0.65,
                y + 1.0,
                x + tile_sz - rad * 0.65,
                y + 1.0,
                0xFFFFFF,
                if is_hov {
                    0.38 * global_a
                } else {
                    0.16 * global_a
                },
                1.0,
            );
            canvas.stroke_rounded_rect(
                x,
                y,
                tile_sz,
                tile_sz,
                rad,
                0xFFFFFF,
                if is_hov {
                    0.88 * global_a
                } else {
                    0.20 * global_a
                },
                if is_hov { 1.4 } else { 1.0 },
            );

            // Crisp shell icon (or 2-letter monochrome monogram fallback)
            let icon_s = 25.0 * pop;
            let icon_y = ny - icon_s * 0.5 - if is_hov && dwell_progress > 0.02 { 1.5 } else { 0.0 };
            if let Some(still) = icons.get_or_load(item) {
                canvas.draw_still(
                    &still,
                    nx - icon_s * 0.5,
                    icon_y,
                    icon_s,
                    icon_s,
                    global_a,
                );
            } else {
                let short: String = item.label.chars().take(2).collect();
                canvas.label(
                    &short.to_uppercase(),
                    x,
                    y,
                    tile_sz,
                    tile_sz,
                    12.0 * pop,
                    0xF5F5F5,
                    global_a,
                    true,
                );
            }

            // Sleek linear dwell progress bar inside bottom of hovered squircle (no circle arc)
            if is_hov && dwell_progress > 0.02 {
                let bar_w = (tile_sz - 16.0).max(8.0);
                let bar_x = x + (tile_sz - bar_w) * 0.5;
                let bar_y = y + tile_sz - 5.5;
                canvas.fill_rounded_rect(bar_x, bar_y, bar_w, 2.4, 1.2, 0xFFFFFF, 0.20 * global_a);
                let fill_w = (bar_w * dwell_progress.clamp(0.0, 1.0)).max(2.4);
                canvas.fill_rounded_rect(bar_x, bar_y, fill_w, 2.4, 1.2, 0xFFFFFF, 0.94 * global_a);
            }

            // Crisp rounded-square rim confirmation pulse on launch (no expanding circle)
            if let Some((r_idx, prog)) = sim.ripple {
                if r_idx == i {
                    let grow = prog * 13.0;
                    canvas.stroke_rounded_rect(
                        x - grow,
                        y - grow,
                        tile_sz + grow * 2.0,
                        tile_sz + grow * 2.0,
                        rad + grow * 0.4,
                        0xFFFFFF,
                        (1.0 - prog) * 0.88,
                        1.8,
                    );
                }
            }

            // Clean micro-label underneath each squircle tile (with subtle frosted backing pill for light wallpapers)
            if pop > 0.72 {
                let lbl_alpha = if is_hov { 0.98 * global_a } else { 0.88 * global_a };
                let lbl_y = y + tile_sz + 5.0;
                if lbl_y + 15.0 < sim.size_dip - 4.0 {
                    let est_w = (item.label.chars().count() as f32 * 5.6 + 14.0).clamp(36.0, 96.0);
                    let pill_x = nx - est_w * 0.5;
                    canvas.fill_rounded_rect(
                        pill_x,
                        lbl_y,
                        est_w,
                        15.0,
                        7.5,
                        if is_hov { 0x161616 } else { 0x0A0A0A },
                        (if is_hov { 0.84 } else { 0.66 }) * global_a,
                    );
                    canvas.stroke_rounded_rect(
                        pill_x,
                        lbl_y,
                        est_w,
                        15.0,
                        7.5,
                        0xFFFFFF,
                        (if is_hov { 0.30 } else { 0.14 }) * global_a,
                        0.75,
                    );
                    canvas.label(
                        &item.label,
                        nx - 48.0,
                        lbl_y,
                        96.0,
                        15.0,
                        9.2,
                        if is_hov { 0xFFFFFF } else { 0xEAEAEA },
                        lbl_alpha,
                        is_hov,
                    );
                }
            }
        }
    }

    // Minimal center focus: tiny glass pip when neutral, clean pill label when hovered.
    if let Some(item) = sim.hovered.and_then(|i| settings.items.get(i)) {
        let pill_w = 112.0;
        let pill_h = 28.0;
        let px = cx - pill_w * 0.5;
        let py = cy - pill_h * 0.5;
        canvas.fill_rounded_rect(
            px - 2.0,
            py - 1.0,
            pill_w + 4.0,
            pill_h + 4.0,
            9.5,
            0x000000,
            0.34 * global_a,
        );
        canvas.fill_rounded_rect(px, py, pill_w, pill_h, 8.0, 0x0D0D0D, 0.90 * global_a);
        canvas.stroke_rounded_rect(px, py, pill_w, pill_h, 8.0, 0xFFFFFF, 0.34 * global_a, 1.0);
        canvas.label(
            &item.label,
            px + 8.0,
            py,
            pill_w - 16.0,
            pill_h,
            10.5,
            0xFFFFFF,
            0.98 * global_a,
            true,
        );
    } else {
        canvas.fill_rounded_rect(cx - 3.5, cy - 3.5, 7.0, 7.0, 2.0, 0xFFFFFF, 0.30 * global_a);
    }

    canvas.end();
}

/// Renders an offscreen PNG snapshot of the open Radial App Wheel for verification.
pub fn render_radial_preview_png(
    settings: &RadialSettings,
    hovered_index: Option<usize>,
    dwell_progress: f32,
    path: &Path,
) -> Result<()> {
    let size_dip = f32::from(settings.radius_dip) * 2.0 + 144.0;
    let scale = 1.5f32;
    let size_px = (size_dip * scale).round() as i32;
    let dib = LayeredDib::new(size_px, size_px)
        .ok_or_else(|| Error::new("create radial preview DIB"))?;
    let mut canvas = PremulCanvas::new();
    let mut icons = IconCache::new();
    let mut sim = WheelSim::new(0, 0, size_px, size_dip, scale, settings.items.len(), true);
    sim.hovered = hovered_index;
    if let Some(i) = hovered_index {
        sim.spot_angle = node_angle_rad(i, settings.items.len().max(1));
        sim.spot_alpha.snap(1.0);
        if let Some(s) = sim.item_scales.get_mut(i) {
            s.snap(1.22);
        }
    }
    draw_wheel_scene(&mut canvas, &dib, settings, &mut icons, &sim, dwell_progress);

    // Composite over deep desktop wallpaper backdrop for readable PNG verification.
    let mut out = dib.copy_bgra();
    for y in 0..size_px as usize {
        for x in 0..size_px as usize {
            let idx = (y * size_px as usize + x) * 4;
            let a = f32::from(out[idx + 3]) / 255.0;
            let inv = 1.0 - a;
            // Subtle slate-obsidian gradient backdrop so translucent glass halo is visible.
            let gx = x as f32 / size_px as f32;
            let gy = y as f32 / size_px as f32;
            let bg_r = 16.0 + gx * 14.0;
            let bg_g = 20.0 + (1.0 - gy) * 16.0;
            let bg_b = 26.0 + gy * 18.0;
            out[idx] = (f32::from(out[idx]) + bg_b * inv).clamp(0.0, 255.0) as u8;
            out[idx + 1] = (f32::from(out[idx + 1]) + bg_g * inv).clamp(0.0, 255.0) as u8;
            out[idx + 2] = (f32::from(out[idx + 2]) + bg_r * inv).clamp(0.0, 255.0) as u8;
            out[idx + 3] = 255;
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::new(format!("radial PNG folder: {e}")))?;
    }
    save_png_from_bgra(
        &out,
        size_px as u32,
        size_px as u32,
        path,
        size_px as u32,
        size_px as u32,
    )
}

pub fn rects_overlap(a: RECT, b: RECT) -> bool {
    a.right > a.left
        && a.bottom > a.top
        && b.right > b.left
        && b.bottom > b.top
        && a.left < b.right
        && b.left < a.right
        && a.top < b.bottom
        && b.top < a.bottom
}

fn trigger_should_hide(
    hide_in_fullscreen: bool,
    hide_on_overlap: bool,
    fullscreen: bool,
    overlapped: bool,
) -> bool {
    (hide_in_fullscreen && fullscreen) || (hide_on_overlap && overlapped)
}

unsafe fn window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut buf);
    if len <= 0 {
        return String::new();
    }
    crate::strings::to_utf8_lossy(&buf[..len as usize])
}

fn is_excluded_radial_visibility_class(class: &str) -> bool {
    matches!(
        class,
        "Progman"
            | "WorkerW"
            | "SHELLDLL_DefView"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "ForegroundStaging"
            | "ApplicationManager_DesktopShellWindow"
            | "MultitaskingViewFrame"
            | "Shell_InputSwitchTopLevelWindow"
            | "ImmersiveLauncher"
            | "EdgeUiInputTopWndClass"
            | "DummyDWMListenerWindow"
            | "Windows.UI.Input.InputSite.WindowClass"
            | "Windows.UI.Composition.DesktopWindowContentBridge"
            | "Shell_InputSwitchDismissOverlay"
            | "Shell_LightDismissOverlay"
            | "#32768"
            | "tooltips_class32"
    )
}

fn enumerate_monitor_work_areas() -> Vec<(HMONITOR, RECT, u32)> {
    unsafe extern "system" fn cb(
        hmon: HMONITOR,
        _dc: HDC,
        _rc: *mut RECT,
        lp: LPARAM,
    ) -> windows::core::BOOL {
        let out = &mut *(lp.0 as *mut Vec<(HMONITOR, RECT, u32)>);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let center = POINT {
                x: (mi.rcWork.left + mi.rcWork.right) / 2,
                y: (mi.rcWork.top + mi.rcWork.bottom) / 2,
            };
            out.push((hmon, mi.rcWork, dpi_for_point(center)));
        }
        true.into()
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(cb),
            LPARAM(&mut list as *mut Vec<(HMONITOR, RECT, u32)> as isize),
        );
    }
    if list.is_empty() {
        let pt = POINT { x: 200, y: 200 };
        let mon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        list.push((mon, work_area_at_point(pt), dpi_for_point(pt)));
    }
    list
}

fn compute_trigger_rect(work: RECT, edge: &str, scale: f32) -> RECT {
    let s = scale.max(0.5);
    let px_sz = (36.0 * s).round() as i32;
    let pad = (14.0 * s).round() as i32;
    let (x, y) = match edge {
        "left" => (work.left + pad, (work.top + work.bottom - px_sz) / 2),
        "bottom-right" => (work.right - px_sz - pad, work.bottom - px_sz - pad),
        "top-right" => (work.right - px_sz - pad, work.top + pad),
        _ => (work.right - px_sz - pad, (work.top + work.bottom - px_sz) / 2),
    };
    RECT {
        left: x,
        top: y,
        right: x + px_sz,
        bottom: y + px_sz,
    }
}

pub struct RadialOverlay {
    owner_hwnd: HWND,
    wheel_hwnd: HWND,
    triggers: Vec<TriggerInstance>,
    wheel_queue: Arc<Mutex<VecDeque<WheelInput>>>,
    trigger_queue: Arc<Mutex<VecDeque<TriggerInput>>>,
    trigger_suppressed: bool,
    trigger_suppressed_fullscreen: bool,
    trigger_suppressed_overlap: bool,
    wheel_dib: Option<LayeredDib>,
    canvas: PremulCanvas,
    icons: IconCache,
    settings: RadialSettings,
    sim: Option<WheelSim>,
    last_launch_label: String,
    launches: u64,
}

impl Default for RadialOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl RadialOverlay {
    pub fn new() -> Self {
        Self {
            owner_hwnd: HWND::default(),
            wheel_hwnd: HWND::default(),
            triggers: Vec::new(),
            wheel_queue: Arc::new(Mutex::new(VecDeque::with_capacity(64))),
            trigger_queue: Arc::new(Mutex::new(VecDeque::with_capacity(16))),
            trigger_suppressed: false,
            trigger_suppressed_fullscreen: false,
            trigger_suppressed_overlap: false,
            wheel_dib: None,
            canvas: PremulCanvas::new(),
            icons: IconCache::new(),
            settings: RadialSettings::default(),
            sim: None,
            last_launch_label: String::new(),
            launches: 0,
        }
    }

    pub fn init(&mut self, owner_hwnd: HWND, settings: &RadialSettings) -> Result<()> {
        self.owner_hwnd = owner_hwnd;
        self.apply_settings(settings);
        Ok(())
    }

    pub fn apply_settings(&mut self, settings: &RadialSettings) {
        let items_changed = self.settings.items != settings.items;
        let edge_changed = self.settings.floating_edge != settings.floating_edge
            || self.settings.floating_button != settings.floating_button
            || self.settings.enabled != settings.enabled;
        self.settings = settings.clone();
        if self.settings.launch_mode == "click" {
            if let Some(sim) = &mut self.sim {
                sim.dwell_started = None;
            }
        }
        if items_changed {
            self.icons.clear();
            self.canvas.release_surface_caches();
        }
        if !settings.enabled {
            self.trigger_suppressed = false;
            self.trigger_suppressed_fullscreen = false;
            self.trigger_suppressed_overlap = false;
            self.hide_wheel();
            self.hide_trigger();
            return;
        }
        if settings.floating_button {
            if edge_changed || self.triggers.is_empty() {
                self.show_or_update_triggers();
            }
        } else {
            self.trigger_suppressed = false;
            self.trigger_suppressed_overlap = false;
            self.hide_trigger();
        }
    }

    pub fn is_suppressed_by_fullscreen(&self) -> bool {
        self.trigger_suppressed_fullscreen
    }

    pub fn refresh_trigger_geometry(&mut self) {
        if self.settings.enabled && self.settings.floating_button {
            self.show_or_update_triggers();
        }
    }

    pub fn is_open(&self) -> bool {
        self.sim.is_some()
    }

    pub fn toggle_at_cursor(&mut self) {
        if self.is_open() {
            self.begin_close();
        } else {
            self.open_at_cursor();
        }
    }

    pub fn toggle_at_cursor_checked(&mut self, own_pid: u32, exclusive_fs: bool) {
        if self.is_open() {
            self.begin_close();
            return;
        }
        if self.settings.hide_in_fullscreen {
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_err() {
                pt = POINT { x: 200, y: 200 };
            }
            let mon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
            let (is_fs, _) =
                self.inspect_window_obstruction(mon, RECT::default(), own_pid, exclusive_fs, true, false);
            if is_fs {
                return;
            }
        }
        self.open_at_cursor();
    }

    pub fn sync_visibility(&mut self, own_pid: u32, exclusive_fs: bool) {
        if !self.settings.enabled {
            return;
        }
        if self.settings.floating_button {
            let live_count = enumerate_monitor_work_areas().len();
            if live_count != self.triggers.len() {
                self.show_or_update_triggers();
            }
        }
        let need_fs = self.settings.hide_in_fullscreen;
        let mut any_fs = false;
        let mut any_overlap = false;
        let mut all_suppressed = !self.triggers.is_empty();
        let mut dirty_indices = Vec::new();

        for i in 0..self.triggers.len() {
            let tr_rect = self.triggers[i].rect;
            let tr_mon = HMONITOR(self.triggers[i].monitor as *mut c_void);
            let need_overlap = self.settings.hide_on_overlap
                && self.settings.floating_button
                && tr_rect.right > tr_rect.left
                && tr_rect.bottom > tr_rect.top;
            let (is_fs, overlapped) = self.inspect_window_obstruction(
                tr_mon,
                tr_rect,
                own_pid,
                exclusive_fs,
                need_fs,
                need_overlap,
            );
            let tr_fs = self.settings.hide_in_fullscreen && is_fs;
            let tr_ov = self.settings.hide_on_overlap && overlapped;
            let should_hide = trigger_should_hide(
                self.settings.hide_in_fullscreen,
                self.settings.hide_on_overlap,
                is_fs,
                overlapped,
            );
            any_fs |= tr_fs;
            any_overlap |= tr_ov;
            all_suppressed &= should_hide;

            let tr = &mut self.triggers[i];
            tr.suppressed_fullscreen = tr_fs;
            tr.suppressed_overlap = tr_ov;
            let visible =
                !tr.hwnd.0.is_null() && unsafe { IsWindowVisible(tr.hwnd) }.as_bool();
            if should_hide {
                if !tr.suppressed || visible {
                    tr.suppressed = true;
                    tr.hovered = false;
                    if !tr.hwnd.0.is_null() {
                        unsafe {
                            let _ = ShowWindow(tr.hwnd, SW_HIDE);
                        }
                    }
                    tr.dib = None;
                }
            } else if tr.suppressed || !visible {
                tr.suppressed = false;
                dirty_indices.push(i);
            }
        }

        if self.triggers.is_empty() && need_fs {
            let pt = POINT { x: 200, y: 200 };
            let mon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
            any_fs = self
                .inspect_window_obstruction(mon, RECT::default(), own_pid, exclusive_fs, true, false)
                .0;
        }

        let wheel_fs = if need_fs {
            if let Some(sim) = &self.sim {
                let wheel_pt = POINT {
                    x: sim.open_x + sim.size_px / 2,
                    y: sim.open_y + sim.size_px / 2,
                };
                let wheel_mon = unsafe { MonitorFromPoint(wheel_pt, MONITOR_DEFAULTTONEAREST) };
                if let Some(tr) = self.triggers.iter().find(|t| t.monitor == wheel_mon.0 as isize) {
                    tr.suppressed_fullscreen
                } else {
                    self.inspect_window_obstruction(
                        wheel_mon,
                        RECT::default(),
                        own_pid,
                        exclusive_fs,
                        true,
                        false,
                    )
                    .0
                }
            } else {
                false
            }
        } else {
            false
        };

        self.trigger_suppressed_fullscreen = any_fs;
        self.trigger_suppressed_overlap = any_overlap;
        self.trigger_suppressed = self.settings.floating_button && all_suppressed;

        if wheel_fs && self.is_open() {
            self.hide_wheel();
        }
        if !self.settings.floating_button {
            return;
        }
        for i in dirty_indices {
            if self.triggers[i].dib.is_none() {
                let r = self.triggers[i].rect;
                self.triggers[i].dib = LayeredDib::new(r.right - r.left, r.bottom - r.top);
            }
            self.render_trigger_at(i);
            unsafe {
                let _ = ShowWindow(self.triggers[i].hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    fn inspect_window_obstruction(
        &self,
        target_mon: HMONITOR,
        overlap_rect: RECT,
        own_pid: u32,
        exclusive_fs: bool,
        need_fs: bool,
        need_overlap: bool,
    ) -> (bool, bool) {
        if !need_fs && !need_overlap {
            return (false, false);
        }
        let mut is_fs = false;
        let mut overlapped = false;
        unsafe {
            if need_fs {
                let fg = GetForegroundWindow();
                if exclusive_fs
                    && (fg.0.is_null()
                        || MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == target_mon)
                {
                    is_fs = true;
                }
            }
            if (!need_fs || is_fs) && !need_overlap {
                return (is_fs, false);
            }
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let have_mi = GetMonitorInfoW(target_mon, &mut mi).as_bool();
            let work_differs = have_mi
                && (mi.rcWork.left != mi.rcMonitor.left
                    || mi.rcWork.top != mi.rcMonitor.top
                    || mi.rcWork.right != mi.rcMonitor.right
                    || mi.rcWork.bottom != mi.rcMonitor.bottom);

            let mut cur = GetTopWindow(None).ok();
            for _ in 0..256 {
                let Some(hwnd) = cur.filter(|h| !h.0.is_null()) else {
                    break;
                };
                cur = GetWindow(hwnd, GW_HWNDNEXT).ok();
                if hwnd == self.wheel_hwnd
                    || self.triggers.iter().any(|t| t.hwnd == hwnd)
                    || !IsWindowVisible(hwnd).as_bool()
                    || IsIconic(hwnd).as_bool()
                {
                    continue;
                }
                let class = window_class_name(hwnd);
                if class == "Progman"
                    || (class == "WorkerW"
                        && FindWindowExW(
                            Some(hwnd),
                            None,
                            windows::core::w!("SHELLDLL_DefView"),
                            None,
                        )
                        .is_ok())
                {
                    break;
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == 0
                    || pid == own_pid
                    || crate::desktop::is_desktop_shell_overlay(hwnd)
                    || is_excluded_radial_visibility_class(&class)
                {
                    continue;
                }
                let mut cloaked = 0u32;
                if DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED,
                    &mut cloaked as *mut u32 as *mut c_void,
                    std::mem::size_of::<u32>() as u32,
                )
                .is_ok()
                    && cloaked != 0
                {
                    continue;
                }
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                if (ex & WS_EX_TRANSPARENT.0) != 0
                    || (ex & WS_EX_NOACTIVATE.0) != 0
                    || ((ex & WS_EX_TOOLWINDOW.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0)
                {
                    continue;
                }
                if (ex & WS_EX_LAYERED.0) != 0 {
                    let mut alpha = 255u8;
                    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
                    if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags))
                        .is_ok()
                        && (flags.0 & LWA_ALPHA.0) != 0
                        && alpha == 0
                    {
                        continue;
                    }
                }
                let mut rect = RECT::default();
                let frame_ok = DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut rect as *mut RECT as *mut c_void,
                    std::mem::size_of::<RECT>() as u32,
                )
                .is_ok()
                    && rect.right > rect.left
                    && rect.bottom > rect.top;
                if !frame_ok
                    && (GetWindowRect(hwnd, &mut rect).is_err()
                        || rect.right <= rect.left
                        || rect.bottom <= rect.top)
                {
                    continue;
                }
                if need_fs && !is_fs && have_mi && MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) == target_mon {
                    let covers_monitor = rect.left <= mi.rcMonitor.left + 2
                        && rect.top <= mi.rcMonitor.top + 2
                        && rect.right >= mi.rcMonitor.right - 2
                        && rect.bottom >= mi.rcMonitor.bottom - 2;
                    if covers_monitor && (work_differs || !IsZoomed(hwnd).as_bool()) {
                        is_fs = true;
                    }
                }
                if need_overlap && !overlapped && rects_overlap(rect, overlap_rect) {
                    overlapped = true;
                }
                if (!need_fs || is_fs) && (!need_overlap || overlapped) {
                    break;
                }
            }
        }
        (is_fs, overlapped)
    }

    pub fn open_at_cursor(&mut self) {
        if !self.settings.enabled || self.settings.items.is_empty() {
            return;
        }
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            pt = POINT { x: 960, y: 540 };
        }
        self.open_at(pt.x, pt.y);
    }

    pub fn open_at(&mut self, screen_x: i32, screen_y: i32) {
        if !self.settings.enabled || self.settings.items.is_empty() {
            return;
        }
        if self.ensure_wheel_window().is_err() {
            return;
        }
        let pt = POINT {
            x: screen_x,
            y: screen_y,
        };
        let dpi = dpi_for_point(pt);
        let scale = dpi as f32 / 96.0;
        let size_dip = f32::from(self.settings.radius_dip) * 2.0 + 144.0;
        let size_px = (size_dip * scale).round() as i32;
        let work = work_area_at_point(pt);
        let work_w = (work.right - work.left).max(size_px);
        let work_h = (work.bottom - work.top).max(size_px);
        let clamped_x = (screen_x - size_px / 2)
            .clamp(work.left, work.left + work_w - size_px);
        let clamped_y = (screen_y - size_px / 2)
            .clamp(work.top, work.top + work_h - size_px);

        let recreate_dib = self
            .wheel_dib
            .as_ref()
            .is_none_or(|d| d.width != size_px || d.height != size_px);
        if recreate_dib {
            self.wheel_dib = LayeredDib::new(size_px, size_px);
        }
        if let Ok(mut q) = self.wheel_queue.lock() {
            q.clear();
        }
        let instant = self.settings.anim_speed == "instant";
        let sim = WheelSim::new(
            clamped_x,
            clamped_y,
            size_px,
            size_dip,
            scale,
            self.settings.items.len(),
            instant,
        );
        self.sim = Some(sim);
        self.render_wheel_frame(0.0);
        unsafe {
            let _ = ShowWindow(self.wheel_hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.wheel_hwnd);
        }
    }

    pub fn begin_close(&mut self) {
        if self.settings.anim_speed == "instant" {
            self.hide_wheel();
            return;
        }
        if let Some(sim) = &mut self.sim {
            sim.closing = true;
            sim.settled = false;
            sim.dwell_started = None;
        }
    }

    pub fn release_surface_caches(&mut self) {
        self.canvas.release_surface_caches();
    }

    pub fn hide_wheel(&mut self) {
        self.sim = None;
        if !self.wheel_hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(self.wheel_hwnd, SW_HIDE);
            }
        }
        // Free backing DIB & D2D bitmaps immediately when hidden (~0 KB surface RAM).
        self.wheel_dib = None;
        self.canvas.release_surface_caches();
    }

    pub fn next_frame_deadline(&self) -> Option<Instant> {
        let sim = self.sim.as_ref()?;
        if !sim.settled || sim.closing || sim.ripple.is_some() {
            return Some(sim.last_draw + adaptive_frame_interval(&self.settings));
        }
        if let Some(dwell_start) = sim.dwell_started {
            if matches!(
                self.settings.launch_mode.as_str(),
                "hover-instant" | "hover-dwell"
            ) {
                let _ = dwell_start;
                return Some(sim.last_draw + adaptive_frame_interval(&self.settings));
            }
        }
        None
    }

    /// Processes queued mouse/keyboard/trigger inputs and advances animation when due.
    /// Returns `true` if a launch action requires opening the Dashboard UI window.
    pub fn service(&mut self) -> bool {
        let mut trigger_clicked = false;
        let mut hover_dirty_mons = Vec::new();
        let trig_events: Vec<TriggerInput> = self
            .trigger_queue
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        for ev in trig_events {
            match ev {
                TriggerInput::Hover { monitor, hovered } => {
                    if let Some(tr) = self.triggers.iter_mut().find(|t| t.monitor == monitor) {
                        if tr.hovered != hovered {
                            tr.hovered = hovered;
                            if !hover_dirty_mons.contains(&monitor) {
                                hover_dirty_mons.push(monitor);
                            }
                        }
                    }
                }
                TriggerInput::Click => trigger_clicked = true,
            }
        }
        if self.settings.floating_button {
            for mon in hover_dirty_mons {
                if let Some(idx) = self
                    .triggers
                    .iter()
                    .position(|t| t.monitor == mon && !t.suppressed && !t.hwnd.0.is_null())
                {
                    self.render_trigger_at(idx);
                }
            }
        }
        if trigger_clicked {
            self.toggle_at_cursor();
        }

        if self.sim.is_none() {
            return false;
        }

        let events: Vec<WheelInput> = self
            .wheel_queue
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();

        let mut launch_idx: Option<usize> = None;
        let mut close_now = false;
        let mut mouse_moved = false;

        for ev in events {
            let Some(sim) = &mut self.sim else {
                break;
            };
            if sim.closing {
                continue;
            }
            match ev {
                WheelInput::FocusLost | WheelInput::RightDown => {
                    close_now = true;
                }
                WheelInput::KeyDown(vk) => {
                    let n = self.settings.items.len();
                    if vk == u32::from(VK_ESCAPE.0) {
                        close_now = true;
                    } else if vk == u32::from(VK_RETURN.0) {
                        launch_idx = sim.hovered;
                    } else if n > 0
                        && (vk == u32::from(VK_RIGHT.0)
                            || vk == u32::from(VK_DOWN.0)
                            || vk == u32::from(VK_LEFT.0)
                            || vk == u32::from(VK_UP.0))
                    {
                        let step = if vk == u32::from(VK_LEFT.0) || vk == u32::from(VK_UP.0) {
                            n - 1
                        } else {
                            1
                        };
                        let next = sim.hovered.map_or(0, |cur| (cur + step) % n);
                        sim.hovered = Some(next);
                        sim.dwell_started = None;
                        sim.settled = false;
                        mouse_moved = true;
                    }
                }
                WheelInput::LeftDown { x_px, y_px } => {
                    let dx = x_px / sim.scale - sim.size_dip * 0.5;
                    let dy = y_px / sim.scale - sim.size_dip * 0.5;
                    let hit = hit_test_wheel(
                        dx,
                        dy,
                        self.settings.items.len(),
                        INNER_DEAD_DIP,
                        f32::from(self.settings.radius_dip) + 46.0,
                    );
                    if let Some(idx) = hit.index {
                        launch_idx = Some(idx);
                    } else if hit.distance > f32::from(self.settings.radius_dip) + 48.0
                        || hit.in_dead_zone
                    {
                        close_now = true;
                    }
                }
                WheelInput::MouseMove { x_px, y_px } => {
                    mouse_moved = true;
                    let dx = x_px / sim.scale - sim.size_dip * 0.5;
                    let dy = y_px / sim.scale - sim.size_dip * 0.5;
                    let outer_flick = f32::from(self.settings.radius_dip) + 42.0;
                    let hit = hit_test_wheel(
                        dx,
                        dy,
                        self.settings.items.len(),
                        INNER_DEAD_DIP,
                        outer_flick,
                    );
                    if sim.hovered != hit.index {
                        sim.hovered = hit.index;
                        sim.dwell_started = if matches!(
                            self.settings.launch_mode.as_str(),
                            "hover-instant" | "hover-dwell"
                        ) {
                            hit.index.map(|_| Instant::now())
                        } else {
                            None
                        };
                        sim.settled = false;
                    }
                    let grace_elapsed =
                        sim.opened_at.elapsed() >= Duration::from_millis(OPEN_GRACE_MS);
                    if grace_elapsed
                        && self.settings.outer_flick_launch
                        && hit.past_outer_flick
                        && self.settings.launch_mode != "click"
                    {
                        if let Some(idx) = hit.index {
                            launch_idx = Some(idx);
                        }
                    }
                }
            }
        }

        if close_now {
            self.begin_close();
        }

        if launch_idx.is_none() {
            if let Some(sim) = &self.sim {
                if !sim.closing && sim.ripple.is_none() {
                    if let (Some(idx), Some(started)) = (sim.hovered, sim.dwell_started) {
                        let req_ms = match self.settings.launch_mode.as_str() {
                            "hover-instant" => u64::from(self.settings.dwell_ms),
                            "hover-dwell" => u64::from(self.settings.dwell_ms.max(240)),
                            _ => u64::MAX,
                        };
                        if req_ms != u64::MAX
                            && sim.opened_at.elapsed() >= Duration::from_millis(OPEN_GRACE_MS)
                            && started.elapsed() >= Duration::from_millis(req_ms)
                        {
                            launch_idx = Some(idx);
                        }
                    }
                }
            }
        }

        let mut open_ui_requested = false;
        if let Some(idx) = launch_idx {
            if let Some(item) = self.settings.items.get(idx).cloned() {
                if let Ok(outcome) = launch_radial_item(&item, self.owner_hwnd) {
                    self.last_launch_label = item.label.clone();
                    self.launches = self.launches.saturating_add(1);
                    if outcome == RadialLaunchOutcome::OpenUiRequested {
                        open_ui_requested = true;
                    }
                }
                if self.settings.anim_speed == "instant" {
                    self.hide_wheel();
                    return open_ui_requested;
                }
                if let Some(sim) = &mut self.sim {
                    sim.ripple = Some((idx, 0.0));
                    sim.closing = true;
                    sim.settled = false;
                }
            }
        }

        let Some(sim) = &mut self.sim else {
            return open_ui_requested;
        };
        let now = Instant::now();
        let dt = now.duration_since(sim.last_tick).as_secs_f32().clamp(0.0, 0.05);
        sim.last_tick = now;

        let frame_due = mouse_moved || now.duration_since(sim.last_draw) >= adaptive_frame_interval(&self.settings);
        if sim.settled && sim.dwell_started.is_none() && !mouse_moved {
            return open_ui_requested;
        }
        if !frame_due {
            return open_ui_requested;
        }

        let (stiff, damp) = spring_params(&self.settings.anim_speed);
        let count = self.settings.items.len().min(MAX_RADIAL_ITEMS);
        let (target_bloom, target_opacity) = if sim.closing { (0.72, 0.0) } else { (1.0, 1.0) };
        sim.bloom.step(target_bloom, stiff, damp, dt);
        sim.opacity.step(target_opacity, stiff * 1.1, damp * 1.1, dt);

        if let Some(hov) = sim.hovered {
            let target_ang = node_angle_rad(hov, count.max(1));
            step_angle(&mut sim.spot_angle, &mut sim.spot_vel, target_ang, stiff * 1.3, damp * 1.05, dt);
            sim.spot_alpha.step(1.0, stiff, damp, dt);
        } else {
            sim.spot_alpha.step(0.0, stiff, damp, dt);
        }

        for (i, spring) in sim.item_scales.iter_mut().enumerate() {
            let target = if sim.closing {
                0.78
            } else if sim.hovered == Some(i) {
                1.22
            } else {
                let stagger = Duration::from_millis((i as u64) * 14);
                if self.settings.anim_speed == "instant" || sim.opened_at.elapsed() >= stagger {
                    1.0
                } else {
                    0.35
                }
            };
            spring.step(target, stiff, damp, dt);
        }

        if let Some((_, ref mut prog)) = sim.ripple {
            *prog = (*prog + dt * 6.5).min(1.0);
        }

        let dwell_progress = if sim.closing || sim.ripple.is_some() {
            0.0
        } else if let (Some(_), Some(started)) = (sim.hovered, sim.dwell_started) {
            match self.settings.launch_mode.as_str() {
                "hover-instant" => {
                    (started.elapsed().as_secs_f32() * 1000.0 / f32::from(self.settings.dwell_ms.max(80)))
                        .clamp(0.0, 1.0)
                }
                "hover-dwell" => {
                    (started.elapsed().as_secs_f32() * 1000.0
                        / f32::from(self.settings.dwell_ms.max(240)))
                    .clamp(0.0, 1.0)
                }
                _ => 0.0,
            }
        } else {
            0.0
        };

        if sim.closing && sim.opacity.is_settled(0.0, 0.025) {
            self.hide_wheel();
            return open_ui_requested;
        }

        let mut all_settled = sim.bloom.is_settled(target_bloom, 0.005)
            && sim.opacity.is_settled(target_opacity, 0.01)
            && sim.spot_alpha.is_settled(if sim.hovered.is_some() { 1.0 } else { 0.0 }, 0.01)
            && !sim.closing
            && sim.ripple.is_none();
        if all_settled {
            if let Some(hov) = sim.hovered {
                let target_ang = node_angle_rad(hov, count.max(1));
                if normalize_angle_rad(target_ang - sim.spot_angle).abs() > 0.015 {
                    all_settled = false;
                }
            }
            for (i, s) in sim.item_scales.iter().enumerate() {
                let t = if sim.hovered == Some(i) { 1.22 } else { 1.0 };
                if !s.is_settled(t, 0.008) {
                    all_settled = false;
                    break;
                }
            }
        }
        sim.settled = all_settled && sim.dwell_started.is_none();
        sim.last_draw = now;

        self.render_wheel_frame(dwell_progress);
        open_ui_requested
    }

    fn render_wheel_frame(&mut self, dwell_progress: f32) {
        let (Some(dib), Some(sim)) = (&self.wheel_dib, &self.sim) else {
            return;
        };
        draw_wheel_scene(
            &mut self.canvas,
            dib,
            &self.settings,
            &mut self.icons,
            sim,
            dwell_progress,
        );
        let dst = POINT {
            x: sim.open_x,
            y: sim.open_y,
        };
        let sz = SIZE {
            cx: sim.size_px,
            cy: sim.size_px,
        };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                self.wheel_hwnd,
                None,
                Some(&dst),
                Some(&sz),
                Some(dib.dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    fn ensure_wheel_window(&mut self) -> Result<()> {
        if !self.wheel_hwnd.0.is_null() {
            return Ok(());
        }
        let cls = to_wide("LiteWallpaperRadialWheel");
        let module = unsafe { GetModuleHandleW(None) }.map_err(|_| Error::new("radial module"))?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wheel_proc),
            hInstance: HINSTANCE(module.0),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        let atom = unsafe { RegisterClassExW(&wc) };
        if atom == 0 && crate::error::last_error() != 1410 {
            return Err(crate::error::win32_error(
                "register radial wheel",
                crate::error::last_error(),
            ));
        }
        let ptr = Arc::into_raw(Arc::clone(&self.wheel_queue));
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(cls.as_ptr()),
                PCWSTR(to_wide("Lite Wallpaper App Wheel").as_ptr()),
                WS_POPUP,
                0,
                0,
                100,
                100,
                None,
                None,
                Some(HINSTANCE(module.0)),
                Some(ptr.cast()),
            )
        };
        match hwnd {
            Ok(h) if !h.0.is_null() => {
                self.wheel_hwnd = h;
                Ok(())
            }
            _ => {
                unsafe {
                    drop(Arc::from_raw(ptr));
                }
                Err(Error::new("create radial wheel window"))
            }
        }
    }

    fn create_trigger_window(&self, monitor: isize) -> Option<HWND> {
        let cls = to_wide("LiteWallpaperRadialTrigger");
        let module = unsafe { GetModuleHandleW(None) }.ok()?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(trigger_proc),
            hInstance: HINSTANCE(module.0),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        let atom = unsafe { RegisterClassExW(&wc) };
        if atom == 0 && crate::error::last_error() != 1410 {
            return None;
        }
        let payload: Arc<TriggerUserData> = Arc::new((monitor, Arc::clone(&self.trigger_queue)));
        let ptr = Arc::into_raw(payload);
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR(to_wide("Lite Wallpaper Wheel Button").as_ptr()),
                WS_POPUP,
                0,
                0,
                40,
                40,
                None,
                None,
                Some(HINSTANCE(module.0)),
                Some(ptr.cast()),
            )
        };
        match hwnd {
            Ok(h) if !h.0.is_null() => Some(h),
            _ => {
                unsafe {
                    drop(Arc::from_raw(ptr));
                }
                None
            }
        }
    }

    fn show_or_update_triggers(&mut self) {
        let monitors = enumerate_monitor_work_areas();
        let live_keys: Vec<isize> = monitors.iter().map(|&(m, _, _)| m.0 as isize).collect();

        // Remove triggers belonging to disconnected monitors.
        let mut i = 0;
        while i < self.triggers.len() {
            if !live_keys.contains(&self.triggers[i].monitor) {
                let mut dead = self.triggers.remove(i);
                dead.dib = None;
                if !dead.hwnd.0.is_null() {
                    unsafe {
                        let _ = DestroyWindow(dead.hwnd);
                    }
                }
            } else {
                i += 1;
            }
        }

        // Create/update one floating trigger button on every active monitor (issue #75).
        for (hmon, work, dpi) in monitors {
            let key = hmon.0 as isize;
            let scale = dpi as f32 / 96.0;
            let rect = compute_trigger_rect(work, &self.settings.floating_edge, scale);
            let px_sz = (rect.right - rect.left).max(1);
            let existing_idx = self.triggers.iter().position(|t| t.monitor == key);
            let idx = if let Some(idx) = existing_idx {
                let tr = &mut self.triggers[idx];
                tr.scale = scale;
                tr.rect = rect;
                if tr
                    .dib
                    .as_ref()
                    .is_none_or(|d| d.width != px_sz || d.height != px_sz)
                {
                    tr.dib = LayeredDib::new(px_sz, px_sz);
                }
                idx
            } else {
                let Some(hwnd) = self.create_trigger_window(key) else {
                    continue;
                };
                self.triggers.push(TriggerInstance {
                    monitor: key,
                    hwnd,
                    rect,
                    scale,
                    dib: LayeredDib::new(px_sz, px_sz),
                    hovered: false,
                    suppressed: false,
                    suppressed_fullscreen: false,
                    suppressed_overlap: false,
                });
                self.triggers.len() - 1
            };
            if !self.triggers[idx].suppressed {
                self.render_trigger_at(idx);
            }
            unsafe {
                let _ = ShowWindow(
                    self.triggers[idx].hwnd,
                    if self.triggers[idx].suppressed {
                        SW_HIDE
                    } else {
                        SW_SHOWNOACTIVATE
                    },
                );
            }
        }
    }

    fn render_trigger_at(&mut self, idx: usize) {
        let Some(tr) = self.triggers.get(idx) else {
            return;
        };
        let Some(dib) = &tr.dib else {
            return;
        };
        if tr.hwnd.0.is_null() {
            return;
        }
        if !self.canvas.begin(dib, tr.scale) {
            return;
        }
        let sz = 36.0f32;
        let hov = tr.hovered;
        // Soft rounded-rect drop shadow (zero circles)
        self.canvas.fill_rounded_rect(
            1.0,
            2.0,
            sz - 2.0,
            sz - 2.0,
            10.5,
            0x000000,
            if hov { 0.42 } else { 0.28 },
        );
        self.canvas.fill_rounded_rect(
            2.0,
            2.0,
            sz - 4.0,
            sz - 4.0,
            9.5,
            if hov { 0x1E1E1E } else { 0x0D0D0D },
            if hov { 0.94 } else { 0.80 },
        );
        self.canvas.stroke_rounded_rect(
            2.0,
            2.0,
            sz - 4.0,
            sz - 4.0,
            9.5,
            0xFFFFFF,
            if hov { 0.86 } else { 0.30 },
            1.1,
        );
        // Clean 2x2 bento grid icon (4 rounded squares, zero circles)
        let alpha = if hov { 0.96 } else { 0.78 };
        for row in 0..2 {
            for col in 0..2 {
                let bx = 12.2 + col as f32 * 6.8;
                let by = 12.2 + row as f32 * 6.8;
                self.canvas.fill_rounded_rect(bx, by, 4.8, 4.8, 1.3, 0xFFFFFF, alpha);
            }
        }
        self.canvas.end();

        let dst = POINT {
            x: tr.rect.left,
            y: tr.rect.top,
        };
        let s = SIZE {
            cx: dib.width,
            cy: dib.height,
        };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                tr.hwnd,
                None,
                Some(&dst),
                Some(&s),
                Some(dib.dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    fn hide_trigger(&mut self) {
        for tr in &mut self.triggers {
            if !tr.hwnd.0.is_null() {
                unsafe {
                    let _ = ShowWindow(tr.hwnd, SW_HIDE);
                }
            }
            tr.dib = None;
        }
    }

    pub fn destroy(&mut self) {
        self.hide_wheel();
        for mut tr in self.triggers.drain(..) {
            tr.dib = None;
            if !tr.hwnd.0.is_null() {
                unsafe {
                    let _ = DestroyWindow(tr.hwnd);
                }
            }
        }
        if !self.wheel_hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.wheel_hwnd);
            }
            self.wheel_hwnd = HWND::default();
        }
    }

    pub fn status_json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("enabled", self.settings.enabled)
            .set("open", self.is_open())
            .set("floating_button", self.settings.floating_button)
            .set("hide_on_overlap", self.settings.hide_on_overlap)
            .set("hide_in_fullscreen", self.settings.hide_in_fullscreen)
            .set("trigger_hidden", self.trigger_suppressed)
            .set("hidden_fullscreen", self.trigger_suppressed_fullscreen)
            .set("hidden_overlap", self.trigger_suppressed_overlap)
            .set("item_count", f64::from(self.settings.items.len() as u32))
            .set("launches", f64::from(self.launches as u32))
            .set("last_launched", self.last_launch_label.clone())
            .set("hotkey", self.settings.hotkey.clone());
        obj
    }
}

impl Drop for RadialOverlay {
    fn drop(&mut self) {
        self.destroy();
    }
}

unsafe extern "system" fn wheel_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(l.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return LRESULT(1);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Mutex<VecDeque<WheelInput>>;
    if msg == WM_NCDESTROY {
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        if !ptr.is_null() {
            drop(Arc::from_raw(ptr));
        }
        return LRESULT(0);
    }
    if !ptr.is_null() {
        let q = &*ptr;
        let x_px = ((l.0 as u32 & 0xFFFF) as i16) as f32;
        let y_px = (((l.0 as u32 >> 16) & 0xFFFF) as i16) as f32;
        let input = match msg {
            WM_MOUSEMOVE => Some(WheelInput::MouseMove { x_px, y_px }),
            WM_LBUTTONDOWN => Some(WheelInput::LeftDown { x_px, y_px }),
            WM_RBUTTONDOWN => Some(WheelInput::RightDown),
            WM_KEYDOWN => Some(WheelInput::KeyDown(w.0 as u32)),
            WM_ACTIVATE if (w.0 as u32 & 0xFFFF) == WA_INACTIVE => Some(WheelInput::FocusLost),
            _ => None,
        };
        if let Some(ev) = input {
            if let Ok(mut guard) = q.lock() {
                if guard.len() < 128 {
                    guard.push_back(ev);
                }
            }
            return LRESULT(0);
        }
    }
    DefWindowProcW(hwnd, msg, w, l)
}

unsafe extern "system" fn trigger_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(l.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return LRESULT(1);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TriggerUserData;
    if msg == WM_NCDESTROY {
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        if !ptr.is_null() {
            drop(Arc::from_raw(ptr));
        }
        return LRESULT(0);
    }
    if !ptr.is_null() {
        let (monitor, ref q) = *ptr;
        match msg {
            WM_MOUSEMOVE => {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                if let Ok(mut guard) = q.lock() {
                    guard.push_back(TriggerInput::Hover {
                        monitor,
                        hovered: true,
                    });
                }
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                if let Ok(mut guard) = q.lock() {
                    guard.push_back(TriggerInput::Hover {
                        monitor,
                        hovered: false,
                    });
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                if let Ok(mut guard) = q.lock() {
                    guard.push_back(TriggerInput::Click);
                }
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, w, l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_radial_preview_png_cleanly() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let mut s = RadialSettings::default();
        s.anim_speed = "snappy".into();
        let out = std::env::temp_dir().join("litewall-radial-unit-test.png");
        let _ = std::fs::remove_file(&out);
        render_radial_preview_png(&s, Some(1), 0.72, &out).unwrap();
        let meta = std::fs::metadata(&out).unwrap();
        assert!(meta.len() > 2048);
        let _ = std::fs::remove_file(&out);
        if let Some(dir) = std::env::var_os("LITEWALL_RADIAL_PREVIEW_DIR") {
            let dir = std::path::PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&dir);
            render_radial_preview_png(&s, None, 0.0, &dir.join("radial-neutral.png")).unwrap();
            render_radial_preview_png(&s, Some(1), 0.72, &dir.join("radial-hovered.png")).unwrap();
        }
    }

    #[test]
    fn rects_overlap_handles_intersection_touching_and_empty() {
        let trigger = RECT {
            left: 1870,
            top: 500,
            right: 1906,
            bottom: 536,
        };
        let overlapping = RECT {
            left: 100,
            top: 100,
            right: 1920,
            bottom: 1040,
        };
        let adjacent = RECT {
            left: 0,
            top: 0,
            right: 1870,
            bottom: 1040,
        };
        let empty = RECT {
            left: 1880,
            top: 510,
            right: 1880,
            bottom: 520,
        };
        assert!(rects_overlap(trigger, overlapping));
        assert!(!rects_overlap(trigger, adjacent));
        assert!(!rects_overlap(trigger, empty));
    }

    #[test]
    fn trigger_visibility_policy_respects_fullscreen_and_overlap_toggles() {
        assert!(!trigger_should_hide(true, true, false, false));
        assert!(trigger_should_hide(true, false, true, false));
        assert!(!trigger_should_hide(false, true, true, false));
        assert!(trigger_should_hide(false, true, false, true));
        assert!(!trigger_should_hide(true, false, false, true));
    }

    #[test]
    fn compute_trigger_rect_handles_multi_monitor_negative_coords_and_dpi() {
        let left_mon = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1032,
        };
        let r_right = compute_trigger_rect(left_mon, "right", 1.5);
        assert_eq!(r_right.right - r_right.left, 54);
        assert_eq!(r_right.bottom - r_right.top, 54);
        assert_eq!(r_right.right, -21);
        assert!(r_right.top > 0 && r_right.bottom < 1032);

        let r_left = compute_trigger_rect(left_mon, "left", 1.0);
        assert_eq!(r_left.left, -1906);
        assert_eq!(r_left.right - r_left.left, 36);

        let r_br = compute_trigger_rect(
            RECT {
                left: 1920,
                top: 0,
                right: 4480,
                bottom: 1392,
            },
            "bottom-right",
            1.25,
        );
        assert_eq!(r_br.right, 4480 - 18);
        assert_eq!(r_br.bottom, 1392 - 18);
    }
}
