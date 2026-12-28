//! True `fursonek/smooth`-style modular GPU telemetry micro-islands for the Smooth taskbar mode.
//!
//! Renders individual floating rounded glass pills (`[CPU chip + % + glowing wave]`,
//! `[RAM ring + % + GB]`, optional `[GPU ring]`, `[NET ↓↑]`, and `[Storage ring + GB free]`)
//! flanking the centered App Dock and System Tray with tight `8 DIP` gaps.
//!
//! Each group window (`Left`, `Right`) uses `WS_EX_NOREDIRECTIONBITMAP` + `Windows.UI.Composition`
//! (`comp_glass.rs` + `gpu_shared::acquire_primary_hardware()`):
//! - Layer 0 (`shadow_visual`): real 2-layer 3D floating elevation shadows (zero edge clipping)
//! - Layer 1 (`backdrop_visual`): live `HostBackdropBrush` (`GaussianBlur(22) + Saturation(1.55)`)
//!   clipped strictly to the pill interiors so the `8 DIP` gaps stay 100% crystal transparent
//! - Layer 2 (`ui_visual`): 2-stop vertical smoked-obsidian tint, specular top sheen, 1px
//!   accent-kissed luminous rim, crisp vector CPU chip + glowing Bezier wave, circular ring
//!   gauges, and DirectWrite typography.
//!
//! Automatically falls back to software D2D `UpdateLayeredWindow` if GPU Composition is unavailable.

use crate::comp_glass::{
    build_host_blur_brush, create_d2d_geometry_source, draw_smooth_pill_shadow,
    enable_host_backdrop_for_hwnd, smooth_obsidian_stops,
    smooth_rim_rgb, smooth_vivid_accent,
};
use crate::strings::to_wide;
use litewall_core::taskbar_hud::{format_rate_bytes, TaskbarHudSettings, TelemetrySample};
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::UI::Composition::{
    CompositionBrush, CompositionEffectFactory, CompositionGeometricClip,
    CompositionGraphicsDevice, CompositionPath, CompositionPathGeometry, Compositor,
    ContainerVisual, Desktop::DesktopWindowTarget, SpriteVisual,
};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN,
    D2D1_FILL_MODE_WINDING, D2D1_GRADIENT_STOP, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1DeviceContext, ID2D1Factory1, ID2D1Geometry,
    ID2D1RenderTarget, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PRIMITIVE_BLEND_COPY,
    D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    HDC, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindow, RegisterClassExW, SetWindowPos,
    UpdateLayeredWindow, GW_HWNDPREV, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, ULW_ALPHA,
    WM_NCHITTEST, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_numerics::{Matrix3x2, Vector2, Vector3};

const SMOOTH_HUD_CLASS: &str = "LiteWallSmoothHud";
const SMOOTH_HUD_FALLBACK_CLASS: &str = "LiteWallSmoothHudFallback";
pub(crate) const SMOOTH_GAP_DIP: f32 = 8.0;
const SHADOW_PAD_X_DIP: f32 = 12.0;
const SHADOW_PAD_TOP_DIP: f32 = 2.5;
const SHADOW_PAD_BOT_DIP: f32 = 6.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SmoothPillKind {
    CpuWave,
    RamRing,
    GpuRing,
    NetRate,
    StorageFree,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SmoothPillSpec {
    pub kind: SmoothPillKind,
    pub x_dip: f32,
    pub w_dip: f32,
}

pub(crate) fn smooth_pill_width(kind: SmoothPillKind, compact: bool) -> f32 {
    match (kind, compact) {
        (SmoothPillKind::CpuWave, false) => 140.0,
        (SmoothPillKind::CpuWave, true) => 102.0,
        (SmoothPillKind::RamRing, false) => 124.0,
        (SmoothPillKind::RamRing, true) => 84.0,
        (SmoothPillKind::GpuRing, false) => 94.0,
        (SmoothPillKind::GpuRing, true) => 76.0,
        (SmoothPillKind::NetRate, false) => 104.0,
        (SmoothPillKind::NetRate, true) => 88.0,
        (SmoothPillKind::StorageFree, false) => 118.0,
        (SmoothPillKind::StorageFree, true) => 94.0,
    }
}

/// Computes the exact horizontal pill list for the left group (CPU, RAM, optional GPU/NET)
/// and the optional right group (Storage free) inside the given DIP budgets.
pub(crate) fn compute_smooth_pill_specs(
    settings: &TaskbarHudSettings,
    avail_left_dip: f32,
    avail_right_dip: f32,
    has_storage: bool,
) -> (Vec<SmoothPillSpec>, Option<SmoothPillSpec>) {
    let mut left_candidates = Vec::with_capacity(4);
    if settings.show_cpu {
        left_candidates.push(SmoothPillKind::CpuWave);
    }
    if settings.show_ram {
        left_candidates.push(SmoothPillKind::RamRing);
    }
    if settings.show_gpu {
        left_candidates.push(SmoothPillKind::GpuRing);
    }
    if settings.show_net {
        left_candidates.push(SmoothPillKind::NetRate);
    }

    let mut left = Vec::with_capacity(left_candidates.len());
    let mut cursor = 0.0f32;
    for kind in left_candidates {
        let w = smooth_pill_width(kind, settings.compact);
        let needed = if left.is_empty() { w } else { SMOOTH_GAP_DIP + w };
        if cursor + needed <= avail_left_dip + 0.5 {
            if !left.is_empty() {
                cursor += SMOOTH_GAP_DIP;
            }
            left.push(SmoothPillSpec {
                kind,
                x_dip: cursor,
                w_dip: w,
            });
            cursor += w;
        }
    }

    let right_w = smooth_pill_width(SmoothPillKind::StorageFree, settings.compact);
    let right = if has_storage && avail_right_dip + 0.5 >= right_w {
        Some(SmoothPillSpec {
            kind: SmoothPillKind::StorageFree,
            x_dip: 0.0,
            w_dip: right_w,
        })
    } else {
        None
    };

    (left, right)
}

pub(crate) fn total_group_width(pills: &[SmoothPillSpec]) -> f32 {
    pills
        .last()
        .map_or(0.0, |p| p.x_dip + p.w_dip)
}

pub(crate) fn sample_drive_space(drive_pref: &str) -> Option<(u64, u64)> {
    let norm = litewall_core::taskbar_hud::normalize_ssd_drive(drive_pref);
    let drive = if norm != "all" {
        norm.clone()
    } else {
        std::env::var("SystemDrive")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "C:".into())
    };
    let root = if drive.ends_with('\\') {
        drive
    } else {
        format!("{drive}\\")
    };
    let w = to_wide(&root);
    let mut free_avail = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(w.as_ptr()),
            Some(&mut free_avail),
            Some(&mut total),
            Some(&mut total_free),
        )
    }
    .is_ok();
    if ok && total > 0 {
        Some((free_avail, total))
    } else if norm != "all" {
        sample_drive_space("all")
    } else {
        None
    }
}

