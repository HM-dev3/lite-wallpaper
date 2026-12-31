//! Hardware-accelerated Direct2D canvas (`ID2D1HwndRenderTarget` with
//! `ID2D1DCRenderTarget` fallback for headless tests / `WM_PRINTCLIENT`).
//! Uses only `d2d1.dll` and `dwrite.dll` — zero extra runtime DLL imports.

use crate::layout::Rect;
use litewall_win::imaging::Still;
use std::collections::HashMap;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
    D2D1_FILL_MODE_ALTERNATE, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, ID2D1GeometrySink,
    ID2D1GradientStopCollection, ID2D1HwndRenderTarget, ID2D1PathGeometry, ID2D1RenderTarget,
    ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_QUADRATIC_BEZIER_SEGMENT,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory5, IDWriteFontCollection,
    IDWriteFontCollection1, IDWriteFontFileLoader, IDWriteFontSetBuilder1,
    IDWriteInMemoryFontFileLoader, IDWriteRenderingParams, IDWriteTextFormat,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PIXEL_GEOMETRY_FLAT,
    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC;
use windows_core::BOOL;
use windows_numerics::{Matrix3x2, Vector2};

const RUBIK_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Rubik-Regular.ttf");
const RUBIK_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Rubik-SemiBold.ttf");
const EMBEDDED_FONT_FAMILY: &str = "Rubik";

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveKind {
    None,
    Hwnd,
    Dc,
}

pub struct Canvas {
    factory: Option<ID2D1Factory>,
    text: Option<IDWriteFactory>,
    font_loader: Option<IDWriteInMemoryFontFileLoader>,
    font_collection: Option<IDWriteFontCollection>,
    text_params: Option<IDWriteRenderingParams>,
    use_cleartype: bool,
    hwnd_target: Option<ID2D1HwndRenderTarget>,
    hwnd_size: (u32, u32),
    dc_target: Option<ID2D1DCRenderTarget>,
    active_rt: Option<ID2D1RenderTarget>,
    active_kind: ActiveKind,
    brush: Option<ID2D1SolidColorBrush>,
    formats: HashMap<(i32, bool, bool), IDWriteTextFormat>,
    stops: HashMap<[(u32, u16); 3], ID2D1GradientStopCollection>,
    images: HashMap<u64, ID2D1Bitmap>,
    svg_cache: HashMap<&'static str, ID2D1PathGeometry>,
    scale: f32,
    light_ui: bool,
    dark_scope_depth: u32,
    pub failures: u32,
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

/// Maps strict monochrome Studio UI chrome colors (`R == G == B`) from dark Obsidian
/// tones to crisp architectural monochrome Light Mode tones (`R == G == B`). Colored
/// media/status accents (`R != G` or `G != B`) pass through untouched.
pub(crate) fn map_studio_mono_light(rgb: u32) -> u32 {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    if r != g || g != b {
        return rgb;
    }
    let out = match r {
        0..=5 => 244,      // VOID / BG -> soft porcelain
        6..=8 => 238,      // CHASSIS / SIDEBAR_BG -> light architectural tray
        9..=16 => 252,     // WELL / SURFACE -> elevated paper card
        17..=28 => 232,    // SURFACE_HI -> subtle hover tint
        29..=40 => 222,    // SURFACE_ACTIVE / LINE -> crisp hairline border
        41..=70 => 196,    // FAINT -> control border
        71..=125 => 104,   // MUTED -> accessible secondary label
        126..=178 => 74,   // TEXT2 -> strong body ink
        179..=214 => 42,   // WHITE_PRESS -> pressed ink
        215..=236 => 28,   // WHITE_HI -> hover ink
        _ => 18,           // TEXT / WHITE -> crisp charcoal ink
    };
    (out << 16) | (out << 8) | out
}

impl Canvas {
    pub fn new() -> Self {
        Self {
            factory: None,
            text: None,
            font_loader: None,
            font_collection: None,
            text_params: None,
            use_cleartype: true,
            hwnd_target: None,
            hwnd_size: (0, 0),
            dc_target: None,
            active_rt: None,
            active_kind: ActiveKind::None,
            brush: None,
            formats: HashMap::new(),
            stops: HashMap::new(),
            images: HashMap::new(),
            svg_cache: HashMap::new(),
            scale: 1.0,
            light_ui: false,
            dark_scope_depth: 0,
            failures: 0,
        }
    }

