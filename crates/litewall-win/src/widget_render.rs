//! Software Direct2D (`D2D1_RENDER_TARGET_TYPE_SOFTWARE`) + DirectWrite renderers for all
//! 54 Desktop Widgets, producing premultiplied BGRA DIB surfaces with zero GPU/VRAM bloat.

use crate::imaging::Still;
use crate::session::windows_build;
use crate::strings::to_wide;
use crate::telemetry::NetAdapterInfo;
use crate::widget_providers::{
    format_uptime, AudioState, DisplayInfo, DriveUsage, HardwareSpecs, MediaSessionInfo,
    PowerAndBtSnapshot, SparklineHistory, SpotlightResult, TickerQuote, WeatherData, SPECTRUM_BANDS,
};
use crate::widget_providers_v4::{AppAudioEntry, AudioOutputDevice, FolderItem, ProcessEntry};
use litewall_core::taskbar_hud::TelemetrySample;
use litewall_core::widgets::{
    active_lrc_window, bcd_clock_columns, days_until_date, dot_glyph_5x7, kanji_weekday,
    month_calendar_grid, parse_countdown_param, parse_dock_entries, parse_quote_entry,
    parse_sun_moon_param, parse_world_cities, solar_lunar_snapshot, word_clock_state,
    year_month_day_progress, SunMoonParam, WeatherGlyphKind, WidgetInstance,
    CURATED_MINIMAL_QUOTES, WORD_CLOCK_ROWS,
};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::ffi::c_void;
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, ID2D1GradientStopCollection,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows_numerics::Vector2;

pub struct WidgetDib {
    pub dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    pub width: i32,
    pub height: i32,
}

impl WidgetDib {
    pub fn new(width: i32, height: i32) -> Option<Self> {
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

    pub fn bounds_rect(&self) -> RECT {
        RECT {
            left: 0,
            top: 0,
            right: self.width,
            bottom: self.height,
        }
    }

    pub fn copy_bgra(&self) -> Vec<u8> {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts(self.bits, len) }.to_vec()
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }

    pub fn clear_transparent(&mut self) {
        self.bytes_mut().fill(0);
    }
}

