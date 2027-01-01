#ifndef LW_MACOS_UI_HOST_H
#define LW_MACOS_UI_HOST_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct LwCanvas LwCanvas;
typedef struct LwImage LwImage;

// Offscreen Canvas (used for --render-preview PNG export)
LwCanvas *lw_ui_canvas_create(uint32_t logical_w, uint32_t logical_h, float scale);
void lw_ui_canvas_resize(LwCanvas *c, uint32_t logical_w, uint32_t logical_h, float scale);
void lw_ui_canvas_destroy(LwCanvas *c);
void lw_ui_canvas_clear(LwCanvas *c, uint32_t rgb, float alpha);
void lw_ui_canvas_fill_rect(LwCanvas *c, float x, float y, float w, float h, float r, uint32_t rgb, float alpha);
void lw_ui_canvas_fill_linear(
    LwCanvas *c,
    float x,
    float y,
    float w,
    float h,
    float r,
    uint32_t top_rgb,
    float top_alpha,
    uint32_t bot_rgb,
    float bot_alpha
);
void lw_ui_canvas_stroke_rect(LwCanvas *c, float x, float y, float w, float h, float r, float stroke_w, uint32_t rgb, float alpha);
void lw_ui_canvas_fill_circle(LwCanvas *c, float cx, float cy, float radius, uint32_t rgb, float alpha);
void lw_ui_canvas_draw_line(LwCanvas *c, float x1, float y1, float x2, float y2, float stroke_w, uint32_t rgb, float alpha);
void lw_ui_canvas_push_clip(LwCanvas *c, float x, float y, float w, float h, float r);
void lw_ui_canvas_pop_clip(LwCanvas *c);
void lw_ui_canvas_draw_text(
    LwCanvas *c,
    const char *utf8,
    float x,
    float y,
    float w,
    float h,
    float font_size,
    bool bold,
    bool mono,
    bool serif,
    uint32_t rgb,
    float alpha,
    int32_t align // 0=left, 1=center, 2=right
);

LwImage *lw_ui_image_load_file(const char *path, uint32_t max_pixel_size);
LwImage *lw_ui_image_load_bytes(const uint8_t *bytes, size_t len);
void lw_ui_image_free(LwImage *img);
void lw_ui_image_size(const LwImage *img, uint32_t *out_w, uint32_t *out_h);
void lw_ui_canvas_draw_image(
    LwCanvas *c,
    const LwImage *img,
    float x,
    float y,
    float w,
    float h,
    int32_t fit_mode, // 0=fill, 1=fit, 2=stretch, 3=center
    float radius,
    float alpha
);
bool lw_ui_canvas_save_png(LwCanvas *c, const char *path);

// Native AppKit Window & Event Callbacks
enum {
    LW_UI_EV_RENDER = 1,
    LW_UI_EV_MOUSE_MOVE = 2,
    LW_UI_EV_MOUSE_DOWN = 3,
    LW_UI_EV_MOUSE_UP = 4,
    LW_UI_EV_SCROLL = 5,
    LW_UI_EV_KEY_DOWN = 6,
    LW_UI_EV_TEXT_INPUT = 7,
    LW_UI_EV_FILE_DROP = 8,
    LW_UI_EV_FOCUS = 9,
    LW_UI_EV_CLOSE = 10,
    LW_UI_EV_TICK = 11,
};

typedef struct {
    int32_t kind;
    float x;
    float y;
    float delta_x;
    float delta_y;
    uint32_t width;
    uint32_t height;
    float scale;
    uint16_t key_code;
    uint32_t modifiers; // bit0=ctrl, bit1=alt, bit2=shift, bit3=cmd
    bool focused;
    const char *text;
    LwCanvas *canvas; // non-null for LW_UI_EV_RENDER
} LwUiEvent;

typedef void (*LwUiEventCallback)(void *ctx, const LwUiEvent *ev);

void lw_ui_host_run(
    const char *title,
    uint32_t width,
    uint32_t height,
    uint32_t run_for_secs,
    LwUiEventCallback cb,
    void *ctx
);
void lw_ui_host_request_redraw(void);
void lw_ui_host_quit(void);
bool lw_ui_clipboard_get_text(char *out_buf, size_t cap);

#ifdef __cplusplus
}
#endif

#endif