fn format_gb(bytes: u64) -> String {
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 100.0 {
        format!("{gb:.0} GB")
    } else if gb >= 10.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{gb:.1}G")
    }
}

fn rgba(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: a.clamp(0.0, 1.0),
    }
}

unsafe fn vgrad(
    target: &ID2D1RenderTarget,
    y0: f32,
    y1: f32,
    stops: &[(f32, D2D1_COLOR_F)],
) -> Option<ID2D1Brush> {
    let raw: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
        .collect();
    let coll = target
        .CreateGradientStopCollection(&raw, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        .ok()?;
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: Vector2::new(0.0, y0),
        endPoint: Vector2::new(0.0, y1),
    };
    target
        .CreateLinearGradientBrush(&props, None, &coll)
        .ok()
        .map(Into::into)
}

unsafe fn draw_cpu_chip_icon(
    target: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    rgb: u32,
    alpha: f32,
) {
    let Ok(brush) = target.CreateSolidColorBrush(&rgba(rgb, alpha), None) else {
        return;
    };
    let half = 4.6f32;
    let body = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - half,
            top: cy - half,
            right: cx + half,
            bottom: cy + half,
        },
        radiusX: 1.4,
        radiusY: 1.4,
    };
    target.DrawRoundedRectangle(&body, &brush, 1.25, None);
    let core = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 1.9,
            top: cy - 1.9,
            right: cx + 1.9,
            bottom: cy + 1.9,
        },
        radiusX: 0.6,
        radiusY: 0.6,
    };
    target.FillRoundedRectangle(&core, &brush);
    for off in [-2.6f32, 0.0, 2.6] {
        target.DrawLine(
            Vector2::new(cx + off, cy - half),
            Vector2::new(cx + off, cy - half - 2.0),
            &brush,
            1.1,
            None,
        );
        target.DrawLine(
            Vector2::new(cx + off, cy + half),
            Vector2::new(cx + off, cy + half + 2.0),
            &brush,
            1.1,
            None,
        );
        target.DrawLine(
            Vector2::new(cx - half, cy + off),
            Vector2::new(cx - half - 2.0, cy + off),
            &brush,
            1.1,
            None,
        );
        target.DrawLine(
            Vector2::new(cx + half, cy + off),
            Vector2::new(cx + half + 2.0, cy + off),
            &brush,
            1.1,
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_ring_gauge(
    target: &ID2D1RenderTarget,
    factory: &ID2D1Factory1,
    stroke_style: Option<&ID2D1StrokeStyle>,
    cx: f32,
    cy: f32,
    radius: f32,
    stroke_w: f32,
    frac: f32,
    accent_rgb: u32,
) {
    let f = frac.clamp(0.0, 1.0);
    if let Ok(track) = target.CreateSolidColorBrush(&rgba(0xFFFFFF, 0.13), None) {
        let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
            point: Vector2::new(cx, cy),
            radiusX: radius,
            radiusY: radius,
        };
        target.DrawEllipse(&ell, &track, stroke_w, None);
    }
    if f <= 0.01 {
        return;
    }
    let start_ang = -std::f32::consts::FRAC_PI_2;
    let sweep = (f.min(0.996)) * std::f32::consts::TAU;
    let end_ang = start_ang + sweep;
    let p0 = Vector2::new(cx + start_ang.cos() * radius, cy + start_ang.sin() * radius);
    let p1 = Vector2::new(cx + end_ang.cos() * radius, cy + end_ang.sin() * radius);
    let Ok(geo) = factory.CreatePathGeometry() else {
        return;
    };
    let Ok(sink) = geo.Open() else {
        return;
    };
    sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: p1,
        size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
            width: radius,
            height: radius,
        },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: if sweep > std::f32::consts::PI {
            D2D1_ARC_SIZE_LARGE
        } else {
            D2D1_ARC_SIZE_SMALL
        },
    });
    sink.EndFigure(D2D1_FIGURE_END_OPEN);
    let _ = sink.Close();
    if let Ok(aura) = target.CreateSolidColorBrush(&rgba(accent_rgb, 0.24), None) {
        target.DrawGeometry(&geo, &aura, stroke_w + 2.4, stroke_style);
    }
    if let Ok(fg) = target.CreateSolidColorBrush(&rgba(accent_rgb, 0.98), None) {
        target.DrawGeometry(&geo, &fg, stroke_w, stroke_style);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_glowing_wave(
    target: &ID2D1RenderTarget,
    factory: &ID2D1Factory1,
    stroke_style: Option<&ID2D1StrokeStyle>,
    x0: f32,
    y0: f32,
    w: f32,
    h: f32,
    samples: &VecDeque<f32>,
    accent_rgb: u32,
) {
    let pts: Vec<Vector2> = if samples.len() >= 2 {
        let n = samples.len();
        samples
            .iter()
            .enumerate()
            .map(|(i, &val)| {
                let t = i as f32 / (n - 1) as f32;
                let v = (val / 100.0).clamp(0.04, 0.96);
                Vector2::new(x0 + t * w, y0 + h - v * h)
            })
            .collect()
    } else {
        vec![
            Vector2::new(x0, y0 + h * 0.62),
            Vector2::new(x0 + w * 0.35, y0 + h * 0.56),
            Vector2::new(x0 + w * 0.70, y0 + h * 0.60),
            Vector2::new(x0 + w, y0 + h * 0.52),
        ]
    };
    let Ok(geo) = factory.CreatePathGeometry() else {
        return;
    };
    let Ok(sink) = geo.Open() else {
        return;
    };
    sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_HOLLOW);
    for i in 0..(pts.len() - 1) {
        let p0 = if i > 0 { pts[i - 1] } else { pts[0] };
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = if i + 2 < pts.len() { pts[i + 2] } else { p2 };
        let c1 = Vector2::new(
            p1.X + (p2.X - p0.X) / 6.0,
            (p1.Y + (p2.Y - p0.Y) / 6.0).clamp(y0, y0 + h),
        );
        let c2 = Vector2::new(
            p2.X - (p3.X - p1.X) / 6.0,
            (p2.Y - (p3.Y - p1.Y) / 6.0).clamp(y0, y0 + h),
        );
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: c1,
            point2: c2,
            point3: p2,
        });
    }
    sink.EndFigure(D2D1_FIGURE_END_OPEN);
    let _ = sink.Close();
    if let Ok(aura) = target.CreateSolidColorBrush(&rgba(accent_rgb, 0.26), None) {
        target.DrawGeometry(&geo, &aura, 4.2, stroke_style);
    }
    if let Ok(fg) = target.CreateSolidColorBrush(&rgba(accent_rgb, 0.98), None) {
        target.DrawGeometry(&geo, &fg, 1.65, stroke_style);
    }
}

