//! Hardware-accelerated Direct2D canvas (`ID2D1HwndRenderTarget` with
//! `ID2D1DCRenderTarget` fallback for headless tests / `WM_PRINTCLIENT`).
//! Uses only `d2d1.dll` and `dwrite.dll` — zero extra runtime DLL imports.

use crate::layout::Rect;
use litewall_win::imaging::Still;
use std::collections::HashMap;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1GradientStopCollection, ID2D1HwndRenderTarget, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC;
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveKind {
    None,
    Hwnd,
    Dc,
}

pub struct Canvas {
    factory: Option<ID2D1Factory>,
    text: Option<IDWriteFactory>,
    hwnd_target: Option<ID2D1HwndRenderTarget>,
    hwnd_size: (u32, u32),
    dc_target: Option<ID2D1DCRenderTarget>,
    active_rt: Option<ID2D1RenderTarget>,
    active_kind: ActiveKind,
    brush: Option<ID2D1SolidColorBrush>,
    formats: HashMap<(i32, bool, bool), IDWriteTextFormat>,
    stops: HashMap<[(u32, u16); 3], ID2D1GradientStopCollection>,
    images: HashMap<u64, ID2D1Bitmap>,
    scale: f32,
    pub failures: u32,
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

impl Canvas {
    pub fn new() -> Self {
        Self {
            factory: None,
            text: None,
            hwnd_target: None,
            hwnd_size: (0, 0),
            dc_target: None,
            active_rt: None,
            active_kind: ActiveKind::None,
            brush: None,
            formats: HashMap::new(),
            stops: HashMap::new(),
            images: HashMap::new(),
            scale: 1.0,
            failures: 0,
        }
    }

