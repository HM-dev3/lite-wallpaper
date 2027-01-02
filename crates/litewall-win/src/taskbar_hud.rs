//! Style-matched Left-Side Taskbar Telemetry HUD (`Clear`, `Pill`, `Islands`, `Shelf`, `Prism`, `Normal`).
//! Renders with software Direct2D (`D2D1_RENDER_TARGET_TYPE_SOFTWARE`) + DirectWrite into a tiny
//! 32bpp premultiplied DIB pushed via `UpdateLayeredWindow`. Uses ZERO GPU 3D engine, ZERO VRAM,
//! ZERO timer wakeups / DIB memory when hidden or disabled, and ZERO cross-process `SetParent`.

use crate::session::windows_build;
use crate::strings::to_wide;
use crate::taskbar::{
    dpi_for_window, enum_taskbars, monitor_has_fullscreen, read_system_uses_light_theme,
    TaskbarLiveBounds,
};
use crate::telemetry::SystemTelemetry;
use litewall_core::taskbar_hud::{
    build_hud_cells, HudMetricCell, TaskbarHudSettings, TelemetrySample, ACCENT_CPU, ACCENT_GPU,
    ACCENT_NET, ACCENT_RAM, ACCENT_SSD,
};
use litewall_core::Json;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{Interface, GUID, PCSTR, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory, ID2D1LinearGradientBrush, ID2D1PathGeometry,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO,
};
use windows::Win32::System::Com::IDispatch;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::Variant::{
    VariantClear, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_DISPATCH, VT_I4,
};
use windows::Win32::UI::Accessibility::IAccessible;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, GetClassNameW, GetWindow,
    GetWindowRect, IsWindowVisible, RegisterClassExW, SetWindowPos, ShowWindow,
    UpdateLayeredWindow, GW_HWNDPREV, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, ULW_ALPHA, WM_NCHITTEST, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_numerics::Vector2;

const HTTRANSPARENT: isize = -1;
const HUD_WINDOW_CLASS: &str = "LiteWallTaskbarHud";

#[derive(Clone, Debug, PartialEq)]
pub struct HudTaskbarContext {
    pub taskbar_enabled: bool,
    pub effective_style: String,
    pub opacity: u8,
    pub floating: bool,
    pub corner_radius: u8,
    pub margin_x: u8,
    pub margin_y: u8,
    pub all_monitors: bool,
    pub session_blocked: bool,
    pub bar_bounds: Vec<TaskbarLiveBounds>,
    pub adaptive_frost: bool,
    pub rim_intensity: u8,
}

impl Default for HudTaskbarContext {
    fn default() -> Self {
        Self {
            taskbar_enabled: false,
            effective_style: "normal".into(),
            opacity: 0,
            floating: false,
            corner_radius: 0,
            margin_x: 12,
            margin_y: 4,
            all_monitors: true,
            session_blocked: false,
            bar_bounds: Vec::new(),
            adaptive_frost: true,
            rim_intensity: 50,
        }
    }
}

struct LayeredDib {
    dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    #[cfg(test)]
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
            #[cfg(test)]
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

struct PremulHudCanvas {
    factory: Option<ID2D1Factory>,
    dwrite: Option<IDWriteFactory>,
    target: Option<ID2D1DCRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    fonts: HashMap<(i32, u8), IDWriteTextFormat>,
    win11: bool,
}

impl PremulHudCanvas {
    fn new() -> Self {
        Self {
            factory: None,
            dwrite: None,
            target: None,
            brush: None,
            fonts: HashMap::new(),
            win11: windows_build() >= 22000,
        }
    }

    fn release_surface_caches(&mut self) {
        self.brush = None;
        self.target = None;
    }

    fn ensure_resources(&mut self) -> bool {
        let Some((factory, dwrite, target, brush, _gen)) = crate::d2d_shared::acquire() else {
            return false;
        };
        self.factory = Some(factory);
        self.dwrite = Some(dwrite);
        self.target = Some(target);
        self.brush = Some(brush);
        true
    }