struct SmoothFonts {
    dwrite: IDWriteFactory,
    formats: HashMap<(i32, u8, bool), IDWriteTextFormat>,
}

impl SmoothFonts {
    fn new() -> Option<Self> {
        let dwrite = crate::d2d_shared::dwrite_factory()?;
        Some(Self {
            dwrite,
            formats: HashMap::new(),
        })
    }

    fn get(&mut self, size: f32, weight: u8, centered: bool) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0).round() as i32, weight, centered);
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        let fam = to_wide("Segoe UI Variable Text");
        let loc = to_wide("en-US");
        let w = match weight {
            2 => DWRITE_FONT_WEIGHT_BOLD,
            1 => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            _ => DWRITE_FONT_WEIGHT_NORMAL,
        };
        let fmt = unsafe {
            self.dwrite.CreateTextFormat(
                PCWSTR(fam.as_ptr()),
                None,
                w,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(loc.as_ptr()),
            )
        }
        .ok()?;
        unsafe {
            let _ = fmt.SetTextAlignment(if centered {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            });
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        self.formats.insert(key, fmt.clone());
        Some(fmt)
    }
}

struct SmoothDrawData<'a> {
    sample: &'a TelemetrySample,
    settings: &'a TaskbarHudSettings,
    cpu_history: &'a VecDeque<f32>,
    storage: Option<(u64, u64)>,
    adaptive_tint_rgb: u32,
    adaptive_frost: bool,
    opacity: u8,
    rim_intensity: u8,
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_smooth_pills_ui(
    target: &ID2D1RenderTarget,
    factory: &ID2D1Factory1,
    fonts: &mut SmoothFonts,
    stroke_style: Option<&ID2D1StrokeStyle>,
    pills: &[SmoothPillSpec],
    pill_h: f32,
    pad_x: f32,
    pad_top: f32,
    data: &SmoothDrawData<'_>,
) {
    let rad = pill_h * 0.5;
    let t = f32::from(data.opacity.min(100)) / 100.0;
    let (top_rgb, bot_rgb) = smooth_obsidian_stops(data.adaptive_tint_rgb, data.adaptive_frost);
    let rim_rgb = smooth_rim_rgb(data.adaptive_tint_rgb, data.adaptive_frost);
    let accent_rgb = if data.adaptive_frost {
        smooth_vivid_accent(data.adaptive_tint_rgb)
    } else {
        0xC8D4E8
    };
    let a_top = (0.54 + 0.30 * t).clamp(0.48, 0.88);
    let a_bot = (a_top + 0.08).clamp(0.56, 0.94);
    let rim_mul = if data.rim_intensity <= 50 {
        f32::from(data.rim_intensity) / 50.0
    } else {
        1.0 + f32::from(data.rim_intensity - 50) * 0.016
    };

    let mut draw_text = |text: &str, x: f32, y: f32, w: f32, h: f32, sz: f32, weight: u8, rgb: u32, alpha: f32, centered: bool| {
        if let (Some(fmt), Ok(brush)) = (
            fonts.get(sz, weight, centered),
            target.CreateSolidColorBrush(&rgba(rgb, alpha), None),
        ) {
            let wide: Vec<u16> = text.encode_utf16().collect();
            target.DrawText(
                &wide,
                &fmt,
                &D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    };

    for pill in pills {
        let px = pad_x + pill.x_dip;
        let py = pad_top;
        let pw = pill.w_dip;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: px,
                top: py,
                right: px + pw,
                bottom: py + pill_h,
            },
            radiusX: rad,
            radiusY: rad,
        };
        if let Some(grad) = vgrad(
            target,
            py,
            py + pill_h,
            &[(0.0, rgba(top_rgb, a_top)), (1.0, rgba(bot_rgb, a_bot))],
        ) {
            target.FillRoundedRectangle(&rr, &grad);
        }
        if let Some(sheen) = vgrad(
            target,
            py + 1.0,
            py + pill_h - 1.0,
            &[(0.0, rgba(0xFFFFFF, 0.075)), (0.36, rgba(0xFFFFFF, 0.0))],
        ) {
            target.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: px + 1.0,
                        top: py + 1.0,
                        right: px + pw - 1.0,
                        bottom: py + pill_h - 1.0,
                    },
                    radiusX: (rad - 1.0).max(1.0),
                    radiusY: (rad - 1.0).max(1.0),
                },
                &sheen,
            );
        }
        if let Some(rim) = vgrad(
            target,
            py + 0.5,
            py + pill_h - 0.5,
            &[
                (0.0, rgba(rim_rgb, (0.30 * rim_mul).min(0.65))),
                (0.45, rgba(rim_rgb, (0.11 * rim_mul).min(0.32))),
                (1.0, rgba(rim_rgb, (0.09 * rim_mul).min(0.28))),
            ],
        ) {
            target.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: px + 0.5,
                        top: py + 0.5,
                        right: px + pw - 0.5,
                        bottom: py + pill_h - 0.5,
                    },
                    radiusX: (rad - 0.5).max(1.0),
                    radiusY: (rad - 0.5).max(1.0),
                },
                &rim,
                1.0,
                None,
            );
        }

        let cy = py + pill_h * 0.5;
        let compact = data.settings.compact;
        match pill.kind {
            SmoothPillKind::CpuWave => {
                draw_cpu_chip_icon(target, px + 17.0, cy, 0xDCE3F0, 0.88);
                let txt = if data.settings.cpu_unit == "ghz" {
                    format!("{:.1}G", data.sample.cpu_ghz.max(0.0))
                } else {
                    format!("{:.0}%", data.sample.cpu_pct.clamp(0.0, 100.0))
                };
                draw_text(&txt, px + 29.0, py, 36.0, pill_h, 12.0, 2, 0xF6F6F8, 0.98, false);
                let wx0 = px + 66.0;
                let ww = (px + pw - 12.0 - wx0).max(20.0);
                draw_glowing_wave(
                    target,
                    factory,
                    stroke_style,
                    wx0,
                    cy - 7.5,
                    ww,
                    15.0,
                    data.cpu_history,
                    accent_rgb,
                );
            }
            SmoothPillKind::RamRing => {
                let frac = (data.sample.ram_pct / 100.0).clamp(0.0, 1.0);
                draw_ring_gauge(
                    target,
                    factory,
                    stroke_style,
                    px + 19.0,
                    cy,
                    9.5,
                    2.2,
                    frac,
                    accent_rgb,
                );
                let pct_txt = format!("{:.0}%", data.sample.ram_pct.clamp(0.0, 100.0));
                if compact {
                    draw_text(&pct_txt, px + 34.0, py, pw - 42.0, pill_h, 12.0, 2, 0xF6F6F8, 0.98, false);
                } else {
                    draw_text(&pct_txt, px + 34.0, py, 34.0, pill_h, 12.0, 2, 0xF6F6F8, 0.98, false);
                    let sub = if data.settings.ram_unit == "free" {
                        format_gb(data.sample.ram_avail_bytes)
                    } else {
                        format_gb(data.sample.ram_used_bytes)
                    };
                    draw_text(&sub, px + 68.0, py, pw - 76.0, pill_h, 10.6, 1, 0xFFFFFF, 0.58, false);
                }
            }
            SmoothPillKind::GpuRing => {
                let frac = (data.sample.gpu_pct / 100.0).clamp(0.0, 1.0);
                draw_ring_gauge(
                    target,
                    factory,
                    stroke_style,
                    px + 19.0,
                    cy,
                    9.5,
                    2.2,
                    frac,
                    accent_rgb,
                );
                let txt = format!("{:.0}%", data.sample.gpu_pct.clamp(0.0, 100.0));
                draw_text(&txt, px + 34.0, py, pw - 42.0, pill_h, 12.0, 2, 0xF6F6F8, 0.98, false);
            }
            SmoothPillKind::NetRate => {
                let down = format!("↓{}", format_rate_bytes(data.sample.net_down_bps));
                let up = format!("↑{}", format_rate_bytes(data.sample.net_up_bps));
                if compact {
                    draw_text(&down, px + 10.0, py, pw - 20.0, pill_h, 10.5, 1, 0xF6F6F8, 0.96, true);
                } else {
                    draw_text(&down, px + 10.0, py, 42.0, pill_h, 10.4, 2, 0xF6F6F8, 0.96, false);
                    draw_text(&up, px + 53.0, py, 42.0, pill_h, 10.2, 1, 0xFFFFFF, 0.62, false);
                }
            }
            SmoothPillKind::StorageFree => {
                if let Some((free, total)) = data.storage {
                    let used_frac = ((total.saturating_sub(free)) as f64 / total.max(1) as f64)
                        .clamp(0.0, 1.0) as f32;
                    draw_ring_gauge(
                        target,
                        factory,
                        stroke_style,
                        px + 19.0,
                        cy,
                        9.5,
                        2.2,
                        used_frac,
                        accent_rgb,
                    );
                    let gb_txt = format_gb(free);
                    draw_text(&gb_txt, px + 34.0, py, if compact { pw - 42.0 } else { 52.0 }, pill_h, 11.4, 2, 0xF6F6F8, 0.98, false);
                    if !compact {
                        let norm_drv =
                            litewall_core::taskbar_hud::normalize_ssd_drive(&data.settings.ssd_drive);
                        let sub = if norm_drv != "all" {
                            norm_drv
                        } else {
                            "free".into()
                        };
                        draw_text(&sub, px + 84.0, py, pw - 92.0, pill_h, 10.2, 0, 0xFFFFFF, 0.55, false);
                    }
                }
            }
        }
    }
}

