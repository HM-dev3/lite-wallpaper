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
    compute_anchor_window_rect, glow_theme_rgb, is_bottom_position, normalize_top_bar_scale,
    spring_step, spring_step_eps, top_bar_app_matches, TopBarSettings, TOP_BAR_GLOW_THEMES,
};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{Interface, GUID, HRESULT, HSTRING, PCSTR, PCWSTR};
use windows::Foundation::IPropertyValue;
use windows::Foundation::PropertyValue;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource};
use windows::Graphics::IGeometrySource2D;
use windows::Graphics::SizeInt32;
use windows::UI::Composition::{
    CompositionBrush, CompositionEffectBrush, CompositionEffectFactory,
    CompositionEffectFactoryLoadStatus, CompositionEffectSourceParameter,
    CompositionGeometricClip, CompositionGraphicsDevice, CompositionPath,
    CompositionPathGeometry, Compositor, ContainerVisual, Desktop::DesktopWindowTarget,
    ICompositionBrush, SpriteVisual,
};
use windows::Win32::Foundation::{
    COLORREF, E_INVALIDARG, E_NOINTERFACE, E_POINTER, HINSTANCE, HWND, LPARAM,
    LRESULT, POINT, RECT, SIZE, S_OK, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Brush, ID2D1Device, ID2D1DeviceContext, ID2D1Factory,
    ID2D1Factory1, ID2D1Geometry, ID2D1LinearGradientBrush, ID2D1PathGeometry,
    ID2D1RadialGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_DASH,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_MULTI_THREADED, D2D1_GAMMA_2_2, D2D1_LAYER_OPTIONS_NONE,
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
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW, ScreenToClient,
    SetWindowRgn, BLENDFUNCTION, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop, ICompositorInterop,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, ReleaseCapture, SetCapture, TrackMouseEvent, LASTINPUTINFO,
    TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_LBUTTON, VK_MENU, VK_RBUTTON, VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, SHAppBarMessage, ShellExecuteW, ABE_TOP, ABM_NEW,
    ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, HDROP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW, PostMessageW,
    RegisterClassExW, SetWindowLongPtrW, SetWindowPos, ShowWindow, UpdateLayeredWindow,
    UpdateLayeredWindowIndirect, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HTCLIENT, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, UPDATELAYEREDWINDOWINFO,
    WM_CAPTURECHANGED, WM_DROPFILES, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCHITTEST, WM_RBUTTONDOWN, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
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
const EXP_H: f32 = 186.0;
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

fn user_idle_secs() -> u32 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let ok = unsafe { GetLastInputInfo(&mut info).as_bool() };
    if !ok {
        return 0;
    }
    let now_tick = unsafe { windows::Win32::System::SystemInformation::GetTickCount() };
    now_tick.wrapping_sub(info.dwTime) / 1000
}

const CURSOR_IDLE_TIMEOUT: Duration = Duration::from_secs(5);
const CURSOR_TRACK_INTERVAL: Duration = Duration::from_millis(50);
const CURSOR_IDLE_POLL_INTERVAL: Duration = Duration::from_millis(250);
const CURSOR_GAZE_RANGE_X: f32 = 4.2;
const CURSOR_GAZE_RANGE_Y: f32 = 2.2;
const CURSOR_GAZE_FALLOFF_DIP: f32 = 180.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EyeCursorEvent {
    None,
    Started,
    Moved,
    Idle,
}

#[derive(Default)]
struct EyeCursorTracker {
    last_pos: Option<(i32, i32)>,
    moved_at: Option<Instant>,
    tracking: bool,
}

impl EyeCursorTracker {
    fn observe(&mut self, pos: (i32, i32), now: Instant) -> EyeCursorEvent {
        let previous = self.last_pos.replace(pos);
        match previous {
            None => EyeCursorEvent::None,
            Some(prev) if prev != pos => {
                let was_tracking = self.tracking;
                self.tracking = true;
                self.moved_at = Some(now);
                if was_tracking {
                    EyeCursorEvent::Moved
                } else {
                    EyeCursorEvent::Started
                }
            }
            Some(_) if self.tracking => {
                let stopped = self
                    .moved_at
                    .is_none_or(|at| now.saturating_duration_since(at) >= CURSOR_IDLE_TIMEOUT);
                if stopped {
                    self.tracking = false;
                    self.moved_at = None;
                    EyeCursorEvent::Idle
                } else {
                    EyeCursorEvent::None
                }
            }
            Some(_) => EyeCursorEvent::None,
        }
    }

    fn reset(&mut self) {
        self.last_pos = None;
        self.moved_at = None;
        self.tracking = false;
    }
}

fn next_idle_variety(idx: u8) -> u8 {
    (idx + 1) % 3
}

fn cursor_eye_gaze(center: (f32, f32), cursor: (f32, f32)) -> (f32, f32) {
    let dx = cursor.0 - center.0;
    let dy = cursor.1 - center.1;
    let dist = dx.hypot(dy);
    if !dist.is_finite() || dist < 0.5 {
        return (0.0, 0.0);
    }
    let strength = (dist / CURSOR_GAZE_FALLOFF_DIP).min(1.0);
    (
        dx / dist * CURSOR_GAZE_RANGE_X * strength,
        dy / dist * CURSOR_GAZE_RANGE_Y * strength,
    )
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

#[repr(C)]
struct DispatcherQueueOptions {
    dw_size: u32,
    thread_type: i32,
    apartment_type: i32,
}

type CreateDispatcherQueueControllerFn =
    unsafe extern "system" fn(DispatcherQueueOptions, *mut *mut c_void) -> HRESULT;

thread_local! {
    static DISPATCHER_QUEUE: RefCell<Option<usize>> = const { RefCell::new(None) };
}

fn ensure_dispatcher_queue() -> bool {
    DISPATCHER_QUEUE.with(|cell| {
        if cell.borrow().is_some() {
            return true;
        }
        unsafe {
            let Ok(hmod) = LoadLibraryW(windows::core::w!("CoreMessaging.dll")) else {
                return false;
            };
            let Some(proc_addr) =
                GetProcAddress(hmod, PCSTR(c"CreateDispatcherQueueController".as_ptr().cast()))
            else {
                return false;
            };
            let create_fn: CreateDispatcherQueueControllerFn =
                std::mem::transmute(proc_addr as usize);
            let opts = DispatcherQueueOptions {
                dw_size: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                thread_type: 2,    // DQTYPE_THREAD_CURRENT
                apartment_type: 0, // DQTAT_COM_NONE
            };
            let mut out: *mut c_void = std::ptr::null_mut();
            let hr = create_fn(opts, &mut out);
            if hr.is_ok() && !out.is_null() {
                *cell.borrow_mut() = Some(out as usize);
                return true;
            }
            // Queue may already exist on this thread (e.g., RPC_E_CHANGED_MODE / E_FAIL); Compositor::new() will verify.
            true
        }
    })
}

// ---------- Minimal COM helpers for WinRT Composition Effects & Clip Geometry ----------

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_C000_000000000046);
const IID_IINSPECTABLE: GUID = GUID::from_u128(0xAF86E2E0_B12D_4C6A_9C5A_D7AA65101E90);
const IID_IGRAPHICS_EFFECT_D2D1_INTEROP: GUID =
    GUID::from_u128(0x2FC57384_A068_44D7_A331_30982FCF7177);
const IID_IGEOMETRY_SOURCE_2D: GUID = GUID::from_u128(0xCAFF7902_670C_4181_A624_DA977203B845);
const IID_IGEOMETRY_SOURCE_2D_INTEROP: GUID =
    GUID::from_u128(0x0657AF73_53FD_47CF_84FF_C8492D2A80A3);
const CLSID_D2D1_GAUSSIAN_BLUR: GUID = GUID::from_u128(0x1FEB6D69_2FE6_4AC9_8C58_1D7F93E7A6A5);
const CLSID_D2D1_COLOR_MATRIX: GUID = GUID::from_u128(0x921F03D6_641C_47DF_852D_B4BB6153AE11);

#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IInspectableVtbl {
    base: IUnknownVtbl,
    get_iids: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut GUID) -> HRESULT,
    get_runtime_class_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_trust_level: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

#[repr(C)]
struct IGraphicsEffectVtbl {
    base: IInspectableVtbl,
    get_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    put_name: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IGraphicsEffectD2D1InteropVtbl {
    base: IUnknownVtbl,
    get_effect_id: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    get_named_property_mapping:
        unsafe extern "system" fn(*mut c_void, PCWSTR, *mut u32, *mut u32) -> HRESULT,
    get_property_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    get_property: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
    get_source: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
    get_source_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}

#[repr(C)]
struct IGeometrySource2DInteropVtbl {
    base: IUnknownVtbl,
    get_geometry: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    try_get_geometry_using_factory:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}

unsafe fn com_add_ref(ptr: *mut c_void) {
    if !ptr.is_null() {
        let vtbl = &**(ptr as *const *const IUnknownVtbl);
        (vtbl.add_ref)(ptr);
    }
}

unsafe fn com_release(ptr: *mut c_void) {
    if !ptr.is_null() {
        let vtbl = &**(ptr as *const *const IUnknownVtbl);
        (vtbl.release)(ptr);
    }
}

#[repr(C)]
struct D2dEffectNode {
    effect_vtbl: *const IGraphicsEffectVtbl,
    interop_vtbl: *const IGraphicsEffectD2D1InteropVtbl,
    refs: AtomicU32,
    clsid: GUID,
    props: Vec<*mut c_void>,
    sources: Vec<*mut c_void>,
}

impl Drop for D2dEffectNode {
    fn drop(&mut self) {
        unsafe {
            for &p in &self.props {
                com_release(p);
            }
            for &s in &self.sources {
                com_release(s);
            }
        }
    }
}

static D2D_EFFECT_VTBL: IGraphicsEffectVtbl = IGraphicsEffectVtbl {
    base: IInspectableVtbl {
        base: IUnknownVtbl {
            query_interface: d2d_effect_qi,
            add_ref: d2d_effect_add_ref,
            release: d2d_effect_release,
        },
        get_iids: insp_get_iids,
        get_runtime_class_name: insp_get_class_name,
        get_trust_level: insp_get_trust_level,
    },
    get_name: d2d_effect_get_name,
    put_name: d2d_effect_put_name,
};

static D2D_INTEROP_VTBL: IGraphicsEffectD2D1InteropVtbl = IGraphicsEffectD2D1InteropVtbl {
    base: IUnknownVtbl {
        query_interface: d2d_interop_qi,
        add_ref: d2d_interop_add_ref,
        release: d2d_interop_release,
    },
    get_effect_id: d2d_interop_get_effect_id,
    get_named_property_mapping: d2d_interop_get_named_property_mapping,
    get_property_count: d2d_interop_get_property_count,
    get_property: d2d_interop_get_property,
    get_source: d2d_interop_get_source,
    get_source_count: d2d_interop_get_source_count,
};

impl D2dEffectNode {
    unsafe fn create(clsid: GUID, props: Vec<*mut c_void>, borrowed_sources: &[*mut c_void]) -> *mut c_void {
        let mut sources = Vec::with_capacity(borrowed_sources.len());
        for &src in borrowed_sources {
            if !src.is_null() {
                com_add_ref(src);
                sources.push(src);
            }
        }
        Box::into_raw(Box::new(Self {
            effect_vtbl: &D2D_EFFECT_VTBL,
            interop_vtbl: &D2D_INTEROP_VTBL,
            refs: AtomicU32::new(1),
            clsid,
            props,
            sources,
        })) as *mut c_void
    }

    unsafe fn from_interop<'a>(this: *mut c_void) -> &'a D2dEffectNode {
        let base = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
        &*(base as *const D2dEffectNode)
    }
}

unsafe extern "system" fn insp_get_iids(_: *mut c_void, c: *mut u32, i: *mut *mut GUID) -> HRESULT {
    if !c.is_null() {
        *c = 0;
    }
    if !i.is_null() {
        *i = std::ptr::null_mut();
    }
    S_OK
}
unsafe extern "system" fn insp_get_class_name(_: *mut c_void, n: *mut *mut c_void) -> HRESULT {
    if !n.is_null() {
        *n = std::ptr::null_mut();
    }
    S_OK
}
unsafe extern "system" fn insp_get_trust_level(_: *mut c_void, t: *mut i32) -> HRESULT {
    if !t.is_null() {
        *t = 0;
    }
    S_OK
}
unsafe extern "system" fn d2d_effect_get_name(_: *mut c_void, n: *mut *mut c_void) -> HRESULT {
    if !n.is_null() {
        *n = std::ptr::null_mut();
    }
    S_OK
}
unsafe extern "system" fn d2d_effect_put_name(_: *mut c_void, _: *mut c_void) -> HRESULT {
    S_OK
}

unsafe extern "system" fn d2d_effect_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN
        || id == IID_IINSPECTABLE
        || id == IGraphicsEffect::IID
        || id == IGraphicsEffectSource::IID
    {
        d2d_effect_add_ref(this);
        *ppv = this;
        S_OK
    } else if id == IID_IGRAPHICS_EFFECT_D2D1_INTEROP {
        d2d_effect_add_ref(this);
        let node = this as *mut D2dEffectNode;
        *ppv = std::ptr::addr_of_mut!((*node).interop_vtbl).cast();
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}
unsafe extern "system" fn d2d_effect_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const D2dEffectNode)).refs.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "system" fn d2d_effect_release(this: *mut c_void) -> u32 {
    let prev = (&*(this as *const D2dEffectNode)).refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut D2dEffectNode));
    }
    prev - 1
}
unsafe extern "system" fn d2d_interop_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
    d2d_effect_qi(base.cast(), riid, ppv)
}
unsafe extern "system" fn d2d_interop_add_ref(this: *mut c_void) -> u32 {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
    d2d_effect_add_ref(base.cast())
}
unsafe extern "system" fn d2d_interop_release(this: *mut c_void) -> u32 {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
    d2d_effect_release(base.cast())
}
unsafe extern "system" fn d2d_interop_get_effect_id(this: *mut c_void, id: *mut GUID) -> HRESULT {
    if id.is_null() {
        return E_POINTER;
    }
    *id = D2dEffectNode::from_interop(this).clsid;
    S_OK
}
unsafe extern "system" fn d2d_interop_get_named_property_mapping(
    _: *mut c_void,
    _: PCWSTR,
    index: *mut u32,
    mapping: *mut u32,
) -> HRESULT {
    if !index.is_null() {
        *index = 0;
    }
    if !mapping.is_null() {
        *mapping = 0;
    }
    E_INVALIDARG
}
unsafe extern "system" fn d2d_interop_get_property_count(this: *mut c_void, c: *mut u32) -> HRESULT {
    if c.is_null() {
        return E_POINTER;
    }
    *c = D2dEffectNode::from_interop(this).props.len() as u32;
    S_OK
}
unsafe extern "system" fn d2d_interop_get_property(
    this: *mut c_void,
    index: u32,
    value: *mut *mut c_void,
) -> HRESULT {
    if value.is_null() {
        return E_POINTER;
    }
    let Some(&p) = D2dEffectNode::from_interop(this).props.get(index as usize) else {
        *value = std::ptr::null_mut();
        return E_INVALIDARG;
    };
    com_add_ref(p);
    *value = p;
    S_OK
}
unsafe extern "system" fn d2d_interop_get_source(
    this: *mut c_void,
    index: u32,
    source: *mut *mut c_void,
) -> HRESULT {
    if source.is_null() {
        return E_POINTER;
    }
    let Some(&s) = D2dEffectNode::from_interop(this).sources.get(index as usize) else {
        *source = std::ptr::null_mut();
        return E_INVALIDARG;
    };
    com_add_ref(s);
    *source = s;
    S_OK
}
unsafe extern "system" fn d2d_interop_get_source_count(this: *mut c_void, c: *mut u32) -> HRESULT {
    if c.is_null() {
        return E_POINTER;
    }
    *c = D2dEffectNode::from_interop(this).sources.len() as u32;
    S_OK
}

#[repr(C)]
struct D2dGeometrySource {
    src_vtbl: *const IInspectableVtbl,
    interop_vtbl: *const IGeometrySource2DInteropVtbl,
    refs: AtomicU32,
    geometry: ID2D1Geometry,
}

static GEOM_SRC_VTBL: IInspectableVtbl = IInspectableVtbl {
    base: IUnknownVtbl {
        query_interface: geom_src_qi,
        add_ref: geom_src_add_ref,
        release: geom_src_release,
    },
    get_iids: insp_get_iids,
    get_runtime_class_name: insp_get_class_name,
    get_trust_level: insp_get_trust_level,
};

static GEOM_INTEROP_VTBL: IGeometrySource2DInteropVtbl = IGeometrySource2DInteropVtbl {
    base: IUnknownVtbl {
        query_interface: geom_interop_qi,
        add_ref: geom_interop_add_ref,
        release: geom_interop_release,
    },
    get_geometry: geom_interop_get_geometry,
    try_get_geometry_using_factory: geom_interop_try_get_geometry,
};

impl D2dGeometrySource {
    unsafe fn create(geometry: ID2D1Geometry) -> IGeometrySource2D {
        let raw = Box::into_raw(Box::new(Self {
            src_vtbl: &GEOM_SRC_VTBL,
            interop_vtbl: &GEOM_INTEROP_VTBL,
            refs: AtomicU32::new(1),
            geometry,
        }));
        IGeometrySource2D::from_raw(raw.cast())
    }
}

