#ifndef LW_MACOS_BRIDGE_H
#define LW_MACOS_BRIDGE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    uint32_t display_id;
    int32_t x;
    int32_t y;
    int32_t width;
    int32_t height;
    int32_t work_x;
    int32_t work_y;
    int32_t work_w;
    int32_t work_h;
    float scale;
    uint32_t refresh_hz;
    bool is_primary;
    char name[128];
} LwDisplayInfo;

typedef struct {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
} LwRect;

typedef struct {
    bool is_light;
    bool screen_locked;
    bool display_sleeping;
    bool system_sleeping;
    bool on_battery;
    bool power_saver;
    bool other_audio_active;
    bool has_fullscreen;
    bool desktop_focused;
    uint8_t battery_pct;
    char frontmost_app[128];
    char visible_apps[1024];
    uint32_t covered_rect_count;
    LwRect covered_rects[32];
} LwEnvSnapshot;

typedef struct {
    uint64_t process_rss_bytes;
    uint64_t total_ram_bytes;
    uint64_t used_ram_bytes;
    float cpu_pct;
    float cpu_ghz;
    float gpu_pct;
    uint64_t gpu_vram_used_bytes;
    uint64_t gpu_vram_total_bytes;
    uint64_t net_rx_bytes;
    uint64_t net_tx_bytes;
    uint64_t disk_free_bytes;
    uint64_t disk_total_bytes;
    uint32_t logical_cpus;
    char gpu_name[128];
} LwTelemetry;

typedef struct {
    bool ok;
    bool playable;
    uint32_t width;
    uint32_t height;
    uint32_t fps_num;
    uint32_t fps_den;
    double fps;
    double seconds;
    uint32_t bitrate;
    char codec[32];
    char compatibility[64];
    char reason[256];
} LwMediaInfo;

typedef struct {
    uint32_t display_id;
    const char *kind;       // "none", "image", "gif", "video", "web"
    const char *path;
    const char *poster;
    const char *fit;        // "fill", "fit", "stretch", "center"
    uint16_t rotation;      // 0, 90, 180, 270
    float crop_x;
    float crop_y;
    float crop_w;
    float crop_h;
    bool paused;
    bool muted;
    int32_t volume;         // 0..100
    float speed;            // 0.1..4.0
    uint32_t fps_cap;
    uint32_t transition_ms;
    int32_t brightness;     // -100..100
    int32_t contrast;       // -100..100
    int32_t saturation;     // -100..100
    int32_t hue;            // -100..100
    int32_t sharpness;      // 0..100
    const char *web_html;   // optional YouTube host HTML
    const char *web_inject_js; // optional YouTube zero-chrome JS
} LwOutputConfig;

typedef void (*LwVoidCallback)(void *ctx);
typedef void (*LwActionCallback)(void *ctx, int32_t action_id, const char *arg);

// POSIX & System helpers
int32_t lw_macos_flock_nb(int32_t fd);
uint32_t lw_macos_getuid(void);
bool lw_macos_pid_alive(uint32_t pid);
void lw_macos_install_sig_handlers(void (*handler)(int));
uint32_t lw_macos_probe_displays(LwDisplayInfo *out, uint32_t max_count);
void lw_macos_query_env(LwEnvSnapshot *out, uint32_t self_pid);
void lw_macos_telemetry(LwTelemetry *out, uint32_t target_pid);
void lw_macos_telemetry_lite(LwTelemetry *out);
void lw_macos_reclaim_memory(void);
bool lw_macos_open_url(const char *url);
bool lw_macos_reveal_in_finder(const char *path);
bool lw_macos_pick_files(bool allow_multi, bool videos, bool images, bool gifs, char *out_buf, size_t cap);
bool lw_macos_snapshot_desktop_wallpapers(char *out_json, size_t cap);
bool lw_macos_set_desktop_wallpaper(const char *image_path, uint32_t display_id);
bool lw_macos_lock_screen_now(void);
void lw_macos_copy_to_clipboard(const char *text);

// Media probing, poster extraction & optimization
void lw_macos_probe_media(const char *path, LwMediaInfo *out);
bool lw_macos_extract_poster(const char *src_path, const char *dst_png_path, char *err_buf, size_t err_cap);
bool lw_macos_optimize_video(
    const char *src_path,
    const char *dst_mp4_path,
    int32_t max_w,
    int32_t max_h,
    bool prefer_hevc,
    char *err_buf,
    size_t err_cap
);

// Runtime Engine (AppKit accessory daemon + desktop wallpaper windows + overlays + status bar)
void lw_macos_engine_init(LwActionCallback on_action, void *ctx);
void lw_macos_engine_tick_pump(uint32_t timeout_ms);
bool lw_macos_engine_take_focus_dirty(void);
void lw_macos_engine_stop_loop(void);
void lw_macos_engine_apply_outputs(const LwOutputConfig *outputs, uint32_t count);
void lw_macos_engine_restore_all(void);
void lw_macos_engine_update_tray(bool running, bool paused, bool muted, const char *hud_text, const char *status_line);
void lw_macos_engine_update_top_bar(const char *json_config, const char *media_title, bool playing, const char *telemetry_summary);
void lw_macos_engine_update_radial(const char *json_config, int32_t command_mode); // 0=apply config, 1=open, 2=close, 3=toggle
void lw_macos_engine_update_widgets(const char *json_config, const LwTelemetry *telemetry, const char *media_title, bool playing);
void lw_macos_engine_update_lock_standby(const char *json_config, int32_t command_mode, const char *media_title, bool playing, const char *bg_poster);
void lw_macos_engine_register_hotkeys(
    bool enabled,
    const char *pause_hk,
    const char *mute_hk,
    const char *next_hk,
    const char *prev_hk,
    const char *radial_hk,
    const char *lock_hk
);

#ifdef __cplusplus
}
#endif

#endif