impl Drop for WidgetDib {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WidgetAction {
    WeatherRefresh,
    FocusToggle,
    FocusReset,
    TickerRefresh,
    ToggleMute,
    ToggleMic,
    TakeScreenshot,
    SleepDisplay,
    ToggleDesktopIcons,
    CalPrev,
    CalNext,
    CalToday,
    PhotoNext,
    SpotlightFocus,
    SpotlightRun(usize),
    SetVolumePct,
    SetBrightnessPct,
    ToggleEcoPower,
    ToggleOutputMute,
    DockLaunch(usize),
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    SparklineCycle,
    OpenDrive(String),
    PingRefresh,
    TodoToggle(usize),
    TodoClearDone,
    StickyEditFocus,
    StickyEditDone,
    StickyPasteClipboard,
    PomoToggle,
    PomoReset,
    PomoModeToggle,
    HabitToggle(usize),
    AppMixerSetVol(u32, u8),
    AppMixerToggleMute(u32),
    AudioSwitchOutput(String),
    QuoteCycle,
    QuoteEditFocus,
    QuoteEditDone,
    ClipCopy(usize),
    ClipToggleMask,
    ClipTogglePause,
    ProcToggleSort,
    GithubRefresh,
    DrawerOpenHeader,
    DrawerOpenItem(usize),
    AmbientSet(u8, u8, u8),
    AmbientMuteAll,
    FxRefresh,
}

#[derive(Clone, Debug)]
pub struct HitZone {
    pub rect: D2D_RECT_F,
    pub action: WidgetAction,
}

impl HitZone {
    fn new(x: f32, y: f32, w: f32, h: f32, action: WidgetAction) -> Self {
        Self {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            action,
        }
    }
}

pub struct WidgetRenderData<'a> {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub dow: u32,
    pub hour24: u32,
    pub minute: u32,
    pub second: u32,
    pub utc_hour24: u32,
    pub utc_minute: u32,
    pub flip_anim_t: f32,
    pub sample: &'a TelemetrySample,
    pub sparkline: &'a SparklineHistory,
    pub hw_specs: &'a HardwareSpecs,
    pub uptime_secs: u64,
    pub net_info: &'a NetAdapterInfo,
    pub ping_ms: Option<u32>,
    pub drives: &'a [DriveUsage],
    pub display: &'a DisplayInfo,
    pub wallpaper_fps: f32,
    pub wallpaper_state: &'a str,
    pub power: &'a PowerAndBtSnapshot,
    pub audio: &'a AudioState,
    pub weather: Option<&'a WeatherData>,
    pub tickers: &'a [TickerQuote],
    pub media: &'a MediaSessionInfo,
    pub spectrum: &'a [f32; SPECTRUM_BANDS],
    pub spectrum_active: bool,
    pub focus_elapsed_sec: u32,
    pub focus_running: bool,
    pub cal_year: i32,
    pub cal_month: u32,
    pub photo_caption: &'a str,
    pub photo_still: Option<&'a Arc<Still>>,
    pub dock_icons: &'a [Option<Arc<Still>>],
    pub spotlight_active: bool,
    pub spotlight_query: &'a str,
    pub spotlight_results: &'a [SpotlightResult],
    pub spotlight_sel: usize,
    pub light_theme: bool,
    pub wallpaper_is_light: bool,
    pub is_hovered: bool,
    pub is_dragging: bool,
    pub effective_locked: bool,
    pub hover_pt: Option<(f32, f32)>,
    pub todo_items: &'a [(bool, String)],
    pub sticky_text: &'a str,
    pub note_editing: bool,
    pub note_draft: &'a str,
    pub habit_masks: &'a [(String, u8)],
    pub pomo_remaining_s: u32,
    pub pomo_running: bool,
    pub pomo_is_break: bool,
    pub quote_index: usize,
    pub lyrics_lines: &'a [(f32, String)],
    pub app_sessions: &'a [AppAudioEntry],
    pub audio_outputs: &'a [AudioOutputDevice],
    pub clips: &'a [String],
    pub clip_copied_flash: bool,
    pub clip_masked: bool,
    pub clip_paused: bool,
    pub processes: &'a [ProcessEntry],
    pub github_cells: &'a [u8],
    pub cpu_cores: &'a [f32],
    pub drawer_title: &'a str,
    pub drawer_items: &'a [FolderItem],
    pub ambient_levels: (u8, u8, u8),
    pub fx_rates: &'a [(String, f64)],
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum FontFamilyKind {
    Ui,
    Serif,
    Mono,
    Kanji,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum AlignKind {
    Left,
    Center,
    Right,
}

pub struct PremulWidgetCanvas {
    factory: Option<ID2D1Factory>,
    dwrite: Option<IDWriteFactory>,
    target: Option<ID2D1DCRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    round_stroke: Option<ID2D1StrokeStyle>,
    fonts: HashMap<(FontFamilyKind, i32, u8, AlignKind), IDWriteTextFormat>,
    stops: HashMap<[(u32, u16); 3], ID2D1GradientStopCollection>,
    bitmaps: HashMap<u64, ID2D1Bitmap>,
    target_gen: u64,
    win11: bool,
}

impl Default for PremulWidgetCanvas {
    fn default() -> Self {
        Self::new()
    }
}

impl PremulWidgetCanvas {
    pub fn new() -> Self {
        Self {
            factory: None,
            dwrite: None,
            target: None,
            brush: None,
            round_stroke: None,
            fonts: HashMap::new(),
            stops: HashMap::new(),
            bitmaps: HashMap::new(),
            target_gen: 0,
            win11: windows_build() >= 22000,
        }
    }

    pub fn release_surface_caches(&mut self) {
        self.bitmaps.clear();
        self.stops.clear();
        self.brush = None;
        self.target = None;
        self.round_stroke = None;
        self.target_gen = 0;
    }

    fn ensure_resources(&mut self) -> bool {
        let Some((factory, dwrite, target, brush, gen)) = crate::d2d_shared::acquire() else {
            return false;
        };
        if self.target_gen != gen {
            self.bitmaps.clear();
            self.stops.clear();
            self.round_stroke = None;
            self.target_gen = gen;
        }
        self.factory = Some(factory);
        self.dwrite = Some(dwrite);
        if self.round_stroke.is_none() {
            if let Some(f) = &self.factory {
                let props = D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    ..Default::default()
                };
                self.round_stroke = unsafe { f.CreateStrokeStyle(&props, None) }.ok();
            }
        }
        self.target = Some(target);
        self.brush = Some(brush);
        true
    }

    pub fn begin(&mut self, dib: &WidgetDib, transform_scale: f32) -> bool {
        if !self.ensure_resources() {
            return false;
        }
        let Some(t) = &self.target else {
            return false;
        };
        let bounds = dib.bounds_rect();
        if !crate::d2d_shared::prepare_dc_target(t, dib.dc, &bounds, transform_scale) {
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

    pub fn end(&mut self) {
        if let Some(t) = &self.target {
            if unsafe { t.EndDraw(None, None) }.is_err() {
                self.release_surface_caches();
                crate::d2d_shared::invalidate_target();
            }
        }
    }

    #[inline]
    fn rgba(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
            g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
            b: (rgb & 0xFF) as f32 / 255.0,
            a: alpha.clamp(0.0, 1.0),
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
        let target = self.target.as_ref()?;
        let collection = if let Some(s2) = s2 {
            let arr = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: Self::rgba(s0.0, s0.1),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.45,
                    color: Self::rgba(s1.0, s1.1),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: Self::rgba(s2.0, s2.1),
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
                    color: Self::rgba(s0.0, s0.1),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: Self::rgba(s1.0, s1.1),
                },
            ];
            unsafe {
                target.CreateGradientStopCollection(&arr, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            }
            .ok()?
        };
        if self.stops.len() >= 96 {
            self.stops.clear();
        }
        self.stops.insert(key, collection.clone());
        Some(collection)
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rr_linear(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rad: f32,
        p0: Vector2,
        p1: Vector2,
        s0: (u32, f32),
        s1: (u32, f32),
    ) {
        let Some(collection) = self.cached_stops(s0, s1, None) else {
            self.fill_rr(x, y, w, h, rad, s0.0, s0.1);
            return;
        };
        let Some(t) = &self.target else {
            return;
        };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: p0,
            endPoint: p1,
        };
        let Ok(brush) = (unsafe { t.CreateLinearGradientBrush(&props, None, &collection) })
        else {
            self.fill_rr(x, y, w, h, rad, s0.0, s0.1);
            return;
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: rad,
            radiusY: rad,
        };
        unsafe { t.FillRoundedRectangle(&rounded, &brush) };
    }

    #[allow(clippy::too_many_arguments)]
    fn stroke_rr_sunlit(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rad: f32,
        stroke_w: f32,
        top_left: (u32, f32),
        mid: (u32, f32),
        bottom_right: (u32, f32),
    ) {
        let Some(collection) = self.cached_stops(top_left, mid, Some(bottom_right)) else {
            self.stroke_rr(x, y, w, h, rad, mid.0, mid.1, stroke_w);
            return;
        };
        let Some(t) = &self.target else {
            return;
        };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: x, Y: y },
            endPoint: Vector2 { X: x + w, Y: y + h },
        };
        let Ok(brush) = (unsafe { t.CreateLinearGradientBrush(&props, None, &collection) })
        else {
            self.stroke_rr(x, y, w, h, rad, mid.0, mid.1, stroke_w);
            return;
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x + 0.5,
                top: y + 0.5,
                right: x + w - 0.5,
                bottom: y + h - 0.5,
            },
            radiusX: rad,
            radiusY: rad,
        };
        unsafe { t.DrawRoundedRectangle(&rounded, &brush, stroke_w, None::<&ID2D1StrokeStyle>) };
    }

    fn top_highlight(&mut self, x: f32, y: f32, w: f32, rad: f32, alpha: f32) {
        if w <= rad * 2.0 + 4.0 {
            return;
        }
        let Some(collection) = self.cached_stops(
            (0xFFFFFF, alpha),
            (0xFFFFFF, alpha * 0.35),
            Some((0xFFFFFF, 0.0)),
        ) else {
            return;
        };
        let Some(t) = &self.target else {
            return;
        };
        let inset = (rad * 0.55).max(4.0);
        let x1 = x + inset;
        let x2 = x + w - inset;
        let py = y + 0.8;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: x1, Y: py },
            endPoint: Vector2 { X: x2, Y: py },
        };
        let Ok(brush) = (unsafe { t.CreateLinearGradientBrush(&props, None, &collection) })
        else {
            return;
        };
        unsafe {
            t.DrawLine(
                Vector2 { X: x1, Y: py },
                Vector2 { X: x2, Y: py },
                &brush,
                1.0,
                None::<&ID2D1StrokeStyle>,
            );
        }
    }

    fn fill_polygon(&self, pts: &[Vector2], rgb: u32, alpha: f32) {
        let (Some(f), Some(t), Some(b)) = (&self.factory, &self.target, &self.brush) else {
            return;
        };
        if pts.len() < 3 {
            return;
        }
        let Ok(geo) = (unsafe { f.CreatePathGeometry() }) else {
            return;
        };
        let Ok(sink) = (unsafe { geo.Open() }) else {
            return;
        };
        unsafe {
            sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
            for p in &pts[1..] {
                sink.AddLine(*p);
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                b.SetColor(&Self::rgba(rgb, alpha));
                t.FillGeometry(&geo, b, None);
            }
        }
    }

    fn stroke_polyline(&self, pts: &[Vector2], closed: bool, rgb: u32, alpha: f32, width: f32) {
        let (Some(f), Some(t), Some(b)) = (&self.factory, &self.target, &self.brush) else {
            return;
        };
        if pts.len() < 2 {
            return;
        }
        let Ok(geo) = (unsafe { f.CreatePathGeometry() }) else {
            return;
        };
        let Ok(sink) = (unsafe { geo.Open() }) else {
            return;
        };
        unsafe {
            sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_HOLLOW);
            for p in &pts[1..] {
                sink.AddLine(*p);
            }
            sink.EndFigure(if closed {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
            if sink.Close().is_ok() {
                b.SetColor(&Self::rgba(rgb, alpha));
                t.DrawGeometry(&geo, b, width, self.round_stroke.as_ref());
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tick_ring(
        &self,
        cx: f32,
        cy: f32,
        r_in: f32,
        r_out: f32,
        count: usize,
        start_deg: f32,
        sweep_deg: f32,
        rgb: u32,
        alpha: f32,
        width: f32,
    ) {
        if count == 0 {
            return;
        }
        let denom = if (sweep_deg - 360.0).abs() < 0.5 || count == 1 {
            count as f32
        } else {
            (count - 1) as f32
        };
        for i in 0..count {
            let deg = start_deg + sweep_deg * (i as f32 / denom);
            let a = (deg - 90.0) * PI / 180.0;
            self.line(
                cx + a.cos() * r_in,
                cy + a.sin() * r_in,
                cx + a.cos() * r_out,
                cy + a.sin() * r_out,
                rgb,
                alpha,
                width,
            );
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
                self.round_stroke.as_ref(),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rr(&self, x: f32, y: f32, w: f32, h: f32, rad: f32, rgb: u32, alpha: f32) {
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
    fn stroke_rr(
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

    fn fill_circle(&self, cx: f32, cy: f32, r: f32, rgb: u32, alpha: f32) {
        let (Some(t), Some(b)) = (&self.target, &self.brush) else {
            return;
        };
        unsafe {
            b.SetColor(&Self::rgba(rgb, alpha));
            t.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: r,
                    radiusY: r,
                },
                b,
            );
        }
    }

    fn stroke_circle(&self, cx: f32, cy: f32, r: f32, rgb: u32, alpha: f32, stroke_w: f32) {
        let (Some(t), Some(b)) = (&self.target, &self.brush) else {
            return;
        };
        unsafe {
            b.SetColor(&Self::rgba(rgb, alpha));
            t.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: r,
                    radiusY: r,
                },
                b,
                stroke_w,
                None::<&ID2D1StrokeStyle>,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_arc(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        start_deg: f32,
        sweep_deg: f32,
        rgb: u32,
        alpha: f32,
        stroke_w: f32,
    ) {
        let (Some(f), Some(t), Some(b)) = (&self.factory, &self.target, &self.brush) else {
            return;
        };
        let sweep = sweep_deg.clamp(0.5, 359.5);
        let a0 = (start_deg - 90.0) * PI / 180.0;
        let a1 = (start_deg + sweep - 90.0) * PI / 180.0;
        let p0 = Vector2 {
            X: cx + radius * a0.cos(),
            Y: cy + radius * a0.sin(),
        };
        let p1 = Vector2 {
            X: cx + radius * a1.cos(),
            Y: cy + radius * a1.sin(),
        };
        let Ok(geo) = (unsafe { f.CreatePathGeometry() }) else {
            return;
        };
        let Ok(sink) = (unsafe { geo.Open() }) else {
            return;
        };
        unsafe {
            sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p1,
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if sweep >= 180.0 {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                b.SetColor(&Self::rgba(rgb, alpha));
                t.DrawGeometry(&geo, b, stroke_w, self.round_stroke.as_ref());
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_area_sparkline(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        values: &[f32],
        rgb: u32,
        max_floor: f32,
    ) {
        if values.is_empty() || self.factory.is_none() || self.target.is_none() || self.brush.is_none() {
            return;
        }
        let peak = values
            .iter()
            .copied()
            .fold(max_floor, f32::max)
            .max(1.0);
        let count = values.len().max(2);
        let pts: Vec<Vector2> = if values.len() == 1 {
            vec![
                Vector2 {
                    X: x,
                    Y: y + h - 4.0 - (values[0] / peak).clamp(0.0, 1.0) * (h - 8.0),
                },
                Vector2 {
                    X: x + w,
                    Y: y + h - 4.0 - (values[0] / peak).clamp(0.0, 1.0) * (h - 8.0),
                },
            ]
        } else {
            values
                .iter()
                .enumerate()
                .map(|(i, &v)| Vector2 {
                    X: x + w * (i as f32 / (count - 1) as f32),
                    Y: y + h - 4.0 - (v / peak).clamp(0.0, 1.0) * (h - 8.0),
                })
                .collect()
        };

        let area_stops = self.cached_stops((rgb, 0.24), (rgb, 0.0), None);
        if let (Some(f), Some(t), Some(b)) = (&self.factory, &self.target, &self.brush) {
            if let Ok(area_geo) = unsafe { f.CreatePathGeometry() } {
                if let Ok(sink) = unsafe { area_geo.Open() } {
                    unsafe {
                        sink.BeginFigure(Vector2 { X: pts[0].X, Y: y + h }, D2D1_FIGURE_BEGIN_FILLED);
                        for p in &pts {
                            sink.AddLine(*p);
                        }
                        sink.AddLine(Vector2 {
                            X: pts.last().unwrap().X,
                            Y: y + h,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            if let Some(col) = area_stops {
                                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                                    startPoint: Vector2 { X: x, Y: y },
                                    endPoint: Vector2 { X: x, Y: y + h },
                                };
                                if let Ok(gb) = t.CreateLinearGradientBrush(&props, None, &col) {
                                    t.FillGeometry(&area_geo, &gb, None);
                                } else {
                                    b.SetColor(&Self::rgba(rgb, 0.14));
                                    t.FillGeometry(&area_geo, b, None);
                                }
                            } else {
                                b.SetColor(&Self::rgba(rgb, 0.14));
                                t.FillGeometry(&area_geo, b, None);
                            }
                        }
                    }
                }
            }
            if let Ok(line_geo) = unsafe { f.CreatePathGeometry() } {
                if let Ok(sink) = unsafe { line_geo.Open() } {
                    unsafe {
                        sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_HOLLOW);
                        for p in &pts[1..] {
                            sink.AddLine(*p);
                        }
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            b.SetColor(&Self::rgba(rgb, 0.96));
                            t.DrawGeometry(&line_geo, b, 1.8, self.round_stroke.as_ref());
                        }
                    }
                }
            }
        }
        if let Some(last) = pts.last() {
            self.fill_circle(last.X, last.Y, 5.2, rgb, 0.22);
            self.fill_circle(last.X, last.Y, 2.4, 0xFFFFFF, 0.98);
        }
    }

    fn text_format(
        &mut self,
        family: FontFamilyKind,
        size: f32,
        weight: u8,
        align: AlignKind,
    ) -> Option<IDWriteTextFormat> {
        let key = (family, (size * 10.0).round() as i32, weight, align);
        if let Some(fmt) = self.fonts.get(&key) {
            return Some(fmt.clone());
        }
        let dw = self.dwrite.as_ref()?;
        let fam_str = match family {
            FontFamilyKind::Ui => {
                if self.win11 {
                    "Segoe UI Variable Text"
                } else {
                    "Segoe UI"
                }
            }
            FontFamilyKind::Serif => "Georgia",
            FontFamilyKind::Mono => "Consolas",
            FontFamilyKind::Kanji => "Yu Gothic UI",
        };
        let family_w = to_wide(fam_str);
        let locale_w = to_wide("en-US");
        let w = match weight {
            0 => DWRITE_FONT_WEIGHT_LIGHT,
            2 => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            3 => DWRITE_FONT_WEIGHT_BOLD,
            _ => DWRITE_FONT_WEIGHT_NORMAL,
        };
        let fmt = unsafe {
            dw.CreateTextFormat(
                PCWSTR(family_w.as_ptr()),
                None,
                w,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(locale_w.as_ptr()),
            )
        }
        .ok()?;
        unsafe {
            let _ = fmt.SetTextAlignment(match align {
                AlignKind::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                AlignKind::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                AlignKind::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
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

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        family: FontFamilyKind,
        size: f32,
        weight: u8,
        align: AlignKind,
        rgb: u32,
        alpha: f32,
        halo: bool,
    ) {
        if text.is_empty() {
            return;
        }
        let Some(fmt) = self.text_format(family, size, weight, align) else {
            return;
        };
        let (Some(t), Some(b)) = (&self.target, &self.brush) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if halo {
                let lum = ((rgb >> 16) & 0xFF) * 3 + ((rgb >> 8) & 0xFF) * 6 + (rgb & 0xFF);
                let halo_rgb = if lum > 1280 { 0x05070C } else { 0xFFFFFF };
                b.SetColor(&Self::rgba(halo_rgb, alpha * 0.42));
                t.DrawText(
                    &wide,
                    &fmt,
                    &D2D_RECT_F {
                        left: x + 0.8,
                        top: y + 1.2,
                        right: x + w + 0.8,
                        bottom: y + h + 1.2,
                    },
                    b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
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

    fn draw_still(&mut self, still: &Still, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
        let Some(t) = &self.target else {
            return;
        };
        if !self.bitmaps.contains_key(&still.id) {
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
                if self.bitmaps.len() >= 48 {
                    self.bitmaps.clear();
                }
                self.bitmaps.insert(still.id, bmp);
            }
        }
        if let Some(bmp) = self.bitmaps.get(&still.id) {
            unsafe {
                t.DrawBitmap(
                    bmp,
                    Some(&D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    }),
                    alpha.clamp(0.0, 1.0),
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_dot_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        dot_pitch: f32,
        dot_radius: f32,
        rgb: u32,
        alpha: f32,
        centered_width: Option<f32>,
    ) {
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            return;
        }
        let glyph_w = 5.0 * dot_pitch;
        let char_gap = 1.6 * dot_pitch;
        let total_w = (chars.len() as f32) * glyph_w + ((chars.len().saturating_sub(1)) as f32) * char_gap;
        let mut cur_x = if let Some(cw) = centered_width {
            x + (cw - total_w) * 0.5
        } else {
            x
        };
        for ch in chars {
            let rows = dot_glyph_5x7(ch);
            for (r_idx, &row) in rows.iter().enumerate() {
                for c_idx in 0..5 {
                    if (row & (1 << (4 - c_idx))) != 0 {
                        let px = cur_x + (c_idx as f32 + 0.5) * dot_pitch;
                        let py = y + (r_idx as f32 + 0.5) * dot_pitch;
                        self.fill_circle(px, py, dot_radius, rgb, alpha);
                    }
                }
            }
            cur_x += glyph_w + char_gap;
        }
    }
}

struct Palette {
    ink: u32,
    sub_ink: u32,
    halo: bool,
    well_rgb: u32,
    accent: u32,
}

fn resolve_palette(inst: &WidgetInstance, data: &WidgetRenderData<'_>) -> Palette {
    let surf = inst.effective_surface();
    let light_ink = match inst.text_mode.as_str() {
        "dark" => false,
        "light" => true,
        _ => match surf {
            "nothing" | "obsidian" => true,
            "clear" | "glass" => !data.wallpaper_is_light,
            _ => !data.light_theme,
        },
    };
    let (ink, sub_ink, well_rgb) = if light_ink {
        (0xF5F5F7, 0xD4D4D8, 0xFFFFFF)
    } else {
        (0x0B0B0D, 0x3F3F46, 0x09090B)
    };
    Palette {
        ink,
        sub_ink,
        halo: surf == "clear",
        well_rgb,
        accent: inst.accent_rgb,
    }
}

fn draw_surface(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    radius: f32,
    data: &WidgetRenderData<'_>,
) {
    let surf = inst.effective_surface();
    let op = f32::from(inst.opacity_pct.min(100)) / 100.0;
    let rad = radius.min(h * 0.5);

    match surf {
        "nothing" => {
            let a = (0.42 + op * 0.54).clamp(0.28, 0.96);
            c.fill_rr_linear(
                0.5,
                0.5,
                w - 1.0,
                h - 1.0,
                rad,
                Vector2 { X: 0.0, Y: 0.0 },
                Vector2 { X: 0.0, Y: h },
                (0x111114, a),
                (0x0A0A0D, a),
            );
            c.stroke_rr_sunlit(
                0.5,
                0.5,
                w - 1.0,
                h - 1.0,
                rad,
                1.0,
                (0xFFFFFF, 0.16),
                (0xFFFFFF, 0.07),
                (0xFFFFFF, 0.03),
            );
        }
        "obsidian" => {
            let a = (0.34 + op * 0.60).clamp(0.22, 0.94);
            c.fill_rr_linear(
                0.5,
                0.5,
                w - 1.0,
                h - 1.0,
                rad,
                Vector2 { X: 0.0, Y: 0.0 },
                Vector2 { X: w, Y: h },
                (0x0C0C0E, a),
                (0x060608, a),
            );
            c.stroke_rr_sunlit(
                0.5,
                0.5,
                w - 1.0,
                h - 1.0,
                rad,
                1.0,
                (0xFFFFFF, 0.20),
                (0xFFFFFF, 0.07),
                (0xFFFFFF, 0.025),
            );
            c.top_highlight(0.5, 0.5, w - 1.0, rad, 0.16);
        }
        "glass" => {
            if data.light_theme {
                let a = (op * 0.78).clamp(0.16, 0.86);
                c.fill_rr_linear(
                    0.5,
                    0.5,
                    w - 1.0,
                    h - 1.0,
                    rad,
                    Vector2 { X: 0.0, Y: 0.0 },
                    Vector2 { X: w, Y: h },
                    (0xFAFAFB, a),
                    (0xEAEAEF, a),
                );
                c.stroke_rr_sunlit(
                    0.5,
                    0.5,
                    w - 1.0,
                    h - 1.0,
                    rad,
                    1.0,
                    (0xFFFFFF, 0.85),
                    (0x000000, 0.12),
                    (0x000000, 0.18),
                );
                c.top_highlight(0.5, 0.5, w - 1.0, rad, 0.70);
            } else {
                let a = (op * 0.78).clamp(0.12, 0.84);
                c.fill_rr_linear(
                    0.5,
                    0.5,
                    w - 1.0,
                    h - 1.0,
                    rad,
                    Vector2 { X: 0.0, Y: 0.0 },
                    Vector2 { X: w, Y: h },
                    (0x17171A, a),
                    (0x0A0A0C, a),
                );
                c.stroke_rr(
                    1.5,
                    1.5,
                    w - 3.0,
                    h - 3.0,
                    (rad - 0.5).max(1.0),
                    0x000000,
                    0.32,
                    1.0,
                );
                c.stroke_rr_sunlit(
                    0.5,
                    0.5,
                    w - 1.0,
                    h - 1.0,
                    rad,
                    1.0,
                    (0xFFFFFF, 0.28),
                    (0xFFFFFF, 0.10),
                    (0xFFFFFF, 0.035),
                );
                c.top_highlight(0.5, 0.5, w - 1.0, rad, 0.24);
            }
        }
        _ => {
            // Clear: transparent by default, subtle neutral smoked obsidian or alabaster wash if user increases Opacity
            if inst.opacity_pct > 2 {
                let (top_rgb, bot_rgb) = if data.light_theme {
                    (0xFAFAFB, 0xEAEAEF)
                } else {
                    (0x131316, 0x0A0A0C)
                };
                let wa = op * 0.72;
                c.fill_rr_linear(
                    0.5,
                    0.5,
                    w - 1.0,
                    h - 1.0,
                    rad,
                    Vector2 { X: 0.0, Y: 0.0 },
                    Vector2 { X: w, Y: h },
                    (top_rgb, wa),
                    (bot_rgb, wa),
                );
                c.stroke_rr_sunlit(
                    0.5,
                    0.5,
                    w - 1.0,
                    h - 1.0,
                    rad,
                    1.0,
                    (0xFFFFFF, 0.20 * op),
                    (0xFFFFFF, 0.08 * op),
                    (0xFFFFFF, 0.03 * op),
                );
            } else if !data.effective_locked {
                // Keep a minimal alpha backing while unlocked so UpdateLayeredWindow
                // delivers drag/hover events across the widget bounds instead of passing
                // clicks through zero-alpha pixels to the desktop.
                c.fill_rr(0.5, 0.5, w - 1.0, h - 1.0, rad, 0x000000, 1.5 / 255.0);
            }
        }
    }

    // Subtle monochrome edit-mode handle while unlocked & hovered/dragging
    if !data.effective_locked && (data.is_hovered || data.is_dragging) {
        let a = if data.is_dragging { 0.72 } else { 0.38 };
        c.stroke_rr(1.0, 1.0, w - 2.0, h - 2.0, rad, 0xFFFFFF, a, 1.2);
        let cx = w * 0.5;
        for dx in [-5.0f32, 0.0, 5.0] {
            c.fill_circle(cx + dx, 5.5, 1.1, 0xFFFFFF, 0.55);
        }
    }
}

fn day_upper(dow: u32) -> &'static str {
    const DAYS: [&str; 7] = [
        "SUNDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY",
    ];
    DAYS[(dow as usize) % 7]
}

fn day_short(dow: u32) -> &'static str {
    const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
    DAYS[(dow as usize) % 7]
}

fn month_upper(m: u32) -> &'static str {
    const M: [&str; 12] = [
        "JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE", "JULY", "AUGUST", "SEPTEMBER",
        "OCTOBER", "NOVEMBER", "DECEMBER",
    ];
    M[(m.saturating_sub(1) as usize) % 12]
}

fn month_short(m: u32) -> &'static str {
    const M: [&str; 12] = [
        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
    ];
    M[(m.saturating_sub(1) as usize) % 12]
}

fn format_hm(hour24: u32, minute: u32, param: &str) -> (String, String, String, &'static str) {
    let is_12h = litewall_core::widgets::parse_is_12h_param(param);
    if is_12h {
        let ampm = if hour24 >= 12 { "PM" } else { "AM" };
        let h12 = match hour24 % 12 {
            0 => 12,
            n => n,
        };
        (
            format!("{h12:02}"),
            format!("{minute:02}"),
            format!("{h12:02}:{minute:02}"),
            ampm,
        )
    } else {
        (
            format!("{hour24:02}"),
            format!("{minute:02}"),
            format!("{hour24:02}:{minute:02}"),
            "",
        )
    }
}

fn pt_in_rect(pt: Option<(f32, f32)>, x: f32, y: f32, w: f32, h: f32) -> bool {
    pt.is_some_and(|(px, py)| px >= x && py >= y && px < x + w && py < y + h)
}

pub fn base_widget_dimensions(inst: &WidgetInstance, data: &WidgetRenderData<'_>) -> (f32, f32) {
    let (w, mut h) = litewall_core::widgets::find_catalog(&inst.kind)
        .map(|c| (f32::from(c.default_w), f32::from(c.default_h)))
        .unwrap_or((240.0, 100.0));
    if inst.kind == "spotlight_pill" && data.spotlight_active && !data.spotlight_results.is_empty()
    {
        h += 12.0 + (data.spotlight_results.len() as f32) * 34.0;
    }
    (w, h)
}

/// Renders one widget instance into an already-begun `PremulWidgetCanvas` (`0..w`, `0..h`) and returns interactive hit zones.
pub fn render_widget(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
) -> Vec<HitZone> {
    let mut hits = Vec::new();
    let pal = resolve_palette(inst, data);

    match inst.kind.as_str() {
        "mond_clock" => render_mond_clock(c, inst, w, h, data, &pal),
        "mond_rainmeter" => render_mond_rainmeter_clock(c, inst, w, h, data, &pal),
        "custom_web" => render_custom_web_preview(c, inst, w, h, data, &pal),
        "valli_clock" => render_valli_clock(c, inst, w, h, data, &pal),
        "glass_pill_clock" => render_glass_pill_clock(c, inst, w, h, data, &pal),
        "flip_clock" => render_flip_clock(c, inst, w, h, data, &pal),
        "swiss_analog" => render_swiss_analog(c, inst, w, h, data, &pal),
        "world_clock" => render_world_clock(c, inst, w, h, data, &pal),
        "word_clock" => render_word_clock(c, inst, w, h, data, &pal),
        "kanji_banner" => render_kanji_banner(c, inst, w, h, data, &pal),

        "nothing_clock" => render_nothing_clock(c, inst, w, h, data, &pal),
        "nothing_weather" => render_nothing_weather(c, inst, w, h, data, &pal, &mut hits),
        "nothing_uptime" => render_nothing_uptime(c, inst, w, h, data, &pal, &mut hits),
        "nothing_twin_dials" => render_nothing_twin_dials(c, inst, w, h, data, &pal),
        "nothing_ticker" => render_nothing_ticker(c, inst, w, h, data, &pal, &mut hits),
        "nothing_toggles" => render_nothing_toggles(c, inst, w, h, data, &pal, &mut hits),

        "battery_ring" => render_battery_ring(c, inst, w, h, data, &pal),
        "month_calendar" => render_month_calendar(c, inst, w, h, data, &pal, &mut hits),
        "photo_frame" => render_photo_frame(c, inst, w, h, data, &pal, &mut hits),
        "smart_summary" => render_smart_summary(c, inst, w, h, data, &pal, &mut hits),
        "spotlight_pill" => render_spotlight_pill(c, inst, w, h, data, &pal, &mut hits),
        "control_center" => render_control_center(c, inst, w, h, data, &pal, &mut hits),
        "app_dock" => render_app_dock(c, inst, w, h, data, &pal, &mut hits),

        "vis_bubble" => render_vis_bubble(c, inst, w, h, data, &pal),
        "monstercat_eq" => render_monstercat_eq(c, inst, w, h, data, &pal),
        "media_pill" => render_media_pill(c, inst, w, h, data, &pal, &mut hits),

        "orbital_telemetry" => render_orbital_telemetry(c, inst, w, h, data, &pal),
        "sparkline_graph" => render_sparkline_graph(c, inst, w, h, data, &pal, &mut hits),
        "drive_vaults" => render_drive_vaults(c, inst, w, h, data, &pal, &mut hits),
        "net_speed_ping" => render_net_speed_ping(c, inst, w, h, data, &pal, &mut hits),
        "hw_spec_card" => render_hw_spec_card(c, inst, w, h, data, &pal),
        "thermal_power_pill" => render_thermal_power_pill(c, inst, w, h, data, &pal),
        "display_fps_badge" => render_display_fps_badge(c, inst, w, h, data, &pal),

        "todo_checklist" => render_todo_checklist(c, inst, w, h, data, &pal, &mut hits),
        "sticky_note" => render_sticky_note(c, inst, w, h, data, &pal, &mut hits),
        "pomodoro_studio" => render_pomodoro_studio(c, inst, w, h, data, &pal, &mut hits),
        "countdown_card" => render_countdown_card(c, inst, w, h, data, &pal),
        "habit_streak" => render_habit_streak(c, inst, w, h, data, &pal, &mut hits),
        "vinyl_player" => render_vinyl_player(c, inst, w, h, data, &pal, &mut hits),
        "lyrics_card" => render_lyrics_card(c, inst, w, h, data, &pal),
        "app_mixer" => render_app_mixer(c, inst, w, h, data, &pal, &mut hits),
        "audio_switcher" => render_audio_switcher(c, inst, w, h, data, &pal, &mut hits),
        "binary_clock" => render_binary_clock(c, inst, w, h, data, &pal),
        "life_progress" => render_life_progress(c, inst, w, h, data, &pal),
        "sun_moon_arc" => render_sun_moon_arc(c, inst, w, h, data, &pal),
        "quote_banner" => render_quote_banner(c, inst, w, h, data, &pal, &mut hits),
        "clipboard_vault" => render_clipboard_vault(c, inst, w, h, data, &pal, &mut hits),
        "process_monitor" => render_process_monitor(c, inst, w, h, data, &pal, &mut hits),
        "github_heatmap" => render_github_heatmap(c, inst, w, h, data, &pal, &mut hits),
        "cpu_core_grid" => render_cpu_core_grid(c, inst, w, h, data, &pal),
        "folder_drawer" => render_folder_drawer(c, inst, w, h, data, &pal, &mut hits),
        "ambient_mixer" => render_ambient_mixer(c, inst, w, h, data, &pal, &mut hits),
        "currency_board" => render_currency_board(c, inst, w, h, data, &pal, &mut hits),
        "liquid_glass_hero_clock" => render_liquid_glass_hero_clock(c, inst, w, h, data, &pal),
        "vinyl_glass_player" => render_vinyl_glass_player(c, inst, w, h, data, &pal, &mut hits),
        "glass_rings_pill" => render_glass_rings_pill(c, inst, w, h, data, &pal),
        _ => {}
    }

    hits
}

// ---------- Custom Vector Icons (Zero Raw Emoji/Unicode Boxes) ----------

#[inline]
fn is_light_ink(pal: &Palette) -> bool {
    pal.ink != 0x0B0B0D
}

#[inline]
fn well_fill(pal: &Palette) -> (u32, f32) {
    if is_light_ink(pal) {
        (0x000000, 0.28)
    } else {
        (0x000000, 0.06)
    }
}

#[inline]
fn well_rim(pal: &Palette) -> (u32, f32) {
    if is_light_ink(pal) {
        (0xFFFFFF, 0.08)
    } else {
        (0x000000, 0.10)
    }
}

#[inline]
fn signal_col(pal: &Palette) -> u32 {
    if !is_light_ink(pal) && pal.accent == 0xF5F5F7 {
        pal.ink
    } else {
        pal.accent
    }
}

fn draw_icon_prev(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.fill_rr(cx - 5.2, cy - 4.4, 1.7, 8.8, 0.7, rgb, alpha);
    c.fill_polygon(
        &[
            Vector2 { X: cx - 2.4, Y: cy },
            Vector2 { X: cx + 4.8, Y: cy - 4.6 },
            Vector2 { X: cx + 4.8, Y: cy + 4.6 },
        ],
        rgb,
        alpha,
    );
}

fn draw_icon_next(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.fill_polygon(
        &[
            Vector2 { X: cx + 2.4, Y: cy },
            Vector2 { X: cx - 4.8, Y: cy - 4.6 },
            Vector2 { X: cx - 4.8, Y: cy + 4.6 },
        ],
        rgb,
        alpha,
    );
    c.fill_rr(cx + 3.5, cy - 4.4, 1.7, 8.8, 0.7, rgb, alpha);
}

fn draw_icon_play(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.fill_polygon(
        &[
            Vector2 { X: cx - 3.6, Y: cy - 5.4 },
            Vector2 { X: cx + 5.6, Y: cy },
            Vector2 { X: cx - 3.6, Y: cy + 5.4 },
        ],
        rgb,
        alpha,
    );
}

fn draw_icon_pause(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.fill_rr(cx - 4.2, cy - 5.0, 2.8, 10.0, 1.0, rgb, alpha);
    c.fill_rr(cx + 1.4, cy - 5.0, 2.8, 10.0, 1.0, rgb, alpha);
}

fn draw_icon_bolt(c: &PremulWidgetCanvas, cx: f32, cy: f32, s: f32, rgb: u32, alpha: f32) {
    c.fill_polygon(
        &[
            Vector2 { X: cx + 0.8 * s, Y: cy - 5.8 * s },
            Vector2 { X: cx - 4.0 * s, Y: cy + 0.6 * s },
            Vector2 { X: cx - 0.3 * s, Y: cy + 0.6 * s },
            Vector2 { X: cx - 1.2 * s, Y: cy + 5.8 * s },
            Vector2 { X: cx + 4.0 * s, Y: cy - 0.7 * s },
            Vector2 { X: cx + 0.3 * s, Y: cy - 0.7 * s },
        ],
        rgb,
        alpha,
    );
}

fn draw_icon_battery(
    c: &PremulWidgetCanvas,
    cx: f32,
    cy: f32,
    pct: u8,
    rgb: u32,
    fill_rgb: u32,
    alpha: f32,
) {
    let bx = cx - 7.5;
    let by = cy - 4.5;
    c.stroke_rr(bx, by, 13.5, 9.0, 2.0, rgb, alpha * 0.85, 1.2);
    c.fill_rr(bx + 14.0, cy - 2.0, 1.8, 4.0, 0.8, rgb, alpha * 0.75);
    let inner_w = (9.5 * (f32::from(pct.min(100)) / 100.0)).max(1.5);
    c.fill_rr(bx + 2.0, by + 2.0, inner_w, 5.0, 1.0, fill_rgb, alpha);
}

fn draw_icon_arrow_down(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.line(cx, cy - 4.0, cx, cy + 3.8, rgb, alpha, 1.4);
    c.stroke_polyline(
        &[
            Vector2 { X: cx - 3.0, Y: cy + 0.8 },
            Vector2 { X: cx, Y: cy + 4.0 },
            Vector2 { X: cx + 3.0, Y: cy + 0.8 },
        ],
        false,
        rgb,
        alpha,
        1.4,
    );
}

fn draw_icon_arrow_up(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.line(cx, cy - 3.8, cx, cy + 4.0, rgb, alpha, 1.4);
    c.stroke_polyline(
        &[
            Vector2 { X: cx - 3.0, Y: cy - 0.8 },
            Vector2 { X: cx, Y: cy - 4.0 },
            Vector2 { X: cx + 3.0, Y: cy - 0.8 },
        ],
        false,
        rgb,
        alpha,
        1.4,
    );
}

fn draw_icon_chevron_left(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.stroke_polyline(
        &[
            Vector2 { X: cx + 2.2, Y: cy - 4.0 },
            Vector2 { X: cx - 2.0, Y: cy },
            Vector2 { X: cx + 2.2, Y: cy + 4.0 },
        ],
        false,
        rgb,
        alpha,
        1.5,
    );
}

fn draw_icon_chevron_right(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.stroke_polyline(
        &[
            Vector2 { X: cx - 2.2, Y: cy - 4.0 },
            Vector2 { X: cx + 2.0, Y: cy },
            Vector2 { X: cx - 2.2, Y: cy + 4.0 },
        ],
        false,
        rgb,
        alpha,
        1.5,
    );
}

fn draw_icon_search(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.stroke_circle(cx - 1.5, cy - 1.5, 5.2, rgb, alpha, 1.6);
    c.line(cx + 2.2, cy + 2.2, cx + 6.4, cy + 6.4, rgb, alpha, 1.7);
}

fn draw_icon_return_key(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.stroke_polyline(
        &[
            Vector2 { X: cx + 4.5, Y: cy - 3.5 },
            Vector2 { X: cx + 4.5, Y: cy + 1.2 },
            Vector2 { X: cx - 4.5, Y: cy + 1.2 },
        ],
        false,
        rgb,
        alpha,
        1.3,
    );
    c.stroke_polyline(
        &[
            Vector2 { X: cx - 1.8, Y: cy - 1.4 },
            Vector2 { X: cx - 4.7, Y: cy + 1.2 },
            Vector2 { X: cx - 1.8, Y: cy + 3.8 },
        ],
        false,
        rgb,
        alpha,
        1.3,
    );
}

fn draw_icon_speaker(c: &PremulWidgetCanvas, cx: f32, cy: f32, muted: bool, rgb: u32, alpha: f32) {
    c.fill_polygon(
        &[
            Vector2 { X: cx - 5.5, Y: cy - 2.2 },
            Vector2 { X: cx - 2.6, Y: cy - 2.2 },
            Vector2 { X: cx + 1.4, Y: cy - 5.2 },
            Vector2 { X: cx + 1.4, Y: cy + 5.2 },
            Vector2 { X: cx - 2.6, Y: cy + 2.2 },
            Vector2 { X: cx - 5.5, Y: cy + 2.2 },
        ],
        rgb,
        alpha,
    );
    if muted {
        c.line(cx + 3.2, cy - 2.6, cx + 6.6, cy + 2.6, rgb, alpha, 1.4);
        c.line(cx + 6.6, cy - 2.6, cx + 3.2, cy + 2.6, rgb, alpha, 1.4);
    } else {
        c.draw_arc(cx + 1.2, cy, 4.2, 42.0, 96.0, rgb, alpha * 0.85, 1.3);
    }
}

fn draw_icon_sun(c: &PremulWidgetCanvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.stroke_circle(cx, cy, 3.0, rgb, alpha, 1.4);
    for i in 0..8 {
        let a = (i as f32 * 45.0) * PI / 180.0;
        c.line(
            cx + a.cos() * 4.8,
            cy + a.sin() * 4.8,
            cx + a.cos() * 6.5,
            cy + a.sin() * 6.5,
            rgb,
            alpha * 0.9,
            1.2,
        );
    }
}

fn draw_icon_triangle_dir(c: &PremulWidgetCanvas, cx: f32, cy: f32, up: bool, rgb: u32, alpha: f32) {
    if up {
        c.fill_polygon(
            &[
                Vector2 { X: cx, Y: cy - 3.2 },
                Vector2 { X: cx + 3.6, Y: cy + 2.6 },
                Vector2 { X: cx - 3.6, Y: cy + 2.6 },
            ],
            rgb,
            alpha,
        );
    } else {
        c.fill_polygon(
            &[
                Vector2 { X: cx - 3.6, Y: cy - 2.6 },
                Vector2 { X: cx + 3.6, Y: cy - 2.6 },
                Vector2 { X: cx, Y: cy + 3.2 },
            ],
            rgb,
            alpha,
        );
    }
}

fn draw_crescent_moon(c: &PremulWidgetCanvas, cx: f32, cy: f32, r: f32, rgb: u32, alpha: f32) {
    let mut pts = Vec::with_capacity(20);
    // Outer arc: clockwise from -65 deg to +155 deg
    for i in 0..=10 {
        let a = (-65.0 + 220.0 * (i as f32 / 10.0)) * PI / 180.0;
        pts.push(Vector2 {
            X: cx + a.cos() * r,
            Y: cy + a.sin() * r,
        });
    }
    // Inner cutout curve returning back cleanly
    for i in (0..=10).rev() {
        let t = i as f32 / 10.0;
        let a = (-65.0 + 220.0 * t) * PI / 180.0;
        let pull = 0.55 + 0.35 * (t - 0.5).abs() * 2.0;
        pts.push(Vector2 {
            X: cx + a.cos() * (r * pull) + r * 0.28 * (1.0 - (t - 0.5).abs() * 1.4),
            Y: cy + a.sin() * (r * pull) - r * 0.14 * (1.0 - (t - 0.5).abs() * 1.4),
        });
    }
    c.fill_polygon(&pts, rgb, alpha);
}

// ---------- Clocks (#1-#5, #7-#8, #49) ----------

fn render_mond_clock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 16.0, data);
    let spaced_day: String = day_upper(data.dow)
        .chars()
        .map(|ch| ch.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    c.draw_text(
        &spaced_day,
        8.0,
        12.0,
        w - 16.0,
        38.0,
        FontFamilyKind::Serif,
        29.0,
        3,
        AlignKind::Center,
        pal.ink,
        0.96,
        pal.halo,
    );
    let date_s = format!("{} {}, {}.", data.day, month_upper(data.month), data.year);
    c.draw_text(
        &date_s,
        8.0,
        54.0,
        w - 16.0,
        19.0,
        FontFamilyKind::Ui,
        11.8,
        2,
        AlignKind::Center,
        pal.ink,
        0.95,
        pal.halo,
    );
    let (_, _, hm, ap) = format_hm(data.hour24, data.minute, &inst.param);
    let time_line = if ap.is_empty() {
        hm
    } else {
        format!("{hm} {ap}")
    };
    let mid_x = w * 0.5;
    let time_y = 88.0;
    c.line(mid_x - 74.0, time_y, mid_x - 44.0, time_y, pal.sub_ink, 0.36, 1.0);
    c.line(mid_x + 44.0, time_y, mid_x + 74.0, time_y, pal.sub_ink, 0.36, 1.0);
    c.draw_text(
        &time_line,
        8.0,
        76.0,
        w - 16.0,
        24.0,
        FontFamilyKind::Mono,
        14.0,
        2,
        AlignKind::Center,
        signal_col(pal),
        0.96,
        pal.halo,
    );
}

fn anurati_glyph_width(ch: char) -> f32 {
    match ch {
        'I' => 0.24,
        'M' | 'W' => 1.00,
        ' ' => 0.50,
        _ => 0.80,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_anurati_glyph(
    c: &PremulWidgetCanvas,
    ch: char,
    x: f32,
    y: f32,
    gw: f32,
    gh: f32,
    rgb: u32,
    alpha: f32,
    sw: f32,
) {
    let px = |u: f32| x + u * gw;
    let py = |v: f32| y + v * gh;
    let seg = |x1: f32, y1: f32, x2: f32, y2: f32| {
        c.line(px(x1), py(y1), px(x2), py(y2), rgb, alpha, sw);
    };
    let polyline = |pts: &[(f32, f32)]| {
        for pair in pts.windows(2) {
            seg(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        }
    };
    match ch {
        // Signature barless Anurati chevron A
        'A' => polyline(&[(0.02, 1.0), (0.50, 0.02), (0.98, 1.0)]),
        // Open geometric D
        'D' => {
            seg(0.08, 0.18, 0.08, 0.82);
            let (Some(f), Some(t), Some(b)) = (&c.factory, &c.target, &c.brush) else {
                return;
            };
            if let Ok(geo) = unsafe { f.CreatePathGeometry() } {
                if let Ok(sink) = unsafe { geo.Open() } {
                    unsafe {
                        sink.BeginFigure(
                            Vector2 { X: px(0.08), Y: py(0.04) },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddLine(Vector2 { X: px(0.42), Y: py(0.04) });
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: Vector2 { X: px(0.42), Y: py(0.96) },
                            size: D2D_SIZE_F {
                                width: gw * 0.50,
                                height: gh * 0.46,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(Vector2 { X: px(0.08), Y: py(0.96) });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            b.SetColor(&PremulWidgetCanvas::rgba(rgb, alpha));
                            t.DrawGeometry(&geo, b, sw, c.round_stroke.as_ref());
                        }
                    }
                }
            }
        }
        // Signature stemless 3-bar Anurati E
        'E' => {
            seg(0.06, 0.04, 0.94, 0.04);
            seg(0.06, 0.50, 0.80, 0.50);
            seg(0.06, 0.96, 0.94, 0.96);
        }
        // Signature open F
        'F' => {
            seg(0.06, 0.04, 0.94, 0.04);
            seg(0.06, 0.50, 0.80, 0.50);
            seg(0.06, 0.64, 0.06, 0.98);
        }
        // Geometric H with detached crossbar
        'H' => {
            seg(0.08, 0.02, 0.08, 0.98);
            seg(0.92, 0.02, 0.92, 0.98);
            seg(0.28, 0.50, 0.72, 0.50);
        }
        'I' => seg(0.50, 0.02, 0.50, 0.98),
        'M' => polyline(&[(0.02, 0.98), (0.02, 0.02), (0.50, 0.66), (0.98, 0.02), (0.98, 0.98)]),
        'N' => polyline(&[(0.06, 0.98), (0.06, 0.02), (0.94, 0.98), (0.94, 0.02)]),
        'O' => {
            let (Some(t), Some(b)) = (&c.target, &c.brush) else {
                return;
            };
            unsafe {
                b.SetColor(&PremulWidgetCanvas::rgba(rgb, alpha));
                t.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: px(0.50), Y: py(0.50) },
                        radiusX: gw * 0.46,
                        radiusY: gh * 0.46,
                    },
                    b,
                    sw,
                    c.round_stroke.as_ref(),
                );
            }
        }
        // Open geometric R
        'R' => {
            seg(0.08, 0.04, 0.08, 0.98);
            let (Some(f), Some(t), Some(b)) = (&c.factory, &c.target, &c.brush) else {
                return;
            };
            if let Ok(geo) = unsafe { f.CreatePathGeometry() } {
                if let Ok(sink) = unsafe { geo.Open() } {
                    unsafe {
                        sink.BeginFigure(
                            Vector2 { X: px(0.24), Y: py(0.04) },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddLine(Vector2 { X: px(0.58), Y: py(0.04) });
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: Vector2 { X: px(0.58), Y: py(0.52) },
                            size: D2D_SIZE_F {
                                width: gw * 0.30,
                                height: gh * 0.24,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(Vector2 { X: px(0.24), Y: py(0.52) });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            b.SetColor(&PremulWidgetCanvas::rgba(rgb, alpha));
                            t.DrawGeometry(&geo, b, sw, c.round_stroke.as_ref());
                        }
                    }
                }
            }
            seg(0.50, 0.52, 0.92, 0.98);
        }
        // Clean geometric S using cubic curve
        'S' => {
            let (Some(f), Some(t), Some(b)) = (&c.factory, &c.target, &c.brush) else {
                return;
            };
            if let Ok(geo) = unsafe { f.CreatePathGeometry() } {
                if let Ok(sink) = unsafe { geo.Open() } {
                    unsafe {
                        sink.BeginFigure(
                            Vector2 { X: px(0.88), Y: py(0.16) },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2 { X: px(0.76), Y: py(-0.04) },
                            point2: Vector2 { X: px(0.16), Y: py(-0.02) },
                            point3: Vector2 { X: px(0.16), Y: py(0.26) },
                        });
                        sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2 { X: px(0.16), Y: py(0.52) },
                            point2: Vector2 { X: px(0.88), Y: py(0.46) },
                            point3: Vector2 { X: px(0.88), Y: py(0.74) },
                        });
                        sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                            point1: Vector2 { X: px(0.88), Y: py(1.02) },
                            point2: Vector2 { X: px(0.24), Y: py(1.04) },
                            point3: Vector2 { X: px(0.12), Y: py(0.82) },
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            b.SetColor(&PremulWidgetCanvas::rgba(rgb, alpha));
                            t.DrawGeometry(&geo, b, sw, c.round_stroke.as_ref());
                        }
                    }
                }
            }
        }
        // Signature detached-stem Anurati T
        'T' => {
            seg(0.02, 0.04, 0.98, 0.04);
            seg(0.50, 0.22, 0.50, 0.98);
        }
        'U' => {
            let (Some(f), Some(t), Some(b)) = (&c.factory, &c.target, &c.brush) else {
                return;
            };
            if let Ok(geo) = unsafe { f.CreatePathGeometry() } {
                if let Ok(sink) = unsafe { geo.Open() } {
                    unsafe {
                        sink.BeginFigure(
                            Vector2 { X: px(0.08), Y: py(0.02) },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddLine(Vector2 { X: px(0.08), Y: py(0.56) });
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: Vector2 { X: px(0.92), Y: py(0.56) },
                            size: D2D_SIZE_F {
                                width: gw * 0.42,
                                height: gh * 0.40,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddLine(Vector2 { X: px(0.92), Y: py(0.02) });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            b.SetColor(&PremulWidgetCanvas::rgba(rgb, alpha));
                            t.DrawGeometry(&geo, b, sw, c.round_stroke.as_ref());
                        }
                    }
                }
            }
        }
        'W' => polyline(&[(0.0, 0.02), (0.24, 0.98), (0.50, 0.36), (0.76, 0.98), (1.0, 0.02)]),
        'Y' => {
            seg(0.06, 0.02, 0.50, 0.52);
            seg(0.94, 0.02, 0.50, 0.52);
            seg(0.50, 0.52, 0.50, 0.98);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_anurati_word(
    c: &PremulWidgetCanvas,
    word: &str,
    center_x: f32,
    top_y: f32,
    max_w: f32,
    gh: f32,
    rgb: u32,
    alpha: f32,
    halo: bool,
) {
    let chars: Vec<char> = word.chars().map(|ch| ch.to_ascii_uppercase()).collect();
    if chars.is_empty() {
        return;
    }
    let track_ratio = 0.42f32;
    let total_units: f32 = chars.iter().map(|&ch| anurati_glyph_width(ch)).sum::<f32>()
        + track_ratio * chars.len().saturating_sub(1) as f32;
    let eff_gh = gh.min(max_w / total_units.max(1.0));
    let total_w = total_units * eff_gh;
    let start_x = center_x - total_w * 0.5;
    let sw = (eff_gh * 0.145).clamp(3.6, 6.2);

    if halo {
        let lum = ((rgb >> 16) & 0xFF) * 3 + ((rgb >> 8) & 0xFF) * 6 + (rgb & 0xFF);
        let halo_rgb = if lum > 1280 { 0x05070C } else { 0xFFFFFF };
        let mut cx = start_x;
        for &ch in &chars {
            let gw = anurati_glyph_width(ch) * eff_gh;
            draw_anurati_glyph(c, ch, cx, top_y + 1.4, gw, eff_gh, halo_rgb, alpha * 0.34, sw + 1.8);
            cx += gw + track_ratio * eff_gh;
        }
    }
    let mut cx = start_x;
    for &ch in &chars {
        let gw = anurati_glyph_width(ch) * eff_gh;
        draw_anurati_glyph(c, ch, cx, top_y, gw, eff_gh, rgb, alpha, sw);
        cx += gw + track_ratio * eff_gh;
    }
}

fn render_custom_web_preview(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    c.fill_rr(1.0, 1.0, w - 2.0, h - 2.0, 18.0, 0x101012, 0.72);
    c.stroke_rr(1.0, 1.0, w - 2.0, h - 2.0, 18.0, pal.ink, 0.24, 1.0);
    c.draw_text(
        "</>",
        0.0,
        h * 0.18,
        w,
        46.0,
        FontFamilyKind::Mono,
        32.0,
        2,
        AlignKind::Center,
        pal.ink,
        0.96,
        pal.halo,
    );
    c.draw_text(
        "CUSTOM HTML WIDGET",
        12.0,
        h * 0.56,
        w - 24.0,
        24.0,
        FontFamilyKind::Ui,
        13.5,
        2,
        AlignKind::Center,
        pal.ink,
        0.94,
        pal.halo,
    );
    c.draw_text(
        "HTML · CSS · JS · Live Bridge",
        12.0,
        h * 0.72,
        w - 24.0,
        20.0,
        FontFamilyKind::Ui,
        10.5,
        1,
        AlignKind::Center,
        pal.ink,
        0.62,
        pal.halo,
    );
}

fn render_mond_rainmeter_clock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 16.0, data);
    let word = day_upper(data.dow);
    draw_anurati_word(
        c,
        word,
        w * 0.5,
        12.0,
        (w - 28.0).max(120.0),
        46.0,
        pal.ink,
        0.98,
        pal.halo,
    );
    let date_s = format!("{}  {},  {}.", data.day, month_upper(data.month), data.year);
    c.draw_text(
        &date_s,
        10.0,
        68.0,
        w - 20.0,
        22.0,
        FontFamilyKind::Ui,
        12.8,
        2,
        AlignKind::Center,
        pal.ink,
        0.95,
        pal.halo,
    );
    let (_, _, hm, ap) = format_hm(data.hour24, data.minute, &inst.param);
    let time_line = if ap.is_empty() {
        format!("-  {hm}  -")
    } else {
        format!("-  {hm} {ap}  -")
    };
    c.draw_text(
        &time_line,
        10.0,
        96.0,
        w - 20.0,
        24.0,
        FontFamilyKind::Ui,
        13.8,
        2,
        AlignKind::Center,
        signal_col(pal),
        0.98,
        pal.halo,
    );
}

fn render_valli_clock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 16.0, data);
    let (hh, mm, _, ap) = format_hm(data.hour24, data.minute, &inst.param);
    c.draw_text(
        &hh,
        12.0,
        14.0,
        86.0,
        76.0,
        FontFamilyKind::Ui,
        54.0,
        3,
        AlignKind::Right,
        pal.ink,
        0.98,
        pal.halo,
    );
    let div_col = signal_col(pal);
    c.fill_rr_linear(
        112.0,
        22.0,
        2.2,
        h - 44.0,
        1.1,
        Vector2 { X: 113.0, Y: 22.0 },
        Vector2 { X: 113.0, Y: h - 22.0 },
        (div_col, 0.92),
        (div_col, 0.28),
    );
    c.draw_text(
        &mm,
        128.0,
        14.0,
        w - 138.0,
        54.0,
        FontFamilyKind::Ui,
        42.0,
        0,
        AlignKind::Left,
        pal.ink,
        0.94,
        pal.halo,
    );
    let sub = if ap.is_empty() {
        format!("{} · {} {}", day_short(data.dow), month_short(data.month), data.day)
    } else {
        format!("{} · {} {} {ap}", day_short(data.dow), month_short(data.month), data.day)
    };
    c.draw_text(
        &sub,
        129.0,
        66.0,
        w - 138.0,
        20.0,
        FontFamilyKind::Mono,
        9.5,
        2,
        AlignKind::Left,
        pal.sub_ink,
        0.78,
        pal.halo,
    );
}

fn render_glass_pill_clock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, h * 0.5, data);
    let scol = signal_col(pal);
    c.fill_circle(27.0, h * 0.5, 6.5, scol, 0.16);
    c.stroke_circle(27.0, h * 0.5, 6.5, scol, 0.45, 1.0);
    c.fill_circle(27.0, h * 0.5, 3.0, scol, 0.96);

    let (_, _, hm, ap) = format_hm(data.hour24, data.minute, &inst.param);
    c.draw_text(
        &hm,
        42.0,
        10.0,
        96.0,
        h - 20.0,
        FontFamilyKind::Ui,
        26.5,
        3,
        AlignKind::Center,
        pal.ink,
        0.98,
        pal.halo,
    );
    c.line(146.0, 17.0, 146.0, h - 17.0, pal.ink, 0.12, 1.0);
    let top = format!("{} · {} {ap}", day_short(data.dow), data.day);
    c.draw_text(
        top.trim(),
        158.0,
        13.0,
        w - 174.0,
        18.0,
        FontFamilyKind::Mono,
        10.5,
        2,
        AlignKind::Left,
        pal.ink,
        0.94,
        pal.halo,
    );
    if data.power.has_battery {
        let mut bx = 158.0;
        if data.power.charging {
            draw_icon_bolt(c, 162.0, 42.0, 0.68, scol, 0.92);
            bx = 171.0;
        }
        c.draw_text(
            &format!("BAT {}%", data.power.battery_pct),
            bx,
            34.0,
            w - bx - 14.0,
            16.0,
            FontFamilyKind::Mono,
            9.5,
            1,
            AlignKind::Left,
            pal.sub_ink,
            0.78,
            pal.halo,
        );
    } else {
        c.draw_text(
            &format!("CPU {:.0}%", data.sample.cpu_pct),
            158.0,
            34.0,
            w - 174.0,
            16.0,
            FontFamilyKind::Mono,
            9.5,
            1,
            AlignKind::Left,
            pal.sub_ink,
            0.78,
            pal.halo,
        );
    }
}

fn render_flip_clock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let (hh, mm, _, ap) = format_hm(data.hour24, data.minute, &inst.param);
    let tile_w = 88.0;
    let tile_h = 84.0;
    let gap = 14.0;
    let start_x = (w - (tile_w * 2.0 + gap)) * 0.5;
    let ty = (h - tile_h) * 0.5;
    let half_h = tile_h * 0.5;
    for (idx, txt) in [hh, mm].into_iter().enumerate() {
        let tx = start_x + (idx as f32) * (tile_w + gap);
        // Upper flap gradient + lower flap gradient (Braun/Solari mechanical sheen)
        c.fill_rr_linear(
            tx,
            ty,
            tile_w,
            tile_h,
            12.0,
            Vector2 { X: tx, Y: ty },
            Vector2 { X: tx, Y: ty + half_h },
            (0x1B1B20, 0.98),
            (0x131317, 0.98),
        );
        c.fill_rr_linear(
            tx,
            ty + half_h,
            tile_w,
            half_h,
            12.0,
            Vector2 { X: tx, Y: ty + half_h },
            Vector2 { X: tx, Y: ty + tile_h },
            (0x0F0F13, 0.98),
            (0x151519, 0.98),
        );
        c.stroke_rr_sunlit(
            tx,
            ty,
            tile_w,
            tile_h,
            12.0,
            1.0,
            (0xFFFFFF, 0.18),
            (0xFFFFFF, 0.08),
            (0xFFFFFF, 0.03),
        );
        let fold = if idx == 1 {
            0.35 + 0.65 * data.flip_anim_t.clamp(0.0, 1.0)
        } else {
            1.0
        };
        c.draw_text(
            &txt,
            tx,
            ty + (1.0 - fold) * 4.0,
            tile_w,
            tile_h,
            FontFamilyKind::Ui,
            46.0,
            3,
            AlignKind::Center,
            0xF5F5F7,
            0.98,
            false,
        );
        // Split-flap middle hinge + metal end pins
        c.line(tx + 2.0, ty + half_h, tx + tile_w - 2.0, ty + half_h, 0x050507, 0.92, 2.2);
        c.line(tx + 3.0, ty + half_h + 1.4, tx + tile_w - 3.0, ty + half_h + 1.4, 0xFFFFFF, 0.06, 0.8);
        c.fill_rr(tx + 1.5, ty + half_h - 4.0, 2.5, 8.0, 1.0, 0x52525B, 0.85);
        c.fill_rr(tx + tile_w - 4.0, ty + half_h - 4.0, 2.5, 8.0, 1.0, 0x52525B, 0.85);
    }
    if !ap.is_empty() {
        c.draw_text(
            ap,
            start_x + 8.0,
            ty + tile_h - 19.0,
            28.0,
            14.0,
            FontFamilyKind::Mono,
            8.5,
            2,
            AlignKind::Left,
            signal_col(pal),
            0.88,
            false,
        );
    }
}

fn render_swiss_analog(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    let cx = w * 0.5;
    let cy = h * 0.5;
    let r = (w.min(h) * 0.5) - 6.0;
    let op = f32::from(inst.opacity_pct.min(100)) / 100.0;
    let face_alpha = if inst.effective_surface() == "clear" && inst.opacity_pct == 0 {
        0.72
    } else {
        (0.32 + op * 0.64).clamp(0.28, 0.96)
    };
    let light_face = data.light_theme && inst.effective_surface() != "nothing";
    let (face_rgb, hand_rgb) = if light_face {
        (0xF5F5F7, 0x0B0B0D)
    } else {
        (0x0D0D10, 0xF5F5F7)
    };
    c.fill_circle(cx, cy, r, face_rgb, face_alpha);
    c.stroke_circle(cx, cy, r - 2.5, hand_rgb, 0.08, 1.0);
    c.stroke_circle(cx, cy, r, hand_rgb, 0.28, 1.6);

    // 60 fine minute ticks + bold 12-hour batons (SBB Swiss Railway dial)
    c.draw_tick_ring(cx, cy, r - 6.5, r - 3.5, 60, 0.0, 360.0, hand_rgb, 0.24, 0.9);
    for i in 0..12 {
        let ang = (i as f32 * 30.0 - 90.0) * PI / 180.0;
        let inner = if i % 3 == 0 { r - 14.5 } else { r - 11.0 };
        let outer = r - 3.5;
        c.line(
            cx + ang.cos() * inner,
            cy + ang.sin() * inner,
            cx + ang.cos() * outer,
            cy + ang.sin() * outer,
            hand_rgb,
            if i % 3 == 0 { 0.92 } else { 0.68 },
            if i % 3 == 0 { 2.8 } else { 1.8 },
        );
    }

    if !inst.param.trim().is_empty() {
        c.draw_text(
            inst.param.trim(),
            cx - r * 0.5,
            cy + r * 0.24,
            r,
            16.0,
            FontFamilyKind::Mono,
            8.5,
            2,
            AlignKind::Center,
            pal.sub_ink,
            0.72,
            false,
        );
    }

    let sec = data.second as f32;
    let min = data.minute as f32 + sec / 60.0;
    let hr = (data.hour24 % 12) as f32 + min / 60.0;

    let hr_a = (hr * 30.0 - 90.0) * PI / 180.0;
    let min_a = (min * 6.0 - 90.0) * PI / 180.0;
    let sec_a = (sec * 6.0 - 90.0) * PI / 180.0;

    c.line(cx - hr_a.cos() * (r * 0.12), cy - hr_a.sin() * (r * 0.12), cx + hr_a.cos() * (r * 0.52), cy + hr_a.sin() * (r * 0.52), hand_rgb, 0.98, 4.4);
    c.line(cx - min_a.cos() * (r * 0.14), cy - min_a.sin() * (r * 0.14), cx + min_a.cos() * (r * 0.74), cy + min_a.sin() * (r * 0.74), hand_rgb, 0.98, 3.0);

    let sec_tip_x = cx + sec_a.cos() * (r * 0.78);
    let sec_tip_y = cy + sec_a.sin() * (r * 0.78);
    let sec_tail_x = cx - sec_a.cos() * (r * 0.18);
    let sec_tail_y = cy - sec_a.sin() * (r * 0.18);
    c.line(sec_tail_x, sec_tail_y, sec_tip_x, sec_tip_y, pal.accent, 0.98, 1.5);
    c.fill_circle(cx + sec_a.cos() * (r * 0.65), cy + sec_a.sin() * (r * 0.65), 4.0, pal.accent, 0.98);
    c.fill_circle(cx, cy, 3.6, hand_rgb, 1.0);
    c.fill_circle(cx, cy, 1.6, pal.accent, 1.0);
}

fn render_world_clock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 16.0, data);
    let cities = parse_world_cities(&inst.param);
    let cols = 1 + cities.len().min(2);
    let col_w = (w - 20.0) / (cols as f32);
    let utc_min = (data.utc_hour24 as i32) * 60 + (data.utc_minute as i32);

    // Local column with subtle live pip
    let scol = signal_col(pal);
    c.fill_circle(10.0 + col_w * 0.5 - 22.0, 20.0, 2.0, scol, 0.92);
    c.draw_text("LOCAL", 14.0, 13.0, col_w - 8.0, 14.0, FontFamilyKind::Mono, 8.5, 2, AlignKind::Center, pal.ink, 0.88, pal.halo);
    c.draw_text(
        &format!("{:02}:{:02}", data.hour24, data.minute),
        10.0,
        29.0,
        col_w - 8.0,
        32.0,
        FontFamilyKind::Mono,
        21.0,
        3,
        AlignKind::Center,
        pal.ink,
        0.98,
        pal.halo,
    );
    let mut local_off_min = (data.hour24 as i32 * 60 + data.minute as i32) - utc_min;
    if local_off_min > 720 {
        local_off_min -= 1440;
    } else if local_off_min < -720 {
        local_off_min += 1440;
    }
    let l_sign = if local_off_min >= 0 { "+" } else { "-" };
    let l_abs = local_off_min.abs();
    let l_off_str = if l_abs % 60 == 0 {
        format!("UTC{l_sign}{}", l_abs / 60)
    } else {
        format!("UTC{l_sign}{}:{:02}", l_abs / 60, l_abs % 60)
    };
    c.draw_text(&l_off_str, 10.0, 59.0, col_w - 8.0, 12.0, FontFamilyKind::Mono, 7.5, 1, AlignKind::Center, pal.sub_ink, 0.55, false);

    for (idx, (label, off_min)) in cities.iter().take(2).enumerate() {
        let cx = 10.0 + ((idx + 1) as f32) * col_w;
        c.line(cx, 16.0, cx, h - 16.0, pal.ink, 0.08, 1.0);
        let city_total = (utc_min + off_min).rem_euclid(1440);
        let ch = city_total / 60;
        let cm = city_total % 60;
        c.draw_text(label, cx + 4.0, 13.0, col_w - 8.0, 14.0, FontFamilyKind::Mono, 8.5, 2, AlignKind::Center, pal.sub_ink, 0.72, pal.halo);
        c.draw_text(
            &format!("{ch:02}:{cm:02}"),
            cx + 4.0,
            29.0,
            col_w - 8.0,
            32.0,
            FontFamilyKind::Mono,
            21.0,
            2,
            AlignKind::Center,
            pal.ink,
            0.94,
            pal.halo,
        );
        let sign = if *off_min >= 0 { "+" } else { "-" };
        let abs_m = off_min.abs();
        let off_str = if abs_m % 60 == 0 {
            format!("UTC{sign}{}", abs_m / 60)
        } else {
            format!("UTC{sign}{}:{:02}", abs_m / 60, abs_m % 60)
        };
        c.draw_text(&off_str, cx + 4.0, 59.0, col_w - 8.0, 12.0, FontFamilyKind::Mono, 7.5, 1, AlignKind::Center, pal.sub_ink, 0.50, false);
    }
}

fn render_word_clock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 16.0, data);
    let st = word_clock_state(data.hour24, data.minute);
    let pad_x = 18.0;
    let pad_y = 18.0;
    let cell_w = (w - pad_x * 2.0) / 11.0;
    let cell_h = (h - pad_y * 2.0) / 10.0;

    for (r_idx, row_str) in WORD_CLOCK_ROWS.iter().enumerate() {
        for (c_idx, ch) in row_str.chars().enumerate() {
            let active = st.active[r_idx][c_idx];
            let mut tmp = [0u8; 4];
            let s = ch.encode_utf8(&mut tmp);
            let rgb = if active { pal.ink } else { pal.sub_ink };
            let alpha = if active { 0.98 } else { 0.20 };
            c.draw_text(
                s,
                pad_x + (c_idx as f32) * cell_w,
                pad_y + (r_idx as f32) * cell_h,
                cell_w,
                cell_h,
                FontFamilyKind::Mono,
                12.5,
                if active { 3 } else { 1 },
                AlignKind::Center,
                rgb,
                alpha,
                pal.halo && active,
            );
        }
    }
    let scol = signal_col(pal);
    let corners = [(10.0, 10.0), (w - 10.0, 10.0), (w - 10.0, h - 10.0), (10.0, h - 10.0)];
    for (i, &(px, py)) in corners.iter().enumerate() {
        let lit = (i as u8) < st.minute_pips;
        c.fill_circle(
            px,
            py,
            2.2,
            if lit { scol } else { pal.sub_ink },
            if lit { 0.96 } else { 0.20 },
        );
    }
}