    pub fn set_light_ui(&mut self, light: bool) {
        if self.light_ui != light {
            self.light_ui = light;
            self.stops.clear();
        }
    }

    pub fn with_dark_scope<F: FnOnce(&mut Self)>(&mut self, f: F) {
        self.dark_scope_depth = self.dark_scope_depth.saturating_add(1);
        f(self);
        self.dark_scope_depth = self.dark_scope_depth.saturating_sub(1);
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
        if let Some(text) = self.text.clone() {
            if self.font_collection.is_none() && self.font_loader.is_none() {
                if let Some((loader, collection)) = load_embedded_rubik(&text) {
                    self.font_loader = Some(loader);
                    self.font_collection = Some(collection);
                }
            }
            if self.text_params.is_none() {
                let (params, use_cleartype) = build_text_rendering_params(&text);
                self.text_params = params;
                self.use_cleartype = use_cleartype;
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
        let mapped = if self.light_ui && self.dark_scope_depth == 0 {
            map_studio_mono_light(rgb)
        } else {
            rgb
        };
        D2D1_COLOR_F {
            r: ((mapped >> 16) & 0xFF) as f32 / 255.0,
            g: ((mapped >> 8) & 0xFF) as f32 / 255.0,
            b: (mapped & 0xFF) as f32 / 255.0,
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
        let dpi_f = dpi.max(96) as f32;
        self.scale = dpi_f / 96.0;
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
                dpiX: dpi_f,
                dpiY: dpi_f,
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
                        rt.SetDpi(dpi_f, dpi_f);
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
        let aa_mode = if self.use_cleartype {
            D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
        } else {
            D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
        };
        let transform = Matrix3x2::identity();
        unsafe {
            target.SetDpi(dpi_f, dpi_f);
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            target.SetTextAntialiasMode(aa_mode);
            if let Some(params) = &self.text_params {
                target.SetTextRenderingParams(params);
            }
            target.SetTransform(&transform);
            target.BeginDraw();
            let clear_rgb = if self.light_ui { 0xF4F4F4 } else { 0x030303 };
            target.Clear(Some(&D2D1_COLOR_F {
                r: ((clear_rgb >> 16) & 0xFF) as f32 / 255.0,
                g: ((clear_rgb >> 8) & 0xFF) as f32 / 255.0,
                b: (clear_rgb & 0xFF) as f32 / 255.0,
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
        let dpi_f = dpi.max(96) as f32;
        self.scale = dpi_f / 96.0;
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
                dpiX: dpi_f,
                dpiY: dpi_f,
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
        let aa_mode = if self.use_cleartype {
            D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
        } else {
            D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
        };
        let transform = Matrix3x2::identity();
        unsafe {
            target.SetDpi(dpi_f, dpi_f);
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            target.SetTransform(&transform);
            target.SetTextAntialiasMode(aa_mode);
            if let Some(params) = &self.text_params {
                target.SetTextRenderingParams(params);
            }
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
            M11: 1.0,
            M22: 1.0,
            M31: x,
            M32: y,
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

    fn get_or_create_format(
        &mut self,
        size: f32,
        bold: bool,
        single_line: bool,
    ) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0) as i32, bold, single_line);
        if let Some(existing) = self.formats.get(&key) {
            return Some(existing.clone());
        }
        let text = self.text.as_ref()?;
        let weight = if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let locale = litewall_win::strings::to_wide("en-us");
        let created = if let Some(collection) = &self.font_collection {
            let wide = litewall_win::strings::to_wide(EMBEDDED_FONT_FAMILY);
            unsafe {
                text.CreateTextFormat(
                    PCWSTR(wide.as_ptr()),
                    collection,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale.as_ptr()),
                )
            }
            .ok()
        } else {
            let family = resolve_fallback_family(text);
            let wide = litewall_win::strings::to_wide(family);
            unsafe {
                text.CreateTextFormat(
                    PCWSTR(wide.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale.as_ptr()),
                )
            }
            .ok()
        };
        let format = created?;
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
        self.formats.insert(key, format.clone());
        Some(format)
    }

    pub fn measure_text_width(&mut self, value: &str, size: f32, bold: bool) -> f32 {
        if value.is_empty() || !self.ensure_factories() {
            return 0.0;
        }
        let Some(format) = self.get_or_create_format(size, bold, true) else {
            return 0.0;
        };
        let Some(text) = &self.text else {
            return 0.0;
        };
        let wide: Vec<u16> = value.encode_utf16().collect();
        let Ok(layout) = (unsafe { text.CreateTextLayout(&wide, &format, 10_000.0, 100.0) })
        else {
            return 0.0;
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if unsafe { layout.GetMetrics(&mut metrics) }.is_err() {
            return 0.0;
        }
        metrics.widthIncludingTrailingWhitespace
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
        if value.is_empty() || alpha <= 0.001 || self.active_rt.is_none() {
            return;
        }
        let single_line = rect.h < size * 1.85 && !value.contains('\n') && !value.contains('\r');
        let Some(format) = self.get_or_create_format(size, bold, single_line) else {
            return;
        };
        let Some(target) = &self.active_rt else {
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
                &format,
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

    /// Fills a cached monochrome vector SVG path (`M/m, L/l, H/h, V/v, C/c, S/s, Q/q, Z/z`)
    /// using `D2D1_FILL_MODE_ALTERNATE` (even-odd) so hollow cutouts render sharply at every DPI.
    pub fn fill_svg_path(&mut self, rect: Rect, path: &'static str, viewbox: f32, rgb: u32, alpha: f32) {
        if alpha <= 0.001 || viewbox <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let geom = if let Some(cached) = self.svg_cache.get(path) {
            cached.clone()
        } else {
            let Some(factory) = &self.factory else {
                return;
            };
            let Some(built) = build_svg_path_geometry(factory, path) else {
                return;
            };
            if self.svg_cache.len() < 128 {
                self.svg_cache.insert(path, built.clone());
            }
            built
        };
        let Some(target) = &self.active_rt else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_rgba(rgb, alpha);
        let fit = (rect.w / viewbox).min(rect.h / viewbox);
        let ox = rect.x + (rect.w - viewbox * fit) * 0.5;
        let oy = rect.y + (rect.h - viewbox * fit) * 0.5;
        let mut prev = Matrix3x2::default();
        unsafe {
            target.GetTransform(&mut prev);
            let local = Matrix3x2 {
                M11: fit,
                M12: 0.0,
                M21: 0.0,
                M22: fit,
                M31: ox,
                M32: oy,
            };
            let combined = Matrix3x2 {
                M11: local.M11 * prev.M11 + local.M12 * prev.M21,
                M12: local.M11 * prev.M12 + local.M12 * prev.M22,
                M21: local.M21 * prev.M11 + local.M22 * prev.M21,
                M22: local.M21 * prev.M12 + local.M22 * prev.M22,
                M31: local.M31 * prev.M11 + local.M32 * prev.M21 + prev.M31,
                M32: local.M31 * prev.M12 + local.M32 * prev.M22 + prev.M32,
            };
            target.SetTransform(&combined);
            target.FillGeometry(&geom, brush, None);
            target.SetTransform(&prev);
        }
    }

    pub fn release_all(&mut self) {
        self.release_render_target();
        self.svg_cache.clear();
        self.formats.clear();
        self.font_collection = None;
        self.text_params = None;
        if let (Some(text), Some(loader)) = (&self.text, self.font_loader.take()) {
            if let Ok(loader_base) = loader.cast::<IDWriteFontFileLoader>() {
                let _ = unsafe { text.UnregisterFontFileLoader(&loader_base) };
            }
        }
        self.text = None;
        self.factory = None;
    }
}

fn load_embedded_rubik(
    text: &IDWriteFactory,
) -> Option<(IDWriteInMemoryFontFileLoader, IDWriteFontCollection)> {
    let factory5: IDWriteFactory5 = text.cast().ok()?;
    let loader: IDWriteInMemoryFontFileLoader =
        unsafe { factory5.CreateInMemoryFontFileLoader() }.ok()?;
    let loader_base: IDWriteFontFileLoader = loader.cast().ok()?;
    unsafe { text.RegisterFontFileLoader(&loader_base) }.ok()?;
    let built = (|| -> Option<IDWriteFontCollection> {
        let regular = unsafe {
            loader.CreateInMemoryFontFileReference(
                &factory5,
                RUBIK_REGULAR.as_ptr() as *const core::ffi::c_void,
                RUBIK_REGULAR.len() as u32,
                None,
            )
        }
        .ok()?;
        let semibold = unsafe {
            loader.CreateInMemoryFontFileReference(
                &factory5,
                RUBIK_SEMIBOLD.as_ptr() as *const core::ffi::c_void,
                RUBIK_SEMIBOLD.len() as u32,
                None,
            )
        }
        .ok()?;
        let builder: IDWriteFontSetBuilder1 = unsafe { factory5.CreateFontSetBuilder() }.ok()?;
        unsafe { builder.AddFontFile(&regular) }.ok()?;
        unsafe { builder.AddFontFile(&semibold) }.ok()?;
        let font_set = unsafe { builder.CreateFontSet() }.ok()?;
        let collection1: IDWriteFontCollection1 =
            unsafe { factory5.CreateFontCollectionFromFontSet(&font_set) }.ok()?;
        collection1.cast().ok()
    })();
    if let Some(collection) = built {
        Some((loader, collection))
    } else {
        let _ = unsafe { text.UnregisterFontFileLoader(&loader_base) };
        None
    }
}

fn build_text_rendering_params(text: &IDWriteFactory) -> (Option<IDWriteRenderingParams>, bool) {
    let Ok(base) = (unsafe { text.CreateRenderingParams() }) else {
        return (None, true);
    };
    let pixel_geometry = unsafe { base.GetPixelGeometry() };
    let gamma = unsafe { base.GetGamma() }.clamp(1.6, 2.2);
    let enhanced_contrast = unsafe { base.GetEnhancedContrast() }.max(0.5);
    let use_cleartype = pixel_geometry != DWRITE_PIXEL_GEOMETRY_FLAT;
    let cleartype_level = if use_cleartype {
        unsafe { base.GetClearTypeLevel() }.max(1.0)
    } else {
        0.0
    };
    let custom = unsafe {
        text.CreateCustomRenderingParams(
            gamma,
            enhanced_contrast,
            cleartype_level,
            pixel_geometry,
            DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
        )
    }
    .ok();
    (custom, use_cleartype)
}

fn resolve_fallback_family(text: &IDWriteFactory) -> &'static str {
    let mut sys_collection: Option<IDWriteFontCollection> = None;
    if unsafe { text.GetSystemFontCollection(&mut sys_collection, false) }.is_ok() {
        if let Some(collection) = sys_collection {
            for family in ["Segoe UI", "Segoe UI Variable Text"] {
                let wide = litewall_win::strings::to_wide(family);
                let mut index = 0u32;
                let mut exists = BOOL(0);
                if unsafe {
                    collection.FindFamilyName(
                        PCWSTR(wide.as_ptr()),
                        &mut index,
                        &mut exists,
                    )
                }
                .is_ok()
                    && exists.as_bool()
                {
                    return family;
                }
            }
        }
    }
    "Segoe UI"
}

struct SvgCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> SvgCursor<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws_comma(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' | b',' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek_cmd(&mut self) -> Option<u8> {
        self.skip_ws_comma();
        let b = *self.bytes.get(self.pos)?;
        if b.is_ascii_alphabetic() {
            self.pos += 1;
            Some(b)
        } else {
            None
        }
    }

    fn next_num(&mut self) -> Option<f32> {
        self.skip_ws_comma();
        let start = self.pos;
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
            self.pos += 1;
        }
        let mut saw_digit = false;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            saw_digit = true;
            self.pos += 1;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                saw_digit = true;
                self.pos += 1;
            }
        }
        if !saw_digit {
            self.pos = start;
            return None;
        }
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
            let exp_start = self.pos;
            self.pos += 1;
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            let mut exp_digits = false;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                exp_digits = true;
                self.pos += 1;
            }
            if !exp_digits {
                self.pos = exp_start;
            }
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .parse::<f32>()
            .ok()
    }
}

fn build_svg_path_geometry(factory: &ID2D1Factory, d: &str) -> Option<ID2D1PathGeometry> {
    let geom = unsafe { factory.CreatePathGeometry() }.ok()?;
    let sink: ID2D1GeometrySink = unsafe { geom.Open() }.ok()?;
    let ok = parse_svg_path_into_sink(d, &sink);
    let close_ok = unsafe { sink.Close() }.is_ok();
    (ok && close_ok).then_some(geom)
}

fn parse_svg_path_into_sink(d: &str, sink: &ID2D1GeometrySink) -> bool {
    unsafe {
        sink.SetFillMode(D2D1_FILL_MODE_ALTERNATE);
    }
    let mut cur = SvgCursor::new(d);
    let mut cmd = 0u8;
    let mut x = 0.0f32;
    let mut y = 0.0f32;
    let mut sx = 0.0f32;
    let mut sy = 0.0f32;
    let mut last_cx = 0.0f32;
    let mut last_cy = 0.0f32;
    let mut last_cmd = 0u8;
    let mut in_figure = false;

    loop {
        if let Some(next_cmd) = cur.peek_cmd() {
            cmd = next_cmd;
        } else {
            cur.skip_ws_comma();
            if cur.pos >= cur.bytes.len() {
                break;
            }
            if cmd == 0 {
                return false;
            }
        }
        match cmd {
            b'M' | b'm' => {
                let Some(nx) = cur.next_num() else { return false };
                let Some(ny) = cur.next_num() else { return false };
                if in_figure {
                    unsafe {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                }
                if cmd == b'm' {
                    x += nx;
                    y += ny;
                    cmd = b'l';
                } else {
                    x = nx;
                    y = ny;
                    cmd = b'L';
                }
                sx = x;
                sy = y;
                unsafe {
                    sink.BeginFigure(Vector2 { X: x, Y: y }, D2D1_FIGURE_BEGIN_FILLED);
                }
                in_figure = true;
                last_cmd = b'M';
            }
            b'L' | b'l' => {
                let Some(nx) = cur.next_num() else { return false };
                let Some(ny) = cur.next_num() else { return false };
                if !in_figure {
                    return false;
                }
                if cmd == b'l' {
                    x += nx;
                    y += ny;
                } else {
                    x = nx;
                    y = ny;
                }
                unsafe {
                    sink.AddLine(Vector2 { X: x, Y: y });
                }
                last_cmd = b'L';
            }
            b'H' | b'h' => {
                let Some(nx) = cur.next_num() else { return false };
                if !in_figure {
                    return false;
                }
                x = if cmd == b'h' { x + nx } else { nx };
                unsafe {
                    sink.AddLine(Vector2 { X: x, Y: y });
                }
                last_cmd = b'H';
            }
            b'V' | b'v' => {
                let Some(ny) = cur.next_num() else { return false };
                if !in_figure {
                    return false;
                }
                y = if cmd == b'v' { y + ny } else { ny };
                unsafe {
                    sink.AddLine(Vector2 { X: x, Y: y });
                }
                last_cmd = b'V';
            }
            b'C' | b'c' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x3), Some(y3)) = (
                    cur.next_num(),
                    cur.next_num(),
                    cur.next_num(),
                    cur.next_num(),
                    cur.next_num(),
                    cur.next_num(),
                ) else {
                    return false;
                };
                if !in_figure {
                    return false;
                }
                let (p1, p2, p3) = if cmd == b'c' {
                    (
                        Vector2 { X: x + x1, Y: y + y1 },
                        Vector2 { X: x + x2, Y: y + y2 },
                        Vector2 { X: x + x3, Y: y + y3 },
                    )
                } else {
                    (
                        Vector2 { X: x1, Y: y1 },
                        Vector2 { X: x2, Y: y2 },
                        Vector2 { X: x3, Y: y3 },
                    )
                };
                unsafe {
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: p1,
                        point2: p2,
                        point3: p3,
                    });
                }
                last_cx = p2.X;
                last_cy = p2.Y;
                x = p3.X;
                y = p3.Y;
                last_cmd = b'C';
            }
            b'S' | b's' => {
                let (Some(x2), Some(y2), Some(x3), Some(y3)) = (
                    cur.next_num(),
                    cur.next_num(),
                    cur.next_num(),
                    cur.next_num(),
                ) else {
                    return false;
                };
                if !in_figure {
                    return false;
                }
                let p1 = if matches!(last_cmd, b'C' | b'S') {
                    Vector2 {
                        X: 2.0 * x - last_cx,
                        Y: 2.0 * y - last_cy,
                    }
                } else {
                    Vector2 { X: x, Y: y }
                };
                let (p2, p3) = if cmd == b's' {
                    (
                        Vector2 { X: x + x2, Y: y + y2 },
                        Vector2 { X: x + x3, Y: y + y3 },
                    )
                } else {
                    (Vector2 { X: x2, Y: y2 }, Vector2 { X: x3, Y: y3 })
                };
                unsafe {
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: p1,
                        point2: p2,
                        point3: p3,
                    });
                }
                last_cx = p2.X;
                last_cy = p2.Y;
                x = p3.X;
                y = p3.Y;
                last_cmd = b'S';
            }
            b'Q' | b'q' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
                    cur.next_num(),
                    cur.next_num(),
                    cur.next_num(),
                    cur.next_num(),
                ) else {
                    return false;
                };
                if !in_figure {
                    return false;
                }
                let (p1, p2) = if cmd == b'q' {
                    (
                        Vector2 { X: x + x1, Y: y + y1 },
                        Vector2 { X: x + x2, Y: y + y2 },
                    )
                } else {
                    (Vector2 { X: x1, Y: y1 }, Vector2 { X: x2, Y: y2 })
                };
                unsafe {
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: p1,
                        point2: p2,
                    });
                }
                last_cx = p1.X;
                last_cy = p1.Y;
                x = p2.X;
                y = p2.Y;
                last_cmd = b'Q';
            }
            b'Z' | b'z' => {
                if in_figure {
                    unsafe {
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    }
                    in_figure = false;
                }
                x = sx;
                y = sy;
                last_cmd = b'Z';
                cmd = 0;
            }
            _ => return false,
        }
    }
    if in_figure {
        unsafe {
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
    }
    true
}

