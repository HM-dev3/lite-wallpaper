use std::ffi::{c_char, c_void};

#[repr(C)]
pub struct LwCanvasOpaque {
    _private: [u8; 0],
}

#[repr(C)]
pub struct LwImageOpaque {
    _private: [u8; 0],
}

pub const LW_UI_EV_RENDER: i32 = 1;
pub const LW_UI_EV_MOUSE_MOVE: i32 = 2;
pub const LW_UI_EV_MOUSE_DOWN: i32 = 3;
pub const LW_UI_EV_MOUSE_UP: i32 = 4;
pub const LW_UI_EV_SCROLL: i32 = 5;
pub const LW_UI_EV_KEY_DOWN: i32 = 6;
pub const LW_UI_EV_TEXT_INPUT: i32 = 7;
pub const LW_UI_EV_FILE_DROP: i32 = 8;
pub const LW_UI_EV_FOCUS: i32 = 9;
pub const LW_UI_EV_CLOSE: i32 = 10;
pub const LW_UI_EV_TICK: i32 = 11;

#[repr(C)]
pub struct LwUiEvent {
    pub kind: i32,
    pub x: f32,
    pub y: f32,
    pub delta_x: f32,
    pub delta_y: f32,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub key_code: u16,
    pub modifiers: u32,
    pub focused: bool,
    pub text: *const c_char,
    pub canvas: *mut LwCanvasOpaque,
}

pub type LwUiEventCallback = extern "C" fn(ctx: *mut c_void, ev: *const LwUiEvent);

extern "C" {
    pub fn lw_ui_canvas_create(logical_w: u32, logical_h: u32, scale: f32) -> *mut LwCanvasOpaque;
    #[allow(dead_code)]
    pub fn lw_ui_canvas_resize(
        c: *mut LwCanvasOpaque,
        logical_w: u32,
        logical_h: u32,
        scale: f32,
    );
    pub fn lw_ui_canvas_destroy(c: *mut LwCanvasOpaque);
    pub fn lw_ui_canvas_clear(c: *mut LwCanvasOpaque, rgb: u32, alpha: f32);
    pub fn lw_ui_canvas_fill_rect(
        c: *mut LwCanvasOpaque,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        rgb: u32,
        alpha: f32,
    );
    pub fn lw_ui_canvas_fill_linear(
        c: *mut LwCanvasOpaque,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        top_rgb: u32,
        top_alpha: f32,
        bot_rgb: u32,
        bot_alpha: f32,
    );
    pub fn lw_ui_canvas_stroke_rect(
        c: *mut LwCanvasOpaque,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        stroke_w: f32,
        rgb: u32,
        alpha: f32,
    );
    pub fn lw_ui_canvas_fill_circle(
        c: *mut LwCanvasOpaque,
        cx: f32,
        cy: f32,
        radius: f32,
        rgb: u32,
        alpha: f32,
    );
    pub fn lw_ui_canvas_draw_line(
        c: *mut LwCanvasOpaque,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke_w: f32,
        rgb: u32,
        alpha: f32,
    );
    pub fn lw_ui_canvas_push_clip(
        c: *mut LwCanvasOpaque,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
    );
    pub fn lw_ui_canvas_pop_clip(c: *mut LwCanvasOpaque);
    pub fn lw_ui_canvas_draw_text(
        c: *mut LwCanvasOpaque,
        utf8: *const c_char,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        font_size: f32,
        bold: bool,
        mono: bool,
        serif: bool,
        rgb: u32,
        alpha: f32,
        align: i32,
    );

    pub fn lw_ui_image_load_file(path: *const c_char, max_pixel_size: u32) -> *mut LwImageOpaque;
    pub fn lw_ui_image_load_bytes(bytes: *const u8, len: usize) -> *mut LwImageOpaque;
    pub fn lw_ui_image_free(img: *mut LwImageOpaque);
    pub fn lw_ui_image_size(img: *const LwImageOpaque, out_w: *mut u32, out_h: *mut u32);
    pub fn lw_ui_canvas_draw_image(
        c: *mut LwCanvasOpaque,
        img: *const LwImageOpaque,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fit_mode: i32,
        radius: f32,
        alpha: f32,
    );
    pub fn lw_ui_canvas_save_png(c: *mut LwCanvasOpaque, path: *const c_char) -> bool;

    pub fn lw_ui_host_run(
        title: *const c_char,
        width: u32,
        height: u32,
        run_for_secs: u32,
        cb: LwUiEventCallback,
        ctx: *mut c_void,
    );
    pub fn lw_ui_host_request_redraw();
    pub fn lw_ui_host_quit();
    #[allow(dead_code)]
    pub fn lw_ui_clipboard_get_text(out_buf: *mut c_char, cap: usize) -> bool;
}