fn render_kanji_banner(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let kanji = kanji_weekday(data.dow);
    let chars: Vec<char> = kanji.chars().collect();
    let total_h = (chars.len() as f32) * 28.0;
    let start_y = (h - total_h) * 0.5;
    for (i, ch) in chars.iter().enumerate() {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        c.draw_text(
            s,
            14.0,
            start_y + (i as f32) * 28.0,
            34.0,
            28.0,
            FontFamilyKind::Kanji,
            20.0,
            3,
            AlignKind::Center,
            pal.ink,
            0.96,
            pal.halo,
        );
    }
    c.fill_rr_linear(
        57.5,
        20.0,
        2.0,
        h - 40.0,
        1.0,
        Vector2 { X: 58.5, Y: 20.0 },
        Vector2 { X: 58.5, Y: h - 20.0 },
        (pal.accent, 0.92),
        (pal.accent, 0.35),
    );
    c.draw_text(
        &format!("{:02}:{:02}", data.hour24, data.minute),
        70.0,
        34.0,
        w - 82.0,
        36.0,
        FontFamilyKind::Mono,
        28.0,
        3,
        AlignKind::Left,
        pal.ink,
        0.98,
        pal.halo,
    );
    let city = if inst.param.trim().is_empty() { "TOKYO" } else { inst.param.trim() };
    c.draw_text(
        &format!("{} / {:02}.{:02}", city.to_ascii_uppercase(), data.month, data.day),
        70.0,
        78.0,
        w - 82.0,
        18.0,
        FontFamilyKind::Mono,
        9.5,
        2,
        AlignKind::Left,
        pal.sub_ink,
        0.74,
        pal.halo,
    );
}

// ---------- Nothing OS Suite (#9-#14) ----------

fn render_nothing_clock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let (_, _, hm, ap) = format_hm(data.hour24, data.minute, &inst.param);
    c.draw_dot_text(&hm, 0.0, 20.0, 5.4, 2.1, pal.ink, 0.96, Some(w));
    let sub = if ap.is_empty() {
        format!("{} {} {}", day_short(data.dow), month_short(data.month), data.day)
    } else {
        format!("{} {} {} {ap}", day_short(data.dow), month_short(data.month), data.day)
    };
    c.draw_dot_text(&sub, 0.0, 72.0, 2.0, 0.85, pal.accent, 0.94, Some(w));
}

fn draw_dot_weather_glyph(c: &PremulWidgetCanvas, cx: f32, cy: f32, kind: WeatherGlyphKind, accent: u32, ink: u32) {
    let pts: &[&str] = match kind {
        WeatherGlyphKind::Sun => &[
            "..1.1..",
            ".11111.",
            "1111111",
            ".11111.",
            "..1.1..",
        ],
        WeatherGlyphKind::Cloud | WeatherGlyphKind::PartlyCloudy => &[
            "..111..",
            ".11111.",
            "1111111",
            "1111111",
            ".......",
        ],
        WeatherGlyphKind::Rain | WeatherGlyphKind::Storm => &[
            "..111..",
            "1111111",
            "1111111",
            ".1.1.1.",
            "1.1.1..",
        ],
        WeatherGlyphKind::Snow => &[
            "1..1..1",
            ".1.1.1.",
            "1111111",
            ".1.1.1.",
            "1..1..1",
        ],
        WeatherGlyphKind::Fog => &[
            "111111.",
            ".111111",
            "111111.",
            ".111111",
            ".......",
        ],
    };
    let pitch = 5.4;
    let ox = cx - 3.5 * pitch;
    let oy = cy - 2.5 * pitch;
    let color = if matches!(kind, WeatherGlyphKind::Sun | WeatherGlyphKind::Storm) {
        accent
    } else {
        ink
    };
    for (r, row) in pts.iter().enumerate() {
        for (col, b) in row.bytes().enumerate() {
            if b == b'1' {
                c.fill_circle(
                    ox + (col as f32 + 0.5) * pitch,
                    oy + (r as f32 + 0.5) * pitch,
                    2.1,
                    color,
                    0.96,
                );
            }
        }
    }
}

fn render_nothing_weather(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let wdata = data.weather;
    let glyph = wdata.map(|d| d.glyph).unwrap_or(WeatherGlyphKind::Sun);
    draw_dot_weather_glyph(c, 42.0, h * 0.5, glyph, pal.accent, pal.ink);
    if let Some(wd) = wdata {
        let temp_txt = format!("{}°", wd.temp_c.round() as i32);
        c.draw_dot_text(&temp_txt, 82.0, 20.0, 4.2, 1.65, pal.ink, 0.96, None);
        let sub = format!("{} · UV {:.0}", wd.condition, wd.uv_index);
        c.draw_text(
            &sub,
            82.0,
            56.0,
            w - 94.0,
            16.0,
            FontFamilyKind::Mono,
            10.5,
            2,
            AlignKind::Left,
            pal.sub_ink,
            0.84,
            false,
        );
        c.draw_text(
            &wd.city.to_ascii_uppercase(),
            82.0,
            72.0,
            w - 94.0,
            14.0,
            FontFamilyKind::Mono,
            9.5,
            1,
            AlignKind::Left,
            pal.accent,
            0.90,
            false,
        );
    } else {
        c.draw_dot_text("--°", 82.0, 22.0, 4.2, 1.65, pal.ink, 0.85, None);
        c.draw_text(
            "FETCHING WEATHER...",
            82.0,
            60.0,
            w - 94.0,
            16.0,
            FontFamilyKind::Mono,
            9.5,
            1,
            AlignKind::Left,
            pal.sub_ink,
            0.75,
            false,
        );
    }
    hits.push(HitZone::new(0.0, 0.0, w, h, WidgetAction::WeatherRefresh));
}

fn render_nothing_uptime(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let goal_mins = inst.param.trim().parse::<u32>().unwrap_or(25).clamp(5, 180);
    let goal_secs = goal_mins * 60;
    let frac = (data.focus_elapsed_sec as f32 / goal_secs as f32).clamp(0.0, 1.0);
    let cx = 46.0;
    let cy = h * 0.5;
    let r = 28.0;
    c.draw_tick_ring(cx, cy, r - 6.0, r - 4.0, 16, 0.0, 360.0, pal.ink, 0.14, 1.0);
    c.stroke_circle(cx, cy, r, pal.ink, 0.14, 4.0);
    c.draw_arc(cx, cy, r, 0.0, (frac * 360.0).max(2.0), pal.accent, 0.96, 4.0);
    let pct_txt = format!("{:.0}%", frac * 100.0);
    c.draw_text(&pct_txt, cx - 22.0, cy - 10.0, 44.0, 20.0, FontFamilyKind::Mono, 11.5, 3, AlignKind::Center, pal.ink, 0.96, false);

    let rem = goal_secs.saturating_sub(data.focus_elapsed_sec);
    let status = if data.focus_running {
        format!("FOCUS {:02}:{:02}", rem / 60, rem % 60)
    } else if data.focus_elapsed_sec > 0 {
        format!("PAUSED {:02}:{:02}", rem / 60, rem % 60)
    } else {
        "FOCUS READY".into()
    };
    c.draw_text(&status, 88.0, 20.0, w - 98.0, 16.0, FontFamilyKind::Mono, 9.5, 2, AlignKind::Left, pal.accent, 0.96, false);
    c.draw_text(
        &format!("UP {}", format_uptime(data.uptime_secs)),
        88.0,
        40.0,
        w - 98.0,
        24.0,
        FontFamilyKind::Mono,
        15.0,
        3,
        AlignKind::Left,
        pal.ink,
        0.96,
        false,
    );
    let micro = if data.focus_elapsed_sec > 0 {
        format!("GOAL {goal_mins}M · RESET ▸")
    } else {
        format!("GOAL {goal_mins}M · TAP DIAL")
    };
    c.draw_text(
        &micro,
        88.0,
        68.0,
        w - 98.0,
        14.0,
        FontFamilyKind::Mono,
        8.0,
        1,
        AlignKind::Left,
        pal.sub_ink,
        0.60,
        false,
    );
    hits.push(HitZone::new(0.0, 0.0, w * 0.55, h, WidgetAction::FocusToggle));
    hits.push(HitZone::new(w * 0.55, 0.0, w * 0.45, h, WidgetAction::FocusReset));
}

