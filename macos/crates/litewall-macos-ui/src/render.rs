//! Pure Monochrome Sunlit renderer ("Obsidian Atelier") for `litewall-macos-ui`.

use crate::canvas::{Canvas, ImageFit, Rect, StillImage, TextAlign};
use crate::layout::*;
use crate::social_links::{SocialLinks, WallpaperSources, YOUTUBE_CHANNEL_LINK};
use litewall_core::build;
use litewall_core::lock_screen::{LockScreenSettings, LOCK_CLOCK_STYLES};
use litewall_core::playlist::PLAYLIST_ROTATION_MODES;
use litewall_core::radial::RadialSettings;
use litewall_core::settings::PlaybackSettings;
use litewall_core::speed::speed_fraction;
use litewall_core::taskbar_hud::TaskbarHudSettings;
use litewall_core::top_bar::{
    TopBarSettings, TOP_BAR_GLOW_THEMES, TOP_BAR_MASCOTS, TOP_BAR_MODES, TOP_BAR_SURFACES,
};
use litewall_core::widgets::{
    WidgetCatalogEntry, WidgetInstance, WidgetsSettings, WIDGET_ACCENT_PRESETS, WIDGET_CATALOG,
    WIDGET_SURFACES,
};
use std::path::Path;
use std::sync::Arc;

pub const PURE_BLACK: u32 = 0x000000;
pub const BG: u32 = 0x050505;
pub const RAIL_BG: u32 = 0x080808;
pub const WELL: u32 = 0x0A0A0A;
pub const SURFACE_LO: u32 = 0x0D0D0D;
pub const SURFACE: u32 = 0x111111;
pub const SURFACE_TOP: u32 = 0x171717;
pub const SURFACE_HI: u32 = 0x1C1C1C;
pub const SURFACE_ACTIVE: u32 = 0x242424;
pub const LINE: u32 = 0x282828;
pub const MUTED: u32 = 0x747474;
pub const TEXT2: u32 = 0xA8A8A8;
pub const TEXT: u32 = 0xF5F5F5;
pub const WHITE: u32 = 0xFFFFFF;
pub const WHITE_HI: u32 = 0xE6E6E6;
pub const INK_DARK: u32 = 0x080808;

#[derive(Clone, Default)]
pub struct LibraryRowView {
    pub name: String,
    pub meta: String,
    pub favorite: bool,
    pub pinned: bool,
    pub incompatible: bool,
    pub is_web: bool,
    pub thumb: Option<Arc<StillImage>>,
}

#[derive(Clone, Default)]
pub struct PlaylistRowView {
    pub name: String,
    pub count: usize,
    pub seconds: u32,
    pub rotation_mode: String,
}

#[derive(Clone, Default)]
pub struct RenderModel {
    pub page: i32,
    pub inspector_tab: i32,
    pub prefs_tab: i32,
    pub desktop_tab: i32,
    pub hover_id: Option<i32>,
    pub pressed_id: Option<i32>,
    pub focused_input: Option<i32>,

    pub snow_enabled: bool,
    pub snow_tick: f32,

    pub search_query: String,
    pub sort_label: String,
    pub filter_mode: i32,
    pub library_rows: Vec<LibraryRowView>,
    pub selected_library_idx: usize,
    pub library_scroll: f32,
    pub show_url_bar: bool,
    pub url_input: String,

    pub brand: Option<Arc<StillImage>>,
    pub preview: Option<Arc<StillImage>>,
    pub preview_fit: String,
    pub filename: String,
    pub info_line: String,
    pub compatibility: String,
    pub status_line: String,
    pub error_banner: String,
    pub telemetry_ram_mb: Option<u64>,

    pub running: bool,
    pub playing: bool,
    pub paused: bool,
    pub autostart: bool,

    pub monitor_mode: String,
    pub target_monitor: String,
    pub rotation: u16,
    pub settings: PlaybackSettings,

    pub playlists: Vec<PlaylistRowView>,
    pub selected_playlist_idx: usize,
    pub new_playlist_name: String,
    pub pl_loop: bool,
    pub pl_shuffle: bool,
    pub pl_seconds: u32,
    pub pl_rotation_mode: String,
    pub pl_items: Vec<String>,
    pub selected_pl_item_idx: usize,

    pub pause_app_input: String,
    pub capturing_hotkey: Option<i32>,

    pub hud: TaskbarHudSettings,
    pub top_bar: TopBarSettings,
    pub radial: RadialSettings,
    pub widgets: WidgetsSettings,
    pub lock_screen: LockScreenSettings,

    pub widget_category_idx: usize,
    pub widget_catalog_scroll: f32,
    pub selected_widget_idx: usize,
}

pub const WIDGET_CATEGORIES: &[(&str, &str)] = &[
    ("all", "All"),
    ("clocks", "Clocks"),
    ("nothing", "Nothing"),
    ("glass", "Glass"),
    ("audio", "Audio"),
    ("focus", "Focus"),
    ("system", "System"),
];

pub fn filtered_widget_catalog(cat_idx: usize) -> Vec<&'static WidgetCatalogEntry> {
    let key = WIDGET_CATEGORIES
        .get(cat_idx)
        .map(|(id, _)| *id)
        .unwrap_or("all");
    WIDGET_CATALOG
        .iter()
        .filter(|e| key == "all" || e.category == key)
        .collect()
}

fn sunlit_card(c: &mut Canvas, r: Rect, title: &str) {
    c.fill_rgba(
        Rect::new(r.x + 1.5, r.y + 3.0, r.w, r.h),
        PURE_BLACK,
        0.42,
        12.0,
    );
    c.fill_linear(r, 12.0, (SURFACE_TOP, 1.0), (SURFACE_LO, 1.0));
    c.border_sunlit(r, 12.0, 0.20, 0.08);
    if !title.is_empty() {
        c.label(
            title,
            Rect::new(r.x + 16.0, r.y + 11.0, r.w - 32.0, 20.0),
            13.0,
            true,
            TEXT,
            1.0,
            TextAlign::Left,
        );
    }
}

fn draw_pill(
    c: &mut Canvas,
    r: Rect,
    text: &str,
    selected: bool,
    hover: bool,
    pressed: bool,
    primary_cta: bool,
) {
    if primary_cta {
        let top = if pressed {
            0xCCCCCC
        } else if hover {
            WHITE_HI
        } else {
            WHITE
        };
        c.fill_linear(r, 8.0, (top, 1.0), (0xDCDCDC, 1.0));
        c.top_highlight(r, 8.0, 0.35);
        c.label(text, r, 12.5, true, INK_DARK, 1.0, TextAlign::Center);
        return;
    }

    let bg = if selected {
        SURFACE_ACTIVE
    } else if pressed {
        SURFACE_LO
    } else if hover {
        SURFACE_HI
    } else {
        SURFACE
    };
    c.fill_rgba(r, bg, 1.0, 8.0);
    c.border_sunlit(r, 8.0, if selected { 0.26 } else { 0.14 }, if selected { 0.16 } else { 0.06 });
    c.label(
        text,
        r,
        11.5,
        selected,
        if selected { WHITE } else { TEXT2 },
        1.0,
        TextAlign::Center,
    );
}

fn draw_input(
    c: &mut Canvas,
    r: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
    hover: bool,
) {
    c.fill_rgba(r, WELL, 1.0, 8.0);
    c.stroke_rgba(
        r,
        8.0,
        1.0,
        WHITE,
        if focused { 0.35 } else if hover { 0.18 } else { 0.09 },
    );
    let text = if value.is_empty() { placeholder } else { value };
    let color = if value.is_empty() { MUTED } else { TEXT };
    let shown = if focused {
        format!("{text}|")
    } else {
        text.to_string()
    };
    c.label(
        &shown,
        Rect::new(r.x + 10.0, r.y, r.w - 20.0, r.h),
        11.5,
        false,
        color,
        1.0,
        TextAlign::Left,
    );
}

