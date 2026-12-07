//! Pure Monochrome Sunlit 2D canvas built on `tiny-skia` and `cosmic-text`
//! with direct sans-serif TTF initialization for sub-5ms UI startup.

use cosmic_text::{
    fontdb, Align, Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping,
    SwashCache, Weight, Wrap,
};
use std::path::Path;
use tiny_skia::{
    Color, FillRule, GradientStop, IntSize, LinearGradient, Paint, Path as SkPath, PathBuilder,
    Pixmap, PixmapPaint, Point, SpreadMode, Stroke, Transform,
};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        self.w > 0.0
            && self.h > 0.0
            && px >= self.x
            && py >= self.y
            && px < self.x + self.w
            && py < self.y + self.h
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFit {
    Fill,
    Fit,
    Stretch,
    Center,
}

pub struct StillImage {
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA bytes compatible with `tiny_skia::Pixmap`.
    pub premul_rgba: Vec<u8>,
}

impl StillImage {
    pub fn from_rgba8(width: u32, height: u32, rgba: &[u8]) -> Option<Self> {
        let len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if rgba.len() < len {
            return None;
        }
        let mut premul = Vec::with_capacity(len);
        for px in rgba[..len].chunks_exact(4) {
            let a = u16::from(px[3]);
            let r = ((u16::from(px[0]) * a + 127) / 255) as u8;
            let g = ((u16::from(px[1]) * a + 127) / 255) as u8;
            let b = ((u16::from(px[2]) * a + 127) / 255) as u8;
            premul.push(r);
            premul.push(g);
            premul.push(b);
            premul.push(px[3]);
        }
        Some(Self {
            width,
            height,
            premul_rgba: premul,
        })
    }

    pub fn load_file(path: &Path) -> Option<Self> {
        let img = image::open(path).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        Self::from_rgba8(w, h, img.as_raw())
    }

    pub fn load_bytes(bytes: &[u8]) -> Option<Self> {
        let img = image::load_from_memory(bytes).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        Self::from_rgba8(w, h, img.as_raw())
    }
}

pub fn load_fast_font_system() -> FontSystem {
    let mut db = fontdb::Database::new();
    const CANDIDATES: &[&str] = &[
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
        "/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf",
    ];
    for candidate in CANDIDATES {
        if Path::new(candidate).is_file() {
            let _ = db.load_font_file(candidate);
        }
    }
    if db.is_empty() {
        db.load_system_fonts();
    }
    FontSystem::new_with_locale_and_db("en-US".into(), db)
}

fn color_from_u32(rgb: u32, alpha: f32) -> Color {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    Color::from_rgba(r, g, b, alpha.clamp(0.0, 1.0)).unwrap_or(Color::BLACK)
}