fn render_nothing_twin_dials(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let r = (h * 0.43).min(48.0);
    let cy = h * 0.5;
    let cx1 = w * 0.27;
    let cx2 = w * 0.73;

    // Left dial: live analog watch with 12-hour micro ticks
    c.fill_circle(cx1, cy, r, 0x0C0C0E, 0.95);
    c.stroke_circle(cx1, cy, r, 0xFFFFFF, 0.18, 1.4);
    c.draw_tick_ring(cx1, cy, r - 6.0, r - 2.5, 12, 0.0, 360.0, 0xFFFFFF, 0.36, 1.1);
    let sec = data.second as f32;
    let min = data.minute as f32 + sec / 60.0;
    let hr = (data.hour24 % 12) as f32 + min / 60.0;
    let hr_a = (hr * 30.0 - 90.0) * PI / 180.0;
    let min_a = (min * 6.0 - 90.0) * PI / 180.0;
    let sec_a = (sec * 6.0 - 90.0) * PI / 180.0;
    c.line(cx1, cy, cx1 + hr_a.cos() * (r * 0.48), cy + hr_a.sin() * (r * 0.48), 0xFFFFFF, 0.96, 2.8);
    c.line(cx1, cy, cx1 + min_a.cos() * (r * 0.70), cy + min_a.sin() * (r * 0.70), 0xFFFFFF, 0.92, 1.9);
    c.line(cx1, cy, cx1 + sec_a.cos() * (r * 0.78), cy + sec_a.sin() * (r * 0.78), pal.accent, 0.98, 1.3);
    c.fill_circle(cx1, cy, 2.5, 0xFFFFFF, 1.0);

    // Right dial: live CPU / GPU / RAM precision gauge with 20-tick arc bezel
    let (label, pct) = match inst.param.trim().to_ascii_lowercase().as_str() {
        "gpu" => ("GPU", data.sample.gpu_pct),
        "ram" => ("RAM", data.sample.ram_pct),
        _ => ("CPU", data.sample.cpu_pct),
    };
    c.fill_circle(cx2, cy, r, 0x0C0C0E, 0.95);
    c.stroke_circle(cx2, cy, r, 0xFFFFFF, 0.18, 1.4);
    c.draw_tick_ring(cx2, cy, r - 6.0, r - 3.5, 20, 225.0, 270.0, 0xFFFFFF, 0.16, 1.0);
    c.draw_arc(cx2, cy, r - 11.5, 225.0, 270.0, 0xFFFFFF, 0.12, 3.8);
    c.draw_arc(cx2, cy, r - 11.5, 225.0, (pct.clamp(0.0, 100.0) / 100.0 * 270.0).max(2.0), pal.accent, 0.96, 3.8);
    c.draw_text(label, cx2 - 22.0, cy - 12.0, 44.0, 14.0, FontFamilyKind::Mono, 8.5, 2, AlignKind::Center, 0xA1A1AA, 0.80, false);
    c.draw_text(&format!("{pct:.0}%"), cx2 - 26.0, cy + 1.0, 52.0, 18.0, FontFamilyKind::Mono, 12.5, 3, AlignKind::Center, 0xF5F5F7, 0.98, false);
}

fn render_nothing_ticker(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    if let Some(q1) = data.tickers.first() {
        c.draw_text(&format!("{} / USD", q1.symbol), 16.0, 13.0, 110.0, 14.0, FontFamilyKind::Mono, 9.0, 2, AlignKind::Left, pal.sub_ink, 0.72, false);
        let ptxt = if q1.ok { format_price(q1.price) } else { "SYNCING".into() };
        c.draw_dot_text(&ptxt, 16.0, 32.0, 2.7, 1.1, pal.ink, 0.98, None);
        if q1.ok {
            let up = q1.change_pct >= 0.0;
            let chg_color = if up { 0x6EE7B7 } else { 0xD71921 };
            let sign_s = format!("{:+.2}%", q1.change_pct);
            draw_icon_triangle_dir(c, w - 80.0, 20.0, up, chg_color, 0.96);
            c.draw_text(
                &sign_s,
                w - 72.0,
                12.0,
                56.0,
                16.0,
                FontFamilyKind::Mono,
                10.5,
                3,
                AlignKind::Right,
                chg_color,
                0.96,
                false,
            );
        }
        if let Some(q2) = data.tickers.get(1) {
            c.line(16.0, 62.0, w - 16.0, 62.0, pal.ink, 0.07, 1.0);
            let chg = if q2.ok {
                format!(
                    "{}  {}  {:+.2}%",
                    q2.symbol,
                    format_price(q2.price),
                    q2.change_pct
                )
            } else {
                format!("{} · syncing", q2.symbol)
            };
            c.draw_text(
                &chg,
                16.0,
                68.0,
                w - 32.0,
                16.0,
                FontFamilyKind::Mono,
                9.5,
                1,
                AlignKind::Left,
                pal.sub_ink,
                0.76,
                false,
            );
        }
    } else {
        c.draw_text("TICKER SYNCING...", 16.0, 36.0, w - 32.0, 22.0, FontFamilyKind::Mono, 10.5, 2, AlignKind::Center, pal.ink, 0.85, false);
    }
    hits.push(HitZone::new(0.0, 0.0, w, h, WidgetAction::TickerRefresh));
}

fn format_price(v: f64) -> String {
    if v >= 1000.0 {
        format!("${v:.0}")
    } else if v >= 10.0 {
        format!("${v:.2}")
    } else {
        format!("${v:.4}")
    }
}

fn render_nothing_toggles(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, h * 0.5, data);
    let items = [
        (WidgetAction::ToggleMute, data.audio.muted, "MUTE"),
        (WidgetAction::ToggleMic, data.audio.mic_muted, "MIC"),
        (WidgetAction::TakeScreenshot, false, "SNAP"),
        (WidgetAction::SleepDisplay, false, "SLEEP"),
        (WidgetAction::ToggleDesktopIcons, !data.audio.desktop_icons_visible, "DESK"),
    ];
    let btn_sz = 42.0;
    let gap = (w - 24.0 - btn_sz * 5.0) / 4.0;
    let y0 = (h - btn_sz) * 0.5;
    for (idx, (action, active, lbl)) in items.into_iter().enumerate() {
        let bx = 12.0 + (idx as f32) * (btn_sz + gap);
        let hovered = pt_in_rect(data.hover_pt, bx, y0, btn_sz, btn_sz);
        let cx = bx + btn_sz * 0.5;
        let cy = y0 + btn_sz * 0.5;
        let bg = if active { pal.accent } else { pal.well_rgb };
        let bg_a = if active { 0.92 } else if hovered { 0.16 } else { 0.08 };
        c.fill_circle(cx, cy, btn_sz * 0.5, bg, bg_a);
        c.stroke_circle(
            cx,
            cy,
            btn_sz * 0.5 - 0.5,
            0xFFFFFF,
            if active { 0.20 } else if hovered { 0.18 } else { 0.08 },
            0.9,
        );
        let ink = if active {
            if pal.accent == 0xF5F5F7 { 0x0B0B0D } else { 0xFFFFFF }
        } else {
            pal.ink
        };
        draw_toggle_glyph(c, cx, y0 + 16.0, idx, ink);
        c.draw_text(
            lbl,
            bx - 2.0,
            y0 + 27.5,
            btn_sz + 4.0,
            10.0,
            FontFamilyKind::Mono,
            6.5,
            2,
            AlignKind::Center,
            ink,
            if active { 0.94 } else { 0.70 },
            false,
        );
        hits.push(HitZone::new(bx, y0, btn_sz, btn_sz, action));
    }
}

fn draw_toggle_glyph(c: &PremulWidgetCanvas, cx: f32, cy: f32, idx: usize, rgb: u32) {
    match idx {
        0 => draw_icon_speaker(c, cx - 1.0, cy, false, rgb, 0.96),
        1 => {
            // Precision capsule microphone
            c.fill_rr(cx - 2.0, cy - 6.0, 4.0, 7.2, 2.0, rgb, 0.96);
            c.draw_arc(cx, cy - 0.8, 4.0, 105.0, 150.0, rgb, 0.85, 1.2);
            c.line(cx, cy + 3.0, cx, cy + 5.6, rgb, 0.92, 1.3);
            c.line(cx - 3.0, cy + 5.6, cx + 3.0, cy + 5.6, rgb, 0.92, 1.3);
        }
        2 => {
            // Precision viewfinder camera
            c.stroke_rr(cx - 6.5, cy - 4.2, 13.0, 8.8, 2.0, rgb, 0.95, 1.3);
            c.stroke_circle(cx, cy + 0.2, 2.3, rgb, 0.95, 1.3);
            c.fill_circle(cx + 4.0, cy - 2.2, 0.8, rgb, 0.80);
        }
        3 => draw_crescent_moon(c, cx, cy, 5.4, rgb, 0.95),
        _ => {
            // Sharp 2x2 desktop tile grid
            c.fill_rr(cx - 4.8, cy - 4.8, 3.8, 3.8, 0.9, rgb, 0.95);
            c.fill_rr(cx + 1.0, cy - 4.8, 3.8, 3.8, 0.9, rgb, 0.95);
            c.fill_rr(cx - 4.8, cy + 1.0, 3.8, 3.8, 0.9, rgb, 0.95);
            c.fill_rr(cx + 1.0, cy + 1.0, 3.8, 3.8, 0.9, rgb, 0.95);
        }
    }
}

// ---------- Liquid Glass & Functional Suite (#15-#22) ----------

fn render_battery_ring(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let cx = 50.0;
    let cy = h * 0.5;
    let r = 29.0;
    let pct = if data.power.has_battery { data.power.battery_pct } else { 100 };
    let (wrgb, wa) = well_fill(pal);
    let (rrgb, ra) = well_rim(pal);
    c.fill_circle(cx, cy, r + 3.0, wrgb, wa);
    c.stroke_circle(cx, cy, r + 3.0, rrgb, ra, 0.9);
    c.draw_tick_ring(cx, cy, r - 4.5, r - 2.5, 24, 0.0, 360.0, pal.ink, 0.14, 0.9);
    c.stroke_circle(cx, cy, r - 0.5, pal.ink, 0.10, 3.5);
    let arc_col = if data.power.has_battery && pct <= 15 {
        0xD71921
    } else {
        signal_col(pal)
    };
    c.draw_arc(
        cx,
        cy,
        r - 0.5,
        0.0,
        (f32::from(pct) / 100.0 * 360.0).max(2.0),
        arc_col,
        0.95,
        3.5,
    );
    let ring_txt = if data.power.has_battery {
        format!("{pct}%")
    } else {
        "AC".into()
    };
    c.draw_text(
        &ring_txt,
        cx - 22.0,
        if data.power.charging { cy - 13.0 } else { cy - 10.0 },
        44.0,
        20.0,
        FontFamilyKind::Mono,
        12.0,
        3,
        AlignKind::Center,
        pal.ink,
        0.98,
        pal.halo,
    );
    if data.power.charging {
        draw_icon_bolt(c, cx, cy + 12.5, 0.55, arc_col, 0.95);
    }

    c.draw_text("POWER", 96.0, 14.0, w - 110.0, 12.0, FontFamilyKind::Mono, 7.5, 2, AlignKind::Left, pal.sub_ink, 0.56, false);
    let title = if !inst.param.trim().is_empty() {
        inst.param.trim()
    } else if data.power.has_battery {
        "System Power"
    } else {
        "Workstation AC"
    };
    let pwr_state: String = if !data.power.has_battery {
        "External AC · 100%".into()
    } else if data.power.charging {
        "Charging · AC Plugged".into()
    } else if data.power.ac_online {
        "Plugged In · AC".into()
    } else {
        "On Battery".into()
    };
    let bt_line = if !data.power.bt_name.is_empty() {
        if let Some(bp) = data.power.bt_battery {
            format!("BT · {} · {}%", data.power.bt_name, bp)
        } else {
            format!("BT · {} · Connected", data.power.bt_name)
        }
    } else {
        "No Bluetooth paired".into()
    };

    c.draw_text(title, 96.0, 28.0, w - 110.0, 20.0, FontFamilyKind::Ui, 13.0, 3, AlignKind::Left, pal.ink, 0.98, pal.halo);
    c.draw_text(&pwr_state, 96.0, 50.0, w - 110.0, 16.0, FontFamilyKind::Ui, 10.5, 1, AlignKind::Left, pal.sub_ink, 0.78, pal.halo);
    c.draw_text(&bt_line, 96.0, 70.0, w - 110.0, 16.0, FontFamilyKind::Mono, 9.0, 1, AlignKind::Left, pal.sub_ink, 0.62, pal.halo);
}

fn render_month_calendar(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let cyear = data.cal_year;
    let cmon = data.cal_month;
    let is_current_month = cyear == data.year && cmon == data.month;

    draw_icon_chevron_left(c, 22.0, 22.0, pal.sub_ink, 0.85);
    draw_icon_chevron_right(c, w - 22.0, 22.0, pal.sub_ink, 0.85);
    c.draw_text(
        &format!("{}  {}", month_upper(cmon), cyear),
        38.0,
        12.0,
        w - 76.0,
        22.0,
        FontFamilyKind::Mono,
        10.5,
        3,
        AlignKind::Center,
        pal.ink,
        0.96,
        pal.halo,
    );
    hits.push(HitZone::new(10.0, 10.0, 28.0, 26.0, WidgetAction::CalPrev));
    hits.push(HitZone::new(38.0, 10.0, w - 76.0, 26.0, WidgetAction::CalToday));
    hits.push(HitZone::new(w - 38.0, 10.0, 28.0, 26.0, WidgetAction::CalNext));

    let sun_first = inst.param.trim().eq_ignore_ascii_case("sun");
    let hdrs = if sun_first {
        ["S", "M", "T", "W", "T", "F", "S"]
    } else {
        ["M", "T", "W", "T", "F", "S", "S"]
    };
    let grid_x = 14.0;
    let col_w = (w - grid_x * 2.0) / 7.0;
    let hdr_y = 40.0;
    for (col, htxt) in hdrs.into_iter().enumerate() {
        c.draw_text(htxt, grid_x + (col as f32) * col_w, hdr_y, col_w, 16.0, FontFamilyKind::Mono, 8.5, 2, AlignKind::Center, pal.sub_ink, 0.56, false);
    }
    c.line(16.0, 58.5, w - 16.0, 58.5, pal.ink, 0.07, 1.0);

    let grid = month_calendar_grid(cyear, cmon, sun_first);
    let rows_top = 64.0;
    let row_h = (h - rows_top - 12.0) / 6.0;
    let scol = signal_col(pal);
    let today_txt_col = if scol == 0xF5F5F7 { 0x0B0B0D } else { 0xFFFFFF };
    for (idx, &d) in grid.cells.iter().enumerate() {
        if d == 0 {
            continue;
        }
        let col = (idx % 7) as f32;
        let row = (idx / 7) as f32;
        let cx = grid_x + col * col_w;
        let cy = rows_top + row * row_h;
        let today = is_current_month && u32::from(d) == data.day;
        let weekend = if sun_first {
            idx % 7 == 0 || idx % 7 == 6
        } else {
            idx % 7 >= 5
        };
        if today {
            c.fill_circle(cx + col_w * 0.5, cy + row_h * 0.5, 10.5, scol, 0.96);
        }
        c.draw_text(
            &d.to_string(),
            cx,
            cy,
            col_w,
            row_h,
            FontFamilyKind::Mono,
            10.0,
            if today { 3 } else { 1 },
            AlignKind::Center,
            if today {
                today_txt_col
            } else if weekend {
                pal.sub_ink
            } else {
                pal.ink
            },
            if today { 1.0 } else if weekend { 0.48 } else { 0.92 },
            false,
        );
    }
}

fn render_photo_frame(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    _pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    // Gallery matte exhibition print frame
    let op = f32::from(inst.opacity_pct.min(100)) / 100.0;
    let surf = inst.effective_surface();
    let card_a = if surf == "clear" && inst.opacity_pct == 0 {
        0.96
    } else {
        (0.55 + op * 0.45).clamp(0.45, 1.0)
    };
    let dark_mat = surf == "nothing" || surf == "obsidian" || (surf == "glass" && !data.light_theme);
    let (top_rgb, bot_rgb, cap_rgb) = if dark_mat {
        (0x16161A, 0x0E0E11, 0xE4E4E7)
    } else {
        (0xF6F5F1, 0xEAE8E1, 0x18181B)
    };

    c.fill_rr_linear(
        4.0,
        4.0,
        w - 8.0,
        h - 8.0,
        12.0,
        Vector2 { X: 4.0, Y: 4.0 },
        Vector2 { X: w - 4.0, Y: h - 4.0 },
        (top_rgb, card_a),
        (bot_rgb, card_a),
    );
    if dark_mat {
        c.stroke_rr_sunlit(
            4.0,
            4.0,
            w - 8.0,
            h - 8.0,
            12.0,
            1.0,
            (0xFFFFFF, 0.24),
            (0xFFFFFF, 0.08),
            (0xFFFFFF, 0.03),
        );
    } else {
        c.stroke_rr(4.0, 4.0, w - 8.0, h - 8.0, 12.0, 0x000000, 0.16, 1.0);
    }

    let img_x = 14.0;
    let img_y = 14.0;
    let img_w = w - 28.0;
    let img_h = h - 54.0;
    if let Some(still) = data.photo_still {
        c.draw_still(still, img_x, img_y, img_w, img_h, 1.0);
        c.stroke_rr(img_x, img_y, img_w, img_h, 4.0, 0x000000, 0.22, 1.0);
    } else {
        c.fill_rr(img_x, img_y, img_w, img_h, 6.0, 0x18181B, 0.92);
        c.draw_text("No Image Selected", img_x, img_y, img_w, img_h, FontFamilyKind::Ui, 11.0, 2, AlignKind::Center, 0xA1A1AA, 0.85, false);
    }
    c.draw_text(
        data.photo_caption,
        14.0,
        h - 36.0,
        w - 28.0,
        22.0,
        FontFamilyKind::Serif,
        11.0,
        2,
        AlignKind::Center,
        cap_rgb,
        0.88,
        false,
    );
    if !data.effective_locked && (data.is_hovered || data.is_dragging) {
        c.stroke_rr(1.0, 1.0, w - 2.0, h - 2.0, 12.0, 0xFFFFFF, 0.55, 1.2);
    }
    hits.push(HitZone::new(img_x, img_y, img_w, img_h, WidgetAction::PhotoNext));
}

fn render_smart_summary(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let greet = match data.hour24 {
        5..=11 => "Good Morning",
        12..=16 => "Good Afternoon",
        17..=21 => "Good Evening",
        _ => "Good Night",
    };
    c.draw_text(greet, 18.0, 14.0, w - 92.0, 24.0, FontFamilyKind::Ui, 18.0, 2, AlignKind::Left, pal.ink, 0.98, pal.halo);
    if let Some(wd) = data.weather {
        c.draw_text(
            &format!("{:.0}°", wd.temp_c.round()),
            w - 74.0,
            14.0,
            56.0,
            24.0,
            FontFamilyKind::Ui,
            17.5,
            0,
            AlignKind::Right,
            pal.ink,
            0.86,
            pal.halo,
        );
    }
    let w_txt = if let Some(wd) = data.weather {
        format!("{} · {} · {}", day_upper(data.dow), wd.condition, wd.city.to_ascii_uppercase())
    } else {
        format!("{} · {} {}", day_upper(data.dow), month_short(data.month), data.day)
    };
    c.draw_text(&w_txt, 18.0, 40.0, w - 36.0, 16.0, FontFamilyKind::Mono, 8.5, 1, AlignKind::Left, pal.sub_ink, 0.64, pal.halo);

    c.line(18.0, 62.0, w - 18.0, 62.0, pal.ink, 0.08, 1.0);

    // Architectural 3-column borderless stat strip
    let stats = [
        ("CPU", format!("{:.0}%", data.sample.cpu_pct)),
        ("MEMORY", format!("{:.0}%", data.sample.ram_pct)),
        if data.power.has_battery {
            ("BATTERY", format!("{}%", data.power.battery_pct))
        } else {
            ("UPTIME", format_uptime(data.uptime_secs))
        },
    ];
    let col_w = (w - 36.0) / 3.0;
    for (idx, (lbl, val)) in stats.into_iter().enumerate() {
        let sx = 18.0 + (idx as f32) * col_w;
        if idx > 0 {
            c.line(sx, 71.0, sx, h - 14.0, pal.ink, 0.07, 1.0);
        }
        let tx = if idx == 0 { sx } else { sx + 12.0 };
        c.draw_text(lbl, tx, 69.0, col_w - 14.0, 12.0, FontFamilyKind::Mono, 7.5, 2, AlignKind::Left, pal.sub_ink, 0.56, false);
        c.draw_text(&val, tx, 82.0, col_w - 14.0, 18.0, FontFamilyKind::Mono, 13.0, 3, AlignKind::Left, pal.ink, 0.96, pal.halo);
    }
    hits.push(HitZone::new(14.0, 36.0, w - 28.0, 26.0, WidgetAction::WeatherRefresh));
}

fn render_spotlight_pill(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    let expanded = data.spotlight_active && !data.spotlight_results.is_empty();
    let rad = if expanded { 16.0 } else { 26.0 };
    draw_surface(c, inst, w, h, rad, data);
    if data.spotlight_active {
        c.stroke_rr(1.0, 1.0, w - 2.0, h - 2.0, rad, 0xFFFFFF, 0.28, 1.1);
    }

    draw_icon_search(c, 25.0, 26.0, if data.spotlight_active { pal.ink } else { pal.sub_ink }, if data.spotlight_active { 0.90 } else { 0.66 });

    if data.spotlight_active && data.spotlight_query.is_empty() {
        c.fill_rr(44.0, 18.0, 1.6, 16.0, 0.8, pal.ink, 0.90);
        c.draw_text(
            "Type app, URL, or =math",
            51.0,
            12.0,
            w - 110.0,
            28.0,
            FontFamilyKind::Ui,
            12.0,
            1,
            AlignKind::Left,
            pal.sub_ink,
            0.44,
            false,
        );
    } else {
        let prompt_txt = if data.spotlight_active {
            data.spotlight_query
        } else if !inst.param.trim().is_empty() {
            inst.param.trim()
        } else {
            "Search apps, URLs, or =math"
        };
        c.draw_text(
            prompt_txt,
            44.0,
            12.0,
            w - 104.0,
            28.0,
            FontFamilyKind::Ui,
            if data.spotlight_active { 12.5 } else { 12.0 },
            if data.spotlight_active { 2 } else { 1 },
            AlignKind::Left,
            if data.spotlight_active { pal.ink } else { pal.sub_ink },
            if data.spotlight_active { 0.98 } else { 0.62 },
            pal.halo,
        );
    }

    // Minimal machined keycap right indicator
    let kx = w - 46.0;
    let ky = 14.0;
    let (wrgb, wa) = well_fill(pal);
    let (rrgb, ra) = well_rim(pal);
    c.fill_rr(kx, ky, 32.0, 24.0, 7.0, wrgb, wa);
    c.stroke_rr(kx, ky, 32.0, 24.0, 7.0, rrgb, ra * 1.4, 0.9);
    if data.spotlight_active {
        draw_icon_return_key(c, kx + 16.0, ky + 12.0, pal.ink, 0.86);
    } else {
        c.draw_text("/", kx, ky, 32.0, 24.0, FontFamilyKind::Mono, 11.0, 2, AlignKind::Center, pal.sub_ink, 0.68, false);
    }

    hits.push(HitZone::new(0.0, 0.0, w, 52.0, WidgetAction::SpotlightFocus));

    if expanded {
        c.line(16.0, 52.0, w - 16.0, 52.0, pal.ink, 0.09, 1.0);
        let scol = signal_col(pal);
        for (idx, res) in data.spotlight_results.iter().enumerate() {
            let ry = 58.0 + (idx as f32) * 34.0;
            let rh = 30.0;
            let sel = idx == data.spotlight_sel;
            if sel {
                c.fill_rr(10.0, ry, w - 20.0, rh, 8.0, pal.well_rgb, 0.11);
                c.stroke_rr(10.0, ry, w - 20.0, rh, 8.0, pal.ink, 0.14, 0.9);
                c.fill_rr(11.5, ry + 7.0, 2.5, rh - 14.0, 1.25, scol, 0.95);
            }
            // Subtle micro category badge
            let badge_txt = if res.is_math { "=" } else if res.subtitle.contains("URL") || res.subtitle.contains("Web") { "↗" } else { "·" };
            c.fill_rr(18.0, ry + 6.0, 18.0, 18.0, 5.0, pal.well_rgb, 0.08);
            c.draw_text(
                badge_txt,
                18.0,
                ry + 6.0,
                18.0,
                18.0,
                FontFamilyKind::Mono,
                10.5,
                3,
                AlignKind::Center,
                if res.is_math { scol } else { pal.sub_ink },
                0.92,
                false,
            );
            c.draw_text(
                &res.title,
                42.0,
                ry,
                w - 178.0,
                rh,
                FontFamilyKind::Ui,
                11.5,
                2,
                AlignKind::Left,
                pal.ink,
                0.98,
                false,
            );
            c.draw_text(
                &res.subtitle,
                w - 142.0,
                ry,
                124.0,
                rh,
                FontFamilyKind::Mono,
                8.5,
                1,
                AlignKind::Right,
                pal.sub_ink,
                0.56,
                false,
            );
            hits.push(HitZone::new(10.0, ry, w - 20.0, rh, WidgetAction::SpotlightRun(idx)));
        }
    }
}

