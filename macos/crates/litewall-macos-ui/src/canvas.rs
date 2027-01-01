use crate::ffi::{
    lw_ui_canvas_clear, lw_ui_canvas_create, lw_ui_canvas_destroy, lw_ui_canvas_draw_image,
    lw_ui_canvas_draw_line, lw_ui_canvas_draw_text, lw_ui_canvas_fill_circle,
    lw_ui_canvas_fill_linear, lw_ui_canvas_fill_rect, lw_ui_canvas_pop_clip,
    lw_ui_canvas_push_clip, lw_ui_canvas_resize, lw_ui_canvas_save_png, lw_ui_canvas_stroke_rect,
    lw_ui_image_free, lw_ui_image_load_bytes, lw_ui_image_load_file, lw_ui_image_size,
    LwCanvasOpaque, LwImageOpaque,
};
use std::ffi::CString;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.w > 0.0
            && self.h > 0.0
            && x >= self.x
            && y >= self.y
            && x < self.right()
            && y < self.bottom()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left = 0,
    Center = 1,
    Right = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFit {
    Fill = 0,
    Fit = 1,
    Stretch = 2,
    Center = 3,
}

impl ImageFit {
    pub fn from_str(s: &str) -> Self {
        match s {
            "fit" => Self::Fit,
            "stretch" => Self::Stretch,
            "center" => Self::Center,
            _ => Self::Fill,
        }
    }
}

#[allow(dead_code)]
pub struct StillImage {
    ptr: *mut LwImageOpaque,
    pub width: u32,
    pub height: u32,
}

unsafe impl Send for StillImage {}
unsafe impl Sync for StillImage {}

impl StillImage {
    pub fn load_file_max(path: &Path, max_pixel_size: u32) -> Option<Self> {
        let c = CString::new(path.to_string_lossy().as_bytes()).ok()?;
        let ptr = unsafe { lw_ui_image_load_file(c.as_ptr(), max_pixel_size) };
        if ptr.is_null() {
            return None;
        }
        let mut w = 0;
        let mut h = 0;
        unsafe { lw_ui_image_size(ptr, &mut w, &mut h) };
        Some(Self {
            ptr,
            width: w,
            height: h,
        })
    }

    pub fn load_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() {
            return None;
        }
        let ptr = unsafe { lw_ui_image_load_bytes(bytes.as_ptr(), bytes.len()) };
        if ptr.is_null() {
            return None;
        }
        let mut w = 0;
        let mut h = 0;
        unsafe { lw_ui_image_size(ptr, &mut w, &mut h) };
        Some(Self {
            ptr,
            width: w,
            height: h,
        })
    }
}

impl Drop for StillImage {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { lw_ui_image_free(self.ptr) };
        }
    }
}

pub struct Canvas {
    ptr: *mut LwCanvasOpaque,
    owns: bool,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

impl Canvas {
    pub fn new(width: u32, height: u32, scale: f32) -> Self {
        let ptr = unsafe { lw_ui_canvas_create(width, height, scale) };
        Self {
            ptr,
            owns: true,
            width,
            height,
            scale,
        }
    }

    pub unsafe fn from_borrowed(
        ptr: *mut LwCanvasOpaque,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Self {
        Self {
            ptr,
            owns: false,
            width,
            height,
            scale,
        }
    }

    #[allow(dead_code)]
    pub fn as_ptr(&self) -> *mut LwCanvasOpaque {
        self.ptr
    }

    #[allow(dead_code)]
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        if !self.owns || (self.width == width && self.height == height && (self.scale - scale).abs() < 0.01) {
            return;
        }
        self.width = width;
        self.height = height;
        self.scale = scale;
        unsafe { lw_ui_canvas_resize(self.ptr, width, height, scale) };
    }

    pub fn clear(&mut self, rgb: u32) {
        unsafe { lw_ui_canvas_clear(self.ptr, rgb, 1.0) };
    }