    fn ensure_factories(&mut self) -> bool {
        if self.factory.is_none() {
            match unsafe {
                D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
            } {
                Ok(factory) => self.factory = Some(factory),
                Err(_) => return false,
            }
        }
        if self.text.is_none() {
            match unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) } {
                Ok(factory) => self.text = Some(factory),
                Err(_) => return false,
            }
        }
        true
    }

    fn clear_device_caches(&mut self) {
        self.images.clear();
        self.stops.clear();
        self.brush = None;
    }

    fn ensure_brush(&mut self) -> bool {
        if self.brush.is_some() {
            return true;
        }
        let Some(rt) = &self.active_rt else {
            return false;
        };
        match unsafe {
            rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                },
                None,
            )
        } {
            Ok(brush) => {
                self.brush = Some(brush);
                true
            }
            Err(_) => {
                self.failures += 1;
                false
            }
        }
    }

    fn cached_stops(
        &mut self,
        s0: (u32, f32),
        s1: (u32, f32),
        s2: Option<(u32, f32)>,
    ) -> Option<ID2D1GradientStopCollection> {
        let q = |a: f32| (a.clamp(0.0, 1.0) * 1000.0).round() as u16;
        let key = [
            (s0.0, q(s0.1)),
            (s1.0, q(s1.1)),
            s2.map_or((u32::MAX, 0), |v| (v.0, q(v.1))),
        ];
        if let Some(existing) = self.stops.get(&key) {
            return Some(existing.clone());
        }
        let target = self.active_rt.as_ref()?;
        let collection = if let Some(s2) = s2 {
            let arr = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: self.rgba(s0.0, s0.1),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.45,
                    color: self.rgba(s1.0, s1.1),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: self.rgba(s2.0, s2.1),
                },
            ];
            unsafe {
                target.CreateGradientStopCollection(&arr, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            }
            .ok()?
        } else {
            let arr = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: self.rgba(s0.0, s0.1),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: self.rgba(s1.0, s1.1),
                },
            ];
            unsafe {
                target.CreateGradientStopCollection(&arr, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            }
            .ok()?
        };
        if self.stops.len() < 192 {
            self.stops.insert(key, collection.clone());
        }
        Some(collection)
    }

    fn rgba(&self, rgb: u32, alpha: f32) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
            g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
            b: (rgb & 0xFF) as f32 / 255.0,
            a: alpha.clamp(0.0, 1.0),
        }
    }

    pub fn begin_window(&mut self, hwnd: HWND, bounds: RECT, dpi: u32) -> bool {
        if hwnd.0.is_null() || bounds.right <= bounds.left || bounds.bottom <= bounds.top {
            return false;
        }
        if !self.ensure_factories() {
            return false;
        }
        let w = (bounds.right - bounds.left) as u32;
        let h = (bounds.bottom - bounds.top) as u32;
        if self.active_kind != ActiveKind::Hwnd {
            self.clear_device_caches();
            self.active_rt = None;
            self.active_kind = ActiveKind::None;
        }
        if self.hwnd_target.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let Some(factory) = &self.factory else {
                return false;
            };
            match unsafe { factory.CreateHwndRenderTarget(&props, &hwnd_props) } {
                Ok(rt) => {
                    unsafe {
                        rt.SetDpi(96.0, 96.0);
                    }
                    self.clear_device_caches();
                    self.hwnd_size = (w, h);
                    self.active_rt = rt.cast::<ID2D1RenderTarget>().ok();
                    self.hwnd_target = Some(rt);
                    self.active_kind = ActiveKind::Hwnd;
                }
                Err(_) => {
                    self.failures += 1;
                    return false;
                }
            }
        } else {
            if self.hwnd_size != (w, h) {
                if let Some(rt) = &self.hwnd_target {
                    let size = D2D_SIZE_U {
                        width: w,
                        height: h,
                    };
                    if unsafe { rt.Resize(&size) }.is_err() {
                        self.clear_device_caches();
                        self.hwnd_target = None;
                        self.active_rt = None;
                        self.active_kind = ActiveKind::None;
                        self.failures += 1;
                        return false;
                    }
                    self.hwnd_size = (w, h);
                }
            }
            if self.active_rt.is_none() {
                self.active_rt = self
                    .hwnd_target
                    .as_ref()
                    .and_then(|rt| rt.cast::<ID2D1RenderTarget>().ok());
            }
            self.active_kind = ActiveKind::Hwnd;
        }
        if !self.ensure_brush() {
            self.clear_device_caches();
            self.hwnd_target = None;
            self.active_rt = None;
            self.active_kind = ActiveKind::None;
            return false;
        }
        let Some(target) = &self.active_rt else {
            return false;
        };
        self.scale = dpi.max(96) as f32 / 96.0;
        let transform = Matrix3x2 {
            M11: self.scale,
            M22: self.scale,
            ..Default::default()
        };
        unsafe {
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.SetTransform(&transform);
            target.BeginDraw();
            target.Clear(Some(&D2D1_COLOR_F {
                r: 0.012,
                g: 0.012,
                b: 0.012,
                a: 1.0,
            }));
        }
        true
    }

    pub fn begin(&mut self, dc: HDC, bounds: RECT, dpi: u32) -> bool {
        if dc.0.is_null() || bounds.right <= bounds.left || bounds.bottom <= bounds.top {
            return false;
        }
        if !self.ensure_factories() {
            return false;
        }
        if self.active_kind != ActiveKind::Dc {
            self.clear_device_caches();
            self.active_rt = None;
            self.active_kind = ActiveKind::None;
        }
        if self.dc_target.is_none() {
            let properties = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let Some(factory) = &self.factory else {
                return false;
            };
            match unsafe { factory.CreateDCRenderTarget(&properties) } {
                Ok(target) => {
                    self.clear_device_caches();
                    self.active_rt = target.cast::<ID2D1RenderTarget>().ok();
                    self.dc_target = Some(target);
                    self.active_kind = ActiveKind::Dc;
                }
                Err(_) => {
                    self.failures += 1;
                    return false;
                }
            }
        } else if self.active_rt.is_none() {
            self.active_rt = self
                .dc_target
                .as_ref()
                .and_then(|rt| rt.cast::<ID2D1RenderTarget>().ok());
            self.active_kind = ActiveKind::Dc;
        }
        let Some(dc_rt) = &self.dc_target else {
            return false;
        };
        if unsafe { dc_rt.BindDC(dc, &bounds) }.is_err() {
            self.failures += 1;
            return false;
        }
        if !self.ensure_brush() {
            self.clear_device_caches();
            self.dc_target = None;
            self.active_rt = None;
            self.active_kind = ActiveKind::None;
            return false;
        }
        let Some(target) = &self.active_rt else {
            return false;
        };
        self.scale = dpi.max(96) as f32 / 96.0;
        let transform = Matrix3x2 {
            M11: self.scale,
            M22: self.scale,
            ..Default::default()
        };
        unsafe {
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            target.SetTransform(&transform);
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            target.BeginDraw();
        }
        self.set_color(0x030303);
        if let Some(brush) = &self.brush {
            let rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: (bounds.right - bounds.left) as f32 / self.scale,
                bottom: (bounds.bottom - bounds.top) as f32 / self.scale,
            };
            unsafe {
                target.FillRectangle(&rect, brush);
            }
        }
        true
    }

    pub fn end(&mut self) -> bool {
        let Some(target) = &self.active_rt else {
            return true;
        };
        if unsafe { target.EndDraw(None, None) }.is_err() {
            self.failures += 1;
            self.clear_device_caches();
            self.hwnd_target = None;
            self.dc_target = None;
            self.active_rt = None;
            self.active_kind = ActiveKind::None;
            return false;
        }
        true
    }

    pub fn offset(&mut self, x: f32, y: f32) {
        let Some(target) = &self.active_rt else {
            return;
        };
        let transform = Matrix3x2 {
            M11: self.scale,
            M22: self.scale,
            M31: x * self.scale,
            M32: y * self.scale,
            ..Default::default()
        };
        unsafe { target.SetTransform(&transform) };
    }

    fn set_color(&self, rgb: u32) {
        if let Some(brush) = &self.brush {
            unsafe { brush.SetColor(&self.rgba(rgb, 1.0)) };
        }
    }

    fn set_rgba(&self, rgb: u32, alpha: f32) {
        if let Some(brush) = &self.brush {
            unsafe { brush.SetColor(&self.rgba(rgb, alpha)) };
        }
    }

    pub fn fill(&mut self, rect: Rect, rgb: u32, radius: f32) {
        let Some(target) = &self.active_rt else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_color(rgb);
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.right(),
                bottom: rect.bottom(),
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            target.FillRoundedRectangle(&rounded, brush);
        }
    }

    pub fn fill_rgba(&mut self, rect: Rect, rgb: u32, alpha: f32, radius: f32) {
        if alpha <= 0.001 {
            return;
        }
        let Some(target) = &self.active_rt else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_rgba(rgb, alpha);
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.right(),
                bottom: rect.bottom(),
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            target.FillRoundedRectangle(&rounded, brush);
        }
    }

    pub fn fill_vertical(
        &mut self,
        rect: Rect,
        radius: f32,
        top: (u32, f32),
        bottom: (u32, f32),
    ) {
        let Some(collection) = self.cached_stops(top, bottom, None) else {
            self.fill_rgba(rect, top.0, top.1, radius);
            return;
        };
        let Some(target) = &self.active_rt else {
            return;
        };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 {
                X: rect.x,
                Y: rect.y,
            },
            endPoint: Vector2 {
                X: rect.x,
                Y: rect.bottom(),
            },
        };
        let Ok(brush) = (unsafe { target.CreateLinearGradientBrush(&props, None, &collection) })
        else {
            self.fill_rgba(rect, top.0, top.1, radius);
            return;
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.right(),
                bottom: rect.bottom(),
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            target.FillRoundedRectangle(&rounded, &brush);
        }
    }

    pub fn border(&mut self, rect: Rect, rgb: u32, width: f32, radius: f32) {
        self.border_rgba(rect, rgb, 1.0, width, radius);
    }

    pub fn border_rgba(&mut self, rect: Rect, rgb: u32, alpha: f32, width: f32, radius: f32) {
        if alpha <= 0.001 {
            return;
        }
        let Some(target) = &self.active_rt else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_rgba(rgb, alpha);
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x + 0.5,
                top: rect.y + 0.5,
                right: rect.right() - 0.5,
                bottom: rect.bottom() - 0.5,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            target.DrawRoundedRectangle(
                &rounded,
                brush,
                width,
                None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
            );
        }
    }

    pub fn border_sunlit(
        &mut self,
        rect: Rect,
        radius: f32,
        width: f32,
        top_left: (u32, f32),
        mid: (u32, f32),
        bottom_right: (u32, f32),
    ) {
        let Some(collection) = self.cached_stops(top_left, mid, Some(bottom_right)) else {
            self.border(rect, mid.0, width, radius);
            return;
        };
        let Some(target) = &self.active_rt else {
            return;
        };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 {
                X: rect.x,
                Y: rect.y,
            },
            endPoint: Vector2 {
                X: rect.right(),
                Y: rect.bottom(),
            },
        };
        let Ok(brush) = (unsafe { target.CreateLinearGradientBrush(&props, None, &collection) })
        else {
            self.border(rect, mid.0, width, radius);
            return;
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x + 0.5,
                top: rect.y + 0.5,
                right: rect.right() - 0.5,
                bottom: rect.bottom() - 0.5,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            target.DrawRoundedRectangle(
                &rounded,
                &brush,
                width,
                None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
            );
        }
    }

    /// Centered horizontal specular catchlight along the top rim (`0 -> alpha -> 0`).
    pub fn catchlight_bar(&mut self, rect: Rect, inset_frac: f32, alpha: f32) {
        let inset = (rect.w * inset_frac.clamp(0.02, 0.42)).max(6.0);
        if rect.w <= inset * 2.0 + 8.0 || alpha <= 0.001 {
            return;
        }
        let Some(collection) =
            self.cached_stops((0xFFFFFF, 0.0), (0xFFFFFF, alpha), Some((0xFFFFFF, 0.0)))
        else {
            return;
        };
        let Some(target) = &self.active_rt else {
            return;
        };
        let x1 = rect.x + inset;
        let x2 = rect.right() - inset;
        let y = rect.y + 0.5;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: x1, Y: y },
            endPoint: Vector2 { X: x2, Y: y },
        };
        let Ok(brush) = (unsafe { target.CreateLinearGradientBrush(&props, None, &collection) })
        else {
            return;
        };
        unsafe {
            target.DrawLine(
                Vector2 { X: x1, Y: y },
                Vector2 { X: x2, Y: y },
                &brush,
                1.0,
                None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_radial_light(
        &mut self,
        bounds: Rect,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        center: (u32, f32),
        mid: (u32, f32),
        edge: (u32, f32),
    ) {
        let Some(collection) = self.cached_stops(center, mid, Some(edge)) else {
            return;
        };
        let Some(target) = &self.active_rt else {
            return;
        };
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2 { X: cx, Y: cy },
            gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
            radiusX: rx.max(1.0),
            radiusY: ry.max(1.0),
        };
        let Ok(brush) = (unsafe { target.CreateRadialGradientBrush(&props, None, &collection) })
        else {
            return;
        };
        let rect = D2D_RECT_F {
            left: bounds.x,
            top: bounds.y,
            right: bounds.right(),
            bottom: bounds.bottom(),
        };
        unsafe {
            target.FillRectangle(&rect, &brush);
        }
    }

    pub fn label(
        &mut self,
        value: &str,
        rect: Rect,
        size: f32,
        rgb: u32,
        bold: bool,
        center: bool,
    ) {
        self.label_rgba(value, rect, size, rgb, 1.0, bold, center);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn label_rgba(
        &mut self,
        value: &str,
        rect: Rect,
        size: f32,
        rgb: u32,
        alpha: f32,
        bold: bool,
        center: bool,
    ) {
        if value.is_empty() || alpha <= 0.001 {
            return;
        }
        let Some(target) = &self.active_rt else {
            return;
        };
        let single_line = rect.h < size * 1.85 && !value.contains('\n') && !value.contains('\r');
        let key = ((size * 10.0) as i32, bold, single_line);
        if !self.formats.contains_key(&key) {
            let Some(text) = &self.text else {
                return;
            };
            let mut format: Option<IDWriteTextFormat> = None;
            for family in [
                if size >= 19.0 {
                    "Segoe UI Variable Display"
                } else {
                    "Segoe UI Variable Text"
                },
                "Segoe UI",
            ] {
                let wide = litewall_win::strings::to_wide(family);
                let locale = litewall_win::strings::to_wide("en-us");
                if let Ok(created) = unsafe {
                    text.CreateTextFormat(
                        PCWSTR(wide.as_ptr()),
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
                    format = Some(created);
                    break;
                }
            }
            let Some(format) = format else {
                return;
            };
            unsafe {
                let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = format.SetWordWrapping(if single_line {
                    DWRITE_WORD_WRAPPING_NO_WRAP
                } else {
                    DWRITE_WORD_WRAPPING_WRAP
                });
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                if let Ok(sign) = text.CreateEllipsisTrimmingSign(&format) {
                    let _ = format.SetTrimming(&trimming, &sign);
                }
            }
            self.formats.insert(key, format);
        }
        let Some(format) = self.formats.get(&key) else {
            return;
        };
        unsafe {
            let _ = format.SetTextAlignment(if center {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            });
        }
        self.set_rgba(rgb, alpha);
        let Some(brush) = &self.brush else {
            return;
        };
        let wide: Vec<u16> = value.encode_utf16().collect();
        let layout = D2D_RECT_F {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        };
        unsafe {
            target.DrawText(
                &wide,
                format,
                &layout,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, rgb: u32, width: f32) {
        self.line_rgba(x1, y1, x2, y2, rgb, 1.0, width);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn line_rgba(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        rgb: u32,
        alpha: f32,
        width: f32,
    ) {
        if alpha <= 0.001 {
            return;
        }
        let Some(target) = &self.active_rt else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_rgba(rgb, alpha);
        unsafe {
            target.DrawLine(
                Vector2 { X: x1, Y: y1 },
                Vector2 { X: x2, Y: y2 },
                brush,
                width,
                None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
            );
        }
    }

    pub fn dot(&mut self, x: f32, y: f32, radius: f32, rgb: u32) {
        self.dot_rgba(x, y, radius, rgb, 1.0);
    }

    pub fn dot_rgba(&mut self, x: f32, y: f32, radius: f32, rgb: u32, alpha: f32) {
        if alpha <= 0.001 || radius <= 0.0 {
            return;
        }
        let Some(target) = &self.active_rt else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_rgba(rgb, alpha);
        let ellipse = D2D1_ELLIPSE {
            point: Vector2 { X: x, Y: y },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { target.FillEllipse(&ellipse, brush) };
    }

    pub fn circle_rgba(&mut self, cx: f32, cy: f32, radius: f32, rgb: u32, alpha: f32, width: f32) {
        if alpha <= 0.001 || radius <= 0.0 {
            return;
        }
        let Some(target) = &self.active_rt else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_rgba(rgb, alpha);
        let ellipse = D2D1_ELLIPSE {
            point: Vector2 { X: cx, Y: cy },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            target.DrawEllipse(
                &ellipse,
                brush,
                width,
                None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
            );
        }
    }

    pub fn clip(&mut self, rect: Rect) {
        let Some(target) = &self.active_rt else {
            return;
        };
        let clip = D2D_RECT_F {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        };
        unsafe {
            target.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn unclip(&mut self) {
        if let Some(target) = &self.active_rt {
            unsafe {
                target.PopAxisAlignedClip();
            }
        }
    }

    pub fn image(&mut self, still: &Still, destination: Rect, fill: bool, stretch: bool) {
        let mode = if stretch {
            "stretch"
        } else if fill {
            "fill"
        } else {
            "fit"
        };
        self.image_fit(still, destination, mode);
    }

    pub fn image_fit(&mut self, still: &Still, destination: Rect, fit: &str) {
        self.image_fit_alpha(still, destination, fit, 1.0);
    }

    pub fn image_fit_alpha(&mut self, still: &Still, destination: Rect, fit: &str, opacity: f32) {
        if still.width == 0 || still.height == 0 || opacity <= 0.001 {
            return;
        }
        let Some(target) = self.active_rt.clone() else {
            return;
        };
        if let std::collections::hash_map::Entry::Vacant(e) = self.images.entry(still.id) {
            let properties = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: if still.premultiplied {
                        D2D1_ALPHA_MODE_PREMULTIPLIED
                    } else {
                        D2D1_ALPHA_MODE_IGNORE
                    },
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = D2D_SIZE_U {
                width: still.width,
                height: still.height,
            };
            match unsafe {
                target.CreateBitmap(
                    size,
                    Some(still.pixels.as_ptr() as *const core::ffi::c_void),
                    still.width * 4,
                    &properties,
                )
            } {
                Ok(bitmap) => {
                    e.insert(bitmap);
                }
                Err(_) => return,
            }
        }
        let Some(bitmap) = self.images.get(&still.id).cloned() else {
            return;
        };
        let source_w = still.width as f32;
        let source_h = still.height as f32;
        let mut draw = destination;
        if fit == "center" {
            let width = source_w;
            let height = source_h;
            draw = Rect::new(
                destination.x + (destination.w - width) / 2.0,
                destination.y + (destination.h - height) / 2.0,
                width,
                height,
            );
        } else if fit != "stretch" {
            let ratio = if fit == "fill" {
                (destination.w / source_w).max(destination.h / source_h)
            } else {
                (destination.w / source_w).min(destination.h / source_h)
            };
            let width = source_w * ratio;
            let height = source_h * ratio;
            draw = Rect::new(
                destination.x + (destination.w - width) / 2.0,
                destination.y + (destination.h - height) / 2.0,
                width,
                height,
            );
        }
        let destination_rect = D2D_RECT_F {
            left: draw.x,
            top: draw.y,
            right: draw.right(),
            bottom: draw.bottom(),
        };
        let source_rect = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: source_w,
            bottom: source_h,
        };
        self.clip(destination);
        unsafe {
            target.DrawBitmap(
                &bitmap,
                Some(&destination_rect),
                opacity.clamp(0.0, 1.0),
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                Some(&source_rect),
            );
        }
        self.unclip();
    }

    pub fn prune_images(&mut self, keep: impl Fn(u64) -> bool) {
        self.images.retain(|id, _| keep(*id));
    }

    pub fn remove_image(&mut self, id: u64) {
        self.images.remove(&id);
    }

    pub fn release_render_target(&mut self) {
        self.clear_device_caches();
        self.hwnd_target = None;
        self.dc_target = None;
        self.active_rt = None;
        self.active_kind = ActiveKind::None;
        self.hwnd_size = (0, 0);
    }

    pub fn release_all(&mut self) {
        self.release_render_target();
        self.formats.clear();
        self.text = None;
        self.factory = None;
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg(test)]
mod tests {
    use super::Canvas;

    #[test]
    fn release_all_drops_factories_and_caches_cleanly() {
        let mut canvas = Canvas::new();
        assert!(canvas.ensure_factories());
        assert!(canvas.factory.is_some());
        assert!(canvas.text.is_some());

        canvas.release_all();
        assert!(canvas.factory.is_none());
        assert!(canvas.text.is_none());
        assert!(canvas.hwnd_target.is_none());
        assert!(canvas.dc_target.is_none());
        assert!(canvas.active_rt.is_none());
        assert!(canvas.brush.is_none());
        assert!(canvas.formats.is_empty());
        assert!(canvas.stops.is_empty());
        assert!(canvas.images.is_empty());

        // Idempotent second call before Drop.
        canvas.release_all();
        assert!(canvas.factory.is_none());
    }
}