struct SmoothGpuRuntime {
    _base: Arc<crate::comp_glass::SharedUiCompBase>,
    shared_gpu: Arc<crate::comp_glass::UiCompD3dDevice>,
    d2d_factory: ID2D1Factory1,
    compositor: Compositor,
    gfx_device: CompositionGraphicsDevice,
    _effect_factory: Option<CompositionEffectFactory>,
    backdrop_brush: CompositionBrush,
}

impl SmoothGpuRuntime {
    fn new() -> Option<Self> {
        let base = crate::comp_glass::acquire_shared_ui_comp()?;
        unsafe {
            let bd = base.compositor.CreateBackdropBrush().ok()?;
            let (fac, brush) = match build_host_blur_brush(&base.compositor, &bd, 22.0, 1.55) {
                Some((f, b)) => (Some(f), b.cast::<CompositionBrush>().ok()?),
                None => (None, bd.cast::<CompositionBrush>().ok()?),
            };
            Some(Self {
                shared_gpu: Arc::clone(&base.shared_gpu),
                d2d_factory: base.d2d_factory.clone(),
                compositor: base.compositor.clone(),
                gfx_device: base.gfx_device.clone(),
                _base: base,
                _effect_factory: fac,
                backdrop_brush: brush,
            })
        }
    }
}

struct CompGroupVisuals {
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    shadow_visual: SpriteVisual,
    shadow_interop: ICompositionDrawingSurfaceInterop,
    backdrop_visual: SpriteVisual,
    clip_geo: CompositionPathGeometry,
    _clip: CompositionGeometricClip,
    ui_visual: SpriteVisual,
    ui_interop: ICompositionDrawingSurfaceInterop,
    w_px: i32,
    h_px: i32,
}

impl CompGroupVisuals {
    fn new(rt: &SmoothGpuRuntime, hwnd: HWND, px_w: i32, px_h: i32) -> Option<Self> {
        unsafe {
            let di: ICompositorDesktopInterop = rt.compositor.cast().ok()?;
            let target = di.CreateDesktopWindowTarget(hwnd, false).ok()?;
            let root = rt.compositor.CreateContainerVisual().ok()?;
            let sz = Vector2::new(px_w as f32, px_h as f32);
            root.SetSize(sz).ok()?;
            target.SetRoot(&root).ok()?;

            let shadow_surf = rt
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
            let shadow_brush = rt.compositor.CreateSurfaceBrushWithSurface(&shadow_surf).ok()?;
            let shadow_visual = rt.compositor.CreateSpriteVisual().ok()?;
            shadow_visual.SetSize(sz).ok()?;
            shadow_visual.SetBrush(&shadow_brush).ok()?;
            let shadow_interop: ICompositionDrawingSurfaceInterop = shadow_surf.cast().ok()?;

            let backdrop_visual = rt.compositor.CreateSpriteVisual().ok()?;
            backdrop_visual.SetSize(sz).ok()?;
            backdrop_visual.SetBrush(&rt.backdrop_brush).ok()?;
            let clip_geo = rt.compositor.CreatePathGeometry().ok()?;
            let clip = rt.compositor.CreateGeometricClipWithGeometry(&clip_geo).ok()?;
            backdrop_visual.SetClip(&clip).ok()?;

            let ui_surf = rt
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
            let ui_brush = rt.compositor.CreateSurfaceBrushWithSurface(&ui_surf).ok()?;
            let ui_visual = rt.compositor.CreateSpriteVisual().ok()?;
            ui_visual.SetSize(sz).ok()?;
            ui_visual.SetBrush(&ui_brush).ok()?;
            let ui_interop: ICompositionDrawingSurfaceInterop = ui_surf.cast().ok()?;

            let kids = root.Children().ok()?;
            kids.InsertAtTop(&shadow_visual).ok()?;
            kids.InsertAtTop(&backdrop_visual).ok()?;
            kids.InsertAtTop(&ui_visual).ok()?;

            Some(Self {
                _target: target,
                root,
                shadow_visual,
                shadow_interop,
                backdrop_visual,
                clip_geo,
                _clip: clip,
                ui_visual,
                ui_interop,
                w_px: px_w,
                h_px: px_h,
            })
        }
    }
}