fn render_control_center(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let pad = 12.0;
    let tw = (w - pad * 3.0) * 0.5;
    let th = (h - pad * 3.0) * 0.5;
    let (wrgb, wa) = well_fill(pal);
    let (rrgb, ra) = well_rim(pal);
    let scol = signal_col(pal);

    // 1: Master Volume recessed tile + full capsule slider
    let (vx, vy) = (pad, pad);
    c.fill_rr(vx, vy, tw, th, 12.0, wrgb, wa);
    c.stroke_rr(vx, vy, tw, th, 12.0, rrgb, ra, 0.9);
    draw_icon_speaker(c, vx + 17.0, vy + 17.0, data.audio.muted, pal.ink, 0.88);
    c.draw_text("VOL", vx + 28.0, vy + 9.0, 44.0, 16.0, FontFamilyKind::Mono, 8.5, 2, AlignKind::Left, pal.sub_ink, 0.72, false);
    let vol_pct = if data.audio.muted { 0 } else { data.audio.volume_pct };
    c.draw_text(&format!("{vol_pct}%"), vx + tw - 52.0, vy + 9.0, 42.0, 16.0, FontFamilyKind::Mono, 9.5, 3, AlignKind::Right, pal.ink, 0.96, false);

    let bar_x = vx + 10.0;
    let bar_y = vy + th - 19.0;
    let bar_w = tw - 20.0;
    c.fill_rr(bar_x, bar_y, bar_w, 9.0, 4.5, pal.ink, 0.12);
    let v_fill = if data.audio.muted {
        0.0
    } else {
        bar_w * (f32::from(data.audio.volume_pct) / 100.0)
    };
    if v_fill > 4.0 {
        c.fill_rr(bar_x, bar_y, v_fill, 9.0, 4.5, scol, 0.94);
    }
    hits.push(HitZone::new(vx, vy, tw, th, WidgetAction::SetVolumePct));

    // 2: Display Brightness recessed tile + full capsule slider
    let (bx, by) = (pad * 2.0 + tw, pad);
    c.fill_rr(bx, by, tw, th, 12.0, wrgb, wa);
    c.stroke_rr(bx, by, tw, th, 12.0, rrgb, ra, 0.9);
    draw_icon_sun(c, bx + 17.0, by + 17.0, pal.ink, 0.88);
    c.draw_text("BRIGHT", bx + 28.0, by + 9.0, 50.0, 16.0, FontFamilyKind::Mono, 8.5, 2, AlignKind::Left, pal.sub_ink, 0.72, false);
    c.draw_text(&format!("{}%", data.audio.brightness_pct), bx + tw - 50.0, by + 9.0, 40.0, 16.0, FontFamilyKind::Mono, 9.5, 3, AlignKind::Right, pal.ink, 0.96, false);

    let bb_x = bx + 10.0;
    let bb_y = by + th - 19.0;
    let bb_w = tw - 20.0;
    c.fill_rr(bb_x, bb_y, bb_w, 9.0, 4.5, pal.ink, 0.12);
    c.fill_rr(
        bb_x,
        bb_y,
        (bb_w * (f32::from(data.audio.brightness_pct) / 100.0)).max(6.0),
        9.0,
        4.5,
        scol,
        0.94,
    );
    hits.push(HitZone::new(bx, by, tw, th, WidgetAction::SetBrightnessPct));

    // 3: Eco Power Plan toggle tile
    let (ex, ey) = (pad, pad * 2.0 + th);
    let eco = data.power.power_saver;
    c.fill_rr(ex, ey, tw, th, 12.0, wrgb, wa);
    c.stroke_rr(ex, ey, tw, th, 12.0, if eco { scol } else { rrgb }, if eco { 0.42 } else { ra }, 0.9);
    let eco_circle_col = if eco { scol } else { pal.well_rgb };
    c.fill_circle(ex + 22.0, ey + th * 0.5, 13.0, eco_circle_col, if eco { 0.92 } else { 0.12 });
    let eco_icon_col = if eco && scol == 0xF5F5F7 { 0x0B0B0D } else if eco { 0xFFFFFF } else { pal.ink };
    draw_icon_bolt(c, ex + 22.0, ey + th * 0.5, 0.72, eco_icon_col, 0.94);
    c.draw_text("POWER", ex + 42.0, ey + 13.0, tw - 48.0, 12.0, FontFamilyKind::Mono, 7.5, 2, AlignKind::Left, pal.sub_ink, 0.60, false);
    c.draw_text(
        if eco { "Eco Saver" } else { "Balanced" },
        ex + 42.0,
        ey + 27.0,
        tw - 48.0,
        18.0,
        FontFamilyKind::Ui,
        11.0,
        2,
        AlignKind::Left,
        pal.ink,
        0.96,
        false,
    );
    hits.push(HitZone::new(ex, ey, tw, th, WidgetAction::ToggleEcoPower));

    // 4: Active Audio Output Mute toggle tile
    let (ox, oy) = (pad * 2.0 + tw, pad * 2.0 + th);
    let muted = data.audio.muted;
    c.fill_rr(ox, oy, tw, th, 12.0, wrgb, wa);
    c.stroke_rr(ox, oy, tw, th, 12.0, if muted { 0xD71921 } else { rrgb }, if muted { 0.48 } else { ra }, 0.9);
    c.fill_circle(
        ox + 22.0,
        oy + th * 0.5,
        13.0,
        if muted { 0xD71921 } else { pal.well_rgb },
        if muted { 0.92 } else { 0.12 },
    );
    draw_icon_speaker(
        c,
        ox + 22.0,
        oy + th * 0.5,
        muted,
        if muted { 0xFFFFFF } else { pal.ink },
        0.94,
    );
    c.draw_text("OUTPUT", ox + 42.0, oy + 13.0, tw - 48.0, 12.0, FontFamilyKind::Mono, 7.5, 2, AlignKind::Left, pal.sub_ink, 0.60, false);
    let dev = if muted {
        "Muted".into()
    } else {
        data.audio.output_name.clone()
    };
    c.draw_text(&dev, ox + 42.0, oy + 27.0, tw - 48.0, 18.0, FontFamilyKind::Ui, 11.0, 2, AlignKind::Left, pal.ink, 0.96, false);
    hits.push(HitZone::new(ox, oy, tw, th, WidgetAction::ToggleOutputMute));
}

fn render_app_dock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 22.0, data);
    let entries = parse_dock_entries(&inst.param);
    let n = entries.len().clamp(1, 8);
    let slot_w = (w - 24.0) / (n as f32);
    let icon_sz = 34.0;
    let scol = signal_col(pal);
    for (idx, entry) in entries.iter().enumerate() {
        let cx = 12.0 + (idx as f32 + 0.5) * slot_w;
        let ix = cx - icon_sz * 0.5;
        let iy = 12.0;
        let hovered = pt_in_rect(data.hover_pt, ix - 4.0, iy - 4.0, icon_sz + 8.0, icon_sz + 18.0);
        if hovered {
            c.fill_rr(ix - 5.0, iy - 4.0, icon_sz + 10.0, icon_sz + 8.0, 10.0, pal.well_rgb, 0.14);
            c.stroke_rr(ix - 5.0, iy - 4.0, icon_sz + 10.0, icon_sz + 8.0, 10.0, pal.ink, 0.16, 0.8);
            c.fill_circle(cx, iy + icon_sz + 15.0, 1.4, scol, 0.92);
        }
        if let Some(Some(still)) = data.dock_icons.get(idx) {
            c.draw_still(still, ix, iy, icon_sz, icon_sz, 1.0);
        } else {
            let (wrgb, wa) = well_fill(pal);
            c.fill_rr(ix, iy, icon_sz, icon_sz, 9.0, wrgb, (wa + 0.14).min(0.60));
            c.stroke_rr(ix, iy, icon_sz, icon_sz, 9.0, pal.ink, 0.14, 0.9);
            let abbr: String = entry.label.chars().take(2).collect::<String>().to_ascii_uppercase();
            c.draw_text(&abbr, ix, iy, icon_sz, icon_sz, FontFamilyKind::Mono, 12.0, 3, AlignKind::Center, pal.ink, 0.94, false);
        }
        c.draw_text(
            &entry.label,
            cx - slot_w * 0.5,
            iy + icon_sz + 2.0,
            slot_w,
            13.0,
            FontFamilyKind::Ui,
            8.5,
            if hovered { 2 } else { 1 },
            AlignKind::Center,
            if hovered { pal.ink } else { pal.sub_ink },
            if hovered { 0.98 } else { 0.72 },
            false,
        );
        hits.push(HitZone::new(
            cx - slot_w * 0.5,
            6.0,
            slot_w,
            h - 12.0,
            WidgetAction::DockLaunch(idx),
        ));
    }
}

// ---------- Music & Audio (#25-#27) ----------

fn vis_bubble_spoke_color(idx: usize, total: usize, accent_rgb: u32) -> u32 {
    const SPECTRUM: [u32; 5] = [0x38D9FF, 0x9C6BFF, 0xFF55A3, 0xFFB020, 0x2CE69B];
    let t = if total > 0 {
        (idx as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let lerp_rgb = |a: u32, b: u32, f: f32| -> u32 {
        let ar = ((a >> 16) & 0xFF) as f32;
        let ag = ((a >> 8) & 0xFF) as f32;
        let ab = (a & 0xFF) as f32;
        let br = ((b >> 16) & 0xFF) as f32;
        let bg = ((b >> 8) & 0xFF) as f32;
        let bb = (b & 0xFF) as f32;
        let r = (ar + (br - ar) * f).round().clamp(0.0, 255.0) as u32;
        let g = (ag + (bg - ag) * f).round().clamp(0.0, 255.0) as u32;
        let bl = (ab + (bb - ab) * f).round().clamp(0.0, 255.0) as u32;
        (r << 16) | (g << 8) | bl
    };
    if accent_rgb == 0xF5F5F7 || accent_rgb == 0xFFFFFF {
        let scaled = t * (SPECTRUM.len() as f32);
        let seg = (scaled.floor() as usize) % SPECTRUM.len();
        let next = (seg + 1) % SPECTRUM.len();
        lerp_rgb(SPECTRUM[seg], SPECTRUM[next], scaled.fract())
    } else {
        let partner = SPECTRUM[idx % SPECTRUM.len()];
        lerp_rgb(accent_rgb, partner, 0.25 + 0.35 * (t * 2.0 * PI).sin().abs())
    }
}

fn render_vis_bubble(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    let surf = inst.effective_surface();
    let is_clear = surf == "clear";
    if surf == "nothing" || surf == "obsidian" {
        draw_surface(c, inst, w, h, w * 0.5, data);
    } else if !data.effective_locked {
        // Keep a minimal alpha hit-test disc while unlocked so the widget can be dragged
        // from anywhere inside its spoke ring, not just the central lens.
        c.fill_circle(w * 0.5, h * 0.5, w.min(h) * 0.5 - 1.0, 0x000000, 1.5 / 255.0);
        if data.is_hovered || data.is_dragging {
            c.stroke_circle(w * 0.5, h * 0.5, w.min(h) * 0.5 - 2.0, 0xFFFFFF, 0.42, 1.2);
        }
    }

    let cx = w * 0.5;
    let cy = h * 0.5;
    let base_r = (w.min(h) * 0.28).max(42.0);
    let max_spoke = (w.min(h) * 0.18).max(20.0);

    let is_boxed_circle = surf == "nothing" || surf == "obsidian";
    // Subtle outer horizon reference ring + inner lens border only on boxed surfaces (#46 item 8)
    if is_boxed_circle {
        c.stroke_circle(cx, cy, base_r + max_spoke * 0.55, pal.ink, 0.06, 0.9);
    }
    let lens_rgb = if data.wallpaper_is_light && (surf == "glass" || is_clear) {
        0xF5F5F7
    } else {
        0x0A0A0D
    };
    let lens_a = if surf == "glass" {
        0.72
    } else if is_clear {
        0.38
    } else {
        0.52
    };
    c.fill_circle(cx, cy, base_r, lens_rgb, lens_a);
    if is_boxed_circle {
        c.stroke_circle(cx, cy, base_r, pal.ink, 0.18, 1.1);
    }

    for (i, &mag) in data.spectrum.iter().enumerate() {
        let ang = (i as f32 / SPECTRUM_BANDS as f32) * 2.0 * PI - PI * 0.5;
        let val = if data.spectrum_active {
            mag.clamp(0.04, 1.0)
        } else {
            0.05
        };
        let r0 = base_r + 4.0;
        let r1 = r0 + val * max_spoke;
        let sa = if data.spectrum_active {
            (0.42 + val * 0.56).clamp(0.36, 0.98)
        } else {
            0.28
        };
        let scol = vis_bubble_spoke_color(i, SPECTRUM_BANDS, pal.accent);
        c.line(
            cx + ang.cos() * r0,
            cy + ang.sin() * r0,
            cx + ang.cos() * r1,
            cy + ang.sin() * r1,
            scol,
            sa,
            2.2,
        );
    }

    let eyebrow = if data.spectrum_active { "AUDIO" } else { "STANDBY" };
    let center_lbl = if data.media.active && !data.media.title.is_empty() {
        data.media.title.as_str()
    } else if !inst.param.trim().is_empty() {
        inst.param.trim()
    } else if data.spectrum_active {
        "LIVE"
    } else {
        "0 dB"
    };
    c.draw_text(
        eyebrow,
        cx - base_r + 8.0,
        cy - 15.0,
        (base_r - 8.0) * 2.0,
        12.0,
        FontFamilyKind::Mono,
        7.5,
        2,
        AlignKind::Center,
        pal.sub_ink,
        0.60,
        false,
    );
    c.draw_text(
        center_lbl,
        cx - base_r + 8.0,
        cy - 2.0,
        (base_r - 8.0) * 2.0,
        18.0,
        FontFamilyKind::Ui,
        11.0,
        2,
        AlignKind::Center,
        pal.ink,
        if data.spectrum_active { 0.96 } else { 0.72 },
        pal.halo,
    );
}

fn render_monstercat_eq(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let pad_x = 16.0;
    let base_y = h - 22.0;
    let max_h = h - 38.0;
    let pitch = (w - pad_x * 2.0) / (SPECTRUM_BANDS as f32);
    let bar_w = (pitch * 0.62).clamp(3.5, 8.0);
    let scol = signal_col(pal);

    c.line(pad_x, base_y + 2.5, w - pad_x, base_y + 2.5, pal.ink, 0.16, 1.0);
    for (i, &mag) in data.spectrum.iter().enumerate() {
        let bx = pad_x + (i as f32) * pitch;
        let val = if data.spectrum_active {
            mag.clamp(0.05, 1.0)
        } else {
            0.05
        };
        let bh = (val * max_h).max(3.0);
        let top_a = if data.spectrum_active { 0.94 } else { 0.28 };
        let bot_a = if data.spectrum_active { 0.28 } else { 0.08 };
        c.fill_rr_linear(
            bx,
            base_y - bh,
            bar_w,
            bh,
            bar_w * 0.45,
            Vector2 { X: bx, Y: base_y - bh },
            Vector2 { X: bx, Y: base_y },
            (scol, top_a),
            (scol, bot_a),
        );
        if data.spectrum_active && val > 0.45 {
            c.fill_rr(bx, base_y - bh, bar_w, 2.2, 1.0, 0xFFFFFF, 0.92);
        }
        // Subtle baseline floor reflection
        c.fill_rr(bx, base_y + 4.0, bar_w, (bh * 0.16).clamp(1.5, 9.0), 1.0, scol, if data.spectrum_active { 0.12 } else { 0.04 });
    }
    if !data.spectrum_active {
        c.draw_text(
            "AUDIO STANDBY",
            16.0,
            10.0,
            w - 32.0,
            14.0,
            FontFamilyKind::Mono,
            8.0,
            1,
            AlignKind::Right,
            pal.sub_ink,
            0.48,
            false,
        );
    }
}

fn render_media_pill(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, h * 0.5, data);
    let scol = signal_col(pal);

    // Machined obsidian vinyl / turntable medallion (zero green disc / zero Unicode note)
    let disc_cx = 34.0;
    let disc_cy = h * 0.5;
    c.fill_circle(disc_cx, disc_cy, 20.5, 0x0A0A0D, 0.94);
    c.stroke_circle(disc_cx, disc_cy, 20.5, 0xFFFFFF, 0.18, 1.0);
    c.stroke_circle(disc_cx, disc_cy, 15.8, 0xFFFFFF, 0.07, 0.8);
    c.stroke_circle(disc_cx, disc_cy, 11.8, 0xFFFFFF, 0.06, 0.8);
    c.fill_circle(disc_cx, disc_cy, 6.2, 0xFFFFFF, 0.14);
    if data.media.active && data.media.playing {
        c.stroke_circle(disc_cx, disc_cy, 8.8, scol, 0.48, 1.2);
    }
    c.fill_circle(
        disc_cx,
        disc_cy,
        2.2,
        if data.media.playing { scol } else { pal.sub_ink },
        if data.media.playing { 0.98 } else { 0.60 },
    );

    let (title, artist) = if data.media.active && !data.media.title.is_empty() {
        (
            data.media.title.as_str(),
            if data.media.artist.is_empty() {
                "PLAYING"
            } else {
                data.media.artist.as_str()
            },
        )
    } else if !inst.param.trim().is_empty() {
        (inst.param.trim(), "STANDBY")
    } else {
        ("Now Playing", "STANDBY")
    };

    let text_x = 64.0;
    let text_w = (w - text_x - 108.0).max(80.0);
    c.draw_text(
        title,
        text_x,
        11.0,
        text_w,
        18.0,
        FontFamilyKind::Ui,
        11.5,
        2,
        AlignKind::Left,
        pal.ink,
        if data.media.active { 0.98 } else { 0.82 },
        pal.halo,
    );
    c.draw_text(
        artist,
        text_x,
        28.0,
        text_w,
        14.0,
        if data.media.active { FontFamilyKind::Ui } else { FontFamilyKind::Mono },
        if data.media.active { 9.5 } else { 8.0 },
        1,
        AlignKind::Left,
        pal.sub_ink,
        if data.media.active { 0.68 } else { 0.46 },
        false,
    );

    c.fill_rr(text_x, 48.0, text_w, 2.5, 1.25, pal.ink, 0.12);
    let fill_w = (text_w * data.media.progress.clamp(0.0, 1.0)).max(if data.media.active { 6.0 } else { 0.0 });
    if fill_w > 0.0 {
        c.fill_rr(text_x, 48.0, fill_w, 2.5, 1.25, scol, 0.94);
        c.fill_circle(text_x + fill_w, 49.25, 2.8, 0xFFFFFF, 0.98);
    }

    // Custom geometric D2D vector transport controls
    let ctrl_x = w - 100.0;
    let cy = h * 0.5;
    let (wrgb, _) = well_fill(pal);
    let slots = [
        (ctrl_x, false, WidgetAction::MediaPrev),
        (ctrl_x + 30.0, true, WidgetAction::MediaPlayPause),
        (ctrl_x + 60.0, false, WidgetAction::MediaNext),
    ];
    for (idx, (bx, is_center, act)) in slots.into_iter().enumerate() {
        let hovered = pt_in_rect(data.hover_pt, bx - 2.0, 14.0, 28.0, h - 28.0);
        let b_cx = bx + 12.0;
        if is_center {
            c.fill_circle(b_cx, cy, 14.0, wrgb, if hovered { 0.38 } else { 0.24 });
            c.stroke_circle(b_cx, cy, 14.0, pal.ink, if hovered { 0.26 } else { 0.14 }, 0.9);
            if data.media.playing {
                draw_icon_pause(c, b_cx, cy, pal.ink, 0.96);
            } else {
                draw_icon_play(c, b_cx, cy, pal.ink, 0.96);
            }
        } else {
            if hovered {
                c.fill_circle(b_cx, cy, 12.0, pal.well_rgb, 0.16);
            }
            if idx == 0 {
                draw_icon_prev(c, b_cx, cy, pal.ink, if hovered { 0.98 } else { 0.78 });
            } else {
                draw_icon_next(c, b_cx, cy, pal.ink, if hovered { 0.98 } else { 0.78 });
            }
        }
        hits.push(HitZone::new(bx - 1.0, 12.0, 26.0, h - 24.0, act));
    }
}

// ---------- System & Monitoring (#29-#35) ----------

fn render_orbital_telemetry(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let scol = signal_col(pal);

    // Top instrument header bar
    let header_title = if inst.param.trim().is_empty() {
        "T E L E M E T R Y".to_string()
    } else {
        inst.param.trim().to_ascii_uppercase()
    };
    c.draw_text(&header_title, 16.0, 8.0, w - 90.0, 13.0, FontFamilyKind::Mono, 7.5, 2, AlignKind::Left, pal.sub_ink, 0.56, false);
    c.fill_circle(w - 48.0, 14.5, 2.0, scol, 0.90);
    c.draw_text("LIVE", w - 43.0, 8.0, 28.0, 13.0, FontFamilyKind::Mono, 7.5, 2, AlignKind::Right, pal.sub_ink, 0.54, false);
    c.line(16.0, 24.0, w - 16.0, 24.0, pal.ink, 0.07, 1.0);

    let metrics = [
        ("CPU", data.sample.cpu_pct),
        ("RAM", data.sample.ram_pct),
        ("GPU", data.sample.gpu_pct),
    ];
    let col_w = (w - 20.0) / 3.0;
    let outer_r = 24.0;
    let track_r = 19.6;
    let cy = 60.0;
    let (wrgb, wa) = well_fill(pal);
    let (rrgb, ra) = well_rim(pal);

    for (idx, (lbl, pct)) in metrics.into_iter().enumerate() {
        let col_x = 10.0 + (idx as f32) * col_w;
        if idx > 0 {
            c.line(col_x, 33.0, col_x, h - 14.0, pal.ink, 0.06, 1.0);
        }
        let cx = col_x + col_w * 0.5;
        // Dark recessed chronograph bezel well + 24 precision micro-ticks around 270 deg
        c.fill_circle(cx, cy, outer_r, wrgb, wa);
        c.stroke_circle(cx, cy, outer_r, rrgb, ra, 0.9);
        c.draw_tick_ring(cx, cy, outer_r - 3.6, outer_r - 1.4, 24, 225.0, 270.0, pal.ink, 0.18, 0.9);

        let arc_col = if pct >= 88.0 { 0xD71921 } else { scol };
        c.draw_arc(cx, cy, track_r, 225.0, 270.0, pal.ink, 0.11, 3.0);
        let sweep = (pct.clamp(0.0, 100.0) / 100.0) * 270.0;
        if sweep > 1.5 {
            c.draw_arc(cx, cy, track_r, 225.0, sweep, arc_col, 0.96, 3.0);
            let tip_a = (225.0 + sweep - 90.0) * PI / 180.0;
            c.fill_circle(cx + tip_a.cos() * track_r, cy + tip_a.sin() * track_r, 1.8, 0xFFFFFF, 0.98);
        } else {
            c.draw_arc(cx, cy, track_r, 225.0, 2.0, arc_col, 0.65, 3.0);
        }

        c.draw_text(&format!("{pct:.0}%"), cx - 22.0, cy - 9.0, 44.0, 18.0, FontFamilyKind::Mono, 12.0, 3, AlignKind::Center, pal.ink, 0.98, pal.halo);
        c.draw_text(lbl, cx - 22.0, cy + outer_r + 3.0, 44.0, 13.0, FontFamilyKind::Mono, 7.5, 2, AlignKind::Center, pal.sub_ink, 0.78, false);
    }
}

fn render_sparkline_graph(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 18.0, data);
    let scol = signal_col(pal);
    let (title, val_str, pts) = data.sparkline.series(&inst.param);
    c.fill_circle(19.0, 21.0, 2.2, scol, 0.92);
    c.draw_text(title, 26.0, 12.0, w - 110.0, 18.0, FontFamilyKind::Mono, 9.0, 2, AlignKind::Left, pal.sub_ink, 0.78, false);
    c.draw_text(&val_str, w - 92.0, 10.0, 76.0, 22.0, FontFamilyKind::Mono, 16.5, 3, AlignKind::Right, pal.ink, 0.98, pal.halo);

    // Recessed oscilloscope viewport with subtle 25/50/75 gridlines
    let px = 14.0;
    let py = 37.0;
    let pw = w - 28.0;
    let ph = h - 49.0;
    let (wrgb, wa) = well_fill(pal);
    let (rrgb, ra) = well_rim(pal);
    c.fill_rr(px, py, pw, ph, 8.0, wrgb, wa);
    c.stroke_rr(px, py, pw, ph, 8.0, rrgb, ra, 0.9);
    for frac in [0.25f32, 0.5, 0.75] {
        let gy = py + ph * frac;
        c.line(px + 2.0, gy, px + pw - 2.0, gy, pal.ink, 0.06, 0.9);
    }
    let max_floor = if inst.param.eq_ignore_ascii_case("net") { 10.0 } else { 100.0 };
    c.draw_area_sparkline(px + 4.0, py + 4.0, pw - 8.0, ph - 8.0, &pts, scol, max_floor);
    hits.push(HitZone::new(0.0, 0.0, w, 36.0, WidgetAction::SparklineCycle));
}

fn clean_drive_label(letter: &str, raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty()
        || t.eq_ignore_ascii_case(&format!("Drive {letter}"))
        || t.eq_ignore_ascii_case(&format!("Drive {letter}:"))
    {
        "Local Disk".into()
    } else {
        t.to_string()
    }
}

fn render_drive_vaults(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 16.0, data);
    if data.drives.is_empty() {
        c.draw_text("SCANNING VOLUMES...", 16.0, 20.0, w - 32.0, h - 40.0, FontFamilyKind::Mono, 10.0, 2, AlignKind::Center, pal.sub_ink, 0.75, false);
        return;
    }
    let scol = signal_col(pal);
    let (wrgb, wa) = well_fill(pal);
    let (rrgb, ra) = well_rim(pal);
    let show = data.drives.len().min(3);
    let row_h = (h - 24.0) / (show as f32);
    for (idx, d) in data.drives.iter().take(show).enumerate() {
        let ry = 12.0 + (idx as f32) * row_h;
        if idx > 0 {
            c.line(16.0, ry - 4.0, w - 16.0, ry - 4.0, pal.ink, 0.06, 1.0);
        }
        let bar_col = if d.used_pct >= 90 { 0xD71921 } else { scol };
        // Micro letter keycap badge
        c.fill_rr(16.0, ry + 1.0, 22.0, 16.0, 4.0, wrgb, wa);
        c.stroke_rr(16.0, ry + 1.0, 22.0, 16.0, 4.0, rrgb, ra, 0.8);
        c.draw_text(&d.letter, 16.0, ry + 1.0, 22.0, 16.0, FontFamilyKind::Mono, 8.5, 3, AlignKind::Center, pal.ink, 0.96, false);

        let clean_name = clean_drive_label(&d.letter, &d.label);
        c.draw_text(
            &clean_name,
            44.0,
            ry + 1.0,
            w * 0.44,
            16.0,
            FontFamilyKind::Ui,
            10.5,
            2,
            AlignKind::Left,
            pal.ink,
            0.94,
            pal.halo,
        );
        c.draw_text(
            &format!("{} / {} GB · {}%", d.used_gb, d.total_gb, d.used_pct),
            w * 0.44,
            ry + 1.0,
            w * 0.56 - 16.0,
            16.0,
            FontFamilyKind::Mono,
            8.5,
            1,
            AlignKind::Right,
            pal.sub_ink,
            0.74,
            pal.halo,
        );
        let bw = w - 32.0;
        let by = ry + 23.0;
        c.fill_rr(16.0, by, bw, 5.0, 2.5, pal.ink, 0.11);
        c.fill_rr(
            16.0,
            by,
            (bw * (f32::from(d.used_pct) / 100.0)).max(4.0),
            5.0,
            2.5,
            bar_col,
            0.94,
        );
        hits.push(HitZone::new(10.0, ry, w - 20.0, row_h, WidgetAction::OpenDrive(d.root.clone())));
    }
}

fn split_bps(bps: f64) -> (String, &'static str) {
    let mbps = bps * 8.0 / 1_000_000.0;
    if mbps >= 100.0 {
        (format!("{mbps:.0}"), "Mbps")
    } else if mbps >= 10.0 {
        (format!("{mbps:.1}"), "Mbps")
    } else if mbps >= 0.1 {
        (format!("{mbps:.2}"), "Mbps")
    } else {
        let kbps = bps * 8.0 / 1_000.0;
        (format!("{kbps:.0}"), "Kbps")
    }
}