unsafe extern "system" fn geom_src_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IINSPECTABLE || id == IID_IGEOMETRY_SOURCE_2D {
        geom_src_add_ref(this);
        *ppv = this;
        S_OK
    } else if id == IID_IGEOMETRY_SOURCE_2D_INTEROP {
        geom_src_add_ref(this);
        let obj = this as *mut D2dGeometrySource;
        *ppv = std::ptr::addr_of_mut!((*obj).interop_vtbl).cast();
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}
unsafe extern "system" fn geom_src_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const D2dGeometrySource)).refs.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "system" fn geom_src_release(this: *mut c_void) -> u32 {
    let prev = (&*(this as *const D2dGeometrySource)).refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut D2dGeometrySource));
    }
    prev - 1
}
unsafe extern "system" fn geom_interop_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dGeometrySource, interop_vtbl));
    geom_src_qi(base.cast(), riid, ppv)
}
unsafe extern "system" fn geom_interop_add_ref(this: *mut c_void) -> u32 {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dGeometrySource, interop_vtbl));
    geom_src_add_ref(base.cast())
}
unsafe extern "system" fn geom_interop_release(this: *mut c_void) -> u32 {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dGeometrySource, interop_vtbl));
    geom_src_release(base.cast())
}
unsafe extern "system" fn geom_interop_get_geometry(
    this: *mut c_void,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dGeometrySource, interop_vtbl));
    let obj = &*(base as *const D2dGeometrySource);
    *out = obj.geometry.clone().into_raw();
    S_OK
}
unsafe extern "system" fn geom_interop_try_get_geometry(
    this: *mut c_void,
    _factory: *mut c_void,
    out: *mut *mut c_void,
) -> HRESULT {
    geom_interop_get_geometry(this, out)
}

unsafe fn pv_f32(v: f32) -> Option<*mut c_void> {
    let insp = PropertyValue::CreateSingle(v).ok()?;
    let pv: IPropertyValue = insp.cast().ok()?;
    Some(pv.into_raw())
}
unsafe fn pv_u32(v: u32) -> Option<*mut c_void> {
    let insp = PropertyValue::CreateUInt32(v).ok()?;
    let pv: IPropertyValue = insp.cast().ok()?;
    Some(pv.into_raw())
}
unsafe fn pv_bool(v: bool) -> Option<*mut c_void> {
    let insp = PropertyValue::CreateBoolean(v).ok()?;
    let pv: IPropertyValue = insp.cast().ok()?;
    Some(pv.into_raw())
}
unsafe fn pv_f32_array(vals: &[f32]) -> Option<*mut c_void> {
    let insp = PropertyValue::CreateSingleArray(vals).ok()?;
    let pv: IPropertyValue = insp.cast().ok()?;
    Some(pv.into_raw())
}

// ---------- GPU Windows.UI.Composition runtime ----------

struct TopBarCompRuntime {
    shared_gpu: Arc<crate::gpu_shared::SharedD3dDevice>,
    _d2d_device: ID2D1Device,
    d2d_factory: ID2D1Factory1,
    compositor: Compositor,
    gfx_device: CompositionGraphicsDevice,
    _effect_factory: Option<CompositionEffectFactory>,
    backdrop_brush: CompositionBrush,
    generation: u64,
}

impl TopBarCompRuntime {
    fn new(generation: u64) -> Option<Self> {
        if !ensure_dispatcher_queue() {
            return None;
        }
        let shared_gpu = crate::gpu_shared::acquire_primary_hardware()?;
        unsafe {
            let dxgi_dev: IDXGIDevice = shared_gpu.device.cast().ok()?;
            // Multi-threaded D2D factory coordinates cleanly with the shared ID3D10Multithread device.
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None).ok()?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_dev).ok()?;
            let compositor = Compositor::new().ok()?;
            let comp_interop: ICompositorInterop = compositor.cast().ok()?;
            let gfx_device = comp_interop.CreateGraphicsDevice(&d2d_device).ok()?;
            let host_bd = compositor.CreateHostBackdropBrush().ok()?;
            let (effect_factory, backdrop_brush) =
                match build_host_blur_brush(&compositor, &host_bd, 24.0, 1.38) {
                    Some((fac, eb)) => (Some(fac), eb.cast::<CompositionBrush>().ok()?),
                    None => (None, host_bd.cast::<CompositionBrush>().ok()?),
                };
            let rt = Self {
                shared_gpu,
                _d2d_device: d2d_device,
                d2d_factory,
                compositor,
                gfx_device,
                _effect_factory: effect_factory,
                backdrop_brush,
                generation,
            };
            rt.trim();
            Some(rt)
        }
    }

    fn trim(&self) {
        // Never call ClearState() on the shared immediate context while video playback uses it.
        crate::gpu_shared::trim_device_only(&self.shared_gpu.device);
    }
}

