//! Obsidian Atelier 4.0 — Frameless Studio Edition renderer.
//! Strict monochrome UI chrome (`R == G == B` for all `PALETTE` entries),
//! zero unnecessary boxes around words/controls, deep polar-aurora void with
//! 4-layer rotating dendritic snowfall, and photorealistic live previews for
//! Taskbar, Start Menu, Dynamic Island, Lock Screen, App Wheel (real shell
//! icons), and Desktop Widgets.

use crate::canvas::Canvas;
use crate::layout::{
    Rect, Scene, BTN_DESKTOP_TAB_EXPLORER, BTN_DESKTOP_TAB_PANELS, BTN_DESKTOP_TAB_WHEEL,
    BTN_LS_CHOOSE_WALLPAPER, BTN_LS_SOURCE_CURRENT,
    BTN_PREFS_TAB_ABOUT, BTN_PREFS_TAB_AUTOMATION, BTN_PREFS_TAB_GENERAL,
    BTN_PREF_PROF_ADAPTIVE, BTN_PREF_PROF_CINEMA, BTN_PREF_PROF_ECO, BTN_STUDIO_THEME_DARK,
    BTN_STUDIO_THEME_LIGHT, BTN_TB_COMBINE_BASE, BTN_TOPBAR_PREVIEW_MODE,
    CHK_TB_DOCK_ANIM, CHK_TB_HIDE_BELL, CHK_TB_HIDE_CHEVRON, CHK_TB_HIDE_CLOCK,
    CHK_TB_HIDE_DESKTOP, CHK_TB_HIDE_INPUT,
    DESKTOP_TAB_CURSORS, DESKTOP_TAB_EXPLORER, DESKTOP_TAB_LOCK_SCREEN, DESKTOP_TAB_SHELL_PANELS,
    DESKTOP_TAB_START_MENU, DESKTOP_TAB_STATS, DESKTOP_TAB_TASKBAR_TWEAKS,
    DESKTOP_TAB_TOP_BAR,
    DESKTOP_TAB_TOP_BAR_BEHAVIOR, DESKTOP_TAB_WHEEL, INSPECTOR_TAB_ADJUST, LIBRARY_ROW_HEIGHT,
    PAGE_DESKTOP, PAGE_PLAYLISTS, PAGE_PREFERENCES, PAGE_WALLPAPER, PAGE_WIDGETS,
    PREFS_TAB_ABOUT, PREFS_TAB_AUTOMATION,
};
use crate::snow::SnowField;
use crate::social_links::{SocialLink, SocialPlatform, WallpaperSource};
use litewall_core::speed::speed_fraction;
use litewall_core::widgets::WIDGET_ACCENT_PRESETS;
use litewall_win::imaging::Still;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

#[derive(Clone)]
pub struct View {
    pub page: i32,
    pub inspector_tab: i32,
    pub prefs_tab: i32,
    pub library_count: i32,
    pub library_total: i32,
    pub running: bool,
    pub playing: bool,
    pub paused: bool,
    pub busy: bool,
    pub playlist_count: i32,
    pub playlist_items: i32,
    pub playlist_open: bool,
    pub playlist_title: String,
    pub playlist_seconds: u32,
    pub fit: String,
    pub error: String,
    pub brand: Option<Arc<Still>>,
    pub preview: Option<Arc<Still>>,
    pub filename: String,
    pub resolution: String,
    pub rate: String,
    pub duration: String,
    pub size: String,
    pub codec: String,
    pub compatibility: String,
    pub has_meta: bool,
    pub telemetry: String,
    pub automation_summary: String,
    pub update_version: String,
    pub update_glow: f32,
    pub taskbar_style: String,
    pub widget_preview: Option<Arc<Still>>,
    pub widget_preview_summary: String,
    pub widget_preview_name: String,
    pub widget_scale_pct: u16,
    pub widget_enabled: bool,
    pub widget_active_surface: String,

    // Footer Auto-Optimize indicator & inline performance guidance
    pub auto_optimize_wallpapers: bool,
    pub adaptive_mode: String,
    pub is_high_load_source: bool,

    // Winter snowfall & interactive cursor torchlight
    pub snow_enabled: bool,
    pub snow_time: f32,
    pub cursor_x: f32,
    pub cursor_y: f32,
    pub cursor_active: bool,

    // Live Desktop preview state (real-time wired from App)
    pub tb_enabled: bool,
    pub tb_opacity: u8,
    pub tb_radius: u8,
    pub tb_floating: bool,
    pub tb_compact: bool,
    pub tb_rim: u8,
    pub tb_hide_border: bool,
    pub tb_adaptive_frost: bool,
    pub tb_solid_maximized: bool,
    pub tb_combine_mode: String,
    pub tb_dock_animation: bool,
    pub tb_dock_max_scale_pct: u8,
    pub tb_height_px: u8,
    pub tb_icon_scale_pct: u8,
    pub tb_hide_tray_show_desktop: bool,
    pub tb_hide_tray_bell: bool,
    pub tb_hide_tray_clock: bool,
    pub tb_hide_tray_input: bool,
    pub tb_hide_tray_chevron: bool,
    pub tb_tray_icon_spacing: u8,
    pub tb_overflow_grid_cols: u8,

    pub sm_enabled: bool,
    pub sm_style: String,
    pub sm_opacity: u8,
    pub sm_radius: u8,
    pub sm_float_gap: u8,
    pub sm_size: String,
    pub sm_hide_rec: bool,
    pub sm_hide_all_apps: bool,
    pub sm_hide_search: bool,
    pub sm_hide_footer: bool,
    pub sm_username: String,

    pub shell_preview_icons: Vec<(String, Option<Arc<Still>>)>,

    pub top_bar_enabled: bool,
    pub top_bar_mode: String,
    pub top_bar_surface: String,
    pub top_bar_mascot: String,
    pub top_bar_opacity: u8,
    pub top_bar_scale: u8,
    pub top_bar_glow_rgb: u32,
    pub top_bar_position: String,
    pub top_bar_custom_x_pct: u8,
    pub top_bar_custom_y_pct: u8,
    pub top_bar_preview_expanded: bool,
    pub top_bar_show_media: bool,
    pub top_bar_show_brightness: bool,
    pub top_bar_show_volume: bool,
    pub top_bar_show_shelf: bool,
    pub top_bar_show_focus: bool,
    pub top_bar_show_notifs: bool,
    pub top_bar_show_quick: bool,
    pub top_bar_show_battery: bool,

    pub cursor_enabled: bool,
    pub cursor_pack_idx: i32,
    pub cursor_pack_label: String,
    pub cursor_size_px: u16,
    pub cursor_ripple: bool,
    pub cursor_trail: bool,

    pub ls_standby: bool,
    pub ls_clock: bool,
    pub ls_date: bool,
    pub ls_weather: bool,
    pub ls_media: bool,
    pub ls_battery: bool,
    pub ls_clock_style: String,
    pub ls_24h: bool,
    pub ls_surface: String,
    pub ls_preview: Option<Arc<Still>>,
    pub ls_source_label: String,

    pub hud_enabled: bool,
    pub hud_style: String,
    pub hud_theme: String,
    pub hud_cpu: bool,
    pub hud_ram: bool,
    pub hud_gpu: bool,
    pub hud_net: bool,
    pub hud_ssd: bool,
    pub hud_clock: bool,
    pub hud_battery: bool,

    pub radial_enabled: bool,
    pub radial_radius: u16,
    pub radial_preview_items: Vec<(String, String, Option<Arc<Still>>)>,
    pub radial_selected_idx: i32,

    pub pnl_enabled: bool,
    pub pnl_style: String,
    pub pnl_cc_style: String,
    pub pnl_opacity: u8,
    pub pnl_blur: u8,
    pub pnl_radius: u8,
    pub pnl_tile_shape: String,
    pub pnl_hide_focus: bool,

    pub exp_enabled: bool,
    pub exp_blur: u8,
    pub exp_opacity: u8,
    pub exp_radius: u8,
    pub exp_drive_shape: String,
    pub exp_icon_style: String,
    pub exp_compact_tabs: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            page: 0,
            inspector_tab: 0,
            prefs_tab: 0,
            library_count: 0,
            library_total: 0,
            running: false,
            playing: false,
            paused: false,
            busy: false,
            playlist_count: 0,
            playlist_items: 0,
            playlist_open: false,
            playlist_title: String::new(),
            playlist_seconds: 0,
            fit: "fill".into(),
            error: String::new(),
            brand: None,
            preview: None,
            filename: String::new(),
            resolution: String::new(),
            rate: String::new(),
            duration: String::new(),
            size: String::new(),
            codec: String::new(),
            compatibility: String::new(),
            has_meta: false,
            telemetry: String::new(),
            automation_summary: String::new(),
            update_version: String::new(),
            update_glow: 0.85,
            taskbar_style: "shelf".into(),
            widget_preview: None,
            widget_preview_summary: String::new(),
            widget_preview_name: String::new(),
            widget_scale_pct: 100,
            widget_enabled: false,
            widget_active_surface: "clear".into(),
            auto_optimize_wallpapers: true,
            adaptive_mode: "balanced".into(),
            is_high_load_source: false,
            snow_enabled: true,
            snow_time: 0.0,
            cursor_x: 0.0,
            cursor_y: 0.0,
            cursor_active: false,
            tb_enabled: true,
            tb_opacity: 35,
            tb_radius: 14,
            tb_floating: true,
            tb_compact: false,
            tb_rim: 45,
            tb_hide_border: true,
            tb_adaptive_frost: true,
            tb_solid_maximized: false,
            tb_combine_mode: "always".into(),
            tb_dock_animation: false,
            tb_dock_max_scale_pct: 130,
            tb_height_px: 0,
            tb_icon_scale_pct: 100,
            tb_hide_tray_show_desktop: false,
            tb_hide_tray_bell: false,
            tb_hide_tray_clock: false,
            tb_hide_tray_input: false,
            tb_hide_tray_chevron: false,
            tb_tray_icon_spacing: 0,
            tb_overflow_grid_cols: 0,
            sm_enabled: true,
            sm_style: "bento".into(),
            sm_opacity: 42,
            sm_radius: 14,
            sm_float_gap: 0,
            sm_size: "compact".into(),
            sm_hide_rec: false,
            sm_hide_all_apps: true,
            sm_hide_search: false,
            sm_hide_footer: false,
            sm_username: "User".into(),
            shell_preview_icons: Vec::new(),
            top_bar_enabled: true,
            top_bar_mode: "notch".into(),
            top_bar_surface: "glass".into(),
            top_bar_mascot: "eyes".into(),
            top_bar_opacity: 72,
            top_bar_scale: 100,
            top_bar_glow_rgb: 0xFFFFFF,
            top_bar_position: "top-center".into(),
            top_bar_custom_x_pct: 50,
            top_bar_custom_y_pct: 0,
            top_bar_preview_expanded: true,
            top_bar_show_media: true,
            top_bar_show_brightness: true,
            top_bar_show_volume: true,
            top_bar_show_shelf: true,
            top_bar_show_focus: true,
            top_bar_show_notifs: true,
            top_bar_show_quick: true,
            top_bar_show_battery: true,
            cursor_enabled: false,
            cursor_pack_idx: 0,
            cursor_pack_label: "Azure Chrome".into(),
            cursor_size_px: 40,
            cursor_ripple: true,
            cursor_trail: false,
            ls_standby: false,
            ls_clock: true,
            ls_date: true,
            ls_weather: true,
            ls_media: true,
            ls_battery: true,
            ls_clock_style: "editorial".into(),
            ls_24h: false,
            ls_surface: "clear".into(),
            ls_preview: None,
            ls_source_label: "Desktop Wallpaper".into(),
            hud_enabled: false,
            hud_style: "bento".into(),
            hud_theme: "mono".into(),
            hud_cpu: true,
            hud_ram: true,
            hud_gpu: true,
            hud_net: true,
            hud_ssd: true,
            hud_clock: false,
            hud_battery: false,
            radial_enabled: false,
            radial_radius: 110,
            radial_preview_items: Vec::new(),
            radial_selected_idx: 0,
            pnl_enabled: true,
            pnl_style: "glass".into(),
            pnl_cc_style: "match".into(),
            pnl_opacity: 24,
            pnl_blur: 22,
            pnl_radius: 18,
            pnl_tile_shape: "rounded".into(),
            pnl_hide_focus: false,
            exp_enabled: true,
            exp_blur: 16,
            exp_opacity: 14,
            exp_radius: 10,
            exp_drive_shape: "pill".into(),
            exp_icon_style: "pill".into(),
            exp_compact_tabs: false,
        }
    }
}

#[derive(Default)]
pub struct Component {
    pub label: String,
    pub id: i32,
    pub enabled: bool,
    pub selected: bool,
    pub hover: bool,
    pub pressed: bool,
    pub focus: bool,
    pub primary: bool,
    pub toggle: bool,
    pub value: i32,
    pub low: i32,
    pub high: i32,
    pub image: Option<Arc<Still>>,
}

// Strict pure monochrome black & white palette (R == G == B for every constant).
pub(crate) const PURE_BLACK: u32 = 0x000000;
pub(crate) const VOID: u32 = 0x030303;
pub(crate) const BG: u32 = 0x050505;
pub(crate) const CHASSIS: u32 = 0x060606;
pub(crate) const SIDEBAR_BG: u32 = 0x070707;
pub(crate) const WELL: u32 = 0x090909;
pub(crate) const SURFACE: u32 = 0x0F0F0F;
pub(crate) const SURFACE_HI: u32 = 0x1C1C1C;
pub(crate) const SURFACE_ACTIVE: u32 = 0x242424;
pub(crate) const LINE: u32 = 0x232323;
pub(crate) const FAINT: u32 = 0x3D3D3D;
pub(crate) const MUTED: u32 = 0x767676;
pub(crate) const TEXT2: u32 = 0xA8A8A8;
pub(crate) const TEXT: u32 = 0xF5F5F5;
pub(crate) const WHITE: u32 = 0xFFFFFF;
pub(crate) const WHITE_HI: u32 = 0xE8E8E8;
pub(crate) const WHITE_PRESS: u32 = 0xCFCFCF;
pub(crate) const INK_DARK: u32 = 0x060606;

#[cfg(test)]
const PALETTE: &[(&str, u32)] = &[
    ("PURE_BLACK", PURE_BLACK),
    ("VOID", VOID),
    ("BG", BG),
    ("CHASSIS", CHASSIS),
    ("SIDEBAR_BG", SIDEBAR_BG),
    ("WELL", WELL),
    ("SURFACE", SURFACE),
    ("SURFACE_HI", SURFACE_HI),
    ("SURFACE_ACTIVE", SURFACE_ACTIVE),
    ("LINE", LINE),
    ("FAINT", FAINT),
    ("MUTED", MUTED),
    ("TEXT2", TEXT2),
    ("TEXT", TEXT),
    ("WHITE", WHITE),
    ("WHITE_HI", WHITE_HI),
    ("WHITE_PRESS", WHITE_PRESS),
    ("INK_DARK", INK_DARK),
];

fn whisper_divider(c: &mut Canvas, x1: f32, y: f32, x2: f32) {
    c.line_rgba(x1, y, x2, y, WHITE, 0.06, 1.0);
}

fn eyebrow(c: &mut Canvas, value: &str, r: Rect) {
    c.label_rgba(value, r, 9.5, WHITE, 0.42, true, false);
}

fn chevron(c: &mut Canvas, x: f32, y: f32, color: u32) {
    c.line(x, y, x + 4.0, y + 4.0, color, 1.3);
    c.line(x + 4.0, y + 4.0, x + 8.0, y, color, 1.3);
}

fn plus_icon(c: &mut Canvas, x: f32, y: f32, size: f32, color: u32) {
    c.line(x, y + size / 2.0, x + size, y + size / 2.0, color, 1.5);
    c.line(x + size / 2.0, y, x + size / 2.0, y + size, color, 1.5);
}

fn close_icon(c: &mut Canvas, cx: f32, cy: f32, r: f32, color: u32) {
    c.line(cx - r, cy - r, cx + r, cy + r, color, 1.4);
    c.line(cx + r, cy - r, cx - r, cy + r, color, 1.4);
}

fn refresh_icon(c: &mut Canvas, cx: f32, cy: f32, r: f32, color: u32) {
    let start = -PI * 0.65;
    let end = PI * 0.92;
    let steps = 14;
    let mut px = 0.0;
    let mut py = 0.0;
    for i in 0..=steps {
        let a = start + (end - start) * (i as f32 / steps as f32);
        let x = cx + a.cos() * r;
        let y = cy + a.sin() * r;
        if i > 0 {
            c.line(px, py, x, y, color, 1.5);
        }
        px = x;
        py = y;
    }
    let tip_x = cx + start.cos() * r;
    let tip_y = cy + start.sin() * r;
    c.line(tip_x, tip_y, tip_x - 3.8, tip_y - 1.2, color, 1.5);
    c.line(tip_x, tip_y, tip_x - 0.8, tip_y + 3.8, color, 1.5);
}

fn play_icon(c: &mut Canvas, x: f32, y: f32, size: f32, color: u32) {
    c.line(x, y, x, y + size, color, 1.7);
    c.line(x, y, x + size * 0.82, y + size / 2.0, color, 1.7);
    c.line(x + size * 0.82, y + size / 2.0, x, y + size, color, 1.7);
}

fn film_icon(c: &mut Canvas, cx: f32, cy: f32, size: f32, color: u32) {
    let frame = Rect::new(cx - size / 2.0, cy - size * 0.34, size, size * 0.68);
    c.border(frame, color, 1.2, 4.0);
    play_icon(
        c,
        frame.x + frame.w * 0.40,
        frame.y + frame.h * 0.32,
        frame.h * 0.36,
        color,
    );
}

fn star_icon(c: &mut Canvas, cx: f32, cy: f32, r: f32, color: u32) {
    let mut px = 0.0;
    let mut py = 0.0;
    for index in 0..=10 {
        let angle = -PI / 2.0 + index as f32 * PI / 5.0;
        let radius = if index % 2 != 0 { r * 0.42 } else { r };
        let x = cx + angle.cos() * radius;
        let y = cy + angle.sin() * radius;
        if index > 0 {
            c.line(px, py, x, y, color, 1.2);
        }
        px = x;
        py = y;
    }
}

fn pin_icon(c: &mut Canvas, cx: f32, cy: f32, r: f32, color: u32) {
    c.dot(cx, cy - r * 0.45, r * 0.46, color);
    c.line(cx, cy - r * 0.05, cx, cy + r * 0.55, color, 1.3);
    c.line(cx - r * 0.40, cy + r * 0.62, cx + r * 0.40, cy + r * 0.62, color, 1.3);
}

fn snowflake_icon(c: &mut Canvas, cx: f32, cy: f32, arm: f32, color: u32, alpha: f32) {
    for k in 0..3 {
        let a = k as f32 * (PI / 3.0);
        let dx = a.cos() * arm;
        let dy = a.sin() * arm;
        c.line_rgba(cx - dx, cy - dy, cx + dx, cy + dy, color, alpha, 1.25);
        for side in [-1.0_f32, 1.0] {
            let bx = cx + dx * 0.56 * side;
            let by = cy + dy * 0.56 * side;
            let b1 = a + 0.72 * side;
            let b2 = a - 0.72 * side;
            let bl = arm * 0.34;
            c.line_rgba(bx, by, bx + b1.cos() * bl, by + b1.sin() * bl, color, alpha, 0.95);
            c.line_rgba(bx, by, bx + b2.cos() * bl, by + b2.sin() * bl, color, alpha, 0.95);
        }
    }
}

fn nav_icon(c: &mut Canvas, kind: i32, cx: f32, cy: f32, size: f32, color: u32) {
    let x = cx - size * 0.5;
    let y = cy - size * 0.5;
    match kind {
        0 => {
            c.border(Rect::new(x, y + 1.5, size, size - 4.0), color, 1.35, 2.5);
            c.dot(x + size * 0.30, y + size * 0.36, 1.3, color);
            c.line(x + 2.5, y + size - 5.2, x + size * 0.52, y + size * 0.46, color, 1.25);
            c.line(x + size * 0.52, y + size * 0.46, x + size - 2.5, y + size - 5.2, color, 1.25);
        }
        1 => {
            for index in 0..3 {
                let yy = y + 3.2 + index as f32 * (size - 6.4) / 2.0;
                c.dot(x + 2.0, yy, 1.3, color);
                c.line(x + 6.2, yy, x + size, yy, color, 1.35);
            }
        }
        2 => {
            c.line(x, y + 3.0, x + size, y + 3.0, color, 1.3);
            c.line(x, y + size * 0.5, x + size, y + size * 0.5, color, 1.3);
            c.line(x, y + size - 3.0, x + size, y + size - 3.0, color, 1.3);
            c.dot(x + size * 0.32, y + 3.0, 2.1, color);
            c.dot(x + size * 0.72, y + size * 0.5, 2.1, color);
            c.dot(x + size * 0.42, y + size - 3.0, 2.1, color);
        }
        3 => {
            c.border(Rect::new(x + 0.5, y + 1.5, size - 1.0, size - 5.0), color, 1.35, 2.5);
            c.line(cx - 4.0, y + size - 1.2, cx + 4.0, y + size - 1.2, color, 1.5);
            c.fill(Rect::new(cx - 4.5, y + size - 6.2, 9.0, 1.8), color, 0.9);
        }
        _ => {
            c.fill(Rect::new(x + 0.5, y + 1.5, 7.8, 5.4), color, 1.5);
            c.border(Rect::new(x + 9.8, y + 1.5, 4.7, 5.4), color, 1.2, 1.2);
            c.border(Rect::new(x + 0.5, y + 8.4, 14.0, 5.0), color, 1.2, 1.5);
        }
    }
}

fn fit_glyph(c: &mut Canvas, r: Rect, label: &str, selected: bool, color: u32) {
    let w = 28.0_f32.min(r.w - 12.0);
    let h = w * 0.52;
    let x = r.x + (r.w - w) / 2.0;
    let y = r.y + 6.0;
    let ink = if selected { WHITE } else { color };
    c.border_rgba(
        Rect::new(x, y, w, h),
        WHITE,
        if selected { 0.85 } else { 0.26 },
        1.0,
        2.0,
    );
    match label {
        "Fill" => c.fill(Rect::new(x + 2.2, y + 2.2, w - 4.4, h - 4.4), ink, 1.0),
        "Fit" => c.fill(Rect::new(x + 5.5, y + 3.5, w - 11.0, h - 7.0), ink, 1.0),
        "Center" => c.fill(
            Rect::new(x + w * 0.27, y + h * 0.27, w * 0.46, h * 0.46),
            ink,
            1.0,
        ),
        _ => c.fill(Rect::new(x + 2.0, y + 3.0, w - 4.0, h - 6.0), ink, 1.0),
    }
}

fn taskbar_style_glyph(c: &mut Canvas, r: Rect, id: i32, selected: bool, color: u32) {
    let fw = 46.0_f32.min(r.w - 16.0);
    let fh = 20.0;
    let fx = r.x + (r.w - fw) / 2.0;
    let fy = r.y + 6.0;
    let ink = if selected { WHITE } else { color };
    c.fill_rgba(Rect::new(fx, fy, fw, fh), PURE_BLACK, 0.42, 4.0);
    c.border_rgba(Rect::new(fx, fy, fw, fh), WHITE, if selected { 0.35 } else { 0.12 }, 1.0, 4.0);
    match id {
        402 => {
            let iy = fy + fh - 5.5;
            for i in 0..4 {
                c.fill(Rect::new(fx + 9.0 + i as f32 * 8.0, iy, 4.2, 2.5), ink, 0.8);
            }
        }
        403 => {
            let pw = 34.0;
            let px = fx + (fw - pw) / 2.0;
            let py = fy + fh - 8.2;
            c.fill(Rect::new(px, py, pw, 6.0), SURFACE_ACTIVE, 3.0);
            c.border_rgba(Rect::new(px, py, pw, 6.0), ink, 0.85, 0.9, 3.0);
            for i in 0..3 {
                c.fill(Rect::new(px + 4.0 + i as f32 * 5.0, py + 2.0, 3.0, 2.0), ink, 0.7);
            }
            c.fill(Rect::new(px + 22.0, py + 2.2, 7.5, 1.6), TEXT2, 0.7);
        }
        404 => {
            let iy = fy + fh - 7.5;
            for i in 0..3 {
                let tx = fx + 8.0 + i as f32 * 6.8;
                c.fill(Rect::new(tx, iy, 4.8, 4.8), SURFACE_ACTIVE, 1.2);
                c.border_rgba(Rect::new(tx, iy, 4.8, 4.8), ink, 0.85, 0.8, 1.2);
            }
            for (tx, tw) in [(fx + fw - 14.5, 4.8), (fx + fw - 8.4, 5.4)] {
                c.fill(Rect::new(tx, iy, tw, 4.8), SURFACE_ACTIVE, 1.2);
                c.border_rgba(Rect::new(tx, iy, tw, 4.8), ink, 0.85, 0.8, 1.2);
            }
        }
        620 => {
            c.fill(Rect::new(fx + 6.0, fy + fh - 7.5, 19.0, 5.5), SURFACE_ACTIVE, 2.7);
            c.border_rgba(Rect::new(fx + 6.0, fy + fh - 7.5, 19.0, 5.5), ink, 0.88, 0.9, 2.7);
            c.fill(Rect::new(fx + fw - 16.0, fy + fh - 7.5, 11.5, 5.5), SURFACE_ACTIVE, 2.7);
            c.border_rgba(Rect::new(fx + fw - 16.0, fy + fh - 7.5, 11.5, 5.5), ink, 0.88, 0.9, 2.7);
        }
        621 => {
            c.fill(Rect::new(fx + 7.5, fy + fh - 6.5, 18.0, 6.0), SURFACE_HI, 2.4);
            c.line(fx + 8.5, fy + fh - 6.5, fx + 24.5, fy + fh - 6.5, WHITE, 1.0);
            c.fill(Rect::new(fx + fw - 14.0, fy + fh - 6.5, 12.0, 6.0), SURFACE_HI, 2.4);
            c.line(fx + fw - 13.0, fy + fh - 6.5, fx + fw - 3.0, fy + fh - 6.5, WHITE, 1.0);
        }
        _ => {
            let nw = 22.0;
            let nx = fx + (fw - nw) / 2.0;
            c.fill(Rect::new(nx, fy + fh - 7.0, nw, 6.5), PURE_BLACK, 2.6);
            c.border_rgba(Rect::new(nx, fy + fh - 7.0, nw, 6.5), ink, 0.88, 0.9, 2.6);
        }
    }
}

fn taskbar_combine_glyph(c: &mut Canvas, r: Rect, idx: i32, selected: bool, color: u32) {
    let fw = 62.0_f32.min(r.w - 14.0);
    let fh = 24.0;
    let fx = r.x + (r.w - fw) * 0.5;
    let fy = r.y + 6.0;
    let ink = if selected { WHITE } else { color };
    c.fill_rgba(Rect::new(fx, fy, fw, fh), PURE_BLACK, 0.44, 5.0);
    c.border_rgba(Rect::new(fx, fy, fw, fh), WHITE, if selected { 0.42 } else { 0.14 }, 0.9, 5.0);
    let iy = fy + fh - 11.0;
    let ih = 7.5;
    match idx {
        0 => {
            // Icons only: 4 compact squares
            let total = 4.0 * 7.5 + 3.0 * 4.0;
            let sx = fx + (fw - total) * 0.5;
            for i in 0..4 {
                let tx = sx + i as f32 * 11.5;
                c.fill_rgba(Rect::new(tx, iy, 7.5, ih), SURFACE_ACTIVE, 0.95, 2.0);
                c.border_rgba(Rect::new(tx, iy, 7.5, ih), ink, 0.82, 0.8, 2.0);
                if i == 1 {
                    c.fill(Rect::new(tx + 1.5, iy + ih - 1.5, 4.5, 1.1), WHITE, 0.5);
                }
            }
        }
        1 => {
            // When full: 1 labeled capsule + 2 compact icon tiles
            let total = 22.0 + 3.5 + 7.5 + 3.5 + 7.5;
            let sx = fx + (fw - total) * 0.5;
            let p0 = Rect::new(sx, iy, 22.0, ih);
            c.fill_rgba(p0, SURFACE_ACTIVE, 0.95, 2.5);
            c.border_rgba(p0, ink, 0.88, 0.85, 2.5);
            c.fill_rgba(Rect::new(p0.x + 2.4, p0.y + 2.0, 3.5, 3.5), ink, 0.92, 0.8);
            c.fill_rgba(Rect::new(p0.x + 7.8, p0.y + 2.9, 11.2, 1.7), ink, 0.72, 0.8);
            for k in 0..2 {
                let tx = p0.right() + 3.5 + k as f32 * 11.0;
                c.fill_rgba(Rect::new(tx, iy, 7.5, ih), SURFACE_ACTIVE, 0.88, 2.0);
                c.border_rgba(Rect::new(tx, iy, 7.5, ih), ink, 0.74, 0.75, 2.0);
            }
        }
        _ => {
            // With labels: 2 wide icon + text pills
            let pw = ((fw - 13.0) * 0.5).clamp(18.0, 26.0);
            let sx = fx + (fw - (pw * 2.0 + 3.5)) * 0.5;
            for k in 0..2 {
                let p = Rect::new(sx + k as f32 * (pw + 3.5), iy, pw, ih);
                c.fill_rgba(p, SURFACE_ACTIVE, 0.95, 2.5);
                c.border_rgba(p, ink, if k == 0 { 0.92 } else { 0.76 }, 0.85, 2.5);
                c.fill_rgba(Rect::new(p.x + 2.4, p.y + 2.0, 3.5, 3.5), ink, 0.92, 0.8);
                c.fill_rgba(Rect::new(p.x + 7.8, p.y + 2.9, (pw - 10.6).max(5.0), 1.7), ink, 0.72, 0.8);
            }
        }
    }
}

fn taskbar_tweak_toggle_icon(c: &mut Canvas, id: i32, x: f32, y: f32, size: f32, color: u32) {
    let cx = x + size * 0.5;
    let cy = y + size * 0.5;
    match id {
        CHK_TB_DOCK_ANIM => {
            // 3-bar magnification wave
            c.fill_rgba(Rect::new(x + 1.0, cy + 0.5, 2.6, 4.0), color, 0.72, 1.0);
            c.fill_rgba(Rect::new(cx - 1.8, y + 1.5, 3.6, size - 3.0), color, 0.96, 1.2);
            c.fill_rgba(Rect::new(x + size - 3.6, cy + 0.5, 2.6, 4.0), color, 0.72, 1.0);
        }
        CHK_TB_HIDE_CHEVRON => {
            c.line_rgba(cx - 3.5, cy + 1.6, cx, cy - 2.0, color, 0.92, 1.3);
            c.line_rgba(cx, cy - 2.0, cx + 3.5, cy + 1.6, color, 0.92, 1.3);
        }
        CHK_TB_HIDE_INPUT => {
            let r = Rect::new(x + 1.2, y + 1.6, size - 2.4, size - 3.2);
            c.border_rgba(r, color, 0.88, 1.0, 2.2);
            c.label_rgba("A", r, 7.2, color, 0.94, true, true);
        }
        CHK_TB_HIDE_CLOCK => {
            c.circle_rgba(cx, cy, size * 0.40, color, 0.90, 1.1);
            c.line_rgba(cx, cy, cx, cy - 2.8, color, 0.92, 1.05);
            c.line_rgba(cx, cy, cx + 2.4, cy + 0.8, color, 0.88, 1.05);
        }
        CHK_TB_HIDE_BELL => {
            c.fill_rgba(Rect::new(cx - 2.8, y + 2.5, 5.6, 5.0), color, 0.84, 2.6);
            c.line_rgba(cx - 4.0, y + 7.8, cx + 4.0, y + 7.8, color, 0.92, 1.2);
            c.dot_rgba(cx, y + 9.8, 1.15, color, 0.92);
        }
        _ => {
            // Show Desktop corner sliver
            c.border_rgba(Rect::new(x + 1.0, y + 2.0, size - 2.0, size - 4.0), color, 0.72, 0.95, 2.0);
            c.fill_rgba(Rect::new(x + size - 3.4, y + 3.0, 1.8, size - 6.0), color, 0.96, 0.8);
        }
    }
}

fn start_menu_style_glyph(c: &mut Canvas, r: Rect, id: i32, selected: bool, color: u32) {
    let fw = 48.0_f32.min(r.w - 16.0);
    let fh = 20.0;
    let fx = r.x + (r.w - fw) / 2.0;
    let fy = r.y + 6.0;
    let ink = if selected { WHITE } else { color };
    c.fill_rgba(Rect::new(fx, fy, fw, fh), PURE_BLACK, 0.42, 4.0);
    c.border_rgba(Rect::new(fx, fy, fw, fh), WHITE, if selected { 0.35 } else { 0.12 }, 1.0, 4.0);
    let (pw, py, ph) = match id {
        465 => (26.0, fy + 2.2, fh - 4.4),
        628 => (24.0, fy + 4.8, fh - 5.2),
        630 => (20.0, fy + 2.8, fh - 5.2),
        _ => (24.0, fy + 2.6, fh - 5.2),
    };
    let px = fx + (fw - pw) / 2.0;
    match id {
        465 => {
            c.fill(Rect::new(px, py, pw, ph), SURFACE, 3.6);
            c.border_rgba(Rect::new(px, py, pw, ph), ink, 0.88, 0.9, 3.6);
        }
        466 => {
            c.fill(Rect::new(px, py, pw, ph), TEXT2, 2.8);
        }
        467 => {
            c.border_rgba(Rect::new(px, py, pw, ph), ink, 0.55, 0.9, 3.0);
        }
        628 => {
            c.fill(Rect::new(px, py, pw, ph), SURFACE_ACTIVE, 2.2);
            c.line(px + 2.0, py, px + pw - 2.0, py, WHITE, 1.3);
        }
        629 => {
            c.border(Rect::new(px, py, pw, ph), WHITE, 1.15, 1.2);
        }
        _ => {
            c.fill(Rect::new(px, py, pw, ph), PURE_BLACK, 2.2);
            c.border_rgba(Rect::new(px, py, pw, ph), ink, 0.85, 0.9, 2.2);
        }
    }
    let dot_ink = if id == 466 { INK_DARK } else { ink };
    let sx = px + (pw - 13.6) / 2.0;
    let sy = py + (ph - 6.6) / 2.0;
    for row in 0..2 {
        for col in 0..3 {
            c.fill(Rect::new(sx + col as f32 * 5.2, sy + row as f32 * 4.0, 3.2, 2.4), dot_ink, 0.7);
        }
    }
}

fn cursor_pack_glyph(c: &mut Canvas, r: Rect, idx: i32, selected: bool, color: u32) {
    let ink = if selected { WHITE } else { color };
    let cx = r.x + r.w * 0.5;
    let cy = r.y + 17.0;
    match idx {
        0 => {
            c.line(cx - 4.5, cy - 6.5, cx + 6.0, cy - 0.5, ink, 1.7);
            c.line(cx - 4.5, cy - 6.5, cx - 1.5, cy + 6.5, ink, 1.7);
            c.line(cx - 1.5, cy + 6.5, cx + 1.5, cy + 1.5, ink, 1.3);
            c.line(cx + 1.5, cy + 1.5, cx + 6.0, cy - 0.5, ink, 1.3);
        }
        1 => {
            for k in 0..5 {
                let a = -PI * 0.5 + k as f32 * (TAU / 5.0);
                c.dot(cx + a.cos() * 4.4, cy + a.sin() * 4.4, 2.2, ink);
            }
            c.dot(cx, cy, 1.5, if selected { SURFACE_ACTIVE } else { BG });
        }
        2 => {
            c.border(Rect::new(cx - 4.8, cy - 1.2, 9.6, 7.6), ink, 1.3, 3.8);
            c.border(Rect::new(cx - 4.4, cy - 7.4, 3.4, 6.8), ink, 1.2, 1.7);
            c.border(Rect::new(cx + 1.0, cy - 7.4, 3.4, 6.8), ink, 1.2, 1.7);
        }
        3 => {
            c.line(cx - 5.2, cy - 6.0, cx + 3.2, cy + 1.2, ink, 1.4);
            c.line(cx - 5.2, cy - 6.0, cx - 2.6, cy + 5.8, ink, 1.4);
            c.line(cx - 2.6, cy + 5.8, cx + 3.2, cy + 1.2, ink, 1.2);
            c.line(cx + 5.6, cy - 6.0, cx + 5.6, cy - 1.5, ink, 1.2);
            c.line(cx + 5.6, cy + 1.5, cx + 5.6, cy + 5.5, ink, 1.2);
        }
        4 => {
            c.dot(cx - 2.6, cy + 3.4, 2.5, ink);
            c.line(cx - 0.6, cy + 3.0, cx - 0.6, cy - 5.2, ink, 1.4);
            c.line(cx - 0.6, cy - 5.2, cx + 5.2, cy - 3.6, ink, 1.4);
            c.line(cx + 5.2, cy - 3.6, cx + 5.2, cy + 1.6, ink, 1.4);
            c.dot(cx + 3.2, cy + 2.0, 2.3, ink);
        }
        5 => {
            c.border(Rect::new(cx - 5.4, cy - 3.2, 10.8, 9.2), ink, 1.3, 4.4);
            c.line(cx - 4.8, cy - 1.8, cx - 4.2, cy - 7.0, ink, 1.3);
            c.line(cx - 4.2, cy - 7.0, cx - 1.0, cy - 3.4, ink, 1.3);
            c.line(cx + 4.8, cy - 1.8, cx + 4.2, cy - 7.0, ink, 1.3);
            c.line(cx + 4.2, cy - 7.0, cx + 1.0, cy - 3.4, ink, 1.3);
            c.dot(cx - 2.2, cy + 1.4, 1.2, ink);
            c.dot(cx + 2.2, cy + 1.4, 1.2, ink);
        }
        6 => {
            c.fill(Rect::new(cx - 5.0, cy - 6.0, 4.0, 11.0), ink, 0.0);
            c.fill(Rect::new(cx - 1.0, cy - 3.0, 4.0, 6.0), ink, 0.0);
            c.fill(Rect::new(cx + 3.0, cy, 3.0, 3.0), ink, 0.0);
        }
        _ => {
            c.line(cx - 4.6, cy - 6.4, cx + 5.4, cy + 1.8, ink, 1.6);
            c.line(cx - 4.6, cy - 6.4, cx - 1.2, cy + 6.4, ink, 1.6);
            c.line(cx - 1.2, cy + 6.4, cx + 5.4, cy + 1.8, ink, 1.6);
        }
    }
}

fn hud_metric_icon(c: &mut Canvas, kind: i32, x: f32, y: f32, size: f32, color: u32) {
    match kind {
        0 => {
            c.border(Rect::new(x + 2.0, y + 2.0, size - 4.0, size - 4.0), color, 1.2, 2.0);
            c.fill(Rect::new(x + 4.5, y + 4.5, size - 9.0, size - 9.0), color, 0.8);
        }
        1 => {
            for i in 0..3 {
                c.fill(Rect::new(x + 1.5 + i as f32 * 3.8, y + 2.0, 2.2, size - 4.0), color, 0.8);
            }
        }
        2 => {
            c.border(Rect::new(x + 1.0, y + 2.0, size - 2.0, size - 4.0), color, 1.2, 2.5);
            c.dot(x + size * 0.5, y + size * 0.5, 1.9, color);
        }
        3 => {
            let lx = x + size * 0.32;
            let rx = x + size * 0.68;
            c.line(lx, y + 2.0, lx, y + size - 2.0, color, 1.2);
            c.line(rx, y + 2.0, rx, y + size - 2.0, color, 1.2);
            c.line(lx - 2.0, y + 4.4, lx, y + 2.0, color, 1.1);
            c.line(rx + 2.0, y + size - 4.4, rx, y + size - 2.0, color, 1.1);
        }
        _ => {
            c.border(Rect::new(x + 1.5, y + 2.5, size - 3.0, size - 5.0), color, 1.2, 2.5);
            c.dot(x + size - 4.5, y + size * 0.5, 1.2, color);
        }
    }
}

/// Vector app icons for realistic miniature Windows 11 Taskbar & Start Menu previews.
fn mini_win_logo(c: &mut Canvas, cx: f32, cy: f32, size: f32, rgb: u32, alpha: f32) {
    let half = (size - 1.4) * 0.5;
    let x = cx - size * 0.5;
    let y = cy - size * 0.5;
    c.fill_rgba(Rect::new(x, y, half, half), rgb, alpha, 0.9);
    c.fill_rgba(Rect::new(x + half + 1.4, y, half, half), rgb, alpha, 0.9);
    c.fill_rgba(Rect::new(x, y + half + 1.4, half, half), rgb, alpha, 0.9);
    c.fill_rgba(Rect::new(x + half + 1.4, y + half + 1.4, half, half), rgb, alpha, 0.9);
}

fn mini_search_icon(c: &mut Canvas, cx: f32, cy: f32, r: f32, rgb: u32, alpha: f32) {
    c.circle_rgba(cx - 0.8, cy - 0.8, r, rgb, alpha, 1.15);
    c.line_rgba(cx + r * 0.45, cy + r * 0.45, cx + r * 1.35, cy + r * 1.35, rgb, alpha, 1.2);
}

fn mini_vector_app_icon(c: &mut Canvas, kind: usize, cx: f32, cy: f32, s: f32, rgb: u32, alpha: f32) {
    let h = s * 0.5;
    match kind % 12 {
        0 => {
            // Globe / Browser
            c.circle_rgba(cx, cy, h, rgb, alpha, 1.2);
            c.line_rgba(cx - h, cy, cx + h, cy, rgb, alpha * 0.72, 0.9);
            c.line_rgba(cx, cy - h, cx, cy + h, rgb, alpha * 0.72, 0.9);
        }
        1 => {
            // Folder / Files
            c.fill_rgba(Rect::new(cx - h, cy - h * 0.85, h * 0.9, 2.4), rgb, alpha, 0.8);
            c.border_rgba(Rect::new(cx - h, cy - h * 0.45, s, s * 0.72), rgb, alpha, 1.15, 2.0);
        }
        2 => {
            // Code brackets <>
            c.line_rgba(cx - h * 0.25, cy - h * 0.6, cx - h * 0.85, cy, rgb, alpha, 1.25);
            c.line_rgba(cx - h * 0.85, cy, cx - h * 0.25, cy + h * 0.6, rgb, alpha, 1.25);
            c.line_rgba(cx + h * 0.25, cy - h * 0.6, cx + h * 0.85, cy, rgb, alpha, 1.25);
            c.line_rgba(cx + h * 0.85, cy, cx + h * 0.25, cy + h * 0.6, rgb, alpha, 1.25);
        }
        3 => {
            // Terminal >_
            c.border_rgba(Rect::new(cx - h, cy - h * 0.8, s, s * 0.82), rgb, alpha * 0.7, 1.0, 2.0);
            c.line_rgba(cx - h * 0.55, cy - 2.2, cx - 1.2, cy + 0.2, rgb, alpha, 1.15);
            c.line_rgba(cx - 1.2, cy + 0.2, cx - h * 0.55, cy + 2.6, rgb, alpha, 1.15);
            c.line_rgba(cx + 0.4, cy + 2.6, cx + h * 0.55, cy + 2.6, rgb, alpha, 1.15);
        }
        4 => {
            // Music note
            c.dot_rgba(cx - 2.2, cy + 3.0, 2.0, rgb, alpha);
            c.line_rgba(cx - 0.5, cy + 2.8, cx - 0.5, cy - 4.2, rgb, alpha, 1.25);
            c.line_rgba(cx - 0.5, cy - 4.2, cx + 3.6, cy - 3.0, rgb, alpha, 1.25);
            c.line_rgba(cx + 3.6, cy - 3.0, cx + 3.6, cy + 2.0, rgb, alpha, 1.2);
            c.dot_rgba(cx + 1.9, cy + 2.2, 1.9, rgb, alpha);
        }
        5 => {
            // Photos landscape
            c.border_rgba(Rect::new(cx - h, cy - h * 0.75, s, s * 0.78), rgb, alpha, 1.1, 2.0);
            c.dot_rgba(cx - h * 0.35, cy - h * 0.25, 1.1, rgb, alpha);
            c.line_rgba(cx - h + 1.8, cy + h * 0.45, cx + 0.5, cy - 0.4, rgb, alpha, 1.0);
            c.line_rgba(cx + 0.5, cy - 0.4, cx + h - 1.8, cy + h * 0.45, rgb, alpha, 1.0);
        }
        6 => {
            // Notes lines
            c.border_rgba(Rect::new(cx - h * 0.85, cy - h, s * 0.82, s), rgb, alpha * 0.85, 1.05, 1.8);
            for k in 0..3 {
                let ly = cy - 2.6 + k as f32 * 2.6;
                c.line_rgba(cx - 3.2, ly, cx + 3.2, ly, rgb, alpha, 0.9);
            }
        }
        7 => {
            // Settings gear
            c.circle_rgba(cx, cy, h * 0.68, rgb, alpha, 1.3);
            c.dot_rgba(cx, cy, 1.6, rgb, alpha);
        }
        8 => {
            // Mail envelope
            c.border_rgba(Rect::new(cx - h, cy - h * 0.65, s, s * 0.68), rgb, alpha, 1.1, 1.6);
            c.line_rgba(cx - h, cy - h * 0.65, cx, cy + 0.5, rgb, alpha, 1.0);
            c.line_rgba(cx + h, cy - h * 0.65, cx, cy + 0.5, rgb, alpha, 1.0);
        }
        9 => {
            // Calendar
            c.border_rgba(Rect::new(cx - h, cy - h * 0.72, s, s * 0.80), rgb, alpha, 1.1, 1.8);
            c.fill_rgba(Rect::new(cx - h, cy - h * 0.72, s, 2.8), rgb, alpha * 0.85, 1.0);
        }
        10 => {
            // Store bag
            c.border_rgba(Rect::new(cx - h * 0.8, cy - h * 0.35, s * 0.8, s * 0.72), rgb, alpha, 1.1, 1.6);
            c.circle_rgba(cx, cy - h * 0.55, 2.4, rgb, alpha, 1.0);
        }
        _ => {
            // Diamond / App emblem
            c.line_rgba(cx, cy - h, cx + h, cy, rgb, alpha, 1.25);
            c.line_rgba(cx + h, cy, cx, cy + h, rgb, alpha, 1.25);
            c.line_rgba(cx, cy + h, cx - h, cy, rgb, alpha, 1.25);
            c.line_rgba(cx - h, cy, cx, cy - h, rgb, alpha, 1.25);
        }
    }
}

fn mini_tray_cluster(c: &mut Canvas, right_x: f32, cy: f32, rgb: u32, alpha: f32, time_str: &str) {
    c.label_rgba(time_str, Rect::new(right_x - 36.0, cy - 8.0, 32.0, 16.0), 8.2, rgb, alpha, true, true);
    // Battery glyph
    let bx = right_x - 51.0;
    c.border_rgba(Rect::new(bx, cy - 3.2, 11.0, 6.4), rgb, alpha * 0.85, 0.9, 1.4);
    c.fill_rgba(Rect::new(bx + 1.8, cy - 1.6, 6.2, 3.2), rgb, alpha, 0.6);
    c.fill_rgba(Rect::new(bx + 11.4, cy - 1.5, 1.2, 3.0), rgb, alpha * 0.75, 0.5);
    // Speaker glyph
    let sx = right_x - 63.0;
    c.fill_rgba(Rect::new(sx, cy - 2.2, 2.8, 4.4), rgb, alpha, 0.5);
    c.line_rgba(sx + 2.8, cy - 2.0, sx + 5.2, cy - 3.6, rgb, alpha, 1.0);
    c.line_rgba(sx + 2.8, cy + 2.0, sx + 5.2, cy + 3.6, rgb, alpha, 1.0);
    c.line_rgba(sx + 5.2, cy - 3.6, sx + 5.2, cy + 3.6, rgb, alpha, 1.0);
    // Wi-Fi arcs (stacked dots/lines)
    let wx = right_x - 74.0;
    c.dot_rgba(wx, cy + 2.6, 1.0, rgb, alpha);
    c.line_rgba(wx - 2.4, cy + 0.5, wx + 2.4, cy + 0.5, rgb, alpha * 0.85, 1.0);
    c.line_rgba(wx - 4.0, cy - 2.0, wx + 4.0, cy - 2.0, rgb, alpha * 0.75, 1.0);
}

fn mini_taskbar_tray_cluster(
    c: &mut Canvas,
    right_x: f32,
    cy: f32,
    rgb: u32,
    alpha: f32,
    time_str: &str,
    v: &View,
) -> Option<f32> {
    let gap = 2.0 + (f32::from(v.tb_tray_icon_spacing.min(16)) / 16.0) * 5.0;
    let mut rx = right_x;
    if !v.tb_hide_tray_show_desktop {
        c.fill_rgba(Rect::new(rx - 2.0, cy - 5.5, 1.6, 11.0), rgb, alpha * 0.58, 0.8);
        rx -= 4.5;
    }
    if !v.tb_hide_tray_bell {
        let bx = rx - 5.0;
        c.fill_rgba(Rect::new(bx - 2.0, cy - 2.5, 4.0, 3.6), rgb, alpha * 0.82, 1.8);
        c.line_rgba(bx - 3.0, cy + 1.4, bx + 3.0, cy + 1.4, rgb, alpha * 0.88, 1.0);
        c.dot_rgba(bx, cy + 2.8, 0.9, rgb, alpha * 0.88);
        rx -= 10.0 + gap * 0.5;
    }
    if !v.tb_hide_tray_clock {
        c.label_rgba(time_str, Rect::new(rx - 28.0, cy - 7.5, 28.0, 15.0), 7.8, rgb, alpha, true, true);
        rx -= 29.0 + gap * 0.6;
    }
    // Battery glyph
    let bx = rx - 12.0;
    c.border_rgba(Rect::new(bx, cy - 3.0, 10.0, 6.0), rgb, alpha * 0.85, 0.85, 1.3);
    c.fill_rgba(Rect::new(bx + 1.6, cy - 1.5, 5.6, 3.0), rgb, alpha, 0.5);
    c.fill_rgba(Rect::new(bx + 10.4, cy - 1.4, 1.2, 2.8), rgb, alpha * 0.75, 0.5);
    rx = bx - (2.0 + gap * 0.45);
    // Speaker glyph
    let sx = rx - 7.0;
    c.fill_rgba(Rect::new(sx, cy - 2.0, 2.5, 4.0), rgb, alpha, 0.5);
    c.line_rgba(sx + 2.5, cy - 1.8, sx + 4.8, cy - 3.3, rgb, alpha, 0.95);
    c.line_rgba(sx + 2.5, cy + 1.8, sx + 4.8, cy + 3.3, rgb, alpha, 0.95);
    c.line_rgba(sx + 4.8, cy - 3.3, sx + 4.8, cy + 3.3, rgb, alpha, 0.95);
    rx = sx - (2.0 + gap * 0.45);
    // Wi-Fi arcs
    let wx = rx - 4.0;
    c.dot_rgba(wx, cy + 2.4, 0.95, rgb, alpha);
    c.line_rgba(wx - 2.2, cy + 0.4, wx + 2.2, cy + 0.4, rgb, alpha * 0.85, 0.95);
    c.line_rgba(wx - 3.6, cy - 1.9, wx + 3.6, cy - 1.9, rgb, alpha * 0.75, 0.95);
    rx = wx - (5.0 + gap * 0.45);
    if !v.tb_hide_tray_input {
        c.label_rgba("EN", Rect::new(rx - 14.0, cy - 7.0, 14.0, 14.0), 6.8, rgb, alpha * 0.82, true, true);
        rx -= 14.5 + gap * 0.4;
    }
    if !v.tb_hide_tray_chevron {
        let cx = rx - 5.0;
        c.line_rgba(cx - 2.8, cy + 1.2, cx, cy - 1.6, rgb, alpha * 0.82, 1.05);
        c.line_rgba(cx, cy - 1.6, cx + 2.8, cy + 1.2, rgb, alpha * 0.82, 1.05);
        Some(cx)
    } else {
        None
    }
}

fn draw_taskbar_tweaks_diagrams(c: &mut Canvas, pad: f32, riw: f32, rhalf: f32, v: &View) {
    let draw_well = |c: &mut Canvas, r: Rect| {
        c.fill_rgba(r, PURE_BLACK, 0.30, 8.0);
        c.border_rgba(r, WHITE, 0.10, 0.8, 8.0);
    };

    // 1. Dock-Wave Magnification Mini Diagram (y=192..222, left col)
    let dock_r = Rect::new(pad, 192.0, rhalf, 30.0);
    draw_well(c, dock_r);
    let max_sc = (f32::from(v.tb_dock_max_scale_pct.clamp(110, 155)) / 100.0).clamp(1.1, 1.55);
    let base_sq = 7.5;
    let rail_y = dock_r.bottom() - 5.0;
    c.line_rgba(dock_r.x + 8.0, rail_y + 1.2, dock_r.x + 76.0, rail_y + 1.2, WHITE, 0.14, 1.0);
    for i in 0..5 {
        let dist = (i as f32 - 2.0).abs();
        let boost = if v.tb_dock_animation {
            let t = (dist / 2.2).clamp(0.0, 1.0);
            ((1.0 - t) * std::f32::consts::FRAC_PI_2).sin().powi(2)
        } else {
            0.0
        };
        let sz = base_sq * (1.0 + (max_sc - 1.0) * boost * 1.45);
        let cx = dock_r.x + 14.0 + i as f32 * 14.0;
        let sq = Rect::new(cx - sz * 0.5, rail_y - sz - boost * 2.2, sz, sz);
        let is_peak = v.tb_dock_animation && i == 2;
        c.fill_rgba(sq, WHITE, if v.tb_dock_animation { if is_peak { 0.86 } else { 0.28 + boost * 0.34 } } else { 0.22 }, 2.2);
        if is_peak {
            c.dot_rgba(cx, rail_y - 0.5, 1.1, WHITE, 0.90);
        }
    }
    let dock_txt = if v.tb_dock_animation { "Hover wave" } else { "Static" };
    c.label_rgba(
        dock_txt,
        Rect::new(dock_r.x + 80.0, dock_r.y, (dock_r.w - 86.0).max(20.0), dock_r.h),
        8.0,
        WHITE,
        if v.tb_dock_animation { 0.72 } else { 0.42 },
        false,
        false,
    );

    // 2. Bar Height x Icon Scale Ruler Mini Diagram (y=200..222, right col)
    let prop_r = Rect::new(pad + rhalf + 14.0, 200.0, rhalf, 22.0);
    draw_well(c, prop_r);
    let h_dip = if v.tb_height_px == 0 { 48.0 } else { f32::from(v.tb_height_px.clamp(36, 68)) };
    let mini_h = (8.0 + ((h_dip - 36.0) / 32.0) * 7.5).clamp(7.5, 15.5);
    let bar_x = prop_r.x + 14.0;
    let bar_y = prop_r.y + (prop_r.h - mini_h) * 0.5;
    let mini_bar = Rect::new(bar_x, bar_y, 58.0, mini_h);
    // Vertical height ruler bracket on left
    c.line_rgba(prop_r.x + 8.0, bar_y, prop_r.x + 8.0, bar_y + mini_h, WHITE, 0.55, 0.9);
    c.line_rgba(prop_r.x + 6.0, bar_y, prop_r.x + 10.0, bar_y, WHITE, 0.55, 0.9);
    c.line_rgba(prop_r.x + 6.0, bar_y + mini_h, prop_r.x + 10.0, bar_y + mini_h, WHITE, 0.55, 0.9);
    c.fill_rgba(mini_bar, WHITE, 0.12, 3.0);
    c.border_rgba(mini_bar, WHITE, 0.34, 0.8, 3.0);
    let isz = (4.6 * (f32::from(v.tb_icon_scale_pct.clamp(75, 140)) / 100.0)).clamp(3.2, (mini_h - 2.4).max(3.5));
    for i in 0..3 {
        let ix = mini_bar.x + 12.0 + i as f32 * 16.0 - isz * 0.5;
        let iy = mini_bar.y + (mini_bar.h - isz) * 0.5;
        c.fill_rgba(Rect::new(ix, iy, isz, isz), WHITE, 0.82, 1.3);
    }
    let prop_lbl = if v.tb_height_px == 0 {
        format!("Auto · {}%", v.tb_icon_scale_pct)
    } else {
        format!("{}px · {}%", v.tb_height_px, v.tb_icon_scale_pct)
    };
    c.label_rgba(
        &prop_lbl,
        Rect::new(mini_bar.right() + 7.0, prop_r.y, (prop_r.right() - mini_bar.right() - 10.0).max(24.0), prop_r.h),
        7.8,
        WHITE,
        0.64,
        false,
        false,
    );

    // 3. Live Interactive System Tray Map Strip (y=252..284, full width)
    let tray_r = Rect::new(pad, 252.0, riw, 32.0);
    draw_well(c, tray_r);
    c.label_rgba("LIVE TRAY", Rect::new(tray_r.x + 10.0, tray_r.y, 60.0, tray_r.h), 7.2, WHITE, 0.42, true, false);
    let inner_x = tray_r.x + 68.0;
    let inner_w = (tray_r.right() - inner_x - 8.0).max(160.0);
    let slots: [(&str, bool, f32); 6] = [
        ("^", v.tb_hide_tray_chevron, 0.12),
        ("EN", v.tb_hide_tray_input, 0.13),
        ("Wi-Fi · Vol · Bat", false, 0.31),
        ("12:45", v.tb_hide_tray_clock, 0.17),
        ("Bell", v.tb_hide_tray_bell, 0.15),
        ("|", v.tb_hide_tray_show_desktop, 0.12),
    ];
    let mut sx = inner_x;
    for (i, &(label, hidden, frac)) in slots.iter().enumerate() {
        let sw = inner_w * frac - 3.0;
        let sr = Rect::new(sx, tray_r.y + 5.0, sw.max(16.0), tray_r.h - 10.0);
        let is_core = i == 2;
        if is_core {
            c.fill_rgba(sr, WHITE, 0.04, 5.0);
        } else if hidden {
            c.fill_rgba(sr, PURE_BLACK, 0.40, 5.0);
            c.border_rgba(sr, WHITE, 0.10, 0.7, 5.0);
        } else {
            c.fill_rgba(sr, WHITE, 0.11, 5.0);
            c.border_rgba(sr, WHITE, 0.28, 0.75, 5.0);
        }
        c.label_rgba(
            label,
            sr,
            if is_core { 7.0 } else { 7.8 },
            WHITE,
            if is_core { 0.56 } else if hidden { 0.22 } else { 0.90 },
            !is_core,
            true,
        );
        if hidden && !is_core {
            c.line_rgba(sr.x + 5.0, sr.bottom() - 5.0, sr.right() - 5.0, sr.y + 5.0, WHITE, 0.42, 0.95);
        }
        sx += sw + 3.5;
    }

    // 4. Tray Spacing Diagram (y=430..458, left col)
    let sp_r = Rect::new(pad, 430.0, rhalf, 28.0);
    draw_well(c, sp_r);
    let sp_gap = 3.5 + (f32::from(v.tb_tray_icon_spacing.min(16)) / 16.0) * 11.0;
    let total_dots = 4.0 * 6.0 + 3.0 * sp_gap;
    let dsx = sp_r.x + (sp_r.w - total_dots) * 0.5;
    let dcy = sp_r.y + sp_r.h * 0.5;
    for i in 0..4 {
        let dx = dsx + i as f32 * (6.0 + sp_gap);
        c.fill_rgba(Rect::new(dx, dcy - 4.0, 6.0, 8.0), WHITE, 0.76, 2.0);
        if i < 3 && v.tb_tray_icon_spacing > 0 {
            let gx0 = dx + 6.0 + 1.5;
            let gx1 = dx + 6.0 + sp_gap - 1.5;
            if gx1 > gx0 + 1.0 {
                c.line_rgba(gx0, dcy, gx1, dcy, WHITE, 0.36, 0.9);
            }
        }
    }

    // 5. Overflow Grid Popup Diagram (y=430..458, right col)
    let ov_r = Rect::new(pad + rhalf + 14.0, 430.0, rhalf, 28.0);
    draw_well(c, ov_r);
    let cols = if v.tb_overflow_grid_cols == 0 {
        5
    } else {
        usize::from(v.tb_overflow_grid_cols.clamp(3, 8))
    };
    let tile = 5.0;
    let tgap = 2.6;
    let gw = cols as f32 * tile + (cols - 1) as f32 * tgap + 8.0;
    let gh = 2.0 * tile + tgap + 6.0;
    let pop = Rect::new(ov_r.x + 10.0, ov_r.y + (ov_r.h - gh) * 0.5, gw.min(ov_r.w - 64.0), gh);
    c.fill_rgba(pop, WHITE, 0.10, 3.5);
    c.border_rgba(pop, WHITE, 0.32, 0.75, 3.5);
    let inner_cols = ((pop.w - 6.0) / (tile + tgap)).floor().max(1.0) as usize;
    let draw_cols = cols.min(inner_cols);
    let grid_x = pop.x + (pop.w - (draw_cols as f32 * tile + (draw_cols - 1) as f32 * tgap)) * 0.5;
    let grid_y = pop.y + 3.0;
    for r in 0..2 {
        for col in 0..draw_cols {
            let tx = grid_x + col as f32 * (tile + tgap);
            let ty = grid_y + r as f32 * (tile + tgap);
            c.fill_rgba(Rect::new(tx, ty, tile, tile), WHITE, if r == 0 && col == 0 { 0.90 } else { 0.58 }, 1.2);
        }
    }
    let ov_lbl = if v.tb_overflow_grid_cols == 0 {
        "Auto (5 cols)".to_string()
    } else {
        format!("{} cols", cols)
    };
    c.label_rgba(
        &ov_lbl,
        Rect::new(pop.right() + 7.0, ov_r.y, (ov_r.right() - pop.right() - 10.0).max(28.0), ov_r.h),
        7.8,
        WHITE,
        0.64,
        false,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_shell_icon(
    c: &mut Canvas,
    icons: &[(String, Option<Arc<Still>>)],
    idx: usize,
    cx: f32,
    cy: f32,
    size: f32,
    fallback_rgb: u32,
    fallback_alpha: f32,
) {
    if let Some((_, Some(still))) = icons.get(idx) {
        let half = size * 0.5;
        c.image_fit_alpha(still, Rect::new(cx - half, cy - half, size, size), "fit", fallback_alpha.clamp(0.25, 1.0));
    } else {
        mini_vector_app_icon(c, idx, cx, cy, (size * 0.72).max(8.0), fallback_rgb, fallback_alpha);
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_flat_bottom_panel(
    c: &mut Canvas,
    rect: Rect,
    rgb: u32,
    alpha: f32,
    top_radius: f32,
    border_rgb: u32,
    border_alpha: f32,
    border_w: f32,
) {
    let r = top_radius.clamp(0.0, (rect.w * 0.5).min(rect.h));
    c.clip(rect);
    let ext = Rect::new(rect.x, rect.y, rect.w, rect.h + r);
    c.fill_rgba(ext, rgb, alpha, r);
    if border_alpha > 0.001 && border_w > 0.0 {
        c.border_rgba(ext, border_rgb, border_alpha, border_w, r);
    }
    c.unclip();
}

fn draw_stage_spec_badge(c: &mut Canvas, stage: Rect, text: &str) {
    let bw = (text.len() as f32 * 5.1 + 20.0).clamp(96.0, (stage.w - 24.0).max(96.0));
    let badge = Rect::new(stage.x + 12.0, stage.y + 10.0, bw, 20.0);
    c.fill_rgba(badge, PURE_BLACK, 0.56, 10.0);
    c.border_rgba(badge, WHITE, 0.14, 0.8, 10.0);
    c.label_rgba(
        text,
        Rect::new(badge.x + 8.0, badge.y, badge.w - 16.0, badge.h),
        8.0,
        WHITE,
        0.84,
        true,
        false,
    );
}

fn normalize_tb_style_id(raw: &str) -> &'static str {
    match raw {
        "clear" => "clear",
        "dock" | "pill" | "rail" | "prism" => "dock",
        "tiles" | "frame" | "nothing" => "tiles",
        "islands" => "islands",
        "shelf" => "shelf",
        "notch" => "notch",
        _ => "clear",
    }
}

fn tb_style_display_name(id: &str) -> &'static str {
    match id {
        "clear" => "Clear",
        "dock" => "Unified",
        "tiles" => "Tiles",
        "islands" => "Smooth",
        "shelf" => "Shelf",
        "notch" => "Notch",
        _ => "Clear",
    }
}

fn sm_style_display_name(id: &str) -> &'static str {
    match id {
        "bento" | "floating" | "prism" => "Bento",
        "glass" | "frosted" => "Frosted",
        "clear" | "crystal" => "Crystal",
        "docked" => "Docked",
        "frame" | "nothing" => "Wireframe",
        "obsidian" => "Obsidian",
        _ => "Bento",
    }
}

fn sm_size_display_name(id: &str) -> &'static str {
    match id {
        "standard" | "full" => "Standard",
        "wide" => "Wide",
        _ => "Compact",
    }
}

fn mini_taskbar_strip(c: &mut Canvas, bar: Rect, alpha: f32, radius: f32) {
    c.fill_rgba(bar, PURE_BLACK, alpha, radius);
    c.border_rgba(bar, WHITE, 0.14, 0.9, radius);
    c.catchlight_bar(bar, 0.12, 0.24);
    let cy = bar.y + bar.h * 0.5;
    let cx = bar.x + bar.w * 0.5;
    mini_win_logo(c, cx - 44.0, cy, 9.5, WHITE, 0.90);
    for i in 0..4 {
        mini_vector_app_icon(c, i, cx - 20.0 + i as f32 * 20.0, cy, 9.5, WHITE, if i == 1 { 0.95 } else { 0.48 });
    }
    mini_tray_cluster(c, bar.right() - 4.0, cy, WHITE, 0.78, "00:15");
}

fn mini_taskbar_strip_styled(c: &mut Canvas, stage: Rect, v: &View, tb_y: f32, tb_h: f32) {
    let icons = &v.shell_preview_icons;
    let cx = stage.x + stage.w * 0.5;
    let ay = tb_y + tb_h * 0.5;
    if !v.tb_enabled {
        let bar = Rect::new(stage.x, tb_y, stage.w, tb_h);
        c.fill_rgba(bar, 0x101010, 0.88, 0.0);
        c.line_rgba(bar.x, bar.y, bar.right(), bar.y, WHITE, 0.14, 1.0);
        mini_win_logo(c, cx - 56.0, ay, 9.5, WHITE, 0.92);
        for i in 0..4 {
            draw_shell_icon(c, icons, i, cx - 30.0 + i as f32 * 20.0, ay, 13.0, WHITE, if i == 1 { 0.98 } else { 0.80 });
        }
        mini_tray_cluster(c, bar.right() - 8.0, ay, WHITE, 0.82, "00:15");
        return;
    }
    let style = normalize_tb_style_id(&v.taskbar_style);
    let op = (f32::from(v.tb_opacity.min(100)) / 100.0).clamp(0.0, 1.0);
    let rim_a = (f32::from(v.tb_rim.min(100)) / 100.0).clamp(0.0, 1.0);
    let rad = if v.tb_radius == 0 {
        if style == "clear" { if v.tb_floating { 10.0 } else { 0.0 } } else { 11.0 }
    } else {
        (f32::from(v.tb_radius.min(24)) * 0.52).min(tb_h * 0.5)
    };
    let frost_rgb = if v.tb_adaptive_frost { 0x1F1F1F } else { 0x0F0F0F };
    match style {
        "dock" => {
            let bw = (stage.w * 0.68).min(300.0);
            let bar = Rect::new(cx - bw * 0.5, tb_y - 3.0, bw, tb_h);
            c.fill_rgba(bar, frost_rgb, 0.36 + op * 0.44, rad);
            c.border_rgba(bar, WHITE, (0.18 + rim_a * 0.44).min(0.82), 0.9, rad);
            if rim_a > 0.05 { c.catchlight_bar(bar, 0.14, rim_a * 0.48); }
            mini_win_logo(c, bar.x + 18.0, bar.y + tb_h * 0.5, 9.0, WHITE, 0.94);
            for i in 0..4 {
                draw_shell_icon(c, icons, i, bar.x + 42.0 + i as f32 * 20.0, bar.y + tb_h * 0.5, 13.0, WHITE, if i == 1 { 0.98 } else { 0.85 });
            }
            c.line_rgba(bar.right() - 82.0, bar.y + 6.0, bar.right() - 82.0, bar.bottom() - 6.0, WHITE, 0.18, 0.8);
            mini_tray_cluster(c, bar.right() - 6.0, bar.y + tb_h * 0.5, WHITE, 0.84, "00:15");
        }
        "islands" | "shelf" => {
            let cw = (stage.w * 0.44).min(200.0);
            let tw = 86.0;
            let app_r = Rect::new(cx - cw * 0.5 - 12.0, if style == "shelf" { tb_y + 1.0 } else { tb_y - 3.0 }, cw, tb_h);
            let tray_r = Rect::new(stage.right() - tw - 10.0, app_r.y, tw, tb_h);
            let a = if style == "shelf" { 0.36 + op * 0.42 } else { 0.24 + op * 0.42 };
            if style == "shelf" {
                fill_flat_bottom_panel(c, app_r, frost_rgb, a, rad, WHITE, (0.20 + rim_a * 0.45).min(0.82), 0.9);
                fill_flat_bottom_panel(c, tray_r, frost_rgb, a, rad, WHITE, (0.20 + rim_a * 0.45).min(0.82), 0.9);
                if rim_a > 0.05 {
                    c.line_rgba(app_r.x + rad * 0.5, app_r.y + 0.8, app_r.right() - rad * 0.5, app_r.y + 0.8, WHITE, (0.26 + rim_a * 0.55).min(0.92), 1.1);
                    c.line_rgba(tray_r.x + rad * 0.5, tray_r.y + 0.8, tray_r.right() - rad * 0.5, tray_r.y + 0.8, WHITE, (0.26 + rim_a * 0.55).min(0.92), 1.1);
                }
            } else {
                c.fill_rgba(app_r, frost_rgb, a, rad);
                c.border_rgba(app_r, WHITE, (0.18 + rim_a * 0.45).min(0.82), 0.9, rad);
                c.fill_rgba(tray_r, frost_rgb, a, rad);
                c.border_rgba(tray_r, WHITE, (0.18 + rim_a * 0.45).min(0.82), 0.9, rad);
            }
            let sy = app_r.y + tb_h * 0.5;
            mini_win_logo(c, app_r.x + 16.0, sy, 9.0, WHITE, 0.94);
            for i in 0..4 {
                let ix = app_r.x + 40.0 + i as f32 * 22.0;
                if ix < app_r.right() - 10.0 {
                    draw_shell_icon(c, icons, i, ix, sy, 13.0, WHITE, if i == 1 { 0.98 } else { 0.85 });
                }
            }
            mini_tray_cluster(c, tray_r.right() - 4.0, sy, WHITE, 0.84, "00:15");
        }
        "tiles" => {
            let sy = tb_y + tb_h * 0.5;
            let start_r = Rect::new(cx - 72.0, sy - 10.0, 20.0, 20.0);
            c.fill_rgba(start_r, frost_rgb, 0.30 + op * 0.40, 5.0);
            c.border_rgba(start_r, WHITE, (0.16 + rim_a * 0.40).min(0.75), 0.8, 5.0);
            mini_win_logo(c, start_r.x + 10.0, sy, 9.0, WHITE, 0.94);
            for i in 0..4 {
                let tr = Rect::new(cx - 46.0 + i as f32 * 25.0, sy - 10.0, 20.0, 20.0);
                c.fill_rgba(tr, frost_rgb, 0.30 + op * 0.40, 5.0);
                c.border_rgba(tr, WHITE, (0.16 + rim_a * 0.40).min(0.75), 0.8, 5.0);
                draw_shell_icon(c, icons, i, tr.x + 10.0, sy, 12.5, WHITE, 0.92);
            }
            let tray_r = Rect::new(stage.right() - 88.0, sy - 10.0, 80.0, 20.0);
            c.fill_rgba(tray_r, frost_rgb, 0.30 + op * 0.40, 5.0);
            c.border_rgba(tray_r, WHITE, (0.16 + rim_a * 0.40).min(0.75), 0.8, 5.0);
            mini_tray_cluster(c, tray_r.right() - 3.0, sy, WHITE, 0.84, "00:15");
        }
        "notch" => {
            let bw = (stage.w * 0.62).min(268.0);
            let bar = Rect::new(cx - bw * 0.5, tb_y + 1.0, bw, tb_h);
            // Outward concave bottom bezel flare tabs mimicking the sculpted hardware notch.
            let ear = 8.0;
            c.fill_rgba(Rect::new(bar.x - ear, bar.bottom() - 4.0, ear + 4.0, 4.0), 0x050505, 0.86 + op * 0.12, 2.0);
            c.fill_rgba(Rect::new(bar.right() - 4.0, bar.bottom() - 4.0, ear + 4.0, 4.0), 0x050505, 0.86 + op * 0.12, 2.0);
            fill_flat_bottom_panel(c, bar, 0x050505, 0.88 + op * 0.10, rad, WHITE, (0.18 + rim_a * 0.42).min(0.72), 1.0);
            let sy = bar.y + tb_h * 0.5;
            mini_win_logo(c, bar.x + 18.0, sy, 9.0, WHITE, 0.94);
            for i in 0..4 {
                draw_shell_icon(c, icons, i, bar.x + 42.0 + i as f32 * 20.0, sy, 13.0, WHITE, if i == 1 { 0.98 } else { 0.85 });
            }
            mini_tray_cluster(c, bar.right() - 6.0, sy, WHITE, 0.84, "00:15");
        }
        _ => {
            let bar = if v.tb_floating {
                Rect::new(stage.x + 12.0, tb_y - 3.0, stage.w - 24.0, tb_h)
            } else {
                Rect::new(stage.x, tb_y, stage.w, tb_h)
            };
            if op > 0.01 {
                c.fill_rgba(bar, frost_rgb, op * 0.42, if v.tb_floating { rad } else { 0.0 });
            }
            if v.tb_floating && !v.tb_hide_border {
                c.border_rgba(bar, WHITE, (0.12 + rim_a * 0.25).min(0.55), 0.8, rad);
            } else if !v.tb_hide_border {
                c.line_rgba(bar.x, bar.y, bar.right(), bar.y, WHITE, 0.18, 0.8);
            }
            let sy = bar.y + tb_h * 0.5;
            mini_win_logo(c, cx - 56.0, sy, 9.0, WHITE, 0.94);
            for i in 0..4 {
                draw_shell_icon(c, icons, i, cx - 30.0 + i as f32 * 20.0, sy, 13.0, WHITE, if i == 1 { 0.98 } else { 0.85 });
            }
            mini_tray_cluster(c, bar.right() - 8.0, sy, WHITE, 0.84, "00:15");
        }
    }
}

fn draw_taskbar_preview(c: &mut Canvas, stage: Rect, v: &View) {
    let cx = stage.x + stage.w * 0.5;
    let icons = &v.shell_preview_icons;
    let style = normalize_tb_style_id(&v.taskbar_style);
    let op = (f32::from(v.tb_opacity.min(100)) / 100.0).clamp(0.0, 1.0);
    let rim_a = (f32::from(v.tb_rim.min(100)) / 100.0).clamp(0.0, 1.0);
    let bar_h: f32 = if v.tb_height_px > 0 {
        (26.0 + ((f32::from(v.tb_height_px.clamp(36, 68)) - 36.0) / 32.0) * 22.0).clamp(26.0, 48.0)
    } else if v.tb_compact {
        30.0
    } else {
        40.0
    };
    let is_bottom_anchored = matches!(style, "shelf" | "notch");
    let rad = if v.tb_radius == 0 {
        match style {
            "clear" => if v.tb_floating { 12.0 } else { 0.0 },
            "dock" => bar_h * 0.5,
            "tiles" => 8.0,
            "islands" => (bar_h * 0.44).min(16.0),
            "shelf" => 13.0,
            "notch" => 12.0,
            _ => 0.0,
        }
    } else {
        (f32::from(v.tb_radius.min(24)) * 0.65).min(bar_h * 0.5)
    };
    let margin_b = if is_bottom_anchored {
        0.0
    } else if style == "dock" || style == "islands" || (style == "clear" && v.tb_floating) {
        12.0
    } else {
        0.0
    };
    let by = stage.bottom() - margin_b - bar_h;
    let ay = by + bar_h * 0.5;
    let base_icon_sz = if v.tb_compact { 15.0 } else { 18.0 };
    let icon_sz = (base_icon_sz * (f32::from(v.tb_icon_scale_pct.clamp(75, 140)) / 100.0))
        .clamp(11.0, (bar_h - 6.0).max(12.0));
    let dock_peak_boost = if v.tb_dock_animation {
        ((f32::from(v.tb_dock_max_scale_pct.clamp(110, 155)) / 100.0) - 1.0).clamp(0.08, 0.55)
    } else {
        0.0
    };
    let draw_app_slot = |c: &mut Canvas, idx: usize, cx_i: f32, cy_i: f32, sz: f32| -> f32 {
        let boost = if v.tb_dock_animation {
            let d = (idx as f32 - 2.0).abs();
            let t = (d / 1.9).clamp(0.0, 1.0);
            ((1.0 - t) * std::f32::consts::FRAC_PI_2).sin().powi(2) * dock_peak_boost
        } else {
            0.0
        };
        let eff_sz = (sz * (1.0 + boost)).min(bar_h + 6.0);
        let eff_y = cy_i - boost * 9.0;
        let show_lbl = match v.tb_combine_mode.as_str() {
            "never" => true,
            "when_full" => idx == 1,
            _ => false,
        };
        if show_lbl {
            let pw = if idx == 1 { 40.0 } else { 36.0 };
            let pr = Rect::new(cx_i - pw * 0.35, eff_y - (eff_sz * 0.5 + 2.5), pw, eff_sz + 5.0);
            c.fill_rgba(pr, WHITE, if idx == 1 { 0.16 } else { 0.08 }, 5.0);
            c.border_rgba(pr, WHITE, if idx == 1 { 0.34 } else { 0.16 }, 0.75, 5.0);
            draw_shell_icon(c, icons, idx, pr.x + eff_sz * 0.5 + 3.0, eff_y, eff_sz - 1.0, WHITE, 0.96);
            c.fill_rgba(Rect::new(pr.x + eff_sz + 5.0, eff_y - 1.2, (pw - eff_sz - 8.5).max(8.0), 2.4), WHITE, 0.72, 1.2);
            pw + 3.0
        } else {
            draw_shell_icon(c, icons, idx, cx_i, eff_y, eff_sz, WHITE, 0.96);
            28.0
        }
    };
    let chevron_anchor_x: Option<f32>;

    if !v.tb_enabled {
        let bar = Rect::new(stage.x, stage.bottom() - bar_h, stage.w, bar_h);
        let ny = bar.y + bar.h * 0.5;
        c.fill_rgba(bar, 0x101010, 0.90, 0.0);
        c.line_rgba(bar.x, bar.y, bar.right(), bar.y, WHITE, 0.16, 1.0);
        mini_win_logo(c, cx - 104.0, ny, 11.0, WHITE, 0.92);
        let sbox = Rect::new(cx - 88.0, ny - 9.0, 56.0, 18.0);
        c.fill_rgba(sbox, WHITE, 0.11, 9.0);
        mini_search_icon(c, sbox.x + 9.0, ny, 2.5, WHITE, 0.72);
        c.label_rgba("Search", Rect::new(sbox.x + 16.0, sbox.y, 36.0, 18.0), 7.4, WHITE, 0.68, false, false);
        for i in 0..5 {
            let ix = cx - 14.0 + i as f32 * 26.0;
            draw_shell_icon(c, icons, i, ix, ny, icon_sz, WHITE, 0.88);
            if i == 1 {
                c.fill(Rect::new(ix - 4.5, bar.bottom() - 4.5, 9.0, 2.0), WHITE, 1.0);
            }
        }
        let _ = mini_taskbar_tray_cluster(c, bar.right() - 8.0, ny, WHITE, 0.84, "00:15", v);
        draw_stage_spec_badge(c, stage, "Native Windows Taskbar");
        return;
    }

    let frost_rgb = if v.tb_adaptive_frost { 0x1E1E1E } else { 0x0E0E0E };
    let border_a = (0.14 + rim_a * 0.56).min(0.88);
    let catch_a = (rim_a * 0.72).clamp(0.0, 0.85);
    let sheen_a = if v.tb_adaptive_frost { 0.16 } else { 0.06 };

    match style {
        "dock" => {
            // Unified Dock: ONE centered floating rounded capsule enclosing apps + divider + tray
            let bw = (stage.w - 28.0).min(388.0);
            let bar = Rect::new(cx - bw * 0.5, by, bw, bar_h);
            c.fill_rgba(Rect::new(bar.x, bar.y + 4.0, bar.w, bar.h), PURE_BLACK, 0.42, rad);
            c.fill_rgba(bar, frost_rgb, 0.46 + op * 0.40, rad);
            if v.tb_adaptive_frost {
                c.fill_vertical(bar, rad, (WHITE, sheen_a), (WHITE, 0.01));
            }
            if rim_a > 0.01 {
                c.border_rgba(bar, WHITE, border_a, 1.0, rad);
                c.catchlight_bar(bar, 0.14, catch_a);
            }
            let start_x = bar.x + 18.0;
            mini_win_logo(c, start_x, ay, 11.0, WHITE, 0.96);
            let sbox = Rect::new(start_x + 14.0, ay - 9.0, 52.0, 18.0);
            c.fill_rgba(sbox, WHITE, 0.12, 9.0);
            mini_search_icon(c, sbox.x + 9.0, ay, 2.5, WHITE, 0.76);
            c.label_rgba("Search", Rect::new(sbox.x + 15.0, sbox.y, 34.0, 18.0), 7.2, WHITE, 0.72, false, false);
            let mut ix = sbox.right() + 18.0;
            for i in 0..5 {
                if ix < bar.right() - 108.0 {
                    if i == 1 && v.tb_combine_mode == "always" {
                        c.fill_rgba(Rect::new(ix - 12.0, by + 4.0, 24.0, bar_h - 8.0), WHITE, 0.10, 6.0);
                        c.fill(Rect::new(ix - 5.0, bar.bottom() - 4.5, 10.0, 2.0), WHITE, 1.0);
                    }
                    let step = draw_app_slot(c, i, ix, ay, icon_sz);
                    ix += step;
                }
            }
            let div_x = bar.right() - 96.0;
            c.line_rgba(div_x, by + 8.0, div_x, bar.bottom() - 8.0, WHITE, 0.20, 1.0);
            chevron_anchor_x = mini_taskbar_tray_cluster(c, bar.right() - 8.0, ay, WHITE, 0.88, "00:15", v);
        }
        "tiles" => {
            // Tiles: fully transparent bar backdrop with separate rounded glass cards per icon & tray chip
            let tile_h = (bar_h - 8.0).max(20.0);
            let tile_y = by + (bar_h - tile_h) * 0.5;
            let tr = rad.min(tile_h * 0.44);
            let tile_a = 0.26 + op * 0.44;
            let total_apps_w = 28.0 + 58.0 + 5.0 * 32.0;
            let mut tx = (cx - total_apps_w * 0.5 - 38.0).max(stage.x + 12.0);
            let start_t = Rect::new(tx, tile_y, 26.0, tile_h);
            c.fill_rgba(start_t, frost_rgb, tile_a, tr);
            if rim_a > 0.01 { c.border_rgba(start_t, WHITE, border_a, 0.95, tr); }
            mini_win_logo(c, start_t.x + 13.0, ay, 10.5, WHITE, 0.96);
            tx = start_t.right() + 5.0;

            let sbox = Rect::new(tx, tile_y, 54.0, tile_h);
            c.fill_rgba(sbox, frost_rgb, tile_a, tr);
            if rim_a > 0.01 { c.border_rgba(sbox, WHITE, border_a, 0.95, tr); }
            mini_search_icon(c, sbox.x + 10.0, ay, 2.6, WHITE, 0.78);
            c.label_rgba("Search", Rect::new(sbox.x + 16.0, sbox.y, 34.0, tile_h), 7.2, WHITE, 0.74, false, false);
            tx = sbox.right() + 5.0;

            for i in 0..5 {
                let lbl_w = match v.tb_combine_mode.as_str() {
                    "never" => 44.0,
                    "when_full" if i == 1 => 44.0,
                    _ => 27.0,
                };
                if tx + lbl_w > stage.right() - 118.0 { break; }
                let card = Rect::new(tx, tile_y, lbl_w, tile_h);
                let boost = if v.tb_dock_animation {
                    let d = (i as f32 - 2.0).abs();
                    let t = (d / 1.9).clamp(0.0, 1.0);
                    ((1.0 - t) * std::f32::consts::FRAC_PI_2).sin().powi(2) * dock_peak_boost
                } else {
                    0.0
                };
                let draw_card = Rect::new(
                    card.x - boost * 3.0,
                    card.y - boost * 7.0,
                    card.w + boost * 6.0,
                    card.h + boost * 4.0,
                );
                c.fill_rgba(draw_card, if i == 1 { 0x262626 } else { frost_rgb }, (tile_a + if i == 1 { 0.14 } else { 0.0 }).min(0.90), tr);
                if v.tb_adaptive_frost {
                    c.fill_vertical(draw_card, tr, (WHITE, sheen_a * 0.8), (WHITE, 0.0));
                }
                if rim_a > 0.01 {
                    c.border_rgba(draw_card, WHITE, if i == 1 { (border_a + 0.18).min(0.95) } else { border_a }, 0.95, tr);
                }
                let eff_isz = ((icon_sz - 1.5) * (1.0 + boost)).clamp(10.0, (draw_card.h - 4.0).max(10.0));
                if lbl_w > 30.0 {
                    draw_shell_icon(c, icons, i, draw_card.x + eff_isz * 0.5 + 4.0, draw_card.y + draw_card.h * 0.5, eff_isz, WHITE, 0.96);
                    c.fill_rgba(Rect::new(draw_card.x + eff_isz + 7.0, draw_card.y + draw_card.h * 0.5 - 1.2, (draw_card.w - eff_isz - 12.0).max(8.0), 2.4), WHITE, 0.72, 1.2);
                } else {
                    draw_shell_icon(c, icons, i, draw_card.x + draw_card.w * 0.5, draw_card.y + draw_card.h * 0.5, eff_isz, WHITE, 0.96);
                }
                if i == 1 {
                    c.fill(Rect::new(draw_card.x + draw_card.w * 0.5 - 5.0, draw_card.bottom() - 3.5, 10.0, 2.0), WHITE, 1.0);
                }
                tx += lbl_w + 5.0;
            }
            let tray_chip_w = 104.0 - if v.tb_hide_tray_clock { 24.0 } else { 0.0 } - if v.tb_hide_tray_bell { 10.0 } else { 0.0 } - if v.tb_hide_tray_input { 14.0 } else { 0.0 } - if v.tb_hide_tray_chevron { 10.0 } else { 0.0 } + (f32::from(v.tb_tray_icon_spacing.min(16)) * 0.9);
            let tray_chip = Rect::new((stage.right() - tray_chip_w - 10.0).max(tx + 6.0), tile_y, tray_chip_w.min(stage.right() - tx - 14.0).max(40.0), tile_h);
            c.fill_rgba(tray_chip, frost_rgb, tile_a, tr);
            if rim_a > 0.01 { c.border_rgba(tray_chip, WHITE, border_a, 0.95, tr); }
            chevron_anchor_x = mini_taskbar_tray_cluster(c, tray_chip.right() - 4.0, ay, WHITE, 0.90, "00:15", v);
        }
        "islands" => {
            // Smooth: cohesive centered row of floating glass micro-islands with 3D shadows & luminous rims.
            let pill_h = (bar_h * 0.88).clamp(24.0, 34.0);
            let py = stage.bottom() - margin_b - pill_h;
            let pa = py + pill_h * 0.5;
            let pr = pill_h * 0.5;
            let gap = 6.0;
            let cpu_w = 58.0;
            let ram_w = 50.0;
            let dock_w = (stage.w * 0.36).clamp(112.0, 148.0);
            let tray_w = 62.0;
            let stor_w = 52.0;
            let total_w = cpu_w + ram_w + dock_w + tray_w + stor_w + gap * 4.0;
            let sx = (cx - total_w * 0.5).max(stage.x + 8.0);
            let cpu_r = Rect::new(sx, py, cpu_w, pill_h);
            let ram_r = Rect::new(cpu_r.right() + gap, py, ram_w, pill_h);
            let app_r = Rect::new(ram_r.right() + gap, py, dock_w, pill_h);
            let tray_r = Rect::new(app_r.right() + gap, py, tray_w, pill_h);
            let stor_r = Rect::new(tray_r.right() + gap, py, stor_w, pill_h);
            let a = 0.56 + op * 0.30;
            for r in [cpu_r, ram_r, app_r, tray_r, stor_r] {
                if r.right() > stage.right() - 4.0 {
                    continue;
                }
                c.fill_rgba(Rect::new(r.x - 2.0, r.y + 3.0, r.w + 4.0, r.h + 2.0), PURE_BLACK, 0.34, pr + 2.0);
                c.fill_rgba(Rect::new(r.x, r.y + 1.5, r.w, r.h), PURE_BLACK, 0.30, pr);
                c.fill_rgba(r, 0x101010, a, pr);
                c.fill_vertical(r, pr, (WHITE, 0.09), (WHITE, 0.0));
                if rim_a > 0.01 {
                    c.border_rgba(r, WHITE, (0.18 + rim_a * 0.36).min(0.62), 1.0, pr);
                    c.catchlight_bar(r, 0.14, (rim_a * 0.55).min(0.55));
                }
            }
            // CPU mini pill
            c.label_rgba("41%", Rect::new(cpu_r.x + 5.0, py, 22.0, pill_h), 7.2, WHITE, 0.94, true, false);
            c.line_rgba(cpu_r.x + 28.0, pa + 2.0, cpu_r.x + 34.0, pa - 3.0, WHITE, 0.88, 1.2);
            c.line_rgba(cpu_r.x + 34.0, pa - 3.0, cpu_r.x + 41.0, pa + 1.0, WHITE, 0.88, 1.2);
            c.line_rgba(cpu_r.x + 41.0, pa + 1.0, cpu_r.x + 49.0, pa - 2.0, WHITE, 0.88, 1.2);
            // RAM ring pill
            c.circle_rgba(ram_r.x + 12.0, pa, 6.2, WHITE, 0.18, 1.6);
            c.label_rgba("74%", Rect::new(ram_r.x + 22.0, py, ram_r.w - 26.0, pill_h), 7.2, WHITE, 0.94, true, false);
            // App dock pill
            mini_win_logo(c, app_r.x + 14.0, pa, 9.0, WHITE, 0.96);
            let slots = 5;
            for i in 0..slots {
                let ix = app_r.x + 34.0 + i as f32 * ((app_r.w - 48.0) / slots as f32);
                if ix < app_r.right() - 10.0 {
                    draw_shell_icon(c, icons, i, ix, pa, (icon_sz - 2.0).max(12.0), WHITE, 0.96);
                    if i == 1 {
                        c.fill(Rect::new(ix - 5.0, app_r.bottom() - 4.0, 10.0, 2.0), WHITE, 1.0);
                    }
                }
            }
            // Tray pill
            chevron_anchor_x = mini_taskbar_tray_cluster(c, tray_r.right() - 4.0, pa, WHITE, 0.88, "16:29", v);
            // Storage ring pill
            if stor_r.right() <= stage.right() - 4.0 {
                c.circle_rgba(stor_r.x + 12.0, pa, 6.2, WHITE, 0.18, 1.6);
                c.label_rgba("296G", Rect::new(stor_r.x + 22.0, py, stor_r.w - 26.0, pill_h), 6.9, WHITE, 0.90, true, false);
            }
        }
        "shelf" => {
            // Shelf: TWO bottom-anchored glass docks flush to bottom with bright top crown catchlight
            let cw = (stage.w * 0.58).min(262.0);
            let tw = 92.0;
            let app_r = Rect::new((cx - cw * 0.5 - 32.0).max(stage.x + 10.0), by, cw, bar_h);
            let tray_r = Rect::new(stage.right() - tw - 10.0, by, tw, bar_h);
            let a = 0.34 + op * 0.42;
            for r in [app_r, tray_r] {
                fill_flat_bottom_panel(c, r, frost_rgb, a, rad, WHITE, if rim_a > 0.01 { border_a } else { 0.0 }, 1.0);
                if v.tb_adaptive_frost {
                    c.clip(r);
                    c.fill_vertical(Rect::new(r.x, r.y, r.w, r.h + rad), rad, (WHITE, sheen_a), (WHITE, 0.0));
                    c.unclip();
                }
                if rim_a > 0.01 {
                    let inset = (rad * 0.55).min(10.0);
                    c.line_rgba(r.x + inset, r.y + 1.0, r.right() - inset, r.y + 1.0, WHITE, (0.28 + rim_a * 0.62).min(0.95), 1.5);
                }
            }
            mini_win_logo(c, app_r.x + 18.0, ay, 10.5, WHITE, 0.96);
            let sbox = Rect::new(app_r.x + 32.0, ay - 8.5, 48.0, 17.0);
            c.fill_rgba(sbox, WHITE, 0.12, 8.5);
            mini_search_icon(c, sbox.x + 8.5, ay, 2.5, WHITE, 0.78);
            c.label_rgba("Search", Rect::new(sbox.x + 14.5, sbox.y, 30.0, 17.0), 7.0, WHITE, 0.72, false, false);
            for i in 0..5 {
                let ix = app_r.x + 97.0 + i as f32 * 28.0;
                if ix < app_r.right() - 14.0 {
                    if i == 1 { c.fill(Rect::new(ix - 4.5, app_r.bottom() - 4.0, 9.0, 2.0), WHITE, 1.0); }
                    draw_shell_icon(c, icons, i, ix, ay, icon_sz, WHITE, 0.96);
                }
            }
            chevron_anchor_x = mini_taskbar_tray_cluster(c, tray_r.right() - 4.0, ay, WHITE, 0.88, "00:15", v);
        }
        "notch" => {
            // Notch: sleek bottom-anchored dark OLED monolith with concave outward bottom flares
            let bw = (stage.w * 0.68).min(312.0);
            let bar = Rect::new(cx - bw * 0.5, by, bw, bar_h);
            let ear = 11.0;
            // Subtle bottom bezel flare wings sloping outward flush to screen bottom.
            for (fx, flip) in [(bar.x - ear, -1.0f32), (bar.right(), 1.0f32)] {
                let steps = 5;
                for s in 0..steps {
                    let frac = (s + 1) as f32 / steps as f32;
                    let h_step = (frac * frac * 9.0).max(2.0);
                    let w_step = (ear / steps as f32) + 1.5;
                    let sx = if flip < 0.0 {
                        bar.x - (steps - s) as f32 * (ear / steps as f32)
                    } else {
                        fx + s as f32 * (ear / steps as f32) - 0.5
                    };
                    c.fill_rgba(
                        Rect::new(sx, bar.bottom() - h_step, w_step, h_step),
                        0x050505,
                        0.90 + op * 0.08,
                        0.0,
                    );
                }
            }
            fill_flat_bottom_panel(
                c,
                bar,
                0x050505,
                0.90 + op * 0.08,
                rad,
                WHITE,
                if rim_a > 0.01 { (0.20 + rim_a * 0.42).min(0.72) } else { 0.0 },
                1.0,
            );
            if rim_a > 0.01 {
                let inset = (rad * 0.55).min(10.0);
                c.line_rgba(bar.x + inset, bar.y + 1.0, bar.right() - inset, bar.y + 1.0, WHITE, (0.26 + rim_a * 0.48).min(0.78), 1.2);
            }
            mini_win_logo(c, bar.x + 20.0, ay, 10.5, WHITE, 0.96);
            for i in 0..5 {
                let ix = bar.x + 50.0 + i as f32 * 29.0;
                if ix < bar.right() - 92.0 {
                    if i == 1 { c.fill(Rect::new(ix - 4.5, bar.bottom() - 4.0, 9.0, 2.0), WHITE, 1.0); }
                    draw_shell_icon(c, icons, i, ix, ay, icon_sz, WHITE, 0.96);
                }
            }
            chevron_anchor_x = mini_taskbar_tray_cluster(c, bar.right() - 8.0, ay, WHITE, 0.88, "00:15", v);
        }
        _ => {
            // Clear: transparent crystal bar (optional floating capsule & optional top line)
            let bar = if v.tb_floating {
                Rect::new(stage.x + 12.0, by, stage.w - 24.0, bar_h)
            } else {
                Rect::new(stage.x, by, stage.w, bar_h)
            };
            let clear_r = if v.tb_floating { rad } else { 0.0 };
            if op > 0.005 {
                c.fill_rgba(bar, frost_rgb, (op * 0.42).min(0.45), clear_r);
            }
            if v.tb_floating && !v.tb_hide_border {
                c.border_rgba(bar, WHITE, (0.10 + rim_a * 0.32).min(0.55), 0.9, clear_r);
                c.catchlight_bar(bar, 0.14, rim_a * 0.36);
            } else if !v.tb_hide_border {
                c.line_rgba(bar.x, bar.y + 0.5, bar.right(), bar.y + 0.5, WHITE, 0.22 + rim_a * 0.25, 1.0);
            }
            mini_win_logo(c, cx - 102.0, ay, 11.0, WHITE, 0.96);
            let sbox = Rect::new(cx - 86.0, ay - 9.0, 54.0, 18.0);
            c.fill_rgba(sbox, WHITE, 0.12, 9.0);
            mini_search_icon(c, sbox.x + 9.0, ay, 2.5, WHITE, 0.78);
            c.label_rgba("Search", Rect::new(sbox.x + 15.0, sbox.y, 35.0, 18.0), 7.2, WHITE, 0.74, false, false);
            let mut ix = cx - 14.0;
            for i in 0..5 {
                if ix < bar.right() - 106.0 {
                    if i == 1 && v.tb_combine_mode == "always" {
                        c.fill(Rect::new(ix - 4.5, bar.bottom() - 4.5, 9.0, 2.0), WHITE, 1.0);
                    }
                    ix += draw_app_slot(c, i, ix, ay, icon_sz);
                }
            }
            chevron_anchor_x = mini_taskbar_tray_cluster(c, bar.right() - 8.0, ay, WHITE, 0.88, "00:15", v);
        }
    }

    // Floating overflow popup grid preview when tuning Overflow Grid Columns on Tweaks tab.
    if v.inspector_tab == DESKTOP_TAB_TASKBAR_TWEAKS && v.tb_overflow_grid_cols > 0 && !v.tb_hide_tray_chevron {
        let cols = usize::from(v.tb_overflow_grid_cols.clamp(3, 8));
        let tile = 13.0;
        let gap = 4.0;
        let pop_w = cols as f32 * tile + (cols - 1) as f32 * gap + 14.0;
        let pop_h = 2.0 * tile + gap + 14.0;
        let anchor = chevron_anchor_x.unwrap_or(stage.right() - 92.0);
        let pop_x = (anchor - pop_w * 0.5).clamp(stage.x + 10.0, (stage.right() - pop_w - 10.0).max(stage.x + 10.0));
        let pop = Rect::new(pop_x, by - pop_h - 8.0, pop_w, pop_h);
        c.fill_rgba(pop, 0x101010, 0.86, 8.0);
        c.border_rgba(pop, WHITE, 0.28, 0.9, 8.0);
        for row in 0..2 {
            for col in 0..cols {
                let tx = pop.x + 7.0 + col as f32 * (tile + gap);
                let ty = pop.y + 7.0 + row as f32 * (tile + gap);
                c.fill_rgba(Rect::new(tx, ty, tile, tile), WHITE, 0.14, 3.0);
                mini_vector_app_icon(c, row * cols + col, tx + tile * 0.5, ty + tile * 0.5, 7.5, WHITE, 0.88);
            }
        }
    }

    let mut badge = format!(
        "{}  ·  {}%  ·  {}{}",
        tb_style_display_name(style),
        v.tb_opacity,
        if v.tb_compact { "Compact" } else { "Standard" },
        if v.tb_solid_maximized { "  ·  Solid on Max" } else { "" }
    );
    if v.tb_radius > 0 && (style != "clear" || v.tb_floating) {
        badge.push_str(&format!("  ·  {}px", v.tb_radius));
    }
    draw_stage_spec_badge(c, stage, &badge);
}

fn draw_start_menu_preview(c: &mut Canvas, stage: Rect, v: &View) {
    let cx = stage.x + stage.w * 0.5;
    let icons = &v.shell_preview_icons;
    let op = (f32::from(v.sm_opacity.min(100)) / 100.0).clamp(0.0, 1.0);
    let style_id = match v.sm_style.as_str() {
        "glass" | "frosted" => "glass",
        "clear" | "crystal" => "clear",
        "docked" => "docked",
        "frame" | "nothing" => "frame",
        "obsidian" => "obsidian",
        _ => "bento",
    };
    let size_id = match v.sm_size.as_str() {
        "standard" | "full" => "standard",
        "wide" => "wide",
        _ => "compact",
    };
    let is_frosted = style_id == "glass";
    let is_bento = style_id == "bento";
    let is_docked = style_id == "docked";
    let is_frame = style_id == "frame";
    let is_obsidian = style_id == "obsidian";
    let is_clear = style_id == "clear";

    let raw_r = f32::from(v.sm_radius.min(28)) * 0.58;
    let r = if is_frame {
        3.0
    } else if is_bento {
        raw_r.max(13.0)
    } else {
        raw_r.max(2.0)
    };
    let gap = if is_docked {
        0.0
    } else {
        (f32::from(v.sm_float_gap.min(24)) * 0.80).clamp(0.0, 20.0)
    };
    let tb_h = if v.tb_compact { 24.0 } else { 28.0 };
    let tb_y = stage.bottom() - tb_h - 4.0;
    let max_h = (tb_y - stage.y - 36.0 - gap).max(120.0);

    let (w_frac, h_pref, cols): (f32, f32, usize) = if is_obsidian {
        match size_id {
            "wide" => (0.74, 218.0, 6),
            "standard" => (0.62, 206.0, 5),
            _ => (0.52, 188.0, 4),
        }
    } else if is_bento {
        match size_id {
            "wide" => (0.84, 224.0, 6),
            "standard" => (0.74, 212.0, 5),
            _ => (0.62, 196.0, 4),
        }
    } else {
        match size_id {
            "wide" => (0.82, 220.0, 6),
            "standard" => (0.70, 208.0, 5),
            _ => (0.58, 190.0, 4),
        }
    };
    let pw = (stage.w * w_frac).min(stage.w - 28.0);
    let ph = h_pref.min(max_h);
    let px = cx - pw * 0.5;
    let py = if is_docked {
        (tb_y - ph + 1.0).max(stage.y + 34.0)
    } else {
        (tb_y - 8.0 - gap - ph).max(stage.y + 34.0)
    };
    let card = Rect::new(px, py, pw, ph);

    let (base_rgb, fill_a, border_a, border_w, ink) = if !v.sm_enabled {
        (0x141414, 0.88, 0.22, 1.0, WHITE)
    } else if is_frosted {
        // Creamy bokeh frosted glass with high-contrast dark ink
        (0xE6E6E6, 0.42 + op * 0.36, 0.72, 1.0, INK_DARK)
    } else if is_clear {
        // Crystal ultra-translucent glass showing wallpaper cleanly through
        (0x161616, 0.11 + op * 0.26, 0.46, 0.9, WHITE)
    } else if is_obsidian {
        // Matte pitch-black OLED monolith
        (0x060606, 0.96, 0.18, 1.0, WHITE)
    } else if is_frame {
        // Crisp sharp white wireframe
        (0x0C0C0C, 0.28 + op * 0.34, 0.92, 1.8, WHITE)
    } else if is_docked {
        // Bottom-docked flat base glass with bright top crown
        (0x101010, 0.48 + op * 0.34, 0.26, 1.0, WHITE)
    } else {
        // Bento floating glass panel
        (0x111111, 0.52 + op * 0.32, 0.26, 1.0, WHITE)
    };

    if !is_docked {
        c.fill_rgba(Rect::new(px + 2.0, py + 6.0, pw, ph), PURE_BLACK, 0.46, r);
    }
    if is_docked {
        fill_flat_bottom_panel(c, card, base_rgb, fill_a, r, WHITE, border_a, border_w);
        let inset = (r * 0.55).min(12.0);
        c.line_rgba(px + inset, py + 1.2, card.right() - inset, py + 1.2, WHITE, 0.86, 1.8);
    } else {
        c.fill_rgba(card, base_rgb, fill_a, r);
        c.border_rgba(card, WHITE, border_a, border_w, r);
        if is_frosted {
            c.fill_vertical(card, r, (WHITE, 0.26), (WHITE, 0.02));
        }
        if !is_frame && !is_obsidian {
            c.catchlight_bar(card, 0.14, if is_frosted { 0.85 } else if is_clear { 0.55 } else { 0.36 });
        }
    }

    let mut cur_y = py + 10.0;
    if !v.sm_hide_search {
        let sb = Rect::new(px + 12.0, cur_y, pw - 24.0, 19.0);
        let sb_rad = if is_frame { 2.0 } else { 9.5 };
        c.fill_rgba(sb, ink, if is_frosted { 0.12 } else { 0.09 }, sb_rad);
        if is_frame || is_bento {
            c.border_rgba(sb, ink, if is_frame { 0.45 } else { 0.16 }, 0.8, sb_rad);
        }
        mini_search_icon(c, sb.x + 10.0, sb.y + 9.5, 2.8, ink, 0.68);
        c.label_rgba(
            "Search apps, settings, files",
            Rect::new(sb.x + 20.0, sb.y, sb.w - 28.0, sb.h),
            7.8,
            ink,
            0.66,
            false,
            false,
        );
        cur_y += 26.0;
    }

    let footer_h = if v.sm_hide_footer { 0.0 } else { 24.0 };
    let rec_reserve = if v.sm_hide_rec { 0.0 } else { 42.0 };
    let pinned_avail_h = (card.bottom() - footer_h - rec_reserve - cur_y - 6.0).max(56.0);
    let pinned_card = Rect::new(px + 10.0, cur_y, pw - 20.0, pinned_avail_h);
    if is_bento && v.sm_enabled {
        c.fill_rgba(pinned_card, WHITE, 0.05, 10.0);
        c.border_rgba(pinned_card, WHITE, 0.11, 0.8, 10.0);
    }

    c.label_rgba("Pinned", Rect::new(px + 16.0, cur_y + 4.0, 60.0, 12.0), 7.8, ink, 0.90, true, false);
    if !v.sm_hide_all_apps {
        let all_r = Rect::new(card.right() - 48.0, cur_y + 3.0, 34.0, 13.0);
        if is_bento && v.sm_enabled {
            c.fill_rgba(all_r, WHITE, 0.09, 6.5);
        }
        c.label_rgba("All ›", all_r, 7.2, ink, 0.72, false, true);
    }
    cur_y += 18.0;

    let default_names = [
        "Files", "Browser", "Terminal", "Settings",
        "Notepad", "LiteWall", "TaskMgr", "Calc",
        "App 9", "App 10", "App 11", "App 12",
    ];
    let inner_h = (pinned_card.bottom() - cur_y - 4.0).max(30.0);
    let want_rows = if v.sm_hide_rec { 3 } else { 2 };
    let total_rows = if inner_h >= 84.0 { want_rows } else { want_rows.min(2) };
    let cell_w = (pw - 28.0) / cols as f32;
    let cell_h = (inner_h / total_rows as f32).clamp(24.0, 34.0);
    for r_i in 0..total_rows {
        for c_i in 0..cols {
            let idx = r_i * cols + c_i;
            if idx >= 12 { break; }
            let icx = px + 14.0 + cell_w * (c_i as f32 + 0.5);
            let icy = cur_y + r_i as f32 * cell_h + 9.0;
            if icy + 12.0 > card.bottom() - footer_h - rec_reserve { break; }
            draw_shell_icon(c, icons, idx, icx, icy, 15.5, ink, 0.96);
            let raw_lbl = icons
                .get(idx)
                .map(|(lbl, _)| lbl.as_str())
                .unwrap_or(default_names[idx]);
            let short_lbl: String = raw_lbl.chars().take(9).collect();
            c.label_rgba(
                &short_lbl,
                Rect::new(px + 14.0 + c_i as f32 * cell_w, icy + 9.0, cell_w, 10.0),
                6.4,
                ink,
                0.76,
                false,
                true,
            );
        }
    }

    let rec_y = pinned_card.bottom() + 6.0;
    if !v.sm_hide_rec && rec_y + 32.0 <= card.bottom() - footer_h {
        let rec_box = Rect::new(px + 10.0, rec_y, pw - 20.0, (card.bottom() - footer_h - rec_y - 4.0).min(36.0));
        if is_bento && v.sm_enabled {
            c.fill_rgba(rec_box, WHITE, 0.05, 9.0);
            c.border_rgba(rec_box, WHITE, 0.11, 0.8, 9.0);
        } else {
            c.line_rgba(px + 14.0, rec_y - 2.0, card.right() - 14.0, rec_y - 2.0, ink, 0.14, 0.9);
        }
        c.label_rgba("Recommended", Rect::new(px + 16.0, rec_y + 2.0, 80.0, 11.0), 7.2, ink, 0.82, true, false);
        let rec_docs = ["Setup Guide.md", "Wallpaper.mp4"];
        for (k, doc) in rec_docs.iter().enumerate() {
            let rx = px + 16.0 + k as f32 * ((pw - 32.0) * 0.52);
            let ry = rec_y + 15.0;
            draw_shell_icon(c, icons, k + 4, rx + 7.0, ry + 7.0, 12.0, ink, 0.88);
            c.label_rgba(doc, Rect::new(rx + 18.0, ry, pw * 0.36, 14.0), 6.8, ink, 0.78, false, false);
        }
    }

    if !v.sm_hide_footer {
        let fy = card.bottom() - footer_h;
        if is_docked {
            c.fill_rgba(Rect::new(px + 1.0, fy, pw - 2.0, footer_h - 1.0), ink, if is_frosted { 0.08 } else { 0.05 }, 0.0);
        } else {
            c.fill_rgba(Rect::new(px + 1.0, fy, pw - 2.0, footer_h - 1.0), ink, if is_frosted { 0.08 } else { 0.05 }, r.min(9.0));
        }
        c.line_rgba(px + 10.0, fy, card.right() - 10.0, fy, ink, 0.12, 0.8);
        c.dot_rgba(px + 19.0, fy + footer_h * 0.5, 5.8, ink, 0.24);
        c.dot_rgba(px + 19.0, fy + footer_h * 0.5, 2.6, ink, 0.88);
        let user_lbl = if v.sm_username.trim().is_empty() { "User" } else { v.sm_username.trim() };
        c.label_rgba(user_lbl, Rect::new(px + 30.0, fy, (pw - 70.0).max(40.0), footer_h), 7.6, ink, 0.86, true, false);
        mini_power_icon(c, card.right() - 19.0, fy + footer_h * 0.5, 4.0, ink, 0.86);
    }

    mini_taskbar_strip_styled(c, stage, v, tb_y, tb_h);
    let badge = if !v.sm_enabled {
        "Native Windows Start Menu".to_string()
    } else {
        format!(
            "{}  ·  {}  ·  {}%{}",
            sm_style_display_name(style_id),
            sm_size_display_name(size_id),
            v.sm_opacity,
            if !is_frame && v.sm_radius > 0 {
                format!("  ·  {}px", v.sm_radius)
            } else {
                String::new()
            }
        )
    };
    draw_stage_spec_badge(c, stage, &badge);
}

fn mini_padlock_icon(c: &mut Canvas, cx: f32, cy: f32, rgb: u32, alpha: f32) {
    c.border_rgba(Rect::new(cx - 5.5, cy - 1.0, 11.0, 8.8), rgb, alpha, 1.25, 2.0);
    c.circle_rgba(cx, cy - 3.0, 3.6, rgb, alpha, 1.2);
    c.dot_rgba(cx, cy + 3.4, 1.2, rgb, alpha);
}

fn mini_power_icon(c: &mut Canvas, cx: f32, cy: f32, r: f32, rgb: u32, alpha: f32) {
    c.circle_rgba(cx, cy + 0.5, r, rgb, alpha, 1.25);
    c.line_rgba(cx, cy - r - 1.2, cx, cy, rgb, alpha, 1.25);
}

fn switch_control(c: &mut Canvas, r: Rect, on: bool, enabled: bool) {
    let track_w = 36.0;
    let track_h = 20.0;
    let track = Rect::new(
        r.x + r.w - track_w - 4.0,
        r.y + (r.h - track_h) / 2.0,
        track_w,
        track_h,
    );
    if on && enabled {
        let glow = Rect::new(track.x - 8.0, track.y - 6.0, track.w + 16.0, track.h + 12.0);
        c.fill_radial_light(
            glow,
            track.x + track.w * 0.5,
            track.y + track.h * 0.5,
            track.w * 0.62,
            track.h * 0.80,
            (WHITE, 0.20),
            (WHITE, 0.05),
            (WHITE, 0.0),
        );
        c.fill(track, WHITE, track_h * 0.5);
    } else {
        c.fill_rgba(track, WHITE, if enabled { 0.11 } else { 0.04 }, track_h * 0.5);
    }
    let kx = track.x
        + if on {
            track_w - track_h * 0.5
        } else {
            track_h * 0.5
        };
    c.dot(
        kx,
        track.y + track_h * 0.5,
        6.8,
        if !enabled {
            FAINT
        } else if on {
            INK_DARK
        } else {
            TEXT2
        },
    );
}

pub const YOUTUBE_PILL_W: f32 = 74.0;
pub const GUIDE_PILL_W: f32 = 72.0;
pub const SNOW_PILL_W: f32 = 32.0;
pub const WHEEL_PILL_W: f32 = 80.0;
pub const SUPPORT_PILL_W: f32 = 98.0;

pub fn telemetry_pill_w(telemetry: &str, update_version: &str, s: &Scene, header_right: f32) -> f32 {
    if telemetry.is_empty() {
        0.0
    } else {
        let update_w = if update_version.is_empty() {
            0.0
        } else {
            update_pill_w(update_version) + 10.0
        };
        let pills_w = YOUTUBE_PILL_W
            + 8.0
            + GUIDE_PILL_W
            + 8.0
            + SNOW_PILL_W
            + 8.0
            + WHEEL_PILL_W
            + 8.0
            + SUPPORT_PILL_W
            + 10.0
            + update_w;
        let max_room = (header_right - s.center.x - pills_w - 210.0).max(0.0);
        if max_room < 110.0 {
            0.0
        } else {
            (telemetry.len() as f32 * 5.6 + 26.0).clamp(112.0, max_room.max(112.0))
        }
    }
}

pub fn update_pill_w(version_short: &str) -> f32 {
    (version_short.len() as f32 * 6.8 + 84.0).clamp(108.0, 148.0)
}

pub fn shell(c: &mut Canvas, s: &Scene, v: &View, snow: &SnowField) {
    // 1. Deep Obsidian Void + gentle overhead winter ambient light
    c.fill(Rect::new(0.0, 0.0, s.width, s.height), VOID, 0.0);
    c.fill_radial_light(
        Rect::new(0.0, 0.0, s.width, s.footer_y),
        s.width * 0.52,
        -28.0,
        s.width * 0.65,
        s.footer_y * 0.72,
        (WHITE, 0.085),
        (WHITE, 0.020),
        (WHITE, 0.0),
    );
    // Subtle cursor-following atmospheric torchlight across the open void
    if v.cursor_active {
        c.fill_radial_light(
            Rect::new(0.0, 0.0, s.width, s.footer_y),
            v.cursor_x,
            v.cursor_y,
            260.0,
            220.0,
            (WHITE, 0.036),
            (WHITE, 0.010),
            (WHITE, 0.0),
        );
    }

    // 2. Polar Frost Aurora Mist + 4-layer rotating dendritic snowfall
    if v.snow_enabled {
        snow.paint_backdrop(c, s.width, s.height, v.snow_time);
    }

    // 3. Sculpted translucent left Icon Rail
    c.fill_rgba(s.rail, CHASSIS, 0.72, 0.0);
    c.line_rgba(s.rail.right(), 0.0, s.rail.right(), s.footer_y, WHITE, 0.055, 1.0);
    if let Some(brand) = &v.brand {
        c.image(brand, Rect::new(21.0, 16.0, 32.0, 32.0), false, false);
    } else {
        c.circle_rgba(37.0, 32.0, 11.0, WHITE, 0.82, 1.4);
        c.dot(37.0, 32.0, 3.2, WHITE);
    }
    c.label_rgba(
        &litewall_core::build::short_version(),
        Rect::new(0.0, s.footer_y - 30.0, s.rail.w, 18.0),
        9.5,
        WHITE,
        0.34,
        false,
        true,
    );

    // 4. Context-aware Library Drawer (ONLY on Stage & Lists so Desktop/Widgets/Prefs breathe)
    if s.has_library {
        let lib_x = s.rail.right();
        let lib_w = s.sidebar.w - lib_x;
        c.fill_rgba(Rect::new(lib_x, 0.0, lib_w, s.footer_y), SIDEBAR_BG, 0.52, 0.0);
        c.line_rgba(s.sidebar.right(), 0.0, s.sidebar.right(), s.footer_y, WHITE, 0.055, 1.0);
        c.label(
            "Library",
            Rect::new(lib_x + 16.0, s.library_title_y, lib_w - 68.0, 20.0),
            12.0,
            TEXT,
            true,
            false,
        );
        c.label_rgba(
            &v.library_count.to_string(),
            Rect::new(s.sidebar.right() - 48.0, s.library_title_y, 34.0, 20.0),
            10.0,
            WHITE,
            0.40,
            false,
            true,
        );
        whisper_divider(c, lib_x + 14.0, s.search_y + 70.0, s.sidebar.right() - 14.0);

        if v.library_count == 0 {
            let empty = Rect::new(lib_x + 14.0, s.list_y, lib_w - 28.0, s.list_h);
            let (head, sub) = if v.library_total > 0 {
                ("No matches", "Clear search or filter")
            } else {
                ("Empty library", "Drop a file or click Add")
            };
            let mid = empty.y + empty.h * 0.5;
            film_icon(c, empty.x + empty.w / 2.0, mid - 18.0, 26.0, FAINT);
            c.label(head, Rect::new(empty.x + 8.0, mid + 4.0, empty.w - 16.0, 18.0), 11.5, TEXT2, false, true);
            c.label(sub, Rect::new(empty.x + 8.0, mid + 22.0, empty.w - 16.0, 16.0), 9.5, MUTED, false, true);
        }
    }

    // 5. Sleek Workspace Header
    let (title, subtitle) = match v.page {
        PAGE_WALLPAPER => ("Stage", "Preview, tune & apply · 1080p 30 FPS"),
        PAGE_PLAYLISTS => ("Playlists", "Auto-rotate collections · 1 scene in RAM"),
        PAGE_DESKTOP => ("Desktop Studio", "Taskbar, Start, Island, Cursors & Lock"),
        PAGE_WIDGETS => ("Widgets", "Calm monochrome desktop widgets"),
        _ => ("Preferences", "Profiles, auto-pause, hotkeys & rules"),
    };
    let header_right = s.right.right();
    let pill_w = telemetry_pill_w(&v.telemetry, &v.update_version, s, header_right);
    let reserve_right = YOUTUBE_PILL_W
        + 8.0
        + GUIDE_PILL_W
        + 8.0
        + SNOW_PILL_W
        + 8.0
        + WHEEL_PILL_W
        + 8.0
        + SUPPORT_PILL_W
        + 10.0
        + if v.update_version.is_empty() {
            0.0
        } else {
            update_pill_w(&v.update_version) + 10.0
        }
        + if pill_w > 0.0 { pill_w + 10.0 } else { 0.0 };
    let title_w = (header_right - s.center.x - reserve_right).max(110.0);
    c.label(title, Rect::new(s.center.x, 8.0, title_w, 28.0), 21.0, WHITE, true, false);
    c.label_rgba(
        subtitle,
        Rect::new(
            s.center.x,
            34.0,
            (title_w + 80.0).min(header_right - s.center.x - reserve_right + 12.0).max(120.0),
            16.0,
        ),
        10.5,
        WHITE,
        0.46,
        false,
        false,
    );

    if pill_w > 0.0 {
        let pill = Rect::new(header_right - pill_w, 15.0, pill_w, 28.0);
        c.fill_rgba(pill, WHITE, 0.042, 14.0);
        c.dot(
            pill.x + 12.0,
            pill.y + pill.h * 0.5,
            2.6,
            if v.playing {
                WHITE
            } else if v.running {
                TEXT2
            } else {
                FAINT
            },
        );
        c.label(
            &v.telemetry,
            Rect::new(pill.x + 21.0, pill.y + 1.0, pill.w - 30.0, pill.h - 2.0),
            9.5,
            if v.running { TEXT } else { MUTED },
            false,
            false,
        );
    }

    // 6. Frameless underline rule under Desktop Studio / Preferences tab strips
    if v.page == PAGE_DESKTOP && s.desktop_tabs_bar.w > 10.0 {
        whisper_divider(
            c,
            s.desktop_tabs_bar.x,
            s.desktop_tabs_bar.bottom() - 1.0,
            s.desktop_tabs_bar.right(),
        );
    } else if v.page == PAGE_PREFERENCES && s.prefs_tabs_bar.w > 10.0 {
        whisper_divider(
            c,
            s.center.x,
            s.prefs_tabs_bar.bottom() + 1.0,
            s.right.right(),
        );
    }

    // 7. Sleek open vertical divider between columns (replaces heavy card borders!)
    if matches!(v.page, PAGE_DESKTOP | PAGE_WIDGETS | PAGE_PREFERENCES | PAGE_PLAYLISTS) {
        let dx = s.right.x - 9.0;
        let top_y = s.center.y + 4.0;
        let bot_y = (s.footer_y - 18.0).min(s.center.y + s.center_height.max(s.right_height));
        if bot_y > top_y + 20.0 {
            c.line_rgba(dx, top_y, dx, bot_y, WHITE, 0.055, 1.0);
        }
    }

    // 8. Frameless Bottom Transport Bar (single subtle top hairline)
    c.fill_rgba(Rect::new(0.0, s.footer_y, s.width, s.footer.h), CHASSIS, 0.80, 0.0);
    c.line_rgba(0.0, s.footer_y, s.width, s.footer_y, WHITE, 0.07, 1.0);
    c.catchlight_bar(Rect::new(0.0, s.footer_y, s.width, 2.0), 0.18, 0.22);

    let thumb = Rect::new(16.0, s.footer_y + 15.0, 56.0, 38.0);
    c.with_dark_scope(|c| {
        c.fill_rgba(thumb, PURE_BLACK, 0.55, 8.0);
        if let Some(preview) = &v.preview {
            c.image(
                preview,
                Rect::new(thumb.x + 1.0, thumb.y + 1.0, thumb.w - 2.0, thumb.h - 2.0),
                true,
                false,
            );
        } else {
            film_icon(c, thumb.x + thumb.w / 2.0, thumb.y + thumb.h / 2.0, 22.0, FAINT);
        }
    });
    c.dot(
        88.0,
        s.footer_y + 24.0,
        3.2,
        if v.busy || v.playing || !v.error.is_empty() {
            WHITE
        } else if v.running {
            if v.paused { MUTED } else { TEXT2 }
        } else {
            FAINT
        },
    );
}

const SVG_YOUTUBE_PLAY: &str = "M6.2 5h11.6C20.2 5 22 6.8 22 9.2v5.6c0 2.4-1.8 4.2-4.2 4.2H6.2C3.8 19 2 17.2 2 14.8V9.2C2 6.8 3.8 5 6.2 5zM10 9v6l5.2-3L10 9z";
const SVG_GUIDE_BOOK: &str = "M12 6.2C10.5 5 8.4 4.4 6 4.4 4.5 4.4 3.2 4.6 2.2 5c-.5.2-.7.6-.7 1.1v11.6c0 .7.6 1.2 1.3 1 1-.3 2.1-.5 3.2-.5 2.2 0 4.2.7 5.5 1.9.3.2.7.2 1 0 1.3-1.2 3.3-1.9 5.5-1.9 1.1 0 2.2.2 3.2.5.7.2 1.3-.3 1.3-1V6.1c0-.5-.2-.9-.7-1.1-1-.4-2.3-.6-3.8-.6-2.4 0-4.5.6-6 1.8zm-1 1.6v9.8c-1.3-.8-3-1.2-5-1.2-.9 0-1.8.1-2.6.3V6.9c.8-.2 1.7-.3 2.6-.3 2 0 3.7.4 5 1.2zm2 0c1.3-.8 3-1.2 5-1.2.9 0 1.8.1 2.6.3v9.8c-.8-.2-1.7-.3-2.6-.3-2 0-3.7.4-5 1.2V7.8z";
const SVG_WHEEL_ORBIT: &str = "M10.4 2.13c-4.13.68-7.59 4.14-8.27 8.27l2.92.49c.45-2.76 2.69-5 5.45-5.45l-.1-3.31zM13.6 2.13l-.1 3.31c2.76.45 5 2.69 5.45 5.45l2.92-.49c-.68-4.13-4.14-7.59-8.27-8.27zM21.87 13.6l-2.92-.49c-.45 2.76-2.69 5-5.45 5.45l.1 3.31c4.13-.68 7.59-4.14 8.27-8.27zM10.4 21.87l.1-3.31c-2.76-.45-5-2.69-5.45-5.45l-2.92.49c.68 4.13 4.14 7.59 8.27 8.27zM12 9.2c-1.55 0-2.8 1.25-2.8 2.8s1.25 2.8 2.8 2.8 2.8-1.25 2.8-2.8-1.25-2.8-2.8-2.8z";
const SVG_BMC_CUP: &str = "M5.5 6h11.5c.6 0 1 .4 1 1s-.4 1-1 1H5.5c-.6 0-1-.4-1-1s.4-1 1-1zM8.2 1.8c.4.8.4 1.6 0 2.4-.2.4.1.9.6.9.3 0 .5-.1.6-.4.7-1.2.7-2.6 0-3.6-.3-.4-.8-.5-1.1-.2-.3.2-.3.6-.1.9zM12.4 1.8c.4.8.4 1.6 0 2.4-.2.4.1.9.6.9.3 0 .5-.1.6-.4.7-1.2.7-2.6 0-3.6-.3-.4-.8-.5-1.1-.2-.3.2-.3.6-.1.9zM6.2 9h10.2l-.9 10.6c-.1 1-.9 1.9-2 1.9H9.1c-1.1 0-1.9-.9-2-1.9L6.2 9zM11.3 18.1l-.3-.2c-1.9-1.4-3-2.5-3-3.8 0-1 .8-1.8 1.8-1.8.6 0 1.2.3 1.5.8.3-.5.9-.8 1.5-.8 1 0 1.8.8 1.8 1.8 0 1.3-1.1 2.4-3 3.8l-.3.2zM16.25 10.8h1.85c1.6 0 2.9 1.3 2.9 2.9s-1.3 2.9-2.9 2.9h-2.32l.15-1.8h2.17c.6 0 1.1-.5 1.1-1.1s-.5-1.1-1.1-1.1h-1.99l.14-1.8z";
const SVG_GITHUB: &str = "M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12";
const SVG_X: &str = "M18.244 2.25h3.308l-7.227 8.26 8.502 11.24H16.17l-5.214-6.817L4.99 21.75H1.68l7.73-8.835L1.254 2.25H8.08l4.713 6.231zm-1.161 17.52h1.833L7.084 4.126H5.117z";
const SVG_INSTAGRAM: &str = "M7 2C4.24 2 2 4.24 2 7v10c0 2.76 2.24 5 5 5h10c2.76 0 5-2.24 5-5V7c0-2.76-2.24-5-5-5H7zM7 4h10c1.66 0 3 1.34 3 3v10c0 1.66-1.34 3-3 3H7c-1.66 0-3-1.34-3-3V7c0-1.66 1.34-3 3-3zM12 6.8c-2.87 0-5.2 2.33-5.2 5.2s2.33 5.2 5.2 5.2 5.2-2.33 5.2-5.2-2.33-5.2-5.2-5.2zM12 8.8c1.77 0 3.2 1.43 3.2 3.2s-1.43 3.2-3.2 3.2-3.2-1.43-3.2-3.2 1.43-3.2 3.2-3.2zM17.6 5.1c-.72 0-1.3.58-1.3 1.3s.58 1.3 1.3 1.3 1.3-.58 1.3-1.3-.58-1.3-1.3-1.3z";
const SVG_TIKTOK: &str = "M12.525.02c1.31-.02 2.61-.01 3.91-.02.08 1.53.63 3.09 1.75 4.17 1.12 1.11 2.7 1.62 4.24 1.79v4.03c-1.44-.05-2.89-.35-4.2-.97-.57-.26-1.1-.59-1.62-.93-.01 2.92.01 5.84-.02 8.75-.08 1.4-.54 2.79-1.35 3.94-1.31 1.92-3.58 3.17-5.91 3.21-1.43.08-2.86-.31-4.08-1.03-2.02-1.19-3.44-3.37-3.65-5.71-.02-.5-.03-1-.01-1.49.18-1.9 1.12-3.72 2.58-4.96 1.66-1.44 3.98-2.13 6.15-1.72.02 1.48-.04 2.96-.04 4.44-.99-.32-2.15-.23-3.02.37-.63.41-1.11 1.04-1.36 1.75-.21.51-.15 1.07-.14 1.61.24 1.64 1.82 3.02 3.5 2.87 1.12-.01 2.19-.66 2.77-1.61.19-.33.4-.67.41-1.06.1-1.79.06-3.57.07-5.36.01-4.03-.01-8.05.02-12.07z";
const SVG_FACEBOOK: &str = "M12 1C5.925 1 1 5.925 1 12s4.925 11 11 11 11-4.925 11-11S18.075 1 12 1zM15.8 12.9l.45-2.9h-2.8V8.1c0-.8.38-1.57 1.64-1.57h1.27V4.06s-1.15-.2-2.25-.2c-2.3 0-3.8 1.4-3.8 3.92V10H7.75v2.9h2.56v7.1h3.14v-7.1h2.35z";
const SVG_WAVES: &str = "M2 6.8c2.5-2.6 5-2.6 7.5 0s5 2.6 7.5 0c1.8-1.8 3.4-1.8 5 0v2.3c-1.6-1.8-3.2-1.8-5 0-2.5 2.6-5 2.6-7.5 0s-5-2.6-7.5 0V6.8zM2 11.4c2.5-2.6 5-2.6 7.5 0s5 2.6 7.5 0c1.8-1.8 3.4-1.8 5 0v2.3c-1.6-1.8-3.2-1.8-5 0-2.5 2.6-5 2.6-7.5 0s-5-2.6-7.5 0v-2.3zM2 16c2.5-2.6 5-2.6 7.5 0s5 2.6 7.5 0c1.8-1.8 3.4-1.8 5 0v2.3c-1.6-1.8-3.2-1.8-5 0-2.5 2.6-5 2.6-7.5 0s-5-2.6-7.5 0V16z";
const SVG_MOTION_FRAME: &str = "M5.5 4h13C20.43 4 22 5.57 22 7.5v9c0 1.93-1.57 3.5-3.5 3.5h-13C3.57 20 2 18.43 2 16.5v-9C2 5.57 3.57 4 5.5 4zm0 2C4.67 6 4 6.67 4 7.5v9c0 .83.67 1.5 1.5 1.5h13c.83 0 1.5-.67 1.5-1.5v-9c0-.83-.67-1.5-1.5-1.5h-13zM10 8.8v6.4l5.4-3.2L10 8.8z";
const SVG_DISCORD: &str = "M20.317 4.37c-1.53-.702-3.17-1.219-4.885-1.515-.03-.005-.06.009-.076.036-.211.375-.444.864-.608 1.25-1.845-.276-3.68-.276-5.487 0-.163-.393-.405-.874-.617-1.25-.016-.027-.046-.041-.076-.036-1.714.295-3.354.812-4.885 1.515-.014.006-.025.016-.033.028C.533 9.046-.32 13.58.099 18.057c.002.022.015.043.033.056 2.053 1.508 4.041 2.423 5.993 3.029.03.01.063-.001.082-.027.462-.63.873-1.295 1.226-1.994.022-.042.001-.093-.043-.11-.653-.247-1.274-.549-1.872-.892-.049-.028-.052-.098-.008-.131.126-.094.252-.192.372-.291.022-.018.052-.022.078-.01 3.928 1.793 8.18 1.793 12.061 0 .026-.012.056-.009.079.01.12.099.246.198.373.292.044.033.041.103-.007.131-.598.35-1.22.645-1.873.891-.044.017-.064.068-.042.111.36.698.772 1.363 1.225 1.993.019.026.052.037.082.028 1.961-.607 3.95-1.522 6.002-3.029.019-.013.031-.034.033-.055.5-5.177-.838-9.674-3.549-13.66-.006-.013-.018-.023-.032-.029zM8.02 15.331c-1.183 0-2.157-1.086-2.157-2.419 0-1.333.956-2.419 2.157-2.419 1.21 0 2.176 1.095 2.157 2.419 0 1.333-.956 2.419-2.157 2.419zm7.975 0c-1.183 0-2.157-1.086-2.157-2.419 0-1.333.955-2.419 2.157-2.419 1.21 0 2.176 1.095 2.157 2.419 0 1.333-.946 2.419-2.157 2.419z";

pub fn youtube_help_pill(c: &mut Canvas, r: Rect, v: &Component) {
    let hover = v.hover || v.pressed;
    c.fill_rgba(r, WHITE, if hover { 0.11 } else { 0.044 }, 14.0);
    if v.focus || hover {
        c.border_rgba(r, WHITE, if v.focus { 0.85 } else { 0.30 }, 1.0, 14.0);
    }
    let ir = Rect::new(r.x + 8.5, r.y + (r.h - 15.0) * 0.5, 15.0, 15.0);
    c.fill_svg_path(ir, SVG_YOUTUBE_PLAY, 24.0, WHITE, if hover { 0.98 } else { 0.86 });
    c.label_rgba(
        "Help ↗",
        Rect::new(r.x + 25.0, r.y, r.w - 30.0, r.h),
        10.2,
        WHITE,
        if hover { 0.98 } else { 0.84 },
        true,
        true,
    );
}

pub fn guide_pill(c: &mut Canvas, r: Rect, v: &Component, open: bool) {
    let hover = v.hover || v.pressed;
    if open {
        c.fill_rgba(r, WHITE, if hover { 0.18 } else { 0.13 }, 14.0);
        c.border_rgba(r, WHITE, 0.44, 1.0, 14.0);
    } else if hover {
        c.fill_rgba(r, WHITE, 0.10, 14.0);
        c.border_rgba(r, WHITE, 0.28, 1.0, 14.0);
    } else {
        c.fill_rgba(r, WHITE, 0.042, 14.0);
    }
    if v.focus {
        c.border_rgba(r, WHITE, 0.85, 1.4, 14.0);
    }
    let ir = Rect::new(r.x + 8.5, r.y + (r.h - 14.0) * 0.5, 14.0, 14.0);
    c.fill_svg_path(ir, SVG_GUIDE_BOOK, 24.0, WHITE, if open || hover { 0.98 } else { 0.82 });
    c.label_rgba(
        "Guide",
        Rect::new(r.x + 25.0, r.y, r.w - 31.0, r.h),
        10.2,
        WHITE,
        if open || hover { 0.98 } else { 0.82 },
        true,
        true,
    );
}

fn draw_checkmark(c: &mut Canvas, r: Rect, rgb: u32, alpha: f32, width: f32) {
    let x1 = r.x + r.w * 0.24;
    let y1 = r.y + r.h * 0.52;
    let x2 = r.x + r.w * 0.44;
    let y2 = r.y + r.h * 0.72;
    let x3 = r.x + r.w * 0.78;
    let y3 = r.y + r.h * 0.30;
    c.line_rgba(x1, y1, x2, y2, rgb, alpha, width);
    c.line_rgba(x2, y2, x3, y3, rgb, alpha, width);
}

pub fn auto_opt_footer_pill(
    c: &mut Canvas,
    r: Rect,
    v: &Component,
    on: bool,
    cinema_override: bool,
) {
    let hover = v.enabled && (v.hover || v.pressed);
    let dim = if v.enabled { 1.0 } else { 0.42 };
    if on && !cinema_override {
        c.fill_rgba(r, WHITE, if v.pressed { 0.16 } else if hover { 0.13 } else { 0.082 }, 10.0);
        c.border_rgba(r, WHITE, if hover { 0.44 } else { 0.22 }, 1.0, 10.0);
    } else if hover {
        c.fill_rgba(r, WHITE, 0.09, 10.0);
        c.border_rgba(r, WHITE, 0.28, 1.0, 10.0);
    } else {
        c.fill_rgba(r, WHITE, 0.036, 10.0);
        c.border_rgba(r, WHITE, 0.12, 1.0, 10.0);
    }
    if v.focus {
        c.border_rgba(r, WHITE, 0.85, 1.4, 10.0);
    }

    let box_sz = 18.0;
    let cb = Rect::new(r.x + 10.0, r.y + (r.h - box_sz) * 0.5, box_sz, box_sz);
    if on && !cinema_override {
        c.fill_rgba(cb, WHITE, 0.96 * dim, 5.0);
        draw_checkmark(c, cb, INK_DARK, 0.98 * dim, 2.0);
    } else if on && cinema_override {
        c.fill_rgba(cb, WHITE, 0.24 * dim, 5.0);
        c.border_rgba(cb, WHITE, 0.45 * dim, 1.0, 5.0);
        c.dot_rgba(cb.x + cb.w * 0.5, cb.y + cb.h * 0.5, 2.8, WHITE, 0.82 * dim);
    } else {
        c.fill_rgba(cb, PURE_BLACK, 0.34, 5.0);
        c.border_rgba(cb, WHITE, 0.34 * dim, 1.1, 5.0);
    }

    let tx = cb.right() + 9.0;
    let tw = (r.right() - tx - 8.0).max(60.0);
    c.label_rgba(
        "Auto-Optimize",
        Rect::new(tx, r.y + 4.0, tw, 15.0),
        10.6,
        WHITE,
        (if on { 0.95 } else { 0.72 }) * dim,
        true,
        false,
    );
    let sub = if on && cinema_override {
        "Cinema · raw"
    } else if on {
        "1080p · 30 FPS"
    } else {
        "Original file"
    };
    c.label_rgba(
        sub,
        Rect::new(tx, r.y + 18.5, tw, 13.0),
        8.6,
        WHITE,
        (if on && !cinema_override { 0.58 } else { 0.44 }) * dim,
        false,
        false,
    );
}

pub fn snow_pill(c: &mut Canvas, r: Rect, v: &Component, active: bool) {
    let hover = v.hover || v.pressed;
    if active {
        c.fill_rgba(r, WHITE, if hover { 0.16 } else { 0.10 }, 14.0);
        if hover {
            c.border_rgba(r, WHITE, 0.42, 1.0, 14.0);
        }
    } else if hover {
        c.fill_rgba(r, WHITE, 0.08, 14.0);
    } else {
        c.fill_rgba(r, WHITE, 0.036, 14.0);
    }
    if v.focus {
        c.border_rgba(r, WHITE, 0.85, 1.4, 14.0);
    }
    snowflake_icon(
        c,
        r.x + r.w * 0.5,
        r.y + r.h * 0.5,
        6.2,
        WHITE,
        if active { 0.96 } else if hover { 0.76 } else { 0.42 },
    );
}

pub fn wheel_pill(c: &mut Canvas, r: Rect, v: &Component) {
    let hover = v.hover || v.pressed;
    c.fill_rgba(r, WHITE, if hover { 0.10 } else { 0.042 }, 14.0);
    if v.focus || hover {
        c.border_rgba(r, WHITE, if v.focus { 0.85 } else { 0.28 }, 1.0, 14.0);
    }
    let ir = Rect::new(r.x + 8.5, r.y + (r.h - 14.0) * 0.5, 14.0, 14.0);
    c.fill_svg_path(ir, SVG_WHEEL_ORBIT, 24.0, WHITE, if hover { 0.98 } else { 0.86 });
    c.label("Wheel", Rect::new(r.x + 24.0, r.y, r.w - 30.0, r.h), 10.5, WHITE, true, true);
}

fn coffee_icon(c: &mut Canvas, x: f32, y: f32, color: u32) {
    c.fill_svg_path(Rect::new(x - 1.5, y - 1.5, 14.5, 14.5), SVG_BMC_CUP, 24.0, color, 0.96);
}

pub fn support_pill(c: &mut Canvas, r: Rect, v: &Component) {
    let hover = v.hover || v.pressed;
    c.fill_rgba(r, WHITE, if hover { 0.11 } else { 0.044 }, 14.0);
    if v.focus || hover {
        c.border_rgba(r, WHITE, if v.focus { 0.85 } else { 0.30 }, 1.0, 14.0);
    }
    let icon_y = r.y + (r.h - 11.0) * 0.5;
    coffee_icon(c, r.x + 10.0, icon_y, WHITE);
    c.label("Support ↗", Rect::new(r.x + 23.0, r.y, r.w - 27.0, r.h), 10.5, WHITE, true, true);
}

pub fn update_pill(c: &mut Canvas, r: Rect, v: &Component, glow: f32) {
    let hover = v.hover || v.pressed;
    let g = glow.clamp(0.0, 1.0);
    let halo = Rect::new(r.x - 18.0, r.y - 10.0, r.w + 36.0, r.h + 20.0);
    c.fill_radial_light(
        halo,
        r.x + r.w * 0.5,
        r.y + r.h * 0.5,
        r.w * 0.62,
        r.h * 0.90,
        (WHITE, if hover { 0.34 } else { 0.14 + g * 0.18 }),
        (WHITE, if hover { 0.14 } else { 0.05 + g * 0.09 }),
        (WHITE, 0.0),
    );
    c.fill_vertical(r, 14.0, (0x202020, 0.95), (0x101010, 0.98));
    c.border_rgba(r, WHITE, if hover { 0.92 } else { 0.42 + g * 0.42 }, 1.2, 14.0);
    c.dot(r.x + 13.0, r.y + r.h * 0.5, 2.7, WHITE);
    let text = if v.label.is_empty() {
        "Update ↗".to_string()
    } else {
        format!("Update {} ↗", v.label)
    };
    c.label(&text, Rect::new(r.x + 21.0, r.y, r.w - 27.0, r.h), 10.5, WHITE, true, true);
}

fn draw_stage_backdrop(c: &mut Canvas, stage: Rect, still: Option<&Arc<Still>>, dim: f32) {
    c.fill_rgba(Rect::new(stage.x, stage.y + 5.0, stage.w, stage.h), PURE_BLACK, 0.50, 16.0);
    c.fill_vertical(stage, 16.0, (0x121212, 0.96), (0x060606, 0.98));
    c.clip(stage);
    if let Some(img) = still {
        c.image_fit_alpha(img, stage, "fill", 1.0 - dim);
        c.fill_vertical(stage, 0.0, (PURE_BLACK, dim * 0.72), (PURE_BLACK, (dim + 0.18).min(0.82)));
    } else {
        c.fill_radial_light(
            stage,
            stage.x + stage.w * 0.5,
            stage.y + stage.h * 0.22,
            stage.w * 0.58,
            stage.h * 0.48,
            (WHITE, 0.14),
            (WHITE, 0.04),
            (WHITE, 0.0),
        );
        let horizon = stage.y + stage.h * 0.72;
        c.fill_vertical(
            Rect::new(stage.x, horizon, stage.w, stage.bottom() - horizon),
            0.0,
            (0x161616, 0.90),
            (0x050505, 0.96),
        );
        c.line_rgba(stage.x, horizon, stage.right(), horizon, WHITE, 0.12, 1.0);
    }
}

/// Photorealistic interactive previews inside `scene.desktop_preview` on all 7 Desktop tabs.
fn desktop_live_preview(c: &mut Canvas, stage: Rect, v: &View) {
    let backdrop_still = if v.inspector_tab == DESKTOP_TAB_LOCK_SCREEN {
        v.ls_preview.as_ref().or(v.preview.as_ref())
    } else {
        v.preview.as_ref()
    };
    let dim = if v.inspector_tab == DESKTOP_TAB_LOCK_SCREEN { 0.16 } else { 0.28 };
    draw_stage_backdrop(c, stage, backdrop_still, dim);

    let cx = stage.x + stage.w * 0.5;
    let cy = stage.y + stage.h * 0.52;

    match v.inspector_tab {
        DESKTOP_TAB_START_MENU => draw_start_menu_preview(c, stage, v),
        DESKTOP_TAB_SHELL_PANELS => draw_shell_panels_preview(c, stage, v),
        DESKTOP_TAB_EXPLORER => draw_explorer_preview(c, stage, v),
        DESKTOP_TAB_TOP_BAR | DESKTOP_TAB_TOP_BAR_BEHAVIOR => {
            // Photorealistic previews for ALL 6 distinct Island Types & Anchor Positions
            let sc = (f32::from(v.top_bar_scale.clamp(80, 130)) / 100.0).clamp(0.8, 1.3);
            let mode = v.top_bar_mode.as_str();
            let pos = v.top_bar_position.as_str();
            let is_bottom = matches!(pos, "bottom-left" | "bottom-center" | "bottom-right")
                || (pos == "custom" && v.top_bar_custom_y_pct >= 50);
            let is_notch = mode == "notch" && !is_bottom && pos != "custom";
            let is_edge = mode == "auto-reveal";
            let is_split = mode == "split";
            let is_orb = mode == "orb";
            let op = (f32::from(v.top_bar_opacity.min(100)) / 100.0).clamp(0.15, 1.0);
            let bg_rgb = match v.top_bar_surface.as_str() {
                "obsidian" => PURE_BLACK,
                "clear" => 0x161616,
                _ => 0x181818,
            };
            let bg_a = match v.top_bar_surface.as_str() {
                "obsidian" => 0.96,
                "clear" => 0.28 + 0.26 * op,
                _ => 0.52 + 0.40 * op,
            };
            let rim_a = if v.top_bar_surface == "frame" { 0.80 } else { 0.24 };
            let nw = if is_orb {
                (76.0 * sc).min(stage.w - 40.0)
            } else if is_edge {
                54.0
            } else if is_split {
                (224.0 * sc).min(stage.w - 36.0)
            } else {
                (204.0 * sc).min(stage.w - 36.0)
            };
            let nh = if is_edge {
                4.0
            } else {
                (34.0 * sc).min(46.0)
            };
            let min_x = stage.x + 12.0;
            let max_x = (stage.right() - nw - 12.0).max(min_x);
            let nx = match pos {
                "top-left" | "bottom-left" => min_x,
                "top-right" | "bottom-right" => max_x,
                "custom" => min_x + (max_x - min_x) * (f32::from(v.top_bar_custom_x_pct.min(100)) / 100.0),
                _ => cx - nw * 0.5,
            };
            let ny = if pos == "custom" {
                let top_y = stage.y + 8.0;
                let bot_y = (stage.bottom() - nh - 28.0).max(top_y);
                top_y + (bot_y - top_y) * (f32::from(v.top_bar_custom_y_pct.min(100)) / 100.0)
            } else if is_bottom {
                stage.bottom() - nh - if is_edge { 26.0 } else { 30.0 }
            } else if is_notch {
                stage.y
            } else if is_edge {
                stage.y + 5.0
            } else {
                stage.y + 10.0
            };
            let nr = if is_notch { 14.0 } else { nh * 0.5 };
            let notch = Rect::new(nx, ny, nw, nh);
            if v.top_bar_enabled {
                let mood_slot = ((v.snow_time / 2.2) as u32) % 5;
                let draw_preview_mascot = |c: &mut Canvas, mx: f32, my: f32| {
                    if v.top_bar_mascot == "eyes" || v.top_bar_mascot == "cat" {
                        if v.top_bar_mascot == "cat" {
                            c.line_rgba(mx - 8.5, my - 3.8, mx - 6.0, my - 7.8, WHITE, 0.85, 1.0);
                            c.line_rgba(mx + 6.0, my - 7.8, mx + 8.5, my - 3.8, WHITE, 0.85, 1.0);
                        }
                        let eye_h = if mood_slot == 1 { 0.8 } else if mood_slot == 2 { 1.4 } else { 3.0 };
                        let r_h = if mood_slot == 3 { 1.0 } else { eye_h };
                        c.fill_rgba(Rect::new(mx - 6.5, my - eye_h, 4.2, eye_h * 2.0), WHITE, 0.94, 2.0);
                        c.fill_rgba(Rect::new(mx + 2.5, my - r_h, 4.2, r_h * 2.0), WHITE, 0.94, 2.0);
                    } else if v.top_bar_mascot == "pulse" {
                        let pr = 4.6 + 1.5 * (v.snow_time * 3.0).sin().abs();
                        c.circle_rgba(mx, my, pr, WHITE, 0.85, 1.3);
                    }
                };
                if is_split {
                    let gap = 16.0;
                    let pw = (nw - gap) * 0.5;
                    let left_p = Rect::new(nx, ny, pw, nh);
                    let right_p = Rect::new(nx + pw + gap, ny, pw, nh);
                    for pr in [left_p, right_p] {
                        c.fill_rgba(pr, bg_rgb, bg_a, nr);
                        c.border_rgba(pr, WHITE, rim_a, 1.0, nr);
                        c.catchlight_bar(pr, 0.16, 0.30);
                    }
                    draw_preview_mascot(c, left_p.x + 26.0, ny + nh * 0.5);
                    for b in 0..3 {
                        let h = 4.0 + 6.5 * ((v.snow_time * (3.4 + b as f32 * 0.7) + b as f32).sin().abs());
                        c.fill_rgba(Rect::new(left_p.right() - 28.0 + b as f32 * 5.0, ny + nh * 0.5 - h * 0.5, 2.4, h), WHITE, 0.85, 1.2);
                    }
                    c.label("00:15", Rect::new(right_p.x + 8.0, ny, right_p.w - 30.0, nh), 10.2, WHITE, true, true);
                    c.circle_rgba(right_p.right() - 16.0, ny + nh * 0.5, 5.2, WHITE, 0.78, 1.6);
                } else if is_edge {
                    c.fill_rgba(notch, WHITE, 0.45, 2.0);
                    c.label_rgba("Hover top center to glide open", Rect::new(stage.x + 20.0, ny + 10.0, stage.w - 40.0, 14.0), 8.2, WHITE, 0.46, false, true);
                } else {
                    c.fill_rgba(notch, bg_rgb, bg_a, nr);
                    c.border_rgba(notch, WHITE, rim_a, 1.0, nr);
                    c.catchlight_bar(notch, 0.16, 0.30);
                    if is_orb {
                        draw_preview_mascot(c, nx + 24.0, ny + nh * 0.5);
                        c.label("00:15", Rect::new(nx + 36.0, ny, nw - 42.0, nh), 9.6, WHITE, true, true);
                    } else {
                        draw_preview_mascot(c, nx + 25.0, ny + nh * 0.5);
                        c.label("00:15", Rect::new(nx + 40.0, ny, 52.0, nh), 10.2, WHITE, true, false);
                        let eq_x = notch.right() - if v.top_bar_show_battery { 66.0 } else { 36.0 };
                        for b in 0..5 {
                            let h = 4.0 + 7.5 * ((v.snow_time * (3.6 + b as f32 * 0.7) + b as f32 * 1.1).sin().abs());
                            c.fill_rgba(Rect::new(eq_x + b as f32 * 4.2, ny + nh * 0.5 - h * 0.5, 2.2, h), WHITE, 0.85, 1.1);
                        }
                        if v.top_bar_show_battery {
                            c.label_rgba("84%", Rect::new(notch.right() - 40.0, ny, 32.0, nh), 9.0, WHITE, 0.76, false, true);
                        }
                    }
                    c.fill_radial_light(
                        Rect::new(nx - 28.0, notch.bottom() - 4.0, nw + 56.0, 30.0),
                        cx,
                        notch.bottom(),
                        nw * 0.50,
                        20.0,
                        (v.top_bar_glow_rgb, 0.28),
                        (v.top_bar_glow_rgb, 0.08),
                        (v.top_bar_glow_rgb, 0.0),
                    );
                }
            }

            if v.top_bar_preview_expanded {
                let hw = (stage.w * 0.78).min(326.0);
                let hh = 132.0;
                let hx_min = stage.x + 12.0;
                let hx_max = (stage.right() - hw - 12.0).max(hx_min);
                let hx = (nx + nw * 0.5 - hw * 0.5).clamp(hx_min, hx_max);
                let hy = if is_bottom {
                    (ny - hh - 12.0).max(stage.y + 8.0)
                } else {
                    (ny + nh + 16.0).min((stage.bottom() - hh - 26.0).max(stage.y + 8.0))
                };
                let hub = Rect::new(hx, hy, hw, hh);
                c.fill_rgba(Rect::new(hub.x + 2.0, hub.y + 6.0, hub.w, hub.h), PURE_BLACK, 0.45, 18.0);
                c.fill_rgba(hub, 0x0D0D0D, if v.top_bar_enabled { 0.88 } else { 0.28 }, 18.0);
                c.border_rgba(hub, WHITE, 0.16, 1.0, 18.0);
                c.catchlight_bar(hub, 0.16, 0.36);

                if v.top_bar_show_media {
                    let art = Rect::new(hub.x + 14.0, hub.y + 14.0, 56.0, 56.0);
                    c.fill_rgba(art, WHITE, 0.10, 10.0);
                    if let Some(still) = &v.preview {
                        c.image_fit_alpha(still, art, "fill", 0.94);
                    }
                    c.border_rgba(art, WHITE, 0.16, 1.0, 10.0);
                    c.label("Obsidian Nocturne", Rect::new(art.right() + 12.0, hub.y + 16.0, hub.w - 150.0, 18.0), 11.2, WHITE, true, false);
                    c.label_rgba("Live Audio · 24-bit", Rect::new(art.right() + 12.0, hub.y + 34.0, hub.w - 150.0, 14.0), 8.8, WHITE, 0.52, false, false);
                    // Playback transport glyphs on right
                    let tx = hub.right() - 62.0;
                    c.label("‹", Rect::new(tx, hub.y + 20.0, 14.0, 22.0), 14.0, WHITE, true, true);
                    c.fill(Rect::new(tx + 18.0, hub.y + 21.0, 20.0, 20.0), WHITE, 10.0);
                    c.label("❚❚", Rect::new(tx + 18.0, hub.y + 21.0, 20.0, 20.0), 7.5, INK_DARK, true, true);
                    c.label("›", Rect::new(tx + 42.0, hub.y + 20.0, 14.0, 22.0), 14.0, WHITE, true, true);

                    // Animated progress bar
                    let frac = (v.snow_time * 0.08).fract();
                    let pb_y = hub.y + 62.0;
                    c.line_rgba(art.right() + 12.0, pb_y, hub.right() - 16.0, pb_y, WHITE, 0.16, 2.5);
                    let pw = (hub.right() - 16.0) - (art.right() + 12.0);
                    c.line_rgba(art.right() + 12.0, pb_y, art.right() + 12.0 + pw * frac, pb_y, WHITE, 0.94, 2.5);
                }

                // Live enabled module chips along bottom of hub
                let mut chips = Vec::new();
                if v.top_bar_show_brightness { chips.push("Bright"); }
                if v.top_bar_show_volume { chips.push("Volume"); }
                if v.top_bar_show_shelf { chips.push("Shelf"); }
                if v.top_bar_show_focus { chips.push("Focus"); }
                if v.top_bar_show_notifs { chips.push("Notifs"); }
                if v.top_bar_show_quick { chips.push("Quick"); }
                let row_y = hub.bottom() - 36.0;
                whisper_divider(c, hub.x + 14.0, row_y - 8.0, hub.right() - 14.0);
                let count = chips.len().max(1) as f32;
                let cw = (hub.w - 28.0 - (count - 1.0) * 6.0) / count;
                for (i, label) in chips.iter().enumerate() {
                    let cr = Rect::new(hub.x + 14.0 + i as f32 * (cw + 6.0), row_y, cw, 22.0);
                    c.fill_rgba(cr, WHITE, 0.08, 7.0);
                    c.label_rgba(label, cr, 8.2, WHITE, 0.85, false, true);
                }
            }
        }
        DESKTOP_TAB_CURSORS => {
            if v.cursor_trail {
                for i in 1..=6 {
                    let t = i as f32;
                    c.dot_rgba(cx - t * 13.0, cy + t * 8.5, (7.5 - t).max(1.4), WHITE, (0.34 - t * 0.05).max(0.04));
                }
            }
            if v.cursor_ripple {
                let phase = (v.snow_time * 0.7).fract();
                c.circle_rgba(cx, cy, 18.0 + phase * 34.0, WHITE, (1.0 - phase) * 0.42, 1.2);
                c.circle_rgba(cx, cy, 24.0, WHITE, 0.24, 1.0);
            }
            let glyph_r = Rect::new(cx - 28.0, cy - 28.0, 56.0, 56.0);
            cursor_pack_glyph(c, glyph_r, v.cursor_pack_idx.max(0), v.cursor_enabled, WHITE);
            c.label_rgba(
                &format!("{}  ·  {} px", v.cursor_pack_label, v.cursor_size_px),
                Rect::new(stage.x + 20.0, stage.bottom() - 34.0, stage.w - 40.0, 20.0),
                11.0,
                WHITE,
                0.80,
                true,
                true,
            );
        }
        DESKTOP_TAB_LOCK_SCREEN => {
            // Photorealistic Lock Screen Preview using exact chosen Lock Wallpaper
            let dim_a = if v.ls_standby { 0.28 } else { 0.14 };
            c.fill_rgba(stage, PURE_BLACK, dim_a, 0.0);
            mini_padlock_icon(c, cx, stage.y + 22.0, WHITE, 0.80);

            let clock_txt = if v.ls_24h { "00:15" } else { "12:15" };
            let plate_w = (stage.w * 0.72).min(300.0);
            let plate = Rect::new(cx - plate_w * 0.5, cy - 64.0, plate_w, 128.0);
            if v.ls_surface == "glass" || v.ls_surface == "obsidian" {
                let (rgb, a) = if v.ls_surface == "obsidian" { (0x080808, 0.76) } else { (0x1C1C1C, 0.42) };
                c.fill_rgba(plate, rgb, a, 18.0);
                c.border_rgba(plate, WHITE, 0.18, 1.0, 18.0);
                c.catchlight_bar(plate, 0.16, 0.34);
            }
            if v.ls_date {
                c.label_rgba("SATURDAY, DECEMBER 26", Rect::new(stage.x + 16.0, cy - 52.0, stage.w - 32.0, 16.0), 8.8, WHITE, 0.76, true, true);
            }
            if v.ls_clock {
                let (sz, bold) = match v.ls_clock_style.as_str() {
                    "mono" => (38.0, false),
                    "minimal" => (42.0, false),
                    _ => (48.0, true),
                };
                c.label(clock_txt, Rect::new(stage.x + 16.0, cy - 36.0, stage.w - 32.0, 56.0), sz, WHITE, bold, true);
            }
            let mut chips = Vec::new();
            if v.ls_weather { chips.push("-2° Clear"); }
            if v.ls_media { chips.push("♪ Playing"); }
            if v.ls_battery { chips.push("84%"); }
            if !chips.is_empty() {
                let cw = 72.0;
                let total = chips.len() as f32 * cw + (chips.len() as f32 - 1.0) * 8.0;
                let sx = cx - total * 0.5;
                for (i, label) in chips.iter().enumerate() {
                    let chip = Rect::new(sx + i as f32 * (cw + 8.0), cy + 28.0, cw, 22.0);
                    c.fill_rgba(chip, WHITE, 0.12, 11.0);
                    c.label_rgba(label, chip, 8.5, WHITE, 0.90, false, true);
                }
            }
            // Active Lock Wallpaper pill at bottom-left
            let pill_txt = format!("Wallpaper · {}", v.ls_source_label);
            let pill_w = (pill_txt.len() as f32 * 5.2 + 22.0).clamp(110.0, (stage.w - 28.0).max(110.0));
            let pill = Rect::new(stage.x + 12.0, stage.bottom() - 32.0, pill_w, 20.0);
            c.fill_rgba(pill, PURE_BLACK, 0.58, 10.0);
            c.label_rgba(&pill_txt, Rect::new(pill.x + 8.0, pill.y, pill.w - 16.0, pill.h), 8.2, WHITE, 0.80, false, false);
        }
        DESKTOP_TAB_STATS => {
            let mut items = Vec::new();
            if v.hud_cpu { items.push("CPU 12%"); }
            if v.hud_ram { items.push("RAM 38%"); }
            if v.hud_gpu { items.push("GPU 4%"); }
            if v.hud_net { items.push("NET 2.1M"); }
            if v.hud_ssd { items.push("SSD 18M"); }
            if v.hud_clock { items.push("00:15"); }
            if v.hud_battery { items.push("84%"); }
            if items.is_empty() { items.push("HUD Ready"); }
            let bar = Rect::new(stage.x + 14.0, stage.bottom() - 46.0, stage.w - 28.0, 32.0);
            c.fill_rgba(bar, PURE_BLACK, 0.68, 10.0);
            c.border_rgba(bar, WHITE, 0.14, 1.0, 10.0);
            let max_show = items.len().min(5);
            let pill_w = (max_show as f32 * 52.0 + 16.0).min(bar.w * 0.62);
            let hud_r = Rect::new(bar.x + 6.0, bar.y + 4.0, pill_w, 24.0);
            if v.hud_enabled {
                let rad = if v.hud_style == "minimal" { 4.0 } else { 10.0 };
                c.fill_rgba(hud_r, if v.hud_theme == "contrast" { WHITE } else { 0x161616 }, 0.88, rad);
                c.border_rgba(hud_r, WHITE, 0.24, 1.0, rad);
                let txt = items[..max_show].join(" · ");
                c.label(&txt, Rect::new(hud_r.x + 6.0, hud_r.y, hud_r.w - 12.0, hud_r.h), 8.2, if v.hud_theme == "contrast" { INK_DARK } else { WHITE }, true, true);
            }
            for i in 0..4 {
                mini_vector_app_icon(c, i, bar.right() - 128.0 + i as f32 * 18.0, bar.y + 16.0, 9.5, WHITE, 0.65);
            }
            mini_tray_cluster(c, bar.right() - 4.0, bar.y + 16.0, WHITE, 0.72, "00:15");
            let card = Rect::new(cx - 122.0, cy - 36.0, 244.0, 56.0);
            c.fill_rgba(card, PURE_BLACK, 0.48, 12.0);
            c.border_rgba(card, WHITE, 0.12, 1.0, 12.0);
            let style_label = litewall_core::taskbar_hud::HUD_STYLE_PRESETS
                .iter()
                .find(|(k, _)| *k == v.hud_style)
                .map(|(_, l)| *l)
                .unwrap_or(v.hud_style.as_str());
            let theme_label = litewall_core::taskbar_hud::HUD_ACCENT_THEMES
                .iter()
                .find(|(k, _)| *k == v.hud_theme)
                .map(|(_, l)| *l)
                .unwrap_or(v.hud_theme.as_str());
            c.label(
                &format!("{style_label}  ·  {theme_label} theme"),
                Rect::new(card.x + 12.0, card.y + 10.0, card.w - 24.0, 18.0),
                11.0,
                WHITE,
                true,
                true,
            );
            c.label_rgba(
                &format!("{} live metric{} enabled", items.len(), if items.len() == 1 { "" } else { "s" }),
                Rect::new(card.x + 12.0, card.y + 28.0, card.w - 24.0, 16.0),
                9.5,
                WHITE,
                0.58,
                false,
                true,
            );
        }
        DESKTOP_TAB_WHEEL => {
            // App Wheel Live Preview with REAL extracted Windows shell icons!
            let orbit = (f32::from(v.radial_radius.clamp(70, 150)) * 0.62).min(stage.h * 0.36);
            c.circle_rgba(cx, cy, orbit, WHITE, 0.18, 1.1);
            c.circle_rgba(cx, cy, orbit + 16.0, WHITE, 0.05, 1.0);
            let hub = Rect::new(cx - 24.0, cy - 24.0, 48.0, 48.0);
            c.fill_radial_light(
                Rect::new(cx - 42.0, cy - 42.0, 84.0, 84.0),
                cx,
                cy,
                40.0,
                40.0,
                (WHITE, 0.22),
                (WHITE, 0.06),
                (WHITE, 0.0),
            );
            c.fill(hub, if v.radial_enabled { WHITE } else { SURFACE_HI }, 24.0);
            c.label("HUB", hub, 9.5, if v.radial_enabled { INK_DARK } else { TEXT2 }, true, true);

            let count = v.radial_preview_items.len().min(8);
            for (i, (label, kind, icon_opt)) in v.radial_preview_items.iter().take(count).enumerate() {
                let a = -PI * 0.5 + (i as f32) * (TAU / count.max(1) as f32);
                let nx = cx + a.cos() * orbit;
                let ny = cy + a.sin() * orbit;
                let is_sel = i as i32 == v.radial_selected_idx;
                let node = Rect::new(nx - 22.0, ny - 22.0, 44.0, 44.0);
                if is_sel {
                    c.fill_radial_light(
                        Rect::new(nx - 34.0, ny - 34.0, 68.0, 68.0),
                        nx,
                        ny,
                        32.0,
                        32.0,
                        (WHITE, 0.26),
                        (WHITE, 0.08),
                        (WHITE, 0.0),
                    );
                }
                c.fill_rgba(node, 0x101010, if is_sel { 0.96 } else { 0.86 }, 12.0);
                c.border_rgba(node, WHITE, if is_sel { 0.72 } else if v.radial_enabled { 0.24 } else { 0.10 }, if is_sel { 1.3 } else { 1.0 }, 12.0);
                if let Some(still) = icon_opt {
                    c.image_fit(still, Rect::new(node.x + 8.0, node.y + 8.0, 28.0, 28.0), "fit");
                } else {
                    let fk = match kind.as_str() {
                        "folder" => 1,
                        "url" => 0,
                        "action" => 3,
                        _ => 11,
                    };
                    mini_vector_app_icon(c, fk, nx, ny, 16.0, WHITE, if v.radial_enabled { 0.92 } else { 0.45 });
                }
                let short_lbl: String = label.chars().take(10).collect();
                c.label_rgba(
                    &short_lbl,
                    Rect::new(nx - 34.0, node.bottom() + 2.0, 68.0, 12.0),
                    7.6,
                    WHITE,
                    if is_sel { 0.96 } else { 0.72 },
                    is_sel,
                    true,
                );
            }
        }
        _ => draw_taskbar_preview(c, stage, v),
    }

    c.unclip();
    c.border_rgba(stage, WHITE, 0.12, 1.0, 16.0);
    c.catchlight_bar(stage, 0.14, 0.34);
}

fn draw_shell_panels_preview(c: &mut Canvas, stage: Rect, v: &View) {
    let pad = 16.0;
    let gap = 14.0;
    let col_w = ((stage.w - pad * 2.0 - gap) * 0.5).max(110.0);
    let op = (f32::from(v.pnl_opacity.min(100)) / 100.0).clamp(0.0, 1.0);
    let blur = (f32::from(v.pnl_blur.min(40)) / 40.0).clamp(0.0, 1.0);
    let rad = f32::from(v.pnl_radius.clamp(2, 24)).min(20.0);
    let glass_a = (0.08 + blur * 0.22 + op * 0.44).clamp(0.08, 0.78);
    let rim_a = 0.26;
    let tile_r: f32 = match v.pnl_tile_shape.as_str() {
        "pill" => 12.0,
        "sharp" => 2.0,
        _ => 8.0,
    };
    let alpha_mul = if v.pnl_enabled { 1.0 } else { 0.35 };

    // Left: Notification Center + Calendar
    let nh = (stage.h - pad * 2.0).max(140.0);
    let notif = Rect::new(stage.x + pad, stage.y + pad, col_w, nh * 0.56);
    c.fill_rgba(notif, 0x16181E, glass_a * alpha_mul, rad);
    if blur > 0.02 {
        c.fill_vertical(notif, rad, (WHITE, 0.09 * blur * alpha_mul), (WHITE, 0.01 * blur * alpha_mul));
    }
    c.border_rgba(notif, WHITE, rim_a * alpha_mul, 1.0, rad);
    c.catchlight_bar(notif, 0.14 * alpha_mul, 0.28 * alpha_mul);
    c.label_rgba("NOTIFICATIONS", Rect::new(notif.x + 12.0, notif.y + 8.0, notif.w - 24.0, 14.0), 8.2, WHITE, 0.62 * alpha_mul, true, false);
    for i in 0..2 {
        let card = Rect::new(notif.x + 10.0, notif.y + 26.0 + i as f32 * 34.0, notif.w - 20.0, 28.0);
        c.fill_rgba(card, WHITE, 0.08 * alpha_mul, tile_r.min(10.0));
        c.border_rgba(card, WHITE, 0.14 * alpha_mul, 1.0, tile_r.min(10.0));
        c.label_rgba(if i == 0 { "Lite Wallpaper · Ready" } else { "System · All smooth" }, Rect::new(card.x + 8.0, card.y, card.w - 16.0, card.h), 8.4, WHITE, 0.85 * alpha_mul, false, false);
    }

    let cal = Rect::new(stage.x + pad, notif.bottom() + 8.0, col_w, (stage.bottom() - pad - notif.bottom() - 8.0).max(52.0));
    c.fill_rgba(cal, 0x16181E, glass_a * alpha_mul, rad);
    if blur > 0.02 {
        c.fill_vertical(cal, rad, (WHITE, 0.08 * blur * alpha_mul), (WHITE, 0.01 * blur * alpha_mul));
    }
    c.border_rgba(cal, WHITE, rim_a * alpha_mul, 1.0, rad);
    c.label_rgba("December 2026", Rect::new(cal.x + 12.0, cal.y + 8.0, cal.w - 24.0, 16.0), 9.0, WHITE, 0.88 * alpha_mul, true, false);
    if !v.pnl_hide_focus && cal.h > 44.0 {
        c.label_rgba("Focus · 30 min", Rect::new(cal.x + 12.0, cal.bottom() - 20.0, cal.w - 24.0, 14.0), 8.0, WHITE, 0.56 * alpha_mul, false, false);
    }

    // Right: Quick Settings / Control Center
    let cc = Rect::new(stage.x + pad + col_w + gap, stage.y + pad, col_w, nh);
    c.fill_rgba(cc, 0x16181E, glass_a * alpha_mul, rad);
    if blur > 0.02 {
        c.fill_vertical(cc, rad, (WHITE, 0.09 * blur * alpha_mul), (WHITE, 0.01 * blur * alpha_mul));
    }
    c.border_rgba(cc, WHITE, rim_a * alpha_mul, 1.0, rad);
    c.catchlight_bar(cc, 0.14 * alpha_mul, 0.28 * alpha_mul);
    let tw = (cc.w - 28.0) * 0.5;
    let th = 32.0;
    for (idx, lbl) in ["Wi-Fi", "Bluetooth", "Access.", "Night"].into_iter().enumerate() {
        let r_i = (idx / 2) as f32;
        let c_i = (idx % 2) as f32;
        let tile = Rect::new(cc.x + 10.0 + c_i * (tw + 8.0), cc.y + 12.0 + r_i * (th + 8.0), tw, th);
        let active = idx < 2;
        c.fill_rgba(tile, WHITE, if active { 0.86 } else { 0.10 } * alpha_mul, tile_r);
        c.border_rgba(tile, WHITE, if active { 0.90 } else { 0.22 } * alpha_mul, 1.0, tile_r);
        c.label_rgba(lbl, tile, 8.6, if active { INK_DARK } else { WHITE }, (if active { 0.96 } else { 0.82 }) * alpha_mul, active, true);
    }
    let sl_y = cc.y + 106.0;
    for (i, frac) in [0.76f32, 0.54f32].into_iter().enumerate() {
        let sy = sl_y + i as f32 * 24.0;
        let track = Rect::new(cc.x + 14.0, sy, cc.w - 28.0, 5.0);
        c.fill_rgba(track, WHITE, 0.18 * alpha_mul, 2.5);
        c.fill_rgba(Rect::new(track.x, track.y, track.w * frac, 5.0), WHITE, 0.88 * alpha_mul, 2.5);
        c.circle_rgba(track.x + track.w * frac, sy + 2.5, 5.5, WHITE, 0.95 * alpha_mul, 1.2);
    }
    c.label_rgba(
        "Liquid Glass",
        Rect::new(cc.x + 10.0, cc.bottom() - 22.0, cc.w - 20.0, 14.0),
        7.8,
        WHITE,
        0.54 * alpha_mul,
        false,
        true,
    );
}

fn draw_explorer_preview(c: &mut Canvas, stage: Rect, v: &View) {
    let pad = 16.0;
    let win = Rect::new(stage.x + pad, stage.y + pad, stage.w - pad * 2.0, stage.h - pad * 2.0);
    let op = (f32::from(v.exp_opacity.min(100)) / 100.0).clamp(0.0, 1.0);
    let blur = (f32::from(v.exp_blur.min(40)) / 40.0).clamp(0.0, 1.0);
    let rad = f32::from(v.exp_radius.clamp(0, 18)).min(16.0);
    let am = if v.exp_enabled { 1.0 } else { 0.35 };
    let bg_a = 0.08 + blur * 0.24 + op * 0.42;
    c.fill_rgba(win, 0x161616, bg_a * am, rad);
    if blur > 0.02 {
        c.fill_vertical(win, rad, (WHITE, 0.08 * blur * am), (WHITE, 0.01 * blur * am));
    }
    c.border_rgba(win, WHITE, 0.24 * am, 1.0, rad);
    c.catchlight_bar(win, 0.14 * am, 0.32 * am);

    let tab_h = if v.exp_compact_tabs { 20.0 } else { 25.0 };
    let tab = Rect::new(win.x + 12.0, win.y + 8.0, 96.0, tab_h);
    c.fill_rgba(tab, WHITE, 0.12 * am, 7.0);
    c.label_rgba("This PC", tab, 8.6, WHITE, 0.90 * am, false, true);
    let addr = Rect::new(win.x + 12.0, tab.bottom() + 6.0, win.w - 24.0, 22.0);
    c.fill_rgba(addr, WHITE, 0.08 * am, rad.min(10.0));
    c.border_rgba(addr, WHITE, 0.18 * am, 1.0, rad.min(10.0));
    c.label_rgba("  This PC  ›  Devices & Drives", addr, 8.4, WHITE, 0.78 * am, false, false);

    let body_y = addr.bottom() + 10.0;
    let nav_w = (win.w * 0.26).clamp(70.0, 96.0);
    for (i, item) in ["Home", "Desktop", "This PC", "D: Data"].into_iter().enumerate() {
        let nr = Rect::new(win.x + 10.0, body_y + i as f32 * 20.0, nav_w, 17.0);
        if i == 2 {
            c.fill_rgba(nr, WHITE, 0.14 * am, 5.0);
        }
        c.label_rgba(item, Rect::new(nr.x + 8.0, nr.y, nr.w - 8.0, nr.h), 8.2, WHITE, (if i == 2 { 0.96 } else { 0.62 }) * am, i == 2, false);
    }

    let gx = win.x + nav_w + 20.0;
    let gw = (win.right() - 12.0 - gx).max(110.0);
    let is_pill = v.exp_icon_style != "native";
    for (i, (label, frac, cap)) in [("Local Disk (C:)", 0.68f32, "184 GB free"), ("Data Vault (D:)", 0.36f32, "612 GB free")].into_iter().enumerate() {
        let card = Rect::new(gx, body_y + i as f32 * 48.0, gw, 40.0);
        if is_pill {
            c.fill_rgba(card, WHITE, 0.08 * am, 12.0);
            c.border_rgba(card, WHITE, 0.18 * am, 1.0, 12.0);
        }
        let badge = Rect::new(card.x + 8.0, card.y + 8.0, 24.0, 24.0);
        if is_pill {
            c.fill_rgba(badge, WHITE, 0.14 * am, 12.0);
            c.border_rgba(badge, WHITE, 0.30 * am, 1.0, 12.0);
        }
        c.label_rgba(if i == 0 { "C:" } else { "D:" }, badge, 8.2, WHITE, 0.92 * am, true, true);
        let tx = badge.right() + 8.0;
        let tw = (card.right() - 10.0 - tx).max(40.0);
        c.label_rgba(label, Rect::new(tx, card.y + 5.0, tw, 13.0), 8.4, WHITE, 0.90 * am, false, false);
        let by = card.y + 20.0;
        match v.exp_drive_shape.as_str() {
            "segmented" => {
                let segs = 10;
                let sw = (tw - (segs - 1) as f32 * 2.5) / segs as f32;
                let filled = (segs as f32 * frac).round() as i32;
                for s in 0..segs {
                    let sr = Rect::new(tx + s as f32 * (sw + 2.5), by, sw, 6.0);
                    c.fill_rgba(sr, WHITE, (if s < filled { 0.88 } else { 0.16 }) * am, 1.5);
                }
            }
            "minimal" => {
                c.fill_rgba(Rect::new(tx, by + 2.0, tw, 2.5), WHITE, 0.18 * am, 1.2);
                c.fill_rgba(Rect::new(tx, by + 2.0, tw * frac, 2.5), WHITE, 0.90 * am, 1.2);
            }
            "angled" => {
                c.fill_rgba(Rect::new(tx, by, tw, 6.0), WHITE, 0.16 * am, 1.0);
                c.fill_rgba(Rect::new(tx, by, tw * frac, 6.0), WHITE, 0.88 * am, 1.0);
                c.line_rgba(tx + tw * frac - 2.0, by + 6.0, tx + tw * frac + 2.0, by, WHITE, 0.96 * am, 1.5);
            }
            "native" => {
                c.fill_rgba(Rect::new(tx, by, tw, 6.0), WHITE, 0.20 * am, 0.0);
                c.fill_rgba(Rect::new(tx, by, tw * frac, 6.0), WHITE, 0.78 * am, 0.0);
            }
            _ => {
                c.fill_rgba(Rect::new(tx, by, tw, 7.0), WHITE, 0.16 * am, 3.5);
                c.fill_rgba(Rect::new(tx, by, tw * frac, 7.0), WHITE, 0.90 * am, 3.5);
            }
        }
        c.label_rgba(cap, Rect::new(tx, card.y + 27.0, tw, 11.0), 7.2, WHITE, 0.56 * am, false, false);
    }
    let badge_txt = if v.exp_blur == 0 {
        format!("Crystal · Clear · Tint {}%", v.exp_opacity)
    } else {
        format!("Crystal · Blur {}px · Tint {}%", v.exp_blur, v.exp_opacity)
    };
    draw_stage_spec_badge(c, stage, &badge_txt);
}

pub fn content(c: &mut Canvas, s: &Scene, v: &View, right: bool) {
    let w = if right { s.right.w } else { s.center.w };
    let card_w = w - 2.0;
    let panel_h = (if right { s.right.h } else { s.center.h }) - 4.0;

    if right && v.page == PAGE_WALLPAPER {
        // Frameless right inspector flowing directly over the obsidian aurora canvas
        let pad = 16.0;
        let iw = card_w - 2.0 * pad;
        whisper_divider(c, pad, 48.0, pad + iw);

        if v.inspector_tab == INSPECTOR_TAB_ADJUST {
            c.label("Picture", Rect::new(pad, 62.0, iw, 20.0), 12.5, TEXT, true, false);
            let names = ["Brightness", "Contrast", "Saturation", "Hue", "Sharpness"];
            for (index, name) in names.iter().enumerate() {
                c.label(name, Rect::new(pad, 97.0 + index as f32 * 34.0, 76.0, 20.0), 11.0, TEXT2, false, false);
            }
            whisper_divider(c, pad, 312.0, pad + iw);
            c.label("Audio", Rect::new(pad, 322.0, iw, 20.0), 12.5, TEXT, true, false);
            eyebrow(c, "VOLUME", Rect::new(pad, 386.0, iw - 60.0, 12.0));
        } else {
            c.label("Display", Rect::new(pad, 56.0, iw, 18.0), 12.5, TEXT, true, false);
            eyebrow(c, "TARGET", Rect::new(pad, 72.0, iw, 12.0));
            eyebrow(c, "MONITOR MODE", Rect::new(pad, 115.0, iw, 12.0));
            eyebrow(c, "FRAMING", Rect::new(pad, 159.0, iw, 12.0));
            eyebrow(c, "ROTATION", Rect::new(pad, 213.0, iw, 12.0));
            whisper_divider(c, pad, 259.0, pad + iw);
            c.label("Motion", Rect::new(pad, 264.0, iw, 18.0), 12.5, TEXT, true, false);
            eyebrow(c, "SPEED", Rect::new(pad, 286.0, iw - 116.0, 12.0));
            c.label_rgba("0.1×", Rect::new(pad + 4.0, 330.0, 40.0, 13.0), 9.5, WHITE, 0.42, false, false);
            c.label_rgba("1×", Rect::new(pad + iw / 2.0 - 16.0, 330.0, 32.0, 13.0), 9.5, WHITE, 0.42, false, true);
            c.label_rgba("4×", Rect::new(pad + iw - 34.0, 330.0, 28.0, 13.0), 9.5, WHITE, 0.42, false, true);
            eyebrow(c, "FRAME RATE CAP", Rect::new(pad, 344.0, iw, 12.0));
            eyebrow(c, "CROSSFADE", Rect::new(pad, 390.0, iw, 12.0));
            whisper_divider(c, pad, 440.0, pad + iw);
            eyebrow(c, "DISCOVER WALLPAPERS", Rect::new(pad, 450.0, iw, 12.0));
        }
    } else if !right && v.page == PAGE_WALLPAPER {
        // Pure cinema hero stage — zero outer card frame!
        let image = s.preview;
        c.with_dark_scope(|c| {
            c.fill_rgba(Rect::new(image.x, image.y + 6.0, image.w, image.h), PURE_BLACK, 0.55, 16.0);
            c.fill_rgba(image, PURE_BLACK, 0.72, 16.0);
            c.clip(image);
            if let Some(preview) = &v.preview {
                c.image_fit(preview, image, &v.fit);
            } else if litewall_core::web_wallpaper::is_web_source_path(&v.filename)
                || v.filename.starts_with("YouTube ·")
                || v.filename.to_ascii_lowercase().ends_with(".html")
                || v.filename.to_ascii_lowercase().ends_with(".htm")
            {
                c.fill_radial_light(
                    image,
                    image.x + image.w * 0.5,
                    image.y + image.h * 0.44,
                    image.w * 0.45,
                    image.h * 0.42,
                    (WHITE, 0.12),
                    (WHITE, 0.03),
                    (WHITE, 0.0),
                );
                let emblem_x = image.x + image.w * 0.5;
                let emblem_y = image.y + image.h * 0.40;
                c.circle_rgba(emblem_x, emblem_y, 28.0, WHITE, 0.28, 1.2);
                c.label("▶", Rect::new(emblem_x - 20.0, emblem_y - 20.0, 42.0, 40.0), 18.0, WHITE, true, true);
                c.label(&v.filename, Rect::new(image.x + 28.0, image.y + image.h * 0.56, image.w - 56.0, 24.0), 15.0, WHITE, true, true);
                c.label_rgba(
                    "LIVE WEB WALLPAPER  ·  EDGE WEBVIEW2",
                    Rect::new(image.x + 20.0, image.y + image.h * 0.56 + 24.0, image.w - 40.0, 18.0),
                    9.5,
                    WHITE,
                    0.52,
                    true,
                    true,
                );
            } else {
                let no_selection = (v.filename == "No file selected"
                    || v.filename == "No wallpaper selected"
                    || v.filename.is_empty())
                    && v.error.is_empty();
                film_icon(c, image.x + image.w / 2.0, image.y + image.h * 0.42, 46.0, FAINT);
                let loading = !no_selection && v.busy && v.error.is_empty();
                c.label(
                    if no_selection {
                        "No wallpaper selected"
                    } else if loading {
                        "Loading preview…"
                    } else {
                        "Wallpaper unavailable"
                    },
                    Rect::new(image.x + 20.0, image.y + image.h * 0.56, image.w - 40.0, 24.0),
                    15.5,
                    TEXT,
                    false,
                    true,
                );
                let detail = if no_selection {
                    "Drop a video, GIF, or image here — or click Add wallpaper."
                } else if loading {
                    "Refreshing wallpaper preview and inspecting specs…"
                } else if v.error.is_empty() {
                    "The file is missing, moved, or unsupported."
                } else {
                    &v.error
                };
                c.label_rgba(
                    detail,
                    Rect::new(image.x + 20.0, image.y + image.h * 0.56 + 24.0, image.w - 40.0, 28.0),
                    11.0,
                    WHITE,
                    0.48,
                    false,
                    true,
                );
            }
            c.unclip();
            c.border_rgba(image, WHITE, 0.10, 1.0, 16.0);
            c.catchlight_bar(image, 0.16, 0.34);
        });

        // Frameless metadata strip below hero stage (+ live contextual performance tip)
        let ix = s.information.x + 8.0;
        let iw = s.information.w - 16.0;
        c.label(&v.filename, Rect::new(ix, s.information.y + 8.0, iw, 19.0), 13.5, WHITE, true, false);
        let spec_line = if v.has_meta {
            format!(
                "{}   ·   {}   ·   {}   ·   {}   ·   {}   ·   {}",
                v.resolution, v.rate, v.duration, v.size, v.codec, v.compatibility
            )
        } else if !v.error.is_empty() {
            v.error.clone()
        } else {
            "Pick any scene from your library to inspect specs and tune playback.".into()
        };
        c.label_rgba(&spec_line, Rect::new(ix, s.information.y + 28.0, iw, 17.0), 10.2, WHITE, 0.54, false, false);

        let pulse = 0.5 + 0.5 * (v.snow_time * 2.4).sin();
        let dot_x = ix + 5.0;
        let dot_y = s.information.y + 57.5;
        let cinema_override = v.auto_optimize_wallpapers && v.adaptive_mode == "quality";
        let tip_alpha = if v.auto_optimize_wallpapers && !cinema_override {
            0.54 + 0.14 * pulse
        } else {
            0.46 + 0.12 * pulse
        };
        c.circle_rgba(dot_x, dot_y, 3.8 + 1.4 * pulse, WHITE, 0.18 + 0.14 * pulse, 1.0);
        c.dot_rgba(dot_x, dot_y, 2.1, WHITE, tip_alpha + 0.25);
        let tip_text = if cinema_override {
            "Cinema plays native · Pick Efficient or 1080p 30 FPS for lower GPU"
        } else if v.auto_optimize_wallpapers && v.is_high_load_source {
            "Auto-Opt ON · Tunes this clip to 1080p 30 FPS for lower GPU & RAM"
        } else if v.auto_optimize_wallpapers {
            "Auto-Opt ON · Tunes heavy videos to 1080p 30 FPS (lower GPU & RAM)"
        } else {
            "Original mode · Tip: use 1080p 30 FPS or Auto-Opt for lower GPU/RAM"
        };
        c.label_rgba(
            tip_text,
            Rect::new(ix + 14.0, s.information.y + 49.0, (iw - 14.0).max(80.0), 17.0),
            9.3,
            WHITE,
            tip_alpha,
            v.is_high_load_source && !v.auto_optimize_wallpapers,
            false,
        );
    } else if right && v.page == PAGE_DESKTOP {
        // Completely frameless right customization flow directly on the obsidian canvas!
        let pad = 22.0;
        let riw = card_w - 2.0 * pad;
        let rhalf = (riw - 14.0) / 2.0;

        match v.inspector_tab {
            DESKTOP_TAB_CURSORS => {
                eyebrow(c, "CURSOR PACKS & CUSTOM", Rect::new(pad, 14.0, riw, 12.0));
                whisper_divider(c, pad, 176.0, pad + riw);
                eyebrow(c, "CLICK RIPPLE & MOTION TRAIL", Rect::new(pad, 234.0, riw, 12.0));
            }
            DESKTOP_TAB_LOCK_SCREEN => {
                eyebrow(c, "LIVE LOCK OVERLAY (SCREENSAVER & STANDBY)", Rect::new(pad, 5.0, riw, 12.0));
                whisper_divider(c, pad, 113.0, pad + riw);
                eyebrow(c, "WINDOWS WIN+L LIVE ENGINE (ADMIN)", Rect::new(pad, 119.0, riw, 12.0));
                whisper_divider(c, pad, 226.0, pad + riw);
                eyebrow(c, "CLOCK & WIDGETS", Rect::new(pad, 233.0, riw, 12.0));
                eyebrow(c, "CLOCK STYLE", Rect::new(pad, 340.0, rhalf, 12.0));
                eyebrow(c, "BACKDROP FINISH", Rect::new(pad + rhalf + 14.0, 340.0, rhalf, 12.0));
            }
            DESKTOP_TAB_TOP_BAR => {
                eyebrow(c, "MODE", Rect::new(pad, 33.0, riw, 11.0));
                eyebrow(c, "SURFACE", Rect::new(pad, 95.0, riw, 11.0));
                eyebrow(c, "MASCOT", Rect::new(pad, 133.0, rhalf, 11.0));
                eyebrow(c, "SCALE", Rect::new(pad + rhalf + 14.0, 133.0, rhalf, 11.0));
                eyebrow(c, "AMBIENT GLOW", Rect::new(pad, 171.0, riw, 11.0));
                whisper_divider(c, pad, 243.0, pad + riw);
                eyebrow(c, "MODULES & DISPLAY", Rect::new(pad, 247.0, riw, 11.0));
            }
            DESKTOP_TAB_TOP_BAR_BEHAVIOR => {
                eyebrow(c, "OPEN TRIGGER", Rect::new(pad, 33.0, riw, 11.0));
                eyebrow(c, "GLOBAL HOTKEY", Rect::new(pad, 109.0, riw, 11.0));
                whisper_divider(c, pad, 152.0, pad + riw);
                eyebrow(c, "DEFAULT POSITION", Rect::new(pad, 157.0, riw, 11.0));
                whisper_divider(c, pad, 262.0, pad + riw);
                eyebrow(c, "NOTIFICATION DISPLAY", Rect::new(pad, 266.0, riw, 11.0));
                eyebrow(c, "HIDE ON APPS (COMMA-SEPARATED)", Rect::new(pad, 325.0, riw, 11.0));
                eyebrow(c, "MOVE ON APPS (COMMA-SEPARATED)", Rect::new(pad, 362.0, riw, 11.0));
                eyebrow(c, "MOVE TARGET POSITION", Rect::new(pad, 399.0, riw, 11.0));
            }
            DESKTOP_TAB_START_MENU => {
                eyebrow(c, "START MENU FINISH (WINDOWS 11)", Rect::new(pad, 14.0, riw, 12.0));
                whisper_divider(c, pad, 203.0, pad + riw);
                eyebrow(c, "SIZE & MINIMAL LAYOUT", Rect::new(pad, 207.0, riw, 11.0));
                whisper_divider(c, pad, 334.0, pad + riw);
            }
            DESKTOP_TAB_SHELL_PANELS => {
                eyebrow(c, "LIQUID GLASS · BLUR & TINT", Rect::new(pad, 10.0, riw, 11.0));
                eyebrow(c, "QUICK SETTINGS TILE SHAPE", Rect::new(pad, 124.0, riw, 11.0));
                whisper_divider(c, pad, 170.0, pad + riw);
                eyebrow(c, "SURFACES & VISIBILITY", Rect::new(pad, 174.0, riw, 11.0));
            }
            DESKTOP_TAB_EXPLORER => {
                eyebrow(c, "CRYSTAL BACKDROP & BLUR", Rect::new(pad, 10.0, riw, 11.0));
                eyebrow(c, "DRIVE STORAGE BAR SHAPE", Rect::new(pad, 118.0, riw, 11.0));
                eyebrow(c, "ICON & CARD FRAMING", Rect::new(pad, 168.0, riw, 11.0));
                whisper_divider(c, pad, 224.0, pad + riw);
                eyebrow(c, "EXPLORER CHROME", Rect::new(pad, 230.0, riw, 11.0));
                whisper_divider(c, pad, 304.0, pad + riw);
                eyebrow(c, "PER-APP GLASS RULES", Rect::new(pad, 309.0, riw, 11.0));
            }
            DESKTOP_TAB_STATS => {
                eyebrow(c, "LIVE HARDWARE METRICS & UNITS", Rect::new(pad, 12.0, riw, 12.0));
                c.label_rgba(
                    "SSD drive (Free Space)",
                    Rect::new(pad + 6.0, 180.0, (riw * 0.50).round() - 6.0, 26.0),
                    11.0,
                    TEXT2,
                    0.82,
                    false,
                    false,
                );
                whisper_divider(c, pad, 216.0, pad + riw);
                eyebrow(c, "STYLE", Rect::new(pad, 224.0, riw, 12.0));
                eyebrow(c, "THEME", Rect::new(pad, 270.0, riw, 12.0));
                eyebrow(c, "REFRESH RATE", Rect::new(pad, 316.0, riw, 12.0));
            }
            DESKTOP_TAB_WHEEL => {
                eyebrow(c, "LAUNCH TRIGGER", Rect::new(pad, 10.0, riw, 12.0));
                eyebrow(c, "ANIMATION", Rect::new(pad, 122.0, rhalf, 12.0));
                eyebrow(c, "SHORTCUT (KEY / MOUSE)", Rect::new(pad + rhalf + 14.0, 122.0, rhalf, 12.0));
                whisper_divider(c, pad, 222.0, pad + riw);
                eyebrow(c, "LAUNCHER SHORTCUTS", Rect::new(pad, 226.0, riw, 12.0));
            }
            DESKTOP_TAB_TASKBAR_TWEAKS => {
                eyebrow(c, "APP BUTTON GROUPING", Rect::new(pad, 34.0, riw, 11.0));
                whisper_divider(c, pad, 108.0, pad + riw);
                eyebrow(c, "DOCK MOTION & PROPORTIONS", Rect::new(pad, 114.0, riw, 11.0));
                whisper_divider(c, pad, 232.0, pad + riw);
                eyebrow(c, "SYSTEM TRAY VISIBILITY", Rect::new(pad, 238.0, riw, 11.0));
                whisper_divider(c, pad, 372.0, pad + riw);
                eyebrow(c, "TRAY SPACING & OVERFLOW POPUP", Rect::new(pad, 378.0, riw, 11.0));
                c.with_dark_scope(|c| draw_taskbar_tweaks_diagrams(c, pad, riw, rhalf, v));
            }
            _ => {
                eyebrow(c, "TASKBAR GLASS STYLE", Rect::new(pad, 34.0, riw, 11.0));
                whisper_divider(c, pad, 216.0, pad + riw);
                eyebrow(c, "BEHAVIOR", Rect::new(pad, 218.0, riw, 11.0));
                whisper_divider(c, pad, 330.0, pad + riw);
            }
        }
    } else if !right && v.page == PAGE_DESKTOP {
        c.with_dark_scope(|c| desktop_live_preview(c, s.desktop_preview, v));
        if v.inspector_tab == DESKTOP_TAB_LOCK_SCREEN {
            eyebrow(c, "LOCK SCREEN WALLPAPER", Rect::new(16.0, s.desktop_preview.bottom() + 14.0, card_w - 32.0, 12.0));
            let gy = s.desktop_preview.bottom() + 126.0;
            if gy + 32.0 <= panel_h {
                whisper_divider(c, 16.0, gy - 6.0, card_w - 16.0);
                c.label_rgba(
                    "Enable True Win+L Live Video (Admin) for real animated video on Win+L, boot lock screen, and Instant Boot Launch. Protected by a 2-session crash guard.",
                    Rect::new(16.0, gy + 2.0, card_w - 32.0, 42.0),
                    10.2,
                    WHITE,
                    0.48,
                    false,
                    false,
                );
            }
        } else {
            let guide = match v.inspector_tab {
                DESKTOP_TAB_START_MENU => {
                    "Applies translucent frosted glass directly to the Windows 11 Start Menu. Safe on Windows 10 (automatically skipped)."
                }
                DESKTOP_TAB_SHELL_PANELS => {
                    "Styles Notification Center, Calendar, Toasts, and Quick Settings (Wi-Fi / Bluetooth / Brightness / Volume) with Liquid Glass."
                }
                DESKTOP_TAB_EXPLORER => {
                    "Crystal glass File Explorer with adjustable live blur, tint, Pill framing, custom drive bars, and floating scrollbars — fully restorable anytime."
                }
                DESKTOP_TAB_TOP_BAR | DESKTOP_TAB_TOP_BAR_BEHAVIOR => {
                    "A sleek macOS-style Living Notch or Dynamic Island. Use Trigger & Placement to tune hover delay, hotkey, hide/move apps, or Alt+drag."
                }
                DESKTOP_TAB_CURSORS => {
                    "8 animated user cursor packs loaded natively with .ani loops intact. Click Restore anytime for default Windows pointers."
                }
                DESKTOP_TAB_STATS => {
                    "Adaptive taskbar readout for CPU, RAM, GPU, Network & SSD that avoids colliding with icons and tray."
                }
                DESKTOP_TAB_WHEEL => {
                    "Pop open a radial orbit menu anywhere on screen with real app icons, folders, and wallpaper presets."
                }
                DESKTOP_TAB_TASKBAR_TWEAKS => {
                    "Fine-tune button grouping, hover dock magnification, bar height, icon scale, tray visibility, spacing, and overflow grid — every diagram updates live."
                }
                _ => {
                    "Sculpts your Windows taskbar into clear, unified, tiles, smooth, shelf, or notch glass — click any style on the right to preview live."
                }
            };
            let gy = s.desktop_preview.bottom() + 76.0;
            if gy + 28.0 <= panel_h {
                whisper_divider(c, 16.0, gy - 6.0, card_w - 16.0);
                c.label_rgba(guide, Rect::new(16.0, gy + 2.0, card_w - 32.0, 40.0), 10.5, WHITE, 0.48, false, false);
            }
        }
    } else if !right && v.page == PAGE_WIDGETS {
        // Giant Live Desktop Preview compositing the selected widget ON TOP of the active wallpaper!
        let stage = s.widget_preview_stage;
        c.with_dark_scope(|c| {
            draw_stage_backdrop(c, stage, v.preview.as_ref(), 0.22);
            let bar_h = 26.0;
            let bar_y = stage.bottom() - bar_h - 6.0;
            if let Some(still) = &v.widget_preview {
                let sc = (f32::from(v.widget_scale_pct.clamp(60, 180)) / 100.0).clamp(0.6, 1.8);
                let avail_h = (bar_y - stage.y - 46.0).max(60.0);
                let target_w = (stage.w * 0.56 * sc).min(stage.w - 40.0);
                let target_h = (avail_h * (0.68 + (sc - 1.0) * 0.35)).clamp(48.0, avail_h);
                let slot = Rect::new(
                    stage.x + (stage.w - target_w) * 0.5,
                    stage.y + 28.0 + (avail_h - target_h) * 0.5,
                    target_w,
                    target_h,
                );
                c.image_fit(still, slot, "fit");
            } else {
                c.label_rgba("Pick any widget below to preview live on your desktop", stage, 12.0, WHITE, 0.52, false, true);
            }
            mini_taskbar_strip(c, Rect::new(stage.x + 12.0, bar_y, stage.w - 24.0, bar_h), 0.68, 9.0);

            // Subtle floating top-left spec badge
            let badge_txt = if v.widget_preview_name.is_empty() {
                "LIVE DESKTOP STAGE".to_string()
            } else {
                format!(
                    "{}  ·  {}%  ·  {}{}",
                    v.widget_preview_name,
                    v.widget_scale_pct,
                    v.widget_active_surface,
                    if v.widget_enabled { " · LIVE" } else { "" }
                )
            };
            let bw = (badge_txt.len() as f32 * 5.2 + 22.0).clamp(130.0, (stage.w - 24.0).max(130.0));
            let badge = Rect::new(stage.x + 12.0, stage.y + 10.0, bw, 20.0);
            c.fill_rgba(badge, PURE_BLACK, 0.56, 10.0);
            c.label_rgba(&badge_txt, Rect::new(badge.x + 8.0, badge.y, badge.w - 16.0, badge.h), 8.2, WHITE, 0.84, true, false);
            c.unclip();
            c.border_rgba(stage, WHITE, 0.12, 1.0, 16.0);
            c.catchlight_bar(stage, 0.14, 0.34);
        });
    } else if right && v.page == PAGE_WIDGETS {
        let rpad = 16.0;
        let riw = card_w - 2.0 * rpad;
        let rthird = (riw - 12.0) / 3.0;
        eyebrow(c, "ACTIVE ON DESKTOP", Rect::new(rpad, 2.0, riw, 12.0));
        whisper_divider(c, rpad, 148.0, rpad + riw);
        eyebrow(c, "SURFACE", Rect::new(rpad, 210.0, riw, 12.0));
        eyebrow(c, "ACCENT", Rect::new(rpad, 254.0, riw, 12.0));
        eyebrow(c, "TEXT INK", Rect::new(rpad, 300.0, rthird, 12.0));
        eyebrow(c, "SNAP", Rect::new(rpad + rthird + 6.0, 300.0, rthird, 12.0));
        eyebrow(c, "VISIBILITY", Rect::new(rpad + (rthird + 6.0) * 2.0, 300.0, rthird, 12.0));
    } else if v.page == PAGE_PREFERENCES {
        let pad = if right { 18.0 } else { 8.0 };
        let iw = card_w - 2.0 * pad;
        match v.prefs_tab {
            PREFS_TAB_AUTOMATION => {
                if !right {
                    c.label("Per-App Pause Rules", Rect::new(pad, 2.0, iw, 20.0), 13.5, WHITE, true, false);
                    c.label_rgba("Pause live playback whenever any listed app is focused.", Rect::new(pad, 22.0, iw, 16.0), 10.5, WHITE, 0.46, false, false);
                    if !v.automation_summary.is_empty() {
                        whisper_divider(c, pad, 128.0, pad + iw);
                        c.label_rgba(&v.automation_summary, Rect::new(pad, 138.0, iw, 82.0), 10.5, WHITE, 0.56, false, false);
                    }
                } else {
                    c.label("Day & Night Auto-Switch", Rect::new(pad, 2.0, iw, 20.0), 13.5, WHITE, true, false);
                    eyebrow(c, "SCHEDULE MODE", Rect::new(pad, 28.0, iw, 12.0));
                    let hr_w = (iw - 12.0) / 2.0;
                    eyebrow(c, "DAY START", Rect::new(pad, 78.0, hr_w, 12.0));
                    eyebrow(c, "NIGHT START", Rect::new(pad + hr_w + 12.0, 78.0, hr_w, 12.0));
                    eyebrow(c, "DAY / LIGHT SCENE", Rect::new(pad, 132.0, iw, 12.0));
                    eyebrow(c, "NIGHT / DARK SCENE", Rect::new(pad, 176.0, iw, 12.0));
                }
            }
            PREFS_TAB_ABOUT => {
                if !right {
                    c.label("Download Live Wallpapers", Rect::new(pad, 2.0, iw, 20.0), 13.5, WHITE, true, false);
                    c.label_rgba("Curated sources for crisp high-FPS monochrome & cinematic scenes.", Rect::new(pad, 22.0, iw, 16.0), 10.5, WHITE, 0.46, false, false);
                } else {
                    c.label("Creator & Community", Rect::new(pad, 2.0, iw, 20.0), 13.5, WHITE, true, false);
                    c.label_rgba("Built by Hasib (@HM-dev3) · Free & open source", Rect::new(pad, 22.0, iw, 16.0), 10.5, WHITE, 0.46, false, false);
                }
            }
            _ => {
                if !right {
                    c.label("Smart Performance", Rect::new(pad, 2.0, iw, 20.0), 13.5, WHITE, true, false);
                    eyebrow(c, "ONE-CLICK PROFILES", Rect::new(pad, 21.0, iw, 12.0));
                    whisper_divider(c, pad, 188.0, pad + iw);
                    let lbl_col = (iw * 0.44).round();
                    let rules = ["Active Preset", "Fullscreen App", "Focused App", "Covered Desktop", "Battery Saver"];
                    for (idx, name) in rules.iter().enumerate() {
                        let y = 204.0 + idx as f32 * 36.0;
                        c.label(name, Rect::new(pad, y, lbl_col - 10.0, 28.0), 11.5, TEXT2, false, false);
                    }
                    c.label("Studio theme", Rect::new(pad, 396.0, lbl_col - 10.0, 28.0), 11.5, TEXT2, false, false);
                } else {
                    c.label("Offline GPU Optimizer", Rect::new(pad, 2.0, iw, 20.0), 13.5, WHITE, true, false);
                    c.label_rgba("Creates a featherweight local copy; original stays untouched.", Rect::new(pad, 22.0, iw, 16.0), 10.5, WHITE, 0.46, false, false);
                }
            }
        }
    } else if right && v.page == PAGE_PLAYLISTS {
        let pad = 20.0;
        let iw = card_w - 2.0 * pad;
        c.label("Playback & Rotation", Rect::new(pad, 13.0, iw, 20.0), 13.0, WHITE, true, false);
        if v.playlist_open {
            eyebrow(c, "ACTIVE PLAYLIST", Rect::new(pad, 48.0, iw, 12.0));
            c.label(
                if v.playlist_title.is_empty() { "Untitled" } else { &v.playlist_title },
                Rect::new(pad, 64.0, iw, 22.0),
                15.0,
                WHITE,
                true,
                false,
            );
            let cadence = if v.playlist_seconds == 0 {
                "Manual advance".to_string()
            } else {
                format!("Every {} s", v.playlist_seconds)
            };
            c.label_rgba(
                &format!("{} wallpaper{}  ·  {}", v.playlist_items, if v.playlist_items == 1 { "" } else { "s" }, cadence),
                Rect::new(pad, 90.0, iw, 18.0),
                11.0,
                WHITE,
                0.60,
                false,
                false,
            );
            c.label_rgba("Only the active scene stays loaded in RAM.", Rect::new(pad, 112.0, iw, 18.0), 10.0, WHITE, 0.42, false, false);
        } else {
            c.label("No playlist selected", Rect::new(pad, 56.0, iw, 22.0), 13.0, TEXT2, true, false);
            c.label_rgba("Create or choose a playlist on the left to configure rotation.", Rect::new(pad, 80.0, iw, 36.0), 10.5, WHITE, 0.45, false, false);
        }
        whisper_divider(c, pad, 138.0, pad + iw);
        eyebrow(c, "ROTATION SECONDS (0 = MANUAL, MIN 10)", Rect::new(pad, 152.0, iw, 12.0));
        whisper_divider(c, pad, panel_h - 112.0, pad + iw);
    } else {
        let pad = 20.0;
        let iw = card_w - 2.0 * pad;
        c.label("Playlist Queue", Rect::new(pad, 13.0, iw, 20.0), 13.0, WHITE, true, false);
        eyebrow(c, "PLAYLIST", Rect::new(pad, 46.0, iw * 0.54 - 4.0, 12.0));
        eyebrow(c, "NAME", Rect::new(pad + iw * 0.54 + 4.0, 46.0, iw * 0.46 - 4.0, 12.0));
        let list_rect = s.playlist_list_rect;
        if v.playlist_items == 0 {
            let mid = list_rect.y + list_rect.h * 0.5;
            film_icon(c, list_rect.x + list_rect.w / 2.0, mid - 20.0, 28.0, FAINT);
            c.label(
                if v.playlist_open {
                    "This playlist is empty"
                } else if v.playlist_count > 0 {
                    "Choose a playlist above"
                } else {
                    "No playlists yet"
                },
                Rect::new(pad + 12.0, mid + 2.0, iw - 24.0, 20.0),
                12.0,
                TEXT2,
                false,
                true,
            );
            c.label_rgba(
                if v.playlist_open {
                    "Select a library wallpaper and click Add."
                } else {
                    "Enter a name above and click Create."
                },
                Rect::new(pad + 12.0, mid + 22.0, iw - 24.0, 18.0),
                10.0,
                WHITE,
                0.42,
                false,
                true,
            );
        }
    }
}

fn social_icon(c: &mut Canvas, platform: SocialPlatform, tile: Rect, color: u32) {
    c.fill_rgba(tile, WHITE, 0.06, 7.0);
    let pad = 4.5;
    let inner = Rect::new(tile.x + pad, tile.y + pad, tile.w - pad * 2.0, tile.h - pad * 2.0);
    let path = match platform {
        SocialPlatform::Github => SVG_GITHUB,
        SocialPlatform::X => SVG_X,
        SocialPlatform::Instagram => SVG_INSTAGRAM,
        SocialPlatform::Tiktok => SVG_TIKTOK,
        SocialPlatform::Facebook => SVG_FACEBOOK,
    };
    c.fill_svg_path(inner, path, 24.0, color, 0.96);
}

pub fn social_row(c: &mut Canvas, r: Rect, v: &Component, link: &SocialLink) {
    let hover = v.hover || v.pressed;
    c.fill_rgba(r, WHITE, if hover { 0.085 } else { 0.030 }, 10.0);
    if v.focus {
        c.border_rgba(r, WHITE, 0.80, 1.2, 10.0);
    }
    social_icon(c, link.platform, Rect::new(r.x + 10.0, r.y + (r.h - 24.0) / 2.0, 24.0, 24.0), if hover { WHITE } else { TEXT2 });
    let y_top = r.y + ((r.h - 32.0) * 0.5).max(3.0);
    c.label(link.name, Rect::new(r.x + 44.0, y_top, r.w - 64.0, 17.0), 11.5, if v.enabled { TEXT } else { MUTED }, true, false);
    c.label_rgba(link.subtitle, Rect::new(r.x + 44.0, y_top + 16.0, r.w - 64.0, 15.0), 9.5, WHITE, 0.44, false, false);
    c.label_rgba("↗", Rect::new(r.x + r.w - 24.0, r.y + (r.h - 18.0) / 2.0, 14.0, 18.0), 10.5, WHITE, if hover { 0.92 } else { 0.36 }, false, true);
}

pub fn source_row(c: &mut Canvas, r: Rect, v: &Component, source: &WallpaperSource) {
    let hover = v.hover || v.pressed;
    c.fill_rgba(r, WHITE, if hover { 0.085 } else { 0.032 }, 10.0);
    if v.focus {
        c.border_rgba(r, WHITE, 0.80, 1.2, 10.0);
    }
    if r.h <= 32.0 {
        c.label(&format!("{} ↗", source.name), Rect::new(r.x + 8.0, r.y, r.w - 16.0, r.h), 10.5, if hover { WHITE } else { TEXT }, true, true);
    } else {
        let tile = Rect::new(r.x + 12.0, r.y + (r.h - 28.0) / 2.0, 28.0, 28.0);
        c.fill_rgba(tile, WHITE, 0.06, 8.0);
        let mark = if source.name.contains("Waves") {
            SVG_WAVES
        } else {
            SVG_MOTION_FRAME
        };
        let inner = Rect::new(tile.x + 5.5, tile.y + 5.5, tile.w - 11.0, tile.h - 11.0);
        c.fill_svg_path(inner, mark, 24.0, if hover { WHITE } else { TEXT2 }, 0.94);
        let y_top = r.y + ((r.h - 34.0) * 0.5).max(4.0);
        c.label(source.name, Rect::new(r.x + 50.0, y_top, r.w - 72.0, 18.0), 12.0, if v.enabled { TEXT } else { MUTED }, true, false);
        c.label_rgba(source.subtitle, Rect::new(r.x + 50.0, y_top + 17.0, r.w - 72.0, 16.0), 9.8, WHITE, 0.46, false, false);
        c.label_rgba("↗", Rect::new(r.x + r.w - 28.0, r.y + (r.h - 20.0) / 2.0, 18.0, 20.0), 11.5, WHITE, if hover { 0.92 } else { 0.40 }, false, true);
    }
}

pub fn button(c: &mut Canvas, r: Rect, v: &Component) {
    let nav = (180..=184).contains(&v.id);
    let top_underline_tab = (460..=461).contains(&v.id)
        || v.id == BTN_DESKTOP_TAB_PANELS
        || v.id == BTN_DESKTOP_TAB_EXPLORER
        || v.id == 640
        || v.id == 700
        || v.id == 672
        || v.id == 480
        || v.id == BTN_DESKTOP_TAB_WHEEL
        || v.id == BTN_PREFS_TAB_GENERAL
        || v.id == BTN_PREFS_TAB_AUTOMATION
        || v.id == BTN_PREFS_TAB_ABOUT;
    let profile_tile = (BTN_PREF_PROF_ADAPTIVE..=BTN_PREF_PROF_CINEMA).contains(&v.id);
    let icon_ghost = matches!(v.id, 142 | 143 | 144 | 145 | 111 | 175 | 290 | 291 | 671);
    let fit_segment = (245..=247).contains(&v.id) || v.id == 254;
    let style_preview_tile = (402..=404).contains(&v.id)
        || (620..=622).contains(&v.id)
        || (BTN_TB_COMBINE_BASE..=BTN_TB_COMBINE_BASE + 2).contains(&v.id)
        || (465..=467).contains(&v.id)
        || (628..=630).contains(&v.id)
        || (704..=711).contains(&v.id);
    let segmented_pill = (196..=198).contains(&v.id)
        || (256..=259).contains(&v.id)
        || (270..=271).contains(&v.id)
        || (273..=276).contains(&v.id)
        || (432..=434).contains(&v.id)
        || (470..=472).contains(&v.id)
        || (846..=852).contains(&v.id)
        || (884..=898).contains(&v.id)
        || (600..=603).contains(&v.id)
        || (610..=614).contains(&v.id)
        || (644..=650).contains(&v.id)
        || (734..=742).contains(&v.id)
        || (780..=787).contains(&v.id)
        || (792..=797).contains(&v.id)
        || (801..=806).contains(&v.id)
        || (753..=758).contains(&v.id)
        || v.id == 633
        || (494..=496).contains(&v.id)
        || v.id == 501
        || (503..=507).contains(&v.id)
        || v.id == 691
        || v.id == 539
        || (518..=521).contains(&v.id)
        || v.id == BTN_LS_SOURCE_CURRENT
        || v.id == BTN_LS_CHOOSE_WALLPAPER
        || v.id == BTN_STUDIO_THEME_DARK
        || v.id == BTN_STUDIO_THEME_LIGHT;

    // 1. Sculpted Left Icon Rail Navigation
    if nav {
        let icon_color = if !v.enabled {
            FAINT
        } else if v.selected {
            INK_DARK
        } else if v.hover {
            WHITE
        } else {
            TEXT2
        };
        if v.selected {
            let glow = Rect::new(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0);
            c.fill_radial_light(
                glow,
                r.x + r.w * 0.5,
                r.y + r.h * 0.5,
                r.w * 0.72,
                r.h * 0.72,
                (WHITE, 0.22),
                (WHITE, 0.06),
                (WHITE, 0.0),
            );
            c.fill_vertical(r, 14.0, (WHITE, 1.0), (WHITE_HI, 1.0));
        } else if v.hover {
            c.fill_rgba(r, WHITE, 0.075, 14.0);
        }
        if v.focus {
            c.border_rgba(r, WHITE, 0.85, 1.4, 14.0);
        }
        nav_icon(c, v.id - 180, r.x + r.w * 0.5, r.y + 17.5, 15.0, icon_color);
        c.label(&v.label, Rect::new(r.x + 1.0, r.y + 29.0, r.w - 2.0, 14.0), 8.8, icon_color, v.selected, true);
        return;
    }

    // 2. Frameless Underline Tab Bars (Desktop Studio & Preferences)
    if top_underline_tab {
        if v.hover && !v.selected && v.enabled {
            c.fill_rgba(r, WHITE, 0.045, 7.0);
        }
        if v.selected {
            let uw = (r.w * 0.62).clamp(24.0, 74.0);
            let ux = r.x + (r.w - uw) * 0.5;
            c.fill(Rect::new(ux, r.bottom() - 2.0, uw, 2.0), WHITE, 1.0);
            let glow = Rect::new(ux - 10.0, r.bottom() - 10.0, uw + 20.0, 14.0);
            c.fill_radial_light(glow, r.x + r.w * 0.5, r.bottom() - 1.0, uw * 0.6, 8.0, (WHITE, 0.28), (WHITE, 0.08), (WHITE, 0.0));
        }
        if v.focus {
            c.border_rgba(r, WHITE, 0.24, 1.0, 7.0);
        }
        let fg = if !v.enabled {
            FAINT
        } else if v.selected {
            WHITE
        } else if v.hover {
            TEXT
        } else {
            TEXT2
        };
        c.label(&v.label, r, 11.2, fg, v.selected, true);
        return;
    }

    // 3. Sculptural Performance Profile Tiles (Preferences -> General)
    if profile_tile {
        let (title, sub) = match v.id {
            BTN_PREF_PROF_ECO => ("Eco", "Ultra-light · Half on battery"),
            BTN_PREF_PROF_CINEMA => ("Cinema", "Full fidelity · Always smooth"),
            _ => ("Adaptive", "Recommended · Auto-pause"),
        };
        if v.selected {
            c.fill_vertical(r, 12.0, (WHITE, 1.0), (WHITE_HI, 1.0));
        } else if v.hover {
            c.fill_rgba(r, WHITE, 0.085, 12.0);
        } else {
            c.fill_rgba(r, WHITE, 0.036, 12.0);
        }
        if v.focus {
            c.border_rgba(r, WHITE, if v.selected { 0.45 } else { 0.85 }, 1.2, 12.0);
        }
        let title_fg = if v.selected { INK_DARK } else { WHITE };
        let sub_fg = if v.selected { 0x3A3A3A } else { TEXT2 };
        c.label(title, Rect::new(r.x + 12.0, r.y + 11.0, r.w - 24.0, 20.0), 12.5, title_fg, true, false);
        c.label_rgba(sub, Rect::new(r.x + 12.0, r.y + 32.0, r.w - 24.0, 18.0), 9.2, sub_fg, if v.selected { 0.90 } else { 0.72 }, false, false);
        return;
    }

    // 4. Frameless Segmented Pills (pure text at rest, luminous white pill when active!)
    if segmented_pill {
        if v.selected && v.enabled {
            c.fill_vertical(r, 8.0, (WHITE, 1.0), (WHITE_HI, 1.0));
        } else if v.hover && v.enabled {
            c.fill_rgba(r, WHITE, 0.065, 8.0);
        } else if v.id == BTN_LS_CHOOSE_WALLPAPER {
            c.fill_rgba(r, WHITE, 0.042, 8.0);
        }
        if v.focus {
            c.border_rgba(r, WHITE, if v.selected { 0.35 } else { 0.85 }, 1.2, 8.0);
        }
        let fg = if !v.enabled {
            FAINT
        } else if v.selected {
            INK_DARK
        } else if v.hover {
            WHITE
        } else {
            TEXT2
        };
        c.label(&v.label, r, 10.5, fg, v.selected, true);
        return;
    }

    // 5. Swatches (Island Glow, Cursor Ripple, Widget Accent)
    if (743..=750).contains(&v.id) {
        let idx = (v.id - 743) as usize;
        if v.selected || v.hover || v.focus {
            c.fill_rgba(r, WHITE, if v.selected { 0.14 } else { 0.06 }, 8.0);
            c.border_rgba(r, WHITE, if v.selected || v.focus { 0.88 } else { 0.25 }, 1.2, 8.0);
        }
        let (_, _, rgb) = litewall_core::top_bar::TOP_BAR_GLOW_THEMES.get(idx).copied().unwrap_or(("", "", WHITE));
        c.dot(r.x + r.w / 2.0, r.y + r.h / 2.0, if v.selected { 7.6 } else { 6.2 }, if v.enabled { rgb } else { FAINT });
        return;
    }
    if (718..=725).contains(&v.id) {
        let idx = (v.id - 718) as usize;
        if v.selected || v.hover || v.focus {
            c.fill_rgba(r, WHITE, if v.selected { 0.14 } else { 0.06 }, 8.0);
            c.border_rgba(r, WHITE, if v.selected || v.focus { 0.88 } else { 0.25 }, 1.2, 8.0);
        }
        let (_, pri, acc) = litewall_core::cursor::CURSOR_COLOR_PRESETS.get(idx).copied().unwrap_or(("", WHITE, WHITE));
        let cx = r.x + r.w / 2.0;
        let cy = r.y + r.h / 2.0;
        c.dot(cx, cy, if v.selected { 8.4 } else { 7.2 }, if v.enabled { acc } else { FAINT });
        c.dot(cx, cy, if v.selected { 3.6 } else { 3.2 }, if v.enabled { pri } else { WELL });
        return;
    }
    if (522..=527).contains(&v.id) {
        let idx = (v.id - 522) as usize;
        if v.selected || v.hover || v.focus {
            c.fill_rgba(r, WHITE, if v.selected { 0.14 } else { 0.06 }, 8.0);
            c.border_rgba(r, WHITE, if v.selected || v.focus { 0.88 } else { 0.25 }, 1.2, 8.0);
        }
        let swatch = WIDGET_ACCENT_PRESETS.get(idx).map(|x| x.1).unwrap_or(WHITE);
        c.dot(r.x + r.w / 2.0, r.y + r.h / 2.0, if v.selected { 7.5 } else { 6.5 }, if v.enabled { swatch } else { FAINT });
        return;
    }

    // 6. Visual Preview Style Tiles (Taskbar / Start Menu / Cursors / Framing) — zero harsh idle border!
    if fit_segment || style_preview_tile {
        let tile_r = if style_preview_tile { 11.0 } else { 8.0 };
        if v.selected {
            c.fill_vertical(r, tile_r, (WHITE, 0.13), (WHITE, 0.06));
            c.border_rgba(r, WHITE, 0.56, 1.1, tile_r);
            c.catchlight_bar(r, 0.18, 0.55);
        } else if v.hover {
            c.fill_rgba(r, WHITE, 0.065, tile_r);
        } else {
            c.fill_rgba(r, WHITE, 0.028, tile_r);
        }
        if v.focus {
            c.border_rgba(r, WHITE, 0.90, 1.4, tile_r);
        }
        let tint = if v.enabled { TEXT2 } else { FAINT };
        if (402..=404).contains(&v.id) || (620..=622).contains(&v.id) {
            taskbar_style_glyph(c, r, v.id, v.selected, tint);
        } else if (BTN_TB_COMBINE_BASE..=BTN_TB_COMBINE_BASE + 2).contains(&v.id) {
            taskbar_combine_glyph(c, r, v.id - BTN_TB_COMBINE_BASE, v.selected, tint);
        } else if (465..=467).contains(&v.id) || (628..=630).contains(&v.id) {
            start_menu_style_glyph(c, r, v.id, v.selected, tint);
        } else if (704..=711).contains(&v.id) {
            cursor_pack_glyph(c, r, v.id - 704, v.selected, tint);
        } else {
            fit_glyph(c, r, &v.label, v.selected, tint);
        }
        let label_y = if (BTN_TB_COMBINE_BASE..=BTN_TB_COMBINE_BASE + 2).contains(&v.id) {
            r.y + 34.0
        } else if style_preview_tile {
            r.y + 30.0
        } else {
            r.y + 21.0
        };
        c.label(
            &v.label,
            Rect::new(r.x + 2.0, label_y, r.w - 4.0, (r.bottom() - label_y - 2.0).max(13.0)),
            9.2,
            if !v.enabled {
                FAINT
            } else if v.selected {
                WHITE
            } else {
                TEXT2
            },
            v.selected,
            true,
        );
        return;
    }

    // 7. Frameless Toggle Rows
    if v.toggle {
        if v.hover || v.focus {
            c.fill_rgba(r, WHITE, 0.045, 8.0);
        }
        if v.focus {
            c.border_rgba(r, WHITE, 0.55, 1.0, 8.0);
        }
        let text_left = if (484..=488).contains(&v.id) {
            hud_metric_icon(
                c,
                v.id - 484,
                r.x + 6.0,
                r.y + (r.h - 12.0) / 2.0,
                12.0,
                if v.enabled { TEXT2 } else { MUTED },
            );
            24.0
        } else if matches!(
            v.id,
            CHK_TB_DOCK_ANIM
                | CHK_TB_HIDE_CHEVRON
                | CHK_TB_HIDE_INPUT
                | CHK_TB_HIDE_CLOCK
                | CHK_TB_HIDE_BELL
                | CHK_TB_HIDE_DESKTOP
        ) {
            taskbar_tweak_toggle_icon(
                c,
                v.id,
                r.x + 6.0,
                r.y + (r.h - 12.0) / 2.0,
                12.0,
                if v.enabled { TEXT2 } else { MUTED },
            );
            24.0
        } else {
            4.0
        };
        c.label(
            &v.label,
            Rect::new(r.x + text_left, r.y, r.w - text_left - 48.0, r.h),
            11.5,
            if v.enabled { TEXT } else { MUTED },
            false,
            false,
        );
        switch_control(c, r, v.selected, v.enabled);
        return;
    }

    // 8. Luminous Primary CTA / Frameless Utility Icon / Ghost Secondary Button
    let mut fg = if v.enabled {
        if v.hover || v.selected { WHITE } else { TEXT }
    } else {
        FAINT
    };

    if v.primary {
        if v.enabled {
            let halo = Rect::new(r.x - 10.0, r.y - 6.0, r.w + 20.0, r.h + 12.0);
            c.fill_radial_light(
                halo,
                r.x + r.w * 0.5,
                r.y + r.h * 0.5,
                r.w * 0.62,
                r.h * 0.85,
                (WHITE, 0.22),
                (WHITE, 0.06),
                (WHITE, 0.0),
            );
            let top = if v.pressed { WHITE_PRESS } else { WHITE };
            let bot = if v.pressed { WHITE_PRESS } else { WHITE_HI };
            c.fill_vertical(r, 9.0, (top, 1.0), (bot, 1.0));
            if v.focus {
                c.border_rgba(r, INK_DARK, 0.55, 1.4, 9.0);
            }
            fg = INK_DARK;
        } else {
            c.fill_rgba(r, WHITE, 0.05, 9.0);
            fg = FAINT;
        }
    } else if icon_ghost {
        if v.selected || v.pressed {
            c.fill_rgba(r, WHITE, 0.14, 8.0);
        } else if v.hover {
            c.fill_rgba(r, WHITE, 0.085, 8.0);
        }
        if v.focus {
            c.border_rgba(r, WHITE, 0.78, 1.2, 8.0);
        }
    } else if v.id == BTN_TOPBAR_PREVIEW_MODE {
        c.fill_rgba(
            r,
            WHITE,
            if v.pressed {
                0.15
            } else if v.hover {
                0.11
            } else {
                0.068
            },
            8.0,
        );
        if v.focus || v.hover {
            c.border_rgba(r, WHITE, if v.focus { 0.75 } else { 0.26 }, 1.0, 8.0);
        }
        fg = WHITE;
    } else if !v.enabled {
        c.fill_rgba(r, WHITE, 0.025, 8.0);
    } else {
        c.fill_rgba(
            r,
            WHITE,
            if v.selected || v.pressed {
                0.14
            } else if v.hover {
                0.098
            } else {
                0.045
            },
            8.0,
        );
        if v.focus {
            c.border_rgba(r, WHITE, 0.85, 1.3, 8.0);
        }
    }

    if v.id == 100 {
        let pair_x = (r.x + 14.0).max(r.x + r.w / 2.0 - 52.0);
        plus_icon(c, pair_x, r.y + r.h / 2.0 - 5.5, 11.0, fg);
        c.label(&v.label, Rect::new(pair_x + 17.0, r.y, r.x + r.w - (pair_x + 22.0), r.h), 11.5, fg, true, false);
    } else if v.id == 175 {
        refresh_icon(c, r.x + r.w / 2.0, r.y + r.h / 2.0, 6.2, fg);
    } else if v.id == 111 {
        close_icon(c, r.x + r.w / 2.0, r.y + r.h / 2.0, 4.5, fg);
    } else if v.id == 144 || v.id == 145 {
        let up = v.id == 144;
        let cx = r.x + r.w / 2.0;
        let cy = r.y + r.h / 2.0;
        c.line(cx - 4.0, cy + if up { 2.5 } else { -2.5 }, cx, cy - if up { 2.5 } else { -2.5 }, fg, 1.4);
        c.line(cx, cy - if up { 2.5 } else { -2.5 }, cx + 4.0, cy + if up { 2.5 } else { -2.5 }, fg, 1.4);
    } else if v.id == 156 || v.id == 157 {
        let up = v.id == 156;
        let ax = r.x + 10.0;
        let ay = r.y + r.h / 2.0;
        c.line(ax - 3.5, ay + if up { 2.5 } else { -2.5 }, ax, ay - if up { 2.5 } else { -2.5 }, fg, 1.35);
        c.line(ax, ay - if up { 2.5 } else { -2.5 }, ax + 3.5, ay + if up { 2.5 } else { -2.5 }, fg, 1.35);
        c.label(&v.label, Rect::new(ax + 7.0, r.y, r.w - (ax - r.x + 12.0), r.h), if r.w < 100.0 { 10.0 } else { 11.5 }, fg, false, false);
    } else if v.id == 142 {
        star_icon(c, r.x + r.w / 2.0, r.y + r.h / 2.0 - 0.5, 6.2, if v.selected { WHITE } else { fg });
    } else if v.id == 143 {
        pin_icon(c, r.x + r.w / 2.0, r.y + r.h / 2.0, 7.2, if v.selected { WHITE } else { fg });
    } else if v.id == 162 {
        let pair_x = (r.x + 14.0).max(r.x + r.w / 2.0 - 48.0);
        play_icon(c, pair_x, r.y + r.h / 2.0 - 5.0, 10.0, fg);
        c.label(&v.label, Rect::new(pair_x + 16.0, r.y, r.x + r.w - (pair_x + 22.0), r.h), 12.0, fg, true, false);
    } else {
        let inset = if r.w < 96.0 { 4.0 } else { 6.0 };
        let font_size = if v.primary { 11.5 } else if r.w < 96.0 { 10.0 } else { 11.0 };
        c.label(&v.label, Rect::new(r.x + inset, r.y, r.w - 2.0 * inset, r.h), font_size, fg, v.primary, true);
    }
}

pub fn dropdown(c: &mut Canvas, r: Rect, v: &Component) {
    c.fill_rgba(
        r,
        WHITE,
        if !v.enabled {
            0.020
        } else if v.pressed || v.hover {
            0.085
        } else {
            0.045
        },
        8.0,
    );
    if v.focus || v.pressed {
        c.border_rgba(r, WHITE, 0.72, 1.2, 8.0);
    } else if v.hover && v.enabled {
        c.border_rgba(r, WHITE, 0.18, 1.0, 8.0);
    }
    c.label(&v.label, Rect::new(r.x + 11.0, r.y, r.w - 28.0, r.h), 11.0, if v.enabled { TEXT } else { MUTED }, false, false);
    chevron(c, r.right() - 18.0, r.y + r.h / 2.0 - 2.0, if v.enabled { TEXT2 } else { FAINT });
}

pub fn slider(c: &mut Canvas, r: Rect, v: &Component) {
    let left = r.x + 6.0;
    let right = r.x + r.w - 6.0;
    let y = r.y + r.h / 2.0;
    let fraction = if v.id == 248 {
        speed_fraction(v.value) as f32
    } else {
        (v.value - v.low) as f32 / (v.high - v.low).max(1) as f32
    }
    .clamp(0.0, 1.0);
    let x = left + (right - left) * fraction;
    c.line_rgba(left, y, right, y, WHITE, 0.14, 3.5);
    c.line_rgba(left, y, x, y, WHITE, if v.enabled { 0.96 } else { 0.25 }, 3.5);
    if v.enabled {
        let halo = Rect::new(x - 14.0, y - 14.0, 28.0, 28.0);
        c.fill_radial_light(halo, x, y, 13.0, 13.0, (WHITE, 0.28), (WHITE, 0.08), (WHITE, 0.0));
    }
    if v.focus {
        c.border_rgba(r, WHITE, 0.45, 1.0, 6.0);
    }
    c.dot(x, y, if v.pressed { 7.5 } else { 6.5 }, if v.enabled { WHITE } else { FAINT });
    c.dot(x, y, 2.4, if v.enabled { INK_DARK } else { SURFACE_HI });
}

pub fn library_item(c: &mut Canvas, r: Rect, v: &Component, detail: &str, status: &str) {
    let playing = status == "Playing";
    if v.selected {
        c.fill_rgba(r, WHITE, 0.095, 10.0);
        c.fill(Rect::new(r.x + 2.0, r.y + 12.0, 2.4, r.h - 24.0), WHITE, 1.2);
    } else if v.hover {
        c.fill_rgba(r, WHITE, 0.05, 10.0);
    }
    if v.focus && !v.selected {
        c.border_rgba(r, WHITE, 0.72, 1.2, 10.0);
    }

    let thumb_h = (LIBRARY_ROW_HEIGHT - 18.0).max(40.0);
    let thumb = Rect::new(r.x + 9.0, r.y + (r.h - thumb_h) / 2.0, 56.0, thumb_h);
    c.fill_rgba(thumb, PURE_BLACK, 0.50, 7.0);
    if let Some(image) = &v.image {
        c.image(image, Rect::new(thumb.x + 1.0, thumb.y + 1.0, thumb.w - 2.0, thumb.h - 2.0), true, false);
    } else {
        film_icon(c, thumb.x + thumb.w / 2.0, thumb.y + thumb.h / 2.0, 19.0, FAINT);
    }
    c.label(&v.label, Rect::new(r.x + 73.0, r.y + 7.0, r.w - 80.0, 18.0), 11.5, if v.selected { WHITE } else { TEXT }, v.selected, false);
    c.label_rgba(detail, Rect::new(r.x + 73.0, r.y + 25.0, r.w - 80.0, 15.0), 9.2, WHITE, 0.44, false, false);
    c.dot(r.x + 77.0, r.y + r.h - 13.0, 2.2, if playing { WHITE } else { FAINT });
    c.label_rgba(status, Rect::new(r.x + 84.0, r.y + r.h - 21.0, r.w - 92.0, 15.0), 9.2, WHITE, if playing { 0.88 } else { 0.44 }, false, false);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WelcomeModalLayout {
    pub card: Rect,
    pub yt_section: Rect,
    pub subscribe: Rect,
    pub discord: Rect,
    pub progress: Rect,
    pub status: Rect,
}

pub fn welcome_modal_layout(win_w: f32, win_h: f32) -> WelcomeModalLayout {
    let card_w = (win_w - 48.0).clamp(420.0, 560.0);
    let card_h = (win_h - 36.0).clamp(408.0, 436.0);
    let x = ((win_w - card_w) * 0.5).max(16.0);
    let y = ((win_h - card_h) * 0.5).max(16.0);
    let card = Rect::new(x, y, card_w, card_h);
    let pad_x = 28.0;
    let inner_w = (card_w - pad_x * 2.0).max(240.0);
    let yt_section = Rect::new(card.x + pad_x, card.y + 90.0, inner_w, 140.0);
    let subscribe = Rect::new(
        yt_section.x + 14.0,
        yt_section.bottom() - 50.0,
        yt_section.w - 28.0,
        38.0,
    );
    let discord = Rect::new(card.x + pad_x, yt_section.bottom() + 12.0, inner_w, 112.0);
    let status = Rect::new(card.x + pad_x, card.bottom() - 32.0, inner_w, 18.0);
    let progress = Rect::new(card.x + pad_x, status.y - 11.0, inner_w, 3.0);
    WelcomeModalLayout {
        card,
        yt_section,
        subscribe,
        discord,
        progress,
        status,
    }
}

pub fn welcome_modal_hit(x: f32, y: f32, win_w: f32, win_h: f32) -> i32 {
    let m = welcome_modal_layout(win_w, win_h);
    if m.subscribe.contains(x, y) {
        1
    } else if m.discord.contains(x, y) {
        2
    } else if m.card.contains(x, y) {
        0
    } else {
        -1
    }
}

pub struct WelcomeModalState<'a> {
    pub version: &'a str,
    pub is_update: bool,
    pub subscribed_elapsed_ms: Option<u64>,
    pub hover_hit: i32,
    pub pressed_hit: i32,
}

pub fn welcome_modal(c: &mut Canvas, win_w: f32, win_h: f32, state: &WelcomeModalState<'_>) {
    const LOCK_MS: u64 = 2000;
    let m = welcome_modal_layout(win_w, win_h);
    let opened = state.subscribed_elapsed_ms.is_some();
    c.offset(0.0, 0.0);
    c.fill_rgba(Rect::new(0.0, 0.0, win_w, win_h), PURE_BLACK, 0.86, 0.0);
    c.fill_rgba(
        Rect::new(m.card.x + 2.0, m.card.y + 12.0, m.card.w, m.card.h),
        PURE_BLACK,
        0.74,
        16.0,
    );
    c.fill_vertical(m.card, 16.0, (0x141414, 0.995), (0x080808, 0.995));
    c.fill_radial_light(
        m.card,
        m.card.x + m.card.w * 0.5,
        m.card.y - 16.0,
        m.card.w * 0.72,
        180.0,
        (WHITE, 0.055),
        (WHITE, 0.018),
        (WHITE, 0.0),
    );
    c.border_rgba(m.card, WHITE, 0.18, 1.0, 16.0);
    c.catchlight_bar(m.card, 0.12, 0.42);

    // Header band (left-aligned editorial hierarchy)
    let pad_x = 28.0;
    let hx = m.card.x + pad_x;
    let badge = Rect::new(hx, m.card.y + 24.0, 36.0, 36.0);
    c.fill_rgba(badge, WHITE, 0.06, 10.0);
    c.border_rgba(badge, WHITE, 0.18, 1.0, 10.0);
    c.fill_svg_path(
        Rect::new(badge.x + 9.0, badge.y + 9.0, 18.0, 18.0),
        SVG_YOUTUBE_PLAY,
        24.0,
        WHITE,
        0.95,
    );

    let short = litewall_core::updates::short_version(state.version);
    let eb = if state.is_update {
        format!("UPDATED  ·  LITE WALLPAPER {short}")
    } else {
        format!("INSTALL COMPLETE  ·  LITE WALLPAPER {short}")
    };
    let pill_w = if opened { 80.0 } else { 116.0 };
    let header_pill = Rect::new(m.card.right() - pad_x - pill_w, m.card.y + 29.0, pill_w, 22.0);
    let title_w = (header_pill.x - (badge.right() + 14.0) - 10.0).max(120.0);
    c.label_rgba(
        &eb,
        Rect::new(badge.right() + 14.0, m.card.y + 22.0, title_w, 14.0),
        9.2,
        WHITE,
        0.46,
        true,
        false,
    );
    c.label(
        "Quick Verification",
        Rect::new(badge.right() + 14.0, m.card.y + 37.0, title_w, 26.0),
        17.0,
        WHITE,
        true,
        false,
    );

    c.fill_rgba(header_pill, WHITE, if opened { 0.10 } else { 0.05 }, 11.0);
    c.border_rgba(header_pill, WHITE, if opened { 0.28 } else { 0.14 }, 1.0, 11.0);
    c.label_rgba(
        if opened { "VERIFIED" } else { "FREE & OPEN SOURCE" },
        header_pill,
        8.0,
        WHITE,
        if opened { 0.90 } else { 0.62 },
        true,
        true,
    );

    // 1px hairline divider
    c.fill_rgba(
        Rect::new(hx, m.card.y + 78.0, m.card.w - pad_x * 2.0, 1.0),
        WHITE,
        0.08,
        0.0,
    );

    // Step 1: Required YouTube verification section
    c.fill_rgba(m.yt_section, WHITE, 0.032, 12.0);
    c.border_rgba(m.yt_section, WHITE, if opened { 0.22 } else { 0.11 }, 1.0, 12.0);
    let yx = m.yt_section.x + 16.0;
    let yw = m.yt_section.w - 32.0;
    let req_pill_w = if opened { 62.0 } else { 68.0 };
    let req_pill = Rect::new(m.yt_section.right() - 16.0 - req_pill_w, m.yt_section.y + 13.0, req_pill_w, 18.0);
    c.label_rgba(
        "STEP 1  ·  YOUTUBE",
        Rect::new(yx, m.yt_section.y + 14.0, (req_pill.x - yx - 8.0).max(80.0), 16.0),
        8.5,
        WHITE,
        0.46,
        true,
        false,
    );
    c.fill_rgba(req_pill, WHITE, if opened { 0.14 } else { 0.08 }, 9.0);
    c.label_rgba(
        if opened { "OPENED" } else { "REQUIRED" },
        req_pill,
        8.0,
        WHITE,
        if opened { 0.94 } else { 0.78 },
        true,
        true,
    );
    c.label(
        "Subscribe to @Hasib_on",
        Rect::new(yx, m.yt_section.y + 32.0, yw, 20.0),
        13.0,
        WHITE,
        true,
        false,
    );
    c.label(
        "Lite Wallpaper is independently built and completely free with no paywalls.",
        Rect::new(yx, m.yt_section.y + 53.0, yw, 15.0),
        10.5,
        TEXT2,
        false,
        false,
    );
    c.label(
        "Subscribing supports ongoing updates, release showcases, and setup guides.",
        Rect::new(yx, m.yt_section.y + 68.0, yw, 15.0),
        10.5,
        TEXT2,
        false,
        false,
    );

    // Solid monochrome primary YouTube action button
    c.fill_vertical(
        m.subscribe,
        9.0,
        (
            if state.pressed_hit == 1 {
                WHITE_PRESS
            } else if state.hover_hit == 1 {
                WHITE_HI
            } else {
                WHITE
            },
            1.0,
        ),
        (
            if state.pressed_hit == 1 {
                WHITE_PRESS
            } else {
                WHITE_HI
            },
            1.0,
        ),
    );
    let yt_btn_text = if opened {
        "YouTube Channel Opened  ·  Verifying"
    } else {
        "Open YouTube & Subscribe  ↗"
    };
    let yt_icon_x = m.subscribe.x + ((m.subscribe.w - 224.0) * 0.5).max(16.0);
    c.fill_svg_path(
        Rect::new(yt_icon_x, m.subscribe.y + (m.subscribe.h - 16.0) * 0.5, 16.0, 16.0),
        SVG_YOUTUBE_PLAY,
        24.0,
        INK_DARK,
        0.96,
    );
    c.label(
        yt_btn_text,
        Rect::new(m.subscribe.x + 14.0, m.subscribe.y, m.subscribe.w - 14.0, m.subscribe.h),
        12.2,
        INK_DARK,
        true,
        true,
    );

    // Optional Discord Community card
    let d_hover = state.hover_hit == 2 || state.pressed_hit == 2;
    c.fill_rgba(m.discord, WHITE, if d_hover { 0.060 } else { 0.026 }, 12.0);
    c.border_rgba(m.discord, WHITE, if d_hover { 0.30 } else { 0.10 }, 1.0, 12.0);

    let dx = m.discord.x + 16.0;
    let d_tile = Rect::new(dx, m.discord.y + 15.0, 30.0, 30.0);
    c.fill_rgba(d_tile, WHITE, 0.07, 8.0);
    c.fill_svg_path(
        Rect::new(d_tile.x + 6.5, d_tile.y + 6.5, 17.0, 17.0),
        SVG_DISCORD,
        24.0,
        WHITE,
        0.94,
    );

    let join_pill = Rect::new(m.discord.right() - 16.0 - 82.0, m.discord.y + 16.0, 82.0, 28.0);
    c.fill_rgba(join_pill, WHITE, if d_hover { 0.14 } else { 0.08 }, 8.0);
    c.border_rgba(join_pill, WHITE, if d_hover { 0.36 } else { 0.22 }, 1.0, 8.0);
    c.label("Join  ↗", join_pill, 10.5, WHITE, true, true);

    let d_tx = d_tile.right() + 12.0;
    c.label(
        "Discord Community",
        Rect::new(d_tx, m.discord.y + 13.0, 126.0, 18.0),
        12.2,
        WHITE,
        true,
        false,
    );
    let opt_pill = Rect::new(d_tx + 126.0, m.discord.y + 13.5, 60.0, 16.0);
    if opt_pill.right() + 8.0 <= join_pill.x {
        c.fill_rgba(opt_pill, WHITE, 0.07, 8.0);
        c.label_rgba("OPTIONAL", opt_pill, 7.6, WHITE, 0.56, true, true);
    }
    c.label_rgba(
        "discord.gg/mwfHqfJZp",
        Rect::new(d_tx, m.discord.y + 31.0, (join_pill.x - d_tx - 8.0).max(80.0), 15.0),
        9.4,
        WHITE,
        0.46,
        false,
        false,
    );

    let d_body_w = m.discord.w - 32.0;
    c.label(
        "Have an issue, feature suggestion, or question while getting set up?",
        Rect::new(dx, m.discord.y + 60.0, d_body_w, 16.0),
        10.2,
        TEXT2,
        false,
        false,
    );
    c.label(
        "Join our Discord server — the community there can help you out.",
        Rect::new(dx, m.discord.y + 76.0, d_body_w, 16.0),
        10.2,
        TEXT2,
        false,
        false,
    );

    // Progress & footer status
    if let Some(elapsed_ms) = state.subscribed_elapsed_ms {
        c.fill_rgba(m.progress, WHITE, 0.14, 1.5);
        let frac = (elapsed_ms.min(LOCK_MS) as f32) / (LOCK_MS as f32);
        if frac > 0.0 {
            c.fill(
                Rect::new(
                    m.progress.x,
                    m.progress.y,
                    (m.progress.w * frac).max(3.0).min(m.progress.w),
                    m.progress.h,
                ),
                WHITE,
                1.5,
            );
        }
    } else {
        c.fill_rgba(m.progress, WHITE, 0.08, 1.5);
    }

    match state.subscribed_elapsed_ms {
        None => c.label_rgba(
            "Complete Step 1 above to continue into Lite Wallpaper. Discord is optional.",
            m.status,
            10.2,
            WHITE,
            0.48,
            false,
            true,
        ),
        Some(ms) if ms < LOCK_MS => {
            let rem = (LOCK_MS - ms).div_ceil(1000).clamp(1, 2);
            c.label(
                &format!("Verifying and unlocking Lite Wallpaper in {rem}s..."),
                m.status,
                10.4,
                WHITE,
                true,
                true,
            );
        }
        Some(_) => c.label("Unlocking Lite Wallpaper...", m.status, 10.4, WHITE, true, true),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SetupModalLayout {
    pub card: Rect,
    pub row_taskbar: Rect,
    pub row_start_menu: Rect,
    pub row_auto_opt: Rect,
    pub apply: Rect,
}

pub fn setup_modal_layout(win_w: f32, win_h: f32) -> SetupModalLayout {
    let card_w = (win_w - 48.0).clamp(380.0, 540.0);
    let card_h = (win_h - 48.0).clamp(320.0, 366.0);
    let x = ((win_w - card_w) * 0.5).max(16.0);
    let y = ((win_h - card_h) * 0.5).max(16.0);
    let card = Rect::new(x, y, card_w, card_h);
    let pad_x = 28.0;
    let rw = (card_w - pad_x * 2.0).max(200.0);
    let row_h = 54.0;
    let r0_y = card.y + 84.0;
    let row_taskbar = Rect::new(card.x + pad_x, r0_y, rw, row_h);
    let row_start_menu = Rect::new(card.x + pad_x, r0_y + row_h + 1.0, rw, row_h);
    let row_auto_opt = Rect::new(card.x + pad_x, r0_y + (row_h + 1.0) * 2.0, rw, row_h);
    let apply = Rect::new(card.x + pad_x, card.bottom() - 60.0, rw, 38.0);
    SetupModalLayout { card, row_taskbar, row_start_menu, row_auto_opt, apply }
}

pub fn setup_modal_hit(x: f32, y: f32, win_w: f32, win_h: f32) -> i32 {
    let m = setup_modal_layout(win_w, win_h);
    if m.apply.contains(x, y) { 4 }
    else if m.row_taskbar.contains(x, y) { 1 }
    else if m.row_start_menu.contains(x, y) { 2 }
    else if m.row_auto_opt.contains(x, y) { 3 }
    else if m.card.contains(x, y) { 0 }
    else { -1 }
}

pub struct SetupModalState {
    pub apply_taskbar: bool,
    pub apply_start_menu: bool,
    pub auto_optimize_wallpapers: bool,
    pub is_win11: bool,
    pub hover_hit: i32,
    pub pressed_hit: i32,
}

fn draw_mono_switch(c: &mut Canvas, rx: f32, cy: f32, on: bool, enabled: bool) {
    let sw = 38.0;
    let sh = 20.0;
    let track = Rect::new(rx - sw, cy - sh * 0.5, sw, sh);
    if on && enabled {
        c.fill(track, WHITE, sh * 0.5);
    } else {
        c.fill_rgba(track, WHITE, if enabled { 0.10 } else { 0.04 }, sh * 0.5);
        c.border_rgba(track, WHITE, if enabled { 0.14 } else { 0.06 }, 1.0, sh * 0.5);
    }
    let kx = if on && enabled { track.right() - 10.0 } else { track.x + 10.0 };
    c.dot(kx, cy, 6.5, if !enabled { FAINT } else if on { INK_DARK } else { TEXT2 });
}

pub struct WebUrlModalLayout {
    pub card: Rect,
    pub input: Rect,
    pub paste_btn: Rect,
    pub preview: Rect,
    pub apply_btn: Rect,
    pub add_btn: Rect,
    pub local_btn: Rect,
    pub cancel_btn: Rect,
}

pub struct WebUrlModalState<'a> {
    pub text: &'a str,
    pub status_hint: &'a str,
    pub is_valid: bool,
    pub hover_hit: i32,
    pub pressed_hit: i32,
    pub preview_loading: bool,
    pub preview_title: &'a str,
    pub preview_badge: &'a str,
    pub preview_still: Option<&'a Still>,
}

pub fn web_url_modal_layout(win_w: f32, win_h: f32) -> WebUrlModalLayout {
    let card_w = (win_w - 48.0).clamp(400.0, 560.0);
    let card_h = 398.0_f32.min(win_h - 48.0);
    let x = ((win_w - card_w) * 0.5).max(16.0);
    let y = ((win_h - card_h) * 0.5).max(16.0);
    let card = Rect::new(x, y, card_w, card_h);
    let pad = 26.0;
    let iw = card.w - pad * 2.0;
    let input = Rect::new(x + pad, y + 88.0, iw - 74.0, 36.0);
    let paste_btn = Rect::new(input.right() + 8.0, y + 88.0, 66.0, 36.0);
    let by = card.bottom() - 52.0;
    let preview_top = input.bottom() + 30.0;
    let avail_h = (by - 14.0 - preview_top).max(120.0);
    let preview_h = avail_h.min(iw * 9.0 / 16.0);
    let preview = Rect::new(x + pad, preview_top, iw, preview_h);
    let apply_btn = Rect::new(card.right() - pad - 122.0, by, 122.0, 32.0);
    let add_btn = Rect::new(apply_btn.x - 90.0, by, 82.0, 32.0);
    let local_btn = Rect::new(x + pad, by, 102.0, 32.0);
    let cancel_btn = Rect::new(local_btn.right() + 8.0, by, 72.0, 32.0);
    WebUrlModalLayout { card, input, paste_btn, preview, apply_btn, add_btn, local_btn, cancel_btn }
}

pub fn web_url_modal_hit(x: f32, y: f32, win_w: f32, win_h: f32) -> i32 {
    let m = web_url_modal_layout(win_w, win_h);
    if m.apply_btn.contains(x, y) { 1 }
    else if m.add_btn.contains(x, y) { 2 }
    else if m.paste_btn.contains(x, y) { 3 }
    else if m.local_btn.contains(x, y) { 4 }
    else if m.cancel_btn.contains(x, y) { 5 }
    else if m.input.contains(x, y) { 6 }
    else if m.card.contains(x, y) { 0 }
    else { -1 }
}

pub fn web_url_modal(c: &mut Canvas, win_w: f32, win_h: f32, state: &WebUrlModalState<'_>) {
    let m = web_url_modal_layout(win_w, win_h);
    c.offset(0.0, 0.0);
    c.fill_rgba(Rect::new(0.0, 0.0, win_w, win_h), PURE_BLACK, 0.82, 0.0);
    c.fill_vertical(m.card, 18.0, (0x161616, 0.99), (0x070707, 0.99));
    c.border_rgba(m.card, WHITE, 0.22, 1.1, 18.0);
    c.catchlight_bar(m.card, 0.14, 0.45);

    let px = m.card.x + 26.0;
    let cw = m.card.w - 52.0;
    eyebrow(c, "WEB & YOUTUBE WALLPAPER", Rect::new(px, m.card.y + 18.0, cw, 14.0));
    c.label("Paste any URL or YouTube link", Rect::new(px, m.card.y + 34.0, cw, 26.0), 18.0, WHITE, true, false);
    c.label_rgba("Supports watch, Shorts, Live, youtu.be, HTTPS webpages, or local .html files.", Rect::new(px, m.card.y + 62.0, cw, 16.0), 10.2, WHITE, 0.48, false, false);

    // Focused input box
    c.fill_rgba(m.input, 0x0A0A0A, 0.98, 9.0);
    c.border_rgba(m.input, WHITE, 0.36, 1.1, 9.0);
    let shown = if state.text.is_empty() {
        "https://www.youtube.com/watch?v=..."
    } else {
        state.text
    };
    let clipped = if shown.chars().count() > 54 {
        let start = shown.chars().count() - 54;
        format!("…{}", shown.chars().skip(start).collect::<String>())
    } else {
        shown.to_string()
    };
    c.label_rgba(
        &clipped,
        Rect::new(m.input.x + 12.0, m.input.y, m.input.w - 24.0, m.input.h),
        11.2,
        WHITE,
        if state.text.is_empty() { 0.30 } else { 0.94 },
        false,
        false,
    );

    // Paste button
    c.fill_rgba(m.paste_btn, WHITE, if state.hover_hit == 3 { 0.16 } else { 0.08 }, 9.0);
    c.border_rgba(m.paste_btn, WHITE, 0.22, 1.0, 9.0);
    c.label("Paste", m.paste_btn, 10.5, WHITE, true, true);

    // Live validation line
    c.label_rgba(
        state.status_hint,
        Rect::new(px, m.input.bottom() + 8.0, cw, 16.0),
        10.0,
        WHITE,
        if state.is_valid { 0.82 } else { 0.50 },
        state.is_valid,
        false,
    );

    // Live 16:9 thumbnail preview card
    let pv = m.preview;
    c.fill_rgba(pv, 0x0A0A0A, 0.98, 12.0);
    if let Some(still) = state.preview_still {
        c.clip(pv);
        c.image_fit(still, pv, "fill");
        let scrim = Rect::new(pv.x, pv.bottom() - 62.0, pv.w, 62.0);
        c.fill_vertical(scrim, 0.0, (PURE_BLACK, 0.0), (PURE_BLACK, 0.88));
        c.unclip();
        if !state.preview_badge.is_empty() {
            let bw = (state.preview_badge.chars().count() as f32 * 6.4 + 18.0).clamp(64.0, 128.0);
            let badge_r = Rect::new(pv.x + 12.0, pv.y + 12.0, bw, 20.0);
            c.fill_rgba(badge_r, PURE_BLACK, 0.72, 10.0);
            c.border_rgba(badge_r, WHITE, 0.28, 0.9, 10.0);
            c.label_rgba(state.preview_badge, badge_r, 8.8, WHITE, 0.94, true, true);
        }
        if !state.preview_title.is_empty() {
            c.label_rgba(
                state.preview_title,
                Rect::new(pv.x + 14.0, pv.bottom() - 32.0, pv.w - 28.0, 22.0),
                12.2,
                WHITE,
                0.96,
                true,
                false,
            );
        }
    } else if state.preview_loading {
        let cx = pv.x + pv.w * 0.5;
        let cy = pv.y + pv.h * 0.44;
        c.circle_rgba(cx, cy, 18.0, WHITE, 0.22, 1.2);
        c.label_rgba("Fetching live preview…", Rect::new(pv.x + 16.0, cy + 24.0, pv.w - 32.0, 18.0), 10.6, WHITE, 0.62, false, true);
    } else if state.is_valid {
        let cx = pv.x + pv.w * 0.5;
        let cy = pv.y + pv.h * 0.42;
        c.circle_rgba(cx, cy, 20.0, WHITE, 0.24, 1.2);
        c.label("▶", Rect::new(cx - 12.0, cy - 12.0, 26.0, 24.0), 12.0, WHITE, true, true);
        c.label_rgba(state.preview_title, Rect::new(pv.x + 16.0, cy + 24.0, pv.w - 32.0, 18.0), 11.2, WHITE, 0.78, true, true);
    } else {
        c.label_rgba("Live preview appears automatically when you paste a valid link.", pv, 10.4, WHITE, 0.34, false, true);
    }
    c.border_rgba(pv, WHITE, if state.is_valid { 0.20 } else { 0.10 }, 1.0, 12.0);

    // Bottom actions
    c.fill_rgba(m.local_btn, WHITE, if state.hover_hit == 4 { 0.14 } else { 0.06 }, 9.0);
    c.label("Local .html…", m.local_btn, 10.2, TEXT, false, true);
    c.fill_rgba(m.cancel_btn, WHITE, if state.hover_hit == 5 { 0.12 } else { 0.0 }, 9.0);
    c.label("Cancel", m.cancel_btn, 10.2, TEXT2, false, true);

    c.fill_rgba(m.add_btn, WHITE, if !state.is_valid { 0.04 } else if state.hover_hit == 2 { 0.16 } else { 0.10 }, 9.0);
    c.label_rgba("Add Only", m.add_btn, 10.5, WHITE, if state.is_valid { 0.92 } else { 0.32 }, true, true);

    c.fill_rgba(m.apply_btn, WHITE, if !state.is_valid { 0.20 } else if state.pressed_hit == 1 { 0.84 } else { 0.98 }, 9.0);
    c.label_rgba("Add & Apply", m.apply_btn, 10.8, if state.is_valid { INK_DARK } else { MUTED }, 1.0, true, true);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideModalLayout {
    pub card: Rect,
    pub close_btn: Rect,
    pub tabs: [Rect; 5],
    pub canvas_box: Rect,
    pub tip_box: Rect,
    pub prev_btn: Rect,
    pub next_btn: Rect,
    pub got_it_btn: Rect,
}

pub struct GuideModalState {
    pub active_tab: i32,
    pub time_sec: f32,
    pub auto_optimize: bool,
    pub hover_hit: i32,
    pub pressed_hit: i32,
}

pub fn guide_modal_layout(win_w: f32, win_h: f32) -> GuideModalLayout {
    let card_w = (win_w - 48.0).clamp(520.0, 620.0);
    let card_h = (win_h - 48.0).clamp(470.0, 516.0);
    let x = ((win_w - card_w) * 0.5).max(16.0);
    let y = ((win_h - card_h) * 0.5).max(16.0);
    let card = Rect::new(x, y, card_w, card_h);
    let pad = 26.0;
    let iw = card_w - pad * 2.0;

    let close_btn = Rect::new(card.right() - pad - 28.0, card.y + 20.0, 28.0, 28.0);
    let tab_gap = 6.0;
    let tab_w = (iw - tab_gap * 4.0) / 5.0;
    let tab_y = card.y + 70.0;
    let tabs = [
        Rect::new(x + pad, tab_y, tab_w, 28.0),
        Rect::new(x + pad + (tab_w + tab_gap) * 1.0, tab_y, tab_w, 28.0),
        Rect::new(x + pad + (tab_w + tab_gap) * 2.0, tab_y, tab_w, 28.0),
        Rect::new(x + pad + (tab_w + tab_gap) * 3.0, tab_y, tab_w, 28.0),
        Rect::new(x + pad + (tab_w + tab_gap) * 4.0, tab_y, tab_w, 28.0),
    ];

    let canvas_h = (card_h - 348.0).clamp(124.0, 168.0);
    let canvas_box = Rect::new(x + pad, card.y + 108.0, iw, canvas_h);
    let by = card.bottom() - 48.0;
    let tip_box = Rect::new(x + pad, by - 56.0, iw, 42.0);
    let prev_btn = Rect::new(x + pad, by, 76.0, 32.0);
    let next_btn = Rect::new(prev_btn.right() + 8.0, by, 76.0, 32.0);
    let got_it_btn = Rect::new(card.right() - pad - 108.0, by - 1.0, 108.0, 34.0);
    GuideModalLayout {
        card,
        close_btn,
        tabs,
        canvas_box,
        tip_box,
        prev_btn,
        next_btn,
        got_it_btn,
    }
}

pub fn guide_modal_hit(x: f32, y: f32, win_w: f32, win_h: f32) -> i32 {
    let m = guide_modal_layout(win_w, win_h);
    if m.close_btn.contains(x, y) {
        return 10;
    }
    if m.prev_btn.contains(x, y) {
        return 11;
    }
    if m.next_btn.contains(x, y) {
        return 12;
    }
    if m.got_it_btn.contains(x, y) {
        return 13;
    }
    for (i, tab) in m.tabs.iter().enumerate() {
        if tab.contains(x, y) {
            return (i as i32) + 1;
        }
    }
    if m.card.contains(x, y) {
        0
    } else {
        -1
    }
}

fn draw_arc_ring(
    c: &mut Canvas,
    center: (f32, f32),
    radius: f32,
    angles: (f32, f32),
    segments: usize,
    stroke: (u32, f32, f32),
) {
    let (cx, cy) = center;
    let (start_ang, sweep_ang) = angles;
    let (rgb, alpha, width) = stroke;
    let steps = segments.max(2);
    for i in 0..steps {
        let a0 = start_ang + sweep_ang * (i as f32 / steps as f32);
        let a1 = start_ang + sweep_ang * ((i + 1) as f32 / steps as f32);
        c.line_rgba(
            cx + radius * a0.cos(),
            cy + radius * a0.sin(),
            cx + radius * a1.cos(),
            cy + radius * a1.sin(),
            rgb,
            alpha,
            width,
        );
    }
}

fn draw_cursor_pointer(c: &mut Canvas, x: f32, y: f32, s: f32, alpha: f32) {
    let pts = [
        (x, y),
        (x, y + 12.0 * s),
        (x + 3.2 * s, y + 9.2 * s),
        (x + 5.6 * s, y + 13.5 * s),
        (x + 7.4 * s, y + 12.6 * s),
        (x + 5.0 * s, y + 8.3 * s),
        (x + 8.8 * s, y + 8.2 * s),
    ];
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        c.line_rgba(a.0, a.1, b.0, b.1, WHITE, alpha, 1.35);
    }
    c.dot_rgba(x + 1.0, y + 1.0, 1.3, WHITE, alpha);
}

fn draw_guide_motion_stage(c: &mut Canvas, r: Rect, t: f32, auto_opt: bool) {
    let cy = r.y + r.h * 0.5;
    let cx = r.x + r.w * 0.5;
    let src_w = 136.0;
    let src_h = 84.0;
    let src = Rect::new(r.x + 28.0, cy - src_h * 0.5 - 6.0, src_w, src_h);
    let dst = Rect::new(r.right() - 28.0 - src_w, cy - src_h * 0.5 - 6.0, src_w, src_h);

    // Subtle track connecting source -> aperture -> output
    let track_y = src.y + src.h * 0.5;
    c.line_rgba(src.right() + 6.0, track_y, dst.x - 6.0, track_y, WHITE, 0.16, 1.2);
    let packet_count = 4;
    for i in 0..packet_count {
        let p = ((t * 0.58) + i as f32 / packet_count as f32).fract();
        let px = (src.right() + 10.0) + p * ((dst.x - 10.0) - (src.right() + 10.0));
        let alpha = (p * PI).sin().clamp(0.0, 1.0) * 0.88;
        c.dot_rgba(px, track_y, if auto_opt && p > 0.5 { 2.4 } else { 3.2 }, WHITE, alpha);
    }

    // Source tile: 4K 60fps high-load media
    c.fill_rgba(src, 0x161616, 0.90, 11.0);
    c.border_rgba(src, WHITE, 0.24, 1.0, 11.0);
    c.clip(src);
    for k in 0..5 {
        let sy = src.y + ((t * 26.0 + k as f32 * 18.0) % (src.h + 8.0)) - 4.0;
        c.line_rgba(src.x + 8.0, sy, src.right() - 8.0, sy, WHITE, 0.08, 1.0);
    }
    c.unclip();
    c.label_rgba("SOURCE", Rect::new(src.x, src.y + 14.0, src.w, 12.0), 8.2, WHITE, 0.45, true, true);
    c.label("4K · 60 FPS", Rect::new(src.x, src.y + 30.0, src.w, 20.0), 12.5, WHITE, true, true);
    c.label_rgba("Heavy original", Rect::new(src.x, src.y + 52.0, src.w, 14.0), 9.0, WHITE, 0.50, false, true);

    // Center aperture lens: rotating AUTO-OPT or dashed RAW PASS
    let lr = 30.0;
    c.fill_rgba(Rect::new(cx - lr, track_y - lr, lr * 2.0, lr * 2.0), 0x0D0D0D, 0.96, lr);
    if auto_opt {
        for seg in 0..3 {
            let a0 = t * 1.4 + seg as f32 * (TAU / 3.0);
            draw_arc_ring(c, (cx, track_y), lr, (a0, 1.45), 10, (WHITE, 0.85, 1.8));
        }
        draw_arc_ring(c, (cx, track_y), lr - 6.0, (-t * 2.0, TAU * 0.72), 20, (WHITE, 0.28, 1.0));
        c.label("AUTO", Rect::new(cx - 26.0, track_y - 11.0, 52.0, 12.0), 8.0, WHITE, true, true);
        c.label_rgba("OPT ON", Rect::new(cx - 26.0, track_y + 1.0, 52.0, 11.0), 7.6, WHITE, 0.70, true, true);
    } else {
        for seg in 0..8 {
            let a0 = seg as f32 * (TAU / 8.0);
            draw_arc_ring(c, (cx, track_y), lr, (a0, 0.36), 4, (WHITE, 0.34, 1.2));
        }
        c.label_rgba("RAW", Rect::new(cx - 26.0, track_y - 11.0, 52.0, 12.0), 8.0, WHITE, 0.85, true, true);
        c.label_rgba("PASS", Rect::new(cx - 26.0, track_y + 1.0, 52.0, 11.0), 7.6, WHITE, 0.50, true, true);
    }

    // Output desktop tile
    c.fill_rgba(dst, 0x161616, 0.90, 11.0);
    c.border_rgba(dst, WHITE, if auto_opt { 0.42 } else { 0.22 }, 1.1, 11.0);
    c.catchlight_bar(dst, 0.16, 0.34);
    c.label_rgba("APPLIED", Rect::new(dst.x, dst.y + 14.0, dst.w, 12.0), 8.2, WHITE, 0.45, true, true);
    if auto_opt {
        c.label("1080p · 30 FPS", Rect::new(dst.x, dst.y + 30.0, dst.w, 20.0), 12.0, WHITE, true, true);
        c.label_rgba("Tuned copy · crisp", Rect::new(dst.x, dst.y + 52.0, dst.w, 14.0), 9.0, WHITE, 0.62, false, true);
    } else {
        c.label("ORIGINAL", Rect::new(dst.x, dst.y + 30.0, dst.w, 20.0), 12.0, WHITE, true, true);
        c.label_rgba("Untouched source", Rect::new(dst.x, dst.y + 52.0, dst.w, 14.0), 9.0, WHITE, 0.52, false, true);
    }

    // Bottom GPU / RAM load comparison bars
    let bar_y = dst.bottom() + 20.0;
    let bar_w = 136.0;
    let osc = 0.04 * (t * 2.2).sin();
    let (gpu_frac, ram_frac) = if auto_opt {
        ((0.26 + osc).clamp(0.12, 0.4), (0.22 - osc * 0.5).clamp(0.12, 0.4))
    } else {
        ((0.76 + osc).clamp(0.6, 0.9), (0.68 - osc * 0.5).clamp(0.5, 0.85))
    };
    let gx = dst.x;
    c.label_rgba("GPU", Rect::new(gx - 30.0, bar_y - 6.0, 26.0, 12.0), 8.0, WHITE, 0.55, true, false);
    c.fill_rgba(Rect::new(gx, bar_y - 2.0, bar_w, 5.0), WHITE, 0.12, 2.5);
    c.fill_rgba(Rect::new(gx, bar_y - 2.0, bar_w * gpu_frac, 5.0), WHITE, if auto_opt { 0.85 } else { 0.58 }, 2.5);

    let ry = bar_y + 14.0;
    c.label_rgba("RAM", Rect::new(gx - 30.0, ry - 6.0, 26.0, 12.0), 8.0, WHITE, 0.55, true, false);
    c.fill_rgba(Rect::new(gx, ry - 2.0, bar_w, 5.0), WHITE, 0.12, 2.5);
    c.fill_rgba(Rect::new(gx, ry - 2.0, bar_w * ram_frac, 5.0), WHITE, if auto_opt { 0.85 } else { 0.58 }, 2.5);

    let badge_text = if auto_opt {
        "LOW GPU & RAM · ACTIVE"
    } else {
        "HIGHER LOAD · UNTOUCHED FILE"
    };
    c.label_rgba(
        badge_text,
        Rect::new(r.x + 28.0, bar_y - 2.0, 230.0, 18.0),
        8.6,
        WHITE,
        if auto_opt { 0.72 } else { 0.52 },
        true,
        false,
    );
}

fn draw_guide_motion_playlists(c: &mut Canvas, r: Rect, t: f32) {
    let cx = r.x + r.w * 0.5 - 24.0;
    let cy = r.y + r.h * 0.5 - 6.0;
    let cycle = (t * 0.36).rem_euclid(3.0);
    let labels = ["SCENE A", "SCENE B", "SCENE C"];
    let mut order: Vec<(f32, usize, f32, f32, f32)> = Vec::with_capacity(3);
    for (idx, _) in labels.iter().enumerate() {
        let phase = (idx as f32 - cycle) * (TAU / 3.0);
        let depth = phase.cos(); // -1 back .. +1 front
        let x_off = phase.sin() * 142.0;
        let y_off = (1.0 - depth) * 8.0;
        order.push((depth, idx, x_off, y_off, 0.76 + 0.24 * ((depth + 1.0) * 0.5)));
    }
    order.sort_by(|a, b| a.0.total_cmp(&b.0));

    for (depth, idx, xo, yo, scale) in order {
        let cw = 132.0 * scale;
        let ch = 78.0 * scale;
        let card = Rect::new(cx + xo - cw * 0.5, cy + yo - ch * 0.5, cw, ch);
        let front = depth > 0.6;
        c.fill_rgba(card, if front { 0x1A1A1A } else { 0x101010 }, if front { 0.96 } else { 0.78 }, 11.0);
        c.border_rgba(card, WHITE, if front { 0.62 } else { 0.18 }, if front { 1.3 } else { 1.0 }, 11.0);
        if front {
            c.catchlight_bar(card, 0.18, 0.42);
            // Tiny animated scanline inside active frame
            let wy = card.y + card.h * 0.48;
            for k in 0..7 {
                let bx = card.x + 24.0 + k as f32 * 13.5;
                let bh = 6.0 + 10.0 * (0.5 + 0.5 * (t * 3.0 + k as f32 * 0.7).sin());
                c.line_rgba(bx, wy + 12.0 - bh, bx, wy + 12.0, WHITE, 0.70, 2.2);
            }
        }
        c.label_rgba(
            labels[idx],
            Rect::new(card.x, card.y + 10.0, card.w, 14.0),
            8.4 * scale,
            WHITE,
            if front { 0.92 } else { 0.42 },
            true,
            true,
        );
    }

    // Rotating timer progress ring on right & "1 scene in RAM" pill at bottom
    let tx = r.right() - 48.0;
    let ty = cy;
    draw_arc_ring(c, (tx, ty), 19.0, (0.0, TAU), 24, (WHITE, 0.14, 1.8));
    draw_arc_ring(c, (tx, ty), 19.0, (-PI * 0.5, TAU * cycle.fract()), 24, (WHITE, 0.88, 2.0));
    c.label_rgba("NEXT", Rect::new(tx - 19.0, ty - 7.0, 38.0, 14.0), 7.2, WHITE, 0.72, true, true);

    let pill = Rect::new(cx - 86.0, r.bottom() - 32.0, 172.0, 21.0);
    c.fill_rgba(pill, WHITE, 0.08, 10.5);
    c.border_rgba(pill, WHITE, 0.22, 1.0, 10.5);
    c.dot_rgba(pill.x + 12.0, pill.y + pill.h * 0.5, 2.4, WHITE, 0.9);
    c.label_rgba("1 active scene in RAM", Rect::new(pill.x + 18.0, pill.y, pill.w - 22.0, pill.h), 8.6, WHITE, 0.86, true, true);
}

fn draw_guide_motion_desktop(c: &mut Canvas, r: Rect, t: f32) {
    let cx = r.x + r.w * 0.5;
    let desktop = Rect::new(r.x + 48.0, r.y + 14.0, r.w - 96.0, r.h - 28.0);
    c.fill_rgba(desktop, 0x0C0C0C, 0.94, 12.0);
    c.border_rgba(desktop, WHITE, 0.18, 1.0, 12.0);

    // Breathing Dynamic Island with animated 5-bar EQ
    let expand = 0.5 + 0.5 * (t * 1.4).sin();
    let iw = 104.0 + expand * 96.0;
    let ih = 20.0 + expand * 16.0;
    let island = Rect::new(cx - iw * 0.5, desktop.y + 8.0, iw, ih);
    c.fill_rgba(island, PURE_BLACK, 0.96, ih * 0.5);
    c.border_rgba(island, WHITE, 0.28 + 0.20 * expand, 1.0, ih * 0.5);
    let eq_x = island.right() - 34.0;
    let eq_mid = island.y + island.h * 0.5;
    for b in 0..5 {
        let h = 4.0 + (8.0 + 4.0 * expand) * (0.5 + 0.5 * (t * 6.5 + b as f32 * 0.95).sin());
        let bx = eq_x + b as f32 * 4.6;
        c.line_rgba(bx, eq_mid - h * 0.5, bx, eq_mid + h * 0.5, WHITE, 0.90, 2.0);
    }
    if expand > 0.35 {
        c.label_rgba(
            "Dynamic Island · Live EQ",
            Rect::new(island.x + 12.0, island.y, island.w - 52.0, island.h),
            8.0,
            WHITE,
            (expand - 0.25).clamp(0.0, 0.85),
            true,
            false,
        );
    }

    // Floating glass taskbar + centered Start pill at bottom
    let tb = Rect::new(cx - 110.0, desktop.bottom() - 26.0, 220.0, 18.0);
    c.fill_rgba(tb, WHITE, 0.08, 9.0);
    c.border_rgba(tb, WHITE, 0.22, 0.9, 9.0);
    for i in 0..7 {
        let sx = tb.x + 26.0 + i as f32 * 28.0;
        let is_start = i == 3;
        c.fill_rgba(
            Rect::new(sx - 5.0, tb.y + 4.0, 10.0, 10.0),
            WHITE,
            if is_start { 0.86 } else { 0.36 },
            2.5,
        );
    }

    // Animated cursor tracing figure-8 with expanding click ripple
    let px = cx + (t * 1.15).sin() * 96.0;
    let py = desktop.y + desktop.h * 0.56 + (t * 2.3).sin() * 20.0;
    let ripple_p = (t * 0.85).fract();
    c.circle_rgba(px, py, 5.0 + ripple_p * 26.0, WHITE, (1.0 - ripple_p) * 0.48, 1.1);
    draw_cursor_pointer(c, px, py, 1.0, 0.95);
}

fn draw_guide_motion_widgets(c: &mut Canvas, r: Rect, t: f32) {
    // Subtle desktop alignment dot grid
    let cols = 15;
    let rows = 6;
    for row in 0..rows {
        for col in 0..cols {
            let gx = r.x + 28.0 + col as f32 * ((r.w - 56.0) / (cols - 1) as f32);
            let gy = r.y + 20.0 + row as f32 * ((r.h - 40.0) / (rows - 1) as f32);
            c.dot_rgba(gx, gy, 1.0, WHITE, 0.14);
        }
    }

    let snap = ((0.5 + 0.5 * (t * 1.35).sin()).powi(2)).clamp(0.0, 1.0);
    let cy = r.y + r.h * 0.5;
    let card_h = 84.0;

    // 1. Clock widget card (ticking seconds hand)
    let c_x = r.x + 44.0 + (1.0 - snap) * -8.0;
    let c_y = cy - card_h * 0.5 + (1.0 - snap) * -8.0;
    let clock = Rect::new(c_x, c_y, 134.0, card_h);
    c.fill_rgba(clock, 0x161616, 0.92, 12.0);
    c.border_rgba(clock, WHITE, 0.24 + 0.30 * snap, 1.0, 12.0);
    let ccx = clock.x + 40.0;
    let ccy = clock.y + clock.h * 0.5;
    draw_arc_ring(c, (ccx, ccy), 22.0, (0.0, TAU), 24, (WHITE, 0.34, 1.2));
    let sec_ang = -PI * 0.5 + t * 1.8;
    c.line_rgba(ccx, ccy, ccx + 16.0 * sec_ang.cos(), ccy + 16.0 * sec_ang.sin(), WHITE, 0.94, 1.5);
    c.line_rgba(ccx, ccy, ccx + 10.0, ccy - 4.0, WHITE, 0.62, 1.8);
    c.dot_rgba(ccx, ccy, 2.2, WHITE, 0.96);
    c.label("CLOCK", Rect::new(clock.x + 70.0, clock.y + 26.0, 56.0, 14.0), 8.2, WHITE, true, false);
    c.label_rgba("Drag anywhere", Rect::new(clock.x + 70.0, clock.y + 42.0, 58.0, 14.0), 7.8, WHITE, 0.50, false, false);

    // 2. Audio EQ widget card
    let eq = Rect::new(r.x + (r.w - 134.0) * 0.5, cy - card_h * 0.5 + (1.0 - snap) * 7.0, 134.0, card_h);
    c.fill_rgba(eq, 0x161616, 0.92, 12.0);
    c.border_rgba(eq, WHITE, 0.24 + 0.30 * snap, 1.0, 12.0);
    for b in 0..7 {
        let bh = 10.0 + 28.0 * (0.5 + 0.5 * (t * 4.5 + b as f32 * 0.85).sin());
        let bx = eq.x + 25.0 + b as f32 * 13.5;
        let by_bot = eq.y + 52.0;
        c.line_rgba(bx, by_bot - bh, bx, by_bot, WHITE, 0.86, 3.0);
    }
    c.label_rgba("AUDIO SPECTRUM", Rect::new(eq.x, eq.bottom() - 22.0, eq.w, 14.0), 7.8, WHITE, 0.62, true, true);

    // 3. CPU Ring widget card
    let cpu = Rect::new(r.right() - 44.0 - 134.0 + (1.0 - snap) * 8.0, cy - card_h * 0.5 + (1.0 - snap) * -6.0, 134.0, card_h);
    c.fill_rgba(cpu, 0x161616, 0.92, 12.0);
    c.border_rgba(cpu, WHITE, 0.24 + 0.30 * snap, 1.0, 12.0);
    let ucx = cpu.x + 40.0;
    let ucy = cpu.y + cpu.h * 0.5;
    let load = 0.22 + 0.14 * (0.5 + 0.5 * (t * 1.1).sin());
    draw_arc_ring(c, (ucx, ucy), 22.0, (0.0, TAU), 24, (WHITE, 0.15, 3.0));
    draw_arc_ring(c, (ucx, ucy), 22.0, (-PI * 0.5, TAU * load), 20, (WHITE, 0.92, 3.2));
    c.label("CPU", Rect::new(ucx - 16.0, ucy - 7.0, 32.0, 14.0), 7.8, WHITE, true, true);
    c.label("SYSTEM", Rect::new(cpu.x + 70.0, cpu.y + 26.0, 56.0, 14.0), 8.2, WHITE, true, false);
    c.label_rgba("Snaps to grid", Rect::new(cpu.x + 70.0, cpu.y + 42.0, 58.0, 14.0), 7.8, WHITE, 0.50, false, false);

    // Crisp snap alignment corner brackets on center widget when snapped
    if snap > 0.55 {
        let a = ((snap - 0.55) / 0.45) * 0.72;
        let p = 5.0;
        let l = 9.0;
        c.line_rgba(eq.x - p, eq.y - p, eq.x - p + l, eq.y - p, WHITE, a, 1.2);
        c.line_rgba(eq.x - p, eq.y - p, eq.x - p, eq.y - p + l, WHITE, a, 1.2);
        c.line_rgba(eq.right() + p, eq.bottom() + p, eq.right() + p - l, eq.bottom() + p, WHITE, a, 1.2);
        c.line_rgba(eq.right() + p, eq.bottom() + p, eq.right() + p, eq.bottom() + p - l, WHITE, a, 1.2);
    }
}

fn draw_guide_motion_prefs(c: &mut Canvas, r: Rect, t: f32) {
    let desktop = Rect::new(r.x + 48.0, r.y + 18.0, r.w - 96.0, r.h - 36.0);
    c.fill_rgba(desktop, 0x0C0C0C, 0.94, 12.0);
    c.border_rgba(desktop, WHITE, 0.18, 1.0, 12.0);

    // Fullscreen window slides in and out on a smooth 6s cycle
    let cyc = (t / 6.0).fract();
    let slide = if cyc < 0.25 {
        0.0
    } else if cyc < 0.40 {
        (cyc - 0.25) / 0.15
    } else if cyc < 0.75 {
        1.0
    } else if cyc < 0.90 {
        1.0 - (cyc - 0.75) / 0.15
    } else {
        0.0
    };
    let smooth = slide * slide * (3.0 - 2.0 * slide);
    let paused = smooth > 0.65;

    // Animated sinusoidal wallpaper waves (freeze cleanly when paused)
    c.clip(desktop);
    let wave_t = if paused { 0.0 } else { t * 3.0 };
    for line_idx in 0..4 {
        let base_y = desktop.y + 42.0 + line_idx as f32 * 20.0;
        let steps = 28;
        let amp = if paused { 3.0 } else { 9.0 };
        let alpha = if paused { 0.12 } else { 0.36 + line_idx as f32 * 0.08 };
        for s in 0..steps {
            let f0 = s as f32 / steps as f32;
            let f1 = (s + 1) as f32 / steps as f32;
            let x0 = desktop.x + 12.0 + f0 * (desktop.w - 24.0);
            let x1 = desktop.x + 12.0 + f1 * (desktop.w - 24.0);
            let y0 = base_y + (f0 * TAU * 1.5 + wave_t + line_idx as f32 * 0.8).sin() * amp;
            let y1 = base_y + (f1 * TAU * 1.5 + wave_t + line_idx as f32 * 0.8).sin() * amp;
            c.line_rgba(x0, y0, x1, y1, WHITE, alpha, 1.4);
        }
    }

    // Sliding fullscreen app/game panel
    if smooth > 0.02 {
        let fw = desktop.w * smooth;
        let fs = Rect::new(desktop.right() - fw, desktop.y + 4.0, fw - 4.0, desktop.h - 8.0);
        c.fill_rgba(fs, 0x1A1A1A, 0.94, 9.0);
        c.border_rgba(fs, WHITE, 0.42, 1.0, 9.0);
        if fw > 160.0 {
            c.label(
                "FULLSCREEN GAME / APP",
                Rect::new(fs.x + 12.0, fs.y + 32.0, fs.w - 24.0, 18.0),
                11.0,
                WHITE,
                true,
                true,
            );
            c.label_rgba(
                "Wallpaper automatically pauses in background",
                Rect::new(fs.x + 12.0, fs.y + 54.0, fs.w - 24.0, 16.0),
                9.0,
                WHITE,
                0.56,
                false,
                true,
            );
        }
    }
    c.unclip();

    // Status pill at bottom center
    let pill = Rect::new(desktop.x + (desktop.w - 196.0) * 0.5, desktop.bottom() - 28.0, 196.0, 20.0);
    c.fill_rgba(pill, if paused { WHITE } else { 0x181818 }, if paused { 0.96 } else { 0.88 }, 10.0);
    c.border_rgba(pill, WHITE, 0.35, 1.0, 10.0);
    c.label_rgba(
        if paused { "0% GPU · AUTO-PAUSED" } else { "LIVE WALLPAPER · RUNNING" },
        pill,
        8.4,
        if paused { INK_DARK } else { WHITE },
        1.0,
        true,
        true,
    );
}

pub fn guide_modal(c: &mut Canvas, win_w: f32, win_h: f32, state: &GuideModalState) {
    let m = guide_modal_layout(win_w, win_h);
    let tab = state.active_tab.clamp(0, 4);
    c.offset(0.0, 0.0);
    c.fill_rgba(Rect::new(0.0, 0.0, win_w, win_h), PURE_BLACK, 0.68, 0.0);
    c.fill_vertical(m.card, 18.0, (0x161616, 0.97), (0x080808, 0.98));
    c.border_rgba(m.card, WHITE, 0.22, 1.1, 18.0);
    c.catchlight_bar(m.card, 0.14, 0.45);

    let px = m.card.x + 26.0;
    let cw = m.card.w - 52.0;
    eyebrow(c, "INTERACTIVE STUDIO GUIDE", Rect::new(px, m.card.y + 18.0, cw - 40.0, 13.0));
    let titles = [
        "Stage · Wallpapers & Auto-Optimize",
        "Playlists · Rotating Collections",
        "Desktop Studio · Shell, Island & Cursors",
        "Widgets · Calm Desktop Overlays",
        "Preferences · Smart Pause & Profiles",
    ];
    c.label(titles[tab as usize], Rect::new(px, m.card.y + 34.0, cw - 40.0, 26.0), 17.5, WHITE, true, false);

    // Close button
    c.fill_rgba(m.close_btn, WHITE, if state.hover_hit == 10 { 0.16 } else { 0.05 }, 14.0);
    c.label("×", m.close_btn, 15.0, WHITE, false, true);

    // Section tabs
    let tab_labels = ["Stage", "Playlists", "Desktop", "Widgets", "Preferences"];
    for (i, rect) in m.tabs.iter().enumerate() {
        let active = i as i32 == tab;
        let hover = state.hover_hit == (i as i32 + 1);
        if active {
            c.fill(rect.to_owned(), WHITE, 8.0);
            c.label(tab_labels[i], *rect, 10.2, INK_DARK, true, true);
        } else {
            c.fill_rgba(*rect, WHITE, if hover { 0.12 } else { 0.05 }, 8.0);
            c.border_rgba(*rect, WHITE, if hover { 0.26 } else { 0.10 }, 1.0, 8.0);
            c.label_rgba(tab_labels[i], *rect, 10.2, WHITE, if hover { 0.94 } else { 0.66 }, false, true);
        }
    }

    // Animated monochrome motion-graphic viewport
    c.fill_vertical(m.canvas_box, 14.0, (0x0E0E0E, 0.98), (0x060606, 0.99));
    c.border_rgba(m.canvas_box, WHITE, 0.16, 1.0, 14.0);
    c.clip(m.canvas_box);
    match tab {
        0 => draw_guide_motion_stage(c, m.canvas_box, state.time_sec, state.auto_optimize),
        1 => draw_guide_motion_playlists(c, m.canvas_box, state.time_sec),
        2 => draw_guide_motion_desktop(c, m.canvas_box, state.time_sec),
        3 => draw_guide_motion_widgets(c, m.canvas_box, state.time_sec),
        _ => draw_guide_motion_prefs(c, m.canvas_box, state.time_sec),
    }
    c.unclip();

    // Section explanation & bullets
    let (purpose, bullets, tip) = match tab {
        0 => (
            "Preview, tune, and apply video, GIF, image, or YouTube/web wallpapers to any monitor.",
            [
                "Add files or paste a YouTube/web link, pick your target monitor, and hit Apply.",
                "Use Auto-Optimize beside Apply to tune heavy clips to 1080p · 30 FPS automatically.",
                "Turn Auto-Optimize OFF to apply the exact untouched original file with zero changes.",
            ],
            "Pro Tip: Use 1080p · 30 FPS videos — or keep Auto-Optimize checked beside Apply — for much lower GPU & RAM usage.",
        ),
        1 => (
            "Group wallpapers into rotating playlists that switch smoothly on your schedule.",
            [
                "Create a playlist, add scenes from your Library, and set a rotation interval.",
                "Enable Shuffle or Loop and start playback directly from the transport bar.",
                "Combine playlists with day/night schedules to refresh your desk automatically.",
            ],
            "Pro Tip: Rotating playlists keep only 1 active wallpaper decoded in RAM at a time — safe even on older PCs.",
        ),
        2 => (
            "Customize every Windows shell surface in one unified live-preview studio.",
            [
                "Style your Taskbar, Windows 11 Start Menu, and left-side live hardware stats.",
                "Tune the breathing Dynamic Island hub, Lock Screen standby, and App Wheel.",
                "Choose from 8 animated custom cursor packs with click ripples and trails.",
            ],
            "Pro Tip: Click Restore in any Desktop tab anytime to return immediately to stock Windows defaults.",
        ),
        3 => (
            "Place lightweight monochrome clocks, audio visualizers, and system cards on your desk.",
            [
                "Browse 54 curated widgets, filter by category, and click + Add to Desktop.",
                "Drag widgets directly on your desktop, tweak scale/opacity, or Lock All positions.",
                "Save & link custom widget sets directly to individual wallpapers.",
            ],
            "Pro Tip: Clear surfaces and fewer high-rate widgets keep background GPU usage near zero on laptops.",
        ),
        _ => (
            "Control smart performance profiles, fullscreen pausing, hotkeys, and automation.",
            [
                "Pick Auto, Eco, or Cinema profiles to balance smoothness and battery life.",
                "Pause automatically during fullscreen games or apps listed in your rules.",
                "Assign Day & Night wallpapers and global keyboard shortcuts for instant control.",
            ],
            "Pro Tip: Auto-pause drops live wallpaper GPU usage to 0% whenever a fullscreen game or app takes focus.",
        ),
    };

    let y0 = m.canvas_box.bottom() + 10.0;
    eyebrow(c, "WHAT THIS SECTION IS FOR", Rect::new(px, y0, cw, 12.0));
    c.label_rgba(purpose, Rect::new(px, y0 + 14.0, cw, 19.0), 10.8, WHITE, 0.88, false, false);
    eyebrow(c, "WHAT YOU CAN DO", Rect::new(px, y0 + 38.0, cw, 12.0));
    for (i, line) in bullets.iter().enumerate() {
        let ly = y0 + 53.0 + i as f32 * 20.5;
        c.dot_rgba(px + 4.0, ly + 8.5, 2.0, WHITE, 0.68);
        c.label_rgba(line, Rect::new(px + 14.0, ly, cw - 14.0, 18.0), 10.0, WHITE, 0.72, false, false);
    }

    // Highlighted monochrome Pro Performance Tip callout
    c.fill_rgba(m.tip_box, WHITE, 0.065, 10.0);
    c.border_rgba(m.tip_box, WHITE, 0.16, 1.0, 10.0);
    c.fill_rgba(Rect::new(m.tip_box.x, m.tip_box.y + 8.0, 3.0, m.tip_box.h - 16.0), WHITE, 0.90, 1.5);
    c.label_rgba(
        tip,
        Rect::new(m.tip_box.x + 14.0, m.tip_box.y, m.tip_box.w - 24.0, m.tip_box.h),
        9.6,
        WHITE,
        0.92,
        true,
        false,
    );

    // Footer controls
    c.fill_rgba(m.prev_btn, WHITE, if state.hover_hit == 11 { 0.14 } else { 0.06 }, 9.0);
    c.label("‹ Prev", m.prev_btn, 10.2, TEXT, false, true);
    c.fill_rgba(m.next_btn, WHITE, if state.hover_hit == 12 { 0.14 } else { 0.06 }, 9.0);
    c.label("Next ›", m.next_btn, 10.2, TEXT, false, true);
    c.label_rgba(
        &format!("{} / 5", tab + 1),
        Rect::new(m.next_btn.right() + 8.0, m.prev_btn.y, (m.got_it_btn.x - m.next_btn.right() - 16.0).max(40.0), m.prev_btn.h),
        9.8,
        WHITE,
        0.44,
        false,
        true,
    );
    c.fill_rgba(
        m.got_it_btn,
        WHITE,
        if state.pressed_hit == 13 { 0.84 } else if state.hover_hit == 13 { 0.94 } else { 0.98 },
        9.0,
    );
    c.label("Got it", m.got_it_btn, 10.8, INK_DARK, true, true);
}

pub fn setup_modal(c: &mut Canvas, win_w: f32, win_h: f32, state: &SetupModalState) {
    let m = setup_modal_layout(win_w, win_h);
    c.offset(0.0, 0.0);
    c.fill_rgba(Rect::new(0.0, 0.0, win_w, win_h), PURE_BLACK, 0.82, 0.0);
    c.fill_vertical(m.card, 18.0, (0x161616, 0.99), (0x070707, 0.99));
    c.border_rgba(m.card, WHITE, 0.22, 1.1, 18.0);
    c.catchlight_bar(m.card, 0.14, 0.45);

    let pad_x = m.card.x + 28.0;
    let cw = m.card.w - 56.0;
    eyebrow(c, "RECOMMENDED SETUP", Rect::new(pad_x, m.card.y + 20.0, cw, 14.0));
    c.label("Choose your defaults", Rect::new(pad_x, m.card.y + 36.0, cw, 28.0), 19.0, WHITE, true, false);
    whisper_divider(c, pad_x, m.row_taskbar.y - 4.0, pad_x + cw);

    let rows = [
        (1, m.row_taskbar, "Auto-apply Taskbar styling", "Transparent monochrome bar styling on Windows 10 & 11", state.apply_taskbar, true),
        (2, m.row_start_menu, "Auto-apply Start Menu styling", if state.is_win11 { "Compact frosted monochrome Start Menu on Windows 11" } else { "Windows 11 only — safely skipped on Windows 10" }, state.apply_start_menu && state.is_win11, state.is_win11),
        (3, m.row_auto_opt, "Automatic wallpaper optimization", "Optimize high-res videos on Apply; off always plays originals", state.auto_optimize_wallpapers, true),
    ];
    for (idx, rect, title, sub, on, enabled) in rows {
        if enabled && state.hover_hit == idx {
            c.fill_rgba(rect, WHITE, 0.045, 8.0);
        }
        let text_w = rect.w - 54.0;
        c.label(title, Rect::new(rect.x + 6.0, rect.y + 9.0, text_w, 18.0), 12.5, if enabled { TEXT } else { MUTED }, true, false);
        c.label_rgba(sub, Rect::new(rect.x + 6.0, rect.y + 28.0, text_w, 16.0), 10.5, WHITE, 0.44, false, false);
        draw_mono_switch(c, rect.right() - 6.0, rect.y + rect.h * 0.5, on, enabled);
        whisper_divider(c, rect.x, rect.bottom(), rect.right());
    }

    c.fill_vertical(m.apply, 10.0, (if state.pressed_hit == 4 { WHITE_PRESS } else { WHITE }, 1.0), (if state.pressed_hit == 4 { WHITE_PRESS } else { WHITE_HI }, 1.0));
    c.label("Apply & Continue", m.apply, 12.5, INK_DARK, true, true);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateInstallState {
    Idle,
    Downloading { downloaded: u64, total: u64 },
    Verifying,
    Launching,
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UpdateModalLayout {
    pub card: Rect,
    pub close: Rect,
    pub download: Rect,
    pub later: Rect,
    pub progress: Rect,
}

pub fn update_modal_layout_for(win_w: f32, win_h: f32, has_installer: bool) -> UpdateModalLayout {
    let card_w = (win_w - 48.0).clamp(380.0, 588.0);
    let card_h = (win_h - 48.0).clamp(320.0, 444.0);
    let x = ((win_w - card_w) * 0.5).max(16.0);
    let y = ((win_h - card_h) * 0.5).max(16.0);
    let card = Rect::new(x, y, card_w, card_h);
    let close = Rect::new(card.right() - 42.0, card.y + 14.0, 28.0, 28.0);
    let btn_y = card.bottom() - 54.0;
    let progress = Rect::new(card.x + 24.0, btn_y - 38.0, card_w - 48.0, 26.0);
    if has_installer {
        let dl_w = 186.0_f32.min((card_w - 64.0) * 0.54);
        let rel_w = 136.0_f32.min((card_w - 64.0) - dl_w - 10.0);
        let download = Rect::new(card.right() - 22.0 - dl_w, btn_y, dl_w, 34.0);
        let later = Rect::new(download.x - 10.0 - rel_w, btn_y, rel_w, 34.0);
        UpdateModalLayout { card, close, download, later, progress }
    } else {
        let rel_w = 176.0_f32.min(card_w - 48.0);
        let later = Rect::new(card.right() - 22.0 - rel_w, btn_y, rel_w, 34.0);
        UpdateModalLayout { card, close, download: Rect::default(), later, progress }
    }
}

pub fn update_modal_hit_for(x: f32, y: f32, win_w: f32, win_h: f32, has_installer: bool) -> i32 {
    let m = update_modal_layout_for(win_w, win_h, has_installer);
    if has_installer && m.download.contains(x, y) { 1 }
    else if m.later.contains(x, y) { 2 }
    else if m.close.contains(x, y) { 3 }
    else if m.card.contains(x, y) { 0 }
    else { -1 }
}

pub fn update_modal(
    c: &mut Canvas,
    win_w: f32,
    win_h: f32,
    info: &litewall_core::updates::UpdateInfo,
    install_state: &UpdateInstallState,
    hover_hit: i32,
    pressed_hit: i32,
) {
    let has_installer = !info.installer_url.is_empty();
    let m = update_modal_layout_for(win_w, win_h, has_installer);
    let busy = matches!(
        install_state,
        UpdateInstallState::Downloading { .. }
            | UpdateInstallState::Verifying
            | UpdateInstallState::Launching
    );
    c.offset(0.0, 0.0);
    c.fill_rgba(Rect::new(0.0, 0.0, win_w, win_h), PURE_BLACK, 0.78, 0.0);
    c.fill_vertical(m.card, 18.0, (0x161616, 0.99), (0x070707, 0.99));
    c.border_rgba(m.card, WHITE, 0.24, 1.1, 18.0);
    c.catchlight_bar(m.card, 0.14, 0.48);

    let pad_x = m.card.x + 24.0;
    let content_w = m.card.w - 48.0;
    let short = litewall_core::updates::short_version(&info.version);
    eyebrow(c, "NEW RELEASE AVAILABLE", Rect::new(pad_x, m.card.y + 18.0, content_w - 40.0, 14.0));
    c.label(&format!("Lite Wallpaper {short} is ready"), Rect::new(pad_x, m.card.y + 34.0, content_w - 40.0, 30.0), 19.0, WHITE, true, false);

    c.fill_rgba(m.close, WHITE, if pressed_hit == 3 { 0.14 } else if hover_hit == 3 { 0.09 } else { 0.04 }, 8.0);
    c.label("×", m.close, 15.0, if busy { MUTED } else { TEXT }, false, true);

    let lead = if info.notes.trim().is_empty() {
        "A newer official release of Lite Wallpaper is available on GitHub."
    } else {
        info.notes.trim()
    };
    c.label(lead, Rect::new(pad_x, m.card.y + 70.0, content_w, 40.0), 12.0, TEXT, false, false);

    let div_y = m.card.y + 116.0;
    whisper_divider(c, pad_x, div_y, m.card.right() - 24.0);
    eyebrow(c, "WHAT'S NEW & FIXED", Rect::new(pad_x, div_y + 12.0, content_w, 16.0));

    let footer_div_y = m.card.bottom() - 68.0;
    let show_strip = !has_installer || !matches!(install_state, UpdateInstallState::Idle);
    let list_bottom = if show_strip { m.progress.y - 8.0 } else { footer_div_y - 6.0 };
    let list_top = div_y + 32.0;
    let fallback_detail = ["Download the latest installer or portable build cleanly from GitHub Releases.".to_string()];
    let items: &[String] = if info.details.is_empty() { &fallback_detail } else { &info.details };
    for (idx, item) in items.iter().enumerate() {
        let row_y = list_top + idx as f32 * 25.0;
        if row_y + 22.0 > list_bottom { break; }
        c.fill(Rect::new(pad_x + 2.0, row_y + 8.0, 4.0, 4.0), if idx == 0 { WHITE } else { TEXT2 }, 2.0);
        c.label(item, Rect::new(pad_x + 14.0, row_y, content_w - 14.0, 20.0), 11.2, if idx == 0 { TEXT } else { TEXT2 }, false, false);
    }

    if !has_installer {
        c.fill_rgba(m.progress, WHITE, 0.05, 8.0);
        c.border_rgba(m.progress, WHITE, 0.16, 1.0, 8.0);
        c.label(
            "No automatic installer for this device — use Go to Release to download manually.",
            Rect::new(m.progress.x + 12.0, m.progress.y, m.progress.w - 24.0, m.progress.h),
            10.2,
            TEXT2,
            false,
            true,
        );
    } else {
        match install_state {
            UpdateInstallState::Idle => {}
            UpdateInstallState::Downloading { downloaded, total } => {
                let frac = if *total > 0 { (*downloaded as f32 / *total as f32).clamp(0.0, 1.0) } else { 0.0 };
                let pct = (frac * 100.0).round() as u32;
                let dl_mb = *downloaded as f32 / (1024.0 * 1024.0);
                let txt = if *total > 0 {
                    let tot_mb = *total as f32 / (1024.0 * 1024.0);
                    format!("Downloading {} · {pct}% ({dl_mb:.1} / {tot_mb:.1} MB)", info.installer_name)
                } else {
                    format!("Downloading {} · {dl_mb:.1} MB", info.installer_name)
                };
                c.label(&txt, Rect::new(m.progress.x, m.progress.y - 2.0, m.progress.w, 16.0), 10.2, TEXT, false, false);
                let bar = Rect::new(m.progress.x, m.progress.y + 16.0, m.progress.w, 6.0);
                c.fill_rgba(bar, WHITE, 0.10, 3.0);
                if frac > 0.0 {
                    c.fill(Rect::new(bar.x, bar.y, (bar.w * frac).max(6.0), bar.h), WHITE, 3.0);
                }
            }
            UpdateInstallState::Verifying => {
                c.label("Verifying SHA-256 checksum...", m.progress, 10.5, TEXT, false, false);
            }
            UpdateInstallState::Launching => {
                c.label("Starting verified installer with saved preferences...", m.progress, 10.5, WHITE, true, false);
            }
            UpdateInstallState::Error(msg) => {
                c.fill_rgba(m.progress, WHITE, 0.06, 8.0);
                c.border_rgba(m.progress, WHITE, 0.24, 1.0, 8.0);
                c.label(msg, Rect::new(m.progress.x + 10.0, m.progress.y, m.progress.w - 20.0, m.progress.h), 10.2, TEXT, false, false);
            }
        }
    }

    whisper_divider(c, pad_x, footer_div_y, m.card.right() - 24.0);
    let hint_w = (m.later.x - pad_x - 10.0).max(0.0);
    if hint_w >= 80.0 {
        let hint_txt = if has_installer {
            "SHA-256 verified · Remembers setup choices"
        } else {
            "Opens official GitHub Release"
        };
        c.label_rgba(hint_txt, Rect::new(pad_x, m.later.y, hint_w, m.later.h), 9.8, WHITE, 0.44, false, false);
    }

    if has_installer {
        c.fill_rgba(m.later, WHITE, if pressed_hit == 2 { 0.14 } else if hover_hit == 2 { 0.09 } else { 0.04 }, 8.0);
        c.border_rgba(m.later, WHITE, if hover_hit == 2 { 0.34 } else { 0.14 }, 1.0, 8.0);
        c.label("Go to Release ↗", m.later, 11.2, TEXT, false, true);

        let dl_label = match install_state {
            UpdateInstallState::Downloading { downloaded, total } if *total > 0 => {
                let pct = ((*downloaded as f64 / *total as f64).clamp(0.0, 1.0) * 100.0).round() as u32;
                format!("Downloading {pct}%")
            }
            UpdateInstallState::Downloading { .. } => "Downloading...".to_string(),
            UpdateInstallState::Verifying => "Verifying...".to_string(),
            UpdateInstallState::Launching => "Launching...".to_string(),
            UpdateInstallState::Error(_) => "Retry Install".to_string(),
            UpdateInstallState::Idle => "Download & Install".to_string(),
        };
        if busy {
            c.fill_rgba(m.download, WHITE, 0.14, 8.0);
            c.border_rgba(m.download, WHITE, 0.28, 1.0, 8.0);
            c.label(&dl_label, m.download, 11.2, TEXT, true, true);
        } else {
            c.fill_vertical(m.download, 8.0, (if pressed_hit == 1 { WHITE_PRESS } else { WHITE }, 1.0), (if pressed_hit == 1 { WHITE_PRESS } else { WHITE_HI }, 1.0));
            c.label(&dl_label, m.download, 11.2, INK_DARK, true, true);
        }
    } else {
        c.fill_vertical(m.later, 8.0, (if pressed_hit == 2 { WHITE_PRESS } else { WHITE }, 1.0), (if pressed_hit == 2 { WHITE_PRESS } else { WHITE_HI }, 1.0));
        c.label("Go to Release ↗", m.later, 11.2, INK_DARK, true, true);
    }
}

#[cfg(test)]
mod tests {
    use super::PALETTE;

    #[test]
    fn palette_forbids_purple_violet_and_yellow() {
        for &(name, color) in PALETTE {
            let r = (color >> 16) & 0xFF;
            let g = (color >> 8) & 0xFF;
            let b = color & 0xFF;
            let purple_or_violet = (b > r && b - r > 18) || (r > 60 && b > 60 && g + 30 < r.min(b));
            let yellow = r > 150 && g > 120 && b < 90 && (r as i32 - g as i32).abs() < 80;
            assert!(!purple_or_violet, "{name} (0x{color:06X}) has purple/violet hue");
            assert!(!yellow, "{name} (0x{color:06X}) has yellow hue");
        }
    }

    #[test]
    fn palette_is_strictly_monochrome() {
        for &(name, color) in PALETTE {
            let r = (color >> 16) & 0xFF;
            let g = (color >> 8) & 0xFF;
            let b = color & 0xFF;
            assert!(r == g && g == b, "{name} (0x{color:06X}) is not pure achromatic black & white");
        }
    }

    #[test]
    fn update_modal_layout_fits_and_separates_hit_zones() {
        for &(w, h) in &[(1100.0, 660.0), (1440.0, 860.0)] {
            let m = super::update_modal_layout_for(w, h, true);
            assert!(m.card.x >= 16.0 && m.card.y >= 16.0);
            assert!(m.card.right() <= w - 16.0 && m.card.bottom() <= h - 16.0);
            assert!(m.card.contains(m.download.x + 1.0, m.download.y + 1.0));
            assert!(m.card.contains(m.later.x + 1.0, m.later.y + 1.0));
            assert!(m.card.contains(m.close.x + 1.0, m.close.y + 1.0));
            assert!(m.later.right() < m.download.x);
            assert_eq!(super::update_modal_hit_for(m.download.x + 5.0, m.download.y + 5.0, w, h, true), 1);
            assert_eq!(super::update_modal_hit_for(m.later.x + 5.0, m.later.y + 5.0, w, h, true), 2);
            assert_eq!(super::update_modal_hit_for(m.close.x + 5.0, m.close.y + 5.0, w, h, true), 3);
            assert_eq!(super::update_modal_hit_for(2.0, 2.0, w, h, true), -1);

            let mu = super::update_modal_layout_for(w, h, false);
            assert!(mu.card.contains(mu.later.x + 1.0, mu.later.y + 1.0));
            assert_eq!(super::update_modal_hit_for(mu.later.x + 5.0, mu.later.y + 5.0, w, h, false), 2);
            assert_eq!(super::update_modal_hit_for(mu.close.x + 5.0, mu.close.y + 5.0, w, h, false), 3);
            assert_eq!(super::update_modal_hit_for(mu.card.x + 5.0, mu.card.y + 5.0, w, h, false), 0);
        }
    }

    #[test]
    fn setup_modal_layout_fits_and_separates_hit_zones() {
        for &(w, h) in &[(640.0, 480.0), (1080.0, 790.0), (1440.0, 900.0)] {
            let m = super::setup_modal_layout(w, h);
            assert!(m.card.x >= 16.0 && m.card.y >= 16.0, "{w}x{h}");
            assert!(m.card.right() <= w - 16.0 && m.card.bottom() <= h - 16.0, "{w}x{h}");
            assert!(m.row_taskbar.bottom() < m.row_start_menu.y + 2.0);
            assert!(m.row_start_menu.bottom() < m.row_auto_opt.y + 2.0);
            assert!(m.row_auto_opt.bottom() < m.apply.y);
            assert_eq!(super::setup_modal_hit(m.row_taskbar.x + 8.0, m.row_taskbar.y + 8.0, w, h), 1);
            assert_eq!(super::setup_modal_hit(m.row_start_menu.x + 8.0, m.row_start_menu.y + 8.0, w, h), 2);
            assert_eq!(super::setup_modal_hit(m.row_auto_opt.x + 8.0, m.row_auto_opt.y + 8.0, w, h), 3);
            assert_eq!(super::setup_modal_hit(m.apply.x + 8.0, m.apply.y + 8.0, w, h), 4);
            assert_eq!(super::setup_modal_hit(2.0, 2.0, w, h), -1);
        }
    }

    #[test]
    fn welcome_modal_layout_fits_and_separates_hit_zones() {
        for &(w, h) in &[(640.0, 480.0), (960.0, 720.0), (1080.0, 790.0), (1440.0, 900.0)] {
            let m = super::welcome_modal_layout(w, h);
            assert!(m.card.x >= 16.0 && m.card.y >= 16.0, "{w}x{h}");
            assert!(m.card.right() <= w - 16.0 && m.card.bottom() <= h - 16.0, "{w}x{h}");
            assert!(m.card.contains(m.yt_section.x + 1.0, m.yt_section.y + 1.0));
            assert!(m.card.contains(m.subscribe.x + 1.0, m.subscribe.y + 1.0));
            assert!(m.card.contains(m.discord.x + 1.0, m.discord.y + 1.0));
            assert!(m.card.contains(m.progress.x + 1.0, m.progress.y + 1.0));
            assert!(m.card.contains(m.status.x + 1.0, m.status.y + 1.0));
            assert!(m.yt_section.bottom() < m.discord.y, "{w}x{h}");
            assert!(m.discord.bottom() < m.progress.y, "{w}x{h}");
            assert!(m.subscribe.bottom() < m.yt_section.bottom(), "{w}x{h}");
            assert!(m.progress.bottom() < m.status.y, "{w}x{h}");
            assert_eq!(super::welcome_modal_hit(m.subscribe.x + 5.0, m.subscribe.y + 5.0, w, h), 1);
            assert_eq!(super::welcome_modal_hit(m.discord.x + 5.0, m.discord.y + 5.0, w, h), 2);
            assert_eq!(super::welcome_modal_hit(m.status.x + 5.0, m.status.y + 5.0, w, h), 0);
            assert_eq!(super::welcome_modal_hit(m.card.x + 5.0, m.card.y + 5.0, w, h), 0);
            assert_eq!(super::welcome_modal_hit(2.0, 2.0, w, h), -1);
        }
    }

    fn hash_desktop_preview(v: &super::View) -> u64 {
        let mut dib = litewall_win::widget_render::WidgetDib::new(460, 300).expect("dib");
        let mut canvas = crate::canvas::Canvas::new();
        let bounds = windows::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: 460,
            bottom: 300,
        };
        assert!(canvas.begin(dib.dc, bounds, 96));
        super::desktop_live_preview(&mut canvas, crate::layout::Rect::new(0.0, 0.0, 460.0, 300.0), v);
        assert!(canvas.end());
        let bytes = dib.bytes_mut();
        let mut h = 0xcbf29ce484222325u64;
        for &b in bytes.iter().step_by(7) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }

    #[test]
    fn taskbar_preview_distinguishes_all_styles_and_controls() {
        let mut seen = std::collections::HashSet::new();
        for &(id, _label) in litewall_core::taskbar::UI_TASKBAR_STYLES {
            let mut v = super::View::default();
            v.inspector_tab = crate::layout::DESKTOP_TAB_TASKBAR;
            v.taskbar_style = id.to_string();
            v.tb_opacity = 35;
            let h = hash_desktop_preview(&v);
            assert!(seen.insert(h), "taskbar style '{id}' produced duplicate preview pixels");
        }
        let mut base = super::View::default();
        base.inspector_tab = crate::layout::DESKTOP_TAB_TASKBAR;
        base.taskbar_style = "clear".into();
        base.tb_floating = false;
        base.tb_compact = false;
        base.tb_hide_border = false;
        base.tb_opacity = 10;
        let h_base = hash_desktop_preview(&base);

        let mut floating = base.clone();
        floating.tb_floating = true;
        assert_ne!(h_base, hash_desktop_preview(&floating), "tb_floating had no visual effect");

        let mut compact = base.clone();
        compact.tb_compact = true;
        assert_ne!(h_base, hash_desktop_preview(&compact), "tb_compact had no visual effect");

        let mut no_border = base.clone();
        no_border.tb_hide_border = true;
        assert_ne!(h_base, hash_desktop_preview(&no_border), "tb_hide_border had no visual effect");

        let mut solid = base.clone();
        solid.tb_opacity = 80;
        assert_ne!(h_base, hash_desktop_preview(&solid), "tb_opacity had no visual effect");

        let mut disabled = base;
        disabled.tb_enabled = false;
        assert_ne!(h_base, hash_desktop_preview(&disabled), "tb_enabled had no visual effect");
    }

    #[test]
    fn taskbar_tweaks_preview_distinguishes_all_tweak_controls() {
        let mut base = super::View::default();
        base.inspector_tab = crate::layout::DESKTOP_TAB_TASKBAR_TWEAKS;
        base.taskbar_style = "tiles".into();
        let h_base = hash_desktop_preview(&base);

        let mut cmb_full = base.clone();
        cmb_full.tb_combine_mode = "when_full".into();
        assert_ne!(h_base, hash_desktop_preview(&cmb_full), "combine_mode when_full had no effect");

        let mut cmb_never = base.clone();
        cmb_never.tb_combine_mode = "never".into();
        assert_ne!(h_base, hash_desktop_preview(&cmb_never), "combine_mode never had no effect");

        let mut dock = base.clone();
        dock.tb_dock_animation = true;
        let h_dock = hash_desktop_preview(&dock);
        assert_ne!(h_base, h_dock, "tb_dock_animation had no effect");

        let mut dock_big = dock.clone();
        dock_big.tb_dock_max_scale_pct = 155;
        assert_ne!(h_dock, hash_desktop_preview(&dock_big), "tb_dock_max_scale_pct had no effect");

        let mut tall = base.clone();
        tall.tb_height_px = 60;
        assert_ne!(h_base, hash_desktop_preview(&tall), "tb_height_px had no effect");

        let mut big_ic = base.clone();
        big_ic.tb_icon_scale_pct = 130;
        assert_ne!(h_base, hash_desktop_preview(&big_ic), "tb_icon_scale_pct had no effect");

        for (label, f) in [
            ("hide_desktop", (|v: &mut super::View| v.tb_hide_tray_show_desktop = true) as fn(&mut super::View)),
            ("hide_bell", |v: &mut super::View| v.tb_hide_tray_bell = true),
            ("hide_clock", |v: &mut super::View| v.tb_hide_tray_clock = true),
            ("hide_input", |v: &mut super::View| v.tb_hide_tray_input = true),
            ("hide_chevron", |v: &mut super::View| v.tb_hide_tray_chevron = true),
        ] {
            let mut m = base.clone();
            f(&mut m);
            assert_ne!(h_base, hash_desktop_preview(&m), "{label} had no effect");
        }

        let mut spaced = base.clone();
        spaced.tb_tray_icon_spacing = 12;
        assert_ne!(h_base, hash_desktop_preview(&spaced), "tb_tray_icon_spacing had no effect");

        let mut ov = base;
        ov.tb_overflow_grid_cols = 4;
        assert_ne!(h_base, hash_desktop_preview(&ov), "tb_overflow_grid_cols had no effect");
    }

    #[test]
    fn start_menu_preview_distinguishes_all_styles_sizes_and_toggles() {
        let mut seen_styles = std::collections::HashSet::new();
        for &(id, _label) in litewall_core::start_menu::START_MENU_THEMES {
            let mut v = super::View::default();
            v.inspector_tab = crate::layout::DESKTOP_TAB_START_MENU;
            v.sm_style = id.to_string();
            v.sm_opacity = 40;
            v.sm_hide_all_apps = false;
            v.sm_hide_rec = false;
            v.sm_hide_search = false;
            v.sm_hide_footer = false;
            let h = hash_desktop_preview(&v);
            assert!(seen_styles.insert(h), "start menu style '{id}' produced duplicate preview pixels");
        }
        let mut seen_sizes = std::collections::HashSet::new();
        for &(id, _label) in litewall_core::start_menu::START_MENU_SIZES {
            let mut v = super::View::default();
            v.inspector_tab = crate::layout::DESKTOP_TAB_START_MENU;
            v.sm_style = "bento".into();
            v.sm_size = id.to_string();
            let h = hash_desktop_preview(&v);
            assert!(seen_sizes.insert(h), "start menu size '{id}' produced duplicate preview pixels");
        }
        let mut base = super::View::default();
        base.inspector_tab = crate::layout::DESKTOP_TAB_START_MENU;
        base.sm_style = "bento".into();
        base.sm_size = "standard".into();
        base.sm_hide_all_apps = false;
        base.sm_hide_rec = false;
        base.sm_hide_search = false;
        base.sm_hide_footer = false;
        let h_base = hash_desktop_preview(&base);

        let mut no_all = base.clone();
        no_all.sm_hide_all_apps = true;
        assert_ne!(h_base, hash_desktop_preview(&no_all), "sm_hide_all_apps had no visual effect");

        let mut no_rec = base.clone();
        no_rec.sm_hide_rec = true;
        assert_ne!(h_base, hash_desktop_preview(&no_rec), "sm_hide_rec had no visual effect");

        let mut no_search = base.clone();
        no_search.sm_hide_search = true;
        assert_ne!(h_base, hash_desktop_preview(&no_search), "sm_hide_search had no visual effect");

        let mut no_footer = base;
        no_footer.sm_hide_footer = true;
        assert_ne!(h_base, hash_desktop_preview(&no_footer), "sm_hide_footer had no visual effect");
    }

    #[test]
    fn guide_modal_layout_fits_and_hits_cleanly() {
        for (w, h) in [(1100.0, 660.0), (1580.0, 900.0)] {
            let m = super::guide_modal_layout(w, h);
            assert!(m.card.x >= 16.0 && m.card.y >= 16.0);
            assert!(m.card.right() <= w - 16.0 && m.card.bottom() <= h - 16.0);
            assert!(m.canvas_box.bottom() < m.tip_box.y);
            assert!(m.tip_box.bottom() <= m.prev_btn.y - 6.0);
            assert!(m.next_btn.right() < m.got_it_btn.x);
            for i in 0..4 {
                assert!(m.tabs[i].right() < m.tabs[i + 1].x);
            }
            for (i, tab) in m.tabs.iter().enumerate() {
                assert_eq!(
                    super::guide_modal_hit(tab.x + tab.w * 0.5, tab.y + tab.h * 0.5, w, h),
                    (i as i32) + 1
                );
            }
            assert_eq!(
                super::guide_modal_hit(
                    m.close_btn.x + m.close_btn.w * 0.5,
                    m.close_btn.y + m.close_btn.h * 0.5,
                    w,
                    h
                ),
                10
            );
            assert_eq!(
                super::guide_modal_hit(
                    m.prev_btn.x + m.prev_btn.w * 0.5,
                    m.prev_btn.y + m.prev_btn.h * 0.5,
                    w,
                    h
                ),
                11
            );
            assert_eq!(
                super::guide_modal_hit(
                    m.next_btn.x + m.next_btn.w * 0.5,
                    m.next_btn.y + m.next_btn.h * 0.5,
                    w,
                    h
                ),
                12
            );
            assert_eq!(
                super::guide_modal_hit(
                    m.got_it_btn.x + m.got_it_btn.w * 0.5,
                    m.got_it_btn.y + m.got_it_btn.h * 0.5,
                    w,
                    h
                ),
                13
            );
            assert_eq!(super::guide_modal_hit(2.0, 2.0, w, h), -1);
        }
    }
}