fn render_net_speed_ping(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 16.0, data);
    let col_w = (w - 40.0) * 0.5;
    let scol = signal_col(pal);

    // DOWN column
    draw_icon_arrow_down(c, 22.0, 20.0, pal.ink, 0.88);
    c.draw_text("DOWN", 30.0, 13.0, col_w - 14.0, 14.0, FontFamilyKind::Mono, 8.0, 2, AlignKind::Left, pal.sub_ink, 0.68, false);
    let (dn_num, dn_unit) = split_bps(data.sample.net_down_bps);
    let dn_w = (dn_num.len() as f32 * 10.6 + 6.0).min(col_w - 38.0);
    c.draw_text(&dn_num, 18.0, 30.0, dn_w, 24.0, FontFamilyKind::Mono, 17.5, 3, AlignKind::Left, pal.ink, 0.98, pal.halo);
    c.draw_text(dn_unit, 18.0 + dn_w, 37.0, 38.0, 14.0, FontFamilyKind::Mono, 8.5, 1, AlignKind::Left, pal.sub_ink, 0.66, false);

    // Vertical divider
    let mid_x = w * 0.5;
    c.line(mid_x, 16.0, mid_x, 58.0, pal.ink, 0.08, 1.0);

    // UP column
    let up_x = mid_x + 12.0;
    draw_icon_arrow_up(c, up_x + 4.0, 20.0, scol, 0.90);
    c.draw_text("UP", up_x + 12.0, 13.0, col_w - 14.0, 14.0, FontFamilyKind::Mono, 8.0, 2, AlignKind::Left, pal.sub_ink, 0.68, false);
    let (up_num, up_unit) = split_bps(data.sample.net_up_bps);
    let up_w = (up_num.len() as f32 * 10.6 + 6.0).min(col_w - 38.0);
    c.draw_text(&up_num, up_x, 30.0, up_w, 24.0, FontFamilyKind::Mono, 17.5, 3, AlignKind::Left, pal.ink, 0.98, pal.halo);
    c.draw_text(up_unit, up_x + up_w, 37.0, 38.0, 14.0, FontFamilyKind::Mono, 8.5, 1, AlignKind::Left, pal.sub_ink, 0.66, false);

    // Bottom precision status strip
    c.line(18.0, 66.0, w - 18.0, 66.0, pal.ink, 0.08, 1.0);
    let (led_col, ping_txt) = match data.ping_ms {
        Some(ms) if ms <= 80 => (0xA7BFA8, format!("PING {ms} ms")),
        Some(ms) if ms <= 180 => (0xD6C3A5, format!("PING {ms} ms")),
        Some(ms) => (0xD71921, format!("PING {ms} ms")),
        None => (pal.sub_ink, "PING -- ms".into()),
    };
    c.fill_circle(21.0, 84.0, 2.4, led_col, 0.94);
    let link_txt = if data.net_info.link_mbps > 0 {
        format!("{} · {}M", data.net_info.kind.to_ascii_uppercase(), data.net_info.link_mbps)
    } else {
        data.net_info.kind.to_ascii_uppercase()
    };
    c.draw_text(&ping_txt, 29.0, 75.0, col_w, 18.0, FontFamilyKind::Mono, 9.0, 2, AlignKind::Left, pal.sub_ink, 0.80, pal.halo);
    c.draw_text(&link_txt, w - 18.0 - col_w, 75.0, col_w, 18.0, FontFamilyKind::Mono, 9.0, 2, AlignKind::Right, pal.sub_ink, 0.68, pal.halo);
    hits.push(HitZone::new(0.0, 64.0, w, h - 64.0, WidgetAction::PingRefresh));
}

fn render_hw_spec_card(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 16.0, data);
    let sp = data.hw_specs;
    let (wrgb, wa) = well_fill(pal);
    let (rrgb, ra) = well_rim(pal);
    let rows = [
        ("CPU", sp.cpu_name.clone(), format!("{}C/{}T", sp.cores, sp.threads)),
        ("GPU", sp.gpu_name.clone(), format!("{:.0} GB", sp.gpu_vram_gb.max(1.0))),
        (
            "SYS",
            format!("{:.0} GB · {}", sp.ram_total_gb, sp.os_label),
            format!("UP {}", format_uptime(data.uptime_secs)),
        ),
    ];
    let row_h = (h - 24.0) / 3.0;
    for (i, (tag, main, right)) in rows.into_iter().enumerate() {
        let ry = 12.0 + (i as f32) * row_h;
        if i > 0 {
            c.line(16.0, ry - 2.0, w - 16.0, ry - 2.0, pal.ink, 0.06, 1.0);
        }
        c.fill_rr(16.0, ry + 5.0, 34.0, 17.0, 4.5, wrgb, wa);
        c.stroke_rr(16.0, ry + 5.0, 34.0, 17.0, 4.5, rrgb, ra, 0.8);
        c.draw_text(tag, 16.0, ry + 5.0, 34.0, 17.0, FontFamilyKind::Mono, 8.0, 2, AlignKind::Center, pal.sub_ink, 0.85, false);
        c.draw_text(
            &main,
            58.0,
            ry + 3.0,
            w - 134.0,
            21.0,
            FontFamilyKind::Ui,
            10.5,
            if i == 0 { 2 } else { 1 },
            AlignKind::Left,
            pal.ink,
            if i == 0 { 0.96 } else { 0.86 },
            pal.halo,
        );
        c.draw_text(
            &right,
            w - 86.0,
            ry + 3.0,
            70.0,
            21.0,
            FontFamilyKind::Mono,
            9.0,
            1,
            AlignKind::Right,
            pal.sub_ink,
            0.70,
            false,
        );
    }
}

fn render_thermal_power_pill(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, h * 0.5, data);
    let scol = signal_col(pal);
    let cy = h * 0.5;
    let seg = (w - 28.0) / 3.0;

    // Segment 1: AC or Battery vector glyph + label
    if data.power.ac_online {
        draw_icon_bolt(c, 28.0, cy, 0.72, scol, 0.95);
        c.draw_text("AC", 38.0, 0.0, seg - 24.0, h, FontFamilyKind::Mono, 11.5, 3, AlignKind::Left, pal.ink, 0.98, pal.halo);
    } else if data.power.has_battery {
        draw_icon_battery(c, 30.0, cy, data.power.battery_pct, pal.ink, scol, 0.92);
        c.draw_text(
            &format!("{}%", data.power.battery_pct),
            44.0,
            0.0,
            seg - 30.0,
            h,
            FontFamilyKind::Mono,
            11.0,
            3,
            AlignKind::Left,
            pal.ink,
            0.96,
            pal.halo,
        );
    } else {
        draw_icon_bolt(c, 28.0, cy, 0.72, pal.sub_ink, 0.85);
        c.draw_text("DC", 38.0, 0.0, seg - 24.0, h, FontFamilyKind::Mono, 11.5, 3, AlignKind::Left, pal.ink, 0.96, pal.halo);
    }

    c.line(14.0 + seg, 14.0, 14.0 + seg, h - 14.0, pal.ink, 0.10, 1.0);

    // Segment 2: CPU clock
    let (clk_num, clk_unit) = if data.sample.cpu_ghz > 0.05 {
        (format!("{:.2}", data.sample.cpu_ghz), "GHz")
    } else {
        (format!("{:.0}%", data.sample.cpu_pct), "CPU")
    };
    c.draw_text(&clk_num, 14.0 + seg, 0.0, seg * 0.58, h, FontFamilyKind::Mono, 12.5, 3, AlignKind::Right, pal.ink, 0.96, pal.halo);
    c.draw_text(clk_unit, 18.0 + seg * 1.58, 1.0, seg * 0.40, h, FontFamilyKind::Mono, 8.5, 1, AlignKind::Left, pal.sub_ink, 0.65, false);

    c.line(14.0 + seg * 2.0, 14.0, 14.0 + seg * 2.0, h - 14.0, pal.ink, 0.10, 1.0);

    // Segment 3: Wattage or Power Plan
    let rate = match data.power.rate_watts {
        Some(wt) => format!("{wt:+.1}W"),
        None => {
            if data.power.power_saver {
                "ECO".into()
            } else {
                "BALANCED".into()
            }
        }
    };
    c.fill_circle(24.0 + seg * 2.0, cy, 2.2, scol, 0.92);
    c.draw_text(&rate, 30.0 + seg * 2.0, 0.0, seg - 18.0, h, FontFamilyKind::Mono, 10.0, 2, AlignKind::Left, pal.ink, 0.90, pal.halo);
}

fn render_display_fps_badge(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 16.0, data);
    let scol = signal_col(pal);

    c.draw_text(
        &format!("{}", data.display.hz),
        14.0,
        0.0,
        54.0,
        h,
        FontFamilyKind::Mono,
        20.5,
        3,
        AlignKind::Right,
        pal.ink,
        0.98,
        pal.halo,
    );
    c.draw_text(
        "Hz",
        70.0,
        4.0,
        22.0,
        h - 4.0,
        FontFamilyKind::Mono,
        9.5,
        1,
        AlignKind::Left,
        pal.sub_ink,
        0.64,
        false,
    );
    c.line(98.0, 14.0, 98.0, h - 14.0, pal.ink, 0.10, 1.0);
    let top = format!("{} × {}", data.display.width, data.display.height);
    let bot = if data.wallpaper_fps > 0.5 {
        format!("WP {:.0} FPS", data.wallpaper_fps)
    } else {
        match data.wallpaper_state {
            "video" => "WP LIVE".into(),
            "still" => "WP STATIC".into(),
            "desktop-tools" => "WP READY".into(),
            "idle" => "WP IDLE".into(),
            other => format!("WP {}", other.to_ascii_uppercase()),
        }
    };
    c.draw_text(&top, 110.0, 13.0, w - 122.0, 18.0, FontFamilyKind::Mono, 11.5, 2, AlignKind::Left, pal.ink, 0.96, pal.halo);
    c.fill_circle(113.0, 41.0, 2.2, scol, 0.92);
    c.draw_text(&bot, 120.0, 32.0, w - 132.0, 18.0, FontFamilyKind::Mono, 9.5, 1, AlignKind::Left, pal.sub_ink, 0.72, false);
}

// ---------- Phase 7 Zero-Slop Monochrome Widgets (#50..=#69) ----------
// Single outer surface only (or floating ink in `clear` mode).
// Hairline 0.75px dividers, crisp typography, zero nested boxes or decorative pills.