    pub fn fill_rgba(&mut self, r: Rect, rgb: u32, alpha: f32, radius: f32) {
        unsafe { lw_ui_canvas_fill_rect(self.ptr, r.x, r.y, r.w, r.h, radius, rgb, alpha) };
    }

    pub fn fill_linear(
        &mut self,
        r: Rect,
        radius: f32,
        top: (u32, f32),
        bottom: (u32, f32),
    ) {
        unsafe {
            lw_ui_canvas_fill_linear(
                self.ptr, r.x, r.y, r.w, r.h, radius, top.0, top.1, bottom.0, bottom.1,
            );
        }
    }

    pub fn stroke_rgba(&mut self, r: Rect, radius: f32, stroke_w: f32, rgb: u32, alpha: f32) {
        unsafe {
            lw_ui_canvas_stroke_rect(self.ptr, r.x, r.y, r.w, r.h, radius, stroke_w, rgb, alpha);
        }
    }

    pub fn border_sunlit(&mut self, r: Rect, radius: f32, top_alpha: f32, side_alpha: f32) {
        self.stroke_rgba(r, radius, 1.0, 0xFFFFFF, side_alpha);
        if top_alpha > side_alpha {
            self.line(
                r.x + radius,
                r.y + 0.5,
                r.right() - radius,
                r.y + 0.5,
                1.0,
                0xFFFFFF,
                top_alpha,
            );
        }
    }

    pub fn top_highlight(&mut self, r: Rect, radius: f32, alpha: f32) {
        self.line(
            r.x + radius.max(6.0),
            r.y + 1.0,
            r.right() - radius.max(6.0),
            r.y + 1.0,
            1.0,
            0xFFFFFF,
            alpha,
        );
    }

    pub fn circle(&mut self, cx: f32, cy: f32, radius: f32, rgb: u32, alpha: f32) {
        unsafe { lw_ui_canvas_fill_circle(self.ptr, cx, cy, radius, rgb, alpha) };
    }

    #[allow(clippy::too_many_arguments)]
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, stroke_w: f32, rgb: u32, alpha: f32) {
        unsafe { lw_ui_canvas_draw_line(self.ptr, x1, y1, x2, y2, stroke_w, rgb, alpha) };
    }

    pub fn push_clip(&mut self, r: Rect, radius: f32) {
        unsafe { lw_ui_canvas_push_clip(self.ptr, r.x, r.y, r.w, r.h, radius) };
    }

    pub fn pop_clip(&mut self) {
        unsafe { lw_ui_canvas_pop_clip(self.ptr) };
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
        self.label_styled(text, r, size, bold, false, false, rgb, alpha, align);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn label_styled(
        &mut self,
        text: &str,
        r: Rect,
        size: f32,
        bold: bool,
        mono: bool,
        serif: bool,
        rgb: u32,
        alpha: f32,
        align: TextAlign,
    ) {
        if text.is_empty() {
            return;
        }
        let Ok(c) = CString::new(text) else {
            return;
        };
        unsafe {
            lw_ui_canvas_draw_text(
                self.ptr,
                c.as_ptr(),
                r.x,
                r.y,
                r.w,
                r.h,
                size,
                bold,
                mono,
                serif,
                rgb,
                alpha,
                align as i32,
            );
        }
    }

    pub fn image(&mut self, img: &StillImage, r: Rect, fit: ImageFit, radius: f32, alpha: f32) {
        unsafe {
            lw_ui_canvas_draw_image(
                self.ptr,
                img.ptr,
                r.x,
                r.y,
                r.w,
                r.h,
                fit as i32,
                radius,
                alpha,
            );
        }
    }

    pub fn save_png(&self, path: &Path) -> bool {
        let Ok(c) = CString::new(path.to_string_lossy().as_bytes()) else {
            return false;
        };
        unsafe { lw_ui_canvas_save_png(self.ptr, c.as_ptr()) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        if self.owns && !self.ptr.is_null() {
            unsafe { lw_ui_canvas_destroy(self.ptr) };
        }
    }
}