fn draw_slider(c: &mut Canvas, r: Rect, label: &str, val_text: &str, frac: f32, hover: bool) {
    c.label(
        label,
        Rect::new(r.x, r.y - 18.0, r.w * 0.65, 16.0),
        11.0,
        false,
        TEXT2,
        1.0,
        TextAlign::Left,
    );
    c.label_styled(
        val_text,
        Rect::new(r.x + r.w * 0.65, r.y - 18.0, r.w * 0.35, 16.0),
        11.0,
        true,
        true,
        false,
        TEXT,
        1.0,
        TextAlign::Right,
    );
    let track = Rect::new(r.x, r.y + r.h * 0.5 - 2.5, r.w, 5.0);
    c.fill_rgba(track, LINE, 1.0, 2.5);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.01 {
        c.fill_rgba(Rect::new(track.x, track.y, track.w * f, track.h), WHITE, 0.90, 2.5);
    }
    let kx = track.x + track.w * f;
    let ky = track.y + 2.5;
    c.circle(kx, ky, if hover { 7.5 } else { 6.5 }, WHITE, 1.0);
}

fn draw_snowfall(c: &mut Canvas, w: f32, h: f32, tick: f32) {
    for i in 0..42u32 {
        let seed = i.wrapping_mul(2654435761);
        let x0 = ((seed % 1000) as f32 / 1000.0) * w;
        let speed = 14.0 + (seed % 26) as f32;
        let y = (((seed / 97) % 1000) as f32 / 1000.0 * h + tick * speed) % h;
        let drift = (tick * 0.9 + i as f32).sin() * 10.0;
        let x = (x0 + drift).rem_euclid(w);
        let rad = if i % 4 == 0 { 2.0 } else { 1.2 };
        let alpha = if i % 3 == 0 { 0.22 } else { 0.12 };
        c.circle(x, y, rad, WHITE, alpha);
    }
}

pub fn render_ui(c: &mut Canvas, m: &RenderModel) -> Scene {
    let w = c.width as f32;
    let h = c.height as f32;
    let scene = build_scene(
        w,
        h,
        m.page,
        m.inspector_tab,
        m.prefs_tab,
        m.desktop_tab,
        m.show_url_bar,
    );

    c.clear(BG);
    if m.snow_enabled {
        draw_snowfall(c, w, h, m.snow_tick);
    }

    // Left Navigation Rail
    c.fill_rgba(scene.rail, RAIL_BG, 0.95, 0.0);
    c.line(
        scene.rail.right(),
        0.0,
        scene.rail.right(),
        scene.rail.bottom(),
        1.0,
        WHITE,
        0.06,
    );

    if let Some(brand) = &m.brand {
        c.image(brand, Rect::new(24.0, 34.0, 36.0, 36.0), ImageFit::Fit, 8.0, 0.96);
    }

    let nav = [
        (ID_NAV_WALLPAPER, "Studio", PAGE_WALLPAPER),
        (ID_NAV_PLAYLISTS, "Playlists", PAGE_PLAYLISTS),
        (ID_NAV_PREFERENCES, "Prefs", PAGE_PREFERENCES),
        (ID_NAV_DESKTOP, "Desktop", PAGE_DESKTOP),
        (ID_NAV_WIDGETS, "Widgets", PAGE_WIDGETS),
    ];
    for (id, title, pg) in nav {
        let r = scene.rect(id);
        draw_pill(
            c,
            r,
            title,
            m.page == pg,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }

    draw_pill(
        c,
        scene.rect(ID_SNOW_TOGGLE),
        if m.snow_enabled { "Snow On" } else { "Snow" },
        m.snow_enabled,
        m.hover_id == Some(ID_SNOW_TOGGLE),
        false,
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_SUPPORT_BTN),
        "Support",
        false,
        m.hover_id == Some(ID_SUPPORT_BTN),
        false,
        false,
    );

    // Header Title Bar (to the right of macOS traffic lights)
    let page_title = match m.page {
        PAGE_PLAYLISTS => "Playlists & Rotation",
        PAGE_PREFERENCES => "Preferences & Automation",
        PAGE_DESKTOP => "macOS Desktop Tools",
        PAGE_WIDGETS => "54 Desktop Widgets",
        _ => "Lite Wallpaper Studio",
    };
    c.label(
        page_title,
        Rect::new(scene.rail.right() + 18.0, 8.0, 360.0, 22.0),
        13.5,
        true,
        TEXT,
        0.96,
        TextAlign::Left,
    );
    c.label_styled(
        &format!("v{} · macOS Native", build::short_version()),
        Rect::new(w - 240.0, 8.0, 220.0, 22.0),
        11.0,
        false,
        true,
        false,
        MUTED,
        1.0,
        TextAlign::Right,
    );

    match m.page {
        PAGE_WALLPAPER => render_wallpaper_page(c, &scene, m),
        PAGE_PLAYLISTS => render_playlists_page(c, &scene, m),
        PAGE_PREFERENCES => render_preferences_page(c, &scene, m),
        PAGE_DESKTOP => render_desktop_page(c, &scene, m),
        PAGE_WIDGETS => render_widgets_page(c, &scene, m),
        _ => {}
    }

    // Persistent Footer
    c.fill_rgba(scene.footer, RAIL_BG, 0.98, 0.0);
    c.line(0.0, scene.footer.y, w, scene.footer.y, 1.0, WHITE, 0.08);

    let ram_label = match m.telemetry_ram_mb {
        Some(mb) => format!("RAM {mb} MB"),
        None => "RAM --".to_string(),
    };
    c.fill_rgba(
        Rect::new(16.0, scene.footer.y + 18.0, 92.0, 28.0),
        SURFACE,
        1.0,
        14.0,
    );
    c.stroke_rgba(
        Rect::new(16.0, scene.footer.y + 18.0, 92.0, 28.0),
        14.0,
        1.0,
        WHITE,
        0.10,
    );
    c.label_styled(
        &ram_label,
        Rect::new(16.0, scene.footer.y + 18.0, 92.0, 28.0),
        11.0,
        true,
        true,
        false,
        TEXT2,
        1.0,
        TextAlign::Center,
    );

    let status_msg = if !m.error_banner.is_empty() {
        m.error_banner.as_str()
    } else {
        m.status_line.as_str()
    };
    c.label(
        status_msg,
        Rect::new(122.0, scene.footer.y + 20.0, (w - 530.0).max(120.0), 24.0),
        11.5,
        false,
        if !m.error_banner.is_empty() { WHITE } else { TEXT2 },
        1.0,
        TextAlign::Left,
    );

    draw_pill(
        c,
        scene.rect(ID_RESTORE_BTN),
        "Restore",
        false,
        m.hover_id == Some(ID_RESTORE_BTN),
        m.pressed_id == Some(ID_RESTORE_BTN),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PAUSE_BTN),
        if m.paused { "Resume" } else { "Pause" },
        m.paused,
        m.hover_id == Some(ID_PAUSE_BTN),
        m.pressed_id == Some(ID_PAUSE_BTN),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_APPLY_BTN),
        "Apply",
        false,
        m.hover_id == Some(ID_APPLY_BTN),
        m.pressed_id == Some(ID_APPLY_BTN),
        true,
    );

    scene
}