    fn get_font(&mut self, size: f32, weight: u8) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0).round() as i32, weight);
        if let Some(fmt) = self.fonts.get(&key) {
            return Some(fmt.clone());
        }
        let dw = self.dwrite.as_ref()?;
        let family = to_wide(if self.win11 {
            "Segoe UI Variable Text"
        } else {
            "Segoe UI"
        });
        let locale = to_wide("en-US");
        let w = match weight {
            2 => DWRITE_FONT_WEIGHT_BOLD,
            1 => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            _ => DWRITE_FONT_WEIGHT_NORMAL,
        };
        let fmt = unsafe {
            dw.CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                w,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(locale.as_ptr()),
            )
        }
        .ok()?;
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
        self.fonts.insert(key, fmt.clone());
        Some(fmt)
    }

    fn measure_text_width(&mut self, text: &str, size: f32, weight: u8) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        if self.dwrite.is_none() {
            self.dwrite = crate::d2d_shared::dwrite_factory();
        }
        let Some(fmt) = self.get_font(size, weight) else {
            return (text.chars().count() as f32) * size * 0.6;
        };
        let Some(dw) = &self.dwrite else {
            return (text.chars().count() as f32) * size * 0.6;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let Ok(layout) = (unsafe { dw.CreateTextLayout(&wide, &fmt, 512.0, 48.0) }) else {
            return (text.chars().count() as f32) * size * 0.6;
        };
        let mut metrics = Default::default();
        if unsafe { layout.GetMetrics(&mut metrics) }.is_ok() {
            metrics.widthIncludingTrailingWhitespace.max(0.0)
        } else {
            (text.chars().count() as f32) * size * 0.6
        }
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

    fn argb(argb: u32, alpha_mul: f32) -> D2D1_COLOR_F {
        let a = (((argb >> 24) & 0xFF) as f32 / 255.0) * alpha_mul;
        Self::rgba(argb & 0x00FF_FFFF, a)
    }

    fn create_vgrad_brush(
        &self,
        y0: f32,
        y1: f32,
        stops: &[(f32, D2D1_COLOR_F)],
    ) -> Option<ID2D1LinearGradientBrush> {
        let t = self.target.as_ref()?;
        let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|&(pos, col)| D2D1_GRADIENT_STOP {
                position: pos,
                color: col,
            })
            .collect();
        let coll = unsafe {
            t.CreateGradientStopCollection(&d2d_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        }
        .ok()?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: 0.0, Y: y0 },
            endPoint: Vector2 { X: 0.0, Y: y1 },
        };
        unsafe { t.CreateLinearGradientBrush(&props, None, &coll) }.ok()
    }

    fn fill_rounded_rect_grad(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rad: f32,
        stops: &[(f32, D2D1_COLOR_F)],
    ) {
        let Some(t) = &self.target else {
            return;
        };
        let Some(grad) = self.create_vgrad_brush(y, y + h, stops) else {
            return;
        };
        let brush: ID2D1Brush = grad.into();
        unsafe {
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
                &brush,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stroke_rounded_rect_grad(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rad: f32,
        stroke_w: f32,
        stops: &[(f32, D2D1_COLOR_F)],
    ) {
        let Some(t) = &self.target else {
            return;
        };
        let Some(grad) = self.create_vgrad_brush(y, y + h, stops) else {
            return;
        };
        let brush: ID2D1Brush = grad.into();
        unsafe {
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
                &brush,
                stroke_w,
                None::<&ID2D1StrokeStyle>,
            );
        }
    }

    fn shelf_body_geometry(&self, x: f32, y: f32, w: f32, h: f32, rad: f32) -> Option<ID2D1PathGeometry> {
        let f = self.factory.as_ref()?;
        let geom = unsafe { f.CreatePathGeometry() }.ok()?;
        let sink = unsafe { geom.Open() }.ok()?;
        let r = rad.min(w * 0.45).min(h - 1.0).max(2.0);
        unsafe {
            sink.BeginFigure(Vector2 { X: x, Y: y + h }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(Vector2 { X: x, Y: y + r });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { X: x + r, Y: y },
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(Vector2 {
                X: x + w - r,
                Y: y,
            });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 {
                    X: x + w,
                    Y: y + r,
                },
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(Vector2 {
                X: x + w,
                Y: y + h,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
        }
        Some(geom)
    }

    fn shelf_rim_geometry(&self, x: f32, y: f32, w: f32, h: f32, rad: f32) -> Option<ID2D1PathGeometry> {
        let f = self.factory.as_ref()?;
        let geom = unsafe { f.CreatePathGeometry() }.ok()?;
        let sink = unsafe { geom.Open() }.ok()?;
        let r = rad.min(w * 0.45).min(h - 1.0).max(2.0);
        unsafe {
            sink.BeginFigure(Vector2 { X: x, Y: y + h }, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(Vector2 { X: x, Y: y + r });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { X: x + r, Y: y },
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(Vector2 {
                X: x + w - r,
                Y: y,
            });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 {
                    X: x + w,
                    Y: y + r,
                },
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(Vector2 {
                X: x + w,
                Y: y + h,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
        }
        Some(geom)
    }

    fn notch_body_geometry(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rad: f32,
        ear: f32,
    ) -> Option<ID2D1PathGeometry> {
        let f = self.factory.as_ref()?;
        let geom = unsafe { f.CreatePathGeometry() }.ok()?;
        let sink = unsafe { geom.Open() }.ok()?;
        let ear = ear.clamp(4.0, 18.0);
        let x0 = x + ear;
        let x1 = (x + w - ear).max(x0 + 8.0);
        let y0 = y;
        let y1 = y + h;
        let r = rad.min((x1 - x0) * 0.42).min((h - ear * 0.45).max(4.0)).max(4.0);
        unsafe {
            sink.BeginFigure(Vector2 { X: x0 - ear, Y: y1 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                point1: Vector2 { X: x0 - ear * 0.34, Y: y1 },
                point2: Vector2 { X: x0, Y: y1 - ear * 0.28 },
                point3: Vector2 { X: x0, Y: y1 - ear },
            });
            sink.AddLine(Vector2 { X: x0, Y: (y0 + r).min(y1 - ear) });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { X: x0 + r, Y: y0 },
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(Vector2 { X: x1 - r, Y: y0 });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { X: x1, Y: (y0 + r).min(y1 - ear) },
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(Vector2 { X: x1, Y: y1 - ear });
            sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                point1: Vector2 { X: x1, Y: y1 - ear * 0.28 },
                point2: Vector2 { X: x1 + ear * 0.34, Y: y1 },
                point3: Vector2 { X: x1 + ear, Y: y1 },
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
        }
        Some(geom)
    }

    fn notch_rim_geometry(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rad: f32,
        ear: f32,
    ) -> Option<ID2D1PathGeometry> {
        let f = self.factory.as_ref()?;
        let geom = unsafe { f.CreatePathGeometry() }.ok()?;
        let sink = unsafe { geom.Open() }.ok()?;
        let ear = ear.clamp(4.0, 18.0);
        let x0 = x + ear;
        let x1 = (x + w - ear).max(x0 + 8.0);
        let y0 = y;
        let y1 = y + h;
        let r = rad.min((x1 - x0) * 0.42).min((h - ear * 0.45).max(4.0)).max(4.0);
        unsafe {
            sink.BeginFigure(Vector2 { X: x0 - ear, Y: y1 }, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                point1: Vector2 { X: x0 - ear * 0.34, Y: y1 },
                point2: Vector2 { X: x0, Y: y1 - ear * 0.28 },
                point3: Vector2 { X: x0, Y: y1 - ear },
            });
            sink.AddLine(Vector2 { X: x0, Y: (y0 + r).min(y1 - ear) });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { X: x0 + r, Y: y0 },
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(Vector2 { X: x1 - r, Y: y0 });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { X: x1, Y: (y0 + r).min(y1 - ear) },
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(Vector2 { X: x1, Y: y1 - ear });
            sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                point1: Vector2 { X: x1, Y: y1 - ear * 0.28 },
                point2: Vector2 { X: x1 + ear * 0.34, Y: y1 },
                point3: Vector2 { X: x1 + ear, Y: y1 },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
        }
        Some(geom)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_notch_shell(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rad: f32,
        ear: f32,
        fill_stops: &[(f32, D2D1_COLOR_F)],
        rim_stops: &[(f32, D2D1_COLOR_F)],
    ) {
        let Some(t) = &self.target else {
            return;
        };
        if let (Some(geom), Some(fill)) = (
            self.notch_body_geometry(x, y, w, h, rad, ear),
            self.create_vgrad_brush(y, y + h, fill_stops),
        ) {
            let brush: ID2D1Brush = fill.into();
            unsafe { t.FillGeometry(&geom, &brush, None::<&ID2D1Brush>) };
        }
        if let (Some(rim_geom), Some(rim)) = (
            self.notch_rim_geometry(x + 0.5, y + 0.75, w - 1.0, h - 0.75, rad, ear),
            self.create_vgrad_brush(y, y + h, rim_stops),
        ) {
            let brush: ID2D1Brush = rim.into();
            unsafe { t.DrawGeometry(&rim_geom, &brush, 1.25, None::<&ID2D1StrokeStyle>) };
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_shelf_shell(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rad: f32,
        fill_stops: &[(f32, D2D1_COLOR_F)],
        rim_stops: &[(f32, D2D1_COLOR_F)],
    ) {
        let Some(t) = &self.target else {
            return;
        };
        if let (Some(geom), Some(fill)) = (
            self.shelf_body_geometry(x, y, w, h, rad),
            self.create_vgrad_brush(y, y + h, fill_stops),
        ) {
            let brush: ID2D1Brush = fill.into();
            unsafe { t.FillGeometry(&geom, &brush, None::<&ID2D1Brush>) };
        }
        if let (Some(rim_geom), Some(rim)) = (
            self.shelf_rim_geometry(x + 0.5, y + 0.75, w - 1.0, h - 0.75, rad),
            self.create_vgrad_brush(y, y + h, rim_stops),
        ) {
            let brush: ID2D1Brush = rim.into();
            unsafe { t.DrawGeometry(&rim_geom, &brush, 1.5, None::<&ID2D1StrokeStyle>) };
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
                Vector2 { X: x1, Y: y1 },
                Vector2 { X: x2, Y: y2 },
                b,
                width,
                None::<&ID2D1StrokeStyle>,
            );
        }
    }

    fn fill_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, rgb: u32, alpha: f32) {
        let (Some(t), Some(b)) = (&self.target, &self.brush) else {
            return;
        };
        unsafe {
            b.SetColor(&Self::rgba(rgb, alpha));
            t.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: rx,
                    radiusY: ry,
                },
                b,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_ring(&self, cx: f32, cy: f32, r: f32, thickness: f32, ratio: f32, rgb: u32, track_rgb: u32, alpha: f32) {
        let (Some(f), Some(t), Some(b)) = (&self.factory, &self.target, &self.brush) else {
            return;
        };
        unsafe {
            b.SetColor(&Self::rgba(track_rgb, 0.22 * alpha));
            t.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: r,
                    radiusY: r,
                },
                b,
                thickness,
                None::<&ID2D1StrokeStyle>,
            );
            let ratio = ratio.clamp(0.0, 1.0);
            if ratio <= 0.01 {
                return;
            }
            if ratio >= 0.999 {
                b.SetColor(&Self::rgba(rgb, 0.96 * alpha));
                t.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy },
                        radiusX: r,
                        radiusY: r,
                    },
                    b,
                    thickness,
                    None::<&ID2D1StrokeStyle>,
                );
                return;
            }
            let sa = -std::f32::consts::FRAC_PI_2;
            let ea = sa + ratio * std::f32::consts::TAU;
            if let Ok(geom) = f.CreatePathGeometry() {
                if let Ok(sink) = geom.Open() {
                    sink.BeginFigure(
                        Vector2 {
                            X: cx + sa.cos() * r,
                            Y: cy + sa.sin() * r,
                        },
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: Vector2 {
                            X: cx + ea.cos() * r,
                            Y: cy + ea.sin() * r,
                        },
                        size: D2D_SIZE_F { width: r, height: r },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: if ratio > 0.5 {
                            D2D1_ARC_SIZE_LARGE
                        } else {
                            D2D1_ARC_SIZE_SMALL
                        },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    if sink.Close().is_ok() {
                        b.SetColor(&Self::rgba(rgb, 0.96 * alpha));
                        t.DrawGeometry(&geom, b, thickness, None::<&ID2D1StrokeStyle>);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_dot_matrix(&self, text: &str, x: f32, cy: f32, pitch: f32, dot_r: f32, rgb: u32, alpha: f32) {
        let h_dots = 7.0 * pitch;
        let top = cy - h_dots * 0.5 + pitch * 0.5;
        let mut cx = x;
        for ch in text.chars() {
            if ch == ':' {
                self.fill_ellipse(cx + pitch * 0.4, top + 2.0 * pitch, dot_r, dot_r, rgb, alpha * 0.95);
                self.fill_ellipse(cx + pitch * 0.4, top + 4.0 * pitch, dot_r, dot_r, rgb, alpha * 0.95);
                cx += pitch * 2.2;
                continue;
            }
            let glyph = litewall_core::widgets::dot_glyph_5x7(ch);
            for (row, &bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if (bits >> (4 - col)) & 1 == 1 {
                        self.fill_ellipse(
                            cx + col as f32 * pitch,
                            top + row as f32 * pitch,
                            dot_r,
                            dot_r,
                            rgb,
                            alpha,
                        );
                    }
                }
            }
            cx += pitch * 6.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn sparkline(&self, x: f32, y: f32, w: f32, h: f32, history: &VecDeque<f32>, rgb: u32, alpha: f32) {
        if history.len() < 2 || w < 12.0 || h < 6.0 {
            return;
        }
        let (Some(f), Some(t), Some(b)) = (&self.factory, &self.target, &self.brush) else {
            return;
        };
        let Ok(geom) = (unsafe { f.CreatePathGeometry() }) else {
            return;
        };
        let Ok(sink) = (unsafe { geom.Open() }) else {
            return;
        };
        let n = history.len();
        let step_x = w / (n - 1) as f32;
        unsafe {
            for (i, &pct) in history.iter().enumerate() {
                let norm = (pct / 100.0).clamp(0.0, 1.0);
                let px = x + i as f32 * step_x;
                let py = y + h - norm * h;
                if i == 0 {
                    sink.BeginFigure(Vector2 { X: px, Y: py }, D2D1_FIGURE_BEGIN_HOLLOW);
                } else {
                    sink.AddLine(Vector2 { X: px, Y: py });
                }
            }
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                b.SetColor(&Self::rgba(rgb, alpha));
                t.DrawGeometry(&geom, b, 1.35, None::<&ID2D1StrokeStyle>);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn label(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        rgb: u32,
        alpha: f32,
        weight: u8,
        shadow_alpha: f32,
    ) {
        if text.is_empty() {
            return;
        }
        let Some(fmt) = self.get_font(size, weight) else {
            return;
        };
        let (Some(t), Some(b)) = (&self.target, &self.brush) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        if shadow_alpha > 0.01 {
            unsafe {
                b.SetColor(&Self::rgba(0x000000, shadow_alpha));
                t.DrawText(
                    &wide,
                    &fmt,
                    &D2D_RECT_F {
                        left: x,
                        top: y + 1.0,
                        right: x + w,
                        bottom: y + h + 1.0,
                    },
                    b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
        unsafe {
            b.SetColor(&Self::rgba(rgb, alpha));
            t.DrawText(
                &wide,
                &fmt,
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RenderSignature {
    cells: Vec<(String, String, String)>,
    style: String,
    style_preset: String,
    accent_theme: String,
    show_clock: bool,
    show_battery: bool,
    battery_pct: Option<u8>,
    clock_minute: u32,
    adaptive_tint_rgb: u32,
    opacity: u8,
    corner_radius: u8,
    compact: bool,
    tight: bool,
    light_theme: bool,
    wallpaper_is_light: bool,
    w_px: i32,
    h_px: i32,
    dpi: u32,
}

#[derive(Clone)]
struct HudVisualExtras<'a> {
    style_preset: &'a str,
    accent_theme: &'a str,
    show_clock: bool,
    show_battery: bool,
    clock_text: &'a str,
    battery_pct: Option<u8>,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    cpu_history: &'a VecDeque<f32>,
}

fn hud_led_rgb(accent_theme: &str, load_ratio: f32, adaptive_tint_rgb: u32, light_theme: bool) -> u32 {
    match accent_theme {
        "status" => {
            if load_ratio >= 0.80 {
                0xFF5A5F
            } else if load_ratio >= 0.50 {
                0xFFB020
            } else {
                0x2CE69B
            }
        }
        "wallpaper" => {
            if adaptive_tint_rgb != 0 {
                adaptive_tint_rgb
            } else {
                0x7A8CFF
            }
        }
        _ => {
            if light_theme {
                0x222222
            } else {
                0xFFFFFF
            }
        }
    }
}

fn hud_load_tag(ratio: f32) -> &'static str {
    if ratio >= 0.80 {
        "High"
    } else if ratio >= 0.45 {
        "Active"
    } else {
        "Idle"
    }
}

struct HudMonitorWindow {
    hwnd: HWND,
    dib: Option<LayeredDib>,
    visible: bool,
    last_rect: Option<RECT>,
    last_sig: Option<RenderSignature>,
}

impl Drop for HudMonitorWindow {
    fn drop(&mut self) {
        self.dib = None;
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

pub struct TaskbarHudController {
    telemetry: Option<SystemTelemetry>,
    last_sample: TelemetrySample,
    last_sample_at: Option<Instant>,
    last_sample_us: u32,
    canvas: PremulHudCanvas,
    windows: HashMap<isize, HudMonitorWindow>,
    smooth: crate::smooth_hud::SmoothHudManager,
    visible_monitors: u32,
    redraw_count: u64,
    last_enabled: bool,
    last_cells: Vec<HudMetricCell>,
    last_style: String,
    cached_left_aligned: bool,
    cached_light_theme: bool,
    cached_search_mode: u32,
    last_shell_probe: Option<Instant>,
    cpu_history: VecDeque<f32>,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    battery_pct: Option<u8>,
    last_power_poll: Option<Instant>,
    hidden_no_space: bool,
    win32_geoms: HashMap<isize, (Instant, Win32TaskbarGeometry)>,
    last_live_bounds: HashMap<isize, (u8, TaskbarLiveBounds)>,
    cached_taskbars: (Option<Instant>, bool, Vec<crate::taskbar::TaskbarWindow>),
    cached_fs_state: HashMap<isize, (Instant, bool)>,
}

impl Default for TaskbarHudController {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskbarHudController {
    pub fn new() -> Self {
        Self {
            telemetry: None,
            last_sample: TelemetrySample::default(),
            last_sample_at: None,
            last_sample_us: 0,
            canvas: PremulHudCanvas::new(),
            windows: HashMap::new(),
            smooth: crate::smooth_hud::SmoothHudManager::new(),
            visible_monitors: 0,
            redraw_count: 0,
            last_enabled: false,
            last_cells: Vec::new(),
            last_style: "normal".into(),
            cached_left_aligned: false,
            cached_light_theme: false,
            cached_search_mode: 3,
            last_shell_probe: None,
            cpu_history: VecDeque::with_capacity(16),
            adaptive_tint_rgb: 0,
            wallpaper_is_light: false,
            battery_pct: None,
            last_power_poll: None,
            hidden_no_space: false,
            win32_geoms: HashMap::new(),
            last_live_bounds: HashMap::new(),
            cached_taskbars: (None, false, Vec::new()),
            cached_fs_state: HashMap::new(),
        }
    }

    pub fn last_sample_age(&self) -> Option<Duration> {
        self.last_sample_at.map(|t| t.elapsed())
    }

    pub fn set_adaptive_tint(&mut self, rgb: u32, is_light: bool) {
        self.adaptive_tint_rgb = rgb;
        self.wallpaper_is_light = is_light;
    }

    /// Computes fixed invariant `(left_w_dip, right_w_dip)` reservations for Smooth multi-island
    /// centering so the TAP centers `[Left HUD] 8px [App Dock] 8px [System Tray] 8px [Right Storage]`
    /// with zero feedback oscillation.
    pub fn desired_smooth_widths(
        &self,
        settings: &TaskbarHudSettings,
        ctx: &HudTaskbarContext,
    ) -> (f32, f32) {
        if !settings.enabled || !settings.any_metric_enabled() || !ctx.taskbar_enabled || ctx.effective_style != "islands" {
            return (0.0, 0.0);
        }
        let bar = ctx
            .bar_bounds
            .iter()
            .filter(|b| b.bar_width_dip >= 240.0)
            .max_by(|a, b| a.bar_width_dip.total_cmp(&b.bar_width_dip));
        let (bar_w, core_w) = match bar {
            Some(b) => {
                let dock_w = (b.content_right_dip - b.content_left_dip).max(0.0);
                let tray_w = if b.tray_right_dip > b.tray_left_dip {
                    b.tray_right_dip - b.tray_left_dip
                } else {
                    0.0
                };
                let cw = if tray_w > 1.0 {
                    dock_w + crate::smooth_hud::SMOOTH_GAP_DIP + tray_w
                } else {
                    dock_w
                };
                (b.bar_width_dip, cw)
            }
            None => (1707.0, 760.0),
        };
        let spare = (bar_w - core_w - 40.0).max(0.0);
        let right_w = crate::smooth_hud::smooth_pill_width(
            crate::smooth_hud::SmoothPillKind::StorageFree,
            settings.compact,
        );
        let reserve_r = if spare >= right_w + crate::smooth_hud::SMOOTH_GAP_DIP + 150.0 {
            right_w
        } else {
            0.0
        };
        let left_budget = (spare
            - if reserve_r > 0.0 {
                reserve_r + crate::smooth_hud::SMOOTH_GAP_DIP
            } else {
                0.0
            }
            - crate::smooth_hud::SMOOTH_GAP_DIP)
            .max(0.0);
        let (left_pills, right_pill) = crate::smooth_hud::compute_smooth_pill_specs(
            settings,
            left_budget,
            reserve_r,
            reserve_r > 0.0,
        );
        let lw = crate::smooth_hud::total_group_width(&left_pills);
        let rw = right_pill.map_or(0.0, |p| p.w_dip);
        (lw, rw)
    }

    pub fn last_sample(&self) -> TelemetrySample {
        self.last_sample.clone()
    }

    pub fn apply_settings(&mut self, settings: &TaskbarHudSettings, ctx: &HudTaskbarContext) {
        self.last_shell_probe = None;
        let mut owned = self.telemetry.take().unwrap_or_default();
        self.refresh_internal(settings, ctx, &mut owned, false);
        self.telemetry = Some(owned);
    }

    pub fn service(&mut self, settings: &TaskbarHudSettings, ctx: &HudTaskbarContext) {
        let mut owned = self.telemetry.take().unwrap_or_default();
        let should_poll = if let Some(last) = self.last_sample_at {
            last.elapsed() >= Duration::from_millis(u64::from(settings.refresh_ms))
        } else {
            true
        };
        self.refresh_internal(settings, ctx, &mut owned, should_poll);
        self.telemetry = Some(owned);
    }

    pub fn sync_with_telemetry(
        &mut self,
        settings: &TaskbarHudSettings,
        ctx: &HudTaskbarContext,
        telemetry: &mut SystemTelemetry,
        poll_if_due: bool,
    ) {
        let should_poll = poll_if_due
            && self
                .last_sample_at
                .is_none_or(|last| last.elapsed() >= Duration::from_millis(u64::from(settings.refresh_ms)));
        self.refresh_internal(settings, ctx, telemetry, should_poll);
    }

    pub fn next_deadline(
        &self,
        settings: &TaskbarHudSettings,
        session_blocked: bool,
    ) -> Option<Instant> {
        if !settings.enabled || !settings.any_metric_enabled() || session_blocked {
            return None;
        }
        let mut interval = Duration::from_millis(u64::from(settings.refresh_ms));
        if self.visible_monitors == 0 && self.last_sample_at.is_some() {
            interval = interval.max(Duration::from_millis(3000));
        }
        Some(match self.last_sample_at {
            Some(prev) => prev + interval,
            None => Instant::now(),
        })
    }

    pub fn release_surface_caches(&mut self) {
        self.canvas.release_surface_caches();
        self.smooth.release_caches();
        for win in self.windows.values_mut() {
            if !win.visible {
                win.dib = None;
                win.last_sig = None;
            }
        }
    }

    pub fn trim_smooth_gpu(&self) {
        self.smooth.trim_gpu();
    }

    pub fn invalidate_smooth_surfaces(&mut self) {
        self.smooth.invalidate_surfaces();
        self.cached_taskbars = (None, false, Vec::new());
    }

    pub fn restore(&mut self) {
        self.windows.clear();
        self.smooth.restore();
        self.canvas.release_surface_caches();
        self.visible_monitors = 0;
        self.last_enabled = false;
        self.last_sample = TelemetrySample::default();
        self.last_sample_at = None;
        self.last_shell_probe = None;
        self.last_cells.clear();
        self.last_style = "normal".into();
        self.hidden_no_space = false;
        self.win32_geoms.clear();
        self.last_live_bounds.clear();
        self.cached_taskbars = (None, false, Vec::new());
    }

    pub fn status_json(&self) -> Json {
        let summary = if self.visible_monitors == 0 && self.hidden_no_space {
            "Taskbar full — HUD hidden to avoid overlapping icons (try Compact layout or smaller Search)"
                .to_string()
        } else if self.last_cells.is_empty() {
            "Taskbar stats off".to_string()
        } else {
            self.last_cells
                .iter()
                .map(|c| c.compact_text.as_str())
                .collect::<Vec<_>>()
                .join(" · ")
        };
        let mut out = Json::object();
        out.set("enabled", self.last_enabled)
            .set("visible_monitors", f64::from(self.visible_monitors))
            .set("style", self.last_style.clone())
            .set("status_note", summary)
            .set("cpu_pct", f64::from(self.last_sample.cpu_pct))
            .set("cpu_ghz", f64::from(self.last_sample.cpu_ghz))
            .set("ram_pct", f64::from(self.last_sample.ram_pct))
            .set("gpu_pct", f64::from(self.last_sample.gpu_pct))
            .set("net_down_bps", self.last_sample.net_down_bps)
            .set("net_up_bps", self.last_sample.net_up_bps)
            .set(
                "ssd_bps",
                self.last_sample.ssd_read_bps + self.last_sample.ssd_write_bps,
            )
            .set("ssd_active_pct", f64::from(self.last_sample.ssd_active_pct))
            .set("sample_us", f64::from(self.last_sample_us))
            .set("redraw_count", self.redraw_count as f64);
        out
    }

    fn refresh_internal(
        &mut self,
        settings: &TaskbarHudSettings,
        ctx: &HudTaskbarContext,
        telemetry: &mut SystemTelemetry,
        force_poll: bool,
    ) {
        if !settings.enabled || !settings.any_metric_enabled() || ctx.session_blocked {
            self.restore();
            return;
        }
        self.last_enabled = settings.enabled;

        let own_pid = unsafe { GetCurrentProcessId() };
        let need_enum = self.cached_taskbars.0.is_none_or(|t| t.elapsed() >= Duration::from_secs(10))
            || self.cached_taskbars.1 != ctx.all_monitors
            || self.cached_taskbars.2.is_empty()
            || self
                .cached_taskbars
                .2
                .iter()
                .any(|b| !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(b.hwnd)).as_bool() });
        if need_enum {
            self.cached_taskbars = (Some(Instant::now()), ctx.all_monitors, enum_taskbars(ctx.all_monitors));
        } else {
            for b in &mut self.cached_taskbars.2 {
                let mut r = RECT::default();
                if unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(b.hwnd, &mut r) }.is_ok() {
                    b.rect = r;
                }
            }
        }
        let bars = self.cached_taskbars.2.clone();
        let keep_keys: HashSet<isize> = bars.iter().map(|b| b.hwnd.0 as isize).collect();
        self.windows.retain(|k, _| keep_keys.contains(k));

        // Pre-filter visible bars so we skip DXGI/network/power telemetry when hidden in fullscreen/auto-hide.
        let islands_mode = ctx.taskbar_enabled && ctx.effective_style == "islands";
        let mut active_bars = Vec::with_capacity(bars.len());
        for bar in bars {
            let key = bar.hwnd.0 as isize;
            let bar_w = bar.rect.right - bar.rect.left;
            let bar_h = bar.rect.bottom - bar.rect.top;
            let is_horizontal = bar_w >= bar_h && bar_h >= 24;
            let auto_hidden = taskbar_is_auto_hidden(bar.monitor, &bar.rect);
            // Smooth Islands stays visible beside normal maximized/borderless apps (#56) and hides
            // only for true exclusive D3D fullscreen.
            let is_fs = if islands_mode {
                crate::desktop::exclusive_d3d_fullscreen_active()
            } else if let Some(&(at, cached)) = self.cached_fs_state.get(&key) {
                let fg_desktop = unsafe {
                    let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
                    if fg.0.is_null() {
                        true
                    } else {
                        let mut cls = [0u16; 32];
                        let n = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(fg, &mut cls);
                        let s = String::from_utf16_lossy(&cls[..n.max(0) as usize]);
                        s == "Progman" || s == "WorkerW"
                    }
                };
                let iv = Duration::from_millis(if fg_desktop { 2000 } else { 400 });
                if at.elapsed() < iv {
                    cached
                } else {
                    let v = monitor_has_fullscreen(bar.hwnd, bar.monitor, own_pid);
                    self.cached_fs_state.insert(key, (Instant::now(), v));
                    v
                }
            } else {
                let v = monitor_has_fullscreen(bar.hwnd, bar.monitor, own_pid);
                self.cached_fs_state.insert(key, (Instant::now(), v));
                v
            };
            if !is_horizontal || auto_hidden || is_fs {
                if let Some(win) = self.windows.get_mut(&key) {
                    if win.visible && !win.hwnd.0.is_null() {
                        unsafe {
                            let _ = ShowWindow(win.hwnd, SW_HIDE);
                        }
                        win.visible = false;
                        win.dib = None;
                        win.last_sig = None;
                    }
                }
                continue;
            }
            active_bars.push((bar, key, bar_w, bar_h));
        }
        if active_bars.is_empty() {
            self.visible_monitors = 0;
            self.canvas.release_surface_caches();
            self.last_sample_at = Some(Instant::now());
            return;
        }

        let need_sample = force_poll
            || self.last_sample_at.is_none_or(|prev| {
                prev.elapsed() >= Duration::from_millis(u64::from(settings.refresh_ms))
            });
        if need_sample {
            let t0 = Instant::now();
            self.last_sample = telemetry.sample(settings);
            self.last_sample_us = t0.elapsed().as_micros().min(u128::from(u32::MAX)) as u32;
            self.last_sample_at = Some(Instant::now());
            if self.cpu_history.len() >= 16 {
                self.cpu_history.pop_front();
            }
            self.cpu_history.push_back(self.last_sample.cpu_pct);
        }

        let cells = build_hud_cells(settings, &self.last_sample);
        self.last_cells = cells.clone();
        let active_style = if ctx.taskbar_enabled {
            ctx.effective_style.as_str()
        } else {
            "normal"
        };
        self.last_style = active_style.to_string();

        let build = windows_build();
        let probe_due = self
            .last_shell_probe
            .is_none_or(|prev| prev.elapsed() >= Duration::from_secs(5));
        if probe_due {
            self.cached_left_aligned = read_taskbar_left_aligned(build);
            self.cached_light_theme = read_system_uses_light_theme();
            self.cached_search_mode = read_searchbox_taskbar_mode(build);
            self.last_shell_probe = Some(Instant::now());
        }
        let left_aligned = self.cached_left_aligned;
        let light_theme = self.cached_light_theme;
        let search_mode = self.cached_search_mode;

        if active_style == "islands" {
            // Smooth multi-island mode: hide legacy single-bar windows and render real GPU
            // modular micro-islands locked 8 DIP flanking the centered App Dock & System Tray.
            self.windows.clear();
            let keep_bars: Vec<isize> = active_bars.iter().map(|(_, k, _, _)| *k).collect();
            self.smooth.retain_monitors(&keep_bars);
            self.last_live_bounds.retain(|k, _| keep_bars.contains(k));
            let mut visible_now = 0u32;
            let mut any_hidden = false;
            for (bar, key, bar_w, bar_h) in active_bars {
                let dpi = dpi_for_window(bar.hwnd);
                let scale = dpi as f32 / 96.0;
                let bar_w_dip = bar_w as f32 / scale;
                let bar_h_dip = bar_h as f32 / scale;
                let pill_top_dip = 3.5f32;
                let pill_h_dip = (bar_h_dip - 9.0).clamp(32.0, 40.0);

                let valid_live = match_live_bar_bounds(&ctx.bar_bounds, key, bar_w_dip)
                    .filter(|b| b.content_left_dip >= 1.0 && b.content_right_dip > b.content_left_dip)
                    .cloned();
                let live = match valid_live {
                    Some(b) => {
                        self.last_live_bounds.insert(key, (0, b.clone()));
                        b
                    }
                    None => match self.last_live_bounds.get_mut(&key) {
                        Some((misses, cached)) if *misses < 3 => {
                            *misses += 1;
                            cached.clone()
                        }
                        _ => {
                            self.last_live_bounds.remove(&key);
                            any_hidden = true;
                            continue;
                        }
                    },
                };
                let avail_left =
                    (live.content_left_dip - crate::smooth_hud::SMOOTH_GAP_DIP - 10.0).max(0.0);
                let tray_end = if live.tray_right_dip > live.tray_left_dip {
                    live.tray_right_dip
                } else {
                    0.0
                };
                let avail_right = if tray_end > 1.0 {
                    (bar_w_dip - tray_end - crate::smooth_hud::SMOOTH_GAP_DIP - 10.0).max(0.0)
                } else {
                    0.0
                };
                let has_storage = self.smooth.storage_space(&settings.ssd_drive).is_some();
                let (left_pills, right_pill) = crate::smooth_hud::compute_smooth_pill_specs(
                    settings,
                    avail_left,
                    avail_right,
                    has_storage,
                );
                let mut showed = false;
                if !left_pills.is_empty() {
                    let lw = crate::smooth_hud::total_group_width(&left_pills);
                    let gx = (live.content_left_dip - crate::smooth_hud::SMOOTH_GAP_DIP - lw)
                        .max(8.0);
                    let (vis, painted) = self.smooth.sync_group(
                        bar.hwnd,
                        false,
                        &left_pills,
                        bar.rect.left,
                        bar.rect.top,
                        bar_w,
                        gx,
                        pill_top_dip,
                        pill_h_dip,
                        scale,
                        dpi,
                        &self.last_sample,
                        settings,
                        &self.cpu_history,
                        self.adaptive_tint_rgb,
                        ctx.adaptive_frost,
                        ctx.opacity,
                        ctx.rim_intensity,
                    );
                    showed |= vis;
                    if painted {
                        self.redraw_count += 1;
                    }
                } else {
                    let _ = self.smooth.sync_group(
                        bar.hwnd,
                        false,
                        &[],
                        bar.rect.left,
                        bar.rect.top,
                        bar_w,
                        0.0,
                        pill_top_dip,
                        pill_h_dip,
                        scale,
                        dpi,
                        &self.last_sample,
                        settings,
                        &self.cpu_history,
                        self.adaptive_tint_rgb,
                        ctx.adaptive_frost,
                        ctx.opacity,
                        ctx.rim_intensity,
                    );
                }
                if let Some(rp) = right_pill {
                    let rx = tray_end + crate::smooth_hud::SMOOTH_GAP_DIP;
                    let (vis, painted) = self.smooth.sync_group(
                        bar.hwnd,
                        true,
                        &[rp],
                        bar.rect.left,
                        bar.rect.top,
                        bar_w,
                        rx,
                        pill_top_dip,
                        pill_h_dip,
                        scale,
                        dpi,
                        &self.last_sample,
                        settings,
                        &self.cpu_history,
                        self.adaptive_tint_rgb,
                        ctx.adaptive_frost,
                        ctx.opacity,
                        ctx.rim_intensity,
                    );
                    showed |= vis;
                    if painted {
                        self.redraw_count += 1;
                    }
                } else {
                    let _ = self.smooth.sync_group(
                        bar.hwnd,
                        true,
                        &[],
                        bar.rect.left,
                        bar.rect.top,
                        bar_w,
                        0.0,
                        pill_top_dip,
                        pill_h_dip,
                        scale,
                        dpi,
                        &self.last_sample,
                        settings,
                        &self.cpu_history,
                        self.adaptive_tint_rgb,
                        ctx.adaptive_frost,
                        ctx.opacity,
                        ctx.rim_intensity,
                    );
                }
                if showed {
                    visible_now += 1;
                } else {
                    any_hidden = true;
                }
            }
            self.smooth.visible_monitors = visible_now;
            self.visible_monitors = visible_now;
            self.hidden_no_space = visible_now == 0 && any_hidden;
            return;
        }
        self.smooth.restore();

        let (normal_col_widths, tight_col_widths) =
            measure_hud_columns(&mut self.canvas, &cells, settings);
        let (hour, minute, _sec) = crate::session::local_hour_minute();
        let clock_text = format!("{hour:02}:{minute:02}");
        let clock_minute = u32::from(hour) * 60 + u32::from(minute);
        if settings.show_battery
            && self
                .last_power_poll
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(10))
        {
            self.last_power_poll = Some(Instant::now());
            let pwr = crate::widget_providers::read_power_snapshot(false);
            self.battery_pct = pwr.has_battery.then_some(pwr.battery_pct);
        }
        let is_bento = matches!(settings.style_preset.as_str(), "bento" | "dot_matrix");
        let extra_clock_w = if is_bento && settings.show_clock { 62.0 } else { 0.0 };
        let extra_bat_w = if is_bento && settings.show_battery && self.battery_pct.is_some() {
            38.0
        } else {
            0.0
        };
        let extra_w_dip = extra_clock_w + extra_bat_w;
        let mut visible_now = 0u32;
        let mut any_hidden_no_space = false;
        self.win32_geoms.retain(|k, _| keep_keys.contains(k));

        for (bar, key, bar_w, bar_h) in active_bars {

            let dpi = dpi_for_window(bar.hwnd);
            let scale = dpi as f32 / 96.0;
            let bar_w_dip = bar_w as f32 / scale;
            let bar_h_dip = bar_h as f32 / scale;

            let (pad_top_dip, pad_bottom_dip) = match active_style {
                "islands" => (3.0f32, 5.0f32),
                "shelf" | "notch" => (2.0f32, 0.0f32),
                "dock" => (2.0f32, 7.0f32),
                "tiles" => (5.0f32, 5.0f32),
                "frame" => (3.0f32, 5.0f32),
                "pill" => (
                    if ctx.margin_y > 4 {
                        f32::from(ctx.margin_y.clamp(4, 12))
                    } else {
                        3.0
                    },
                    if ctx.margin_y > 4 {
                        f32::from(ctx.margin_y.clamp(4, 12))
                    } else {
                        5.0
                    },
                ),
                _ => (3.0f32, 3.0f32),
            };
            let hud_h_dip = (bar_h_dip - pad_top_dip - pad_bottom_dip).max(24.0);

            let has_live_bounds = match_live_bar_bounds(&ctx.bar_bounds, key, bar_w_dip).is_some();
            let win32_geom = if left_aligned || !has_live_bounds {
                let stale = self
                    .win32_geoms
                    .get(&key)
                    .is_none_or(|(t, _)| t.elapsed() >= Duration::from_millis(500));
                if stale {
                    let probed = probe_win32_taskbar_geometry(bar.hwnd, bar.rect, scale);
                    self.win32_geoms.insert(key, (Instant::now(), probed.clone()));
                    probed
                } else {
                    self.win32_geoms
                        .get(&key)
                        .map(|(_, g)| g.clone())
                        .unwrap_or_default()
                }
            } else {
                Win32TaskbarGeometry::default()
            };
            let tray_left_win32_dip = win32_geom
                .tray_left_dip
                .or_else(|| read_tray_notify_left_dip(bar.hwnd, bar.rect.left, scale));
            let Some(mut placement) = solve_hud_placement_with_geom(
                key,
                bar.is_primary,
                bar_w_dip,
                active_style,
                &settings.style_preset,
                ctx,
                settings.avoid_widgets,
                left_aligned,
                search_mode,
                settings.compact,
                tray_left_win32_dip,
                &win32_geom,
                &normal_col_widths,
                &tight_col_widths,
            ) else {
                any_hidden_no_space = true;
                if let Some(win) = self.windows.get_mut(&key) {
                    if win.visible && !win.hwnd.0.is_null() {
                        unsafe {
                            let _ = ShowWindow(win.hwnd, SW_HIDE);
                        }
                        win.visible = false;
                        win.dib = None;
                        win.last_sig = None;
                    }
                }
                continue;
            };
            // Expand Bento width safely only when extra room remains inside the chosen pocket.
            let mut use_clock = settings.show_clock && is_bento;
            let mut use_bat = settings.show_battery && is_bento && self.battery_pct.is_some();
            if extra_w_dip > 0.0 {
                let expand_ok = |extra: f32| -> bool {
                    if placement.on_right_pocket {
                        placement.x_dip - extra >= placement.pocket_left_dip
                    } else {
                        placement.x_dip + placement.w_dip + extra <= placement.pocket_right_dip
                    }
                };
                if expand_ok(extra_w_dip) {
                    if placement.on_right_pocket {
                        placement.x_dip -= extra_w_dip;
                    }
                    placement.w_dip += extra_w_dip;
                } else if use_bat && expand_ok(extra_bat_w) {
                    if placement.on_right_pocket {
                        placement.x_dip -= extra_bat_w;
                    }
                    placement.w_dip += extra_bat_w;
                    use_clock = false;
                } else {
                    use_clock = false;
                    use_bat = false;
                }
            }
            let hud_x_px = bar.rect.left + (placement.x_dip * scale).round() as i32;
            let hud_w_px = (placement.w_dip * scale).round() as i32;
            let hud_y_px = bar.rect.top + (pad_top_dip * scale).round() as i32;
            let hud_h_px = (hud_h_dip * scale).round().max(24.0) as i32;
            let target_rect = RECT {
                left: hud_x_px,
                top: hud_y_px,
                right: hud_x_px + hud_w_px,
                bottom: hud_y_px + hud_h_px,
            };

            if hud_w_px < 24 || placement.visible_cell_count == 0 {
                if let Some(win) = self.windows.get_mut(&key) {
                    if win.visible && !win.hwnd.0.is_null() {
                        unsafe {
                            let _ = ShowWindow(win.hwnd, SW_HIDE);
                        }
                        win.visible = false;
                        win.dib = None;
                        win.last_sig = None;
                    }
                }
                continue;
            }

            let visible_cells = &cells[..placement.visible_cell_count];
            let sig = RenderSignature {
                cells: visible_cells
                    .iter()
                    .map(|c| (c.label.clone(), c.value.clone(), c.compact_text.clone()))
                    .collect(),
                style: active_style.to_string(),
                style_preset: settings.style_preset.clone(),
                accent_theme: settings.accent_theme.clone(),
                show_clock: use_clock,
                show_battery: use_bat,
                battery_pct: self.battery_pct,
                clock_minute: if use_clock { clock_minute } else { 0 },
                adaptive_tint_rgb: self.adaptive_tint_rgb,
                opacity: ctx.opacity,
                corner_radius: ctx.corner_radius,
                compact: settings.compact,
                tight: placement.tight,
                light_theme,
                wallpaper_is_light: self.wallpaper_is_light,
                w_px: hud_w_px,
                h_px: hud_h_px,
                dpi,
            };

            let entry = self.windows.entry(key).or_insert_with(|| HudMonitorWindow {
                hwnd: create_hud_window().unwrap_or_default(),
                dib: None,
                visible: false,
                last_rect: None,
                last_sig: None,
            });
            if entry.hwnd.0.is_null() {
                entry.hwnd = create_hud_window().unwrap_or_default();
                if entry.hwnd.0.is_null() {
                    continue;
                }
            }

            let need_redraw = entry.last_sig.as_ref() != Some(&sig)
                || entry.last_rect != Some(target_rect)
                || !entry.visible;

            if need_redraw {
                let recreate_dib = entry
                    .dib
                    .as_ref()
                    .is_none_or(|d| d.width != hud_w_px || d.height != hud_h_px);
                if recreate_dib {
                    entry.dib = LayeredDib::new(hud_w_px, hud_h_px);
                }
                if let Some(dib) = &entry.dib {
                    let render_w_dip = hud_w_px as f32 / scale;
                    let render_h_dip = hud_h_px as f32 / scale;
                    let extras = HudVisualExtras {
                        style_preset: &settings.style_preset,
                        accent_theme: &settings.accent_theme,
                        show_clock: use_clock,
                        show_battery: use_bat,
                        clock_text: &clock_text,
                        battery_pct: self.battery_pct,
                        adaptive_tint_rgb: self.adaptive_tint_rgb,
                        wallpaper_is_light: self.wallpaper_is_light,
                        cpu_history: &self.cpu_history,
                    };
                    draw_hud_scene(
                        &mut self.canvas,
                        dib,
                        scale,
                        render_w_dip,
                        render_h_dip,
                        visible_cells,
                        &placement.col_widths,
                        active_style,
                        ctx,
                        settings.compact,
                        placement.tight,
                        light_theme,
                        &extras,
                    );
                    let dst = POINT {
                        x: hud_x_px,
                        y: hud_y_px,
                    };
                    let sz = SIZE {
                        cx: hud_w_px,
                        cy: hud_h_px,
                    };
                    let src = POINT { x: 0, y: 0 };
                    let blend = BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    };
                    let ok = unsafe {
                        UpdateLayeredWindow(
                            entry.hwnd,
                            None,
                            Some(&dst),
                            Some(&sz),
                            Some(dib.dc),
                            Some(&src),
                            COLORREF(0),
                            Some(&blend),
                            ULW_ALPHA,
                        )
                    }
                    .is_ok();
                    if ok {
                        self.redraw_count += 1;
                    }
                }
                entry.last_sig = Some(sig);
                entry.last_rect = Some(target_rect);
            }

            if !entry.visible || is_bar_above_hud(bar.hwnd, entry.hwnd) {
                unsafe {
                    let _ = SetWindowPos(
                        entry.hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                entry.visible = true;
            }
            visible_now += 1;
        }

        self.visible_monitors = visible_now;
        self.hidden_no_space = visible_now == 0 && any_hidden_no_space;
    }
}

impl Drop for TaskbarHudController {
    fn drop(&mut self) {
        self.restore();
    }
}

#[derive(Clone, Debug, PartialEq)]
struct HudPlacement {
    x_dip: f32,
    w_dip: f32,
    visible_cell_count: usize,
    col_widths: Vec<f32>,
    tight: bool,
    pocket_left_dip: f32,
    pocket_right_dip: f32,
    on_right_pocket: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Win32TaskbarGeometry {
    tray_left_dip: Option<f32>,
    rebar_left_dip: Option<f32>,
    content_right_dip: Option<f32>,
}

type AccessibleObjectFromWindowFn =
    unsafe extern "system" fn(HWND, u32, *const GUID, *mut *mut c_void) -> windows::core::HRESULT;
type AccessibleChildrenFn =
    unsafe extern "system" fn(*mut c_void, i32, i32, *mut VARIANT, *mut i32) -> windows::core::HRESULT;

fn oleacc_fns() -> Option<(AccessibleObjectFromWindowFn, AccessibleChildrenFn)> {
    static FNS: OnceLock<Option<(usize, usize)>> = OnceLock::new();
    let pair = *FNS.get_or_init(|| unsafe {
        let m = GetModuleHandleW(windows::core::w!("oleacc.dll"))
            .or_else(|_| LoadLibraryW(windows::core::w!("oleacc.dll")))
            .ok()?;
        let obj_fn = GetProcAddress(m, PCSTR(c"AccessibleObjectFromWindow".as_ptr().cast()))?;
        let ch_fn = GetProcAddress(m, PCSTR(c"AccessibleChildren".as_ptr().cast()))?;
        Some((obj_fn as usize, ch_fn as usize))
    });
    pair.map(|(a, b)| unsafe {
        (
            std::mem::transmute::<usize, AccessibleObjectFromWindowFn>(a),
            std::mem::transmute::<usize, AccessibleChildrenFn>(b),
        )
    })
}

fn variant_i4(val: i32) -> VARIANT {
    let mut v = VARIANT::default();
    let inner = VARIANT_0_0 {
        vt: VT_I4,
        wReserved1: 0,
        wReserved2: 0,
        wReserved3: 0,
        Anonymous: VARIANT_0_0_0 { lVal: val },
    };
    v.Anonymous = VARIANT_0 {
        Anonymous: std::mem::ManuallyDrop::new(inner),
    };
    v
}

fn read_variant_i4(v: &VARIANT) -> Option<i32> {
    unsafe {
        let inner = &*v.Anonymous.Anonymous;
        if inner.vt == VT_I4 {
            Some(inner.Anonymous.lVal)
        } else {
            None
        }
    }
}

fn collect_msaa_max_right_px(
    acc: &IAccessible,
    children_fn: AccessibleChildrenFn,
    task_rect: &RECT,
    bar_w_px: i32,
    depth: u8,
) -> Option<i32> {
    let mut max_right: Option<i32> = None;
    if depth > 1 {
        return None;
    }
    let count = unsafe { acc.accChildCount() }.ok()?.clamp(0, 128);
    if count <= 0 {
        return None;
    }
    let mut children: Vec<VARIANT> = (0..count).map(|_| VARIANT::default()).collect();
    let mut obtained = 0i32;
    let hr = unsafe {
        children_fn(
            acc.as_raw(),
            0,
            count,
            children.as_mut_ptr(),
            &mut obtained,
        )
    };
    if hr.is_err() || obtained <= 0 {
        for v in &mut children {
            unsafe {
                let _ = VariantClear(v);
            }
        }
        return None;
    }
    const ROLE_SYSTEM_TOOLBAR: i32 = 22;
    const ROLE_SYSTEM_LIST: i32 = 33;
    const STATE_SYSTEM_INVISIBLE: i32 = 0x0000_8000;
    const STATE_SYSTEM_OFFSCREEN: i32 = 0x0001_0000;

    for v in children.iter_mut().take(obtained as usize) {
        let (vt, child_acc_opt, child_id_var) = unsafe {
            let inner = &*v.Anonymous.Anonymous;
            if inner.vt == VT_DISPATCH {
                let disp_opt = inner
                    .Anonymous
                    .pdispVal
                    .as_ref()
                    .map(IDispatch::clone);
                let sub = disp_opt.and_then(|d| d.cast::<IAccessible>().ok());
                (VT_DISPATCH, sub, variant_i4(0))
            } else if inner.vt == VT_I4 {
                let cid = inner.Anonymous.lVal;
                let sub = acc
                    .get_accChild(&variant_i4(cid))
                    .ok()
                    .and_then(|d| d.cast::<IAccessible>().ok());
                (VT_I4, sub, variant_i4(cid))
            } else {
                (inner.vt, None, variant_i4(0))
            }
        };

        if let Some(sub) = child_acc_opt {
            let self_var = variant_i4(0);
            let role = unsafe { sub.get_accRole(&self_var) }
                .ok()
                .and_then(|mut rv| {
                    let r = read_variant_i4(&rv);
                    unsafe {
                        let _ = VariantClear(&mut rv);
                    }
                    r
                })
                .unwrap_or(0);
            let state = unsafe { sub.get_accState(&self_var) }
                .ok()
                .and_then(|mut sv| {
                    let s = read_variant_i4(&sv);
                    unsafe {
                        let _ = VariantClear(&mut sv);
                    }
                    s
                })
                .unwrap_or(0);
            if (state & (STATE_SYSTEM_INVISIBLE | STATE_SYSTEM_OFFSCREEN)) == 0 {
                if matches!(role, ROLE_SYSTEM_TOOLBAR | ROLE_SYSTEM_LIST) && depth == 0 {
                    if let Some(r) =
                        collect_msaa_max_right_px(&sub, children_fn, task_rect, bar_w_px, depth + 1)
                    {
                        max_right = Some(max_right.map_or(r, |cur| cur.max(r)));
                    }
                } else {
                    let (mut l, mut t, mut w, mut h) = (0i32, 0i32, 0i32, 0i32);
                    if unsafe { sub.accLocation(&mut l, &mut t, &mut w, &mut h, &self_var) }.is_ok()
                        && w >= 12
                        && w <= (bar_w_px / 2).max(12)
                        && h >= 16
                        && l >= task_rect.left - 8
                        && l < task_rect.right + 8
                    {
                        let r = (l + w).min(task_rect.right);
                        max_right = Some(max_right.map_or(r, |cur| cur.max(r)));
                    }
                }
            }
        } else if vt == VT_I4 {
            let state = unsafe { acc.get_accState(&child_id_var) }
                .ok()
                .and_then(|mut sv| {
                    let s = read_variant_i4(&sv);
                    unsafe {
                        let _ = VariantClear(&mut sv);
                    }
                    s
                })
                .unwrap_or(0);
            if (state & (STATE_SYSTEM_INVISIBLE | STATE_SYSTEM_OFFSCREEN)) == 0 {
                let (mut l, mut t, mut w, mut h) = (0i32, 0i32, 0i32, 0i32);
                if unsafe { acc.accLocation(&mut l, &mut t, &mut w, &mut h, &child_id_var) }.is_ok()
                    && w >= 12
                    && w <= (bar_w_px / 2).max(12)
                    && h >= 16
                    && l >= task_rect.left - 8
                    && l < task_rect.right + 8
                {
                    let r = (l + w).min(task_rect.right);
                    max_right = Some(max_right.map_or(r, |cur| cur.max(r)));
                }
            }
        }

        unsafe {
            let _ = VariantClear(v);
        }
    }
    max_right
}

fn hwnd_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 96];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn probe_win32_taskbar_geometry(bar_hwnd: HWND, bar_rect: RECT, scale: f32) -> Win32TaskbarGeometry {
    let s = scale.max(1.0);
    let bar_w_px = (bar_rect.right - bar_rect.left).max(1);
    let mut out = Win32TaskbarGeometry::default();
    let mut rebar_hwnd = HWND::default();
    let mut rebar_rect = RECT::default();
    let mut right_edge_candidates: Vec<i32> = Vec::new();
    let mut max_left_content_px: Option<i32> = None;

    unsafe {
        let mut child = FindWindowExW(Some(bar_hwnd), None, PCWSTR::null(), PCWSTR::null())
            .unwrap_or_default();
        for _ in 0..48 {
            if child.0.is_null() {
                break;
            }
            if IsWindowVisible(child).as_bool() {
                let mut r = RECT::default();
                if GetWindowRect(child, &mut r).is_ok() && r.right > r.left && r.bottom > r.top {
                    let cls = hwnd_class_name(child);
                    if cls == "ReBarWindow32" || cls == "WorkerW" {
                        if rebar_hwnd.0.is_null() || cls == "ReBarWindow32" {
                            rebar_hwnd = child;
                            rebar_rect = r;
                            out.rebar_left_dip = Some((r.left - bar_rect.left) as f32 / s);
                        }
                    } else if matches!(
                        cls.as_str(),
                        "TrayNotifyWnd"
                            | "DynamicContent2"
                            | "TrayShowDesktopButtonWClass"
                            | "TrayInputIndicatorWClass"
                            | "ClockButton"
                    ) {
                        right_edge_candidates.push(r.left);
                    } else if r.right <= bar_rect.left + bar_w_px / 2 {
                        max_left_content_px =
                            Some(max_left_content_px.map_or(r.right, |cur| cur.max(r.right)));
                    }
                }
            }
            child = FindWindowExW(Some(bar_hwnd), Some(child), PCWSTR::null(), PCWSTR::null())
                .unwrap_or_default();
        }

        if let Some(min_right_px) = right_edge_candidates
            .into_iter()
            .filter(|&l| rebar_hwnd.0.is_null() || l >= rebar_rect.left + 80)
            .min()
        {
            out.tray_left_dip = Some((min_right_px - bar_rect.left) as f32 / s);
        }

        let mut task_list = HWND::default();
        if !rebar_hwnd.0.is_null() {
            let sw_cls = to_wide("MSTaskSwWClass");
            let sw = FindWindowExW(Some(rebar_hwnd), None, PCWSTR(sw_cls.as_ptr()), None)
                .unwrap_or_default();
            let mut sw_rect = RECT::default();
            if !sw.0.is_null() && GetWindowRect(sw, &mut sw_rect).is_ok() {
                let mut band =
                    FindWindowExW(Some(rebar_hwnd), None, PCWSTR::null(), PCWSTR::null())
                        .unwrap_or_default();
                for _ in 0..24 {
                    if band.0.is_null() {
                        break;
                    }
                    if band != sw && IsWindowVisible(band).as_bool() {
                        let mut br = RECT::default();
                        if GetWindowRect(band, &mut br).is_ok()
                            && br.right > br.left
                            && br.right <= sw_rect.left + 16
                        {
                            max_left_content_px =
                                Some(max_left_content_px.map_or(br.right, |cur| cur.max(br.right)));
                        }
                    }
                    band = FindWindowExW(Some(rebar_hwnd), Some(band), PCWSTR::null(), PCWSTR::null())
                        .unwrap_or_default();
                }
                let list_cls = to_wide("MSTaskListWClass");
                task_list = FindWindowExW(Some(sw), None, PCWSTR(list_cls.as_ptr()), None)
                    .unwrap_or_default();
            }
            if task_list.0.is_null() {
                let list_cls = to_wide("MSTaskListWClass");
                task_list = FindWindowExW(Some(rebar_hwnd), None, PCWSTR(list_cls.as_ptr()), None)
                    .unwrap_or_default();
            }
        }
        if !task_list.0.is_null() && IsWindowVisible(task_list).as_bool() {
            let mut tr = RECT::default();
            if GetWindowRect(task_list, &mut tr).is_ok() && tr.right > tr.left {
                if let Some((obj_from_win, children_fn)) = oleacc_fns() {
                    const OBJID_CLIENT: u32 = 0xFFFF_FFFC;
                    let mut raw_ptr: *mut c_void = std::ptr::null_mut();
                    let hr = obj_from_win(task_list, OBJID_CLIENT, &IAccessible::IID, &mut raw_ptr);
                    if hr.is_ok() && !raw_ptr.is_null() {
                        let acc = IAccessible::from_raw(raw_ptr);
                        if let Some(btn_right) =
                            collect_msaa_max_right_px(&acc, children_fn, &tr, bar_w_px, 0)
                        {
                            max_left_content_px = Some(
                                max_left_content_px.map_or(btn_right, |cur| cur.max(btn_right)),
                            );
                        }
                    }
                }
            }
        }
    }

    if let Some(px) = max_left_content_px {
        out.content_right_dip = Some(((px - bar_rect.left).max(0) as f32) / s);
    }
    out
}

fn hud_spacing(style: &str, style_preset: &str, compact: bool, tight: bool) -> (f32, f32, f32) {
    if matches!(style_preset, "bento" | "dot_matrix") {
        return (6.0, 0.0, 4.0);
    }
    let has_shell = matches!(style, "islands" | "shelf" | "notch" | "dock" | "tiles" | "frame");
    let (inner_pad, gap) = if tight {
        (
            if has_shell { 8.0 } else { 3.0 },
            if compact { 5.0 } else { 4.0 },
        )
    } else {
        (
            if has_shell { 12.0 } else { 4.0 },
            if compact { 8.0 } else { 7.0 },
        )
    };
    (inner_pad, 0.0, gap)
}

/// Returns a worst-case `(label, value, compact_text)` template for a metric cell.
/// Column widths are measured from these fixed templates, not from live values, so the
/// taskbar dock keeps the same width when numbers change.
fn hud_width_template(
    cell: &HudMetricCell,
    settings: &TaskbarHudSettings,
) -> (String, String, String) {
    match cell.accent_kind {
        ACCENT_CPU => {
            if settings.cpu_unit == "ghz" {
                ("CPU".into(), "9.9G".into(), "CPU 9.9G".into())
            } else {
                ("CPU".into(), "100%".into(), "CPU 100%".into())
            }
        }
        ACCENT_RAM => {
            let label = if settings.ram_unit == "free" {
                "FREE"
            } else {
                "RAM"
            };
            let (value, compact) = match settings.ram_unit.as_str() {
                "gb" | "free" => ("99.9G".to_string(), format!("{label} 99.9G")),
                "used_total" => ("99.9/128G".to_string(), format!("{label} 99.9/128G")),
                _ => ("100%".to_string(), format!("{label} 100%")),
            };
            (label.to_string(), value, compact)
        }
        ACCENT_GPU => {
            let label = if settings.gpu_unit.starts_with("vram") {
                "VRAM"
            } else {
                "GPU"
            };
            let value = if settings.gpu_unit == "vram_gb" {
                "99.9G"
            } else {
                "100%"
            };
            (
                label.to_string(),
                value.to_string(),
                format!("{label} {value}"),
            )
        }
        ACCENT_NET => match settings.net_unit.as_str() {
            "bits" => (
                "↓999Mb".into(),
                "↑999Mb".into(),
                "↓999Mb ↑999Mb".into(),
            ),
            "total" => ("NET".into(), "999M".into(), "NET 999M".into()),
            _ => (
                "↓99.9M".into(),
                "↑99.9M".into(),
                "↓99.9M ↑99.9M".into(),
            ),
        },
        ACCENT_SSD => match settings.ssd_unit.as_str() {
            "rw" => (
                "R 99.9M".into(),
                "W 99.9M".into(),
                "R99.9M W99.9M".into(),
            ),
            "pct" => ("SSD".into(), "100%".into(), "SSD 100%".into()),
            "free" => ("SSD(C:)".into(), "999G".into(), "SSD(C:) 999G".into()),
            _ => ("SSD".into(), "999M".into(), "SSD 999M".into()),
        },
        _ => ("--".into(), "--".into(), "--".into()),
    }
}

fn measure_hud_columns(
    canvas: &mut PremulHudCanvas,
    cells: &[HudMetricCell],
    settings: &TaskbarHudSettings,
) -> (Vec<f32>, Vec<f32>) {
    let compact = settings.compact;
    let mut normal_widths = Vec::with_capacity(cells.len());
    let mut tight_widths = Vec::with_capacity(cells.len());
    for cell in cells {
        let (label, value, compact_text) = hud_width_template(cell, settings);
        if compact {
            let measured = canvas.measure_text_width(&compact_text, 10.5, 1);
            let floor_w = if compact_text.contains('↓') || compact_text.contains('/') {
                86.0
            } else {
                54.0
            };
            normal_widths.push((measured + 8.0).max(floor_w));
            tight_widths.push(measured + 4.0);
        } else {
            let top_w = canvas.measure_text_width(&label, 9.0, 1);
            let bot_w = canvas.measure_text_width(&value, 11.5, 2);
            let measured = top_w.max(bot_w);
            let floor_w = if label.len() >= 4 || value.contains('/') {
                50.0
            } else {
                41.0
            };
            normal_widths.push((measured + 6.0).max(floor_w));
            tight_widths.push(measured + 4.0);
        }
    }
    (normal_widths, tight_widths)
}

fn total_hud_width(
    style: &str,
    style_preset: &str,
    compact: bool,
    tight: bool,
    col_widths: &[f32],
) -> f32 {
    if col_widths.is_empty() {
        return 0.0;
    }
    let (inner_pad, prism_stripe, gap) = hud_spacing(style, style_preset, compact, tight);
    let card_extra = if matches!(style_preset, "bento" | "dot_matrix") {
        6.0 * col_widths.len() as f32
    } else {
        0.0
    };
    let cols_sum: f32 = col_widths.iter().sum();
    let gaps = gap * (col_widths.len().saturating_sub(1)) as f32;
    inner_pad * 2.0 + prism_stripe + cols_sum + card_extra + gaps
}

#[cfg(test)]
fn compute_hud_layout(
    canvas: &mut PremulHudCanvas,
    cells: &[HudMetricCell],
    style: &str,
    compact: bool,
) -> (f32, Vec<f32>) {
    let (normal, _) = measure_hud_columns(
        canvas,
        cells,
        &TaskbarHudSettings {
            compact,
            ..TaskbarHudSettings::default()
        },
    );
    let total_w = total_hud_width(style, "minimal", compact, false, &normal);
    (total_w, normal)
}

fn fit_cells_in_budget(
    avail_dip: f32,
    style: &str,
    style_preset: &str,
    compact: bool,
    normal_widths: &[f32],
    tight_widths: &[f32],
) -> Option<(usize, f32, Vec<f32>, bool)> {
    let n = normal_widths.len().min(tight_widths.len());
    if n == 0 || !avail_dip.is_finite() || avail_dip <= 0.0 {
        return None;
    }
    let is_bento = matches!(style_preset, "bento" | "dot_matrix");
    let expand_cards = |slice: &[f32]| -> Vec<f32> {
        if is_bento {
            slice.iter().map(|w| w + 6.0).collect()
        } else {
            slice.to_vec()
        }
    };
    for count in (1..=n).rev() {
        let norm_slice = &normal_widths[..count];
        let norm_w = total_hud_width(style, style_preset, compact, false, norm_slice);
        if norm_w <= avail_dip {
            return Some((count, norm_w, expand_cards(norm_slice), false));
        }
        if !is_bento {
            let tight_slice = &tight_widths[..count];
            let tight_w = total_hud_width(style, style_preset, compact, true, tight_slice);
            if tight_w <= avail_dip {
                return Some((count, tight_w, tight_slice.to_vec(), true));
            }
        }
    }
    None
}

fn match_live_bar_bounds(
    bar_bounds: &[TaskbarLiveBounds],
    bar_hwnd: isize,
    bar_w_dip: f32,
) -> Option<&TaskbarLiveBounds> {
    if bar_hwnd != 0 {
        if let Some(exact) = bar_bounds
            .iter()
            .find(|b| b.hwnd == bar_hwnd && b.bar_width_dip >= 32.0)
        {
            return Some(exact);
        }
    }
    bar_bounds
        .iter()
        .filter(|b| (b.bar_width_dip - bar_w_dip).abs() <= 4.0)
        .min_by(|a, b| a.content_left_dip.total_cmp(&b.content_left_dip))
}

fn read_tray_notify_left_dip(bar_hwnd: HWND, bar_left_px: i32, scale: f32) -> Option<f32> {
    let tray_cls = to_wide("TrayNotifyWnd");
    let tray_hwnd = unsafe { FindWindowExW(Some(bar_hwnd), None, PCWSTR(tray_cls.as_ptr()), None) }
        .ok()
        .filter(|h| !h.0.is_null())?;
    let mut r = RECT::default();
    unsafe { GetWindowRect(tray_hwnd, &mut r) }.ok()?;
    Some((r.left - bar_left_px) as f32 / scale.max(1.0))
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn solve_hud_placement(
    bar_hwnd: isize,
    is_primary: bool,
    bar_w_dip: f32,
    style: &str,
    ctx: &HudTaskbarContext,
    avoid_widgets: bool,
    left_aligned: bool,
    search_mode: u32,
    compact: bool,
    tray_left_win32_dip: Option<f32>,
    normal_widths: &[f32],
    tight_widths: &[f32],
) -> Option<HudPlacement> {
    let empty_geom = Win32TaskbarGeometry::default();
    solve_hud_placement_with_geom(
        bar_hwnd,
        is_primary,
        bar_w_dip,
        style,
        "minimal",
        ctx,
        avoid_widgets,
        left_aligned,
        search_mode,
        compact,
        tray_left_win32_dip,
        &empty_geom,
        normal_widths,
        tight_widths,
    )
}

#[allow(clippy::too_many_arguments)]
fn solve_hud_placement_with_geom(
    bar_hwnd: isize,
    is_primary: bool,
    bar_w_dip: f32,
    style: &str,
    style_preset: &str,
    ctx: &HudTaskbarContext,
    avoid_widgets: bool,
    left_aligned: bool,
    search_mode: u32,
    compact: bool,
    tray_left_win32_dip: Option<f32>,
    win32_geom: &Win32TaskbarGeometry,
    normal_widths: &[f32],
    tight_widths: &[f32],
) -> Option<HudPlacement> {
    let has_shell = matches!(style, "islands" | "shelf" | "notch" | "dock" | "tiles" | "frame")
        || matches!(style_preset, "bento" | "dot_matrix");
    let gap_to_cluster = if has_shell { 10.0 } else { 8.0 };
    let live = match_live_bar_bounds(&ctx.bar_bounds, bar_hwnd, bar_w_dip);

    if !left_aligned {
        let base_left_dip = match style {
            "islands" | "shelf" | "notch" | "dock" | "tiles" | "frame" => 12.0,
            "pill" => f32::from(ctx.margin_x.clamp(12, 120)) + 16.0,
            "clear" => (if ctx.floating { f32::from(ctx.margin_x) } else { 0.0 }) + 14.0,
            _ => 14.0,
        };
        let left_dip = if let Some(b) = live.filter(|b| b.left_widget_right_dip > 0.5) {
            base_left_dip.max(b.left_widget_right_dip + 10.0)
        } else if avoid_widgets && is_primary {
            base_left_dip + 158.0
        } else {
            base_left_dip
        };
        let safe_right = if let Some(b) = live.filter(|b| b.content_left_dip > 1.0) {
            (b.content_left_dip - gap_to_cluster).max(0.0)
        } else {
            let search_w = match search_mode {
                0 => 0.0,
                1 => 48.0,
                2 => 228.0,
                _ => 112.0,
            };
            let island_pad = if has_shell { 36.0 } else { 0.0 };
            let min_cluster_w = 48.0 + search_w + 48.0 + 360.0 + island_pad;
            let est_left = ((bar_w_dip - min_cluster_w) * 0.5).max(0.0);
            (est_left - gap_to_cluster).min(bar_w_dip * 0.36).max(0.0)
        };
        let avail_left = (safe_right - left_dip).max(0.0);
        let left_pocket = fit_cells_in_budget(
            avail_left,
            style,
            style_preset,
            compact,
            normal_widths,
            tight_widths,
        )
        .map(|(k, w, cols, tight)| HudPlacement {
            x_dip: left_dip,
            w_dip: w,
            visible_cell_count: k,
            col_widths: cols,
            tight,
            pocket_left_dip: left_dip,
            pocket_right_dip: safe_right,
            on_right_pocket: false,
        });
        let right_pocket = live
            .filter(|b| b.content_right_dip > 0.0)
            .and_then(|b| {
                let tray_left = if b.tray_left_dip > 1.0 {
                    b.tray_left_dip
                } else {
                    tray_left_win32_dip?
                };
                let pocket_l = b.content_right_dip + gap_to_cluster;
                let pocket_r = tray_left - gap_to_cluster;
                let pocket_w = pocket_r - pocket_l;
                if pocket_w < 64.0 {
                    return None;
                }
                fit_cells_in_budget(
                    pocket_w,
                    style,
                    style_preset,
                    compact,
                    normal_widths,
                    tight_widths,
                )
                .map(|(k, w, cols, tight)| HudPlacement {
                    x_dip: pocket_r - w,
                    w_dip: w,
                    visible_cell_count: k,
                    col_widths: cols,
                    tight,
                    pocket_left_dip: pocket_l,
                    pocket_right_dip: pocket_r,
                    on_right_pocket: true,
                })
            });
        return match (left_pocket, right_pocket) {
            (Some(left), Some(right)) => {
                let right_is_better = right.visible_cell_count > left.visible_cell_count
                    || (right.visible_cell_count == left.visible_cell_count
                        && left.tight
                        && !right.tight);
                Some(if right_is_better { right } else { left })
            }
            (Some(left), None) => Some(left),
            (None, Some(right)) => Some(right),
            (None, None) => None,
        };
    }

    let safe_right = if let Some(b) = live.filter(|b| b.tray_left_dip > 1.0) {
        b.tray_left_dip - gap_to_cluster
    } else if let Some(tw) = win32_geom.tray_left_dip.or(tray_left_win32_dip) {
        tw - gap_to_cluster
    } else {
        bar_w_dip - (if is_primary { 270.0 } else { 128.0 }) - gap_to_cluster
    };
    let safe_left = if let Some(b) = live.filter(|b| b.content_right_dip > 1.0) {
        b.content_right_dip + gap_to_cluster
    } else if let Some(right_px) = win32_geom.content_right_dip.filter(|&v| v > 1.0) {
        right_px + gap_to_cluster
    } else if let Some(rebar_l) = win32_geom.rebar_left_dip.filter(|&v| v > 0.0) {
        rebar_l + 360.0 + gap_to_cluster
    } else {
        let search_w = match search_mode {
            0 => 0.0,
            1 => 48.0,
            2 => 228.0,
            _ => 112.0,
        };
        48.0 + search_w + 48.0 + 360.0
    };
    let avail = (safe_right - safe_left).max(0.0);
    let (k, w, cols, tight) = fit_cells_in_budget(
        avail,
        style,
        style_preset,
        compact,
        normal_widths,
        tight_widths,
    )?;
    Some(HudPlacement {
        x_dip: safe_right - w,
        w_dip: w,
        visible_cell_count: k,
        col_widths: cols,
        tight,
        pocket_left_dip: safe_left,
        pocket_right_dip: safe_right,
        on_right_pocket: true,
    })
}

fn smooth_hud_obsidian_rgb(adaptive_rgb: u32, is_top: bool) -> u32 {
    let base = if is_top { 0x12141Bu32 } else { 0x090A0Fu32 };
    if adaptive_rgb == 0 {
        return base;
    }
    let blend = |shift: u32| -> u32 {
        let a = ((base >> shift) & 0xFF) as f32;
        let b = ((adaptive_rgb >> shift) & 0xFF) as f32;
        (a * 0.84 + b * 0.16).round().clamp(0.0, 34.0) as u32
    };
    (blend(16) << 16) | (blend(8) << 8) | blend(0)
}

#[allow(clippy::too_many_arguments)]
fn draw_hud_scene(
    canvas: &mut PremulHudCanvas,
    dib: &LayeredDib,
    scale: f32,
    w: f32,
    h: f32,
    cells: &[HudMetricCell],
    col_widths: &[f32],
    style: &str,
    ctx: &HudTaskbarContext,
    compact: bool,
    tight: bool,
    light_theme: bool,
    extras: &HudVisualExtras<'_>,
) {
    let cpu_history = extras.cpu_history;
    if !canvas.begin(dib, scale) {
        return;
    }

    if matches!(extras.style_preset, "bento" | "dot_matrix") {
        let is_dot = extras.style_preset == "dot_matrix";
        let rad = (h * 0.34).clamp(8.0, 14.0);
        // Smoked frosted outer liquid glass pill frame (Video 2 Bento Glass!)
        let base_top = if is_dot { 0x101116 } else { 0x1A1D26 };
        let base_bot = if is_dot { 0x07080B } else { 0x0E1016 };
        let tint_rgb = if extras.adaptive_tint_rgb != 0 && extras.accent_theme == "wallpaper" {
            extras.adaptive_tint_rgb
        } else {
            base_top
        };
        canvas.fill_rounded_rect_grad(
            0.5,
            0.5,
            w - 1.0,
            h - 1.0,
            rad,
            &[
                (0.0, PremulHudCanvas::rgba(tint_rgb, 0.78)),
                (1.0, PremulHudCanvas::rgba(base_bot, 0.88)),
            ],
        );
        canvas.stroke_rounded_rect_grad(
            0.5,
            0.5,
            w - 1.0,
            h - 1.0,
            rad,
            1.0,
            &[
                (0.0, PremulHudCanvas::argb(0x8CFF_FFFF, 1.0)),
                (0.5, PremulHudCanvas::argb(0x1AFF_FFFF, 1.0)),
                (1.0, PremulHudCanvas::argb(0x38FF_FFFF, 1.0)),
            ],
        );
        let mut x = 6.0;
        if extras.show_clock {
            let cw = 56.0;
            canvas.fill_rounded_rect_grad(
                x,
                3.5,
                cw,
                h - 7.0,
                rad - 3.0,
                &[
                    (0.0, PremulHudCanvas::rgba(0xFFFFFF, 0.08)),
                    (1.0, PremulHudCanvas::rgba(0xFFFFFF, 0.03)),
                ],
            );
            canvas.draw_dot_matrix(extras.clock_text, x + 5.5, h * 0.5, 1.62, 0.70, 0xFFFFFF, 0.96);
            x += cw + 5.0;
        }
        if extras.show_battery {
            if let Some(pct) = extras.battery_pct {
                let bw = 32.0;
                let ring_col = if extras.accent_theme == "status" {
                    if pct <= 20 { 0xFF5A5F } else if pct <= 45 { 0xFFB020 } else { 0x2CE69B }
                } else {
                    hud_led_rgb(extras.accent_theme, 0.0, extras.adaptive_tint_rgb, false)
                };
                canvas.draw_ring(x + bw * 0.5, h * 0.5, (h * 0.32).min(12.0), 2.3, f32::from(pct) / 100.0, ring_col, 0xFFFFFF, 0.98);
                canvas.label(&format!("{pct}"), x, 0.0, bw, h, 8.8, 0xFFFFFF, 0.96, 2, 0.0);
                x += bw + 5.0;
            }
        }
        let avail_cols = (w - x - 6.0).max(20.0);
        let col_gap = 4.0;
        let count = cells.len().max(1);
        let total_req: f32 = col_widths.iter().sum::<f32>() + col_gap * (count - 1) as f32;
        let width_scale = if total_req > avail_cols { avail_cols / total_req } else { 1.0 };
        let short_bar = h <= 35.5;
        let card_top = if short_bar { 2.5 } else { 3.5 };
        let card_h = (h - card_top * 2.0).max(16.0);
        for (idx, (cell, &cw_raw)) in cells.iter().zip(col_widths.iter()).enumerate() {
            let cw = (cw_raw * width_scale).max(28.0);
            if x + cw > w - 4.0 && idx > 0 {
                break;
            }
            let led_rgb = hud_led_rgb(extras.accent_theme, cell.load_ratio, extras.adaptive_tint_rgb, false);
            canvas.fill_rounded_rect_grad(
                x,
                card_top,
                cw,
                card_h,
                (rad - 4.0).max(6.0),
                &[
                    (0.0, PremulHudCanvas::rgba(0xFFFFFF, 0.09)),
                    (1.0, PremulHudCanvas::rgba(0xFFFFFF, 0.025)),
                ],
            );
            canvas.label(
                &cell.label,
                x + 3.0,
                card_top + 0.5,
                cw - 6.0,
                if short_bar { 8.5 } else { 10.0 },
                if short_bar { 6.8 } else { 7.6 },
                0xCFD6E2,
                0.88,
                1,
                0.0,
            );
            if is_dot {
                let clean: String = cell
                    .value
                    .chars()
                    .filter(|ch| {
                        ch.is_ascii_alphanumeric()
                            || matches!(*ch, '.' | '%' | ':' | '↑' | '↓' | '/')
                    })
                    .collect();
                let pitch = if short_bar { 0.88 } else { 1.05 };
                let dw = clean.chars().count() as f32 * pitch * 6.0;
                let dx = x + ((cw - dw) * 0.5).max(3.0);
                canvas.draw_dot_matrix(
                    &clean,
                    dx,
                    if short_bar { h * 0.52 } else { h * 0.50 },
                    pitch,
                    pitch * 0.43,
                    0xFFFFFF,
                    0.96,
                );
            } else {
                canvas.label(
                    &cell.value,
                    x + 2.0,
                    if short_bar { card_top + 8.0 } else { 12.0 },
                    cw - 4.0,
                    if short_bar { 12.0 } else { 13.0 },
                    if short_bar { 9.6 } else { 10.6 },
                    0xFFFFFF,
                    0.98,
                    2,
                    0.0,
                );
            }
            // 8 segmented LED pill bars (Video 2 Bento Glass!)
            let segs = 8usize;
            let bar_w = (cw - 8.0).max(16.0);
            let seg_gap = 1.6;
            let seg_w = (bar_w - seg_gap * (segs - 1) as f32) / segs as f32;
            let lit = (cell.load_ratio.clamp(0.0, 1.0) * segs as f32).ceil() as usize;
            let sy = h - if short_bar { 5.5 } else { 8.0 };
            let stroke_w = if short_bar {
                1.9
            } else if is_dot {
                2.4
            } else {
                2.8
            };
            for s in 0..segs {
                let sx = x + 4.0 + s as f32 * (seg_w + seg_gap);
                let active = s < lit.max(if cell.load_ratio > 0.02 { 1 } else { 0 });
                let col = if active { led_rgb } else { 0xFFFFFF };
                let alpha = if active { 0.95 } else { 0.14 };
                canvas.line(sx, sy, sx + seg_w, sy, col, alpha, stroke_w);
            }
            if !is_dot && !short_bar && cw >= 42.0 && idx < 2 {
                canvas.label(hud_load_tag(cell.load_ratio), x + 2.0, h - 18.0, cw - 4.0, 7.0, 6.2, led_rgb, 0.84, 1, 0.0);
            }
            x += cw + col_gap;
        }
        canvas.end();
        return;
    }

    let t = f32::from(ctx.opacity.min(100)) / 100.0;
    let (inner_pad, prism_stripe, gap) = hud_spacing(style, "minimal", compact, tight);

    match style {
        "islands" => {
            let rad = if ctx.corner_radius > 0 {
                f32::from(ctx.corner_radius)
            } else {
                20.0
            }
            .min(h * 0.49);
            let top_rgb = smooth_hud_obsidian_rgb(extras.adaptive_tint_rgb, true);
            let bot_rgb = smooth_hud_obsidian_rgb(extras.adaptive_tint_rgb, false);
            let top_a = (0.76 + 0.18 * t).clamp(0.74, 0.94);
            let mid_a = (0.81 + 0.14 * t).clamp(0.79, 0.96);
            let bot_a = (0.86 + 0.10 * t).clamp(0.84, 0.97);
            canvas.fill_rounded_rect_grad(
                0.5,
                0.5,
                w - 1.0,
                h - 1.0,
                rad,
                &[
                    (0.0, PremulHudCanvas::rgba(top_rgb, top_a)),
                    (0.5, PremulHudCanvas::rgba(0x0C0E14, mid_a)),
                    (1.0, PremulHudCanvas::rgba(bot_rgb, bot_a)),
                ],
            );
            canvas.fill_rounded_rect_grad(
                1.0,
                1.0,
                w - 2.0,
                (h - 2.0).max(4.0),
                (rad - 0.5).max(1.0),
                &[
                    (0.0, PremulHudCanvas::rgba(0xFFFFFF, 0.08)),
                    (0.38, PremulHudCanvas::rgba(0xFFFFFF, 0.0)),
                ],
            );
            canvas.stroke_rounded_rect_grad(
                0.5,
                0.5,
                w - 1.0,
                h - 1.0,
                rad,
                1.0,
                &[
                    (0.0, PremulHudCanvas::argb(0x58FF_FFFF, 1.0)),
                    (0.42, PremulHudCanvas::argb(0x1CFF_FFFF, 1.0)),
                    (0.78, PremulHudCanvas::argb(0x10FF_FFFF, 1.0)),
                    (1.0, PremulHudCanvas::argb(0x2AFF_FFFF, 1.0)),
                ],
            );
        }
        "shelf" => {
            let rad = if ctx.corner_radius > 0 {
                f32::from(ctx.corner_radius)
            } else {
                20.0
            }
            .min(h - 2.0);
            let top_rgb = smooth_hud_obsidian_rgb(extras.adaptive_tint_rgb, true);
            let bot_rgb = smooth_hud_obsidian_rgb(extras.adaptive_tint_rgb, false);
            let top_a = (0.48 + 0.24 * t).clamp(0.46, 0.78);
            let bot_a = (0.58 + 0.22 * t).clamp(0.56, 0.84);
            canvas.draw_shelf_shell(
                0.5,
                0.5,
                w - 1.0,
                h - 0.5,
                rad,
                &[
                    (0.0, PremulHudCanvas::rgba(top_rgb, top_a)),
                    (0.55, PremulHudCanvas::rgba(0x141720, (top_a + bot_a) * 0.5)),
                    (1.0, PremulHudCanvas::rgba(bot_rgb, bot_a)),
                ],
                &[
                    (0.0, PremulHudCanvas::argb(0x88FF_FFFF, 1.0)),
                    (0.42, PremulHudCanvas::argb(0x2EFF_FFFF, 1.0)),
                    (0.78, PremulHudCanvas::argb(0x14FF_FFFF, 1.0)),
                    (1.0, PremulHudCanvas::argb(0x06FF_FFFF, 1.0)),
                ],
            );
            canvas.fill_rounded_rect_grad(
                1.0,
                1.0,
                w - 2.0,
                (h - 1.5).max(4.0),
                (rad - 0.5).max(1.0),
                &[
                    (0.0, PremulHudCanvas::rgba(0xFFFFFF, 0.11)),
                    (0.38, PremulHudCanvas::rgba(0xFFFFFF, 0.0)),
                ],
            );
        }
        "tiles" => {
            let rad = 9.0f32.min(h * 0.44);
            let (top_rgb, bot_rgb, top_a, bot_a, rim_top, rim_bot) = if extras.wallpaper_is_light {
                (
                    0x9FA5AE,
                    0x8B919B,
                    (0.42 + 0.22 * t).clamp(0.40, 0.72),
                    (0.52 + 0.22 * t).clamp(0.50, 0.80),
                    0x6CFF_FFFFu32,
                    0x2EFF_FFFFu32,
                )
            } else {
                (
                    0x1E222B,
                    0x141720,
                    (0.56 + 0.24 * t).clamp(0.54, 0.84),
                    (0.66 + 0.22 * t).clamp(0.64, 0.90),
                    0x4CFF_FFFFu32,
                    0x1EFF_FFFFu32,
                )
            };
            canvas.fill_rounded_rect_grad(
                0.5,
                0.5,
                w - 1.0,
                h - 1.0,
                rad,
                &[
                    (0.0, PremulHudCanvas::rgba(top_rgb, top_a)),
                    (1.0, PremulHudCanvas::rgba(bot_rgb, bot_a)),
                ],
            );
            canvas.stroke_rounded_rect_grad(
                0.5,
                0.5,
                w - 1.0,
                h - 1.0,
                rad,
                1.0,
                &[
                    (0.0, PremulHudCanvas::argb(rim_top, 1.0)),
                    (1.0, PremulHudCanvas::argb(rim_bot, 1.0)),
                ],
            );
        }
        "notch" => {
            let rad = if ctx.corner_radius > 0 {
                f32::from(ctx.corner_radius)
            } else {
                14.0
            }
            .min(h - 4.0);
            canvas.draw_notch_shell(
                0.5,
                0.5,
                w - 1.0,
                h - 0.5,
                rad,
                12.0,
                &[
                    (0.0, PremulHudCanvas::rgba(0x060608, 0.95)),
                    (1.0, PremulHudCanvas::rgba(0x030305, 0.98)),
                ],
                &[
                    (0.0, PremulHudCanvas::argb(0x76FF_FFFF, 1.0)),
                    (0.45, PremulHudCanvas::argb(0x28FF_FFFF, 1.0)),
                    (1.0, PremulHudCanvas::argb(0x06FF_FFFF, 1.0)),
                ],
            );
        }
        "dock" => {
            let rad = if ctx.corner_radius > 0 {
                f32::from(ctx.corner_radius)
            } else {
                22.0
            }
            .min(h * 0.49);
            let top_rgb = smooth_hud_obsidian_rgb(extras.adaptive_tint_rgb, true);
            let bot_rgb = smooth_hud_obsidian_rgb(extras.adaptive_tint_rgb, false);
            let top_a = (0.80 + 0.14 * t).clamp(0.78, 0.94);
            let bot_a = (0.86 + 0.08 * t).clamp(0.84, 0.95);
            canvas.fill_rounded_rect_grad(
                0.5,
                0.5,
                w - 1.0,
                h - 1.0,
                rad,
                &[
                    (0.0, PremulHudCanvas::rgba(top_rgb, top_a)),
                    (0.5, PremulHudCanvas::rgba(0x0C0E14, (top_a + bot_a) * 0.5)),
                    (1.0, PremulHudCanvas::rgba(bot_rgb, bot_a)),
                ],
            );
            canvas.fill_rounded_rect_grad(
                1.0,
                1.0,
                w - 2.0,
                (h - 2.0).max(4.0),
                (rad - 0.5).max(1.0),
                &[
                    (0.0, PremulHudCanvas::rgba(0xFFFFFF, 0.07)),
                    (0.38, PremulHudCanvas::rgba(0xFFFFFF, 0.0)),
                ],
            );
            canvas.stroke_rounded_rect_grad(
                0.5,
                0.5,
                w - 1.0,
                h - 1.0,
                rad,
                1.0,
                &[
                    (0.0, PremulHudCanvas::argb(0x58FF_FFFF, 1.0)),
                    (0.45, PremulHudCanvas::argb(0x1EFF_FFFF, 1.0)),
                    (1.0, PremulHudCanvas::argb(0x2AFF_FFFF, 1.0)),
                ],
            );
        }
        "frame" => {
            let rad = if ctx.corner_radius > 0 {
                f32::from(ctx.corner_radius.min(8))
            } else {
                6.0
            };
            let fill_a = (0.14 + 0.50 * t).clamp(0.10, 0.72);
            canvas.fill_rounded_rect_grad(
                0.75,
                0.75,
                w - 1.5,
                h - 1.5,
                rad,
                &[
                    (0.0, PremulHudCanvas::rgba(0x0A0A0A, fill_a)),
                    (1.0, PremulHudCanvas::rgba(0x080808, fill_a)),
                ],
            );
            canvas.stroke_rounded_rect_grad(
                0.75,
                0.75,
                w - 1.5,
                h - 1.5,
                rad,
                1.25,
                &[
                    (0.0, PremulHudCanvas::argb(0xC4FF_FFFF, 1.0)),
                    (0.5, PremulHudCanvas::argb(0x70FF_FFFF, 1.0)),
                    (1.0, PremulHudCanvas::argb(0x92FF_FFFF, 1.0)),
                ],
            );
        }
        _ => {}
    }

    let has_shell = matches!(style, "islands" | "shelf" | "notch" | "dock" | "tiles" | "frame");

    // Strictly high-contrast palette: flip to deep charcoal ink on light OS bars
    // and on transparent Clear / Tiles HUDs sitting over bright wallpapers.
    let dark_ink = (matches!(style, "normal" | "opaque") && light_theme)
        || (matches!(style, "clear" | "tiles" | "rail") && extras.wallpaper_is_light);
    let (base_lbl_rgb, base_val_rgb, shadow_a, lbl_alpha) = if dark_ink {
        (0x3A3A3A, 0x101010, 0.0, 0.90)
    } else if style == "clear" || style == "rail" {
        (0xD8D8D8, 0xFFFFFF, 0.68, 0.90)
    } else if has_shell {
        (0xB8C0CC, 0xF8FAFC, 0.25, 0.90)
    } else if style == "pill" {
        (0xCCCCCC, 0xFAFAFA, 0.48, 0.88)
    } else {
        (0xB4B4B4, 0xF5F5F5, 0.35, 0.88)
    };

    let mut cur_x = inner_pad + prism_stripe;
    let label_y = ((h - 26.0) * 0.5).max(2.0);
    let value_y = label_y + 10.5;
    let bar_y = (h - 4.5).max(value_y + 12.0);
    for (idx, (cell, &cw)) in cells.iter().zip(col_widths.iter()).enumerate() {
        if idx > 0 {
            let sep_x = cur_x - gap * 0.5;
            let (sep_rgb, sep_a, sep_y0, sep_y1) = if dark_ink {
                (0x000000, 0.16, 8.0, (h - 8.0).max(10.0))
            } else if has_shell {
                (0xFFFFFF, 0.12, 9.0, (h - 9.0).max(11.0))
            } else {
                (0xFFFFFF, 0.18, 8.0, (h - 8.0).max(10.0))
            };
            canvas.line(sep_x, sep_y0, sep_x, sep_y1, sep_rgb, sep_a, 0.8);
        }

        let val_rgb = if cell.load_ratio >= 0.92 {
            if dark_ink {
                0x000000
            } else {
                0xFFFFFF
            }
        } else {
            base_val_rgb
        };

        if compact {
            canvas.label(
                &cell.compact_text,
                cur_x,
                1.0,
                cw,
                h - 2.0,
                10.2,
                val_rgb,
                0.96,
                1,
                shadow_a,
            );
        } else {
            let is_split = cell.label.starts_with('↓') || cell.label.starts_with("R ");
            let top_rgb = if is_split { val_rgb } else { base_lbl_rgb };
            let top_alpha = if is_split { 0.94 } else { lbl_alpha };
            let top_size = if is_split { 9.2 } else { 8.2 };
            canvas.label(
                &cell.label,
                cur_x,
                label_y,
                cw,
                11.0,
                top_size,
                top_rgb,
                top_alpha,
                1,
                shadow_a,
            );
            canvas.label(
                &cell.value,
                cur_x,
                value_y,
                cw,
                14.0,
                if is_split { 9.2 } else { 11.0 },
                val_rgb,
                0.99,
                if is_split { 1 } else { 2 },
                shadow_a,
            );
            // Sleek Smooth-style mini CPU live sparkline wave (or 1.8px micro-load bar on RAM/GPU/SSD).
            if !is_split && cell.accent_kind != 3 && h >= 30.0 && bar_y + 1.5 <= h - 1.5 {
                let bx0 = cur_x + 4.0;
                let bw = (cw - 8.0).max(8.0);
                let (track_rgb, fill_rgb) = if dark_ink {
                    (0x000000, 0x222222)
                } else {
                    (0xFFFFFF, 0xE8EEF8)
                };
                if cell.accent_kind == 0 && cpu_history.len() >= 2 && bw >= 22.0 {
                    canvas.sparkline(
                        bx0,
                        (bar_y - 6.5).max(value_y + 9.0),
                        bw,
                        7.5,
                        cpu_history,
                        fill_rgb,
                        0.85,
                    );
                } else {
                    let bar_fill_rgb = if dark_ink {
                        0x222222
                    } else if cell.load_ratio >= 0.85 {
                        0xFFFFFF
                    } else {
                        0xE6ECF6
                    };
                    let fill = (bw * cell.load_ratio.clamp(0.0, 1.0)).max(2.0);
                    canvas.line(bx0, bar_y, bx0 + bw, bar_y, track_rgb, 0.16, 1.8);
                    canvas.line(
                        bx0,
                        bar_y,
                        bx0 + fill,
                        bar_y,
                        bar_fill_rgb,
                        if cell.load_ratio >= 0.85 { 0.98 } else { 0.80 },
                        1.8,
                    );
                }
            }
        }
        cur_x += cw + gap;
    }

    canvas.end();
}

fn read_searchbox_taskbar_mode(build: u32) -> u32 {
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Search");
    let value = to_wide("SearchboxTaskbarMode");
    let mut dword = if build >= 22000 { 3u32 } else { 2u32 };
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut dword as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    if status.0 == 0 {
        dword.min(3)
    } else if build >= 22000 {
        3
    } else {
        2
    }
}

fn read_taskbar_left_aligned(build: u32) -> bool {
    if build < 22000 {
        return true;
    }
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let value = to_wide("TaskbarAl");
    let mut dword = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut dword as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status.0 == 0 && dword == 0
}

fn taskbar_is_auto_hidden(mon: HMONITOR, bar_rect: &RECT) -> bool {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
        return false;
    }
    let vis_l = bar_rect.left.max(mi.rcMonitor.left);
    let vis_t = bar_rect.top.max(mi.rcMonitor.top);
    let vis_r = bar_rect.right.min(mi.rcMonitor.right);
    let vis_b = bar_rect.bottom.min(mi.rcMonitor.bottom);
    (vis_r - vis_l) <= 8 || (vis_b - vis_t) <= 8
}

fn is_bar_above_hud(bar_hwnd: HWND, hud_hwnd: HWND) -> bool {
    let mut cur = unsafe { GetWindow(hud_hwnd, GW_HWNDPREV) }.ok();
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

fn create_hud_window() -> Option<HWND> {
    let cls = to_wide(HUD_WINDOW_CLASS);
    let module = unsafe { GetModuleHandleW(None) }.ok()?;
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(hud_proc),
        hInstance: HINSTANCE(module.0),
        lpszClassName: PCWSTR(cls.as_ptr()),
        ..Default::default()
    };
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 && crate::error::last_error() != 1410 {
        return None;
    }
    let title = to_wide("Lite Wallpaper Taskbar Stats");
    unsafe {
        CreateWindowExW(
            WS_EX_LAYERED
                | WS_EX_TOPMOST
                | WS_EX_TRANSPARENT
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE,
            PCWSTR(cls.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            0,
            0,
            100,
            40,
            None,
            None,
            Some(HINSTANCE(module.0)),
            None,
        )
    }
    .ok()
    .filter(|h| !h.0.is_null())
}

unsafe extern "system" fn hud_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_offscreen_for_every_style_without_panic() {
        let mut canvas = PremulHudCanvas::new();
        let settings = TaskbarHudSettings::default();
        let sample = TelemetrySample {
            cpu_pct: 14.0,
            ram_pct: 52.0,
            gpu_available: true,
            gpu_pct: 8.0,
            net_down_bps: 1.5 * 1024.0 * 1024.0,
            net_up_bps: 120.0 * 1024.0,
            ssd_available: true,
            ssd_read_bps: 24.0 * 1024.0 * 1024.0,
            ssd_write_bps: 4.0 * 1024.0 * 1024.0,
            ssd_active_pct: 9.0,
            ..TelemetrySample::default()
        };
        let cells = build_hud_cells(&settings, &sample);
        for style in [
            "clear", "pill", "islands", "shelf", "notch", "dock", "frame", "rail", "opaque",
            "normal",
        ] {
            let (w_dip, col_widths) = compute_hud_layout(&mut canvas, &cells, style, false);
            assert!(w_dip > 100.0);
            let scale = 1.5f32;
            let dib = LayeredDib::new((w_dip * scale).round() as i32, 60).unwrap();
            let ctx = HudTaskbarContext {
                taskbar_enabled: style != "normal",
                effective_style: style.into(),
                opacity: 20,
                ..HudTaskbarContext::default()
            };
            let sample_hist: VecDeque<f32> = [18.0, 26.0, 22.0, 41.0, 35.0, 52.0, 44.0].into();
            let extras = HudVisualExtras {
                style_preset: "minimal",
                accent_theme: "mono",
                show_clock: false,
                show_battery: false,
                clock_text: "16:10",
                battery_pct: Some(76),
                adaptive_tint_rgb: 0x4A6B8A,
                wallpaper_is_light: false,
                cpu_history: &sample_hist,
            };
            draw_hud_scene(
                &mut canvas,
                &dib,
                scale,
                w_dip,
                40.0,
                &cells,
                &col_widths,
                style,
                &ctx,
                false,
                false,
                false,
                &extras,
            );
        }
        // Bento Liquid Glass (with dot-matrix clock + battery ring + Status LED) & Dot Matrix
        let out_dir = std::env::var("LITEWALL_HUD_AUDIT").ok();
        let sample_hist: VecDeque<f32> = [22.0, 31.0, 28.0, 54.0, 48.0, 62.0, 36.0].into();
        for (preset, theme, name) in [
            ("bento", "status", "hud-bento-status.png"),
            ("dot_matrix", "mono", "hud-dot-matrix.png"),
        ] {
            let (base_w, col_widths) = compute_hud_layout(&mut canvas, &cells, "islands", false);
            let w_dip = base_w + 100.0;
            let scale = 1.5f32;
            let dib = LayeredDib::new((w_dip * scale).round() as i32, 66).unwrap();
            let ctx = HudTaskbarContext {
                taskbar_enabled: true,
                effective_style: "islands".into(),
                opacity: 20,
                ..HudTaskbarContext::default()
            };
            let extras = HudVisualExtras {
                style_preset: preset,
                accent_theme: theme,
                show_clock: true,
                show_battery: true,
                clock_text: "16:10",
                battery_pct: Some(76),
                adaptive_tint_rgb: 0x5B86E5,
                wallpaper_is_light: false,
                cpu_history: &sample_hist,
            };
            draw_hud_scene(
                &mut canvas,
                &dib,
                scale,
                w_dip,
                44.0,
                &cells,
                &col_widths,
                "islands",
                &ctx,
                false,
                false,
                false,
                &extras,
            );
            if let Some(ref d) = out_dir {
                let _ = std::fs::create_dir_all(d);
                let len = (dib.width as usize) * (dib.height as usize) * 4;
                let px = unsafe { std::slice::from_raw_parts(dib.bits, len) };
                let _ = crate::imaging::save_png_from_bgra(
                    px,
                    dib.width as u32,
                    dib.height as u32,
                    &std::path::Path::new(d).join(name),
                    dib.width as u32,
                    dib.height as u32,
                );
            }
        }
    }

    fn fixture_widths() -> (Vec<f32>, Vec<f32>) {
        // Representative widths for CPU / RAM / GPU / NET / SSD cells
        let normal = vec![41.0, 41.0, 41.0, 50.0, 44.0];
        let tight = vec![34.0, 34.0, 34.0, 44.0, 38.0];
        (normal, tight)
    }

    #[test]
    fn screenshot2_narrow_monitor_never_overlaps_start_or_search() {
        let (normal, tight) = fixture_widths();
        let ctx = HudTaskbarContext {
            taskbar_enabled: true,
            effective_style: "shelf".into(),
            bar_bounds: vec![TaskbarLiveBounds {
                hwnd: 100,
                bar_width_dip: 1080.0,
                content_left_dip: 190.0,
                content_right_dip: 820.0,
                left_widget_right_dip: 0.0,
                tray_left_dip: 930.0,
                tray_right_dip: 0.0,
            }],
            ..HudTaskbarContext::default()
        };
        let p = solve_hud_placement(
            100,
            false,
            1080.0,
            "shelf",
            &ctx,
            false,
            false,
            2,
            false,
            None,
            &normal,
            &tight,
        )
        .expect("HUD should fit trimmed cells without overlapping Start");
        assert!(
            p.x_dip + p.w_dip <= 180.0,
            "HUD right edge {} collided with island left 190.0 (gap 10)",
            p.x_dip + p.w_dip
        );
        assert!(p.visible_cell_count >= 2 && p.visible_cell_count < 5);
    }

    #[test]
    fn wide_primary_monitor_fits_all_five_metrics() {
        let (normal, tight) = fixture_widths();
        let ctx = HudTaskbarContext {
            taskbar_enabled: true,
            effective_style: "shelf".into(),
            bar_bounds: vec![TaskbarLiveBounds {
                hwnd: 1,
                bar_width_dip: 1920.0,
                content_left_dip: 620.0,
                content_right_dip: 1280.0,
                left_widget_right_dip: 0.0,
                tray_left_dip: 1680.0,
                tray_right_dip: 0.0,
            }],
            ..HudTaskbarContext::default()
        };
        let p = solve_hud_placement(
            1, true, 1920.0, "shelf", &ctx, false, false, 2, false, None, &normal, &tight,
        )
        .expect("all 5 cells fit on 1920p");
        assert_eq!(p.visible_cell_count, 5);
        assert!(!p.tight);
        assert!(p.x_dip + p.w_dip <= 610.0);
    }

    #[test]
    fn multi_monitor_widgets_shift_applies_only_to_primary() {
        let (normal, tight) = fixture_widths();
        let ctx = HudTaskbarContext {
            taskbar_enabled: true,
            effective_style: "shelf".into(),
            bar_bounds: vec![
                TaskbarLiveBounds {
                    hwnd: 1,
                    bar_width_dip: 1920.0,
                    content_left_dip: 620.0,
                    content_right_dip: 1280.0,
                    left_widget_right_dip: 0.0,
                    tray_left_dip: 1680.0,
                    tray_right_dip: 0.0,
                },
                TaskbarLiveBounds {
                    hwnd: 2,
                    bar_width_dip: 1080.0,
                    content_left_dip: 190.0,
                    content_right_dip: 820.0,
                    left_widget_right_dip: 0.0,
                    tray_left_dip: 930.0,
                    tray_right_dip: 0.0,
                },
            ],
            ..HudTaskbarContext::default()
        };
        let primary = solve_hud_placement(
            1, true, 1920.0, "shelf", &ctx, true, false, 2, false, None, &normal, &tight,
        )
        .unwrap();
        let secondary = solve_hud_placement(
            2, false, 1080.0, "shelf", &ctx, true, false, 2, false, None, &normal, &tight,
        )
        .unwrap();
        assert!(primary.x_dip >= 170.0);
        assert_eq!(secondary.x_dip, 12.0);
        assert!(secondary.x_dip + secondary.w_dip <= 180.0);
    }

    #[test]
    fn fallback_without_tap_respects_full_search_box_on_1080_monitor() {
        let (normal, tight) = fixture_widths();
        let ctx = HudTaskbarContext {
            taskbar_enabled: true,
            effective_style: "shelf".into(),
            bar_bounds: Vec::new(),
            ..HudTaskbarContext::default()
        };
        let p = solve_hud_placement(
            99, false, 1080.0, "shelf", &ctx, false, false, 2, false, None, &normal, &tight,
        )
        .expect("trimmed HUD fits safely without TAP");
        assert!(p.x_dip + p.w_dip <= 170.0);
    }

    #[test]
    fn crowded_taskbar_uses_right_pocket_or_hides_cleanly() {
        let (normal, tight) = fixture_widths();
        let right_pocket_ctx = HudTaskbarContext {
            taskbar_enabled: true,
            effective_style: "shelf".into(),
            bar_bounds: vec![TaskbarLiveBounds {
                hwnd: 1,
                bar_width_dip: 1080.0,
                content_left_dip: 40.0,
                content_right_dip: 720.0,
                left_widget_right_dip: 0.0,
                tray_left_dip: 930.0,
                tray_right_dip: 0.0,
            }],
            ..HudTaskbarContext::default()
        };
        let pocket = solve_hud_placement(
            1,
            true,
            1080.0,
            "shelf",
            &right_pocket_ctx,
            false,
            false,
            2,
            false,
            None,
            &normal,
            &tight,
        )
        .expect("right pocket accommodates HUD");
        assert!(pocket.x_dip >= 730.0);
        assert!(pocket.x_dip + pocket.w_dip <= 920.0);

        let full_ctx = HudTaskbarContext {
            taskbar_enabled: true,
            effective_style: "shelf".into(),
            bar_bounds: vec![TaskbarLiveBounds {
                hwnd: 1,
                bar_width_dip: 1080.0,
                content_left_dip: 40.0,
                content_right_dip: 910.0,
                left_widget_right_dip: 0.0,
                tray_left_dip: 930.0,
                tray_right_dip: 0.0,
            }],
            ..HudTaskbarContext::default()
        };
        assert!(solve_hud_placement(
            1, true, 1080.0, "shelf", &full_ctx, false, false, 2, false, None, &normal, &tight,
        )
        .is_none());
    }

    #[test]
    fn left_aligned_primary_and_secondary_dock_without_overlap() {
        let (normal, tight) = fixture_widths();
        let ctx = HudTaskbarContext {
            taskbar_enabled: true,
            effective_style: "clear".into(),
            bar_bounds: vec![
                TaskbarLiveBounds {
                    hwnd: 1,
                    bar_width_dip: 1920.0,
                    content_left_dip: 8.0,
                    content_right_dip: 540.0,
                    left_widget_right_dip: 0.0,
                    tray_left_dip: 1680.0,
                    tray_right_dip: 0.0,
                },
                TaskbarLiveBounds {
                    hwnd: 2,
                    bar_width_dip: 1280.0,
                    content_left_dip: 8.0,
                    content_right_dip: 520.0,
                    left_widget_right_dip: 0.0,
                    tray_left_dip: 1160.0,
                    tray_right_dip: 0.0,
                },
            ],
            ..HudTaskbarContext::default()
        };
        let p1 = solve_hud_placement(
            1, true, 1920.0, "clear", &ctx, false, true, 2, false, None, &normal, &tight,
        )
        .unwrap();
        assert!(p1.x_dip >= 548.0);
        assert!(p1.x_dip + p1.w_dip <= 1672.0);
        let p2 = solve_hud_placement(
            2, false, 1280.0, "clear", &ctx, false, true, 2, false, None, &normal, &tight,
        )
        .unwrap();
        assert!(p2.x_dip >= 528.0);
        assert!(p2.x_dip + p2.w_dip <= 1152.0);
    }

    #[test]
    fn hud_width_stays_same_when_metric_values_change() {
        let mut canvas = PremulHudCanvas::new();
        let low = TelemetrySample {
            cpu_pct: 1.0,
            cpu_ghz: 0.8,
            ram_pct: 2.0,
            ram_used_bytes: 200 * 1024 * 1024,
            ram_total_bytes: 16 * 1024 * 1024 * 1024,
            ram_avail_bytes: 15 * 1024 * 1024 * 1024,
            gpu_available: true,
            gpu_pct: 1.0,
            gpu_vram_used_bytes: 100 * 1024 * 1024,
            gpu_vram_total_bytes: 8 * 1024 * 1024 * 1024,
            net_down_bps: 120.0,
            net_up_bps: 80.0,
            ssd_available: true,
            ssd_read_bps: 0.0,
            ssd_write_bps: 0.0,
            ssd_active_pct: 0.0,
            ssd_drives: Vec::new(),
        };
        let high = TelemetrySample {
            cpu_pct: 100.0,
            cpu_ghz: 9.9,
            ram_pct: 100.0,
            ram_used_bytes: 512 * 1024 * 1024 * 1024,
            ram_total_bytes: 1024 * 1024 * 1024 * 1024,
            ram_avail_bytes: 512 * 1024 * 1024 * 1024,
            gpu_available: true,
            gpu_pct: 100.0,
            gpu_vram_used_bytes: 512 * 1024 * 1024 * 1024,
            gpu_vram_total_bytes: 1024 * 1024 * 1024 * 1024,
            net_down_bps: 1_537_500_000.0,
            net_up_bps: 1_537_500_000.0,
            ssd_available: true,
            ssd_read_bps: 1_537_500_000.0,
            ssd_write_bps: 1_537_500_000.0,
            ssd_active_pct: 100.0,
            ssd_drives: Vec::new(),
        };
        let variants = [
            TaskbarHudSettings {
                show_ssd: true,
                ..TaskbarHudSettings::default()
            },
            TaskbarHudSettings {
                show_ssd: true,
                cpu_unit: "ghz".into(),
                ram_unit: "used_total".into(),
                gpu_unit: "vram_gb".into(),
                net_unit: "bits".into(),
                ssd_unit: "rw".into(),
                compact: true,
                ..TaskbarHudSettings::default()
            },
        ];
        for settings in &variants {
            let low_cells = build_hud_cells(settings, &low);
            let high_cells = build_hud_cells(settings, &high);
            let (low_normal, low_tight) = measure_hud_columns(&mut canvas, &low_cells, settings);
            let (high_normal, high_tight) = measure_hud_columns(&mut canvas, &high_cells, settings);
            assert_eq!(low_normal, high_normal);
            assert_eq!(low_tight, high_tight);
            for style in ["clear", "dock", "islands", "shelf", "tiles", "notch"] {
                assert_eq!(
                    total_hud_width(style, "minimal", settings.compact, false, &low_normal),
                    total_hud_width(style, "minimal", settings.compact, false, &high_normal)
                );
            }
        }
    }

    #[test]
    fn centered_taskbar_picks_right_pocket_when_it_fits_more_metrics_and_respects_bento_bounds() {
        let (normal, tight) = fixture_widths();
        let ctx = HudTaskbarContext {
            taskbar_enabled: true,
            effective_style: "shelf".into(),
            bar_bounds: vec![TaskbarLiveBounds {
                hwnd: 1,
                bar_width_dip: 1920.0,
                content_left_dip: 220.0,
                content_right_dip: 900.0,
                left_widget_right_dip: 0.0,
                tray_left_dip: 1700.0,
                tray_right_dip: 0.0,
            }],
            ..HudTaskbarContext::default()
        };
        let p = solve_hud_placement(
            1, true, 1920.0, "shelf", &ctx, false, false, 2, false, None, &normal, &tight,
        )
        .expect("right pocket fits all five metrics");
        assert_eq!(p.visible_cell_count, 5);
        assert!(p.on_right_pocket);
        assert!(p.x_dip >= 910.0 && p.x_dip >= p.pocket_left_dip);
        assert!(p.x_dip + p.w_dip <= 1690.0 && p.x_dip + p.w_dip <= p.pocket_right_dip);
        assert!(p.x_dip - 100.0 >= p.pocket_left_dip);

        let ctx_fallback = HudTaskbarContext {
            taskbar_enabled: true,
            effective_style: "shelf".into(),
            bar_bounds: vec![TaskbarLiveBounds {
                hwnd: 1,
                bar_width_dip: 1920.0,
                content_left_dip: 220.0,
                content_right_dip: 900.0,
                left_widget_right_dip: 0.0,
                tray_left_dip: 0.0,
                tray_right_dip: 0.0,
            }],
            ..HudTaskbarContext::default()
        };
        let fallback = solve_hud_placement(
            1, true, 1920.0, "shelf", &ctx_fallback, false, false, 2, false, Some(1700.0), &normal, &tight,
        )
        .expect("tray window fallback keeps right pocket usable");
        assert_eq!(fallback.visible_cell_count, 5);
        assert_eq!(fallback.x_dip, p.x_dip);
    }

    #[test]
    fn issue60_win10_dot_matrix_never_overlaps_icons_and_renders_short_bar() {
        let (normal, tight) = fixture_widths();
        let ctx = HudTaskbarContext::default();
        // Issue #60 exact geometry: 1920x1080 @ 125% = 1536 DIP bar; icons reach 1168, tray at 1188.
        let full_geom = Win32TaskbarGeometry {
            rebar_left_dip: Some(304.0),
            content_right_dip: Some(1168.0),
            tray_left_dip: Some(1188.0),
        };
        assert!(solve_hud_placement_with_geom(
            1, true, 1536.0, "normal", "dot_matrix", &ctx, false, true, 2, false, None, &full_geom,
            &normal[..4], &tight[..4],
        )
        .is_none());

        // When free space exists between buttons (760) and tray (1188), all 4 dot_matrix cells fit un-squished.
        let spacious_geom = Win32TaskbarGeometry {
            rebar_left_dip: Some(304.0),
            content_right_dip: Some(760.0),
            tray_left_dip: Some(1188.0),
        };
        let placed = solve_hud_placement_with_geom(
            1, true, 1536.0, "normal", "dot_matrix", &ctx, false, true, 2, false, None,
            &spacious_geom, &normal[..4], &tight[..4],
        )
        .expect("all 4 dot_matrix cells fit cleanly");
        assert_eq!(placed.visible_cell_count, 4);
        assert!(!placed.tight);
        assert!(placed.x_dip >= 770.0 && placed.x_dip + placed.w_dip <= 1178.0);
        let expected_w = total_hud_width("normal", "dot_matrix", false, false, &normal[..4]);
        assert!((placed.w_dip - expected_w).abs() < 0.01);

        // Partial pocket trims gracefully instead of overlapping icons.
        let partial_geom = Win32TaskbarGeometry {
            rebar_left_dip: Some(304.0),
            content_right_dip: Some(980.0),
            tray_left_dip: Some(1188.0),
        };
        let partial = solve_hud_placement_with_geom(
            1, true, 1536.0, "normal", "dot_matrix", &ctx, false, true, 2, false, None,
            &partial_geom, &normal[..4], &tight[..4],
        )
        .expect("trimmed cells fit strictly inside pocket");
        assert!(partial.visible_cell_count >= 2 && partial.visible_cell_count < 4);
        assert!(partial.x_dip >= 990.0 && partial.x_dip + partial.w_dip <= 1178.0);

        // Offscreen render on Windows 10 40px taskbar (h = 34 DIP @ 1.25x) preserves ↑/↓ arrows.
        let mut canvas = PremulHudCanvas::new();
        let settings = TaskbarHudSettings {
            style_preset: "dot_matrix".into(),
            ..TaskbarHudSettings::default()
        };
        let sample = TelemetrySample {
            cpu_pct: 52.0,
            ram_pct: 85.0,
            gpu_available: true,
            gpu_pct: 25.0,
            net_down_bps: 1536.0,
            net_up_bps: 712.0,
            ..TelemetrySample::default()
        };
        let cells = build_hud_cells(&settings, &sample);
        let (norm_c, _) = measure_hud_columns(&mut canvas, &cells, &settings);
        let sample_hist: VecDeque<f32> = [30.0, 45.0, 52.0].into();
        for preset in ["dot_matrix", "bento"] {
            let w_dip = total_hud_width("normal", preset, false, false, &norm_c);
            let card_cols: Vec<f32> = norm_c.iter().map(|w| w + 6.0).collect();
            let scale = 1.25f32;
            let dib = LayeredDib::new((w_dip * scale).round() as i32, (34.0 * scale).round() as i32)
                .unwrap();
            let extras = HudVisualExtras {
                style_preset: preset,
                accent_theme: "mono",
                show_clock: false,
                show_battery: false,
                clock_text: "15:55",
                battery_pct: None,
                adaptive_tint_rgb: 0,
                wallpaper_is_light: false,
                cpu_history: &sample_hist,
            };
            draw_hud_scene(
                &mut canvas, &dib, scale, w_dip, 34.0, &cells, &card_cols, "normal", &ctx, false,
                false, false, &extras,
            );
            let len = (dib.width as usize) * (dib.height as usize) * 4;
            let px = unsafe { std::slice::from_raw_parts(dib.bits, len) };
            assert!(px.iter().skip(3).step_by(4).any(|&a| a > 0));
        }
    }

    #[test]
    fn smooth_hud_obsidian_rgb_stays_deep_on_bright_white() {
        for is_top in [true, false] {
            let out = smooth_hud_obsidian_rgb(0xFFFFFF, is_top);
            let r = (out >> 16) & 0xFF;
            let g = (out >> 8) & 0xFF;
            let b = out & 0xFF;
            assert!(r <= 34 && g <= 34 && b <= 34, "unexpected bright tint 0x{out:06X}");
        }
        assert_eq!(smooth_hud_obsidian_rgb(0, true), 0x12141B);
        assert_eq!(smooth_hud_obsidian_rgb(0, false), 0x090A0F);
    }
}