impl Drop for Canvas {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg(test)]
mod tests {
    use super::{map_studio_mono_light, Canvas};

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
        assert!(canvas.svg_cache.is_empty());

        // Idempotent second call before Drop.
        canvas.release_all();
        assert!(canvas.factory.is_none());
    }

    #[test]
    fn embedded_rubik_loads_and_measures_cleanly() {
        let mut canvas = Canvas::new();
        assert!(canvas.ensure_factories());
        let collection = canvas
            .font_collection
            .as_ref()
            .expect("embedded Rubik font collection should load");
        let wide = litewall_win::strings::to_wide(super::EMBEDDED_FONT_FAMILY);
        let mut index = 0u32;
        let mut exists = windows_core::BOOL(0);
        unsafe {
            collection
                .FindFamilyName(
                    windows::core::PCWSTR(wide.as_ptr()),
                    &mut index,
                    &mut exists,
                )
                .expect("FindFamilyName should succeed");
        }
        assert!(exists.as_bool(), "Rubik family must exist in embedded collection");
        assert!(canvas.get_or_create_format(12.0, false, true).is_some());
        assert!(canvas.get_or_create_format(21.0, true, true).is_some());
        assert!(canvas.measure_text_width("Playlists", 21.0, true) > 20.0);

        canvas.release_all();
        assert!(canvas.font_collection.is_none());
        assert!(canvas.font_loader.is_none());
        assert!(canvas.text_params.is_none());
        // Idempotent second call before Drop.
        canvas.release_all();
        assert!(canvas.font_collection.is_none());
    }

    #[test]
    fn svg_path_parser_builds_all_commands_and_releases_cleanly() {
        let mut canvas = Canvas::new();
        assert!(canvas.ensure_factories());
        let factory = canvas.factory.as_ref().unwrap();
        let sample = "M2 2h4v4H2z m8 0l4 4-4 4c-1-1-1-3 0-4s1-3 0-4q2 2 4 0Z";
        let geom = super::build_svg_path_geometry(factory, sample);
        assert!(geom.is_some());
        canvas.svg_cache.insert(sample, geom.unwrap());
        assert_eq!(canvas.svg_cache.len(), 1);
        canvas.release_all();
        assert!(canvas.svg_cache.is_empty());
    }

    #[test]
    fn light_mode_palette_mapper_preserves_strict_monochrome_and_high_contrast() {
        let dark_samples = [
            0x000000u32, 0x030303, 0x050505, 0x060606, 0x070707, 0x090909, 0x0F0F0F, 0x1C1C1C,
            0x232323, 0x242424, 0x3D3D3D, 0x767676, 0xA8A8A8, 0xF5F5F5, 0xFFFFFF, 0xE8E8E8,
            0xCFCFCF,
        ];
        for c in dark_samples {
            let m = map_studio_mono_light(c);
            let r = (m >> 16) & 0xFF;
            let g = (m >> 8) & 0xFF;
            let b = m & 0xFF;
            assert_eq!(r, g, "mapped 0x{c:06X} -> 0x{m:06X} must be monochrome");
            assert_eq!(g, b, "mapped 0x{c:06X} -> 0x{m:06X} must be monochrome");
        }
        // Colored media accents pass through untouched.
        assert_eq!(map_studio_mono_light(0x4A88FF), 0x4A88FF);
        assert_eq!(map_studio_mono_light(0x38D9FF), 0x38D9FF);
        // WCAG luminance contrast between mapped WHITE text (18) and mapped SURFACE (252) > 7:1.
        let lum = |v: u32| {
            let s = v as f64 / 255.0;
            if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        let l_fg = lum(map_studio_mono_light(0xF5F5F5) & 0xFF);
        let l_bg = lum(map_studio_mono_light(0x0F0F0F) & 0xFF);
        let ratio = (l_bg.max(l_fg) + 0.05) / (l_bg.min(l_fg) + 0.05);
        assert!(ratio >= 7.0, "light mode contrast too low: {ratio:.2}");
    }
}