unsafe fn build_host_blur_brush(
    compositor: &Compositor,
    host_bd: &impl Interface,
    sigma: f32,
    saturation: f32,
) -> Option<(CompositionEffectFactory, CompositionEffectBrush)> {
    let src_param = CompositionEffectSourceParameter::Create(&HSTRING::from("Backdrop")).ok()?;
    let src_iface: IGraphicsEffectSource = src_param.cast().ok()?;
    let src_ptr = src_iface.as_raw();

    let p_sigma = pv_f32(sigma)?;
    let p_opt = pv_u32(1)?; // BALANCED
    let p_border = pv_u32(1)?; // HARD
    let blur_node = D2dEffectNode::create(
        CLSID_D2D1_GAUSSIAN_BLUR,
        vec![p_sigma, p_opt, p_border],
        &[src_ptr],
    );

    let s = saturation.max(0.0);
    let inv = 1.0 - s;
    let matrix: [f32; 20] = [
        inv * 0.2126 + s, inv * 0.2126,     inv * 0.2126,     0.0,
        inv * 0.7152,     inv * 0.7152 + s, inv * 0.7152,     0.0,
        inv * 0.0722,     inv * 0.0722,     inv * 0.0722 + s, 0.0,
        0.0,              0.0,              0.0,              1.0,
        0.0,              0.0,              0.0,              0.0,
    ];
    let p_mat = pv_f32_array(&matrix);
    let p_am = pv_u32(1); // PREMULTIPLIED
    let p_clamp = pv_bool(false);
    let (Some(p_mat), Some(p_am), Some(p_clamp)) = (p_mat, p_am, p_clamp) else {
        if let Some(p) = p_mat { com_release(p); }
        if let Some(p) = p_am { com_release(p); }
        if let Some(p) = p_clamp { com_release(p); }
        com_release(blur_node);
        return None;
    };
    let sat_node = D2dEffectNode::create(
        CLSID_D2D1_COLOR_MATRIX,
        vec![p_mat, p_am, p_clamp],
        &[blur_node],
    );
    com_release(blur_node);

    let effect = IGraphicsEffect::from_raw(sat_node);
    let factory = compositor.CreateEffectFactory(&effect).ok()?;
    if let Ok(status) = factory.LoadStatus() {
        if !matches!(
            status,
            CompositionEffectFactoryLoadStatus::Success
                | CompositionEffectFactoryLoadStatus::Pending
        ) {
            return None;
        }
    }
    let brush = factory.CreateBrush().ok()?;
    let bd_brush: CompositionBrush = host_bd.cast().ok()?;
    brush
        .SetSourceParameter(&HSTRING::from("Backdrop"), &bd_brush)
        .ok()?;
    let _ = brush.cast::<ICompositionBrush>().ok()?;
    Some((factory, brush))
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

fn enable_host_backdrop_for_hwnd(hwnd: HWND) {
    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }
    #[repr(C)]
    struct WinCompAttribData {
        attrib: u32,
        data: *mut c_void,
        size: usize,
    }
    type SetWinCompAttribFn =
        unsafe extern "system" fn(HWND, *mut WinCompAttribData) -> windows::core::BOOL;

    unsafe {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let enable: i32 = 1;
        let dwm_res = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            (&enable as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        if dwm_res.is_err() {
            // Windows 10 fallback: opt into host backdrop via SetWindowCompositionAttribute.
            if let Ok(user32) = LoadLibraryW(windows::core::w!("user32.dll")) {
                if let Some(addr) = GetProcAddress(
                    user32,
                    PCSTR(c"SetWindowCompositionAttribute".as_ptr().cast()),
                ) {
                    let set_wca: SetWinCompAttribFn = std::mem::transmute(addr as usize);
                    let mut policy = AccentPolicy {
                        accent_state: 5, // ACCENT_ENABLE_HOSTBACKDROP
                        accent_flags: 0,
                        gradient_color: 0,
                        animation_id: 0,
                    };
                    let mut data = WinCompAttribData {
                        attrib: 19, // WCA_ACCENT_POLICY
                        data: (&mut policy as *mut AccentPolicy).cast(),
                        size: std::mem::size_of::<AccentPolicy>(),
                    };
                    let _ = set_wca(hwnd, &mut data);
                }
            }
        }
    }
}

impl CompBarVisuals {
    fn new(rt: &TopBarCompRuntime, hwnd: HWND, px_w: i32, px_h: i32) -> Option<Self> {
        unsafe {
            let desktop_interop: ICompositorDesktopInterop = rt.compositor.cast().ok()?;
            let target = desktop_interop.CreateDesktopWindowTarget(hwnd, true).ok()?;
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
            Self::Media => "",
            Self::Shelf => "Shelf",
            Self::Focus => "Focus",
            Self::Controls => "Controls",
            Self::System => "System",
        }
    }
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
    PinToggle,
    CycleGlow,
    PageSelect(NotchPage),
    PageDotsHover,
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
    animating: bool,
    island_rect: Frect,
    expanded_rect: Frect,
    canvas_w_dip: f32,
    sc: f32,
    ear: f32,
    scale: f32,
    px_w: i32,
    px_h: i32,
    bottom_anchored: bool,
) -> RECT {
    let (left_dip, top_dip, right_dip, bottom_dip) =
        if mode == "auto-reveal" && state == IslandState::Hidden && !animating {
            let sx0 = (canvas_w_dip - AUTO_REVEAL_STRIP_W_DIP) * 0.5 - 4.0;
            let (t, b) = if bottom_anchored {
                (CANVAS_H_DIP - AUTO_REVEAL_STRIP_H_DIP - 6.0, CANVAS_H_DIP)
            } else {
                (0.0, AUTO_REVEAL_STRIP_H_DIP + 6.0)
            };
            (sx0, t, sx0 + AUTO_REVEAL_STRIP_W_DIP + 8.0, b)
        } else {
            let cx = canvas_w_dip * 0.5;
            let pivot_y = if bottom_anchored { CANVAS_H_DIP } else { 0.0 };
            let (pad_x, pad_b, env_l, env_r, env_t, env_b) =
                if state == IslandState::Expanded || animating {
                    (
                        ear + 16.0,
                        26.0,
                        island_rect.x.min(expanded_rect.x),
                        (island_rect.x + island_rect.w).max(expanded_rect.x + expanded_rect.w),
                        island_rect.y.min(expanded_rect.y),
                        (island_rect.y + island_rect.h).max(expanded_rect.y + expanded_rect.h),
                    )
                } else {
                    (
                        ear + 10.0,
                        14.0,
                        island_rect.x,
                        island_rect.x + island_rect.w,
                        island_rect.y,
                        island_rect.y + island_rect.h,
                    )
                };
            let sx0 = cx + (env_l - pad_x - cx) * sc;
            let sx1 = cx + (env_r + pad_x - cx) * sc;
            let sy0 = if bottom_anchored {
                pivot_y + (env_t - pad_b - pivot_y) * sc
            } else {
                0.0
            };
            let sy1 = if bottom_anchored {
                CANVAS_H_DIP
            } else {
                (env_b + pad_b) * sc
            };
            (sx0, sy0, sx1, sy1)
        };
    let left = (left_dip * scale).floor().clamp(0.0, px_w as f32) as i32;
    let top = (top_dip * scale).floor().clamp(0.0, px_h as f32) as i32;
    let right = (right_dip * scale).ceil().clamp(0.0, px_w as f32) as i32;
    let bottom = (bottom_dip * scale).ceil().clamp(0.0, px_h as f32) as i32;
    RECT {
        left,
        top: top.min(px_h - 1),
        right: right.max(left + 1).min(px_w),
        bottom: bottom.max(top + 1).min(px_h),
    }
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
    width_dip: f32,
    canvas_w_dip: f32,
    win_left: i32,
    win_top: i32,
    shown: bool,
    hidden_for_fs: bool,
    appbar_registered: bool,
    last_appbar_h: i32,
    has_painted: bool,
    last_dirty_px: RECT,
    last_rgn_px: RECT,
    dib: Option<WidgetDib>,
    comp: Option<CompBarVisuals>,
}

#[derive(Clone, Copy, Debug)]
struct HitShape {
    is_full_mode: bool,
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
    MouseDown(isize, f32, f32),
    RightDown(isize, f32, f32),
    MouseUp(isize, f32, f32),
    MouseWheel(isize, i32, bool),
    FilesDropped(isize, Vec<String>),
    CaptureLost,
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

fn island_target_geom_for_mode(
    mode: &str,
    state: IslandState,
    full_h_dip: f32,
    minimal_idle: bool,
) -> (f32, f32, f32, f32) {
    let is_notch = mode == "notch";
    let h_base = full_h_dip.clamp(28.0, 44.0);
    let top_y = if is_notch { 0.0 } else { 8.0 };
    match state {
        IslandState::Hidden => (164.0, 8.0, 4.0, if is_notch { -10.0 } else { -14.0 }),
        IslandState::Idle => {
            if mode == "orb" {
                let d = if minimal_idle { 38.0 } else { 34.0 };
                let w = if minimal_idle { d } else { 78.0 };
                (w, d, d * 0.5, top_y)
            } else if mode == "split" {
                let w = if minimal_idle { 164.0 } else { 228.0 };
                let h = h_base.max(32.0);
                (w, h, h * 0.5, top_y)
            } else if minimal_idle {
                (136.0, 30.0, 15.0, top_y)
            } else {
                (
                    212.0,
                    h_base.max(32.0),
                    if is_notch { 15.0 } else { h_base.max(32.0) * 0.5 },
                    top_y,
                )
            }
        }
        IslandState::Timer => (248.0, h_base.max(34.0), if is_notch { 16.0 } else { 17.0 }, top_y),
        IslandState::Media => (312.0, h_base.max(36.0), if is_notch { 17.0 } else { 18.0 }, top_y),
        IslandState::Osd => (308.0, 40.0, 20.0, top_y),
        IslandState::Toast => (408.0, 54.0, 22.0, top_y),
        IslandState::Expanded => (EXP_W, EXP_H, if is_notch { 24.0 } else { 28.0 }, top_y),
    }
}

fn island_target_geom_for_pos(
    mode: &str,
    state: IslandState,
    full_h_dip: f32,
    minimal_idle: bool,
    bottom_anchored: bool,
) -> (f32, f32, f32, f32) {
    let (w, h, r, top_y) = island_target_geom_for_mode(mode, state, full_h_dip, minimal_idle);
    if !bottom_anchored {
        return (w, h, r, top_y);
    }
    let eff_r = if state == IslandState::Expanded {
        r
    } else {
        (h * 0.5).min(r.max(h * 0.5))
    };
    let y = if state == IslandState::Hidden {
        CANVAS_H_DIP + 6.0
    } else {
        CANVAS_H_DIP - 8.0 - h
    };
    (w, h, eff_r, y)
}

fn island_target_geom(
    state: IslandState,
    full_h_dip: f32,
    is_notch: bool,
    minimal_idle: bool,
    _scale_pct: u16,
) -> (f32, f32, f32, f32) {
    island_target_geom_for_mode(
        if is_notch { "notch" } else { "island" },
        state,
        full_h_dip,
        minimal_idle,
    )
}

fn point_hits_island_shape(x_dip: f32, y_dip: f32, shape: HitShape) -> bool {
    if shape.is_full_mode {
        return true;
    }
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

fn appbar_register(bar: &mut BarMonitor, height_px: i32) {
    if bar.bar_hwnd.0.is_null() {
        return;
    }
    let mut abd = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: bar.bar_hwnd,
        uCallbackMessage: 0,
        uEdge: ABE_TOP,
        rc: RECT {
            left: bar.mon_left,
            top: bar.mon_top,
            right: bar.mon_right,
            bottom: bar.mon_top + height_px.max(1),
        },
        lParam: LPARAM(0),
    };
    unsafe {
        if !bar.appbar_registered {
            if SHAppBarMessage(ABM_NEW, &mut abd) != 0 {
                bar.appbar_registered = true;
            } else {
                return;
            }
        }
        let _ = SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        abd.rc.left = bar.mon_left;
        abd.rc.right = bar.mon_right;
        abd.rc.top = abd.rc.top.max(bar.mon_top);
        abd.rc.bottom = abd.rc.top + height_px.max(1);
        let _ = SHAppBarMessage(ABM_SETPOS, &mut abd);
        bar.last_appbar_h = height_px;
    }
}

fn appbar_unregister(bar: &mut BarMonitor) {
    if !bar.appbar_registered || bar.bar_hwnd.0.is_null() {
        bar.appbar_registered = false;
        bar.last_appbar_h = 0;
        return;
    }
    let mut abd = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: bar.bar_hwnd,
        ..Default::default()
    };
    unsafe {
        let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
    }
    bar.appbar_registered = false;
    bar.last_appbar_h = 0;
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

pub struct TopBarController {
    settings: TopBarSettings,
    bars: Vec<BarMonitor>,
    comp_rt: Option<TopBarCompRuntime>,
    comp_gen_seq: u64,
    class_registered: bool,
    wallpaper_playing: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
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
    eye_cursor: EyeCursorTracker,
    last_cursor_poll: Option<Instant>,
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
            eye_cursor: EyeCursorTracker::default(),
            last_cursor_poll: None,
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
        self.settings.mode != "full"
            && !self.bars.is_empty()
            && self.bars.iter().all(|b| b.comp.is_some())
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

    pub fn set_notify_target(&self, hwnd: HWND, msg: u32) {
        TOP_BAR_INPUT.with(|cell| {
            let mut s = cell.borrow_mut();
            s.notify_hwnd = hwnd.0 as isize;
            s.notify_msg = msg;
        });
        self.vol_watcher.set_wake_target(hwnd, msg);
        self.brightness.set_wake_target(hwnd, msg);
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
            if self.settings.enabled && (self.settings.mode == "full" || self.expanded) {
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
            if self.settings.mode != "full" && !self.expanded && self.dragging.is_none() {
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

    pub fn set_telemetry(&mut self, sample: &TelemetrySample) {
        let changed = (sample.cpu_pct - self.telemetry.cpu_pct).abs() >= 1.0
            || (sample.ram_pct - self.telemetry.ram_pct).abs() >= 1.0
            || (sample.gpu_pct - self.telemetry.gpu_pct).abs() >= 1.0
            || (sample.net_down_bps - self.telemetry.net_down_bps).abs() >= 1024.0;
        self.telemetry = sample.clone();
        if self
            .last_telemetry_push
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(900))
        {
            self.last_telemetry_push = Some(Instant::now());
            if self.cpu_history.len() >= 16 {
                self.cpu_history.pop_front();
            }
            self.cpu_history.push_back(sample.cpu_pct.clamp(0.0, 100.0));
        }
        if changed && self.settings.enabled && self.expanded && self.page == NotchPage::System {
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
        if !self.settings.enabled || self.hidden_for_fs || self.settings.mode == "full" {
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
        if self.settings.mode == "full" || self.bars.is_empty() {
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
        let old_wants_bd = self.settings.mode != "full"
            && matches!(self.settings.surface.as_str(), "glass" | "adaptive" | "clear");
        let new_wants_bd = settings.mode != "full"
            && matches!(settings.surface.as_str(), "glass" | "adaptive" | "clear");
        let mode_full_changed = (self.settings.mode == "full") != (settings.mode == "full");
        let need_rebuild = !was_enabled
            || self.bars.is_empty()
            || mode_full_changed
            || old_wants_bd != new_wants_bd
            || self.settings.all_monitors != settings.all_monitors;
        self.settings = settings.clone();
        if !settings.enabled {
            self.restore();
            return;
        }
        self.active_position = self.effective_pos_spec().to_string();
        self.bottom_anchored =
            self.settings.mode != "full" && is_bottom_position(&self.active_position, self.settings.custom_y_pct);
        self.load_persistent_state();
        self.media_worker
            .set_enabled_for(WorkerConsumer::TopBar, settings.show_media && !self.effectively_hidden());
        if !settings.show_shelf && self.page == NotchPage::Shelf {
            self.page = NotchPage::Controls;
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

    pub fn restore(&mut self) {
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
        self.eye_cursor.reset();
        self.last_cursor_poll = None;
        self.gaze_x = 0.0;
        self.gaze_y = 0.0;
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
        if self.expanded || self.pinned || self.dragging.is_some() {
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

    pub fn is_animating(&self) -> bool {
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
            || self.squiggle_amp.is_moving()
    }

    fn compute_mood(&self, now: Instant) -> MascotMood {
        if let Some((tm, until)) = self.transient_mood {
            if now < until {
                return tm;
            }
        }
        // Moving the cursor must keep the open eyes so they can follow it,
        // ahead of idle, battery, and CPU moods that draw different eyes.
        if self.eye_cursor.tracking && !self.pointer_inside && !self.expanded {
            return MascotMood::Calm;
        }
        if self.cached_idle_secs >= 45 && !self.pointer_inside && !self.expanded {
            return MascotMood::Sleepy;
        }
        if self.telemetry.cpu_pct >= 75.0 || (self.telemetry.gpu_available && self.telemetry.gpu_pct >= 75.0) {
            return MascotMood::Straining;
        }
        if self.pointer_inside || self.expanded {
            return MascotMood::Happy;
        }
        if self.timer_end.is_some() {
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
            1 if !self.eye_cursor.tracking => MascotMood::Curious,
            2 if !self.eye_cursor.tracking => MascotMood::Wink,
            _ => MascotMood::Calm,
        }
    }

    fn wants_cursor_eyes(&self) -> bool {
        self.settings.enabled
            && !self.bars.is_empty()
            && self.settings.mode != "full"
            && matches!(self.settings.mascot.as_str(), "eyes" | "cat")
            && !self.effectively_hidden()
            && self.last_island_state == IslandState::Idle
            && self.spring_expand.val < 0.05
            && !self.expanded
            && !self.pinned
            && self.dragging.is_none()
    }

    fn cursor_poll_interval(&self) -> Duration {
        if self.eye_cursor.tracking {
            CURSOR_TRACK_INTERVAL
        } else {
            CURSOR_IDLE_POLL_INTERVAL
        }
    }

    fn eye_island_center_screen(&self, cursor: (i32, i32)) -> Option<(f32, f32)> {
        let bar = self
            .bars
            .iter()
            .find(|b| {
                cursor.0 >= b.mon_left
                    && cursor.0 < b.mon_right
                    && cursor.1 >= b.mon_top
                    && cursor.1 < b.mon_bottom
            })
            .or_else(|| {
                self.bars.iter().min_by_key(|b| {
                    let cx = (i64::from(b.mon_left) + i64::from(b.mon_right)) / 2;
                    let cy = (i64::from(b.mon_top) + i64::from(b.mon_bottom)) / 2;
                    let dx = i64::from(cursor.0) - cx;
                    let dy = i64::from(cursor.1) - cy;
                    dx * dx + dy * dy
                })
            })?;
        let scale = bar.dpi as f32 / 96.0;
        let scale_pct = f32::from(normalize_top_bar_scale(self.settings.scale_pct)) / 100.0;
        let win_w = bar.canvas_w_dip * scale;
        let center_x = bar.win_left as f32 + win_w * 0.5;
        let center_y = bar.win_top as f32
            + (self.spring_y.val + self.spring_h.val * 0.5) * scale_pct * scale;
        Some((center_x, center_y))
    }

    fn poll_eye_cursor(&mut self, now: Instant) {
        self.last_cursor_poll = Some(now);
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return;
        }
        let pos = (pt.x, pt.y);
        let event = self.eye_cursor.observe(pos, now);
        match event {
            EyeCursorEvent::Started | EyeCursorEvent::Moved => {
                if self.idle_variety_idx != 0 {
                    self.idle_variety_idx = 0;
                    self.dirty = true;
                }
                // Keep the random idle loop paused while the cursor is moving.
                self.mood_cycle_next_at = now + Duration::from_secs(9);
            }
            EyeCursorEvent::Idle => {
                self.idle_variety_idx = 0;
                // Resume random idle glances as soon as the 5-second stillness ends.
                self.mood_cycle_next_at = now;
                if self.gaze_x != 0.0 || self.gaze_y != 0.0 {
                    self.gaze_x = 0.0;
                    self.gaze_y = 0.0;
                    self.dirty = true;
                }
            }
            EyeCursorEvent::None => {}
        }
        if self.eye_cursor.tracking {
            if let Some(center) = self.eye_island_center_screen(pos) {
                let (gx, gy) = cursor_eye_gaze(center, (pos.0 as f32, pos.1 as f32));
                if ((gx - self.gaze_x).abs() > 0.05 || (gy - self.gaze_y).abs() > 0.05)
                    && self
                        .last_gaze_redraw
                        .is_none_or(|t| now.saturating_duration_since(t) >= CURSOR_TRACK_INTERVAL)
                {
                    self.gaze_x = gx;
                    self.gaze_y = gy;
                    self.last_gaze_redraw = Some(now);
                    self.dirty = true;
                }
            }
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
        let (tw, th, tr, ty) = island_target_geom_for_pos(
            &self.settings.mode,
            state,
            f32::from(self.settings.height_px),
            self.settings.minimal_notch,
            self.bottom_anchored,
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
        if self.effectively_hidden() || self.settings.mode == "full" {
            return None;
        }
        if self.settings.show_media && self.media_info.playing {
            let comp = self.all_comp_mode();
            if self.spring_expand.val > 0.5 && self.page == NotchPage::Media {
                return Some(Duration::from_millis(if comp { 16 } else { 20 }));
            }
            if (self.last_island_state == IslandState::Media
                || (self.last_island_state == IslandState::Idle && self.settings.mode == "split"))
                && self.spring_expand.val <= 0.1
            {
                return Some(Duration::from_millis(if comp { 33 } else { 40 }));
            }
        }
        if self.current_mood == MascotMood::Love
            && self.spring_expand.val <= 0.08
            && matches!(self.settings.mascot.as_str(), "eyes" | "cat")
        {
            return Some(Duration::from_millis(180));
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
        if !self.settings.show_media && self.page == NotchPage::Media {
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
                || (self.settings.mode != "full"
                    && ((self.expanded && self.page == NotchPage::Media)
                        || self.spring_expand.val > 0.05))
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
        if self.is_animating() {
            let step_ms = if self.all_comp_mode() { 12 } else { 16 };
            take(self.last_anim_step.map_or(now, |t| t + Duration::from_millis(step_ms)));
        }
        if let Some(iv) = self.wave_interval() {
            take(self.last_wave_step.map_or(now, |t| t + iv));
        }
        if !self.hidden_for_fs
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
            if !self.eye_cursor.tracking {
                take(self.mood_cycle_next_at.max(now));
            }
        }
        if self.wants_cursor_eyes() {
            let interval = self.cursor_poll_interval();
            take(
                self.last_cursor_poll
                    .map_or(now, |t| t + interval)
                    .max(now),
            );
        }
        if let Some((_, until)) = self.transient_mood {
            take(until);
        }
        if !self.hidden_for_fs && self.settings.mode != "full" {
            take(self.last_idle_check.map_or(now, |t| t + Duration::from_secs(5)));
        }
        if let Some(hd) = self.hover_expand_at {
            take(hd);
        }
        if self.pointer_inside
            && !self.expanded
            && !self.collapsed_by_click
            && matches!(
                self.settings.trigger_mode.as_str(),
                "ctrl-hover" | "alt-hover" | "shift-hover"
            )
        {
            take(now + Duration::from_millis(75));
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
            if self.settings.show_volume {
                take(
                    self.last_sys_poll
                        .map_or(now, |t| t + Duration::from_millis(3500)),
                );
            }
            if self.settings.show_media {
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

        let now = Instant::now();
        if self.wants_cursor_eyes() {
            let interval = self.cursor_poll_interval();
            if self
                .last_cursor_poll
                .is_none_or(|t| now.saturating_duration_since(t) >= interval)
            {
                self.poll_eye_cursor(now);
            }
        } else if self.eye_cursor.tracking
            || self.eye_cursor.last_pos.is_some()
            || self.last_cursor_poll.is_some()
            || self.gaze_x != 0.0
            || self.gaze_y != 0.0
        {
            self.eye_cursor.reset();
            self.last_cursor_poll = None;
            self.gaze_x = 0.0;
            self.gaze_y = 0.0;
            self.last_gaze_redraw = None;
        }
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
            let idle_s = user_idle_secs();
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
        if now >= self.mood_cycle_next_at {
            if self.eye_cursor.tracking {
                self.idle_variety_idx = 0;
                self.mood_cycle_next_at = now + Duration::from_secs(9);
            } else if matches!(self.settings.mascot.as_str(), "eyes" | "cat")
                && self.spring_expand.val < 0.05
                && self.last_island_state == IslandState::Idle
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
                self.mood_cycle_next_at = now + Duration::from_secs(9);
            }
        }
        let next_mood = self.compute_mood(now);
        if next_mood != self.current_mood {
            self.current_mood = next_mood;
            self.dirty = true;
        }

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
            && self.settings.mode != "full"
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
                    && self.settings.mode != "full"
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
                } else {
                    self.leave_deadline = None;
                    self.hover_expand_at = None;
                    self.pointer_inside = false;
                    self.collapsed_by_click = false;
                    self.dots_expanded = false;
                    self.vol_slider_open = false;
                    self.hover_zone = HitZone::None;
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
                    if self.settings.mode == "full" || self.expanded {
                        self.dirty = true;
                    }
                } else if vp != self.volume_pct || vm != self.volume_muted {
                    self.volume_pct = vp;
                    self.volume_muted = vm;
                    if !matches!(self.dragging, Some((_, DragTarget::Volume(_, _)))) {
                        self.vol_fill_p.set_target(f32::from(vp));
                    }
                    if self.settings.mode != "full" && !self.expanded && self.dragging.is_none() {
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

        if self.settings.mode != "full" {
            let desired = self.desired_island_state();
            if desired != self.last_island_state {
                self.sync_island_targets(false);
            }
            let media_wave_hi_res = self.settings.show_media
                && self.media_info.playing
                && self.spring_expand.val > 0.5
                && self.page == NotchPage::Media;
            if self.is_animating() && !self.effectively_hidden() {
                self.set_hi_res_timer(self.all_comp_mode());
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
        let state_label = if self.settings.mode == "full" {
            "full"
        } else {
            match self.last_island_state {
                IslandState::Hidden => "hidden",
                IslandState::Idle => "idle",
                IslandState::Media => "media",
                IslandState::Timer => "timer",
                IslandState::Osd => "osd",
                IslandState::Toast => "toast",
                IslandState::Expanded => "expanded",
            }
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
                        if shape.is_full_mode {
                            if lx >= 0.0
                                && lx <= bar.width_dip
                                && ly >= 0.0
                                && ly <= f32::from(self.settings.height_px)
                            {
                                return true;
                            }
                        } else if !shape.auto_reveal_hidden {
                            let (bx, by) = scale_to_base_dip_anchored(
                                lx,
                                ly,
                                shape.canvas_w_dip,
                                shape.scale_factor,
                                shape.bottom_anchored,
                            );
                            let pad = 8.0 + shape.extra_ear_dip * 0.35;
                            let r = shape.rect_dip;
                            let min_y = if shape.bottom_anchored {
                                (r.y - pad).max(0.0)
                            } else {
                                0.0
                            };
                            let max_y = if shape.bottom_anchored {
                                CANVAS_H_DIP
                            } else {
                                r.y + r.h + pad
                            };
                            if bx >= r.x - pad
                                && bx <= r.x + r.w + pad
                                && by >= min_y
                                && by <= max_y
                            {
                                return true;
                            }
                            if self.expanded && shape.expanded_rect_dip.w > 1.0 {
                                let e = shape.expanded_rect_dip;
                                let emin_y = if shape.bottom_anchored {
                                    (e.y - 8.0).max(0.0)
                                } else {
                                    0.0
                                };
                                let emax_y = if shape.bottom_anchored {
                                    CANVAS_H_DIP
                                } else {
                                    e.y + e.h + 8.0
                                };
                                if bx >= e.x - 8.0
                                    && bx <= e.x + e.w + 8.0
                                    && by >= emin_y
                                    && by <= emax_y
                                {
                                    return true;
                                }
                            }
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
        let is_full = self.settings.mode == "full";
        for ev in events {
            match ev {
                BarEvent::MouseMove(mon, raw_px, raw_py) => {
                    let canvas_w = self
                        .bars
                        .iter()
                        .find(|b| b.monitor == mon)
                        .map_or(CANVAS_W_DIP, |b| b.canvas_w_dip);
                    let (px, py) = if is_full {
                        (raw_px, raw_py)
                    } else {
                        scale_to_base_dip_anchored(raw_px, raw_py, canvas_w, sc, self.bottom_anchored)
                    };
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
                                        self.brightness.set_pct(pct);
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
                                            let ph = (CANVAS_H_DIP * scale).round() as i32;
                                            let nx = (start_win_left + dx).clamp(bar.mon_left - pw / 2, bar.mon_right - pw / 2);
                                            let ny = (start_win_top + dy).clamp(bar.mon_top, (bar.work_bottom - ph).max(bar.mon_top));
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
                    if self.settings.mode != "full"
                        && !self.expanded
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
                        let mid_x = rx + EXP_W * 0.5;
                        let dots_y = ry + EXP_H - 14.0;
                        let in_dots_corridor = px >= mid_x - 110.0
                            && px <= mid_x + 110.0
                            && py >= dots_y - 11.0
                            && py <= dots_y + 14.0;
                        let in_dots = matches!(zone, HitZone::PageDotsHover | HitZone::PageSelect(_))
                            || (self.dots_expanded && in_dots_corridor);
                        if self.dots_expanded != in_dots {
                            self.dots_expanded = in_dots;
                            self.dots_p.set_target(if in_dots { 1.0 } else { 0.0 });
                            if self.last_anim_step.is_none() {
                                self.last_anim_step = Some(now);
                            }
                            self.dirty = true;
                        }
                        let bx = rx + 22.0;
                        let bw = EXP_W - 44.0;
                        let ty = ry + 36.0 + 108.0;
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
                    let (px, py) = if is_full {
                        (raw_px, raw_py)
                    } else {
                        scale_to_base_dip_anchored(raw_px, raw_py, canvas_w, sc, self.bottom_anchored)
                    };
                    if let HitZone::ShelfOpen(idx) = self.hit_test(mon, px, py) {
                        if let Some(it) = self.shelf_items.get(idx) {
                            reveal_in_explorer(&it.path);
                        }
                    }
                }
                BarEvent::MouseDown(mon, raw_px, raw_py) => {
                    let canvas_w = self
                        .bars
                        .iter()
                        .find(|b| b.monitor == mon)
                        .map_or(CANVAS_W_DIP, |b| b.canvas_w_dip);
                    let (px, py) = if is_full {
                        (raw_px, raw_py)
                    } else {
                        scale_to_base_dip_anchored(raw_px, raw_py, canvas_w, sc, self.bottom_anchored)
                    };
                    self.hovered_monitor = Some(mon);
                    self.pointer_inside = true;
                    self.leave_deadline = None;
                    self.hover_expand_at = None;
                    let alt_held = unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) < 0 };
                    if alt_held && !is_full && !self.expanded {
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
                                self.collapsed_by_click = false;
                                self.open_expanded(now);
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
                        HitZone::PageDotsHover => {
                            self.dots_expanded = !self.dots_expanded;
                            self.dots_p.set_target(if self.dots_expanded { 1.0 } else { 0.0 });
                            if self.last_anim_step.is_none() {
                                self.last_anim_step = Some(now);
                            }
                            self.dirty = true;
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
                                if !self.expanded && self.settings.mode != "full" {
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
                            self.brightness.set_pct(pct);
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
                            if self.settings.mode != "full" && !self.expanded {
                                self.open_expanded(now);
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
                    let (px, _) = if is_full {
                        (raw_px, 0.0)
                    } else {
                        scale_to_base_dip_anchored(raw_px, 0.0, canvas_w, sc, self.bottom_anchored)
                    };
                    if let Some((dmon, drag)) = self.dragging.take() {
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        match drag {
                            DragTarget::Seek(x0, x1) => {
                                let ratio = ((px - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
                                self.media_info
                                    .set_seek_ratio(ratio, self.media_info.playing.then_some(now));
                                self.media_seek_hold_until = Some(now + Duration::from_millis(900));
                                self.media_worker.send_action(MediaAction::Seek(ratio));
                            }
                            DragTarget::Reposition { moved: true, .. } => {
                                if let Some(bar) = self.bars.iter().find(|b| b.monitor == dmon) {
                                    let scale = bar.dpi as f32 / 96.0;
                                    let pw = (bar.canvas_w_dip * scale).round() as i32;
                                    let half_exp_px = (EXP_W * 0.5 * sc * scale).round() as i32;
                                    let margin_px = (12.0 * scale).round() as i32;
                                    let mid_cx = bar.mon_left + (bar.mon_right - bar.mon_left) / 2;
                                    let min_cx = (bar.mon_left + half_exp_px + margin_px).min(mid_cx);
                                    let max_cx = (bar.mon_right - half_exp_px - margin_px).max(mid_cx);
                                    let cx = bar.win_left + pw / 2;
                                    let x_pct = if max_cx > min_cx {
                                        (((cx - min_cx) as f32 / (max_cx - min_cx) as f32) * 100.0)
                                            .round()
                                            .clamp(0.0, 100.0) as u8
                                    } else {
                                        50
                                    };
                                    let pill_min_y = bar.mon_top + (8.0 * scale).round() as i32;
                                    let pill_max_y = (bar.work_bottom - (42.0 * scale).round() as i32)
                                        .max(pill_min_y);
                                    let pill_y = bar.win_top + (self.spring_y.val * sc * scale).round() as i32;
                                    let y_pct = if pill_max_y > pill_min_y {
                                        (((pill_y - pill_min_y) as f32
                                            / (pill_max_y - pill_min_y) as f32)
                                            * 100.0)
                                            .round()
                                            .clamp(0.0, 100.0) as u8
                                    } else {
                                        0
                                    };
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
                }
                BarEvent::MouseWheel(_mon, delta, shift) => {
                    let step_sign = if delta > 0 { 1i32 } else { -1i32 };
                    if shift {
                        let next = (i32::from(self.brightness_pct) + step_sign * 5)
                            .clamp(0, 100) as u8;
                        self.brightness_pct = next;
                        self.brightness_initialized = true;
                        self.brightness_fill_p.set_target(f32::from(next));
                        self.last_local_brightness_set = Some(now);
                        self.brightness.set_pct(next);
                        if self.settings.mode != "full" && !self.expanded {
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
                        if self.settings.mode != "full" && !self.expanded {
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
                    if self.dragging.take().is_some() {
                        self.dirty = true;
                    }
                }
            }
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
            appbar_unregister(&mut bar);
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
        let is_full = self.settings.mode == "full";
        let wants_backdrop = !is_full
            && matches!(self.settings.surface.as_str(), "glass" | "adaptive" | "clear");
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
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE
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
            let mon_w_dip = (rect.right - rect.left).max(1) as f32 / scale;
            let (canvas_w_dip, canvas_h_dip, win_left, win_top, bot_anch) = if is_full {
                (mon_w_dip, f32::from(self.settings.height_px), rect.left, rect.top, false)
            } else {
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
                (CANVAS_W_DIP, CANVAS_H_DIP, wl, wt, bot)
            };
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
                width_dip: mon_w_dip,
                canvas_w_dip,
                win_left,
                win_top,
                shown: false,
                hidden_for_fs: false,
                appbar_registered: false,
                last_appbar_h: 0,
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
            if is_full {
                appbar_register(&mut bm, px_h);
            }
            self.bars.push(bm);
        }
        self.active_position = pos_spec;
        self.bottom_anchored = !is_full && any_bot;
    }

    fn render_all(&mut self) {
        self.dirty = false;
        let is_full = self.settings.mode == "full";
        let all_comp = !is_full && !self.bars.is_empty() && self.bars.iter().all(|b| b.comp.is_some());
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
        let clock_text = format!("{hour:02}:{minute:02}");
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
        let light_mode = self.settings.surface == "adaptive" && self.wallpaper_is_light;
        let blinking = self.blink_until.is_some();
        let sc = f32::from(normalize_top_bar_scale(self.settings.scale_pct)) / 100.0;
        let rect_x = (CANVAS_W_DIP - self.spring_w.val) * 0.5;
        let island_rect = Frect::new(rect_x, self.spring_y.val, self.spring_w.val, self.spring_h.val);
        let ear = if is_notch { CONCAVE_EAR_DIP } else { 0.0 };
        if let Some((ref factory, _, _, _)) = sw_bundle {
            if !is_full && (is_notch || (is_split && split_gap > 0.8)) {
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
        let cached_fill_geo = if !is_full && (is_notch || (is_split && split_gap > 0.8)) && sw_bundle.is_some() {
            self.cached_notch_fill.as_ref().map(|(_, g)| g)
        } else {
            None
        };
        let cached_rim_geo = if !is_full && is_notch && sw_bundle.is_some() {
            self.cached_notch_rim.as_ref().map(|(_, g)| g)
        } else {
            None
        };
        let round_stroke = self.cached_round_stroke.as_ref();
        let auto_hidden = !is_full
            && (self.effectively_hidden()
                || (self.settings.mode == "auto-reveal" && self.spring_alpha.val < 0.08));
        let wants_backdrop = matches!(self.settings.surface.as_str(), "glass" | "adaptive" | "clear");

        let mut new_hits: Vec<(isize, Frect, HitZone)> = Vec::new();
        let mut new_shapes: Vec<(isize, HitShape)> = Vec::new();
        let mut device_lost_luid: Option<u64> = None;
        let comp_factory = comp_fac_opt;
        let (exp_w, exp_h, _, exp_y) = island_target_geom_for_pos(
            &self.settings.mode,
            IslandState::Expanded,
            f32::from(self.settings.height_px),
            self.settings.minimal_notch,
            self.bottom_anchored,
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
                let px_h = if is_full {
                    (f32::from(self.settings.height_px) * scale).round().max(1.0) as i32
                } else {
                    (CANVAS_H_DIP * scale).round().max(1.0) as i32
                };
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
            let mut cur_dirty_px = if is_full || !bar.has_painted || !is_anim {
                full_px
            } else {
                let cx = CANVAS_W_DIP * 0.5;
                let pivot_y = if self.bottom_anchored { CANVAS_H_DIP } else { 0.0 };
                let pad_x = ear + 56.0;
                let pad_b = 56.0;
                let sx0 = cx + (island_rect.x - pad_x - cx) * sc;
                let sx1 = cx + (island_rect.x + island_rect.w + pad_x - cx) * sc;
                let sy0 = if self.bottom_anchored {
                    pivot_y + (island_rect.y - pad_b - pivot_y) * sc
                } else {
                    0.0
                };
                let sy1 = if self.bottom_anchored {
                    CANVAS_H_DIP
                } else {
                    (island_rect.y + island_rect.h + pad_b) * sc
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
            };
            if !is_full && self.settings.mode == "auto-reveal" {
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

            let bar_hits = if is_full {
                let Some((ref factory, ref sw_rt, ref sw_brush, _gen)) = sw_bundle else { continue };
                let Some(ref dib) = bar.dib else { continue };
                let hits = paint_full_bar(
                    factory,
                    &dwrite,
                    sw_rt,
                    sw_brush,
                    &mut self.fmt_cache,
                    dib.dc,
                    dib.width,
                    dib.height,
                    scale,
                    bar.width_dip,
                    f32::from(self.settings.height_px),
                    &self.settings,
                    &live_media,
                    timer_rem,
                    self.brightness_pct,
                    self.volume_pct,
                    self.volume_muted,
                    self.battery_pct,
                    &clock_text,
                    self.wallpaper_playing,
                    glow_rgb,
                    light_mode,
                    self.hover_zone,
                );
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
                bar.has_painted = true;
                hits
            } else if let Some(ref mut comp) = bar.comp {
                // Clamp the WS_EX_NOREDIRECTIONBITMAP HWND window region so clicks outside the
                // notch/island pass through cross-process (HTTRANSPARENT only covers same-thread).
                let rgn_px = compute_comp_rgn_px(
                    &self.settings.mode,
                    self.last_island_state,
                    is_anim,
                    island_rect,
                    exp_rect,
                    bar.canvas_w_dip,
                    sc,
                    ear,
                    scale,
                    px_w,
                    px_h,
                    self.bottom_anchored,
                );
                if rgn_px != bar.last_rgn_px {
                    unsafe {
                        let hrgn = CreateRectRgn(rgn_px.left, rgn_px.top, rgn_px.right, rgn_px.bottom);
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
                        if is_notch {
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
                                let base_geo: Option<ID2D1Geometry> = if is_notch {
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
                                        let src = D2dGeometrySource::create(tgeo.into());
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
                // Draw Layer 1 directly on GPU via ID2D1DeviceContext.
                let mut offset = POINT::default();
                let update_rect = if bar.has_painted { union_px } else { full_px };
                let dc_res: windows::core::Result<ID2D1DeviceContext> = unsafe {
                    comp.surface_interop
                        .BeginDraw(Some(&update_rect), &mut offset)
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
                    let off_x = (offset.x - update_rect.left) as f32;
                    let off_y = (offset.y - update_rect.top) as f32;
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
                    let clip_local = if bar.has_painted {
                        Some(RECT {
                            left: offset.x,
                            top: offset.y,
                            right: offset.x + (update_rect.right - update_rect.left),
                            bottom: offset.y + (update_rect.bottom - update_rect.top),
                        })
                    } else {
                        None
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
                        clip_local,
                        None,
                        None,
                        None,
                        false,
                    );
                    let end_res = unsafe { comp.surface_interop.EndDraw() };
                    if end_res.is_err() {
                        if let Some(ref rt) = self.comp_rt {
                            if !rt.shared_gpu.is_alive() {
                                device_lost_luid = Some(rt.shared_gpu.adapter_luid);
                            }
                        }
                    }
                    bar.has_painted = true;
                    bar.last_dirty_px = cur_dirty_px;
                    hits
                } else {
                    if let Some(ref rt) = self.comp_rt {
                        if !rt.shared_gpu.is_alive() {
                            device_lost_luid = Some(rt.shared_gpu.adapter_luid);
                        }
                    }
                    Vec::new()
                }
            } else {
                let Some((ref factory, ref sw_rt, ref sw_brush, gen)) = sw_bundle else { continue };
                let Some(ref dib) = bar.dib else { continue };
                let bind_rect = RECT { left: 0, top: 0, right: dib.width, bottom: dib.height };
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
                let clip_arg = if bar.has_painted { Some(union_px) } else { None };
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
                    (0.0, 0.0),
                    &ctx,
                    clip_arg,
                    round_stroke,
                    cached_fill_geo,
                    cached_rim_geo,
                    true,
                );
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
            let expanded_rect_dip = if !is_full && (self.expanded || self.pinned) {
                Frect::new((bar.canvas_w_dip - ew) * 0.5, exp_y, ew, eh)
            } else {
                Frect::default()
            };
            let _ = (ew, eh, ey);
            new_shapes.push((
                bar.monitor,
                HitShape {
                    is_full_mode: is_full,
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
            crate::gpu_shared::invalidate(luid);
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
    squiggle_beat_scale: f32,
    squiggle_amp: f32,
    gaze_x: f32,
    gaze_y: f32,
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
            (0.0, rgb_c(blend_rgb(glow_rgb, 0x202430, 0.35), 0.95 * alpha)),
            (1.0, rgb_c(0x101218, 0.96 * alpha)),
        ],
    ) {
        let b: ID2D1Brush = grad.into();
        rt.FillRoundedRectangle(&rr, &b);
    } else {
        brush.SetColor(&rgb_c(glow_rgb, 0.35 * alpha));
        rt.FillRoundedRectangle(&rr, brush);
    }
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let r = rect.w.min(rect.h) * 0.34;
    brush.SetColor(&mono(255, 0.85 * alpha));
    rt.DrawEllipse(
        &D2D1_ELLIPSE {
            point: Vector2::new(cx, cy),
            radiusX: r,
            radiusY: r,
        },
        brush,
        1.2,
        None,
    );
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: Vector2::new(cx, cy),
            radiusX: (r * 0.28).max(1.5),
            radiusY: (r * 0.28).max(1.5),
        },
        brush,
    );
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
    blinking: bool,
    happy_smile: bool,
    mood: MascotMood,
    t_sec: f64,
    beat_energy: f32,
    light_mode: bool,
    alpha: f32,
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
    match mascot {
        "off" => {}
        "pulse" => {
            let pulse_boost = match eff_mood {
                MascotMood::Vibing => {
                    1.0 + 0.06 * phase_sin(t_sec, 4.8, 0.0).abs() + 0.22 * beat_energy.clamp(0.0, 1.0)
                }
                MascotMood::Love | MascotMood::Starry => 1.15,
                MascotMood::Sleepy | MascotMood::Hush => 0.72,
                _ => 1.0,
            };
            let pr = 8.8 * pulse_boost;
            let pcol = match eff_mood {
                MascotMood::Love => 0xFF6B9A,
                MascotMood::LowBattery => 0xFF5A65,
                MascotMood::Straining => 0xFFB020,
                MascotMood::Starry => 0xFFE27A,
                _ => glow_rgb,
            };
            if let Some(halo) = rgrad_brush(
                rt,
                cx,
                cy,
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
                &D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: 2.9 * pulse_boost, radiusY: 2.9 * pulse_boost },
                brush,
            );
        }
        "cat" | "eyes" => {
            let bob_y = match eff_mood {
                MascotMood::Vibing => {
                    phase_sin(t_sec, 4.8, 0.0) * (0.45 + 0.95 * beat_energy.clamp(0.0, 1.0))
                }
                MascotMood::Sleepy => 0.8 + phase_sin(t_sec, 1.4, 0.0) * 0.4,
                _ => 0.0,
            };
            let cy = cy + bob_y;
            let ear_perk = match eff_mood {
                MascotMood::Surprised | MascotMood::Happy | MascotMood::Love => -1.3,
                MascotMood::Sleepy | MascotMood::LowBattery => 1.5,
                _ => 0.0,
            };
            if mascot == "cat" {
                let cap_rgb = if light_mode { 0x1D222B } else { 0x050507 };
                let rim_rgb = if light_mode {
                    0xFFFFFF
                } else {
                    blend_rgb(glow_rgb, 0xFFFFFF, 0.45)
                };
                if let Ok(g) = factory.CreatePathGeometry() {
                    if let Ok(s) = g.Open() {
                        s.BeginFigure(Vector2::new(cx - 11.4, cy + 5.8), D2D1_FIGURE_BEGIN_FILLED);
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx - 11.8, cy + 1.0),
                            point2: Vector2::new(cx - 11.6, cy - 3.6 + ear_perk * 0.5),
                            point3: Vector2::new(cx - 10.6, cy - 8.2 + ear_perk),
                        });
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx - 10.2, cy - 10.2 + ear_perk),
                            point2: Vector2::new(cx - 8.4, cy - 10.2 + ear_perk),
                            point3: Vector2::new(cx - 7.1, cy - 8.5 + ear_perk * 0.7),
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
                            point3: Vector2::new(cx + 7.1, cy - 8.5 + ear_perk * 0.7),
                        });
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx + 8.4, cy - 10.2 + ear_perk),
                            point2: Vector2::new(cx + 10.2, cy - 10.2 + ear_perk),
                            point3: Vector2::new(cx + 10.6, cy - 8.2 + ear_perk),
                        });
                        s.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2::new(cx + 11.6, cy - 3.6 + ear_perk * 0.5),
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
            }
            // Cute soft rosy blush cheeks on Happy / Love / Starry!
            if matches!(eff_mood, MascotMood::Happy | MascotMood::Love | MascotMood::Starry) {
                brush.SetColor(&rgb_c(0xFF7CA3, 0.38 * alpha));
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx - 9.2, cy + 4.5), radiusX: 2.0, radiusY: 1.0 }, brush);
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 9.2, cy + 4.5), radiusX: 2.0, radiusY: 1.0 }, brush);
            }
            let ex_off = 5.8;
            let (ox, oy) = match eff_mood {
                MascotMood::Curious => (2.4, -0.8),
                MascotMood::Sleepy | MascotMood::Hush => (0.0, 0.9),
                _ => (gaze_x * 0.50, gaze_y * 0.50),
            };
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
            let draw_pill_eye = |ex: f32, ey: f32, w: f32, h: f32, col: u32, glow: bool| {
                if glow {
                    if let Some(eg) = rgrad_brush(
                        rt,
                        ex,
                        ey,
                        w * 1.15,
                        h * 0.85,
                        &[
                            (0.0, rgb_c(glow_rgb, 0.36 * alpha)),
                            (1.0, rgb_c(glow_rgb, 0.0)),
                        ],
                    ) {
                        let eb: ID2D1Brush = eg.into();
                        rt.FillEllipse(
                            &D2D1_ELLIPSE { point: Vector2::new(ex, ey), radiusX: w * 1.15, radiusY: h * 0.85 },
                            &eb,
                        );
                    }
                }
                brush.SetColor(&rgb_c(col, 0.98 * alpha));
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: ex - w * 0.5,
                            top: ey - h * 0.5,
                            right: ex + w * 0.5,
                            bottom: ey + h * 0.5,
                        },
                        radiusX: (w * 0.5).min(h * 0.5),
                        radiusY: (w * 0.5).min(h * 0.5),
                    },
                    brush,
                );
            };
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let ex = cx + side * ex_off + ox;
                let ey = cy + oy;
                match eff_mood {
                    MascotMood::Happy | MascotMood::Vibing => {
                        draw_arc_smile(ex, ey, 3.3, 3.0, eye_rgb, 1.85);
                    }
                    MascotMood::Love => {
                        let hsz = 3.2 + 0.45 * phase_sin(t_sec, 5.2, 0.0).abs();
                        draw_heart(factory, rt, brush, ex, ey, hsz, 0xFF6B9A, 0.98 * alpha);
                    }
                    MascotMood::Sleepy => {
                        // Gentle droopy closed curve + floating tiny z above right ear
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
                    MascotMood::Surprised => {
                        draw_pill_eye(ex, ey - 0.3, 5.4, 8.8, eye_rgb, true);
                        brush.SetColor(&rgb_c(0x0B0C10, 0.85 * alpha));
                        rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(ex + 0.4, ey - 1.2), radiusX: 1.5, radiusY: 1.8 }, brush);
                        brush.SetColor(&rgb_c(0xFFFFFF, 0.96 * alpha));
                        rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(ex - 0.6, ey - 2.1), radiusX: 0.85, radiusY: 0.85 }, brush);
                    }
                    MascotMood::Wink => {
                        if idx == 0 {
                            draw_pill_eye(ex, ey, 4.6, 8.2, eye_rgb, true);
                        } else {
                            draw_arc_smile(ex, ey + 0.5, 3.1, 2.4, eye_rgb, 1.85);
                        }
                    }
                    MascotMood::Curious => {
                        if idx == 0 {
                            draw_pill_eye(ex, ey + 0.4, 4.2, 6.2, eye_rgb, true);
                        } else {
                            draw_pill_eye(ex, ey - 0.4, 5.2, 9.2, eye_rgb, true);
                        }
                    }
                    MascotMood::Focused => {
                        draw_pill_eye(ex, ey + 0.6, 4.8, 6.8, eye_rgb, true);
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
                    MascotMood::Starry => {
                        let sr = 4.6 + 0.5 * phase_sin(t_sec, 4.4, 0.0).abs();
                        draw_four_star(factory, rt, brush, ex, ey, sr, 0xFFE99A, 0.98 * alpha);
                    }
                    MascotMood::LowBattery => {
                        draw_pill_eye(ex, ey + 0.8, 4.6, 5.6, 0xFFB5BC, false);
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
                            draw_pill_eye(ex, ey, 5.4, 1.35, eye_rgb, false);
                        } else {
                            draw_pill_eye(ex, ey, 4.7, 8.4, eye_rgb, true);
                        }
                    }
                }
            }
            // Tiny micro-props for extra personality (sweat drop, floating z, tiny music note).
            match eff_mood {
                MascotMood::Straining => {
                    brush.SetColor(&rgb_c(0x5BD4FF, 0.95 * alpha));
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 11.6, cy - 3.0), radiusX: 1.4, radiusY: 2.2 }, brush);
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
    for i in 0..5 {
        let h = if playing {
            3.0 + 10.5 * bars[i].clamp(0.0, 1.0)
        } else {
            3.2
        };
        brush.SetColor(&rgb_c(rgb, 0.92 * alpha));
        let bx = x + i as f32 * 3.4;
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bx,
                    top: cy - h * 0.5,
                    right: bx + 1.9,
                    bottom: cy + h * 0.5,
                },
                radiusX: 0.95,
                radiusY: 0.95,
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
    round_stroke: Option<&ID2D1StrokeStyle>,
    glow_rgb: u32,
    ink_rgb: u32,
    alpha: f32,
) {
    let w = (x1 - x0).max(20.0);
    let px = x0 + w * progress.clamp(0.0, 1.0);
    let wave_shift = (t_sec * 8.4).rem_euclid(std::f64::consts::TAU) as f32;
    brush.SetColor(&rgb_c(ink_rgb, 0.22 * alpha));
    rt.DrawLine(Vector2::new(px, cy), Vector2::new(x1, cy), brush, 2.0, None);
    if let Ok(geom) = factory.CreatePathGeometry() {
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
                brush.SetColor(&rgb_c(blend_rgb(glow_rgb, 0xFFFFFF, 0.42), 0.96 * alpha));
                rt.DrawGeometry(&geom, brush, 2.2, round_stroke);
            }
        }
    }
    brush.SetColor(&rgb_c(ink_rgb, 0.96 * alpha));
    rt.FillRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: px - 2.0,
                top: cy - 5.5,
                right: px + 2.0,
                bottom: cy + 5.5,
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
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            s.BeginFigure(Vector2::new(cx - r * 0.55, cy - r * 0.85), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(Vector2::new(cx + r * 0.85, cy));
            s.AddLine(Vector2::new(cx - r * 0.55, cy + r * 0.85));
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
    let bw = (r * 0.42).max(1.5);
    let bh = r * 1.65;
    let gap = r * 0.25;
    for dx in [-gap - bw, gap] {
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + dx,
                    top: cy - bh * 0.5,
                    right: cx + dx + bw,
                    bottom: cy + bh * 0.5,
                },
                radiusX: 0.9,
                radiusY: 0.9,
            },
            brush,
        );
    }
}

unsafe fn draw_icon_skip(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    r: f32,
    next: bool,
) {
    let s = if next { 1.0 } else { -1.0 };
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(sk) = g.Open() {
            sk.BeginFigure(Vector2::new(cx - s * r * 0.75, cy - r * 0.75), D2D1_FIGURE_BEGIN_FILLED);
            sk.AddLine(Vector2::new(cx + s * r * 0.35, cy));
            sk.AddLine(Vector2::new(cx - s * r * 0.75, cy + r * 0.75));
            sk.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sk.Close().is_ok() {
                rt.FillGeometry(&g, brush, None);
            }
        }
    }
    rt.DrawLine(
        Vector2::new(cx + s * r * 0.62, cy - r * 0.75),
        Vector2::new(cx + s * r * 0.62, cy + r * 0.75),
        brush,
        1.4,
        None,
    );
}

unsafe fn draw_icon_speaker(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    muted: bool,
) {
    if let Ok(g) = factory.CreatePathGeometry() {
        if let Ok(s) = g.Open() {
            s.BeginFigure(Vector2::new(cx - 4.8, cy - 1.8), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(Vector2::new(cx - 2.3, cy - 1.8));
            s.AddLine(Vector2::new(cx + 0.5, cy - 4.2));
            s.AddLine(Vector2::new(cx + 0.5, cy + 4.2));
            s.AddLine(Vector2::new(cx - 2.3, cy + 1.8));
            s.AddLine(Vector2::new(cx - 4.8, cy + 1.8));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            if s.Close().is_ok() {
                rt.FillGeometry(&g, brush, None);
            }
        }
    }
    if muted {
        rt.DrawLine(Vector2::new(cx + 2.3, cy - 2.2), Vector2::new(cx + 5.5, cy + 2.2), brush, 1.25, None);
        rt.DrawLine(Vector2::new(cx + 5.5, cy - 2.2), Vector2::new(cx + 2.3, cy + 2.2), brush, 1.25, None);
    } else {
        for rad in [2.6f32, 4.6f32] {
            if let Ok(g) = factory.CreatePathGeometry() {
                if let Ok(s) = g.Open() {
                    s.BeginFigure(Vector2::new(cx + 1.2 + rad * 0.45, cy - rad * 0.72), D2D1_FIGURE_BEGIN_HOLLOW);
                    s.AddArc(&D2D1_ARC_SEGMENT {
                        point: Vector2::new(cx + 1.2 + rad * 0.45, cy + rad * 0.72),
                        size: D2D_SIZE_F { width: rad, height: rad },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    s.EndFigure(D2D1_FIGURE_END_OPEN);
                    if s.Close().is_ok() {
                        rt.DrawGeometry(&g, brush, 1.05, None);
                    }
                }
            }
        }
    }
}

unsafe fn draw_icon_sun(rt: &ID2D1RenderTarget, brush: &ID2D1SolidColorBrush, cx: f32, cy: f32) {
    rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: 2.4, radiusY: 2.4 }, brush, 1.15, None);
    for i in 0..8 {
        let ang = i as f32 * std::f32::consts::FRAC_PI_4;
        let (s, c) = ang.sin_cos();
        rt.DrawLine(Vector2::new(cx + c * 3.8, cy + s * 3.8), Vector2::new(cx + c * 5.4, cy + s * 5.4), brush, 1.05, None);
    }
}

unsafe fn draw_icon_battery(rt: &ID2D1RenderTarget, brush: &ID2D1SolidColorBrush, x: f32, cy: f32, pct: u8) {
    let bw = 14.0;
    let bh = 7.8;
    let top = cy - bh * 0.5;
    rt.DrawRoundedRectangle(
        &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top, right: x + bw, bottom: top + bh }, radiusX: 1.5, radiusY: 1.5 },
        brush,
        1.0,
        None,
    );
    rt.FillRectangle(&D2D_RECT_F { left: x + bw + 0.6, top: cy - 1.6, right: x + bw + 1.9, bottom: cy + 1.6 }, brush);
    let fw = ((bw - 3.4) * (f32::from(pct.min(100)) / 100.0)).max(1.4);
    rt.FillRoundedRectangle(
        &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x + 1.7, top: top + 1.7, right: x + 1.7 + fw, bottom: top + bh - 1.7 }, radiusX: 0.6, radiusY: 0.6 },
        brush,
    );
}

unsafe fn draw_page_icon(factory: &ID2D1Factory, rt: &ID2D1RenderTarget, brush: &ID2D1SolidColorBrush, pg: NotchPage, cx: f32, cy: f32) {
    match pg {
        NotchPage::Media => {
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx - 2.2, cy + 2.2), radiusX: 1.8, radiusY: 1.4 }, brush);
            rt.DrawLine(Vector2::new(cx - 0.6, cy + 2.2), Vector2::new(cx - 0.6, cy - 3.8), brush, 1.2, None);
            rt.DrawLine(Vector2::new(cx - 0.6, cy - 3.8), Vector2::new(cx + 3.6, cy - 2.6), brush, 1.2, None);
            rt.DrawLine(Vector2::new(cx + 3.6, cy - 2.6), Vector2::new(cx + 3.6, cy + 1.4), brush, 1.2, None);
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 2.0, cy + 1.4), radiusX: 1.8, radiusY: 1.4 }, brush);
        }
        NotchPage::Shelf => {
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: cx - 4.5, top: cy - 3.0, right: cx + 4.5, bottom: cy + 3.6 }, radiusX: 1.2, radiusY: 1.2 },
                brush,
                1.15,
                None,
            );
            rt.DrawLine(Vector2::new(cx, cy - 4.2), Vector2::new(cx, cy + 0.6), brush, 1.2, None);
            rt.DrawLine(Vector2::new(cx - 2.0, cy - 1.2), Vector2::new(cx, cy + 0.8), brush, 1.15, None);
            rt.DrawLine(Vector2::new(cx + 2.0, cy - 1.2), Vector2::new(cx, cy + 0.8), brush, 1.15, None);
        }
        NotchPage::Focus => {
            rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx, cy + 0.4), radiusX: 4.0, radiusY: 4.0 }, brush, 1.15, None);
            rt.DrawLine(Vector2::new(cx, cy + 0.4), Vector2::new(cx, cy - 2.0), brush, 1.15, None);
            rt.DrawLine(Vector2::new(cx, cy + 0.4), Vector2::new(cx + 1.9, cy + 1.4), brush, 1.15, None);
        }
        NotchPage::Controls => {
            for dy in [-2.6f32, 0.0, 2.6] {
                rt.DrawLine(Vector2::new(cx - 4.5, cy + dy), Vector2::new(cx + 4.5, cy + dy), brush, 1.1, None);
            }
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx - 1.8, cy - 2.6), radiusX: 1.4, radiusY: 1.4 }, brush);
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx + 2.0, cy), radiusX: 1.4, radiusY: 1.4 }, brush);
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx - 0.6, cy + 2.6), radiusX: 1.4, radiusY: 1.4 }, brush);
        }
        NotchPage::System => {
            if let Ok(g) = factory.CreatePathGeometry() {
                if let Ok(s) = g.Open() {
                    s.BeginFigure(Vector2::new(cx - 5.0, cy + 1.4), D2D1_FIGURE_BEGIN_HOLLOW);
                    s.AddLine(Vector2::new(cx - 2.6, cy + 1.4));
                    s.AddLine(Vector2::new(cx - 1.0, cy - 3.6));
                    s.AddLine(Vector2::new(cx + 1.2, cy + 3.4));
                    s.AddLine(Vector2::new(cx + 2.6, cy - 0.4));
                    s.AddLine(Vector2::new(cx + 5.0, cy - 0.4));
                    s.EndFigure(D2D1_FIGURE_END_OPEN);
                    if s.Close().is_ok() {
                        rt.DrawGeometry(&g, brush, 1.2, None);
                    }
                }
            }
        }
    }
}