fn render_wallpaper_page(c: &mut Canvas, scene: &Scene, m: &RenderModel) {
    sunlit_card(c, scene.sidebar, "Library");
    draw_input(
        c,
        scene.rect(ID_SEARCH_INPUT),
        &m.search_query,
        "Search wallpapers...",
        m.focused_input == Some(ID_SEARCH_INPUT),
        m.hover_id == Some(ID_SEARCH_INPUT),
    );
    draw_pill(
        c,
        scene.rect(ID_SORT_BTN),
        &m.sort_label,
        false,
        m.hover_id == Some(ID_SORT_BTN),
        false,
        false,
    );

    for (i, (id, lbl)) in [
        (ID_FILTER_ALL, "All"),
        (ID_FILTER_FAV, "Favs"),
        (ID_FILTER_RECENT, "Recent"),
    ]
    .iter()
    .enumerate()
    {
        draw_pill(
            c,
            scene.rect(*id),
            lbl,
            m.filter_mode == i as i32,
            m.hover_id == Some(*id),
            false,
            false,
        );
    }

    // Library List
    let list_r = scene.rect(ID_LIBRARY_LIST);
    c.fill_rgba(list_r, WELL, 1.0, 10.0);
    c.stroke_rgba(list_r, 10.0, 1.0, WHITE, 0.06);
    c.push_clip(list_r, 10.0);
    let row_h = 56.0;
    if m.library_rows.is_empty() {
        c.label(
            "Drop video, GIF, image, or add URL",
            Rect::new(list_r.x + 12.0, list_r.y + 40.0, list_r.w - 24.0, 24.0),
            11.5,
            false,
            MUTED,
            1.0,
            TextAlign::Center,
        );
    } else {
        for (idx, row) in m.library_rows.iter().enumerate() {
            let ry = list_r.y + 6.0 + idx as f32 * row_h - m.library_scroll;
            if ry + row_h < list_r.y || ry > list_r.bottom() {
                continue;
            }
            let rr = Rect::new(list_r.x + 6.0, ry, list_r.w - 12.0, row_h - 4.0);
            let sel = idx == m.selected_library_idx;
            c.fill_rgba(rr, if sel { SURFACE_ACTIVE } else { SURFACE }, 1.0, 8.0);
            if sel {
                c.stroke_rgba(rr, 8.0, 1.0, WHITE, 0.28);
            }
            let thumb_r = Rect::new(rr.x + 6.0, rr.y + 6.0, 56.0, rr.h - 12.0);
            c.fill_rgba(thumb_r, PURE_BLACK, 1.0, 6.0);
            if let Some(th) = &row.thumb {
                c.image(th, thumb_r, ImageFit::Fill, 6.0, 1.0);
            } else if row.is_web {
                c.label("WEB", thumb_r, 10.0, true, TEXT2, 1.0, TextAlign::Center);
            }
            let badge = match (row.pinned, row.favorite) {
                (true, true) => "★ 📌",
                (true, false) => "📌",
                (false, true) => "★",
                _ => "",
            };
            c.label(
                &row.name,
                Rect::new(thumb_r.right() + 8.0, rr.y + 6.0, rr.w - 94.0, 18.0),
                11.5,
                sel,
                if sel { WHITE } else { TEXT },
                1.0,
                TextAlign::Left,
            );
            c.label(
                badge,
                Rect::new(rr.right() - 34.0, rr.y + 6.0, 28.0, 18.0),
                10.5,
                false,
                TEXT2,
                1.0,
                TextAlign::Right,
            );
            c.label_styled(
                &row.meta,
                Rect::new(thumb_r.right() + 8.0, rr.y + 26.0, rr.w - 78.0, 16.0),
                10.0,
                false,
                true,
                false,
                if row.incompatible { WHITE_HI } else { MUTED },
                1.0,
                TextAlign::Left,
            );
        }
    }
    c.pop_clip();

    for (id, lbl) in [
        (ID_UTIL_FAV, "Fav"),
        (ID_UTIL_PIN, "Pin"),
        (ID_UTIL_OPTIMIZE, "Opt"),
        (ID_UTIL_REVEAL, "Show"),
        (ID_UTIL_REMOVE, "Del"),
        (ID_UTIL_DEDUP, "Dedup"),
    ] {
        draw_pill(c, scene.rect(id), lbl, false, m.hover_id == Some(id), false, false);
    }

    draw_pill(
        c,
        scene.rect(ID_ADD_WALLPAPER),
        "+ Add Media",
        false,
        m.hover_id == Some(ID_ADD_WALLPAPER),
        false,
        true,
    );
    draw_pill(
        c,
        scene.rect(ID_ADD_URL_TOGGLE),
        "+ URL / YT",
        m.show_url_bar,
        m.hover_id == Some(ID_ADD_URL_TOGGLE),
        false,
        false,
    );
    if m.show_url_bar {
        draw_input(
            c,
            scene.rect(ID_URL_INPUT),
            &m.url_input,
            "https://youtube.com/... or https://...",
            m.focused_input == Some(ID_URL_INPUT),
            m.hover_id == Some(ID_URL_INPUT),
        );
        draw_pill(
            c,
            scene.rect(ID_URL_SUBMIT),
            "Add",
            false,
            m.hover_id == Some(ID_URL_SUBMIT),
            false,
            true,
        );
    }

    // Center Preview Card
    sunlit_card(c, scene.center, "Live Stage Preview");
    c.fill_rgba(scene.preview, PURE_BLACK, 1.0, 10.0);
    c.stroke_rgba(scene.preview, 10.0, 1.0, WHITE, 0.08);
    if let Some(prev) = &m.preview {
        c.image(
            prev,
            scene.preview,
            ImageFit::from_str(&m.preview_fit),
            10.0,
            1.0,
        );
    } else {
        c.label(
            "Select a wallpaper from Library or drop a file here",
            scene.preview,
            13.0,
            false,
            MUTED,
            1.0,
            TextAlign::Center,
        );
    }

    // Info Strip
    c.fill_rgba(scene.info_strip, WELL, 1.0, 10.0);
    c.stroke_rgba(scene.info_strip, 10.0, 1.0, WHITE, 0.06);
    c.label(
        if m.filename.is_empty() { "No Wallpaper Selected" } else { &m.filename },
        Rect::new(scene.info_strip.x + 14.0, scene.info_strip.y + 10.0, scene.info_strip.w - 28.0, 20.0),
        13.0,
        true,
        TEXT,
        1.0,
        TextAlign::Left,
    );
    c.label_styled(
        &m.info_line,
        Rect::new(scene.info_strip.x + 14.0, scene.info_strip.y + 34.0, scene.info_strip.w - 28.0, 18.0),
        11.0,
        false,
        true,
        false,
        TEXT2,
        1.0,
        TextAlign::Left,
    );
    c.label(
        &m.compatibility,
        Rect::new(scene.info_strip.x + 14.0, scene.info_strip.y + 52.0, scene.info_strip.w - 28.0, 18.0),
        11.0,
        false,
        MUTED,
        1.0,
        TextAlign::Left,
    );

    // Right Inspector
    sunlit_card(c, scene.right, "");
    draw_pill(
        c,
        scene.rect(ID_TAB_PLAYBACK),
        "Playback",
        m.inspector_tab == INSPECTOR_PLAYBACK,
        m.hover_id == Some(ID_TAB_PLAYBACK),
        false,
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_TAB_ADJUST),
        "Visual Adjust",
        m.inspector_tab == INSPECTOR_ADJUST,
        m.hover_id == Some(ID_TAB_ADJUST),
        false,
        false,
    );

    let rx = scene.right.x + 14.0;
    let rw = scene.right.w - 28.0;
    let ry = scene.right.y;

    if m.inspector_tab == INSPECTOR_PLAYBACK {
        c.label("Display Mode", Rect::new(rx, ry + 48.0, rw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
        for (id, mode, lbl) in [
            (ID_MODE_PER_MON, "per-monitor", "Per-Display"),
            (ID_MODE_DUP, "duplicate", "Duplicate"),
            (ID_MODE_SPAN, "span", "Span"),
        ] {
            draw_pill(c, scene.rect(id), lbl, m.monitor_mode == mode, m.hover_id == Some(id), false, false);
        }
        draw_pill(
            c,
            scene.rect(ID_TARGET_MONITOR),
            &format!("Target: {}", m.target_monitor),
            false,
            m.hover_id == Some(ID_TARGET_MONITOR),
            false,
            false,
        );

        c.label("Framing & Rotation", Rect::new(rx, ry + 132.0, rw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
        for (id, fit, lbl) in [
            (ID_FIT_FILL, "fill", "Fill"),
            (ID_FIT_FIT, "fit", "Fit"),
            (ID_FIT_STRETCH, "stretch", "Stretch"),
            (ID_FIT_CENTER, "center", "Center"),
        ] {
            draw_pill(c, scene.rect(id), lbl, m.preview_fit == fit, m.hover_id == Some(id), false, false);
        }
        for (i, deg) in [0u16, 90, 180, 270].iter().enumerate() {
            let id = ID_ROT_BASE + i as i32;
            draw_pill(c, scene.rect(id), &format!("{deg}°"), m.rotation == *deg, m.hover_id == Some(id), false, false);
        }

        let spd = m.settings.rate_milli as f32 / 1000.0;
        draw_slider(
            c,
            scene.rect(ID_SPEED_SLIDER),
            "Playback Speed",
            &format!("{spd:.2}×"),
            speed_fraction(m.settings.rate_milli) as f32,
            m.hover_id == Some(ID_SPEED_SLIDER),
        );

        c.label("Frame Rate Cap", Rect::new(rx, ry + 264.0, rw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
        for (id, cap, lbl) in [
            (ID_FPS_NATIVE, 0u32, "Native"),
            (ID_FPS_30, 30, "30 FPS"),
            (ID_FPS_60, 60, "60 FPS"),
            (ID_FPS_120, 120, "120 FPS"),
        ] {
            draw_pill(c, scene.rect(id), lbl, m.settings.fps_cap == cap, m.hover_id == Some(id), false, false);
        }

        c.label("Audio & Playlist", Rect::new(rx, ry + 314.0, rw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
        draw_pill(
            c,
            scene.rect(ID_MUTE_TOGGLE),
            if m.settings.audio.muted { "Muted" } else { "Unmuted" },
            !m.settings.audio.muted,
            m.hover_id == Some(ID_MUTE_TOGGLE),
            false,
            false,
        );
        draw_slider(
            c,
            scene.rect(ID_VOLUME_SLIDER),
            "",
            &format!("{}%", m.settings.audio.volume),
            m.settings.audio.volume as f32 / 100.0,
            m.hover_id == Some(ID_VOLUME_SLIDER),
        );
        draw_pill(
            c,
            scene.rect(ID_AUTO_MUTE_FS),
            "Mute Fullscreen",
            m.settings.audio.auto_mute_fullscreen,
            m.hover_id == Some(ID_AUTO_MUTE_FS),
            false,
            false,
        );
        draw_pill(
            c,
            scene.rect(ID_AUTO_MUTE_OTHER),
            "Mute Other Audio",
            m.settings.audio.auto_mute_other_audio,
            m.hover_id == Some(ID_AUTO_MUTE_OTHER),
            false,
            false,
        );
        draw_pill(c, scene.rect(ID_PLAY_PREV), "◀ Prev", false, m.hover_id == Some(ID_PLAY_PREV), false, false);
        draw_pill(c, scene.rect(ID_PLAY_NEXT), "Next ▶", false, m.hover_id == Some(ID_PLAY_NEXT), false, false);
    } else {
        let defs = [
            (ID_FILTER_BRIGHTNESS, "Brightness", -100, 100, 0),
            (ID_FILTER_CONTRAST, "Contrast", -100, 100, 1),
            (ID_FILTER_SATURATION, "Saturation", -100, 100, 2),
            (ID_FILTER_HUE, "Hue", -100, 100, 3),
            (ID_FILTER_SHARPNESS, "Sharpness", 0, 100, 4),
        ];
        for (id, name, min_v, max_v, idx) in defs {
            let v = m.settings.visual.values[idx];
            let frac = (v - min_v) as f32 / (max_v - min_v) as f32;
            draw_slider(c, scene.rect(id), name, &format!("{v}"), frac, m.hover_id == Some(id));
        }
        draw_pill(c, scene.rect(ID_FILTER_RESET), "Reset Visual Adjustments", false, m.hover_id == Some(ID_FILTER_RESET), false, false);
    }
}

fn render_playlists_page(c: &mut Canvas, scene: &Scene, m: &RenderModel) {
    sunlit_card(c, scene.center, "Playlists");
    draw_input(
        c,
        scene.rect(ID_PL_NEW_INPUT),
        &m.new_playlist_name,
        "New playlist name...",
        m.focused_input == Some(ID_PL_NEW_INPUT),
        m.hover_id == Some(ID_PL_NEW_INPUT),
    );
    draw_pill(c, scene.rect(ID_PL_CREATE), "Create", false, m.hover_id == Some(ID_PL_CREATE), false, true);
    draw_pill(c, scene.rect(ID_PL_DELETE), "Delete", false, m.hover_id == Some(ID_PL_DELETE), false, false);

    let list_r = scene.rect(ID_PL_LIST);
    c.fill_rgba(list_r, WELL, 1.0, 10.0);
    c.stroke_rgba(list_r, 10.0, 1.0, WHITE, 0.06);
    c.push_clip(list_r, 10.0);
    for (i, pl) in m.playlists.iter().enumerate() {
        let rr = Rect::new(list_r.x + 8.0, list_r.y + 8.0 + i as f32 * 44.0, list_r.w - 16.0, 38.0);
        let sel = i == m.selected_playlist_idx;
        c.fill_rgba(rr, if sel { SURFACE_ACTIVE } else { SURFACE }, 1.0, 8.0);
        if sel {
            c.stroke_rgba(rr, 8.0, 1.0, WHITE, 0.25);
        }
        c.label(&pl.name, Rect::new(rr.x + 12.0, rr.y, rr.w - 140.0, rr.h), 12.0, sel, TEXT, 1.0, TextAlign::Left);
        c.label_styled(
            &format!("{} items · {} · {}s", pl.count, pl.rotation_mode, pl.seconds),
            Rect::new(rr.right() - 180.0, rr.y, 168.0, rr.h),
            10.5,
            false,
            true,
            false,
            TEXT2,
            1.0,
            TextAlign::Right,
        );
    }
    c.pop_clip();

    sunlit_card(c, scene.right, "Playlist Schedule & Items");
    draw_pill(c, scene.rect(ID_PL_LOOP), "Loop", m.pl_loop, m.hover_id == Some(ID_PL_LOOP), false, false);
    draw_pill(c, scene.rect(ID_PL_SHUFFLE), "Shuffle", m.pl_shuffle, m.hover_id == Some(ID_PL_SHUFFLE), false, false);

    for (i, &(mode_id, mode_lbl)) in PLAYLIST_ROTATION_MODES.iter().enumerate() {
        let id = ID_PL_MODE_BASE + i as i32;
        draw_pill(c, scene.rect(id), mode_lbl, m.pl_rotation_mode == mode_id, m.hover_id == Some(id), false, false);
    }
    for (i, &(secs, lbl)) in [
        (0u32, "Manual"),
        (30, "30s"),
        (60, "1m"),
        (300, "5m"),
        (1800, "30m"),
        (3600, "1h"),
    ]
    .iter()
    .enumerate()
    {
        let id = ID_PL_ROT_BASE + i as i32;
        draw_pill(c, scene.rect(id), lbl, m.pl_seconds == secs, m.hover_id == Some(id), false, false);
    }

    let items_r = scene.rect(ID_PL_ITEMS_LIST);
    c.fill_rgba(items_r, WELL, 1.0, 10.0);
    c.stroke_rgba(items_r, 10.0, 1.0, WHITE, 0.06);
    c.push_clip(items_r, 10.0);
    for (i, item) in m.pl_items.iter().enumerate() {
        let rr = Rect::new(items_r.x + 8.0, items_r.y + 8.0 + i as f32 * 34.0, items_r.w - 16.0, 30.0);
        let sel = i == m.selected_pl_item_idx;
        c.fill_rgba(rr, if sel { SURFACE_ACTIVE } else { SURFACE }, 1.0, 6.0);
        let name = Path::new(item).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| item.clone());
        c.label(&format!("{}. {name}", i + 1), Rect::new(rr.x + 10.0, rr.y, rr.w - 20.0, rr.h), 11.5, sel, TEXT, 1.0, TextAlign::Left);
    }
    c.pop_clip();

    draw_pill(c, scene.rect(ID_PL_ADD_SELECTED), "+ Selected", false, m.hover_id == Some(ID_PL_ADD_SELECTED), false, false);
    draw_pill(c, scene.rect(ID_PL_ITEM_UP), "Up", false, m.hover_id == Some(ID_PL_ITEM_UP), false, false);
    draw_pill(c, scene.rect(ID_PL_ITEM_DOWN), "Down", false, m.hover_id == Some(ID_PL_ITEM_DOWN), false, false);
    draw_pill(c, scene.rect(ID_PL_ITEM_REMOVE), "Remove", false, m.hover_id == Some(ID_PL_ITEM_REMOVE), false, false);
    draw_pill(c, scene.rect(ID_PL_APPLY), "Activate", false, m.hover_id == Some(ID_PL_APPLY), false, true);
}

fn render_preferences_page(c: &mut Canvas, scene: &Scene, m: &RenderModel) {
    sunlit_card(c, scene.center, "");
    draw_pill(c, scene.rect(ID_PREF_TAB_GENERAL), "General", m.prefs_tab == PREFS_GENERAL, m.hover_id == Some(ID_PREF_TAB_GENERAL), false, false);
    draw_pill(c, scene.rect(ID_PREF_TAB_AUTOMATION), "Automation", m.prefs_tab == PREFS_AUTOMATION, m.hover_id == Some(ID_PREF_TAB_AUTOMATION), false, false);
    draw_pill(c, scene.rect(ID_PREF_TAB_ABOUT), "About", m.prefs_tab == PREFS_ABOUT, m.hover_id == Some(ID_PREF_TAB_ABOUT), false, false);

    let lx = scene.center.x + 16.0;
    let lw = scene.center.w - 32.0;
    let ly = scene.center.y;

    if m.prefs_tab == PREFS_GENERAL {
        c.label("Performance Presets", Rect::new(lx, ly + 52.0, lw, 16.0), 11.5, true, TEXT2, 1.0, TextAlign::Left);
        draw_pill(c, scene.rect(ID_PREF_PRESET_EFF), "Efficiency", false, m.hover_id == Some(ID_PREF_PRESET_EFF), false, false);
        draw_pill(c, scene.rect(ID_PREF_PRESET_BAL), "Balanced", false, m.hover_id == Some(ID_PREF_PRESET_BAL), false, false);
        draw_pill(c, scene.rect(ID_PREF_PRESET_ALWAYS), "Always Play", false, m.hover_id == Some(ID_PREF_PRESET_ALWAYS), false, false);

        c.label("On Fullscreen App", Rect::new(lx, ly + 112.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
        for (i, (val, lbl)) in [("pause", "Pause"), ("release", "Unload"), ("keep", "Keep")].iter().enumerate() {
            draw_pill(c, scene.rect(ID_PREF_FS_BASE + i as i32), lbl, m.settings.behavior.fullscreen == *val, m.hover_id == Some(ID_PREF_FS_BASE + i as i32), false, false);
        }
        c.label("When Desktop Covered (>=85%)", Rect::new(lx, ly + 168.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
        for (i, (val, lbl)) in [("pause", "Pause"), ("keep", "Keep")].iter().enumerate() {
            draw_pill(c, scene.rect(ID_PREF_COV_BASE + i as i32), lbl, m.settings.behavior.covered == *val, m.hover_id == Some(ID_PREF_COV_BASE + i as i32), false, false);
        }
        c.label("When Focused App Active", Rect::new(lx, ly + 224.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
        for (i, (val, lbl)) in [("keep", "Keep"), ("pause", "Pause")].iter().enumerate() {
            draw_pill(c, scene.rect(ID_PREF_FOC_BASE + i as i32), lbl, m.settings.behavior.focus == *val, m.hover_id == Some(ID_PREF_FOC_BASE + i as i32), false, false);
        }
        c.label("On Battery / Low Power", Rect::new(lx, ly + 280.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
        for (i, (val, lbl)) in [("reduce", "Reduce FPS"), ("pause", "Pause"), ("normal", "Normal")].iter().enumerate() {
            draw_pill(c, scene.rect(ID_PREF_PWR_BASE + i as i32), lbl, m.settings.behavior.power == *val, m.hover_id == Some(ID_PREF_PWR_BASE + i as i32), false, false);
        }
        draw_pill(
            c,
            scene.rect(ID_PREF_AUTOSTART),
            if m.autostart { "Launch at Login: Enabled (LaunchAgent)" } else { "Launch at Login: Disabled" },
            m.autostart,
            m.hover_id == Some(ID_PREF_AUTOSTART),
            false,
            false,
        );

        sunlit_card(c, scene.right, "Global Hotkeys & Pause Apps");
        let rx = scene.right.x + 16.0;
        let rw = scene.right.w - 32.0;
        let ry = scene.right.y;

        draw_pill(
            c,
            scene.rect(ID_PREF_HK_TOGGLE),
            if m.settings.behavior.hotkeys { "Hotkeys Enabled" } else { "Hotkeys Disabled" },
            m.settings.behavior.hotkeys,
            m.hover_id == Some(ID_PREF_HK_TOGGLE),
            false,
            false,
        );
        draw_pill(c, scene.rect(ID_PREF_HK_RESET), "Reset Defaults", false, m.hover_id == Some(ID_PREF_HK_RESET), false, false);

        let hk_items = [
            ("Pause", &m.settings.behavior.hotkey_pause, "Ctrl+Alt+P"),
            ("Mute", &m.settings.behavior.hotkey_mute, "Ctrl+Alt+M"),
            ("Next", &m.settings.behavior.hotkey_next, "Ctrl+Alt+Right"),
            ("Prev", &m.settings.behavior.hotkey_prev, "Ctrl+Alt+Left"),
        ];
        for (i, (lbl, val, def)) in hk_items.iter().enumerate() {
            let id = ID_PREF_HK_BIND_BASE + i as i32;
            let text = if m.capturing_hotkey == Some(id) {
                format!("{lbl}: Press shortcut...")
            } else {
                let shown = if val.is_empty() { *def } else { val.as_str() };
                format!("{lbl}: {shown}")
            };
            draw_pill(c, scene.rect(id), &text, m.capturing_hotkey == Some(id), m.hover_id == Some(id), false, false);
        }

        c.label("Pause When These Apps Are Active / Visible", Rect::new(rx, ry + 164.0, rw, 16.0), 11.5, true, TEXT2, 1.0, TextAlign::Left);
        draw_input(c, scene.rect(ID_PREF_APP_INPUT), &m.pause_app_input, "App name (e.g. Xcode, Final Cut Pro)...", m.focused_input == Some(ID_PREF_APP_INPUT), m.hover_id == Some(ID_PREF_APP_INPUT));
        draw_pill(c, scene.rect(ID_PREF_APP_ADD), "Add", false, m.hover_id == Some(ID_PREF_APP_ADD), false, true);

        for (i, app) in ["Xcode", "Code", "OBS", "Blender", "Logic"].iter().enumerate() {
            let id = ID_PREF_APP_QUICK_BASE + i as i32;
            draw_pill(c, scene.rect(id), &format!("+ {app}"), false, m.hover_id == Some(id), false, false);
        }
        for (i, app) in m.settings.behavior.pause_apps.iter().take(12).enumerate() {
            let id = ID_PREF_APP_CHIP_BASE + i as i32;
            draw_pill(c, scene.rect(id), &format!("{app}  ×"), false, m.hover_id == Some(id), false, false);
        }
    } else if m.prefs_tab == PREFS_AUTOMATION {
        c.label("Smart Auto-Switch Mode", Rect::new(lx, ly + 52.0, lw, 16.0), 11.5, true, TEXT2, 1.0, TextAlign::Left);
        for (id, mode, lbl) in [
            (ID_PREF_AUTO_OFF, "off", "Off"),
            (ID_PREF_AUTO_THEME, "theme", "macOS Light / Dark"),
            (ID_PREF_AUTO_SCHED, "schedule", "Day / Night Schedule"),
        ] {
            draw_pill(c, scene.rect(id), lbl, m.settings.behavior.auto_switch_mode == mode, m.hover_id == Some(id), false, false);
        }

        let day_name = if m.settings.behavior.day_path.is_empty() {
            "Not assigned".to_string()
        } else {
            Path::new(&m.settings.behavior.day_path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        };
        let night_name = if m.settings.behavior.night_path.is_empty() {
            "Not assigned".to_string()
        } else {
            Path::new(&m.settings.behavior.night_path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        };
        c.label(&format!("Day / Light Wallpaper: {day_name}"), Rect::new(lx, ly + 124.0, lw, 18.0), 11.5, false, TEXT, 1.0, TextAlign::Left);
        draw_pill(c, scene.rect(ID_PREF_DAY_USE_SEL), "Use Selected", false, m.hover_id == Some(ID_PREF_DAY_USE_SEL), false, false);
        draw_pill(c, scene.rect(ID_PREF_DAY_CLEAR), "Clear", false, m.hover_id == Some(ID_PREF_DAY_CLEAR), false, false);

        c.label(&format!("Night / Dark Wallpaper: {night_name}"), Rect::new(lx, ly + 202.0, lw, 18.0), 11.5, false, TEXT, 1.0, TextAlign::Left);
        draw_pill(c, scene.rect(ID_PREF_NIGHT_USE_SEL), "Use Selected", false, m.hover_id == Some(ID_PREF_NIGHT_USE_SEL), false, false);
        draw_pill(c, scene.rect(ID_PREF_NIGHT_CLEAR), "Clear", false, m.hover_id == Some(ID_PREF_NIGHT_CLEAR), false, false);

        c.label("Schedule Hours", Rect::new(lx, ly + 276.0, lw, 18.0), 11.5, true, TEXT2, 1.0, TextAlign::Left);
        draw_pill(c, scene.rect(ID_PREF_DAY_HR_MINUS), "-", false, m.hover_id == Some(ID_PREF_DAY_HR_MINUS), false, false);
        c.label(&format!("Day {:02}:00", m.settings.behavior.day_hour), Rect::new(lx + 48.0, ly + 300.0, 88.0, 28.0), 12.0, true, TEXT, 1.0, TextAlign::Center);
        draw_pill(c, scene.rect(ID_PREF_DAY_HR_PLUS), "+", false, m.hover_id == Some(ID_PREF_DAY_HR_PLUS), false, false);

        draw_pill(c, scene.rect(ID_PREF_NIGHT_HR_MINUS), "-", false, m.hover_id == Some(ID_PREF_NIGHT_HR_MINUS), false, false);
        c.label(&format!("Night {:02}:00", m.settings.behavior.night_hour), Rect::new(lx + 258.0, ly + 300.0, 88.0, 28.0), 12.0, true, TEXT, 1.0, TextAlign::Center);
        draw_pill(c, scene.rect(ID_PREF_NIGHT_HR_PLUS), "+", false, m.hover_id == Some(ID_PREF_NIGHT_HR_PLUS), false, false);

        sunlit_card(c, scene.right, "Native macOS Architecture");
        let rx = scene.right.x + 16.0;
        let rw = scene.right.w - 32.0;
        let ry = scene.right.y;
        c.label("• Video Engine: AVFoundation (VideoToolbox Zero-Copy)", Rect::new(rx, ry + 56.0, rw, 22.0), 12.0, false, TEXT2, 1.0, TextAlign::Left);
        c.label("• Color Grading: CoreImage GPU Pipeline", Rect::new(rx, ry + 84.0, rw, 22.0), 12.0, false, TEXT2, 1.0, TextAlign::Left);
        c.label("• Web / YouTube: Native WebKit WKWebView", Rect::new(rx, ry + 112.0, rw, 22.0), 12.0, false, TEXT2, 1.0, TextAlign::Left);
        c.label("• Audio Ducking: CoreAudio Per-Process Monitor", Rect::new(rx, ry + 140.0, rw, 22.0), 12.0, false, TEXT2, 1.0, TextAlign::Left);
        c.label("• Studio UI: CoreGraphics + CoreText + AppKit", Rect::new(rx, ry + 168.0, rw, 22.0), 12.0, false, TEXT2, 1.0, TextAlign::Left);
    } else {
        c.label(&format!("Lite Wallpaper v{}", build::VERSION), Rect::new(lx, ly + 62.0, lw, 24.0), 16.0, true, WHITE, 1.0, TextAlign::Left);
        c.label("Pure Rust + macOS Native Engine (AVFoundation · CoreGraphics · WebKit)", Rect::new(lx, ly + 92.0, lw, 20.0), 12.0, false, TEXT2, 1.0, TextAlign::Left);
        c.label("Author: Hasib (@HM-dev3) · MIT Open Source", Rect::new(lx, ly + 120.0, lw, 20.0), 12.0, false, MUTED, 1.0, TextAlign::Left);
        c.label("Closing this Studio window exits UI memory to 0 MB while LiteWallpaperRuntime stays active in your Menu Bar.", Rect::new(lx, ly + 156.0, lw, 24.0), 11.5, false, TEXT2, 1.0, TextAlign::Left);

        sunlit_card(c, scene.right, "Sources & Official Links");
        for (i, src) in WallpaperSources::all.iter().enumerate() {
            let id = ID_SOURCE_LINK_BASE + i as i32;
            draw_pill(c, scene.rect(id), &format!("{} ↗", src.name), false, m.hover_id == Some(id), false, false);
        }
        draw_pill(c, scene.rect(ID_YT_LINK), YOUTUBE_CHANNEL_LINK.label, false, m.hover_id == Some(ID_YT_LINK), false, false);
        for (i, link) in SocialLinks::all.iter().enumerate() {
            let id = ID_SOCIAL_LINK_BASE + i as i32;
            draw_pill(c, scene.rect(id), &format!("{} · {}", link.name, link.subtitle), false, m.hover_id == Some(id), false, false);
        }
    }
}

fn render_desktop_page(c: &mut Canvas, scene: &Scene, m: &RenderModel) {
    sunlit_card(c, scene.center, "");
    for (i, lbl) in ["Menu Bar HUD", "Dynamic Island", "Radial Wheel", "Standby Lock"].iter().enumerate() {
        let id = ID_DT_TAB_BASE + i as i32;
        draw_pill(c, scene.rect(id), lbl, m.desktop_tab == i as i32, m.hover_id == Some(id), false, false);
    }

    let lx = scene.center.x + 16.0;
    let lw = scene.center.w - 32.0;
    let ly = scene.center.y;

    sunlit_card(c, scene.right, "Live Desktop Tool Preview");
    let pr = Rect::new(scene.right.x + 16.0, scene.right.y + 46.0, scene.right.w - 32.0, scene.right.h - 64.0);
    c.fill_rgba(pr, PURE_BLACK, 1.0, 12.0);
    c.stroke_rgba(pr, 12.0, 1.0, WHITE, 0.08);
    if let Some(prev) = &m.preview {
        c.image(prev, pr, ImageFit::Fill, 12.0, 0.45);
    }

    match m.desktop_tab {
        DESKTOP_HUD => {
            draw_pill(c, scene.rect(ID_DT_HUD_ENABLE), if m.hud.enabled { "Menu Bar Live HUD: Enabled" } else { "Menu Bar Live HUD: Disabled" }, m.hud.enabled, m.hover_id == Some(ID_DT_HUD_ENABLE), false, false);
            c.label("Visible Metrics", Rect::new(lx, ly + 96.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
            for (id, on, lbl) in [
                (ID_DT_HUD_CPU, m.hud.show_cpu, "CPU"),
                (ID_DT_HUD_RAM, m.hud.show_ram, "RAM"),
                (ID_DT_HUD_GPU, m.hud.show_gpu, "GPU"),
                (ID_DT_HUD_NET, m.hud.show_net, "NET"),
                (ID_DT_HUD_SSD, m.hud.show_ssd, "SSD"),
            ] {
                draw_pill(c, scene.rect(id), lbl, on, m.hover_id == Some(id), false, false);
            }
            c.label("Refresh Cadence", Rect::new(lx, ly + 154.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
            for (i, (ms, lbl)) in [(500u16, "0.5s"), (1000, "1.0s"), (2000, "2.0s")].iter().enumerate() {
                let id = ID_DT_HUD_RATE_BASE + i as i32;
                draw_pill(c, scene.rect(id), lbl, m.hud.refresh_ms == *ms, m.hover_id == Some(id), false, false);
            }
            c.label("RAM Unit", Rect::new(lx, ly + 214.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
            for (i, (u, lbl)) in [("pct", "Percent %"), ("gb", "Used GB"), ("used_total", "Used / Total")].iter().enumerate() {
                let id = ID_DT_HUD_RAM_UNIT_BASE + i as i32;
                draw_pill(c, scene.rect(id), lbl, m.hud.ram_unit == *u, m.hover_id == Some(id), false, false);
            }

            // Menu Bar HUD mockup in preview
            let bar = Rect::new(pr.x, pr.y, pr.w, 34.0);
            c.fill_rgba(bar, 0x101012, 0.90, 10.0);
            c.label_styled(
                if m.hud.enabled { "◈ CPU 12% · RAM 42% · GPU 4% · NET 12K" } else { "◈ Lite Wallpaper (Menu Bar Icon Only)" },
                Rect::new(bar.x + 12.0, bar.y, bar.w - 24.0, bar.h),
                11.0,
                true,
                true,
                false,
                WHITE,
                0.95,
                TextAlign::Right,
            );
        }
        DESKTOP_ISLAND => {
            draw_pill(c, scene.rect(ID_DT_ISL_ENABLE), if m.top_bar.enabled { "Dynamic Island: On" } else { "Dynamic Island: Off" }, m.top_bar.enabled, m.hover_id == Some(ID_DT_ISL_ENABLE), false, false);
            draw_pill(c, scene.rect(ID_DT_ISL_24H), if m.top_bar.clock_24h { "24h Clock" } else { "12h Clock" }, m.top_bar.clock_24h, m.hover_id == Some(ID_DT_ISL_24H), false, false);

            c.label("Shape", Rect::new(lx, ly + 96.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
            for (i, &(id_str, lbl)) in TOP_BAR_MODES.iter().enumerate() {
                let id = ID_DT_ISL_MODE_BASE + i as i32;
                draw_pill(c, scene.rect(id), lbl, m.top_bar.mode == id_str, m.hover_id == Some(id), false, false);
            }
            c.label("Surface", Rect::new(lx, ly + 150.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
            for (i, &(id_str, lbl)) in TOP_BAR_SURFACES.iter().enumerate() {
                let id = ID_DT_ISL_SURF_BASE + i as i32;
                draw_pill(c, scene.rect(id), lbl, m.top_bar.surface == id_str, m.hover_id == Some(id), false, false);
            }
            c.label("Mascot", Rect::new(lx, ly + 204.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
            for (i, &(id_str, lbl)) in TOP_BAR_MASCOTS.iter().enumerate() {
                let id = ID_DT_ISL_MASCOT_BASE + i as i32;
                draw_pill(c, scene.rect(id), lbl, m.top_bar.mascot == id_str, m.hover_id == Some(id), false, false);
            }
            c.label("Ambient Aura Glow", Rect::new(lx, ly + 254.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
            for (i, &(id_str, lbl, _)) in TOP_BAR_GLOW_THEMES.iter().enumerate() {
                let id = ID_DT_ISL_GLOW_BASE + i as i32;
                draw_pill(c, scene.rect(id), lbl, m.top_bar.glow_theme == id_str, m.hover_id == Some(id), false, false);
            }
            for (i, (pos_id, lbl)) in [("top-left", "Top L"), ("top-center", "Top C"), ("top-right", "Top R"), ("bottom-center", "Bot C")].iter().enumerate() {
                let id = ID_DT_ISL_POS_BASE + i as i32;
                draw_pill(c, scene.rect(id), lbl, m.top_bar.position == *pos_id, m.hover_id == Some(id), false, false);
            }

            // Island preview pill
            let glow_rgb = TOP_BAR_GLOW_THEMES.iter().find(|x| x.0 == m.top_bar.glow_theme).map(|x| x.2).unwrap_or(0xA86BFF);
            let ir = Rect::new(pr.x + (pr.w - 230.0) * 0.5, pr.y + 22.0, 230.0, 40.0);
            c.stroke_rgba(Rect::new(ir.x - 2.0, ir.y - 2.0, ir.w + 4.0, ir.h + 4.0), 22.0, 3.0, glow_rgb, 0.38);
            c.fill_rgba(ir, 0x0A0A0C, 0.94, 20.0);
            c.stroke_rgba(ir, 20.0, 1.0, WHITE, 0.20);
            c.label(&format!("●  {}  ·  {}", m.top_bar.mode.to_uppercase(), m.top_bar.mascot), ir, 12.0, true, WHITE, 0.95, TextAlign::Center);
        }
        DESKTOP_RADIAL => {
            draw_pill(c, scene.rect(ID_DT_RAD_ENABLE), if m.radial.enabled { "Radial Wheel: Enabled" } else { "Radial Wheel: Disabled" }, m.radial.enabled, m.hover_id == Some(ID_DT_RAD_ENABLE), false, false);
            draw_pill(c, scene.rect(ID_DT_RAD_TOGGLE_NOW), "Toggle Radial Wheel Now", false, m.hover_id == Some(ID_DT_RAD_TOGGLE_NOW), false, true);
            let hk_txt = if m.capturing_hotkey == Some(ID_DT_RAD_HOTKEY) {
                "Press Shortcut...".to_string()
            } else {
                format!("Trigger: {}", m.radial.hotkey)
            };
            draw_pill(c, scene.rect(ID_DT_RAD_HOTKEY), &hk_txt, m.capturing_hotkey == Some(ID_DT_RAD_HOTKEY), m.hover_id == Some(ID_DT_RAD_HOTKEY), false, false);

            let cx = pr.x + pr.w * 0.5;
            let cy = pr.y + pr.h * 0.5;
            c.circle(cx, cy, 96.0, 0x0C0C0E, 0.90);
            c.circle(cx, cy, 32.0, 0x1A1A1E, 0.96);
            c.label("WHEEL", Rect::new(cx - 30.0, cy - 10.0, 60.0, 20.0), 10.5, true, WHITE, 0.95, TextAlign::Center);
        }
        DESKTOP_STANDBY => {
            draw_pill(c, scene.rect(ID_DT_LS_STANDBY_NOW), "Launch Live Standby", false, m.hover_id == Some(ID_DT_LS_STANDBY_NOW), false, true);
            draw_pill(c, scene.rect(ID_DT_LS_SYNC_NOW), "Sync macOS Wallpaper", false, m.hover_id == Some(ID_DT_LS_SYNC_NOW), false, false);
            c.label("Standby Clock Style", Rect::new(lx, ly + 106.0, lw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
            for (i, &(id_str, lbl)) in LOCK_CLOCK_STYLES.iter().enumerate() {
                let id = ID_DT_LS_STYLE_BASE + i as i32;
                draw_pill(c, scene.rect(id), lbl, m.lock_screen.clock_style == id_str, m.hover_id == Some(id), false, false);
            }
            draw_pill(c, scene.rect(ID_DT_LS_24H), if m.lock_screen.clock_24h { "24h Clock" } else { "12h Clock" }, m.lock_screen.clock_24h, m.hover_id == Some(ID_DT_LS_24H), false, false);
            draw_pill(c, scene.rect(ID_DT_LS_LOCK_WAKE), "Lock macOS on Wake", m.lock_screen.lock_windows_on_wake, m.hover_id == Some(ID_DT_LS_LOCK_WAKE), false, false);

            c.label_styled(
                "15:42",
                Rect::new(pr.x, pr.y + pr.h * 0.30, pr.w, 64.0),
                54.0,
                true,
                m.lock_screen.clock_style == "mono",
                m.lock_screen.clock_style == "editorial",
                WHITE,
                0.96,
                TextAlign::Center,
            );
            c.label("Live Standby Overlay", Rect::new(pr.x, pr.y + pr.h * 0.52, pr.w, 24.0), 13.0, false, TEXT2, 0.90, TextAlign::Center);
        }
        _ => {}
    }
}

fn render_widgets_page(c: &mut Canvas, scene: &Scene, m: &RenderModel) {
    sunlit_card(c, scene.center, "54-Widget Catalog (Click to Add)");
    draw_pill(c, scene.rect(ID_WGT_ENABLE), if m.widgets.enabled { "Enabled" } else { "Disabled" }, m.widgets.enabled, m.hover_id == Some(ID_WGT_ENABLE), false, false);
    draw_pill(c, scene.rect(ID_WGT_LOCK_ALL), if m.widgets.global_locked { "Locked" } else { "Unlocked" }, m.widgets.global_locked, m.hover_id == Some(ID_WGT_LOCK_ALL), false, false);
    draw_pill(c, scene.rect(ID_WGT_STARTER), "Starter Pack", false, m.hover_id == Some(ID_WGT_STARTER), false, false);
    draw_pill(c, scene.rect(ID_WGT_CLEAR), "Clear All", false, m.hover_id == Some(ID_WGT_CLEAR), false, false);

    for (i, &(_, lbl)) in WIDGET_CATEGORIES.iter().enumerate() {
        let id = ID_WGT_CAT_BASE + i as i32;
        draw_pill(c, scene.rect(id), lbl, m.widget_category_idx == i, m.hover_id == Some(id), false, false);
    }

    let cat_r = scene.rect(ID_WGT_CATALOG_LIST);
    c.fill_rgba(cat_r, WELL, 1.0, 10.0);
    c.stroke_rgba(cat_r, 10.0, 1.0, WHITE, 0.06);
    c.push_clip(cat_r, 10.0);
    let entries = filtered_widget_catalog(m.widget_category_idx);
    let row_h = 46.0;
    for (i, entry) in entries.iter().enumerate() {
        let ry = cat_r.y + 6.0 + i as f32 * row_h - m.widget_catalog_scroll;
        if ry + row_h < cat_r.y || ry > cat_r.bottom() {
            continue;
        }
        let rr = Rect::new(cat_r.x + 8.0, ry, cat_r.w - 16.0, row_h - 4.0);
        c.fill_rgba(rr, SURFACE, 1.0, 8.0);
        c.label(&format!("#{} {}", entry.number, entry.name), Rect::new(rr.x + 12.0, rr.y + 4.0, rr.w - 92.0, 18.0), 11.5, true, TEXT, 1.0, TextAlign::Left);
        c.label(entry.summary, Rect::new(rr.x + 12.0, rr.y + 22.0, rr.w - 92.0, 15.0), 10.0, false, MUTED, 1.0, TextAlign::Left);
        c.label("+ Add", Rect::new(rr.right() - 62.0, rr.y, 52.0, rr.h), 11.0, true, WHITE_HI, 1.0, TextAlign::Right);
    }
    c.pop_clip();

    sunlit_card(c, scene.right, &format!("Active Widgets ({})", m.widgets.widgets.len()));
    let act_r = scene.rect(ID_WGT_ACTIVE_LIST);
    c.fill_rgba(act_r, WELL, 1.0, 10.0);
    c.stroke_rgba(act_r, 10.0, 1.0, WHITE, 0.06);
    c.push_clip(act_r, 10.0);
    for (i, w) in m.widgets.widgets.iter().enumerate() {
        let rr = Rect::new(act_r.x + 8.0, act_r.y + 6.0 + i as f32 * 36.0, act_r.w - 16.0, 32.0);
        let sel = i == m.selected_widget_idx;
        c.fill_rgba(rr, if sel { SURFACE_ACTIVE } else { SURFACE }, 1.0, 7.0);
        if sel {
            c.stroke_rgba(rr, 7.0, 1.0, WHITE, 0.25);
        }
        c.label(&w.kind, Rect::new(rr.x + 10.0, rr.y, rr.w - 120.0, rr.h), 11.5, sel, TEXT, 1.0, TextAlign::Left);
        c.label_styled(&format!("{}% · {}", w.scale_pct, w.surface), Rect::new(rr.right() - 115.0, rr.y, 105.0, rr.h), 10.0, false, true, false, TEXT2, 1.0, TextAlign::Right);
    }
    c.pop_clip();

    let selected_w: Option<&WidgetInstance> = m.widgets.widgets.get(m.selected_widget_idx);
    let rx = scene.right.x + 16.0;
    let rw = scene.right.w - 32.0;
    let iy = act_r.bottom() + 14.0;

    c.label("Surface", Rect::new(rx, iy, rw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
    for (i, &(s_id, s_lbl)) in WIDGET_SURFACES.iter().enumerate() {
        let id = ID_WGT_SURF_BASE + i as i32;
        let active = selected_w.is_some_and(|w| w.surface == s_id);
        draw_pill(c, scene.rect(id), s_lbl, active, m.hover_id == Some(id), false, false);
    }
    c.label("Accent Palette", Rect::new(rx, iy + 50.0, rw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
    for (i, &(name, rgb)) in WIDGET_ACCENT_PRESETS.iter().enumerate() {
        let id = ID_WGT_ACCENT_BASE + i as i32;
        let active = selected_w.is_some_and(|w| w.accent_rgb == rgb);
        draw_pill(c, scene.rect(id), name, active, m.hover_id == Some(id), false, false);
    }
    draw_pill(c, scene.rect(ID_WGT_SCALE_MINUS), "-", false, m.hover_id == Some(ID_WGT_SCALE_MINUS), false, false);
    let sc_txt = selected_w.map(|w| format!("Scale {}%", w.scale_pct)).unwrap_or_else(|| "Scale --".into());
    c.label(&sc_txt, Rect::new(rx + 56.0, iy + 118.0, 88.0, 28.0), 11.5, true, TEXT, 1.0, TextAlign::Center);
    draw_pill(c, scene.rect(ID_WGT_SCALE_PLUS), "+", false, m.hover_id == Some(ID_WGT_SCALE_PLUS), false, false);
    draw_pill(c, scene.rect(ID_WGT_REMOVE_SEL), "Remove", false, m.hover_id == Some(ID_WGT_REMOVE_SEL), false, false);

    c.label("Quick Snap Position", Rect::new(rx, iy + 150.0, rw, 16.0), 11.0, true, TEXT2, 1.0, TextAlign::Left);
    for (i, lbl) in ["Top L", "Top C", "Top R", "Center"].iter().enumerate() {
        let id = ID_WGT_SNAP_BASE + i as i32;
        draw_pill(c, scene.rect(id), lbl, false, m.hover_id == Some(id), false, false);
    }
}
