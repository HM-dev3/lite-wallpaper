use std::ffi::{c_char, c_int, c_void};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LwDisplayInfo {
    pub display_id: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_w: i32,
    pub work_h: i32,
    pub scale: f32,
    pub refresh_hz: u32,
    pub is_primary: bool,
    pub name: [c_char; 128],
}

impl Default for LwDisplayInfo {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LwRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LwEnvSnapshot {
    pub is_light: bool,
    pub screen_locked: bool,
    pub display_sleeping: bool,
    pub system_sleeping: bool,
    pub on_battery: bool,
    pub power_saver: bool,
    pub other_audio_active: bool,
    pub has_fullscreen: bool,
    pub desktop_focused: bool,
    pub battery_pct: u8,
    pub frontmost_app: [c_char; 128],
    pub visible_apps: [c_char; 1024],
    pub covered_rect_count: u32,
    pub covered_rects: [LwRect; 32],
}

impl Default for LwEnvSnapshot {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LwTelemetry {
    pub process_rss_bytes: u64,
    pub total_ram_bytes: u64,
    pub used_ram_bytes: u64,
    pub cpu_pct: f32,
    pub cpu_ghz: f32,
    pub gpu_pct: f32,
    pub gpu_vram_used_bytes: u64,
    pub gpu_vram_total_bytes: u64,
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
    pub disk_free_bytes: u64,
    pub disk_total_bytes: u64,
    pub logical_cpus: u32,
    pub gpu_name: [c_char; 128],
}

impl Default for LwTelemetry {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LwMediaInfo {
    pub ok: bool,
    pub playable: bool,
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub fps: f64,
    pub seconds: f64,
    pub bitrate: u32,
    pub codec: [c_char; 32],
    pub compatibility: [c_char; 64],
    pub reason: [c_char; 256],
}

impl Default for LwMediaInfo {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct LwOutputConfig {
    pub display_id: u32,
    pub kind: *const c_char,
    pub path: *const c_char,
    pub poster: *const c_char,
    pub fit: *const c_char,
    pub rotation: u16,
    pub crop_x: f32,
    pub crop_y: f32,
    pub crop_w: f32,
    pub crop_h: f32,
    pub paused: bool,
    pub muted: bool,
    pub volume: i32,
    pub speed: f32,
    pub fps_cap: u32,
    pub transition_ms: u32,
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub hue: i32,
    pub sharpness: i32,
    pub web_html: *const c_char,
    pub web_inject_js: *const c_char,
}

pub type LwActionCallback = extern "C" fn(ctx: *mut c_void, action_id: i32, arg: *const c_char);

extern "C" {
    pub fn lw_macos_flock_nb(fd: i32) -> i32;
    pub fn lw_macos_getuid() -> u32;
    pub fn lw_macos_pid_alive(pid: u32) -> bool;
    pub fn lw_macos_install_sig_handlers(handler: extern "C" fn(c_int));
    pub fn lw_macos_probe_displays(out: *mut LwDisplayInfo, max_count: u32) -> u32;
    pub fn lw_macos_query_env(out: *mut LwEnvSnapshot, self_pid: u32);
    pub fn lw_macos_telemetry(out: *mut LwTelemetry, target_pid: u32);
    pub fn lw_macos_telemetry_lite(out: *mut LwTelemetry);
    pub fn lw_macos_reclaim_memory();
    pub fn lw_macos_open_url(url: *const c_char) -> bool;
    pub fn lw_macos_reveal_in_finder(path: *const c_char) -> bool;
    pub fn lw_macos_pick_files(
        allow_multi: bool,
        videos: bool,
        images: bool,
        gifs: bool,
        out_buf: *mut c_char,
        cap: usize,
    ) -> bool;
    pub fn lw_macos_snapshot_desktop_wallpapers(out_json: *mut c_char, cap: usize) -> bool;
    pub fn lw_macos_set_desktop_wallpaper(image_path: *const c_char, display_id: u32) -> bool;
    pub fn lw_macos_lock_screen_now() -> bool;
    pub fn lw_macos_copy_to_clipboard(text: *const c_char);

    pub fn lw_macos_probe_media(path: *const c_char, out: *mut LwMediaInfo);
    pub fn lw_macos_extract_poster(
        src_path: *const c_char,
        dst_png_path: *const c_char,
        err_buf: *mut c_char,
        err_cap: usize,
    ) -> bool;
    pub fn lw_macos_optimize_video(
        src_path: *const c_char,
        dst_mp4_path: *const c_char,
        max_w: i32,
        max_h: i32,
        prefer_hevc: bool,
        err_buf: *mut c_char,
        err_cap: usize,
    ) -> bool;

    pub fn lw_macos_engine_init(on_action: LwActionCallback, ctx: *mut c_void);
    pub fn lw_macos_engine_tick_pump(timeout_ms: u32);
    pub fn lw_macos_engine_take_focus_dirty() -> bool;
    pub fn lw_macos_engine_stop_loop();
    pub fn lw_macos_engine_apply_outputs(outputs: *const LwOutputConfig, count: u32);
    pub fn lw_macos_engine_restore_all();
    pub fn lw_macos_engine_update_tray(
        running: bool,
        paused: bool,
        muted: bool,
        hud_text: *const c_char,
        status_line: *const c_char,
    );
    pub fn lw_macos_engine_update_top_bar(
        json_config: *const c_char,
        media_title: *const c_char,
        playing: bool,
        telemetry_summary: *const c_char,
    );
    pub fn lw_macos_engine_update_radial(json_config: *const c_char, command_mode: i32);
    pub fn lw_macos_engine_update_widgets(
        json_config: *const c_char,
        telemetry: *const LwTelemetry,
        media_title: *const c_char,
        playing: bool,
    );
    pub fn lw_macos_engine_update_lock_standby(
        json_config: *const c_char,
        command_mode: i32,
        media_title: *const c_char,
        playing: bool,
        bg_poster: *const c_char,
    );
    pub fn lw_macos_engine_register_hotkeys(
        enabled: bool,
        pause_hk: *const c_char,
        mute_hk: *const c_char,
        next_hk: *const c_char,
        prev_hk: *const c_char,
        radial_hk: *const c_char,
        lock_hk: *const c_char,
    );
}

pub fn cstr_buf_to_string(buf: &[c_char]) -> String {
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).to_string()
}