fn wrap_lines(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let max_c = max_chars.max(8);
    let preserve_empty = text.contains('\n');
    for para in text.split('\n') {
        if para.trim().is_empty() {
            if preserve_empty {
                lines.push(String::new());
                if lines.len() >= max_lines {
                    return lines;
                }
            }
            continue;
        }
        let mut cur = String::new();
        for word in para.split_whitespace() {
            if cur.is_empty() {
                cur.push_str(word);
            } else if cur.chars().count() + 1 + word.chars().count() <= max_c {
                cur.push(' ');
                cur.push_str(word);
            } else {
                lines.push(std::mem::take(&mut cur));
                if lines.len() >= max_lines {
                    return lines;
                }
                cur.push_str(word);
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
            if lines.len() >= max_lines {
                return lines;
            }
        }
    }
    if lines.is_empty() && preserve_empty {
        lines.push(String::new());
    }
    lines
}

#[allow(clippy::too_many_arguments)]
fn draw_hairline_slider(
    c: &PremulWidgetCanvas,
    x: f32,
    y: f32,
    w: f32,
    pct: u8,
    fill_rgb: u32,
    track_rgb: u32,
    dimmed: bool,
) {
    let frac = (f32::from(pct.min(100)) / 100.0).clamp(0.0, 1.0);
    c.fill_rr(x, y, w, 2.0, 1.0, track_rgb, 0.16);
    let fw = (w * frac).max(0.0);
    if fw > 0.5 {
        c.fill_rr(x, y, fw, 2.0, 1.0, fill_rgb, if dimmed { 0.34 } else { 0.94 });
    }
    c.fill_circle(x + fw, y + 1.0, 3.2, fill_rgb, if dimmed { 0.40 } else { 0.98 });
}

fn draw_widget_header(
    c: &mut PremulWidgetCanvas,
    w: f32,
    title: &str,
    right: &str,
    pal: &Palette,
    right_hover: bool,
) {
    c.draw_text(
        title,
        16.0,
        10.0,
        w * 0.58,
        16.0,
        FontFamilyKind::Mono,
        8.5,
        2,
        AlignKind::Left,
        pal.sub_ink,
        0.74,
        pal.halo,
    );
    if !right.is_empty() {
        c.draw_text(
            right,
            w * 0.45,
            10.0,
            w * 0.55 - 16.0,
            16.0,
            FontFamilyKind::Mono,
            8.0,
            if right_hover { 2 } else { 1 },
            AlignKind::Right,
            if right_hover { pal.ink } else { pal.sub_ink },
            if right_hover { 0.98 } else { 0.58 },
            pal.halo,
        );
    }
    c.line(16.0, 30.0, w - 16.0, 30.0, pal.ink, 0.10, 0.75);
}

fn render_todo_checklist(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let done_count = data.todo_items.iter().filter(|(d, _)| *d).count();
    let total = data.todo_items.len();
    let right_lbl = if done_count > 0 {
        format!("CLEAR {done_count}/{total}")
    } else {
        format!("{done_count}/{total}")
    };
    let clr_hover = done_count > 0 && pt_in_rect(data.hover_pt, w - 92.0, 4.0, 84.0, 26.0);
    draw_widget_header(c, w, "TASKS", &right_lbl, pal, clr_hover);
    if done_count > 0 {
        hits.push(HitZone::new(w - 92.0, 4.0, 84.0, 26.0, WidgetAction::TodoClearDone));
    }

    if data.todo_items.is_empty() {
        c.draw_text(
            "No tasks — edit param (a|b|c)",
            16.0,
            40.0,
            w - 32.0,
            h - 56.0,
            FontFamilyKind::Ui,
            10.5,
            1,
            AlignKind::Center,
            pal.sub_ink,
            0.56,
            pal.halo,
        );
        return;
    }

    let show = data.todo_items.len().min(5);
    let avail_h = (h - 42.0).max(40.0);
    let row_h = (avail_h / (show.max(1) as f32)).min(38.0);
    let scol = signal_col(pal);
    for (idx, (done, label)) in data.todo_items.iter().take(show).enumerate() {
        let ry = 34.0 + (idx as f32) * row_h;
        if idx > 0 {
            c.line(16.0, ry, w - 16.0, ry, pal.ink, 0.08, 0.75);
        }
        let hovered = pt_in_rect(data.hover_pt, 10.0, ry, w - 20.0, row_h);
        let cy = ry + row_h * 0.5;
        let bx = 17.0;
        let by = cy - 6.0;
        if *done {
            c.fill_rr(bx, by, 12.0, 12.0, 2.5, scol, 0.92);
            let tick_rgb = if is_light_ink(pal) { 0x0B0B0D } else { 0xF5F5F7 };
            c.stroke_polyline(
                &[
                    Vector2 { X: bx + 2.8, Y: cy + 0.1 },
                    Vector2 { X: bx + 5.1, Y: cy + 2.7 },
                    Vector2 { X: bx + 9.2, Y: cy - 2.4 },
                ],
                false,
                tick_rgb,
                0.96,
                1.4,
            );
        } else {
            c.stroke_rr(bx, by, 12.0, 12.0, 2.5, pal.ink, if hovered { 0.85 } else { 0.42 }, 1.0);
        }
        c.draw_text(
            label,
            38.0,
            ry,
            w - 54.0,
            row_h,
            FontFamilyKind::Ui,
            11.5,
            if *done { 1 } else { 2 },
            AlignKind::Left,
            if *done { pal.sub_ink } else { pal.ink },
            if *done { 0.48 } else if hovered { 1.0 } else { 0.92 },
            pal.halo,
        );
        if *done {
            let approx_w = ((label.chars().count() as f32) * 6.0).min(w - 58.0);
            c.line(38.0, cy + 0.5, 38.0 + approx_w, cy + 0.5, pal.sub_ink, 0.45, 0.9);
        }
        hits.push(HitZone::new(10.0, ry, w - 20.0, row_h, WidgetAction::TodoToggle(idx)));
    }
}

fn render_sticky_note(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    if data.note_editing {
        let done_hov = pt_in_rect(data.hover_pt, w - 64.0, 4.0, 56.0, 26.0);
        draw_widget_header(c, w, "NOTE", "DONE", pal, done_hov);
        hits.push(HitZone::new(
            w - 64.0,
            4.0,
            56.0,
            26.0,
            WidgetAction::StickyEditDone,
        ));
    } else {
        draw_widget_header(c, w, "NOTE", "", pal, false);
        let edit_hov = pt_in_rect(data.hover_pt, w - 108.0, 6.0, 44.0, 20.0);
        let paste_hov = pt_in_rect(data.hover_pt, w - 60.0, 6.0, 50.0, 20.0);
        c.fill_rr(w - 108.0, 6.0, 44.0, 20.0, 6.0, pal.ink, if edit_hov { 0.22 } else { 0.08 });
        c.draw_text("EDIT", w - 108.0, 6.0, 44.0, 20.0, FontFamilyKind::Mono, 7.2, 1, AlignKind::Center, pal.ink, if edit_hov { 1.0 } else { 0.78 }, pal.halo);
        c.fill_rr(w - 60.0, 6.0, 50.0, 20.0, 6.0, pal.ink, if paste_hov { 0.22 } else { 0.08 });
        c.draw_text("PASTE", w - 60.0, 6.0, 50.0, 20.0, FontFamilyKind::Mono, 7.2, 1, AlignKind::Center, pal.ink, if paste_hov { 1.0 } else { 0.78 }, pal.halo);
        hits.push(HitZone::new(
            w - 108.0,
            4.0,
            44.0,
            24.0,
            WidgetAction::StickyEditFocus,
        ));
        hits.push(HitZone::new(
            w - 60.0,
            4.0,
            50.0,
            24.0,
            WidgetAction::StickyPasteClipboard,
        ));
    }
    hits.push(HitZone::new(
        0.0,
        32.0,
        w,
        (h - 32.0).max(20.0),
        WidgetAction::StickyEditFocus,
    ));

    let owned_draft;
    let legacy_placeholder = "Notes · Double-click to paste from clipboard";
    let text = if data.note_editing {
        owned_draft = format!("{}|", data.note_draft);
        owned_draft.as_str()
    } else if !inst.param.trim().is_empty() && inst.param.trim() != legacy_placeholder {
        inst.param.trim()
    } else if !data.sticky_text.trim().is_empty() {
        data.sticky_text.trim()
    } else {
        "Click to write a note or quote..."
    };
    let max_chars = (((w - 32.0) / 6.1).floor() as usize).clamp(16, 44);
    let lines = wrap_lines(text, max_chars, 7);
    let mut y = 40.0;
    for line in lines {
        if y + 18.0 > h - 22.0 {
            break;
        }
        c.draw_text(
            &line,
            16.0,
            y,
            w - 32.0,
            18.0,
            FontFamilyKind::Ui,
            11.5,
            1,
            AlignKind::Left,
            pal.ink,
            0.90,
            pal.halo,
        );
        y += 19.5;
    }
    let footer = if data.note_editing {
        "TYPING · ENTER NEWLINE · ESC DONE"
    } else {
        "CLICK TO WRITE · PASTE"
    };
    c.draw_text(
        footer,
        16.0,
        h - 20.0,
        w - 32.0,
        12.0,
        FontFamilyKind::Mono,
        7.0,
        1,
        AlignKind::Left,
        pal.sub_ink,
        if data.note_editing { 0.72 } else { 0.42 },
        false,
    );
}

fn render_pomodoro_studio(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let mut ps = inst.param.split(',');
    let work_m = ps.next().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(25).clamp(1, 120);
    let brk_m = ps.next().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(5).clamp(1, 60);
    let mode_lbl = if data.pomo_is_break { "BREAK" } else { "FOCUS" };
    let cfg_lbl = format!("{work_m} / {brk_m} MIN");
    let mode_hover = pt_in_rect(data.hover_pt, 10.0, 4.0, 82.0, 26.0);
    draw_widget_header(c, w, mode_lbl, &cfg_lbl, pal, mode_hover);
    hits.push(HitZone::new(10.0, 4.0, 82.0, 26.0, WidgetAction::PomoModeToggle));

    let mm = data.pomo_remaining_s / 60;
    let ss = data.pomo_remaining_s % 60;
    let clock_str = format!("{mm:02}:{ss:02}");
    c.draw_text(
        &clock_str,
        12.0,
        34.0,
        w - 24.0,
        58.0,
        FontFamilyKind::Mono,
        42.0,
        0,
        AlignKind::Center,
        pal.ink,
        if data.pomo_running { 0.98 } else { 0.80 },
        pal.halo,
    );

    let total_s = (if data.pomo_is_break { brk_m } else { work_m }) * 60;
    let elapsed_frac = if total_s > 0 {
        (total_s.saturating_sub(data.pomo_remaining_s) as f32 / total_s as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let scol = signal_col(pal);
    let track_w = w - 32.0;
    c.fill_rr(16.0, 99.0, track_w, 2.0, 1.0, pal.ink, 0.14);
    if elapsed_frac > 0.005 {
        c.fill_rr(16.0, 99.0, track_w * elapsed_frac, 2.0, 1.0, scol, 0.94);
    }

    let third = (w - 32.0) / 3.0;
    let btn_y = 109.0;
    let labels = [
        (if data.pomo_running { "PAUSE" } else { "START" }, WidgetAction::PomoToggle),
        ("RESET", WidgetAction::PomoReset),
        ("SWITCH", WidgetAction::PomoModeToggle),
    ];
    for (idx, (lbl, act)) in labels.into_iter().enumerate() {
        let bx = 16.0 + (idx as f32) * third;
        if idx > 0 {
            c.line(bx, btn_y + 8.0, bx, btn_y + 20.0, pal.ink, 0.14, 0.75);
        }
        let hov = pt_in_rect(data.hover_pt, bx, btn_y, third, 28.0);
        c.draw_text(
            lbl,
            bx,
            btn_y,
            third,
            28.0,
            FontFamilyKind::Mono,
            8.5,
            if idx == 0 || hov { 2 } else { 1 },
            AlignKind::Center,
            if hov || idx == 0 { pal.ink } else { pal.sub_ink },
            if hov { 1.0 } else if idx == 0 { 0.92 } else { 0.64 },
            pal.halo,
        );
        hits.push(HitZone::new(bx, btn_y, third, 28.0, act));
    }
}

fn render_countdown_card(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let (label, target) = parse_countdown_param(&inst.param);
    let diff = days_until_date(target, (data.year, data.month, data.day));
    let sub = if diff > 1 {
        "DAYS LEFT"
    } else if diff == 1 {
        "DAY LEFT"
    } else if diff == 0 {
        "TODAY"
    } else if diff == -1 {
        "DAY AGO"
    } else {
        "DAYS AGO"
    };
    c.draw_text(
        &label.to_ascii_uppercase(),
        16.0,
        14.0,
        w - 32.0,
        16.0,
        FontFamilyKind::Mono,
        8.5,
        2,
        AlignKind::Left,
        pal.sub_ink,
        0.72,
        pal.halo,
    );
    let big = if diff == 0 {
        "0".to_string()
    } else {
        diff.abs().to_string()
    };
    c.draw_text(
        &big,
        14.0,
        28.0,
        w - 110.0,
        64.0,
        FontFamilyKind::Mono,
        50.0,
        0,
        AlignKind::Left,
        pal.ink,
        0.98,
        pal.halo,
    );
    c.draw_text(
        sub,
        w - 102.0,
        60.0,
        86.0,
        18.0,
        FontFamilyKind::Mono,
        8.5,
        2,
        AlignKind::Right,
        pal.sub_ink,
        0.68,
        pal.halo,
    );
    c.line(16.0, h - 30.0, w - 16.0, h - 30.0, pal.ink, 0.12, 0.75);
    c.draw_text(
        &format!("{:04}-{:02}-{:02}", target.0, target.1, target.2),
        16.0,
        h - 24.0,
        w - 32.0,
        16.0,
        FontFamilyKind::Mono,
        8.5,
        1,
        AlignKind::Left,
        pal.sub_ink,
        0.58,
        pal.halo,
    );
}

fn render_habit_streak(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    draw_widget_header(c, w, "STREAK", "7D", pal, false);
    let show = data.habit_masks.len().min(3);
    if show == 0 {
        c.draw_text(
            "Configure habits (a,b,c)",
            16.0,
            40.0,
            w - 32.0,
            h - 56.0,
            FontFamilyKind::Ui,
            10.5,
            1,
            AlignKind::Center,
            pal.sub_ink,
            0.55,
            pal.halo,
        );
        return;
    }
    let row_h = (h - 42.0) / (show as f32);
    let scol = signal_col(pal);
    for (idx, (name, mask)) in data.habit_masks.iter().take(show).enumerate() {
        let ry = 34.0 + (idx as f32) * row_h;
        if idx > 0 {
            c.line(16.0, ry, w - 16.0, ry, pal.ink, 0.08, 0.75);
        }
        let hovered = pt_in_rect(data.hover_pt, 10.0, ry, w - 20.0, row_h);
        let streak = (0..7).take_while(|b| (mask & (1 << b)) != 0).count();
        let cy = ry + row_h * 0.5;
        c.draw_text(
            name,
            16.0,
            cy - 13.0,
            w - 132.0,
            16.0,
            FontFamilyKind::Ui,
            11.0,
            2,
            AlignKind::Left,
            pal.ink,
            if hovered { 1.0 } else { 0.92 },
            pal.halo,
        );
        c.draw_text(
            &format!("{streak}d streak"),
            16.0,
            cy + 2.0,
            w - 132.0,
            13.0,
            FontFamilyKind::Mono,
            8.0,
            1,
            AlignKind::Left,
            pal.sub_ink,
            0.58,
            false,
        );
        let sq = 9.0;
        let gap = 4.5;
        let start_x = w - 16.0 - (7.0 * sq + 6.0 * gap);
        for d in 0..7 {
            let bit = 6 - d;
            let on = (mask & (1 << bit)) != 0;
            let sx = start_x + (d as f32) * (sq + gap);
            let sy = cy - sq * 0.5;
            if on {
                c.fill_rr(sx, sy, sq, sq, 1.5, scol, if bit == 0 { 0.98 } else { 0.72 });
            } else {
                c.stroke_rr(
                    sx,
                    sy,
                    sq,
                    sq,
                    1.5,
                    pal.ink,
                    if bit == 0 && hovered { 0.65 } else { 0.22 },
                    0.9,
                );
            }
        }
        hits.push(HitZone::new(10.0, ry, w - 20.0, row_h, WidgetAction::HabitToggle(idx)));
    }
}

fn render_vinyl_player(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let scol = signal_col(pal);
    let cx = 62.0;
    let cy = h * 0.5;
    let r = 45.0;

    // Minimal monochrome vinyl disc with grooves and tonearm
    c.fill_circle(cx, cy, r, 0x09090B, 0.96);
    c.stroke_circle(cx, cy, r, pal.ink, 0.22, 1.0);
    for gr in [39.0f32, 33.0, 27.0, 21.0] {
        c.stroke_circle(cx, cy, gr, pal.ink, 0.08, 0.7);
    }
    let spin_deg = if data.media.playing {
        ((data.second as f32) * 18.0 + data.media.progress * 360.0) % 360.0
    } else {
        -35.0
    };
    let sa = spin_deg * PI / 180.0;
    c.line(
        cx + sa.cos() * 14.0,
        cy + sa.sin() * 14.0,
        cx + sa.cos() * 38.0,
        cy + sa.sin() * 38.0,
        pal.ink,
        0.18,
        1.0,
    );
    c.fill_circle(cx, cy, 13.0, pal.ink, if data.media.playing { 0.92 } else { 0.26 });
    c.fill_circle(cx, cy, 3.0, 0x09090B, 1.0);

    // Hairline tonearm
    let pivot_x = cx + 44.0;
    let pivot_y = cy - 42.0;
    let (tip_x, tip_y) = if data.media.playing {
        (cx + 25.0, cy + 12.0)
    } else {
        (cx + 42.0, cy + 20.0)
    };
    c.fill_circle(pivot_x, pivot_y, 2.8, pal.ink, 0.78);
    c.line(pivot_x, pivot_y, tip_x, tip_y, pal.ink, 0.72, 1.3);

    let tx = 122.0;
    let tw = (w - tx - 16.0).max(80.0);
    let title = if data.media.active && !data.media.title.is_empty() {
        data.media.title.as_str()
    } else if !inst.param.trim().is_empty() {
        inst.param.trim()
    } else {
        "No Track"
    };
    let artist = if data.media.active && !data.media.artist.is_empty() {
        data.media.artist.as_str()
    } else if data.media.playing {
        "PLAYING"
    } else {
        "STANDBY"
    };
    c.draw_text(
        title,
        tx,
        24.0,
        tw,
        20.0,
        FontFamilyKind::Ui,
        12.5,
        2,
        AlignKind::Left,
        pal.ink,
        0.96,
        pal.halo,
    );
    c.draw_text(
        artist,
        tx,
        44.0,
        tw,
        16.0,
        FontFamilyKind::Ui,
        9.5,
        1,
        AlignKind::Left,
        pal.sub_ink,
        0.68,
        false,
    );
    c.fill_rr(tx, 70.0, tw, 1.5, 0.75, pal.ink, 0.16);
    let pw = (tw * data.media.progress.clamp(0.0, 1.0)).max(0.0);
    if pw > 0.5 {
        c.fill_rr(tx, 70.0, pw, 1.5, 0.75, scol, 0.94);
    }

    // Minimal vector transport glyphs (no inner circles/pills)
    let by = 98.0;
    let controls = [
        (tx + 14.0, 0, WidgetAction::MediaPrev),
        (tx + 50.0, 1, WidgetAction::MediaPlayPause),
        (tx + 86.0, 2, WidgetAction::MediaNext),
    ];
    for (bcx, kind, act) in controls {
        let hov = pt_in_rect(data.hover_pt, bcx - 14.0, by - 14.0, 28.0, 28.0);
        let a = if hov { 1.0 } else { 0.80 };
        match kind {
            0 => draw_icon_prev(c, bcx, by, pal.ink, a),
            1 => {
                if data.media.playing {
                    draw_icon_pause(c, bcx, by, pal.ink, a);
                } else {
                    draw_icon_play(c, bcx, by, pal.ink, a);
                }
            }
            _ => draw_icon_next(c, bcx, by, pal.ink, a),
        }
        hits.push(HitZone::new(bcx - 14.0, by - 14.0, 28.0, 28.0, act));
    }
}

fn render_lyrics_card(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    let surf = inst.effective_surface();
    if surf == "clear" {
        if !data.effective_locked {
            c.fill_rr(0.5, 0.5, w - 1.0, h - 1.0, 14.0, 0x000000, 1.5 / 255.0);
            if data.is_hovered || data.is_dragging {
                c.stroke_rr(0.5, 0.5, w - 1.0, h - 1.0, 14.0, 0xFFFFFF, 0.36, 1.0);
            }
        }
    } else {
        draw_surface(c, inst, w, h, 14.0, data);
    }
    let dur_s = if data.media.duration_exact_sec > 0.0 {
        data.media.duration_exact_sec as f32
    } else if data.media.duration_sec > 0 {
        data.media.duration_sec as f32
    } else {
        210.0
    };
    let elapsed_s = data.media.progress.clamp(0.0, 1.0) * dur_s;
    let (prev, cur, next) = if !data.lyrics_lines.is_empty() {
        active_lrc_window(data.lyrics_lines, elapsed_s)
    } else if data.media.active && !data.media.title.is_empty() {
        ("", data.media.title.as_str(), "Synced lyrics pending")
    } else {
        ("", "Play music for live lyrics", "lrclib.net · monochrome view")
    };
    c.draw_text(
        prev,
        16.0,
        24.0,
        w - 32.0,
        22.0,
        FontFamilyKind::Ui,
        10.5,
        1,
        AlignKind::Center,
        pal.sub_ink,
        0.34,
        pal.halo,
    );
    c.draw_text(
        cur,
        14.0,
        52.0,
        w - 28.0,
        30.0,
        FontFamilyKind::Ui,
        14.0,
        2,
        AlignKind::Center,
        pal.ink,
        0.98,
        pal.halo,
    );
    c.draw_text(
        next,
        16.0,
        88.0,
        w - 32.0,
        22.0,
        FontFamilyKind::Ui,
        10.5,
        1,
        AlignKind::Center,
        pal.sub_ink,
        0.40,
        pal.halo,
    );
    c.line(w * 0.5 - 24.0, h - 28.0, w * 0.5 + 24.0, h - 28.0, pal.ink, 0.16, 0.75);
    let meta = if data.media.active && !data.media.artist.is_empty() {
        format!("{} · {}", data.media.title, data.media.artist)
    } else {
        "LYRICS".into()
    };
    c.draw_text(
        &meta,
        16.0,
        h - 22.0,
        w - 32.0,
        14.0,
        FontFamilyKind::Mono,
        7.5,
        1,
        AlignKind::Center,
        pal.sub_ink,
        0.52,
        pal.halo,
    );
}

fn render_app_mixer(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let max_apps = inst.param.trim().parse::<usize>().unwrap_or(4).clamp(1, 6);
    draw_widget_header(c, w, "MIXER", &format!("{}", data.app_sessions.len().min(max_apps)), pal, false);

    if data.app_sessions.is_empty() {
        c.draw_text(
            "No active audio sessions",
            16.0,
            40.0,
            w - 32.0,
            h - 56.0,
            FontFamilyKind::Ui,
            10.5,
            1,
            AlignKind::Center,
            pal.sub_ink,
            0.55,
            pal.halo,
        );
        return;
    }

    let show = data.app_sessions.len().min(max_apps);
    let row_h = ((h - 42.0) / (show as f32)).min(39.0);
    let scol = signal_col(pal);
    for (idx, sess) in data.app_sessions.iter().take(show).enumerate() {
        let ry = 34.0 + (idx as f32) * row_h;
        if idx > 0 {
            c.line(16.0, ry, w - 16.0, ry, pal.ink, 0.08, 0.75);
        }
        let name_hov = pt_in_rect(data.hover_pt, 12.0, ry + 2.0, w - 82.0, row_h * 0.52);
        c.draw_text(
            &sess.name,
            16.0,
            ry + 4.0,
            w - 86.0,
            16.0,
            FontFamilyKind::Ui,
            10.5,
            2,
            AlignKind::Left,
            if sess.muted { pal.sub_ink } else { pal.ink },
            if sess.muted { 0.52 } else if name_hov { 1.0 } else { 0.92 },
            pal.halo,
        );
        let pct_str = if sess.muted {
            "MUTE".into()
        } else {
            format!("{}%", sess.volume_pct)
        };
        c.draw_text(
            &pct_str,
            w - 70.0,
            ry + 4.0,
            54.0,
            16.0,
            FontFamilyKind::Mono,
            9.0,
            1,
            AlignKind::Right,
            pal.sub_ink,
            if sess.muted { 0.48 } else { 0.78 },
            pal.halo,
        );
        hits.push(HitZone::new(
            12.0,
            ry + 1.0,
            w - 24.0,
            18.0,
            WidgetAction::AppMixerToggleMute(sess.pid),
        ));
        let sy = ry + row_h - 11.0;
        draw_hairline_slider(c, 16.0, sy, w - 32.0, sess.volume_pct, scol, pal.ink, sess.muted);
        hits.push(HitZone::new(
            16.0,
            sy - 8.0,
            w - 32.0,
            18.0,
            WidgetAction::AppMixerSetVol(sess.pid, sess.volume_pct),
        ));
    }
}

fn render_audio_switcher(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let max_dev = inst.param.trim().parse::<usize>().unwrap_or(4).clamp(1, 5);
    draw_widget_header(
        c,
        w,
        "OUTPUT",
        &format!("{}", data.audio_outputs.len().min(max_dev)),
        pal,
        false,
    );
    if data.audio_outputs.is_empty() {
        c.draw_text(
            "No audio devices found",
            16.0,
            40.0,
            w - 32.0,
            h - 56.0,
            FontFamilyKind::Ui,
            10.5,
            1,
            AlignKind::Center,
            pal.sub_ink,
            0.55,
            pal.halo,
        );
        return;
    }
    let show = data.audio_outputs.len().min(max_dev);
    let row_h = ((h - 40.0) / (show as f32)).min(28.0);
    let scol = signal_col(pal);
    for (idx, dev) in data.audio_outputs.iter().take(show).enumerate() {
        let ry = 33.0 + (idx as f32) * row_h;
        if idx > 0 {
            c.line(16.0, ry, w - 16.0, ry, pal.ink, 0.08, 0.75);
        }
        let hov = pt_in_rect(data.hover_pt, 10.0, ry, w - 20.0, row_h);
        if dev.is_default {
            c.fill_circle(20.0, ry + row_h * 0.5, 2.6, scol, 0.96);
        }
        c.draw_text(
            &dev.name,
            30.0,
            ry,
            w - 94.0,
            row_h,
            FontFamilyKind::Ui,
            10.5,
            if dev.is_default { 2 } else { 1 },
            AlignKind::Left,
            if dev.is_default || hov { pal.ink } else { pal.sub_ink },
            if dev.is_default { 0.98 } else if hov { 0.92 } else { 0.70 },
            pal.halo,
        );
        if dev.is_default {
            c.draw_text(
                "ACTIVE",
                w - 64.0,
                ry,
                48.0,
                row_h,
                FontFamilyKind::Mono,
                7.5,
                2,
                AlignKind::Right,
                scol,
                0.86,
                pal.halo,
            );
        }
        hits.push(HitZone::new(
            10.0,
            ry,
            w - 20.0,
            row_h,
            WidgetAction::AudioSwitchOutput(dev.id.clone()),
        ));
    }
}

fn render_binary_clock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let is_12h = litewall_core::widgets::parse_is_12h_param(&inst.param);
    let disp_h = if is_12h {
        match data.hour24 % 12 {
            0 => 12,
            n => n,
        }
    } else {
        data.hour24
    };
    let hint = format!("{disp_h:02}:{:02}:{:02}", data.minute, data.second);
    draw_widget_header(c, w, "BCD", &hint, pal, false);
    let cols = bcd_clock_columns(disp_h as u8, data.minute as u8, data.second as u8);
    let scol = signal_col(pal);
    let group_gap = 14.0;
    let col_step = 24.0;
    let total_w = 5.0 * col_step + 2.0 * group_gap;
    let start_x = (w - total_w) * 0.5;
    let start_y = 48.0;
    let row_step = 18.0;

    for (ci, &val) in cols.iter().enumerate() {
        let g = (ci / 2) as f32;
        let cx = start_x + (ci as f32) * col_step + g * group_gap;
        for row in 0..4 {
            let bit = 3 - row;
            let on = (val & (1 << bit)) != 0;
            let cy = start_y + (row as f32) * row_step;
            if on {
                c.fill_circle(cx, cy, 5.2, scol, 0.96);
            } else {
                c.stroke_circle(cx, cy, 4.8, pal.ink, 0.18, 1.0);
            }
        }
    }
    let grp_labels = ["H", "M", "S"];
    for (gi, lbl) in grp_labels.iter().enumerate() {
        let gx = start_x + (gi as f32) * (2.0 * col_step + group_gap) + col_step * 0.5;
        c.draw_text(
            lbl,
            gx - 12.0,
            h - 19.0,
            24.0,
            12.0,
            FontFamilyKind::Mono,
            7.5,
            1,
            AlignKind::Center,
            pal.sub_ink,
            0.46,
            false,
        );
    }
}

fn render_life_progress(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let sub = if inst.param.trim().is_empty() {
        "PROGRESS"
    } else {
        inst.param.trim()
    };
    draw_widget_header(c, w, &format!("{}", data.year), sub, pal, false);
    let (yp, mp, wp, dp) =
        year_month_day_progress(data.year, data.month, data.day, data.hour24, data.minute);
    let rows = [("YEAR", yp), ("MONTH", mp), ("WEEK", wp), ("DAY", dp)];
    let scol = signal_col(pal);
    let row_h = (h - 42.0) / 4.0;
    for (idx, (lbl, pct)) in rows.into_iter().enumerate() {
        let ry = 36.0 + (idx as f32) * row_h;
        c.draw_text(
            lbl,
            16.0,
            ry,
            72.0,
            14.0,
            FontFamilyKind::Mono,
            8.5,
            2,
            AlignKind::Left,
            pal.sub_ink,
            0.76,
            pal.halo,
        );
        c.draw_text(
            &format!("{pct:.1}%"),
            w - 76.0,
            ry,
            60.0,
            14.0,
            FontFamilyKind::Mono,
            9.0,
            2,
            AlignKind::Right,
            pal.ink,
            0.94,
            pal.halo,
        );
        let tw = w - 32.0;
        let ty = ry + 19.0;
        c.fill_rr(16.0, ty, tw, 2.0, 1.0, pal.ink, 0.14);
        let fw = (tw * (pct / 100.0).clamp(0.0, 1.0)).max(1.0);
        c.fill_rr(16.0, ty, fw, 2.0, 1.0, scol, 0.94);
    }
}

fn render_sun_moon_arc(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let (lat, lon, city) = match parse_sun_moon_param(&inst.param) {
        SunMoonParam::Coords { lat, lon, label } => {
            (lat, lon, label.unwrap_or_else(|| "LOCAL".into()))
        }
        SunMoonParam::Auto => {
            if let Some(wd) = data.weather {
                let c_label = if wd.city.trim().is_empty() {
                    "LOCAL".to_string()
                } else {
                    wd.city.trim().to_string()
                };
                (wd.lat.unwrap_or(0.0), wd.lon.unwrap_or(0.0), c_label)
            } else {
                (0.0, 0.0, "LOCAL".into())
            }
        }
        SunMoonParam::City(ref req_city) => {
            if let Some(wd) = data.weather {
                let c_label = if wd.city.trim().is_empty() {
                    req_city.clone()
                } else {
                    wd.city.trim().to_string()
                };
                (wd.lat.unwrap_or(0.0), wd.lon.unwrap_or(0.0), c_label)
            } else {
                (0.0, 0.0, req_city.clone())
            }
        }
    };
    let local_h = f64::from(data.hour24) + f64::from(data.minute) / 60.0;
    let (sun_t, moon_illum, moon_label) =
        solar_lunar_snapshot(lat, lon, data.year, data.month, data.day, local_h);

    let scol = signal_col(pal);
    let cx = w * 0.5;
    let horizon_y = 98.0;
    let r = 64.0;
    c.line(22.0, horizon_y, w - 22.0, horizon_y, pal.ink, 0.18, 0.75);
    c.draw_arc(cx, horizon_y, r, 270.0, 180.0, pal.ink, 0.18, 1.1);
    let sweep = (sun_t * 180.0).clamp(2.0, 178.0);
    c.draw_arc(cx, horizon_y, r, 270.0, sweep, scol, 0.92, 1.8);
    let ang = PI + sun_t * PI;
    let sx = cx + ang.cos() * r;
    let sy = horizon_y + ang.sin() * r;
    c.fill_circle(sx, sy, 8.0, scol, 0.16);
    c.fill_circle(sx, sy, 4.2, scol, 0.98);

    c.draw_text(
        &city.to_ascii_uppercase(),
        18.0,
        horizon_y + 16.0,
        w * 0.45,
        16.0,
        FontFamilyKind::Mono,
        8.5,
        2,
        AlignKind::Left,
        pal.ink,
        0.92,
        pal.halo,
    );
    c.draw_text(
        &format!("{:02}:{:02}", data.hour24, data.minute),
        18.0,
        horizon_y + 32.0,
        w * 0.4,
        14.0,
        FontFamilyKind::Mono,
        8.0,
        1,
        AlignKind::Left,
        pal.sub_ink,
        0.60,
        pal.halo,
    );

    draw_crescent_moon(c, w - 26.0, horizon_y + 24.0, 6.0, pal.ink, 0.85);
    c.draw_text(
        moon_label,
        w * 0.42,
        horizon_y + 16.0,
        w * 0.58 - 40.0,
        16.0,
        FontFamilyKind::Mono,
        7.5,
        2,
        AlignKind::Right,
        pal.sub_ink,
        0.74,
        pal.halo,
    );
    c.draw_text(
        &format!("{:.0}% ILLUM", moon_illum * 100.0),
        w * 0.42,
        horizon_y + 32.0,
        w * 0.58 - 40.0,
        14.0,
        FontFamilyKind::Mono,
        7.5,
        1,
        AlignKind::Right,
        pal.sub_ink,
        0.54,
        pal.halo,
    );
}

fn render_quote_banner(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let edit_hov = pt_in_rect(data.hover_pt, w - 58.0, 6.0, 50.0, 22.0);
    let btn_lbl = if data.note_editing { "DONE" } else { "EDIT" };
    c.fill_rr(
        w - 58.0,
        6.0,
        50.0,
        20.0,
        6.0,
        pal.ink,
        if edit_hov || data.note_editing { 0.22 } else { 0.08 },
    );
    c.draw_text(
        btn_lbl,
        w - 58.0,
        6.0,
        50.0,
        20.0,
        FontFamilyKind::Mono,
        7.2,
        1,
        AlignKind::Center,
        pal.ink,
        if edit_hov || data.note_editing { 1.0 } else { 0.72 },
        pal.halo,
    );

    let (quote_owned, author_owned);
    let (quote, author) = if data.note_editing {
        quote_owned = format!("{}|", data.note_draft);
        author_owned = "TYPING QUOTE · ENTER TO SAVE · ESC DONE".to_string();
        (quote_owned.as_str(), author_owned.as_str())
    } else if !inst.param.trim().is_empty() {
        let (q, a) = parse_quote_entry(&inst.param, data.quote_index);
        quote_owned = q;
        author_owned = a;
        (quote_owned.as_str(), author_owned.as_str())
    } else {
        CURATED_MINIMAL_QUOTES[data.quote_index % CURATED_MINIMAL_QUOTES.len()]
    };
    let hov = pt_in_rect(data.hover_pt, 0.0, 0.0, w, h);
    c.line(
        18.0,
        18.0,
        42.0,
        18.0,
        pal.ink,
        if hov || data.note_editing { 0.88 } else { 0.42 },
        1.2,
    );
    let max_chars = (((w - 36.0) / 6.8).floor() as usize).clamp(20, 46);
    let lines = wrap_lines(quote, max_chars, 3);
    let mut y = 26.0;
    for line in lines {
        c.draw_text(
            &line,
            18.0,
            y,
            w - 36.0,
            19.0,
            FontFamilyKind::Serif,
            13.0,
            1,
            AlignKind::Left,
            pal.ink,
            if hov || data.note_editing { 1.0 } else { 0.94 },
            pal.halo,
        );
        y += 19.0;
    }
    let foot = if data.note_editing {
        author.to_string()
    } else {
        format!("— {}", author.to_ascii_uppercase())
    };
    c.draw_text(
        &foot,
        18.0,
        h - 24.0,
        w - 36.0,
        14.0,
        FontFamilyKind::Mono,
        7.0,
        1,
        AlignKind::Left,
        pal.sub_ink,
        if data.note_editing { 0.72 } else { 0.60 },
        pal.halo,
    );
    if data.note_editing {
        hits.push(HitZone::new(0.0, 0.0, w, h, WidgetAction::QuoteEditFocus));
        hits.push(HitZone::new(
            w - 58.0,
            6.0,
            50.0,
            22.0,
            WidgetAction::QuoteEditDone,
        ));
    } else {
        hits.push(HitZone::new(0.0, 0.0, w, h, WidgetAction::QuoteCycle));
        hits.push(HitZone::new(
            w - 58.0,
            6.0,
            50.0,
            22.0,
            WidgetAction::QuoteEditFocus,
        ));
    }
}

fn render_clipboard_vault(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let max_clips = inst.param.trim().parse::<usize>().unwrap_or(5).clamp(1, 6);
    let show_mask_btn = !data.clips.is_empty();
    let right_lbl = if data.clip_copied_flash {
        "COPIED".into()
    } else if show_mask_btn {
        if data.clip_masked {
            "SHOW".into()
        } else {
            "HIDE".into()
        }
    } else {
        format!("{}", data.clips.len().min(max_clips))
    };
    let mask_hov = show_mask_btn && pt_in_rect(data.hover_pt, w - 64.0, 4.0, 50.0, 26.0);
    let pause_lbl = if data.clip_paused { "PAUSED" } else { "PAUSE" };
    let pause_x = w - if show_mask_btn { 118.0 } else { 64.0 };
    let pause_hov = pt_in_rect(data.hover_pt, pause_x, 4.0, 52.0, 26.0);
    draw_widget_header(
        c,
        w,
        "CLIPBOARD",
        &right_lbl,
        pal,
        data.clip_copied_flash || mask_hov,
    );
    if show_mask_btn {
        hits.push(HitZone::new(
            w - 64.0,
            4.0,
            50.0,
            26.0,
            WidgetAction::ClipToggleMask,
        ));
    }
    c.draw_text(
        pause_lbl,
        pause_x,
        10.0,
        52.0,
        14.0,
        FontFamilyKind::Mono,
        7.5,
        1,
        AlignKind::Right,
        pal.sub_ink,
        if data.clip_paused || pause_hov { 0.92 } else { 0.45 },
        false,
    );
    hits.push(HitZone::new(
        pause_x,
        4.0,
        52.0,
        26.0,
        WidgetAction::ClipTogglePause,
    ));
    if data.clips.is_empty() {
        c.draw_text(
            if data.clip_paused {
                "Clipboard capture paused"
            } else {
                "Copy text to populate vault"
            },
            16.0,
            40.0,
            w - 32.0,
            h - 56.0,
            FontFamilyKind::Ui,
            10.5,
            1,
            AlignKind::Center,
            pal.sub_ink,
            0.55,
            pal.halo,
        );
        return;
    }
    let show = data.clips.len().min(max_clips);
    let row_h = ((h - 40.0) / (show as f32)).min(29.0);
    for (idx, clip) in data.clips.iter().take(show).enumerate() {
        let ry = 33.0 + (idx as f32) * row_h;
        if idx > 0 {
            c.line(16.0, ry, w - 16.0, ry, pal.ink, 0.08, 0.75);
        }
        let hov = pt_in_rect(data.hover_pt, 10.0, ry, w - 20.0, row_h);
        c.draw_text(
            &format!("{:02}", idx + 1),
            16.0,
            ry,
            22.0,
            row_h,
            FontFamilyKind::Mono,
            8.0,
            1,
            AlignKind::Left,
            pal.sub_ink,
            if hov { 0.90 } else { 0.48 },
            false,
        );
        let shown_clip = if data.clip_masked {
            crate::widget_providers_v4::CLIP_MASK
        } else {
            clip.as_str()
        };
        c.draw_text(
            shown_clip,
            40.0,
            ry,
            w - 56.0,
            row_h,
            FontFamilyKind::Ui,
            10.5,
            if hov { 2 } else { 1 },
            AlignKind::Left,
            pal.ink,
            if hov { 1.0 } else { 0.86 },
            pal.halo,
        );
        hits.push(HitZone::new(10.0, ry, w - 20.0, row_h, WidgetAction::ClipCopy(idx)));
    }
}

fn render_process_monitor(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let sort_ram = inst.param.trim().eq_ignore_ascii_case("ram");
    let sort_lbl = if sort_ram { "SORT: RAM" } else { "SORT: CPU" };
    let sort_hov = pt_in_rect(data.hover_pt, w - 92.0, 4.0, 84.0, 26.0);
    draw_widget_header(c, w, "PROCESSES", sort_lbl, pal, sort_hov);
    hits.push(HitZone::new(w - 92.0, 4.0, 84.0, 26.0, WidgetAction::ProcToggleSort));

    if data.processes.is_empty() {
        c.draw_text(
            "Sampling processes…",
            16.0,
            40.0,
            w - 32.0,
            h - 56.0,
            FontFamilyKind::Mono,
            9.5,
            1,
            AlignKind::Center,
            pal.sub_ink,
            0.55,
            false,
        );
        return;
    }

    let show = data.processes.len().min(4);
    let row_h = ((h - 42.0) / (show as f32)).min(34.0);
    let scol = signal_col(pal);
    let max_ram = data.processes.iter().map(|p| p.ram_mb).max().unwrap_or(512).max(64) as f32;
    for (idx, p) in data.processes.iter().take(show).enumerate() {
        let ry = 35.0 + (idx as f32) * row_h;
        if idx > 0 {
            c.line(16.0, ry, w - 16.0, ry, pal.ink, 0.08, 0.75);
        }
        c.draw_text(
            &p.name,
            16.0,
            ry + 2.0,
            w - 134.0,
            row_h - 6.0,
            FontFamilyKind::Ui,
            10.5,
            2,
            AlignKind::Left,
            pal.ink,
            0.92,
            pal.halo,
        );
        c.draw_text(
            &format!("{:.1}%", p.cpu_pct),
            w - 118.0,
            ry + 2.0,
            50.0,
            row_h - 6.0,
            FontFamilyKind::Mono,
            9.0,
            1,
            AlignKind::Right,
            if sort_ram { pal.sub_ink } else { pal.ink },
            if sort_ram { 0.65 } else { 0.94 },
            false,
        );
        c.draw_text(
            &format!("{}M", p.ram_mb),
            w - 66.0,
            ry + 2.0,
            50.0,
            row_h - 6.0,
            FontFamilyKind::Mono,
            9.0,
            1,
            AlignKind::Right,
            if sort_ram { pal.ink } else { pal.sub_ink },
            if sort_ram { 0.94 } else { 0.65 },
            false,
        );
        let frac = if sort_ram {
            (p.ram_mb as f32 / max_ram).clamp(0.02, 1.0)
        } else {
            (p.cpu_pct / 50.0).clamp(0.02, 1.0)
        };
        c.fill_rr(16.0, ry + row_h - 3.0, (w - 32.0) * frac, 1.3, 0.5, scol, 0.65);
    }
}

fn render_github_heatmap(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let user = if inst.param.trim().is_empty() {
        "HM-dev3"
    } else {
        inst.param.trim()
    };
    let ref_hov = pt_in_rect(data.hover_pt, w - 78.0, 4.0, 70.0, 26.0);
    draw_widget_header(
        c,
        w,
        &user.to_ascii_uppercase(),
        if data.github_cells.is_empty() { "SYNC" } else { "REFRESH" },
        pal,
        ref_hov,
    );
    hits.push(HitZone::new(w - 78.0, 4.0, 70.0, 26.0, WidgetAction::GithubRefresh));

    let cols = 26usize;
    let rows = 7usize;
    let cell = 7.4;
    let gap = 2.6;
    let grid_w = (cols as f32) * cell + ((cols - 1) as f32) * gap;
    let ox = (w - grid_w) * 0.5;
    let oy = 40.0;
    let need = cols * rows;
    let start_idx = data.github_cells.len().saturating_sub(need);
    let slice = &data.github_cells[start_idx..];
    let alphas = [0.07f32, 0.24, 0.46, 0.72, 0.96];
    let scol = signal_col(pal);

    for col in 0..cols {
        for row in 0..rows {
            let idx = col * rows + row;
            let lvl = slice.get(idx).copied().unwrap_or(0).min(4) as usize;
            let cx = ox + (col as f32) * (cell + gap);
            let cy = oy + (row as f32) * (cell + gap);
            c.fill_rr(cx, cy, cell, cell, 1.2, scol, alphas[lvl]);
        }
    }
    let lx = w - 16.0 - 5.0 * 9.0;
    c.draw_text("LESS", lx - 32.0, h - 20.0, 28.0, 12.0, FontFamilyKind::Mono, 6.8, 1, AlignKind::Right, pal.sub_ink, 0.46, false);
    for (i, &a) in alphas.iter().enumerate() {
        c.fill_rr(lx + (i as f32) * 8.5, h - 17.5, 6.0, 6.0, 1.0, scol, a);
    }
    c.draw_text("MORE", 16.0, h - 20.0, 100.0, 12.0, FontFamilyKind::Mono, 6.8, 1, AlignKind::Left, pal.sub_ink, 0.46, false);
}

fn render_cpu_core_grid(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let cores = data.cpu_cores;
    let avg = if cores.is_empty() {
        data.sample.cpu_pct
    } else {
        cores.iter().sum::<f32>() / (cores.len() as f32)
    };
    let title = if inst.param.trim().is_empty() {
        "CORES"
    } else {
        inst.param.trim()
    };
    draw_widget_header(
        c,
        w,
        title,
        &format!("{}T · {avg:.0}%", cores.len()),
        pal,
        false,
    );
    if cores.is_empty() {
        c.draw_text(
            "Sampling cores…",
            16.0,
            40.0,
            w - 32.0,
            h - 56.0,
            FontFamilyKind::Mono,
            9.5,
            1,
            AlignKind::Center,
            pal.sub_ink,
            0.55,
            false,
        );
        return;
    }

    let scol = signal_col(pal);
    let inner_w = w - 32.0;
    let rows = if cores.len() > 16 { 2usize } else { 1usize };
    let per_row = cores.len().div_ceil(rows);
    let row_gap = 12.0;
    let bar_zone_h = ((h - 46.0 - if rows == 2 { row_gap } else { 0.0 }) / (rows as f32)).max(24.0);

    for r in 0..rows {
        let slice_start = r * per_row;
        let slice_end = (slice_start + per_row).min(cores.len());
        let cnt = slice_end - slice_start;
        if cnt == 0 {
            continue;
        }
        let step = inner_w / (cnt as f32);
        let bw = (step * 0.64).clamp(3.0, 14.0);
        let base_y = 38.0 + (r as f32) * (bar_zone_h + row_gap) + bar_zone_h;
        c.line(16.0, base_y, w - 16.0, base_y, pal.ink, 0.14, 0.75);
        for (i, &pct) in cores[slice_start..slice_end].iter().enumerate() {
            let bx = 16.0 + (i as f32) * step + (step - bw) * 0.5;
            c.fill_rr(bx, base_y - bar_zone_h, bw, bar_zone_h - 1.0, 1.0, pal.ink, 0.07);
            let bh = ((pct.clamp(2.0, 100.0) / 100.0) * (bar_zone_h - 1.0)).max(2.0);
            c.fill_rr(
                bx,
                base_y - bh,
                bw,
                bh,
                1.0,
                scol,
                (0.32 + (pct / 100.0) * 0.66).clamp(0.30, 0.98),
            );
        }
    }
}

fn render_folder_drawer(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let hdr_hov = pt_in_rect(data.hover_pt, 10.0, 4.0, w - 20.0, 26.0);
    let title = if data.drawer_title.trim().is_empty() {
        "DOWNLOADS".to_string()
    } else {
        data.drawer_title.to_ascii_uppercase()
    };
    draw_widget_header(c, w, &title, "OPEN", pal, hdr_hov);
    hits.push(HitZone::new(10.0, 4.0, w - 20.0, 26.0, WidgetAction::DrawerOpenHeader));

    if data.drawer_items.is_empty() {
        c.draw_text(
            "Folder is empty",
            16.0,
            40.0,
            w - 32.0,
            h - 56.0,
            FontFamilyKind::Ui,
            10.5,
            1,
            AlignKind::Center,
            pal.sub_ink,
            0.55,
            pal.halo,
        );
        return;
    }

    let show = data.drawer_items.len().min(5);
    let row_h = ((h - 40.0) / (show as f32)).min(29.0);
    for (idx, it) in data.drawer_items.iter().take(show).enumerate() {
        let ry = 33.0 + (idx as f32) * row_h;
        if idx > 0 {
            c.line(16.0, ry, w - 16.0, ry, pal.ink, 0.08, 0.75);
        }
        let hov = pt_in_rect(data.hover_pt, 10.0, ry, w - 20.0, row_h);
        let cy = ry + row_h * 0.5;
        if it.is_dir {
            c.stroke_rr(17.0, cy - 3.5, 7.0, 6.5, 1.0, pal.ink, if hov { 0.96 } else { 0.60 }, 1.0);
        } else {
            c.fill_circle(20.5, cy, 2.0, pal.sub_ink, if hov { 0.96 } else { 0.62 });
        }
        c.draw_text(
            &it.name,
            32.0,
            ry,
            w - 48.0,
            row_h,
            FontFamilyKind::Ui,
            10.5,
            if hov { 2 } else { 1 },
            AlignKind::Left,
            pal.ink,
            if hov { 1.0 } else { 0.88 },
            pal.halo,
        );
        hits.push(HitZone::new(10.0, ry, w - 20.0, row_h, WidgetAction::DrawerOpenItem(idx)));
    }
}

fn render_ambient_mixer(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let (rain, brown, wind) = data.ambient_levels;
    let any_on = rain > 0 || brown > 0 || wind > 0;
    let mute_hov = any_on && pt_in_rect(data.hover_pt, w - 82.0, 4.0, 74.0, 26.0);
    draw_widget_header(
        c,
        w,
        "AMBIENT",
        if any_on { "MUTE ALL" } else { "IDLE" },
        pal,
        mute_hov,
    );
    if any_on {
        hits.push(HitZone::new(w - 82.0, 4.0, 74.0, 26.0, WidgetAction::AmbientMuteAll));
    }
    let scol = signal_col(pal);
    let channels = [
        ("RAIN", rain, (1, 0, 0)),
        ("BROWN", brown, (0, 1, 0)),
        ("WIND", wind, (0, 0, 1)),
    ];
    let row_h = (h - 42.0) / 3.0;
    for (idx, (lbl, pct, mask)) in channels.into_iter().enumerate() {
        let ry = 35.0 + (idx as f32) * row_h;
        if idx > 0 {
            c.line(16.0, ry, w - 16.0, ry, pal.ink, 0.08, 0.75);
        }
        c.draw_text(
            lbl,
            16.0,
            ry + 4.0,
            120.0,
            14.0,
            FontFamilyKind::Mono,
            8.5,
            2,
            AlignKind::Left,
            if pct > 0 { pal.ink } else { pal.sub_ink },
            if pct > 0 { 0.94 } else { 0.62 },
            pal.halo,
        );
        c.draw_text(
            &format!("{pct}%"),
            w - 64.0,
            ry + 4.0,
            48.0,
            14.0,
            FontFamilyKind::Mono,
            8.5,
            1,
            AlignKind::Right,
            pal.sub_ink,
            if pct > 0 { 0.88 } else { 0.50 },
            false,
        );
        let sy = ry + row_h - 11.0;
        draw_hairline_slider(c, 16.0, sy, w - 32.0, pct, scol, pal.ink, pct == 0);
        hits.push(HitZone::new(
            16.0,
            sy - 9.0,
            w - 32.0,
            19.0,
            WidgetAction::AmbientSet(mask.0, mask.1, mask.2),
        ));
    }
}

fn render_currency_board(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 14.0, data);
    let base = inst
        .param
        .split_once(':')
        .map(|(b, _)| b.trim())
        .filter(|b| !b.is_empty())
        .unwrap_or("USD")
        .to_ascii_uppercase();
    let ref_hov = pt_in_rect(data.hover_pt, w - 76.0, 4.0, 68.0, 26.0);
    draw_widget_header(c, w, &format!("FX · {base}"), "REFRESH", pal, ref_hov);
    hits.push(HitZone::new(w - 76.0, 4.0, 68.0, 26.0, WidgetAction::FxRefresh));

    if data.fx_rates.is_empty() {
        c.draw_text(
            "Fetching rates…",
            16.0,
            40.0,
            w - 32.0,
            h - 56.0,
            FontFamilyKind::Mono,
            9.5,
            1,
            AlignKind::Center,
            pal.sub_ink,
            0.55,
            false,
        );
        return;
    }

    let show = data.fx_rates.len().min(4);
    let row_h = ((h - 40.0) / (show as f32)).min(30.0);
    for (idx, (sym, rate)) in data.fx_rates.iter().take(show).enumerate() {
        let ry = 34.0 + (idx as f32) * row_h;
        if idx > 0 {
            c.line(16.0, ry, w - 16.0, ry, pal.ink, 0.08, 0.75);
        }
        c.draw_text(
            sym,
            16.0,
            ry,
            72.0,
            row_h,
            FontFamilyKind::Mono,
            10.0,
            2,
            AlignKind::Left,
            pal.ink,
            0.94,
            pal.halo,
        );
        let fmt_val = if *rate >= 1000.0 {
            format!("{rate:.0}")
        } else if *rate >= 10.0 {
            format!("{rate:.2}")
        } else {
            format!("{rate:.4}")
        };
        c.draw_text(
            &fmt_val,
            w * 0.42,
            ry,
            w * 0.58 - 16.0,
            row_h,
            FontFamilyKind::Mono,
            10.5,
            1,
            AlignKind::Right,
            pal.ink,
            0.90,
            pal.halo,
        );
    }
}

/// #70 — iOS 26 Liquid Glass Hero Clock: tall condensed carved-glass numerals + date eyebrow.
fn render_liquid_glass_hero_clock(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    if inst.surface != "clear" {
        draw_surface(c, inst, w, h, 24.0, data);
    }
    let dow_name = match data.dow % 7 {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        _ => "Saturday",
    };
    let mon_name = match data.month {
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
    let date_eyebrow = format!("{dow_name}, {} {mon_name}", data.day);
    c.draw_text(
        &date_eyebrow,
        12.0,
        10.0,
        w - 24.0,
        24.0,
        FontFamilyKind::Ui,
        17.5,
        2,
        AlignKind::Center,
        pal.ink,
        0.92,
        true,
    );

    let is_12h = inst.param.trim().eq_ignore_ascii_case("12h");
    let hh = if is_12h {
        let h12 = data.hour24 % 12;
        if h12 == 0 { 12 } else { h12 }
    } else {
        data.hour24
    };
    let hh_str = format!("{hh:02}");
    let mm_str = format!("{:02}", data.minute);

    // Tall condensed translucent glass numerals using Direct2D vertical transform.
    let cx = w * 0.5;
    let cy = h * 0.59;
    let (Some(t), Some(b)) = (c.target.clone(), c.brush.clone()) else {
        return;
    };
    let num_size = (h * 0.54).clamp(62.0, 126.0);
    let saved = {
        let mut m = windows_numerics::Matrix3x2::identity();
        unsafe { t.GetTransform(&mut m) };
        m
    };
    let stretch = windows_numerics::Matrix3x2 {
        M11: 0.78,
        M12: 0.0,
        M21: 0.0,
        M22: 1.24,
        M31: cx - cx * 0.78,
        M32: cy - cy * 1.24,
    };
    unsafe {
        t.SetTransform(&stretch);
    }
    let gap = 16.0;
    let col_w = w * 0.44;
    let left_x = cx - col_w - gap * 0.5;
    let right_x = cx + gap * 0.5;
    let top_y = cy - num_size * 0.58;

    // Soft layered depth drop shadow + bright upper specular highlight bevel + frosted core
    for (ox, oy, rgb, alpha) in [
        (0.0f32, 3.5f32, 0x000000u32, 0.24f32),
        (-1.2, -1.2, 0xFFFFFF, 0.55),
        (1.0, 1.0, 0xDCE6F5, 0.24),
        (0.0, 0.0, pal.ink, 0.44),
    ] {
        c.draw_text(
            &hh_str,
            left_x + ox,
            top_y + oy,
            col_w,
            num_size * 1.15,
            FontFamilyKind::Ui,
            num_size,
            3,
            AlignKind::Right,
            rgb,
            alpha,
            false,
        );
        c.draw_text(
            &mm_str,
            right_x + ox,
            top_y + oy,
            col_w,
            num_size * 1.15,
            FontFamilyKind::Ui,
            num_size,
            3,
            AlignKind::Left,
            rgb,
            alpha,
            false,
        );
    }
    unsafe {
        t.SetTransform(&saved);
        // Sculpted floating glass colon dots between hours & minutes
        for dy in [-18.0f32, 18.0f32] {
            b.SetColor(&PremulWidgetCanvas::rgba(0x000000, 0.20));
            t.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2::new(cx, cy + dy + 2.0),
                    radiusX: 5.5,
                    radiusY: 5.5,
                },
                &b,
            );
            b.SetColor(&PremulWidgetCanvas::rgba(0xFFFFFF, 0.58));
            t.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2::new(cx, cy + dy),
                    radiusX: 5.0,
                    radiusY: 5.0,
                },
                &b,
            );
            b.SetColor(&PremulWidgetCanvas::rgba(0xFFFFFF, 0.80));
            t.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2::new(cx, cy + dy),
                    radiusX: 5.0,
                    radiusY: 5.0,
                },
                &b,
                0.9,
                None,
            );
        }
    }
}