fn text_color_from_u32(rgb: u32, alpha: f32) -> TextColor {
    let r = ((rgb >> 16) & 0xFF) as u8;
    let g = ((rgb >> 8) & 0xFF) as u8;
    let b = (rgb & 0xFF) as u8;
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    TextColor::rgba(r, g, b, a)
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<SkPath> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.clamp(0.0, (w.min(h) * 0.5).max(0.0));
    let mut pb = PathBuilder::new();
    if r <= 0.01 {
        pb.move_to(x, y);
        pb.line_to(x + w, y);
        pb.line_to(x + w, y + h);
        pb.line_to(x, y + h);
        pb.close();
        return pb.finish();
    }
    let k = 0.552_284_8 * r;
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

pub struct Canvas {
    pixmap: Pixmap,
    scale: f32,
    logical_w: u32,
    logical_h: u32,
    font_system: FontSystem,
    swash: SwashCache,
    clip_stack: Vec<tiny_skia::Rect>,
}

impl Canvas {
    pub fn new(logical_w: u32, logical_h: u32, scale: f32) -> Self {
        let s = scale.clamp(1.0, 3.0);
        let pw = ((logical_w.max(1) as f32) * s).round().max(1.0) as u32;
        let ph = ((logical_h.max(1) as f32) * s).round().max(1.0) as u32;
        Self {
            pixmap: Pixmap::new(pw, ph).expect("allocate pixmap"),
            scale: s,
            logical_w: logical_w.max(1),
            logical_h: logical_h.max(1),
            font_system: load_fast_font_system(),
            swash: SwashCache::new(),
            clip_stack: Vec::new(),
        }
    }

    pub fn resize(&mut self, logical_w: u32, logical_h: u32, scale: f32) {
        let s = scale.clamp(1.0, 3.0);
        let lw = logical_w.max(1);
        let lh = logical_h.max(1);
        let pw = ((lw as f32) * s).round().max(1.0) as u32;
        let ph = ((lh as f32) * s).round().max(1.0) as u32;
        if self.pixmap.width() != pw || self.pixmap.height() != ph || (self.scale - s).abs() > 0.01
        {
            self.pixmap = Pixmap::new(pw, ph).expect("resize pixmap");
            self.scale = s;
        }
        self.logical_w = lw;
        self.logical_h = lh;
    }

    pub fn physical_size(&self) -> (u32, u32) {
        (self.pixmap.width(), self.pixmap.height())
    }

    pub fn logical_size(&self) -> (f32, f32) {
        (self.logical_w as f32, self.logical_h as f32)
    }

    pub fn clear(&mut self, rgb: u32) {
        self.clip_stack.clear();
        self.pixmap.fill(color_from_u32(rgb, 1.0));
    }

    pub fn push_clip(&mut self, r: Rect) {
        if let Some(sr) = tiny_skia::Rect::from_xywh(
            r.x * self.scale,
            r.y * self.scale,
            (r.w * self.scale).max(0.0),
            (r.h * self.scale).max(0.0),
        ) {
            self.clip_stack.push(sr);
        }
    }

    pub fn pop_clip(&mut self) {
        self.clip_stack.pop();
    }

    pub fn fill_rgba(&mut self, r: Rect, rgb: u32, alpha: f32, radius: f32) {
        let Some(path) = rounded_rect_path(
            r.x * self.scale,
            r.y * self.scale,
            r.w * self.scale,
            r.h * self.scale,
            radius * self.scale,
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color_from_u32(rgb, alpha));
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn fill_linear(&mut self, r: Rect, radius: f32, top_left: (u32, f32), bot_right: (u32, f32)) {
        let Some(path) = rounded_rect_path(
            r.x * self.scale,
            r.y * self.scale,
            r.w * self.scale,
            r.h * self.scale,
            radius * self.scale,
        ) else {
            return;
        };
        let Some(shader) = LinearGradient::new(
            Point::from_xy(r.x * self.scale, r.y * self.scale),
            Point::from_xy((r.x + r.w * 0.35) * self.scale, (r.y + r.h) * self.scale),
            vec![
                GradientStop::new(0.0, color_from_u32(top_left.0, top_left.1)),
                GradientStop::new(1.0, color_from_u32(bot_right.0, bot_right.1)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.shader = shader;
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn border_rgba(&mut self, r: Rect, rgb: u32, alpha: f32, radius: f32, width: f32) {
        let Some(path) = rounded_rect_path(
            (r.x + 0.5) * self.scale,
            (r.y + 0.5) * self.scale,
            (r.w - 1.0).max(0.0) * self.scale,
            (r.h - 1.0).max(0.0) * self.scale,
            (radius - 0.5).max(0.0) * self.scale,
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color_from_u32(rgb, alpha));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: (width * self.scale).max(1.0),
            ..Default::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn border_sunlit(
        &mut self,
        r: Rect,
        radius: f32,
        width: f32,
        c0: (u32, f32),
        c1: (u32, f32),
        c2: (u32, f32),
    ) {
        let Some(path) = rounded_rect_path(
            (r.x + 0.5) * self.scale,
            (r.y + 0.5) * self.scale,
            (r.w - 1.0).max(0.0) * self.scale,
            (r.h - 1.0).max(0.0) * self.scale,
            (radius - 0.5).max(0.0) * self.scale,
        ) else {
            return;
        };
        let Some(shader) = LinearGradient::new(
            Point::from_xy(r.x * self.scale, r.y * self.scale),
            Point::from_xy((r.x + r.w) * self.scale, (r.y + r.h) * self.scale),
            vec![
                GradientStop::new(0.0, color_from_u32(c0.0, c0.1)),
                GradientStop::new(0.45, color_from_u32(c1.0, c1.1)),
                GradientStop::new(1.0, color_from_u32(c2.0, c2.1)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.shader = shader;
        paint.anti_alias = true;
        let stroke = Stroke {
            width: (width * self.scale).max(1.0),
            ..Default::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn top_highlight(&mut self, r: Rect, radius: f32, alpha: f32) {
        let inset = (radius * 0.6).max(6.0);
        if r.w <= inset * 2.0 {
            return;
        }
        let x1 = (r.x + inset) * self.scale;
        let x2 = (r.x + r.w - inset) * self.scale;
        let y = (r.y + 1.0) * self.scale;
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y);
        pb.line_to(x2, y);
        let Some(path) = pb.finish() else { return };
        let Some(shader) = LinearGradient::new(
            Point::from_xy(x1, y),
            Point::from_xy(x2, y),
            vec![
                GradientStop::new(0.0, color_from_u32(0xFFFFFF, 0.0)),
                GradientStop::new(0.5, color_from_u32(0xFFFFFF, alpha)),
                GradientStop::new(1.0, color_from_u32(0xFFFFFF, 0.0)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.shader = shader;
        let stroke = Stroke {
            width: self.scale.max(1.0),
            ..Default::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, rgb: u32, alpha: f32, width: f32) {
        let mut pb = PathBuilder::new();
        pb.move_to(x1 * self.scale, y1 * self.scale);
        pb.line_to(x2 * self.scale, y2 * self.scale);
        let Some(path) = pb.finish() else { return };
        let mut paint = Paint::default();
        paint.set_color(color_from_u32(rgb, alpha));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: (width * self.scale).max(1.0),
            ..Default::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, radius: f32, rgb: u32, alpha: f32) {
        let Some(path) = rounded_rect_path(
            (cx - radius) * self.scale,
            (cy - radius) * self.scale,
            radius * 2.0 * self.scale,
            radius * 2.0 * self.scale,
            radius * self.scale,
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color_from_u32(rgb, alpha));
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn label(
        &mut self,
        text: &str,
        r: Rect,
        size: f32,
        bold: bool,
        rgb: u32,
        alpha: f32,
        align: TextAlign,
    ) {
        if text.is_empty() || r.w <= 2.0 || r.h <= 2.0 {
            return;
        }
        let font_px = (size * self.scale).max(8.0);
        let line_h = (font_px * 1.25).ceil();
        let box_w = (r.w * self.scale).max(1.0);
        let box_h = (r.h * self.scale).max(line_h);

        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(font_px, line_h));
        buffer.set_size(&mut self.font_system, Some(box_w), Some(box_h));
        buffer.set_wrap(&mut self.font_system, Wrap::None);
        let weight = if bold { Weight::SEMIBOLD } else { Weight::NORMAL };
        let attrs = Attrs::new().family(Family::SansSerif).weight(weight);
        let ct_align = match align {
            TextAlign::Left => Align::Left,
            TextAlign::Center => Align::Center,
            TextAlign::Right => Align::Right,
        };
        buffer.set_text(&mut self.font_system, text, attrs, Shaping::Basic);
        for line in &mut buffer.lines {
            line.set_align(Some(ct_align));
        }
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut total_h = 0.0f32;
        for run in buffer.layout_runs() {
            total_h += run.line_height;
        }
        let base_x = r.x * self.scale;
        let base_y = r.y * self.scale + ((r.h * self.scale - total_h).max(0.0) * 0.5);

        let pw = self.pixmap.width() as i32;
        let ph = self.pixmap.height() as i32;
        let min_x = (r.x * self.scale).floor() as i32;
        let max_x = ((r.x + r.w) * self.scale).ceil() as i32;
        let min_y = (r.y * self.scale).floor() as i32;
        let max_y = ((r.y + r.h) * self.scale).ceil() as i32;

        let active_clip = self.clip_stack.last().copied();
        let clip_x0 = active_clip
            .map(|c| c.left().floor() as i32)
            .unwrap_or(0)
            .max(min_x)
            .max(0);
        let clip_x1 = active_clip
            .map(|c| c.right().ceil() as i32)
            .unwrap_or(pw)
            .min(max_x)
            .min(pw);
        let clip_y0 = active_clip
            .map(|c| c.top().floor() as i32)
            .unwrap_or(0)
            .max(min_y)
            .max(0);
        let clip_y1 = active_clip
            .map(|c| c.bottom().ceil() as i32)
            .unwrap_or(ph)
            .min(max_y)
            .min(ph);

        let fg = text_color_from_u32(rgb, alpha);
        let pix_data = self.pixmap.data_mut();
        buffer.draw(&mut self.font_system, &mut self.swash, fg, |gx, gy, w, h, color| {
            let px = base_x.round() as i32 + gx;
            let py = base_y.round() as i32 + gy;
            if px < clip_x0 || px >= clip_x1 || py < clip_y0 || py >= clip_y1 {
                return;
            }
            let a = color.a() as u32;
            if a == 0 {
                return;
            }
            let r_c = color.r() as u32;
            let g_c = color.g() as u32;
            let b_c = color.b() as u32;
            let pw_u = pw as usize;
            for dy in 0..(h as i32) {
                let yy = py + dy;
                if yy < clip_y0 || yy >= clip_y1 {
                    continue;
                }
                for dx in 0..(w as i32) {
                    let xx = px + dx;
                    if xx < clip_x0 || xx >= clip_x1 {
                        continue;
                    }
                    let idx = ((yy as usize) * pw_u + (xx as usize)) * 4;
                    let inv = 255 - a;
                    pix_data[idx] = ((pix_data[idx] as u32 * inv + r_c * a + 127) / 255) as u8;
                    pix_data[idx + 1] =
                        ((pix_data[idx + 1] as u32 * inv + g_c * a + 127) / 255) as u8;
                    pix_data[idx + 2] =
                        ((pix_data[idx + 2] as u32 * inv + b_c * a + 127) / 255) as u8;
                    pix_data[idx + 3] = 255;
                }
            }
        });
    }

    pub fn blit_image(&mut self, img: &StillImage, dst: Rect, fit: ImageFit, radius: f32) {
        let Some(src_size) = IntSize::from_wh(img.width, img.height) else {
            return;
        };
        let Some(src_pm) = Pixmap::from_vec(img.premul_rgba.clone(), src_size) else {
            return;
        };
        let src_ref = src_pm.as_ref();

        let dx = dst.x * self.scale;
        let dy = dst.y * self.scale;
        let dw = (dst.w * self.scale).max(1.0);
        let dh = (dst.h * self.scale).max(1.0);
        let sw = img.width.max(1) as f32;
        let sh = img.height.max(1) as f32;

        let (sx, sy, ox, oy) = match fit {
            ImageFit::Fill => {
                let s = (dw / sw).max(dh / sh);
                (s, s, dx + (dw - sw * s) * 0.5, dy + (dh - sh * s) * 0.5)
            }
            ImageFit::Fit => {
                let s = (dw / sw).min(dh / sh);
                (s, s, dx + (dw - sw * s) * 0.5, dy + (dh - sh * s) * 0.5)
            }
            ImageFit::Stretch => (dw / sw, dh / sh, dx, dy),
            ImageFit::Center => (
                self.scale,
                self.scale,
                dx + (dw - sw * self.scale) * 0.5,
                dy + (dh - sh * self.scale) * 0.5,
            ),
        };

        let mut clip_mask = tiny_skia::Mask::new(self.pixmap.width(), self.pixmap.height());
        if let Some(mask) = clip_mask.as_mut() {
            if let Some(clip_path) = rounded_rect_path(dx, dy, dw, dh, radius * self.scale) {
                mask.fill_path(&clip_path, FillRule::Winding, true, Transform::identity());
            }
        }
        let paint = PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        };
        self.pixmap.draw_pixmap(
            0,
            0,
            src_ref,
            &paint,
            Transform::from_scale(sx, sy).post_translate(ox, oy),
            clip_mask.as_ref(),
        );
    }

    pub fn write_softbuffer_u32(&self, dst: &mut [u32]) {
        let data = self.pixmap.data();
        let count = dst.len().min(data.len() / 4);
        for (idx, px) in data[..count * 4].chunks_exact(4).enumerate() {
            dst[idx] = ((px[0] as u32) << 16) | ((px[1] as u32) << 8) | (px[2] as u32);
        }
    }

    pub fn save_png(&self, path: &Path) -> std::result::Result<(), String> {
        let w = self.pixmap.width();
        let h = self.pixmap.height();
        let buf = image::RgbaImage::from_raw(w, h, self.pixmap.data().to_vec())
            .ok_or_else(|| "invalid pixmap dimensions".to_string())?;
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        buf.save(path).map_err(|e| format!("save png: {e}"))
    }
}