struct FallbackDib {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
}

impl FallbackDib {
    fn new(w: i32, h: i32) -> Option<Self> {
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.0.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(bmp) = (unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) })
        else {
            unsafe {
                let _ = DeleteDC(dc);
            }
            return None;
        };
        let old = unsafe { SelectObject(dc, HGDIOBJ(bmp.0)) };
        Some(Self { dc, bmp, old, w, h })
    }
}

impl Drop for FallbackDib {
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

struct SmoothGroupWindow {
    hwnd: HWND,
    is_gpu: bool,
    comp: Option<CompGroupVisuals>,
    fallback_dib: Option<FallbackDib>,
    visible: bool,
    last_rect: RECT,
    last_bar_rect: RECT,
    last_local_x_px: f32,
    last_sig: u64,
    last_clip_sig: u64,
}

impl Drop for SmoothGroupWindow {
    fn drop(&mut self) {
        self.comp = None;
        self.fallback_dib = None;
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

unsafe extern "system" fn smooth_hud_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(-1); // HTTRANSPARENT
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn ensure_class(name: &str) {
    static GPU_REG: OnceLock<()> = OnceLock::new();
    static FB_REG: OnceLock<()> = OnceLock::new();
    let slot = if name == SMOOTH_HUD_CLASS {
        &GPU_REG
    } else {
        &FB_REG
    };
    slot.get_or_init(|| {
        let cls = to_wide(name);
        let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(smooth_hud_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassExW(&wc);
        }
    });
}

fn create_group_hwnd(gpu: bool) -> Option<HWND> {
    let cls_name = if gpu {
        SMOOTH_HUD_CLASS
    } else {
        SMOOTH_HUD_FALLBACK_CLASS
    };
    ensure_class(cls_name);
    let cls = to_wide(cls_name);
    let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let ex = if gpu {
        WS_EX_NOREDIRECTIONBITMAP
            | WS_EX_LAYERED
            | WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE
            | WS_EX_TRANSPARENT
            | WS_EX_TOPMOST
    } else {
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST
    };
    let hwnd = unsafe {
        CreateWindowExW(
            ex,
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
    if gpu {
        enable_host_backdrop_for_hwnd(hwnd);
    }
    Some(hwnd)
}

fn is_bar_above_win(bar_hwnd: HWND, win_hwnd: HWND) -> bool {
    let mut cur = unsafe { GetWindow(win_hwnd, GW_HWNDPREV) }.ok();
    for _ in 0..48 {
        let Some(w) = cur.filter(|h| !h.0.is_null()) else {
            break;
        };
        if w == bar_hwnd {
            return true;
        }
        cur = unsafe { GetWindow(w, GW_HWNDPREV) }.ok();
    }
    false
}

fn net_display_bucket(bps: f64) -> u64 {
    let b = bps.max(0.0);
    if b < 1024.0 {
        (b / 256.0).round() as u64
    } else if b < 100.0 * 1024.0 {
        10 + (b / 1024.0).round() as u64
    } else if b < 1024.0 * 1024.0 {
        200 + (b / (16.0 * 1024.0)).round() as u64
    } else {
        400 + (b / (102.4 * 1024.0)).round() as u64
    }
}

fn hash_draw_sig(pills: &[SmoothPillSpec], data: &SmoothDrawData<'_>, pill_h_q: u32, dpi: u32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut want_cpu = false;
    let mut want_ram = false;
    let mut want_gpu = false;
    let mut want_net = false;
    let mut want_storage = false;
    for p in pills {
        (p.kind as u8).hash(&mut h);
        ((p.x_dip * 10.0).round() as i32).hash(&mut h);
        ((p.w_dip * 10.0).round() as i32).hash(&mut h);
        match p.kind {
            SmoothPillKind::CpuWave => want_cpu = true,
            SmoothPillKind::RamRing => want_ram = true,
            SmoothPillKind::GpuRing => want_gpu = true,
            SmoothPillKind::NetRate => want_net = true,
            SmoothPillKind::StorageFree => want_storage = true,
        }
    }
    pill_h_q.hash(&mut h);
    dpi.hash(&mut h);
    data.adaptive_tint_rgb.hash(&mut h);
    data.adaptive_frost.hash(&mut h);
    data.opacity.hash(&mut h);
    data.rim_intensity.hash(&mut h);
    data.settings.compact.hash(&mut h);
    if want_cpu {
        (data.sample.cpu_pct.round() as i32).hash(&mut h);
        ((data.sample.cpu_ghz * 10.0).round() as i32).hash(&mut h);
        data.settings.cpu_unit.hash(&mut h);
        data.cpu_history.len().hash(&mut h);
        for &v in data.cpu_history.iter() {
            ((v * 0.5).round() as i32).hash(&mut h);
        }
    }
    if want_ram {
        (data.sample.ram_pct.round() as i32).hash(&mut h);
        (data.sample.ram_used_bytes / (102 * 1024 * 1024)).hash(&mut h);
        data.settings.ram_unit.hash(&mut h);
    }
    if want_gpu {
        (data.sample.gpu_pct.round() as i32).hash(&mut h);
    }
    if want_net {
        net_display_bucket(data.sample.net_down_bps).hash(&mut h);
        net_display_bucket(data.sample.net_up_bps).hash(&mut h);
    }
    if want_storage {
        data.storage
            .map(|(f, t)| (f / (512 * 1024 * 1024), t / (512 * 1024 * 1024)))
            .hash(&mut h);
    }
    h.finish()
}

pub(crate) struct SmoothHudManager {
    gpu: Option<SmoothGpuRuntime>,
    gpu_failed: bool,
    fonts: Option<SmoothFonts>,
    stroke_style: Option<ID2D1StrokeStyle>,
    windows: HashMap<(isize, bool), SmoothGroupWindow>,
    cached_storage: Option<(u64, u64)>,
    cached_storage_drive: String,
    last_storage_poll: Option<Instant>,
    pub(crate) visible_monitors: u32,
}

impl Default for SmoothHudManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SmoothHudManager {
    pub(crate) fn new() -> Self {
        Self {
            gpu: None,
            gpu_failed: false,
            fonts: None,
            stroke_style: None,
            windows: HashMap::new(),
            cached_storage: None,
            cached_storage_drive: String::new(),
            last_storage_poll: None,
            visible_monitors: 0,
        }
    }

    pub(crate) fn storage_space(&mut self, drive_pref: &str) -> Option<(u64, u64)> {
        let norm = litewall_core::taskbar_hud::normalize_ssd_drive(drive_pref);
        let stale = self.cached_storage_drive != norm
            || self
                .last_storage_poll
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
        if stale {
            self.cached_storage_drive = norm.clone();
            self.last_storage_poll = Some(Instant::now());
            self.cached_storage = sample_drive_space(&norm);
        }
        self.cached_storage
    }

    pub(crate) fn restore(&mut self) {
        self.windows.clear();
        self.visible_monitors = 0;
    }

    pub(crate) fn invalidate_surfaces(&mut self) {
        for win in self.windows.values_mut() {
            win.comp = None;
            win.last_clip_sig = 0;
            win.last_sig = 0;
            win.visible = false;
        }
        self.gpu = None;
        self.stroke_style = None;
        self.gpu_failed = false;
    }

    pub(crate) fn trim_gpu(&self) {
        if let Some(ref rt) = self.gpu {
            rt.shared_gpu.trim();
        }
    }

    pub(crate) fn release_caches(&mut self) {
        self.windows.retain(|_, w| w.visible);
    }

    pub(crate) fn retain_monitors(&mut self, keep_bars: &[isize]) {
        self.windows.retain(|(bar_k, _), _| keep_bars.contains(bar_k));
    }

    fn ensure_gpu(&mut self) -> Option<&SmoothGpuRuntime> {
        if self.gpu_failed {
            return None;
        }
        if self.gpu.is_none() {
            match SmoothGpuRuntime::new() {
                Some(rt) => {
                    let props = D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        dashCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        ..Default::default()
                    };
                    self.stroke_style = unsafe {
                        windows::Win32::Graphics::Direct2D::ID2D1Factory::CreateStrokeStyle(
                            &rt.d2d_factory,
                            &props,
                            None,
                        )
                    }
                    .ok();
                    self.gpu = Some(rt);
                }
                None => {
                    self.gpu_failed = true;
                    return None;
                }
            }
        }
        self.gpu.as_ref()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sync_group(
        &mut self,
        bar_hwnd: HWND,
        is_right: bool,
        pills: &[SmoothPillSpec],
        bar_left_px: i32,
        bar_top_px: i32,
        bar_w_px: i32,
        group_x_dip: f32,
        pill_top_dip: f32,
        pill_h_dip: f32,
        scale: f32,
        dpi: u32,
        sample: &TelemetrySample,
        settings: &TaskbarHudSettings,
        cpu_history: &VecDeque<f32>,
        adaptive_tint_rgb: u32,
        adaptive_frost: bool,
        opacity: u8,
        rim_intensity: u8,
    ) -> (bool, bool) {
        let key = (bar_hwnd.0 as isize, is_right);
        if pills.is_empty() {
            self.windows.remove(&key);
            return (false, false);
        }
        let storage = self.storage_space(&settings.ssd_drive);
        if self.fonts.is_none() {
            self.fonts = SmoothFonts::new();
        }
        let group_w_dip = total_group_width(pills);
        let win_x_dip = group_x_dip - SHADOW_PAD_X_DIP;
        let win_y_dip = pill_top_dip - SHADOW_PAD_TOP_DIP;
        let win_w_dip = group_w_dip + SHADOW_PAD_X_DIP * 2.0;
        let win_h_dip = pill_h_dip + SHADOW_PAD_TOP_DIP + SHADOW_PAD_BOT_DIP;

        let win_x_px = bar_left_px + (win_x_dip * scale).round() as i32;
        let win_y_px = bar_top_px + (win_y_dip * scale).round() as i32;
        let win_w_px = (win_w_dip * scale).round().max(16.0) as i32;
        let win_h_px = (win_h_dip * scale).round().max(16.0) as i32;
        let target_rect = RECT {
            left: win_x_px,
            top: win_y_px,
            right: win_x_px + win_w_px,
            bottom: win_y_px + win_h_px,
        };

        let draw_data = SmoothDrawData {
            sample,
            settings,
            cpu_history,
            storage,
            adaptive_tint_rgb,
            adaptive_frost,
            opacity,
            rim_intensity,
        };
        let sig = hash_draw_sig(pills, &draw_data, (pill_h_dip * 10.0).round() as u32, dpi);
        let clip_sig = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for p in pills {
                ((p.x_dip * 10.0).round() as i32).hash(&mut h);
                ((p.w_dip * 10.0).round() as i32).hash(&mut h);
            }
            win_w_px.hash(&mut h);
            win_h_px.hash(&mut h);
            dpi.hash(&mut h);
            h.finish()
        };

        let use_gpu = self.ensure_gpu().is_some();
        let entry = self.windows.entry(key).or_insert_with(|| {
            let hwnd = create_group_hwnd(use_gpu).unwrap_or_default();
            SmoothGroupWindow {
                hwnd,
                is_gpu: use_gpu,
                comp: None,
                fallback_dib: None,
                visible: false,
                last_rect: RECT::default(),
                last_bar_rect: RECT::default(),
                last_local_x_px: 0.0,
                last_sig: 0,
                last_clip_sig: 0,
            }
        });
        if entry.hwnd.0.is_null() {
            return (false, false);
        }
        let rect_changed = entry.last_rect != target_rect;
        let need_paint = entry.last_sig != sig || entry.last_clip_sig != clip_sig || !entry.visible;
        let mut painted = false;

        let mut device_lost_luid: Option<u64> = None;
        if entry.is_gpu {
            let Some(rt) = self.gpu.as_ref() else {
                return (false, false);
            };
            if !rt.shared_gpu.is_alive() {
                device_lost_luid = Some(rt.shared_gpu.adapter_luid);
            } else {
                let recreate = entry
                    .comp
                    .as_ref()
                    .is_none_or(|c| c.w_px != win_w_px || c.h_px != win_h_px);
                if recreate {
                    entry.comp = CompGroupVisuals::new(rt, entry.hwnd, win_w_px, win_h_px);
                    entry.last_clip_sig = 0;
                }
                if let (Some(comp), Some(fonts)) = (entry.comp.as_mut(), self.fonts.as_mut()) {
                    if entry.last_clip_sig != clip_sig {
                        unsafe {
                            let mut geos: Vec<Option<ID2D1Geometry>> = Vec::with_capacity(pills.len());
                            let rad_px = pill_h_dip * 0.5 * scale;
                            for p in pills {
                                let rr = D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: (SHADOW_PAD_X_DIP + p.x_dip) * scale,
                                        top: SHADOW_PAD_TOP_DIP * scale,
                                        right: (SHADOW_PAD_X_DIP + p.x_dip + p.w_dip) * scale,
                                        bottom: (SHADOW_PAD_TOP_DIP + pill_h_dip) * scale,
                                    },
                                    radiusX: rad_px,
                                    radiusY: rad_px,
                                };
                                if let Ok(rg) = rt.d2d_factory.CreateRoundedRectangleGeometry(&rr) {
                                    geos.push(Some(rg.into()));
                                }
                            }
                            if !geos.is_empty() {
                                if let Ok(group) = rt
                                    .d2d_factory
                                    .CreateGeometryGroup(D2D1_FILL_MODE_WINDING, &geos)
                                {
                                    let src = create_d2d_geometry_source(group.into());
                                    if let Ok(path) = CompositionPath::Create(&src) {
                                        let _ = comp.clip_geo.SetPath(&path);
                                    }
                                }
                            }
                            // Paint shadow layer once per geometry/size change.
                            let _g = rt.shared_gpu.lock_context();
                            let mut off = POINT::default();
                            match comp
                                .shadow_interop
                                .BeginDraw::<ID2D1DeviceContext>(None, &mut off)
                            {
                                Ok(dc) => {
                                    dc.SetDpi(96.0 * scale, 96.0 * scale);
                                    dc.SetTransform(&Matrix3x2::translation(
                                        off.x as f32 / scale,
                                        off.y as f32 / scale,
                                    ));
                                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                                    dc.Clear(Some(&D2D1_COLOR_F {
                                        r: 0.0,
                                        g: 0.0,
                                        b: 0.0,
                                        a: 0.0,
                                    }));
                                    let rt_base: ID2D1RenderTarget = dc.cast().unwrap();
                                    for p in pills {
                                        draw_smooth_pill_shadow(
                                            &rt_base,
                                            D2D_RECT_F {
                                                left: SHADOW_PAD_X_DIP + p.x_dip,
                                                top: SHADOW_PAD_TOP_DIP,
                                                right: SHADOW_PAD_X_DIP + p.x_dip + p.w_dip,
                                                bottom: SHADOW_PAD_TOP_DIP + pill_h_dip,
                                            },
                                            pill_h_dip * 0.5,
                                            0.95,
                                        );
                                    }
                                    // Punch out pill interiors so sibling CreateBackdropBrush() samples
                                    // undarkened live desktop/wallpaper pixels inside every capsule.
                                    if let Ok(clear_br) = dc.CreateSolidColorBrush(
                                        &D2D1_COLOR_F {
                                            r: 0.0,
                                            g: 0.0,
                                            b: 0.0,
                                            a: 0.0,
                                        },
                                        None,
                                    ) {
                                        dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                                        for p in pills {
                                            let rr = D2D1_ROUNDED_RECT {
                                                rect: D2D_RECT_F {
                                                    left: SHADOW_PAD_X_DIP + p.x_dip,
                                                    top: SHADOW_PAD_TOP_DIP,
                                                    right: SHADOW_PAD_X_DIP + p.x_dip + p.w_dip,
                                                    bottom: SHADOW_PAD_TOP_DIP + pill_h_dip,
                                                },
                                                radiusX: pill_h_dip * 0.5,
                                                radiusY: pill_h_dip * 0.5,
                                            };
                                            dc.FillRoundedRectangle(&rr, &clear_br);
                                        }
                                        dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                                    }
                                    if comp.shadow_interop.EndDraw().is_ok() {
                                        entry.last_clip_sig = clip_sig;
                                    } else {
                                        device_lost_luid = Some(rt.shared_gpu.adapter_luid);
                                    }
                                }
                                Err(_) => {
                                    device_lost_luid = Some(rt.shared_gpu.adapter_luid);
                                }
                            }
                            let sz = Vector2::new(win_w_px as f32, win_h_px as f32);
                            let _ = comp.root.SetSize(sz);
                            let _ = comp.shadow_visual.SetSize(sz);
                            let _ = comp.backdrop_visual.SetSize(sz);
                            let _ = comp.ui_visual.SetSize(sz);
                        }
                    }
                    if device_lost_luid.is_none() && need_paint {
                        unsafe {
                            let _g = rt.shared_gpu.lock_context();
                            let mut off = POINT::default();
                            match comp
                                .ui_interop
                                .BeginDraw::<ID2D1DeviceContext>(None, &mut off)
                            {
                                Ok(dc) => {
                                    dc.SetDpi(96.0 * scale, 96.0 * scale);
                                    dc.SetTransform(&Matrix3x2::translation(
                                        off.x as f32 / scale,
                                        off.y as f32 / scale,
                                    ));
                                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                                    dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                                    dc.Clear(Some(&D2D1_COLOR_F {
                                        r: 0.0,
                                        g: 0.0,
                                        b: 0.0,
                                        a: 0.0,
                                    }));
                                    let rt_base: ID2D1RenderTarget = dc.cast().unwrap();
                                    paint_smooth_pills_ui(
                                        &rt_base,
                                        &rt.d2d_factory,
                                        fonts,
                                        self.stroke_style.as_ref(),
                                        pills,
                                        pill_h_dip,
                                        SHADOW_PAD_X_DIP,
                                        SHADOW_PAD_TOP_DIP,
                                        &draw_data,
                                    );
                                    if comp.ui_interop.EndDraw().is_ok() {
                                        painted = true;
                                        entry.last_sig = sig;
                                    } else {
                                        device_lost_luid = Some(rt.shared_gpu.adapter_luid);
                                    }
                                }
                                Err(_) => {
                                    device_lost_luid = Some(rt.shared_gpu.adapter_luid);
                                }
                            }
                        }
                    }
                }
            }
            if let Some(luid) = device_lost_luid {
                crate::comp_glass::invalidate_ui_comp_device(luid);
                self.invalidate_surfaces();
                return (false, false);
            }
            let strip_w_px = bar_w_px.max(win_w_px);
            let strip_rect = RECT {
                left: bar_left_px,
                top: win_y_px,
                right: bar_left_px + strip_w_px,
                bottom: win_y_px + win_h_px,
            };
            let local_x_px = (win_x_px - bar_left_px) as f32;
            let bar_rect_changed = entry.last_bar_rect != strip_rect;
            if let Some(comp) = entry.comp.as_ref() {
                if !entry.visible
                    || bar_rect_changed
                    || (entry.last_rect.left == 0 && entry.last_rect.right == 0)
                {
                    let _ = comp.root.StopAnimation(&windows::core::HSTRING::from("Offset"));
                    let _ = comp.root.SetOffset(Vector3::new(local_x_px, 0.0, 0.0));
                    entry.last_local_x_px = local_x_px;
                } else if (local_x_px - entry.last_local_x_px).abs() >= 1.0 {
                    let _ = (|| -> windows::core::Result<()> {
                        let easing = rt.compositor.CreateCubicBezierEasingFunction(
                            Vector2::new(0.20, 1.0),
                            Vector2::new(0.32, 1.0),
                        )?;
                        let anim = rt.compositor.CreateVector3KeyFrameAnimation()?;
                        anim.SetDuration(windows::Foundation::TimeSpan {
                            Duration: 2_200_000,
                        })?;
                        anim.InsertKeyFrameWithEasingFunction(
                            1.0,
                            Vector3::new(local_x_px, 0.0, 0.0),
                            &easing,
                        )?;
                        comp.root
                            .StartAnimation(&windows::core::HSTRING::from("Offset"), &anim)?;
                        Ok(())
                    })();
                    entry.last_local_x_px = local_x_px;
                }
            }
            if bar_rect_changed || !entry.visible || is_bar_above_win(bar_hwnd, entry.hwnd) {
                unsafe {
                    let flags = if bar_rect_changed || !entry.visible {
                        SWP_NOACTIVATE | SWP_SHOWWINDOW
                    } else {
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
                    };
                    let _ = SetWindowPos(
                        entry.hwnd,
                        Some(HWND_TOPMOST),
                        bar_left_px,
                        win_y_px,
                        strip_w_px,
                        win_h_px,
                        flags,
                    );
                }
                entry.last_bar_rect = strip_rect;
                entry.last_rect = target_rect;
                entry.visible = true;
            } else if rect_changed {
                entry.last_rect = target_rect;
            }
            return (true, painted);
        }

        // Software fallback (`UpdateLayeredWindow`) if GPU Composition is unavailable.
        if need_paint || rect_changed {
            let recreate = entry
                .fallback_dib
                .as_ref()
                .is_none_or(|d| d.w != win_w_px || d.h != win_h_px);
            if recreate {
                entry.fallback_dib = FallbackDib::new(win_w_px, win_h_px);
            }
            if let (Some(dib), Some(fonts), Some((_f, _dw, target, _b, _g))) = (
                entry.fallback_dib.as_ref(),
                self.fonts.as_mut(),
                crate::d2d_shared::acquire(),
            ) {
                let bounds = RECT {
                    left: 0,
                    top: 0,
                    right: win_w_px,
                    bottom: win_h_px,
                };
                if crate::d2d_shared::prepare_dc_target(&target, dib.dc, &bounds, scale) {
                    unsafe {
                        target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                        target.BeginDraw();
                        target.Clear(Some(&D2D1_COLOR_F {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }));
                        let rt_base: ID2D1RenderTarget = target.cast().unwrap();
                        if let Ok(fac1) = rt_base.GetFactory().and_then(|f| f.cast::<ID2D1Factory1>())
                        {
                            let fb_stroke = windows::Win32::Graphics::Direct2D::ID2D1Factory::CreateStrokeStyle(
                                &fac1,
                                &D2D1_STROKE_STYLE_PROPERTIES {
                                    startCap: D2D1_CAP_STYLE_ROUND,
                                    endCap: D2D1_CAP_STYLE_ROUND,
                                    dashCap: D2D1_CAP_STYLE_ROUND,
                                    lineJoin: D2D1_LINE_JOIN_ROUND,
                                    ..Default::default()
                                },
                                None,
                            )
                            .ok();
                            for p in pills {
                                draw_smooth_pill_shadow(
                                    &rt_base,
                                    D2D_RECT_F {
                                        left: SHADOW_PAD_X_DIP + p.x_dip,
                                        top: SHADOW_PAD_TOP_DIP,
                                        right: SHADOW_PAD_X_DIP + p.x_dip + p.w_dip,
                                        bottom: SHADOW_PAD_TOP_DIP + pill_h_dip,
                                    },
                                    pill_h_dip * 0.5,
                                    0.95,
                                );
                            }
                            paint_smooth_pills_ui(
                                &rt_base,
                                &fac1,
                                fonts,
                                fb_stroke.as_ref(),
                                pills,
                                pill_h_dip,
                                SHADOW_PAD_X_DIP,
                                SHADOW_PAD_TOP_DIP,
                                &draw_data,
                            );
                        }
                        let _ = target.EndDraw(None, None);
                        let dst = POINT {
                            x: win_x_px,
                            y: win_y_px,
                        };
                        let sz = SIZE {
                            cx: win_w_px,
                            cy: win_h_px,
                        };
                        let src = POINT { x: 0, y: 0 };
                        let blend = BLENDFUNCTION {
                            BlendOp: AC_SRC_OVER as u8,
                            BlendFlags: 0,
                            SourceConstantAlpha: 255,
                            AlphaFormat: AC_SRC_ALPHA as u8,
                        };
                        let _ = UpdateLayeredWindow(
                            entry.hwnd,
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
                entry.last_sig = sig;
                entry.last_rect = target_rect;
                painted = true;
            }
        }
        if !entry.visible || is_bar_above_win(bar_hwnd, entry.hwnd) {
            unsafe {
                let _ = SetWindowPos(
                    entry.hwnd,
                    Some(HWND_TOPMOST),
                    win_x_px,
                    win_y_px,
                    win_w_px,
                    win_h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            entry.visible = true;
        }
        (true, painted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_smooth_pill_specs_respects_budgets_and_gaps() {
        let mut s = TaskbarHudSettings::default();
        s.show_cpu = true;
        s.show_ram = true;
        s.show_gpu = true;
        s.show_net = true;
        let (left, right) = compute_smooth_pill_specs(&s, 600.0, 200.0, true);
        assert_eq!(left.len(), 4);
        assert_eq!(left[0].kind, SmoothPillKind::CpuWave);
        assert_eq!(left[1].kind, SmoothPillKind::RamRing);
        assert!((left[1].x_dip - (left[0].w_dip + SMOOTH_GAP_DIP)).abs() < 0.01);
        assert_eq!(right.unwrap().kind, SmoothPillKind::StorageFree);

        // Tight budget drops GPU & NET gracefully while preserving CPU + RAM.
        let (left_tight, right_tight) = compute_smooth_pill_specs(&s, 280.0, 90.0, true);
        assert_eq!(left_tight.len(), 2);
        assert_eq!(left_tight[0].kind, SmoothPillKind::CpuWave);
        assert_eq!(left_tight[1].kind, SmoothPillKind::RamRing);
        assert!(right_tight.is_none());

        // Zero budget returns empty without panicking.
        let (left_none, right_none) = compute_smooth_pill_specs(&s, 0.0, 0.0, true);
        assert!(left_none.is_empty());
        assert!(right_none.is_none());
    }
}