/// #71 — Spinning Vinyl Glass Player (Video 3): frosted glass capsule + live album art vinyl.
fn render_vinyl_glass_player(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
    hits: &mut Vec<HitZone>,
) {
    draw_surface(c, inst, w, h, 22.0, data);
    let cx = 56.0;
    let cy = h * 0.5;
    let disc_r = 40.0;
    // Outer spinning dark vinyl disc with subtle grooves
    c.fill_circle(cx, cy, disc_r, 0x0B0C10, 0.96);
    c.stroke_circle(cx, cy, disc_r, 0xFFFFFF, 0.22, 1.0);
    for gr in [33.0f32, 26.0, 20.0] {
        c.stroke_circle(cx, cy, gr, 0xFFFFFF, 0.08, 0.7);
    }
    let spin_ang = if data.media.playing {
        (data.second as f32 * 0.52) % (2.0 * PI)
    } else {
        0.55
    };
    c.line(
        cx + spin_ang.cos() * 14.0,
        cy + spin_ang.sin() * 14.0,
        cx + spin_ang.cos() * 35.0,
        cy + spin_ang.sin() * 35.0,
        0xFFFFFF,
        0.22,
        1.1,
    );
    // Real live album art center label (clipped circularly) or sleek monochrome spindle
    let label_r = 16.0;
    let mut drew_art = false;
    if let Some(ref thumb) = data.media.album_art {
        if let (Some(f), Some(t)) = (c.factory.clone(), c.target.clone()) {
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
                        width: thumb.width,
                        height: thumb.height,
                    },
                    Some(thumb.pbgra.as_ptr() as *const _),
                    thumb.width * 4,
                    &props,
                )
            } {
                if let (Ok(layer), Ok(geo)) = unsafe {
                    (
                        t.CreateLayer(None),
                        f.CreateEllipseGeometry(&D2D1_ELLIPSE {
                            point: Vector2::new(cx, cy),
                            radiusX: label_r,
                            radiusY: label_r,
                        }),
                    )
                } {
                    let dst = D2D_RECT_F {
                        left: cx - label_r,
                        top: cy - label_r,
                        right: cx + label_r,
                        bottom: cy + label_r,
                    };
                    unsafe {
                        let mut params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS {
                            contentBounds: dst,
                            geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
                            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: windows_numerics::Matrix3x2::identity(),
                            opacity: 1.0,
                            opacityBrush: std::mem::ManuallyDrop::new(None),
                            layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS_NONE,
                        };
                        t.PushLayer(&params, &layer);
                        t.DrawBitmap(&bmp, Some(&dst), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                        t.PopLayer();
                        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
                        std::mem::ManuallyDrop::drop(&mut params.opacityBrush);
                    }
                    drew_art = true;
                }
            }
        }
    }
    if !drew_art {
        c.fill_circle(cx, cy, label_r, pal.accent, 0.72);
    }
    c.fill_circle(cx, cy, 3.2, 0x0B0C10, 1.0);

    let tx = 112.0;
    let tw = (w - tx - 16.0).max(80.0);
    let title = if !data.media.title.is_empty() {
        data.media.title.as_str()
    } else if !inst.param.trim().is_empty() {
        inst.param.trim()
    } else {
        "Seaside Line"
    };
    let artist = if !data.media.artist.is_empty() {
        data.media.artist.as_str()
    } else if data.media.playing {
        "Now Playing"
    } else {
        "Standby"
    };
    c.draw_text(
        title,
        tx,
        20.0,
        tw,
        22.0,
        FontFamilyKind::Ui,
        14.0,
        2,
        AlignKind::Left,
        pal.ink,
        0.96,
        pal.halo,
    );
    c.draw_text(
        artist,
        tx,
        42.0,
        tw,
        16.0,
        FontFamilyKind::Ui,
        10.2,
        1,
        AlignKind::Left,
        pal.sub_ink,
        0.78,
        false,
    );
    // Hairline progress line
    c.fill_rr(tx, 64.0, tw, 2.0, 1.0, pal.ink, 0.16);
    if data.media.progress > 0.01 {
        c.fill_rr(tx, 64.0, tw * data.media.progress.clamp(0.0, 1.0), 2.0, 1.0, pal.ink, 0.92);
    }
    // Interactive Prev / Play-Pause / Next controls
    let by = 86.0;
    for (bcx, kind, act) in [
        (tx + 14.0, 0, WidgetAction::MediaPrev),
        (tx + 54.0, 1, WidgetAction::MediaPlayPause),
        (tx + 94.0, 2, WidgetAction::MediaNext),
    ] {
        let hov = pt_in_rect(data.hover_pt, bcx - 14.0, by - 14.0, 28.0, 28.0);
        let a = if hov { 1.0 } else { 0.84 };
        match kind {
            0 => draw_icon_prev(c, bcx, by, pal.ink, a),
            1 => {
                if data.media.playing {
                    draw_icon_pause(c, bcx, by, pal.ink, a);
                } else {
                    draw_icon_play(c, bcx, by, pal.ink, a);
                }
            }
            _ => draw_icon_next(c, bcx, by, pal.ink, a),
        }
        hits.push(HitZone::new(bcx - 14.0, by - 14.0, 28.0, 28.0, act));
    }
}

/// #72 — Liquid Glass Telemetry Rings Pill (Video 3): BAT | CPU | RAM glass ring gauges.
fn render_glass_rings_pill(
    c: &mut PremulWidgetCanvas,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    data: &WidgetRenderData<'_>,
    pal: &Palette,
) {
    draw_surface(c, inst, w, h, 24.0, data);
    let bat_pct = if data.power.has_battery {
        f32::from(data.power.battery_pct)
    } else {
        100.0
    };
    let items: [(&str, f32, u32); 3] = [
        ("BAT", bat_pct, if bat_pct <= 20.0 { 0xFF5A5F } else { 0x2CE69B }),
        ("CPU", data.sample.cpu_pct.clamp(0.0, 100.0), 0xFFFFFF),
        ("RAM", data.sample.ram_pct.clamp(0.0, 100.0), 0xA8C5FF),
    ];
    let slot_w = (w - 24.0) / 3.0;
    let r = (h * 0.25).clamp(16.0, 22.0);
    let cy = h * 0.44;
    for (i, (lbl, pct, col)) in items.into_iter().enumerate() {
        let cx = 12.0 + slot_w * (i as f32 + 0.5);
        c.stroke_circle(cx, cy, r, pal.ink, 0.16, 3.0);
        if pct > 0.5 {
            c.draw_arc(
                cx,
                cy,
                r,
                0.0,
                (pct / 100.0).clamp(0.01, 0.999) * 360.0,
                col,
                0.96,
                3.0,
            );
        }
        c.draw_text(
            &format!("{pct:.0}"),
            cx - r,
            cy - 9.0,
            r * 2.0,
            18.0,
            FontFamilyKind::Ui,
            10.5,
            2,
            AlignKind::Center,
            pal.ink,
            0.96,
            false,
        );
        c.draw_text(
            lbl,
            cx - slot_w * 0.45,
            cy + r + 2.0,
            slot_w * 0.90,
            13.0,
            FontFamilyKind::Ui,
            7.8,
            2,
            AlignKind::Center,
            pal.sub_ink,
            0.80,
            false,
        );
    }
}

#[cfg(test)]
mod adaptive_and_bubble_tests {
    use super::*;

    #[test]
    fn resolve_palette_flips_ink_for_light_wallpaper_on_clear_and_glass() {
        let mut inst = WidgetInstance::from_catalog(
            &litewall_core::widgets::WIDGET_CATALOG[0],
            "t1".into(),
            0,
            0,
        );
        inst.text_mode = "auto".into();
        let sample = TelemetrySample::default();
        let spark = SparklineHistory::default();
        let hw = HardwareSpecs::default();
        let net = NetAdapterInfo::default();
        let disp = DisplayInfo::default();
        let pwr = PowerAndBtSnapshot::default();
        let audio = AudioState::default();
        let media = MediaSessionInfo::default();
        let spec = [0.0f32; SPECTRUM_BANDS];

        let mk_data = |wallpaper_is_light: bool| WidgetRenderData {
            year: 2026,
            month: 12,
            day: 28,
            dow: 1,
            hour24: 10,
            minute: 0,
            second: 0,
            utc_hour24: 10,
            utc_minute: 0,
            flip_anim_t: 1.0,
            sample: &sample,
            sparkline: &spark,
            hw_specs: &hw,
            uptime_secs: 0,
            net_info: &net,
            ping_ms: None,
            drives: &[],
            display: &disp,
            wallpaper_fps: 0.0,
            wallpaper_state: "",
            power: &pwr,
            audio: &audio,
            weather: None,
            tickers: &[],
            media: &media,
            spectrum: &spec,
            spectrum_active: false,
            focus_elapsed_sec: 0,
            focus_running: false,
            cal_year: 2026,
            cal_month: 12,
            photo_caption: "",
            photo_still: None,
            dock_icons: &[],
            spotlight_active: false,
            spotlight_query: "",
            spotlight_results: &[],
            spotlight_sel: 0,
            light_theme: false,
            wallpaper_is_light,
            is_hovered: false,
            is_dragging: false,
            effective_locked: true,
            hover_pt: None,
            todo_items: &[],
            sticky_text: "",
            note_editing: false,
            note_draft: "",
            habit_masks: &[],
            pomo_remaining_s: 0,
            pomo_running: false,
            pomo_is_break: false,
            quote_index: 0,
            lyrics_lines: &[],
            app_sessions: &[],
            audio_outputs: &[],
            clips: &[],
            clip_copied_flash: false,
            clip_masked: false,
            clip_paused: false,
            processes: &[],
            github_cells: &[],
            cpu_cores: &[],
            drawer_title: "",
            drawer_items: &[],
            ambient_levels: (0, 0, 0),
            fx_rates: &[],
        };

        for surf in ["clear", "glass"] {
            inst.surface = surf.into();
            let on_dark = resolve_palette(&inst, &mk_data(false));
            let on_light = resolve_palette(&inst, &mk_data(true));
            assert_eq!(on_dark.ink, 0xF5F5F7, "surf={surf} dark bg");
            assert_eq!(on_light.ink, 0x0B0B0D, "surf={surf} light bg");
        }
        inst.surface = "obsidian".into();
        assert_eq!(resolve_palette(&inst, &mk_data(true)).ink, 0xF5F5F7);
    }

    #[test]
    fn vis_bubble_spoke_color_is_vivid_spectrum() {
        let mut colors = std::collections::HashSet::new();
        for i in 0..SPECTRUM_BANDS {
            let col = vis_bubble_spoke_color(i, SPECTRUM_BANDS, 0xF5F5F7);
            let r = (col >> 16) & 0xFF;
            let g = (col >> 8) & 0xFF;
            let b = col & 0xFF;
            assert!(
                r != g || g != b,
                "band {i} color #{col:06X} should be chromatic"
            );
            colors.insert(col);
        }
        assert!(colors.len() >= 12);
    }

    #[test]
    fn vis_bubble_and_lyrics_render_cleanly_on_clear_and_glass_surfaces() {
        let mut canvas = PremulWidgetCanvas::new();
        let sample = TelemetrySample::default();
        let spark = SparklineHistory::default();
        let hw = HardwareSpecs::default();
        let net = NetAdapterInfo::default();
        let disp = DisplayInfo::default();
        let pwr = PowerAndBtSnapshot::default();
        let audio = AudioState::default();
        let media = MediaSessionInfo {
            active: true,
            title: "Test".into(),
            artist: "Artist".into(),
            ..Default::default()
        };
        let mut spec = [0.0f32; SPECTRUM_BANDS];
        for (i, s) in spec.iter_mut().enumerate() {
            *s = ((i + 1) as f32 / SPECTRUM_BANDS as f32).clamp(0.1, 1.0);
        }
        let data = WidgetRenderData {
            year: 2026,
            month: 12,
            day: 29,
            dow: 2,
            hour24: 3,
            minute: 45,
            second: 0,
            utc_hour24: 22,
            utc_minute: 45,
            flip_anim_t: 1.0,
            sample: &sample,
            sparkline: &spark,
            hw_specs: &hw,
            uptime_secs: 0,
            net_info: &net,
            ping_ms: None,
            drives: &[],
            display: &disp,
            wallpaper_fps: 0.0,
            wallpaper_state: "",
            power: &pwr,
            audio: &audio,
            weather: None,
            tickers: &[],
            media: &media,
            spectrum: &spec,
            spectrum_active: true,
            focus_elapsed_sec: 0,
            focus_running: false,
            cal_year: 2026,
            cal_month: 12,
            photo_caption: "",
            photo_still: None,
            dock_icons: &[],
            spotlight_active: false,
            spotlight_query: "",
            spotlight_results: &[],
            spotlight_sel: 0,
            light_theme: false,
            wallpaper_is_light: false,
            is_hovered: false,
            is_dragging: false,
            effective_locked: true,
            hover_pt: None,
            todo_items: &[],
            sticky_text: "",
            note_editing: false,
            note_draft: "",
            habit_masks: &[],
            pomo_remaining_s: 0,
            pomo_running: false,
            pomo_is_break: false,
            quote_index: 0,
            lyrics_lines: &[],
            app_sessions: &[],
            audio_outputs: &[],
            clips: &[],
            clip_copied_flash: false,
            clip_masked: false,
            clip_paused: false,
            processes: &[],
            github_cells: &[],
            cpu_cores: &[],
            drawer_title: "",
            drawer_items: &[],
            ambient_levels: (0, 0, 0),
            fx_rates: &[],
        };
        for slug in ["vis_bubble", "lyrics_card"] {
            let entry = litewall_core::widgets::find_catalog(slug).expect(slug);
            for surf in ["clear", "glass"] {
                let mut inst = WidgetInstance::from_catalog(entry, format!("t_{slug}"), 0, 0);
                inst.surface = surf.into();
                inst.opacity_pct = 50;
                let dib = WidgetDib::new(entry.default_w as i32, entry.default_h as i32)
                    .expect("dib");
                assert!(canvas.begin(&dib, 1.0));
                let pal = resolve_palette(&inst, &data);
                if slug == "vis_bubble" {
                    render_vis_bubble(&mut canvas, &inst, entry.default_w as f32, entry.default_h as f32, &data, &pal);
                } else {
                    render_lyrics_card(&mut canvas, &inst, entry.default_w as f32, entry.default_h as f32, &data, &pal);
                }
                canvas.end();
                // For clear surface, corner pixel must stay completely transparent (borderless).
                let px = unsafe { std::slice::from_raw_parts(dib.bits, 4) };
                if surf == "clear" {
                    assert_eq!(px[3], 0, "{slug} clear corner should stay transparent");
                }
            }
        }
    }
}