unsafe fn draw_palette_icon(rt: &ID2D1RenderTarget, brush: &ID2D1SolidColorBrush, cx: f32, cy: f32, glow_rgb: u32) {
    rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: 4.5, radiusY: 4.5 }, brush, 1.05, None);
    brush.SetColor(&rgb_c(glow_rgb, 0.96));
    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: 2.2, radiusY: 2.2 }, brush);
}

unsafe fn draw_pin_icon(rt: &ID2D1RenderTarget, brush: &ID2D1SolidColorBrush, cx: f32, cy: f32, active: bool) {
    rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(cx, cy - 1.6), radiusX: 2.6, radiusY: 2.6 }, brush, if active { 1.6 } else { 1.1 }, None);
    rt.DrawLine(Vector2::new(cx, cy + 1.0), Vector2::new(cx, cy + 4.4), brush, 1.2, None);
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
                        draw_icon_speaker(factory, rt, brush, cr.x + 24.0, ccy, o.muted);
                    } else {
                        draw_icon_sun(rt, brush, cr.x + 24.0, ccy);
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
            unsafe {
                let dot_bars = [ctx.eq_bars[0], ctx.eq_bars[2], ctx.eq_bars[4]];
                draw_album_art_tile(factory, rt, brush, art_r, 6.0, ctx.media.album_art.as_deref(), art_cache, cache_gen, glow_rgb, alpha);
                draw_dot_eq(rt, brush, cr.x + cr.w - 28.0, ccy, dot_bars, ctx.media.playing, glow_rgb, alpha);
            }
            text(&ctx.media.title, Frect::new(cr.x + 42.0, cr.y, cr.w - 78.0, cr.h), 10.8, true, 0, ink_rgb, 0.96);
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
            text(ctx.clock_text, Frect::new(cr.x + cr.w - 66.0, cr.y, 52.0, cr.h), 10.5, false, 2, sub_rgb, 0.85);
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
                            ctx.gaze_x, ctx.gaze_y, ctx.blinking, ctx.happy_smile,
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
                    text(
                        ctx.clock_text,
                        Frect::new(r_x + 10.0, cr.y, half_w - if ctx.settings.show_battery && ctx.battery_pct.is_some() { 34.0 } else { 20.0 }, cr.h),
                        11.0,
                        true,
                        1,
                        ink_rgb,
                        0.96,
                    );
                }
                if ctx.settings.show_battery {
                    if let Some(pct) = ctx.battery_pct {
                        let dot_col = if pct <= 20 { 0xFF4757 } else { 0x2CE69B };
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
                    unsafe {
                        draw_mascot(
                            factory, rt, brush,
                            cr.x + cr.w * 0.5, ccy + 0.5,
                            &ctx.settings.mascot, glow_rgb,
                            ctx.gaze_x, ctx.gaze_y, ctx.blinking, ctx.happy_smile,
                            ctx.mood, ctx.eq_time_sec, ctx.beat_energy, ctx.light_mode, alpha,
                        );
                    }
                } else {
                    unsafe {
                        draw_mascot(
                            factory, rt, brush,
                            cr.x + 22.0, ccy + 0.5,
                            &ctx.settings.mascot, glow_rgb,
                            ctx.gaze_x, ctx.gaze_y, ctx.blinking, ctx.happy_smile,
                            ctx.mood, ctx.eq_time_sec, ctx.beat_energy, ctx.light_mode, alpha,
                        );
                    }
                    text(ctx.clock_text, Frect::new(cr.x + 36.0, cr.y, cr.w - 44.0, cr.h), 10.2, true, 1, ink_rgb, 0.92);
                }
            } else if ctx.settings.minimal_notch {
                if ctx.settings.mascot == "off" {
                    text(ctx.clock_text, cr, 11.2, true, 1, ink_rgb, 0.96);
                } else {
                    unsafe {
                        draw_mascot(
                            factory, rt, brush,
                            cr.x + cr.w * 0.5, ccy + 0.5,
                            &ctx.settings.mascot, glow_rgb,
                            ctx.gaze_x, ctx.gaze_y, ctx.blinking, ctx.happy_smile,
                            ctx.mood, ctx.eq_time_sec, ctx.beat_energy, ctx.light_mode, alpha,
                        );
                    }
                }
            } else {
                let left_end = if ctx.settings.mascot != "off" {
                    unsafe {
                        draw_mascot(
                            factory, rt, brush,
                            cr.x + 25.0, ccy + 0.5,
                            &ctx.settings.mascot, glow_rgb,
                            ctx.gaze_x, ctx.gaze_y, ctx.blinking, ctx.happy_smile,
                            ctx.mood, ctx.eq_time_sec, ctx.beat_energy, ctx.light_mode, alpha,
                        );
                    }
                    cr.x + 44.0
                } else {
                    cr.x + 16.0
                };
                if ctx.settings.show_clock {
                    text(ctx.clock_text, Frect::new(left_end, cr.y, 70.0, cr.h), 11.4, true, 0, ink_rgb, 0.96);
                }
                if ctx.settings.show_battery {
                    if let Some(pct) = ctx.battery_pct {
                        unsafe {
                            brush.SetColor(&rgb_c(ink_rgb, 0.88 * alpha));
                            draw_icon_battery(rt, brush, cr.x + cr.w - 62.0, ccy, pct);
                        }
                        text(&format!("{pct}%"), Frect::new(cr.x + cr.w - 42.0, cr.y, 32.0, cr.h), 9.6, false, 2, sub_rgb, 0.88);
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

    let ink_rgb = if ctx.light_mode { 0x14171D } else { 0xF7F8FC };
    let sub_rgb = if ctx.light_mode { 0x4A5260 } else { 0xB8C0CE };
    let chip_bg = if ctx.light_mode { 0x000000 } else { 0xFFFFFF };

    // 1. Ambient bottom underglow + surface veil + open-top specular rim (ZERO white top line at y=0!)
    let rr = D2D1_ROUNDED_RECT { rect: geom_rect.d2d(), radiusX: r, radiusY: r };
    let is_split_active = ctx.settings.mode == "split" && ctx.split_gap > 0.8;
    let owned_fill = if cached_fill_geo.is_none() {
        if ctx.is_notch {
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
                (0.0, rgb_c(glow_rgb, 0.34 * a * aura_scale)),
                (0.45, rgb_c(glow_rgb, 0.14 * a * aura_scale)),
                (1.0, rgb_c(glow_rgb, 0.0)),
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

        // Translucent frosted veil when backed by live GPU HostBackdropBrush; solid fallback otherwise.
        let (top_rgb, bot_rgb, base_a, rim_top_a, rim_bot_a, rim_w) = if ctx.has_live_backdrop {
            match ctx.settings.surface.as_str() {
                "adaptive" if ctx.light_mode => (0xF6F8FCu32, 0xE2E8F2u32, 0.26 + 0.22 * op, 0.66, 0.38, 1.0),
                "adaptive" => (blend_rgb(0x161922, glow_rgb, 0.16), 0x0B0E14u32, 0.14 + 0.24 * op, 0.48, 0.24, 1.0),
                "clear" => (0x12151Cu32, 0x0A0C10u32, 0.04 + 0.10 * op, 0.30, 0.16, 0.9),
                _ => (blend_rgb(0x1E222E, glow_rgb, 0.22), 0x0C0F16u32, 0.10 + 0.24 * op, 0.56, 0.28, 1.05),
            }
        } else {
            match ctx.settings.surface.as_str() {
                "adaptive" if ctx.light_mode => (0xF4F7FCu32, 0xDCE3EEu32, (0.90 + 0.07 * op).min(0.97), 0.72, 0.42, 1.05),
                "adaptive" => (blend_rgb(0x151822, glow_rgb, 0.18), 0x090B10u32, (0.88 + 0.08 * op).min(0.96), 0.50, 0.24, 1.0),
                "obsidian" => (0x000000u32, 0x030306u32, 0.992, 0.0, 0.14, 0.85),
                "frame" => (0x0D0E12u32, 0x07080Au32, (0.76 + 0.16 * op).min(0.93), 0.86, 0.68, 1.25),
                "clear" => (0x12151Au32, 0x0B0C10u32, (0.34 + 0.24 * op).min(0.58), 0.30, 0.14, 0.9),
                _ => (blend_rgb(0x161922, glow_rgb, 0.20), 0x090B10u32, (0.86 + 0.08 * op).min(0.94), 0.52, 0.24, 1.0),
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
            // Nusa 1.1: pure jet-black OLED seamless into top bezel, soft glowing tint only along bottom lip.
            vgrad_brush(
                rt,
                geom_rect.y,
                geom_rect.y + geom_rect.h,
                &[
                    (0.0, rgb_c(0x000000, 0.0)),
                    (0.68, rgb_c(glow_rgb, 0.0)),
                    (1.0, rgb_c(blend_rgb(glow_rgb, 0xFFFFFF, 0.20), 0.24 * a * aura_boost)),
                ],
            )
            .map(Into::into)
        } else {
            vgrad_brush(
                rt,
                geom_rect.y,
                geom_rect.y + geom_rect.h,
                &[
                    (0.0, rgb_c(if ctx.light_mode { 0xFFFFFF } else { blend_rgb(0xFFFFFF, glow_rgb, 0.18) }, rim_top_a * a)),
                    (0.55, rgb_c(0xFFFFFF, rim_top_a * 0.22 * a)),
                    (1.0, rgb_c(blend_rgb(0xFFFFFF, glow_rgb, 0.35), rim_bot_a * a)),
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
            // Stroke the OPEN rim geometry for concave notch; closed subtle rim for split twin pills.
            if let (Some(rgeo), Some(ref rb)) = (rim_geo, &rim_b) {
                rt.DrawGeometry(rgeo, rb, rim_w, None);
            } else if is_split_active {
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
                let (bw_t, bh_t, _, by_t) = island_target_geom_for_pos(
                    &ctx.settings.mode,
                    under_st,
                    f32::from(ctx.settings.height_px),
                    ctx.settings.minimal_notch,
                    ctx.bottom_anchored,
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
                let (ow, oh, _, oy) = island_target_geom_for_pos(
                    &ctx.settings.mode,
                    IslandState::Osd,
                    f32::from(ctx.settings.height_px),
                    ctx.settings.minimal_notch,
                    ctx.bottom_anchored,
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
            let (cw, ch, _, cy_t) = island_target_geom_for_pos(
                &ctx.settings.mode,
                st_compact,
                f32::from(ctx.settings.height_px),
                ctx.settings.minimal_notch,
                ctx.bottom_anchored,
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

        // Frameless header: crisp page title left, date+clock+battery ring center, minimal icon actions right.
        let top_y = rect.y + 10.0;
        let page_title = ctx.page.title();
        if !page_title.is_empty() {
            text(page_title, Frect::new(rect.x + 22.0, top_y, 92.0, 20.0), 10.5, true, 0, sub_rgb, 0.90);
        }
        let hdr_rect = Frect::new(rect.x + 122.0, top_y, rect.w - 244.0, 20.0);
        let hdr_text = format!("{}  ·  {}", ctx.date_label, ctx.clock_text);
        if let Some(pct) = ctx.battery_pct {
            let est_w = (hdr_text.chars().count() as f32 * 5.65).clamp(64.0, (hdr_rect.w - 22.0).max(64.0));
            let group_x = (rect.x + rect.w * 0.5 - (19.0 + est_w) * 0.5).max(hdr_rect.x);
            unsafe {
                draw_ring(
                    factory, rt, brush, group_x + 6.0, top_y + 10.0, 5.6, 1.8,
                    f32::from(pct) / 100.0,
                    if pct <= 20 { 0xFF4757 } else { 0x2CE69B },
                    ink_rgb, exp_a,
                );
            }
            text(
                &hdr_text,
                Frect::new(group_x + 18.0, top_y, (hdr_rect.x + hdr_rect.w - (group_x + 18.0)).max(60.0), 20.0),
                9.8, true, 0, ink_rgb, 0.88,
            );
        } else {
            text(&hdr_text, hdr_rect, 9.8, true, 1, ink_rgb, 0.88);
        }

        // Right icon triggers (zero boxes at rest; close × shown ONLY when pinned!).
        let ctrl_a = if ctx.hover_lift > 0.5 || ctx.pinned { 0.82 } else { 0.42 };
        let pal_r = Frect::new(rect.x + rect.w - if ctx.pinned { 82.0 } else { 62.0 }, top_y, 20.0, 20.0);
        let pin_r = Frect::new(rect.x + rect.w - if ctx.pinned { 58.0 } else { 38.0 }, top_y, 20.0, 20.0);
        unsafe {
            if ctx.hover_zone == HitZone::CycleGlow {
                brush.SetColor(&rgb_c(chip_bg, 0.14 * exp_a));
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(pal_r.x + 10.0, pal_r.y + 10.0), radiusX: 9.0, radiusY: 9.0 }, brush);
            }
            brush.SetColor(&rgb_c(ink_rgb, ctrl_a * exp_a));
            draw_palette_icon(rt, brush, pal_r.x + 10.0, pal_r.y + 10.0, glow_rgb);
            if ctx.pinned || ctx.hover_zone == HitZone::PinToggle {
                brush.SetColor(&rgb_c(chip_bg, (if ctx.pinned { 0.22 } else { 0.14 }) * exp_a));
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(pin_r.x + 10.0, pin_r.y + 10.0), radiusX: 9.0, radiusY: 9.0 }, brush);
            }
            brush.SetColor(&rgb_c(ink_rgb, ctrl_a * exp_a));
            draw_pin_icon(rt, brush, pin_r.x + 10.0, pin_r.y + 10.0, ctx.pinned);
        }
        if push_expanded_hits {
            hits.push((pal_r, HitZone::CycleGlow));
            hits.push((pin_r, HitZone::PinToggle));
        }
        if ctx.pinned {
            let cls_r = Frect::new(rect.x + rect.w - 34.0, top_y, 20.0, 20.0);
            unsafe {
                if ctx.hover_zone == HitZone::Collapse {
                    brush.SetColor(&rgb_c(chip_bg, 0.18 * exp_a));
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(cls_r.x + 10.0, cls_r.y + 10.0), radiusX: 9.0, radiusY: 9.0 }, brush);
                }
            }
            text("×", cls_r, 12.0, false, 1, ink_rgb, if ctx.hover_zone == HitZone::Collapse { 0.98 } else { ctrl_a });
            if push_expanded_hits {
                hits.push((cls_r, HitZone::Collapse));
            }
        }

        // Body content with smooth horizontal `page_slide` (full spacious padding, no side bubbles!)
        let bx = rect.x + 22.0 + ctx.page_slide;
        let by = rect.y + 36.0;
        let bw = rect.w - 44.0;
        let bh = rect.h - 58.0;
        let mut content_hits: Vec<(Frect, HitZone)> = Vec::new();
        let bx_hit = rect.x + 22.0;

        match ctx.page {
            NotchPage::Media => {
                let art_r = Frect::new(bx, by + 2.0, 74.0, 74.0);
                unsafe {
                    draw_album_art_tile(factory, rt, brush, art_r, 14.0, ctx.media.album_art.as_deref(), art_cache, cache_gen, glow_rgb, exp_a);
                }
                let tx0 = bx + 90.0;
                let tw = (bw - 122.0).max(60.0);
                let title = if !ctx.media.title.is_empty() {
                    ctx.media.title.as_str()
                } else {
                    "Wallpaper Active"
                };
                let artist = if !ctx.media.artist.is_empty() {
                    ctx.media.artist.as_str()
                } else if ctx.media.active {
                    "Media paused"
                } else if ctx.wallpaper_playing {
                    "Live motion playing · Switch or pause below"
                } else {
                    "Ready · Play media or control wallpaper"
                };
                text(title, Frect::new(tx0, by + 13.0, tw, 24.0), 14.0, true, 0, ink_rgb, 0.98);
                text(artist, Frect::new(tx0, by + 39.0, tw, 18.0), 10.2, false, 0, sub_rgb, 0.80);
                unsafe {
                    draw_bar_waveform(rt, brush, bx + bw - 20.0, by + 34.0, ctx.eq_bars, ctx.media.playing, glow_rgb, exp_a);
                }

                // Sleek squiggle scrub bar (or subtle hairline when idle).
                let sy = by + 88.0;
                let is_long = ctx.media.duration_sec >= 3600;
                let elapsed_w = if is_long { 46.0 } else { 34.0 };
                let rem_w = if is_long { 50.0 } else { 36.0 };
                let bar_pad_l = elapsed_w + 4.0;
                let bar_pad_r = rem_w + 4.0;
                let elapsed = format_mmss_secs(ctx.media.elapsed_sec);
                let rem = if ctx.media.duration_sec >= ctx.media.elapsed_sec {
                    format!("-{}", format_mmss_secs(ctx.media.duration_sec - ctx.media.elapsed_sec))
                } else {
                    "-0:00".into()
                };
                text(&elapsed, Frect::new(bx, sy - 8.0, elapsed_w, 16.0), 8.8, false, 0, sub_rgb, 0.72);
                let sx0 = bx_hit + bar_pad_l;
                let sx1 = bx_hit + bw - bar_pad_r;
                unsafe {
                    draw_squiggle_progress(
                        factory, rt, brush,
                        bx + bar_pad_l, bx + bw - bar_pad_r, sy,
                        ctx.media.progress, ctx.squiggle_amp * ctx.squiggle_beat_scale, ctx.eq_time_sec,
                        round_stroke, glow_rgb, ink_rgb, exp_a,
                    );
                }
                text(&rem, Frect::new(bx + bw - rem_w, sy - 8.0, rem_w, 16.0), 8.8, false, 2, sub_rgb, 0.72);
                content_hits.push((Frect::new(sx0 - 4.0, sy - 10.0, sx1 - sx0 + 8.0, 20.0), HitZone::MediaSeek(sx0, sx1)));

                // Borderless transport row (+ automatic wallpaper control fallback when no media session!).
                let has_media = ctx.media.active || !ctx.media.title.is_empty();
                let ty = by + 108.0;
                let mid_x = bx + bw * 0.5;
                let prev_r = Frect::new(mid_x - 62.0, ty - 15.0, 34.0, 30.0);
                let play_r = Frect::new(mid_x - 16.0, ty - 16.0, 32.0, 32.0);
                let next_r = Frect::new(mid_x + 28.0, ty - 15.0, 34.0, 30.0);
                let is_playing = if has_media { ctx.media.playing } else { ctx.wallpaper_playing };
                let prev_hov = ctx.hover_zone == HitZone::MediaPrev;
                let play_hov = matches!(ctx.hover_zone, HitZone::MediaPlayPause | HitZone::QuickPlayPause);
                let next_hov = matches!(ctx.hover_zone, HitZone::MediaNext | HitZone::QuickNext);
                unsafe {
                    if prev_hov {
                        brush.SetColor(&rgb_c(chip_bg, 0.16 * exp_a));
                        rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(prev_r.x + 17.0, prev_r.y + 15.0), radiusX: 13.5, radiusY: 13.5 }, brush);
                    }
                    brush.SetColor(&rgb_c(ink_rgb, if prev_hov { 1.0 } else { 0.86 } * exp_a));
                    draw_icon_skip(factory, rt, brush, prev_r.x + 17.0, prev_r.y + 15.0, 5.5, false);
                    brush.SetColor(&rgb_c(if ctx.light_mode { 0x161820 } else { 0xF5F7FF }, if play_hov { 1.0 } else { 0.96 } * exp_a));
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(play_r.x + 16.0, play_r.y + 16.0), radiusX: if play_hov { 15.5 } else { 14.5 }, radiusY: if play_hov { 15.5 } else { 14.5 } }, brush);
                    brush.SetColor(&rgb_c(if ctx.light_mode { 0xF5F7FF } else { 0x0B0C10 }, 0.98 * exp_a));
                    if is_playing {
                        draw_icon_pause(rt, brush, play_r.x + 16.0, play_r.y + 16.0, 5.5);
                    } else {
                        draw_icon_play(factory, rt, brush, play_r.x + 16.0, play_r.y + 16.0, 5.8);
                    }
                    if next_hov {
                        brush.SetColor(&rgb_c(chip_bg, 0.16 * exp_a));
                        rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(next_r.x + 17.0, next_r.y + 15.0), radiusX: 13.5, radiusY: 13.5 }, brush);
                    }
                    brush.SetColor(&rgb_c(ink_rgb, if next_hov { 1.0 } else { 0.86 } * exp_a));
                    draw_icon_skip(factory, rt, brush, next_r.x + 17.0, next_r.y + 15.0, 5.5, true);
                }
                let mid_hit_x = bx_hit + bw * 0.5;
                content_hits.push((Frect::new(mid_hit_x - 62.0, ty - 15.0, 34.0, 30.0), HitZone::MediaPrev));
                content_hits.push((
                    Frect::new(mid_hit_x - 16.0, ty - 16.0, 32.0, 32.0),
                    if has_media { HitZone::MediaPlayPause } else { HitZone::QuickPlayPause },
                ));
                content_hits.push((
                    Frect::new(mid_hit_x + 28.0, ty - 15.0, 34.0, 30.0),
                    if has_media { HitZone::MediaNext } else { HitZone::QuickNext },
                ));

                let spk_r = Frect::new(bx + bw - 24.0, ty - 12.0, 24.0, 24.0);
                unsafe {
                    brush.SetColor(&rgb_c(ink_rgb, if ctx.volume_muted { 0.42 } else { 0.90 } * exp_a));
                    draw_icon_speaker(factory, rt, brush, spk_r.x + 12.0, spk_r.y + 12.0, ctx.volume_muted);
                }
                content_hits.push((Frect::new(bx_hit + bw - 24.0, ty - 12.0, 24.0, 24.0), HitZone::VolumeIcon));
                if ctx.vol_slider_p > 0.02 {
                    let full_vw = 88.0f32;
                    let vw = (full_vw * ctx.vol_slider_p.clamp(0.0, 1.0)).max(8.0);
                    let vx1 = spk_r.x - 6.0;
                    let vx0 = vx1 - vw;
                    let fw = (vw * (ctx.vol_fill_p / 100.0).clamp(0.0, 1.0))
                        .max(if ctx.vol_fill_p > 0.5 { 6.0 } else { 0.0 });
                    let va = exp_a * ctx.vol_slider_p.clamp(0.0, 1.0);
                    unsafe {
                        brush.SetColor(&rgb_c(chip_bg, 0.16 * va));
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: vx0, top: ty - 6.0, right: vx1, bottom: ty + 6.0 }, radiusX: 6.0, radiusY: 6.0 },
                            brush,
                        );
                        brush.SetColor(&rgb_c(ink_rgb, 0.92 * va));
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: vx0, top: ty - 6.0, right: (vx0 + fw).min(vx1), bottom: ty + 6.0 }, radiusX: 6.0, radiusY: 6.0 },
                            brush,
                        );
                    }
                    let hx1 = bx_hit + bw - 30.0;
                    let hx0 = hx1 - full_vw;
                    if ctx.vol_slider_p > 0.35 {
                        content_hits.push((Frect::new(hx0 - 4.0, ty - 12.0, full_vw + 10.0, 24.0), HitZone::VolumeSlider(hx0, hx1)));
                    }
                }
            }
            NotchPage::Shelf => {
                if !ctx.shelf_items.is_empty() {
                    let clr_r = Frect::new(bx + bw - 56.0, by - 2.0, 56.0, 18.0);
                    text("Clear all", clr_r, 9.0, true, 2, if ctx.hover_zone == HitZone::ShelfClearAll { 0xFF7B88 } else { sub_rgb }, if ctx.hover_zone == HitZone::ShelfClearAll { 0.98 } else { 0.72 });
                    content_hits.push((Frect::new(bx_hit + bw - 56.0, by - 2.0, 56.0, 18.0), HitZone::ShelfClearAll));
                }
                let drop_r = Frect::new(bx, by + 20.0, bw, bh - 24.0);
                if ctx.shelf_items.is_empty() {
                    unsafe {
                        if let Ok(dash) = factory.CreateStrokeStyle(
                            &D2D1_STROKE_STYLE_PROPERTIES { dashStyle: D2D1_DASH_STYLE_DASH, ..Default::default() },
                            None,
                        ) {
                            brush.SetColor(&rgb_c(ink_rgb, 0.18 * exp_a));
                            rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: drop_r.d2d(), radiusX: 14.0, radiusY: 14.0 }, brush, 1.0, Some(&dash));
                        }
                        brush.SetColor(&rgb_c(ink_rgb, 0.74 * exp_a));
                        draw_page_icon(factory, rt, brush, NotchPage::Shelf, drop_r.x + drop_r.w * 0.5, drop_r.y + 30.0);
                    }
                    text("Drop files here to pin", Frect::new(drop_r.x, drop_r.y + 46.0, drop_r.w, 20.0), 11.2, true, 1, ink_rgb, 0.92);
                    text("Click opens · Right-click reveals in Explorer", Frect::new(drop_r.x, drop_r.y + 66.0, drop_r.w, 16.0), 9.0, false, 1, sub_rgb, 0.72);
                } else {
                    let shown = ctx.shelf_items.len().min(MAX_VISIBLE_SHELF);
                    let gap = 8.0;
                    let cw = (bw - gap * (MAX_VISIBLE_SHELF as f32 - 1.0)) / MAX_VISIBLE_SHELF as f32;
                    for (i, item) in ctx.shelf_items.iter().take(shown).enumerate() {
                        let cr = Frect::new(bx + i as f32 * (cw + gap), by + 22.0, cw, 92.0);
                        let hov = ctx.hover_zone == HitZone::ShelfOpen(i) || ctx.hover_zone == HitZone::ShelfRemove(i);
                        unsafe {
                            if hov {
                                brush.SetColor(&rgb_c(chip_bg, 0.10 * exp_a));
                                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr.d2d(), radiusX: 12.0, radiusY: 12.0 }, brush);
                            }
                            let ic_r = Frect::new(cr.x + (cr.w - 38.0) * 0.5, cr.y + 12.0, 38.0, 38.0);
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
                                brush.SetColor(&rgb_c(glow_rgb, 0.72 * exp_a));
                                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: ic_r.d2d(), radiusX: 8.0, radiusY: 8.0 }, brush);
                            }
                        }
                        text(&item.name, Frect::new(cr.x + 4.0, cr.y + 56.0, cr.w - 8.0, 16.0), 8.6, true, 1, ink_rgb, 0.92);
                        text(&item.size_label, Frect::new(cr.x + 4.0, cr.y + 72.0, cr.w - 8.0, 14.0), 7.8, false, 1, sub_rgb, 0.72);
                        let hr = Frect::new(bx_hit + i as f32 * (cw + gap), by + 22.0, cw, 92.0);
                        content_hits.push((hr, HitZone::ShelfOpen(i)));
                        if hov {
                            let xr = Frect::new(cr.x + cr.w - 18.0, cr.y + 2.0, 16.0, 16.0);
                            unsafe {
                                brush.SetColor(&rgb_c(0x000000, 0.65 * exp_a));
                                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2::new(xr.x + 8.0, xr.y + 8.0), radiusX: 7.0, radiusY: 7.0 }, brush);
                            }
                            text("×", xr, 9.5, true, 1, 0xFFFFFF, 0.96);
                            content_hits.push((Frect::new(hr.x + hr.w - 18.0, hr.y + 2.0, 16.0, 16.0), HitZone::ShelfRemove(i)));
                        }
                    }
                }
            }
            NotchPage::Focus => {
                let ring_cx = bx + 54.0;
                let ring_cy = by + 54.0;
                let ratio = ctx.timer_rem.map_or(0.0, |rem| (rem.as_secs_f32() / ctx.timer_total_secs.max(1) as f32).clamp(0.0, 1.0));
                unsafe {
                    draw_ring(factory, rt, brush, ring_cx, ring_cy, 38.0, 4.0, if ctx.timer_rem.is_some() { ratio } else { 1.0 }, glow_rgb, ink_rgb, exp_a);
                }
                let t_label = ctx.timer_rem.map_or_else(|| "25:00".into(), format_timer_mmss);
                text(&t_label, Frect::new(ring_cx - 32.0, ring_cy - 12.0, 64.0, 24.0), 15.0, true, 1, ink_rgb, 0.98);
                let st_lbl = if ctx.timer_running { "Running" } else if ctx.timer_rem.is_some() { "Paused" } else { "Focus" };
                text(st_lbl, Frect::new(ring_cx - 30.0, ring_cy + 10.0, 60.0, 14.0), 8.2, false, 1, sub_rgb, 0.72);

                // Clean borderless whisper duration triggers
                for (i, mins) in [15u32, 25, 45].into_iter().enumerate() {
                    let cr = Frect::new(bx + 4.0 + i as f32 * 40.0, by + 102.0, 36.0, 20.0);
                    let hov = ctx.hover_zone == HitZone::TimerPreset(mins);
                    if hov {
                        unsafe {
                            brush.SetColor(&rgb_c(chip_bg, 0.14 * exp_a));
                            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr.d2d(), radiusX: 10.0, radiusY: 10.0 }, brush);
                        }
                    }
                    text(&format!("{mins}m"), cr, 9.0, hov, 1, if hov { ink_rgb } else { sub_rgb }, if hov { 0.98 } else { 0.80 });
                    content_hits.push((Frect::new(bx_hit + 4.0 + i as f32 * 40.0, by + 102.0, 36.0, 20.0), HitZone::TimerPreset(mins)));
                }
                if ctx.timer_rem.is_some() {
                    for (dy, lbl, z) in [
                        (30.0, if ctx.timer_running { "Pause" } else { "Resume" }, HitZone::TimerTogglePause),
                        (56.0, "Reset", HitZone::TimerReset),
                    ] {
                        let zr = Frect::new(bx + 112.0, by + dy, 54.0, 20.0);
                        let hov = ctx.hover_zone == z;
                        if hov {
                            unsafe {
                                brush.SetColor(&rgb_c(chip_bg, 0.14 * exp_a));
                                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: zr.d2d(), radiusX: 10.0, radiusY: 10.0 }, brush);
                            }
                        }
                        text(lbl, zr, 9.0, true, 1, ink_rgb, if hov { 0.98 } else { 0.82 });
                        content_hits.push((Frect::new(bx_hit + 112.0, by + dy, 54.0, 20.0), z));
                    }
                }
                let rx = bx + 190.0;
                let rx_hit = bx_hit + 190.0;
                let rw = bw - 190.0;
                unsafe {
                    brush.SetColor(&rgb_c(ink_rgb, 0.10 * exp_a));
                    rt.DrawLine(Vector2::new(rx - 14.0, by + 10.0), Vector2::new(rx - 14.0, by + 116.0), brush, 0.8, None);
                }
                text("TODAY'S GOALS", Frect::new(rx, by + 10.0, rw - 72.0, 14.0), 8.2, true, 0, sub_rgb, 0.72);
                text(&format!("{} done", ctx.sessions_done), Frect::new(rx + rw - 72.0, by + 10.0, 72.0, 14.0), 8.2, true, 2, glow_rgb, 0.92);
                for (i, goal) in DEFAULT_GOALS.into_iter().enumerate() {
                    let done = ctx.goals_done[i];
                    let gy = by + 34.0 + i as f32 * 28.0;
                    let gr = Frect::new(rx, gy, rw, 22.0);
                    let hov = ctx.hover_zone == HitZone::GoalToggle(i);
                    unsafe {
                        if hov {
                            brush.SetColor(&rgb_c(chip_bg, 0.08 * exp_a));
                            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: gr.d2d(), radiusX: 7.0, radiusY: 7.0 }, brush);
                        }
                        brush.SetColor(&rgb_c(if done { glow_rgb } else { ink_rgb }, (if done { 0.95 } else { 0.34 }) * exp_a));
                        let circ = D2D1_ELLIPSE { point: Vector2::new(gr.x + 9.0, gr.y + 11.0), radiusX: 5.5, radiusY: 5.5 };
                        if done { rt.FillEllipse(&circ, brush); } else { rt.DrawEllipse(&circ, brush, 1.2, None); }
                    }
                    text(goal, Frect::new(gr.x + 22.0, gr.y, gr.w - 24.0, gr.h), 10.5, done, 0, if done { sub_rgb } else { ink_rgb }, if done { 0.56 } else { 0.94 });
                    content_hits.push((Frect::new(rx_hit, gy, rw, 22.0), HitZone::GoalToggle(i)));
                }
            }
            NotchPage::Controls => {
                // Apple Control Center capsule sliders (h=28, r=14, embedded icon left + % readout right!)
                let mut capsule_slider = |sy: f32, pct: u8, fill_pct: f32, muted: bool, is_vol: bool| {
                    let ch = 28.0;
                    let cap_r = Frect::new(bx, sy, bw, ch);
                    let fill_w = (bw * (fill_pct / 100.0).clamp(0.0, 1.0)).max(ch);
                    unsafe {
                        brush.SetColor(&rgb_c(chip_bg, 0.14 * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cap_r.d2d(), radiusX: 14.0, radiusY: 14.0 }, brush);
                        let fill_col = if muted {
                            0x3A3E48
                        } else if ctx.light_mode {
                            0x14171D
                        } else {
                            0xF4F6FA
                        };
                        brush.SetColor(&rgb_c(fill_col, (if muted { 0.55 } else { 0.92 }) * exp_a));
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F { left: bx, top: sy, right: (bx + fill_w).min(bx + bw), bottom: sy + ch },
                                radiusX: 14.0,
                                radiusY: 14.0,
                            },
                            brush,
                        );
                        let ic_col = if muted { 0xEAECEF } else if ctx.light_mode { 0xF5F7FC } else { 0x101218 };
                        brush.SetColor(&rgb_c(ic_col, 0.92 * exp_a));
                        if is_vol {
                            draw_icon_speaker(factory, rt, brush, bx + 16.0, sy + ch * 0.5, muted);
                        } else {
                            draw_icon_sun(rt, brush, bx + 16.0, sy + ch * 0.5);
                        }
                    }
                    let txt_col = if pct >= 88 && !muted {
                        if ctx.light_mode { 0xF5F7FC } else { 0x101218 }
                    } else {
                        ink_rgb
                    };
                    text(&format!("{pct}%"), Frect::new(bx + bw - 48.0, sy, 36.0, ch), 9.8, true, 2, txt_col, 0.90);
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
                    cur_y += 38.0;
                }
                if ctx.settings.show_volume {
                    capsule_slider(cur_y, ctx.volume_pct, ctx.vol_fill_p, ctx.volume_muted, true);
                    cur_y += 38.0;
                }
                if !ctx.settings.show_brightness && !ctx.settings.show_volume {
                    text("Sliders hidden in Studio", Frect::new(bx, cur_y + 6.0, bw, 20.0), 9.4, false, 1, sub_rgb, 0.70);
                    cur_y += 38.0;
                }
                if ctx.settings.show_quick_actions {
                    let row_y = (cur_y + 2.0).min(by + 84.0);
                    let actions: [(&str, HitZone, u8); 5] = [
                        (if ctx.wallpaper_playing { "Pause" } else { "Play" }, HitZone::QuickPlayPause, 0),
                        ("Next", HitZone::QuickNext, 1),
                        ("Lock", HitZone::QuickLock, 2),
                        ("Shot", HitZone::QuickShot, 3),
                        ("Studio", HitZone::QuickStudio, 4),
                    ];
                    let gap = 6.0;
                    let cw = (bw - gap * 4.0) / 5.0;
                    for (i, (lbl, z, kind)) in actions.into_iter().enumerate() {
                        let cr = Frect::new(bx + i as f32 * (cw + gap), row_y, cw, 38.0);
                        let hov = ctx.hover_zone == z;
                        unsafe {
                            if hov {
                                brush.SetColor(&rgb_c(chip_bg, 0.14 * exp_a));
                                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr.d2d(), radiusX: 11.0, radiusY: 11.0 }, brush);
                            }
                            brush.SetColor(&rgb_c(ink_rgb, (if hov { 0.98 } else { 0.78 }) * exp_a));
                            let icx = cr.x + cr.w * 0.5;
                            let icy = cr.y + 13.0;
                            match kind {
                                0 => {
                                    if ctx.wallpaper_playing { draw_icon_pause(rt, brush, icx, icy, 4.2); }
                                    else { draw_icon_play(factory, rt, brush, icx, icy, 4.5); }
                                }
                                1 => draw_icon_skip(factory, rt, brush, icx, icy, 4.4, true),
                                2 => {
                                    rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: icx - 4.0, top: icy - 1.0, right: icx + 4.0, bottom: icy + 4.6 }, radiusX: 1.2, radiusY: 1.2 }, brush, 1.15, None);
                                    rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(icx, icy - 3.0), radiusX: 2.3, radiusY: 2.3 }, brush, 1.1, None);
                                }
                                3 => {
                                    rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: icx - 5.0, top: icy - 3.6, right: icx + 5.0, bottom: icy + 3.6 }, radiusX: 1.4, radiusY: 1.4 }, brush, 1.15, None);
                                    rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2::new(icx, icy), radiusX: 1.8, radiusY: 1.8 }, brush, 1.1, None);
                                }
                                _ => {
                                    for (dx, dy) in [(-2.6f32, -2.6f32), (2.6, -2.6), (-2.6, 2.6), (2.6, 2.6)] {
                                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: icx + dx - 1.8, top: icy + dy - 1.8, right: icx + dx + 1.8, bottom: icy + dy + 1.8 }, radiusX: 0.7, radiusY: 0.7 }, brush);
                                    }
                                }
                            }
                        }
                        text(lbl, Frect::new(cr.x, cr.y + 22.0, cr.w, 14.0), 8.2, hov, 1, if hov { ink_rgb } else { sub_rgb }, if hov { 0.96 } else { 0.78 });
                        content_hits.push((Frect::new(bx_hit + i as f32 * (cw + gap), row_y, cw, 38.0), z));
                    }
                }
            }
            NotchPage::System => {
                // Zero-box precision instrument readout + full-width gradient sparkline.
                let cols: [(&str, String, f32, u32); 4] = [
                    ("CPU", format!("{:.0}%", ctx.telemetry.cpu_pct), ctx.telemetry.cpu_pct / 100.0, glow_rgb),
                    ("GPU", if ctx.telemetry.gpu_available { format!("{:.0}%", ctx.telemetry.gpu_pct) } else { "—".into() }, ctx.telemetry.gpu_pct / 100.0, 0xA86BFF),
                    ("RAM", format!("{:.0}%", ctx.telemetry.ram_pct), ctx.telemetry.ram_pct / 100.0, 0x38D9FF),
                    ("NET ↓", format_bytes_short(ctx.telemetry.net_down_bps as u64), (ctx.telemetry.net_down_bps / 5_000_000.0) as f32, 0x2CE69B),
                ];
                let gap = 16.0;
                let cw = (bw - gap * 3.0) / 4.0;
                for (i, (lbl, val, ratio, col)) in cols.into_iter().enumerate() {
                    let cx0 = bx + i as f32 * (cw + gap);
                    text(lbl, Frect::new(cx0, by + 6.0, cw, 14.0), 8.4, true, 0, sub_rgb, 0.76);
                    text(&val, Frect::new(cx0, by + 20.0, cw, 28.0), 17.5, true, 0, ink_rgb, 0.98);
                    unsafe {
                        brush.SetColor(&rgb_c(chip_bg, 0.14 * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: cx0, top: by + 52.0, right: cx0 + cw, bottom: by + 55.0 }, radiusX: 1.5, radiusY: 1.5 }, brush);
                        brush.SetColor(&rgb_c(col, 0.94 * exp_a));
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: cx0, top: by + 52.0, right: cx0 + (cw * ratio.clamp(0.05, 1.0)), bottom: by + 55.0 }, radiusX: 1.5, radiusY: 1.5 }, brush);
                    }
                }
                // Frameless full-width CPU history curve with soft vertical gradient fill.
                let sp_top = by + 72.0;
                let sp_bot = by + 118.0;
                text("CPU ACTIVITY", Frect::new(bx, by + 66.0, 96.0, 12.0), 7.6, true, 0, sub_rgb, 0.56);
                unsafe {
                    brush.SetColor(&rgb_c(ink_rgb, 0.08 * exp_a));
                    rt.DrawLine(Vector2::new(bx, sp_bot), Vector2::new(bx + bw, sp_bot), brush, 0.8, None);
                    if ctx.cpu_history.len() >= 2 {
                        let min_v = ctx.cpu_history.iter().copied().fold(100.0f32, f32::min);
                        let max_v = ctx.cpu_history.iter().copied().fold(0.0f32, f32::max);
                        let span = (max_v - min_v).max(20.0);
                        let base_v = (min_v - 4.0).max(0.0);
                        let step = bw / (ctx.cpu_history.len() - 1) as f32;
                        if let Ok(line_g) = factory.CreatePathGeometry() {
                            if let Ok(area_g) = factory.CreatePathGeometry() {
                                if let (Ok(ls), Ok(ars)) = (line_g.Open(), area_g.Open()) {
                                    for (idx, &v) in ctx.cpu_history.iter().enumerate() {
                                        let px = bx + idx as f32 * step;
                                        let norm = ((v - base_v) / span).clamp(0.0, 1.0);
                                        let py = sp_bot - 2.0 - norm * (sp_bot - sp_top - 4.0);
                                        if idx == 0 {
                                            ls.BeginFigure(Vector2::new(px, py), D2D1_FIGURE_BEGIN_HOLLOW);
                                            ars.BeginFigure(Vector2::new(px, sp_bot), D2D1_FIGURE_BEGIN_FILLED);
                                            ars.AddLine(Vector2::new(px, py));
                                        } else {
                                            ls.AddLine(Vector2::new(px, py));
                                            ars.AddLine(Vector2::new(px, py));
                                        }
                                    }
                                    ars.AddLine(Vector2::new(bx + bw, sp_bot));
                                    ars.EndFigure(D2D1_FIGURE_END_CLOSED);
                                    ls.EndFigure(D2D1_FIGURE_END_OPEN);
                                    if ars.Close().is_ok() {
                                        if let Some(gb) = vgrad_brush(
                                            rt, sp_top, sp_bot,
                                            &[(0.0, rgb_c(glow_rgb, 0.24 * exp_a)), (1.0, rgb_c(glow_rgb, 0.0))],
                                        ) {
                                            let b: ID2D1Brush = gb.into();
                                            rt.FillGeometry(&area_g, &b, None);
                                        }
                                    }
                                    if ls.Close().is_ok() {
                                        brush.SetColor(&rgb_c(glow_rgb, 0.96 * exp_a));
                                        rt.DrawGeometry(&line_g, brush, 1.75, None);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if push_expanded_hits {
            hits.extend(content_hits);
        }

        // Smooth morphing bottom page switcher (`dots_p`: 0 = minimal dots, 1 = floating 5-icon capsule)
        let pages = [
            NotchPage::Media,
            NotchPage::Shelf,
            NotchPage::Focus,
            NotchPage::Controls,
            NotchPage::System,
        ];
        let dots_y = rect.y + rect.h - 14.0;
        let mid_x = rect.x + rect.w * 0.5;
        let dp = ctx.dots_p.clamp(0.0, 1.0);
        if dp > 0.04 {
            let pw = 66.0 + (132.0 - 66.0) * dp;
            let ph = 8.0 + (20.0 - 8.0) * dp;
            let pill_r = Frect::new(mid_x - pw * 0.5, dots_y - ph * 0.5, pw, ph);
            unsafe {
                brush.SetColor(&rgb_c(if ctx.light_mode { 0xFFFFFF } else { 0x0C0E14 }, 0.86 * dp * exp_a));
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: pill_r.d2d(), radiusX: ph * 0.5, radiusY: ph * 0.5 }, brush);
                brush.SetColor(&rgb_c(glow_rgb, 0.36 * dp * exp_a));
                rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: pill_r.d2d(), radiusX: ph * 0.5, radiusY: ph * 0.5 }, brush, 0.9, None);
            }
            if dp > 0.25 {
                let icon_a = ((dp - 0.25) / 0.75).clamp(0.0, 1.0) * exp_a;
                let base_x = mid_x - 66.0;
                for (i, pg) in pages.into_iter().enumerate() {
                    let zr = Frect::new(base_x + 8.0 + i as f32 * 24.0, dots_y - 9.0, 20.0, 18.0);
                    unsafe {
                        brush.SetColor(&rgb_c(if ctx.page == pg { glow_rgb } else { ink_rgb }, (if ctx.page == pg { 0.98 } else { 0.72 }) * icon_a));
                        draw_page_icon(factory, rt, brush, pg, zr.x + 10.0, zr.y + 9.0);
                    }
                    if push_expanded_hits && dp > 0.5 {
                        hits.push((zr, HitZone::PageSelect(pg)));
                    }
                }
            }
        }
        if dp < 0.7 {
            let dot_a = (1.0 - dp / 0.7).clamp(0.0, 1.0) * exp_a;
            for (i, pg) in pages.into_iter().enumerate() {
                let active = ctx.page == pg;
                let dx = mid_x - 24.0 + i as f32 * 12.0;
                unsafe {
                    brush.SetColor(&rgb_c(if active { glow_rgb } else { ink_rgb }, (if active { 0.96 } else { 0.32 }) * dot_a));
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: dx - if active { 6.0 } else { 2.2 },
                                top: dots_y - 2.2,
                                right: dx + if active { 6.0 } else { 2.2 },
                                bottom: dots_y + 2.2,
                            },
                            radiusX: 2.2, radiusY: 2.2,
                        },
                        brush,
                    );
                }
            }
            if push_expanded_hits && dp <= 0.5 {
                hits.push((Frect::new(mid_x - 42.0, dots_y - 10.0, 84.0, 20.0), HitZone::PageDotsHover));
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

#[allow(clippy::too_many_arguments)]
fn paint_full_bar(
    factory: &ID2D1Factory,
    dwrite: &IDWriteFactory,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1DCRenderTarget,
    brush: &ID2D1SolidColorBrush,
    fmt_cache: &mut HashMap<(i32, bool, i32), IDWriteTextFormat>,
    dc: HDC,
    px_w: i32,
    px_h: i32,
    scale: f32,
    w: f32,
    h: f32,
    settings: &TopBarSettings,
    media: &MediaSessionInfo,
    timer_rem: Option<Duration>,
    brightness_pct: u8,
    volume_pct: u8,
    volume_muted: bool,
    battery_pct: Option<u8>,
    clock_text: &str,
    wallpaper_playing: bool,
    glow_rgb: u32,
    light_mode: bool,
    hover_zone: HitZone,
) -> Vec<(Frect, HitZone)> {
    let mut hits = Vec::new();
    let bind_rect = RECT { left: 0, top: 0, right: px_w, bottom: px_h };
    if !d2d_shared::prepare_dc_target(rt, dc, &bind_rect, scale) {
        return hits;
    }
    let Ok(rt_base) = rt.cast::<ID2D1RenderTarget>() else {
        return hits;
    };
    let ink_rgb = if light_mode { 0x14171D } else { 0xF5F7FC };
    let sub_rgb = if light_mode { 0x4A5260 } else { 0xC0C8D4 };
    unsafe {
        rt_base.BeginDraw();
        rt_base.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        rt_base.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        rt_base.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let op = f32::from(settings.opacity.min(100)) / 100.0;
        let bg = if light_mode {
            rgb_c(0xEDF1F7, (0.78 + 0.14 * op).min(0.94))
        } else if settings.surface == "obsidian" {
            mono(7, 0.96)
        } else if settings.surface == "clear" {
            mono(12, 0.25 + 0.25 * op)
        } else {
            rgb_c(blend_rgb(0x14161D, glow_rgb, 0.14), (0.74 + 0.20 * op).min(0.95))
        };
        brush.SetColor(&bg);
        rt_base.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, brush);
        brush.SetColor(&rgb_c(if settings.surface == "frame" { 0xFFFFFF } else { glow_rgb }, if settings.surface == "frame" { 0.80 } else { 0.30 }));
        rt_base.DrawLine(Vector2::new(0.0, h - 0.6), Vector2::new(w, h - 0.6), brush, 1.0, None);
    }

    let cy = h * 0.5;
    let mut text = |s: &str, frect: Frect, size: f32, bold: bool, align: i32, rgb: u32, alpha: f32| {
        if let Some(fmt) = get_cached_fmt(dwrite, fmt_cache, size, bold, align) {
            let wide: Vec<u16> = s.encode_utf16().collect();
            unsafe {
                brush.SetColor(&rgb_c(rgb, alpha));
                rt_base.DrawText(&wide, &fmt, &frect.d2d(), brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            }
        }
    };

    if settings.show_quick_actions {
        let mut lx = 12.0;
        for (lbl, zone) in [
            (if wallpaper_playing { "❚❚" } else { "▶" }, HitZone::QuickPlayPause),
            ("⏭", HitZone::QuickNext),
            ("Lock", HitZone::QuickLock),
            ("Shot", HitZone::QuickShot),
            ("Studio", HitZone::QuickStudio),
        ] {
            let zw = if lbl.len() > 3 { 40.0 } else { 24.0 };
            let zr = Frect::new(lx, 4.0, zw, h - 8.0);
            if hover_zone == zone {
                unsafe {
                    brush.SetColor(&rgb_c(ink_rgb, 0.14));
                    rt_base.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: zr.d2d(), radiusX: 6.0, radiusY: 6.0 }, brush);
                }
            }
            text(lbl, zr, 9.6, false, 1, ink_rgb, 0.90);
            hits.push((zr, zone));
            lx += zw + 4.0;
        }
    }

    let mid_x = w * 0.5;
    if let Some(rem) = timer_rem {
        text(&format_timer_mmss(rem), Frect::new(mid_x - 60.0, 0.0, 120.0, h), 11.0, true, 1, ink_rgb, 0.96);
    } else if settings.show_media && !media.title.is_empty() {
        let m_lbl = if media.artist.is_empty() { media.title.clone() } else { format!("{} — {}", media.title, media.artist) };
        text(&m_lbl, Frect::new(mid_x - 190.0, 0.0, 380.0, h), 10.2, true, 1, ink_rgb, 0.92);
        let pr = Frect::new(mid_x - 224.0, 4.0, 26.0, h - 8.0);
        unsafe {
            brush.SetColor(&rgb_c(ink_rgb, 0.90));
            if media.playing {
                draw_icon_pause(&rt_base, brush, pr.x + 13.0, cy, 4.6);
            } else {
                draw_icon_play(factory, &rt_base, brush, pr.x + 13.0, cy, 5.0);
            }
        }
        hits.push((pr, HitZone::MediaPlayPause));
    }

    let mut rx = w - 14.0;
    if settings.show_clock {
        rx -= 52.0;
        text(clock_text, Frect::new(rx, 0.0, 52.0, h), 11.0, true, 2, ink_rgb, 0.96);
    }
    if settings.show_battery {
        if let Some(pct) = battery_pct {
            rx -= 56.0;
            unsafe {
                brush.SetColor(&rgb_c(ink_rgb, 0.88));
                draw_icon_battery(&rt_base, brush, rx, cy, pct);
            }
            text(&format!("{pct}%"), Frect::new(rx + 18.0, 0.0, 34.0, h), 9.6, false, 0, sub_rgb, 0.88);
        }
    }
    if settings.show_volume {
        rx -= 84.0;
        let vx0 = rx + 18.0;
        let vx1 = rx + 76.0;
        unsafe {
            brush.SetColor(&rgb_c(ink_rgb, 0.88));
            draw_icon_speaker(factory, &rt_base, brush, rx + 8.0, cy, volume_muted);
            brush.SetColor(&rgb_c(ink_rgb, 0.22));
            rt_base.DrawLine(Vector2::new(vx0, cy), Vector2::new(vx1, cy), brush, 2.2, None);
            brush.SetColor(&rgb_c(ink_rgb, 0.95));
            rt_base.DrawLine(Vector2::new(vx0, cy), Vector2::new(vx0 + (vx1 - vx0) * f32::from(volume_pct.min(100)) / 100.0, cy), brush, 2.2, None);
        }
        hits.push((Frect::new(rx, 0.0, 16.0, h), HitZone::VolumeIcon));
        hits.push((Frect::new(vx0 - 2.0, 0.0, vx1 - vx0 + 4.0, h), HitZone::VolumeSlider(vx0, vx1)));
    }
    if settings.show_brightness {
        rx -= 86.0;
        let bx0 = rx + 18.0;
        let bx1 = rx + 76.0;
        unsafe {
            brush.SetColor(&rgb_c(ink_rgb, 0.88));
            draw_icon_sun(&rt_base, brush, rx + 8.0, cy);
            brush.SetColor(&rgb_c(ink_rgb, 0.22));
            rt_base.DrawLine(Vector2::new(bx0, cy), Vector2::new(bx1, cy), brush, 2.2, None);
            brush.SetColor(&rgb_c(ink_rgb, 0.95));
            rt_base.DrawLine(Vector2::new(bx0, cy), Vector2::new(bx0 + (bx1 - bx0) * f32::from(brightness_pct.min(100)) / 100.0, cy), brush, 2.2, None);
        }
        hits.push((Frect::new(bx0 - 2.0, 0.0, bx1 - bx0 + 4.0, h), HitZone::BrightnessSlider(bx0, bx1)));
    }

    unsafe {
        let _ = rt_base.EndDraw(None, None);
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
            push_event(BarEvent::MouseDown(mon, px * 96.0 / dpi, py * 96.0 / dpi));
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
            is_full_mode: false,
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
            is_full_mode: false,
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
        assert!(collapsed_iv <= Duration::from_millis(40));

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
    }

    #[test]
    fn comp_window_region_bounds_collapsed_and_auto_reveal_tightly() {
        let collapsed = Frect::new((CANVAS_W_DIP - 196.0) * 0.5, 0.0, 196.0, 32.0);
        let expanded = Frect::new((CANVAS_W_DIP - 520.0) * 0.5, 0.0, 520.0, 224.0);
        let r_col = compute_comp_rgn_px(
            "notch",
            IslandState::Idle,
            false,
            collapsed,
            expanded,
            CANVAS_W_DIP,
            1.0,
            CONCAVE_EAR_DIP,
            1.0,
            CANVAS_W_DIP as i32,
            CANVAS_H_DIP as i32,
            false,
        );
        assert!(r_col.right - r_col.left < 320, "collapsed width={}", r_col.right - r_col.left);
        assert!(r_col.bottom < 60, "collapsed height={}", r_col.bottom);

        let r_hidden = compute_comp_rgn_px(
            "auto-reveal",
            IslandState::Hidden,
            false,
            collapsed,
            expanded,
            CANVAS_W_DIP,
            1.0,
            CONCAVE_EAR_DIP,
            1.0,
            CANVAS_W_DIP as i32,
            CANVAS_H_DIP as i32,
            false,
        );
        assert!(r_hidden.bottom <= 20, "hidden strip height={}", r_hidden.bottom);

        let r_exp = compute_comp_rgn_px(
            "notch",
            IslandState::Expanded,
            false,
            expanded,
            expanded,
            CANVAS_W_DIP,
            1.0,
            CONCAVE_EAR_DIP,
            1.0,
            CANVAS_W_DIP as i32,
            CANVAS_H_DIP as i32,
            false,
        );
        assert!(r_exp.right - r_exp.left >= 520);
        assert!(r_exp.bottom >= 224);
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
                dots_p: 0.0,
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
            let dots = rect_of(&|z| z == HitZone::PageDotsHover);
            let overlaps = |a: Frect, b: Frect| {
                a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
            };
            for (name, other) in [
                ("prev", prev),
                ("play", play),
                ("vol_icon", vol_icon),
                ("vol_sld", vol_sld),
                ("dots", dots),
            ] {
                assert!(!overlaps(next, other), "scale={pct} next overlaps {name}");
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
            width_dip: 1920.0,
            canvas_w_dip: CANVAS_W_DIP,
            win_left: 0,
            win_top: 0,
            shown: false,
            hidden_for_fs: false,
            appbar_registered: false,
            last_appbar_h: 0,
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
        let r_bot = compute_comp_rgn_px(
            "island",
            IslandState::Idle,
            false,
            bot_rect,
            exp_rect,
            CANVAS_W_DIP,
            1.0,
            0.0,
            1.0,
            CANVAS_W_DIP as i32,
            CANVAS_H_DIP as i32,
            true,
        );
        assert!(r_bot.top > 200 && r_bot.bottom == CANVAS_H_DIP as i32);

        let shape_bot = HitShape {
            is_full_mode: false,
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
    fn cursor_eye_gaze_points_at_cursor_and_saturates_far_away() {
        let center = (500.0, 500.0);
        assert_eq!(cursor_eye_gaze(center, center), (0.0, 0.0));

        let (right_x, right_y) = cursor_eye_gaze(center, (900.0, 500.0));
        assert!((right_x - CURSOR_GAZE_RANGE_X).abs() < 0.01);
        assert!(right_y.abs() < 0.01);

        let (left_x, left_y) = cursor_eye_gaze(center, (100.0, 500.0));
        assert!((left_x + CURSOR_GAZE_RANGE_X).abs() < 0.01);
        assert!(left_y.abs() < 0.01);

        let (_, up_y) = cursor_eye_gaze(center, (500.0, 200.0));
        assert!((up_y + CURSOR_GAZE_RANGE_Y).abs() < 0.01);

        let (_, down_y) = cursor_eye_gaze(center, (500.0, 800.0));
        assert!((down_y - CURSOR_GAZE_RANGE_Y).abs() < 0.01);

        // Near the island the gaze is proportional, far away it stays inside the eye range.
        let (near_x, _) = cursor_eye_gaze(center, (590.0, 500.0));
        assert!(near_x > 1.5 && near_x < CURSOR_GAZE_RANGE_X);
        let (far_x, far_y) = cursor_eye_gaze(center, (5000.0, 5000.0));
        assert!(far_x.hypot(far_y) <= CURSOR_GAZE_RANGE_X + 0.01);
    }

    #[test]
    fn eye_cursor_tracker_tracks_movement_and_returns_to_idle_after_five_seconds() {
        let mut tracker = EyeCursorTracker::default();
        let start = Instant::now();

        // First sample sets the baseline.
        assert_eq!(tracker.observe((100, 100), start), EyeCursorEvent::None);
        assert!(!tracker.tracking);

        // Movement starts tracking.
        let moved = start + Duration::from_millis(250);
        assert_eq!(tracker.observe((140, 100), moved), EyeCursorEvent::Started);
        assert!(tracker.tracking);

        // Continued movement keeps tracking active.
        assert_eq!(
            tracker.observe((180, 120), moved + Duration::from_millis(50)),
            EyeCursorEvent::Moved
        );
        assert!(tracker.tracking);

        // A stationary cursor stays tracked for just under 5 seconds.
        let last_moved = moved + Duration::from_millis(50);
        assert_eq!(
            tracker.observe((180, 120), last_moved + Duration::from_millis(4999)),
            EyeCursorEvent::None
        );
        assert!(tracker.tracking);

        // After 5 seconds without movement, return to idle.
        assert_eq!(
            tracker.observe((180, 120), last_moved + CURSOR_IDLE_TIMEOUT),
            EyeCursorEvent::Idle
        );
        assert!(!tracker.tracking);

        // New movement starts tracking again.
        assert_eq!(
            tracker.observe((200, 120), last_moved + Duration::from_secs(6)),
            EyeCursorEvent::Started
        );
        assert!(tracker.tracking);
    }

    #[test]
    fn idle_moods_rotate_through_calm_curious_and_wink_after_tracking_stops() {
        let mut ctrl = TopBarController::new();
        ctrl.settings.mascot = "eyes".into();
        ctrl.battery_pct = Some(76);
        ctrl.battery_charging = false;
        ctrl.cached_idle_secs = 0;

        let mut tracker = EyeCursorTracker::default();
        let start = Instant::now();
        tracker.observe((100, 100), start);
        let moved = start + Duration::from_millis(250);
        assert_eq!(tracker.observe((140, 100), moved), EyeCursorEvent::Started);
        assert_eq!(
            tracker.observe((140, 100), moved + CURSOR_IDLE_TIMEOUT),
            EyeCursorEvent::Idle
        );
        assert!(!tracker.tracking);
        ctrl.eye_cursor = tracker;

        assert_eq!(ctrl.compute_mood(moved), MascotMood::Calm);
        let expected = [MascotMood::Curious, MascotMood::Wink, MascotMood::Calm];
        for mood in expected {
            ctrl.idle_variety_idx = next_idle_variety(ctrl.idle_variety_idx);
            assert_eq!(ctrl.compute_mood(moved), mood);
        }
    }
}
