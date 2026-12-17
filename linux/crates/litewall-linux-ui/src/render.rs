//! Pure Monochrome Sunlit renderer (`R == G == B` everywhere) for `litewall-linux-ui`.

use crate::canvas::{Canvas, ImageFit, Rect, StillImage, TextAlign};
use crate::layout::{
    build_scene, Scene, ID_ADD_WALLPAPER, ID_APPLY_BTN, ID_AUTO_MUTE_FS, ID_AUTO_MUTE_OTHER,
    ID_FILTER_ALL, ID_FILTER_BRIGHTNESS, ID_FILTER_RESET, ID_FIT_CENTER, ID_FIT_FILL, ID_FIT_FIT,
    ID_FIT_STRETCH, ID_FPS_15, ID_FPS_24, ID_FPS_30, ID_FPS_NATIVE, ID_LIBRARY_LIST,
    ID_MODE_DUP, ID_MODE_PER_MON, ID_MODE_SPAN, ID_MUTE_TOGGLE, ID_NAV_WALLPAPER, ID_PAUSE_BTN,
    ID_PLAY_NEXT, ID_PLAY_PREV, ID_PL_ADD_SELECTED, ID_PL_APPLY, ID_PL_CREATE, ID_PL_DELETE,
    ID_PL_ITEMS_LIST, ID_PL_ITEM_DOWN, ID_PL_ITEM_REMOVE, ID_PL_ITEM_UP, ID_PL_LIST, ID_PL_LOOP,
    ID_PL_NEW_INPUT, ID_PL_ROT_BASE, ID_PL_SHUFFLE, ID_PREF_APP_ADD, ID_PREF_APP_CHIP_BASE,
    ID_PREF_APP_INPUT, ID_PREF_APP_QUICK_BASE, ID_PREF_AUTOSTART, ID_PREF_AUTO_OFF,
    ID_PREF_AUTO_SCHED, ID_PREF_AUTO_THEME, ID_PREF_COV_BASE, ID_PREF_DAY_BROWSE,
    ID_PREF_DAY_CLEAR, ID_PREF_DAY_HR_MINUS, ID_PREF_DAY_HR_PLUS, ID_PREF_DAY_USE_SEL,
    ID_PREF_FOC_BASE, ID_PREF_FS_BASE, ID_PREF_HK_BIND_BASE, ID_PREF_HK_RESET,
    ID_PREF_HK_SCHEME_DEF, ID_PREF_HK_SCHEME_FN, ID_PREF_HK_SCHEME_SUPER, ID_PREF_HK_TOGGLE,
    ID_PREF_NIGHT_BROWSE, ID_PREF_NIGHT_CLEAR, ID_PREF_NIGHT_HR_MINUS, ID_PREF_NIGHT_HR_PLUS,
    ID_PREF_NIGHT_USE_SEL, ID_PREF_PLASMA_REATTACH, ID_PREF_PLASMA_RESTORE,
    ID_PREF_PRESET_ALWAYS, ID_PREF_PRESET_BAL, ID_PREF_PRESET_EFF, ID_PREF_PWR_BASE,
    ID_RESTORE_BTN, ID_SEARCH_INPUT, ID_SOCIAL_LINK_BASE, ID_SORT_BTN, ID_SPEED_SLIDER,
    ID_SOURCE_LINK_BASE, ID_SUPPORT_BTN, ID_TAB_ADJUST, ID_TAB_PLAYBACK, ID_TARGET_MONITOR,
    ID_UTIL_FAV, ID_UTIL_OPTIMIZE, ID_UTIL_PIN, ID_UTIL_REMOVE, ID_UTIL_REVEAL, ID_VOLUME_SLIDER,
    INSPECTOR_PLAYBACK, PAGE_PLAYLISTS, PAGE_WALLPAPER,
};
use crate::social_links::{SocialLinks, WallpaperSources, SUPPORT_LINK};
use litewall_core::settings::PlaybackSettings;
use std::path::Path;
use std::sync::Arc;

// Strict pure monochrome black & white palette (R == G == B for every constant).
pub const PURE_BLACK: u32 = 0x000000;
pub const BG: u32 = 0x050505;
pub const SIDEBAR_BG: u32 = 0x080808;
pub const WELL: u32 = 0x0A0A0A;
pub const SURFACE_LO: u32 = 0x0D0D0D;
pub const SURFACE: u32 = 0x111111;
pub const SURFACE_TOP: u32 = 0x171717;
pub const SURFACE_HI: u32 = 0x1C1C1C;
pub const SURFACE_ACTIVE: u32 = 0x222222;
pub const LINE_SOFT: u32 = 0x181818;
pub const LINE: u32 = 0x282828;
pub const LINE_LIT: u32 = 0x454545;
pub const MUTED: u32 = 0x727272;
pub const TEXT2: u32 = 0xA6A6A6;
pub const TEXT: u32 = 0xF5F5F5;
pub const WHITE: u32 = 0xFFFFFF;
pub const WHITE_HI: u32 = 0xE6E6E6;
pub const INK_DARK: u32 = 0x080808;

#[cfg(test)]
pub const PALETTE: &[(&str, u32)] = &[
    ("PURE_BLACK", PURE_BLACK),
    ("BG", BG),
    ("SIDEBAR_BG", SIDEBAR_BG),
    ("WELL", WELL),
    ("SURFACE_LO", SURFACE_LO),
    ("SURFACE", SURFACE),
    ("SURFACE_TOP", SURFACE_TOP),
    ("SURFACE_HI", SURFACE_HI),
    ("SURFACE_ACTIVE", SURFACE_ACTIVE),
    ("LINE_SOFT", LINE_SOFT),
    ("LINE", LINE),
    ("LINE_LIT", LINE_LIT),
    ("MUTED", MUTED),
    ("TEXT2", TEXT2),
    ("TEXT", TEXT),
    ("WHITE", WHITE),
    ("WHITE_HI", WHITE_HI),
    ("INK_DARK", INK_DARK),
];

#[derive(Clone, Default)]
pub struct LibraryRowView {
    pub name: String,
    pub meta: String,
    pub favorite: bool,
    pub pinned: bool,
    pub incompatible: bool,
    pub thumb: Option<Arc<StillImage>>,
}

#[derive(Clone, Default)]
pub struct PlaylistRowView {
    pub name: String,
    pub count: usize,
    pub seconds: u32,
}

#[derive(Clone, Default)]
pub struct RenderModel {
    pub page: i32,
    pub inspector_tab: i32,
    pub hover_id: Option<i32>,
    pub pressed_id: Option<i32>,
    pub focused_input: Option<i32>,

    pub search_query: String,
    pub sort_label: String,
    pub filter_mode: i32,
    pub library_rows: Vec<LibraryRowView>,
    pub selected_library_idx: usize,
    pub library_scroll: f32,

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
    pub settings: PlaybackSettings,

    pub playlists: Vec<PlaylistRowView>,
    pub selected_playlist_idx: usize,
    pub new_playlist_name: String,
    pub pl_loop: bool,
    pub pl_shuffle: bool,
    pub pl_seconds: u32,
    pub pl_items: Vec<String>,
    pub selected_pl_item_idx: usize,

    pub pause_app_input: String,
    pub capturing_hotkey_idx: Option<usize>,
    pub plasma_summary: String,
}

pub fn format_ram_telemetry(ram_mb: Option<u64>) -> String {
    match ram_mb {
        Some(mb) => format!("RAM {mb} MB"),
        None => "RAM --".to_string(),
    }
}

fn sunlit_card(c: &mut Canvas, r: Rect, title: &str) {
    c.fill_rgba(
        Rect::new(r.x + 1.5, r.y + 3.0, r.w, r.h),
        PURE_BLACK,
        0.38,
        10.0,
    );
    c.fill_linear(r, 10.0, (SURFACE_TOP, 1.0), (SURFACE_LO, 1.0));
    c.border_sunlit(
        r,
        10.0,
        1.0,
        (WHITE, 0.22),
        (WHITE, 0.08),
        (WHITE, 0.025),
    );
    c.top_highlight(r, 10.0, 0.16);
    if !title.is_empty() {
        c.label(
            title,
            Rect::new(r.x + 16.0, r.y + 10.0, r.w - 32.0, 22.0),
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
        let fill = if pressed {
            0xCCCCCC
        } else if hover {
            WHITE_HI
        } else {
            WHITE
        };
        c.fill_linear(r, 8.0, (fill, 1.0), (0xD9D9D9, 1.0));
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
    c.fill_rgba(r, bg, 1.0, 7.0);
    if selected {
        c.border_sunlit(
            r,
            7.0,
            1.0,
            (WHITE, 0.45),
            (WHITE, 0.18),
            (WHITE, 0.08),
        );
        c.top_highlight(r, 7.0, 0.14);
    } else {
        c.border_rgba(r, if hover { LINE_LIT } else { LINE }, 1.0, 7.0, 1.0);
    }
    let fg = if selected {
        WHITE
    } else if hover {
        TEXT
    } else {
        TEXT2
    };
    c.label(text, r, 11.5, selected, fg, 1.0, TextAlign::Center);
}

fn draw_coffee_icon(c: &mut Canvas, x: f32, y: f32) {
    c.line(x + 3.2, y + 0.5, x + 3.8, y + 3.0, WHITE, 1.0, 1.0);
    c.line(x + 6.4, y + 0.5, x + 7.0, y + 3.0, WHITE, 1.0, 1.0);
    c.border_rgba(Rect::new(x + 1.5, y + 4.2, 7.2, 5.4), WHITE, 1.0, 1.8, 1.2);
    c.border_rgba(Rect::new(x + 8.3, y + 5.0, 2.7, 3.2), WHITE, 1.0, 1.2, 1.1);
    c.line(x + 0.5, y + 10.6, x + 9.8, y + 10.6, WHITE, 1.0, 1.2);
}

fn draw_support_pill(c: &mut Canvas, r: Rect, hover: bool, pressed: bool) {
    let (top, bot) = if pressed {
        (SURFACE, SURFACE_LO)
    } else if hover {
        (SURFACE_ACTIVE, SURFACE_HI)
    } else {
        (SURFACE_HI, SURFACE)
    };
    c.fill_linear(r, 14.0, (top, 0.96), (bot, 0.98));
    c.border_sunlit(
        r,
        14.0,
        1.2,
        (WHITE, if hover { 0.88 } else { 0.50 }),
        (WHITE, if hover { 0.45 } else { 0.22 }),
        (WHITE, if hover { 0.16 } else { 0.08 }),
    );
    c.top_highlight(r, 14.0, if hover { 0.28 } else { 0.16 });
    let icon_y = r.y + (r.h - 11.0) * 0.5;
    draw_coffee_icon(c, r.x + 11.0, icon_y);
    c.label(
        SUPPORT_LINK.label,
        Rect::new(r.x + 24.0, r.y, r.w - 30.0, r.h),
        10.5,
        true,
        WHITE,
        1.0,
        TextAlign::Center,
    );
}

fn draw_input(
    c: &mut Canvas,
    r: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
) {
    c.fill_rgba(r, WELL, 1.0, 7.0);
    c.border_rgba(r, if focused { WHITE } else { LINE }, if focused { 0.7 } else { 1.0 }, 7.0, 1.0);
    let shown = if text.is_empty() { placeholder } else { text };
    let color = if text.is_empty() { MUTED } else { TEXT };
    c.label(
        shown,
        Rect::new(r.x + 10.0, r.y, (r.w - 20.0).max(4.0), r.h),
        11.5,
        false,
        color,
        1.0,
        TextAlign::Left,
    );
}

fn draw_slider(c: &mut Canvas, r: Rect, label: &str, value_str: &str, frac: f32) {
    c.label(
        label,
        Rect::new(r.x, r.y - 17.0, r.w * 0.65, 16.0),
        11.0,
        false,
        TEXT2,
        1.0,
        TextAlign::Left,
    );
    c.label(
        value_str,
        Rect::new(r.x + r.w * 0.65, r.y - 17.0, r.w * 0.35, 16.0),
        11.0,
        true,
        TEXT,
        1.0,
        TextAlign::Right,
    );
    let track_h = 5.0;
    let ty = r.y + (r.h - track_h) * 0.5;
    c.fill_rgba(Rect::new(r.x, ty, r.w, track_h), LINE, 1.0, 2.5);
    let f = frac.clamp(0.0, 1.0);
    let fill_w = (r.w * f).max(track_h);
    c.fill_rgba(Rect::new(r.x, ty, fill_w, track_h), WHITE, 0.85, 2.5);
    let knob_x = r.x + r.w * f;
    c.circle(knob_x, ty + track_h * 0.5, 6.5, WHITE, 1.0);
}

fn fit_from_str(s: &str) -> ImageFit {
    match s {
        "fit" => ImageFit::Fit,
        "stretch" => ImageFit::Stretch,
        "center" => ImageFit::Center,
        _ => ImageFit::Fill,
    }
}

pub fn render_ui(c: &mut Canvas, m: &RenderModel) -> Scene {
    let (lw, lh) = c.logical_size();
    let scene = build_scene(lw, lh, m.page, m.inspector_tab);
    c.clear(BG);

    // Sidebar surface
    c.fill_rgba(scene.sidebar, SIDEBAR_BG, 1.0, 0.0);
    c.line(
        scene.sidebar.right(),
        0.0,
        scene.sidebar.right(),
        scene.sidebar.bottom(),
        LINE,
        1.0,
        1.0,
    );

    // Brand header
    if let Some(brand) = &m.brand {
        c.blit_image(brand, Rect::new(16.0, 14.0, 28.0, 28.0), ImageFit::Fit, 6.0);
    } else {
        c.fill_rgba(Rect::new(16.0, 14.0, 28.0, 28.0), WHITE, 1.0, 6.0);
    }
    c.label(
        "Lite Wallpaper",
        Rect::new(52.0, 12.0, 180.0, 20.0),
        14.0,
        true,
        WHITE,
        1.0,
        TextAlign::Left,
    );
    c.label(
        "KDE Plasma • Native Linux",
        Rect::new(52.0, 31.0, 180.0, 14.0),
        10.0,
        false,
        MUTED,
        1.0,
        TextAlign::Left,
    );

    // Nav tabs
    for (idx, title) in ["Wallpaper", "Playlists", "Preferences"].into_iter().enumerate() {
        let id = ID_NAV_WALLPAPER + idx as i32;
        draw_pill(
            c,
            scene.rect(id),
            title,
            m.page == idx as i32,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }

    // Search + Sort + Filters
    c.label(
        "LIBRARY",
        Rect::new(16.0, 184.0, 140.0, 16.0),
        10.0,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    draw_input(
        c,
        scene.rect(ID_SEARCH_INPUT),
        &m.search_query,
        "Search...",
        m.focused_input == Some(ID_SEARCH_INPUT),
    );
    draw_pill(
        c,
        scene.rect(ID_SORT_BTN),
        &m.sort_label,
        false,
        m.hover_id == Some(ID_SORT_BTN),
        m.pressed_id == Some(ID_SORT_BTN),
        false,
    );

    for (idx, lbl) in ["All", "Starred", "Recent"].into_iter().enumerate() {
        let id = ID_FILTER_ALL + idx as i32;
        draw_pill(
            c,
            scene.rect(id),
            lbl,
            m.filter_mode == idx as i32,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }

    // Library list well
    let list_r = scene.rect(ID_LIBRARY_LIST);
    c.fill_rgba(list_r, WELL, 1.0, 8.0);
    c.border_rgba(list_r, LINE_SOFT, 1.0, 8.0, 1.0);
    c.push_clip(list_r);
    let row_h = 56.0f32;
    let offset = m.library_scroll.max(0.0);
    if m.library_rows.is_empty() {
        c.label(
            "Drop files or click Add",
            list_r,
            11.0,
            false,
            MUTED,
            1.0,
            TextAlign::Center,
        );
    } else {
        for (idx, row) in m.library_rows.iter().enumerate() {
            let ry = list_r.y + 4.0 + idx as f32 * row_h - offset;
            if ry + row_h < list_r.y || ry > list_r.bottom() {
                continue;
            }
            let row_r = Rect::new(list_r.x + 4.0, ry, list_r.w - 8.0, row_h - 4.0);
            let sel = idx == m.selected_library_idx;
            c.fill_rgba(row_r, if sel { SURFACE_ACTIVE } else { SURFACE }, 1.0, 6.0);
            if sel {
                c.border_sunlit(
                    row_r,
                    6.0,
                    1.0,
                    (WHITE, 0.35),
                    (WHITE, 0.14),
                    (WHITE, 0.05),
                );
            }
            let thumb_r = Rect::new(row_r.x + 6.0, row_r.y + 6.0, 52.0, row_r.h - 12.0);
            if let Some(th) = &row.thumb {
                c.blit_image(th, thumb_r, ImageFit::Fill, 4.0);
            } else {
                c.fill_rgba(thumb_r, SURFACE_HI, 1.0, 4.0);
            }
            let badge = if row.pinned {
                " [Pin]"
            } else if row.favorite {
                " *"
            } else if row.incompatible {
                " [!]"
            } else {
                ""
            };
            let title = format!("{}{}", row.name, badge);
            c.label(
                &title,
                Rect::new(thumb_r.right() + 8.0, row_r.y + 6.0, row_r.w - 72.0, 18.0),
                11.0,
                sel,
                if sel { WHITE } else { TEXT },
                1.0,
                TextAlign::Left,
            );
            c.label(
                &row.meta,
                Rect::new(thumb_r.right() + 8.0, row_r.y + 26.0, row_r.w - 72.0, 16.0),
                9.5,
                false,
                MUTED,
                1.0,
                TextAlign::Left,
            );
        }
    }
    c.pop_clip();

    // Library utilities + Add CTA
    for (id, txt) in [
        (ID_UTIL_FAV, "Star"),
        (ID_UTIL_PIN, "Pin"),
        (ID_UTIL_OPTIMIZE, "Opt"),
        (ID_UTIL_REVEAL, "Dir"),
        (ID_UTIL_REMOVE, "Del"),
    ] {
        draw_pill(
            c,
            scene.rect(id),
            txt,
            false,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }
    draw_pill(
        c,
        scene.rect(ID_ADD_WALLPAPER),
        "+ Add Wallpaper...",
        false,
        m.hover_id == Some(ID_ADD_WALLPAPER),
        m.pressed_id == Some(ID_ADD_WALLPAPER),
        true,
    );

    // Top Page Title
    let page_title = match m.page {
        PAGE_WALLPAPER => "Wallpaper Studio",
        PAGE_PLAYLISTS => "Playlists & Rotation",
        _ => "Preferences & System",
    };
    c.label(
        page_title,
        Rect::new(scene.center.x, 12.0, 340.0, 26.0),
        16.0,
        true,
        WHITE,
        1.0,
        TextAlign::Left,
    );

    // Error banner if any
    let support_r = scene.rect(ID_SUPPORT_BTN);
    if !m.error_banner.is_empty() {
        let banner_w = (support_r.x - 10.0 - scene.right.x).max(80.0);
        let er = Rect::new(scene.right.x, 12.0, banner_w, 26.0);
        c.fill_rgba(er, SURFACE_HI, 1.0, 6.0);
        c.border_rgba(er, WHITE, 0.45, 6.0, 1.0);
        c.label(&m.error_banner, er, 11.0, false, WHITE, 1.0, TextAlign::Center);
    }
    draw_support_pill(
        c,
        support_r,
        m.hover_id == Some(ID_SUPPORT_BTN),
        m.pressed_id == Some(ID_SUPPORT_BTN),
    );

    match m.page {
        PAGE_WALLPAPER => render_wallpaper_page(c, &scene, m),
        PAGE_PLAYLISTS => render_playlists_page(c, &scene, m),
        _ => render_preferences_page(c, &scene, m),
    }

    // Footer bar
    c.fill_rgba(scene.footer, SIDEBAR_BG, 1.0, 0.0);
    c.line(
        0.0,
        scene.footer.y,
        scene.footer.w,
        scene.footer.y,
        LINE,
        1.0,
        1.0,
    );

    let dot_color = if m.playing {
        WHITE
    } else if m.paused {
        TEXT2
    } else {
        MUTED
    };
    c.circle(26.0, scene.footer.y + 34.0, 4.5, dot_color, 1.0);
    c.label(
        &m.status_line,
        Rect::new(40.0, scene.footer.y + 18.0, 420.0, 32.0),
        12.0,
        true,
        TEXT,
        1.0,
        TextAlign::Left,
    );

    // RAM-only Telemetry Pill (strictly never shows GPU!)
    let apply_r = scene.rect(ID_APPLY_BTN);
    let tel_w = 112.0;
    let tel_r = Rect::new(apply_r.x - tel_w - 14.0, scene.footer.y + 19.0, tel_w, 30.0);
    c.fill_rgba(tel_r, WELL, 1.0, 15.0);
    c.border_rgba(tel_r, LINE, 1.0, 15.0, 1.0);
    c.label(
        &format_ram_telemetry(m.telemetry_ram_mb),
        tel_r,
        11.0,
        true,
        TEXT2,
        1.0,
        TextAlign::Center,
    );

    draw_pill(
        c,
        apply_r,
        "Apply",
        false,
        m.hover_id == Some(ID_APPLY_BTN),
        m.pressed_id == Some(ID_APPLY_BTN),
        true,
    );
    draw_pill(
        c,
        scene.rect(ID_PAUSE_BTN),
        if m.paused { "Resume" } else { "Pause" },
        false,
        m.hover_id == Some(ID_PAUSE_BTN),
        m.pressed_id == Some(ID_PAUSE_BTN),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_RESTORE_BTN),
        "Restore Desktop",
        false,
        m.hover_id == Some(ID_RESTORE_BTN),
        m.pressed_id == Some(ID_RESTORE_BTN),
        false,
    );

    scene
}

fn render_wallpaper_page(c: &mut Canvas, scene: &Scene, m: &RenderModel) {
    sunlit_card(c, scene.preview, "");
    let inner = Rect::new(
        scene.preview.x + 12.0,
        scene.preview.y + 12.0,
        scene.preview.w - 24.0,
        scene.preview.h - 24.0,
    );
    c.fill_rgba(inner, PURE_BLACK, 1.0, 8.0);
    if let Some(prev) = &m.preview {
        c.blit_image(prev, inner, fit_from_str(&m.preview_fit), 8.0);
    } else {
        c.label(
            "Select or add a video, GIF, or image wallpaper",
            inner,
            13.0,
            false,
            MUTED,
            1.0,
            TextAlign::Center,
        );
    }

    sunlit_card(c, scene.info_strip, "");
    c.label(
        if m.filename.is_empty() {
            "No wallpaper selected"
        } else {
            &m.filename
        },
        Rect::new(
            scene.info_strip.x + 16.0,
            scene.info_strip.y + 12.0,
            scene.info_strip.w - 32.0,
            22.0,
        ),
        13.0,
        true,
        WHITE,
        1.0,
        TextAlign::Left,
    );
    c.label(
        &m.info_line,
        Rect::new(
            scene.info_strip.x + 16.0,
            scene.info_strip.y + 38.0,
            scene.info_strip.w - 180.0,
            20.0,
        ),
        11.0,
        false,
        TEXT2,
        1.0,
        TextAlign::Left,
    );
    c.label(
        &m.compatibility,
        Rect::new(
            scene.info_strip.right() - 160.0,
            scene.info_strip.y + 38.0,
            144.0,
            20.0,
        ),
        11.0,
        true,
        TEXT,
        1.0,
        TextAlign::Right,
    );

    // Inspector Right Pane
    sunlit_card(c, scene.right, "Inspector");
    draw_pill(
        c,
        scene.rect(ID_TAB_PLAYBACK),
        "Playback",
        m.inspector_tab == INSPECTOR_PLAYBACK,
        m.hover_id == Some(ID_TAB_PLAYBACK),
        m.pressed_id == Some(ID_TAB_PLAYBACK),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_TAB_ADJUST),
        "Adjust",
        m.inspector_tab != INSPECTOR_PLAYBACK,
        m.hover_id == Some(ID_TAB_ADJUST),
        m.pressed_id == Some(ID_TAB_ADJUST),
        false,
    );

    if m.inspector_tab == INSPECTOR_PLAYBACK {
        let r0 = scene.rect(ID_MODE_PER_MON);
        c.label(
            "DISPLAY LAYOUT",
            Rect::new(r0.x, r0.y - 18.0, 200.0, 16.0),
            10.0,
            true,
            MUTED,
            1.0,
            TextAlign::Left,
        );
        for (id, mode, lbl) in [
            (ID_MODE_PER_MON, "per-monitor", "Per-Monitor"),
            (ID_MODE_DUP, "duplicate", "Duplicate"),
            (ID_MODE_SPAN, "span", "Span"),
        ] {
            draw_pill(
                c,
                scene.rect(id),
                lbl,
                m.monitor_mode == mode,
                m.hover_id == Some(id),
                m.pressed_id == Some(id),
                false,
            );
        }

        let mon_txt = format!("Target Output: {}", m.target_monitor);
        draw_pill(
            c,
            scene.rect(ID_TARGET_MONITOR),
            &mon_txt,
            false,
            m.hover_id == Some(ID_TARGET_MONITOR),
            m.pressed_id == Some(ID_TARGET_MONITOR),
            false,
        );

        let f0 = scene.rect(ID_FIT_FILL);
        c.label(
            "FIT MODE",
            Rect::new(f0.x, f0.y - 18.0, 200.0, 16.0),
            10.0,
            true,
            MUTED,
            1.0,
            TextAlign::Left,
        );
        for (id, fit, lbl) in [
            (ID_FIT_FILL, "fill", "Fill"),
            (ID_FIT_FIT, "fit", "Fit"),
            (ID_FIT_STRETCH, "stretch", "Stretch"),
            (ID_FIT_CENTER, "center", "Center"),
        ] {
            draw_pill(
                c,
                scene.rect(id),
                lbl,
                m.preview_fit == fit,
                m.hover_id == Some(id),
                m.pressed_id == Some(id),
                false,
            );
        }

        let sp = scene.rect(ID_SPEED_SLIDER);
        let speed_frac = ((m.settings.rate_milli as f32 / 1000.0) - 0.25) / 1.75;
        let speed_lbl = format!("{:.2}x", m.settings.rate_milli as f32 / 1000.0);
        draw_slider(c, sp, "Playback Speed", &speed_lbl, speed_frac);

        let c0 = scene.rect(ID_FPS_NATIVE);
        c.label(
            "FPS CAP",
            Rect::new(c0.x, c0.y - 18.0, 200.0, 16.0),
            10.0,
            true,
            MUTED,
            1.0,
            TextAlign::Left,
        );
        for (id, fps, lbl) in [
            (ID_FPS_NATIVE, 0u32, "Native"),
            (ID_FPS_30, 30, "30"),
            (ID_FPS_24, 24, "24"),
            (ID_FPS_15, 15, "15"),
        ] {
            draw_pill(
                c,
                scene.rect(id),
                lbl,
                m.settings.fps_cap == fps,
                m.hover_id == Some(id),
                m.pressed_id == Some(id),
                false,
            );
        }

        let au = scene.rect(ID_MUTE_TOGGLE);
        c.label(
            "AUDIO",
            Rect::new(au.x, au.y - 18.0, 200.0, 16.0),
            10.0,
            true,
            MUTED,
            1.0,
            TextAlign::Left,
        );
        draw_pill(
            c,
            au,
            if m.settings.audio.muted {
                "Muted"
            } else {
                "Unmuted"
            },
            !m.settings.audio.muted,
            m.hover_id == Some(ID_MUTE_TOGGLE),
            m.pressed_id == Some(ID_MUTE_TOGGLE),
            false,
        );
        let vol_r = scene.rect(ID_VOLUME_SLIDER);
        draw_slider(
            c,
            vol_r,
            "Volume",
            &format!("{}%", m.settings.audio.volume),
            m.settings.audio.volume as f32 / 100.0,
        );
        draw_pill(
            c,
            scene.rect(ID_AUTO_MUTE_OTHER),
            "Duck Other Audio",
            m.settings.audio.auto_mute_other_audio,
            m.hover_id == Some(ID_AUTO_MUTE_OTHER),
            m.pressed_id == Some(ID_AUTO_MUTE_OTHER),
            false,
        );
        draw_pill(
            c,
            scene.rect(ID_AUTO_MUTE_FS),
            "Mute Fullscreen",
            m.settings.audio.auto_mute_fullscreen,
            m.hover_id == Some(ID_AUTO_MUTE_FS),
            m.pressed_id == Some(ID_AUTO_MUTE_FS),
            false,
        );
        let prev_r = scene.rect(ID_PLAY_PREV);
        if prev_r.w > 0.0 {
            draw_pill(
                c,
                prev_r,
                "Previous",
                false,
                m.hover_id == Some(ID_PLAY_PREV),
                m.pressed_id == Some(ID_PLAY_PREV),
                false,
            );
            draw_pill(
                c,
                scene.rect(ID_PLAY_NEXT),
                "Next",
                false,
                m.hover_id == Some(ID_PLAY_NEXT),
                m.pressed_id == Some(ID_PLAY_NEXT),
                false,
            );
        }
    } else {
        let names = ["Brightness", "Contrast", "Saturation", "Hue", "Sharpness"];
        for i in 0..5 {
            let v = m.settings.visual.values[i];
            let frac = if i == 4 {
                v as f32 / 100.0
            } else {
                (v + 100) as f32 / 200.0
            };
            draw_slider(
                c,
                scene.rect(ID_FILTER_BRIGHTNESS + i as i32),
                names[i],
                &format!("{v}"),
                frac,
            );
        }
        draw_pill(
            c,
            scene.rect(ID_FILTER_RESET),
            "Reset Color Filters",
            false,
            m.hover_id == Some(ID_FILTER_RESET),
            m.pressed_id == Some(ID_FILTER_RESET),
            false,
        );
    }
}

fn render_playlists_page(c: &mut Canvas, scene: &Scene, m: &RenderModel) {
    sunlit_card(c, scene.center, "Saved Playlists");
    draw_input(
        c,
        scene.rect(ID_PL_NEW_INPUT),
        &m.new_playlist_name,
        "New playlist name...",
        m.focused_input == Some(ID_PL_NEW_INPUT),
    );
    draw_pill(
        c,
        scene.rect(ID_PL_CREATE),
        "Create",
        false,
        m.hover_id == Some(ID_PL_CREATE),
        m.pressed_id == Some(ID_PL_CREATE),
        true,
    );
    draw_pill(
        c,
        scene.rect(ID_PL_DELETE),
        "Delete",
        false,
        m.hover_id == Some(ID_PL_DELETE),
        m.pressed_id == Some(ID_PL_DELETE),
        false,
    );

    let pl_r = scene.rect(ID_PL_LIST);
    c.fill_rgba(pl_r, WELL, 1.0, 8.0);
    c.border_rgba(pl_r, LINE_SOFT, 1.0, 8.0, 1.0);
    c.push_clip(pl_r);
    if m.playlists.is_empty() {
        c.label(
            "Create a playlist to rotate wallpapers",
            pl_r,
            11.5,
            false,
            MUTED,
            1.0,
            TextAlign::Center,
        );
    } else {
        for (idx, pl) in m.playlists.iter().enumerate() {
            let ry = pl_r.y + 6.0 + idx as f32 * 40.0;
            let row = Rect::new(pl_r.x + 6.0, ry, pl_r.w - 12.0, 34.0);
            let sel = idx == m.selected_playlist_idx;
            c.fill_rgba(row, if sel { SURFACE_ACTIVE } else { SURFACE }, 1.0, 6.0);
            if sel {
                c.border_rgba(row, WHITE, 0.4, 6.0, 1.0);
            }
            c.label(
                &pl.name,
                Rect::new(row.x + 12.0, row.y, row.w * 0.65, row.h),
                12.0,
                sel,
                if sel { WHITE } else { TEXT },
                1.0,
                TextAlign::Left,
            );
            let rot_text = if pl.seconds > 0 {
                format!("{} items • {}s", pl.count, pl.seconds)
            } else {
                format!("{} items", pl.count)
            };
            c.label(
                &rot_text,
                Rect::new(row.x + row.w * 0.65, row.y, row.w * 0.32, row.h),
                11.0,
                false,
                MUTED,
                1.0,
                TextAlign::Right,
            );
        }
    }
    c.pop_clip();

    draw_pill(
        c,
        scene.rect(ID_PL_LOOP),
        "Loop Playlist",
        m.pl_loop,
        m.hover_id == Some(ID_PL_LOOP),
        m.pressed_id == Some(ID_PL_LOOP),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PL_SHUFFLE),
        "Shuffle Order",
        m.pl_shuffle,
        m.hover_id == Some(ID_PL_SHUFFLE),
        m.pressed_id == Some(ID_PL_SHUFFLE),
        false,
    );
    let r0 = scene.rect(ID_PL_ROT_BASE);
    c.label(
        "ROTATION INTERVAL",
        Rect::new(r0.x, r0.y - 16.0, 220.0, 15.0),
        10.0,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    for (idx, (secs, lbl)) in [
        (0u32, "Manual"),
        (30, "30s"),
        (60, "1m"),
        (300, "5m"),
        (900, "15m"),
        (3600, "1h"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = ID_PL_ROT_BASE + idx as i32;
        draw_pill(
            c,
            scene.rect(id),
            lbl,
            m.pl_seconds == secs,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }

    // Right pane: items
    sunlit_card(c, scene.right, "Playlist Items");
    draw_pill(
        c,
        scene.rect(ID_PL_ADD_SELECTED),
        "+ Add Selected",
        false,
        m.hover_id == Some(ID_PL_ADD_SELECTED),
        m.pressed_id == Some(ID_PL_ADD_SELECTED),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PL_APPLY),
        "Apply Playlist",
        false,
        m.hover_id == Some(ID_PL_APPLY),
        m.pressed_id == Some(ID_PL_APPLY),
        true,
    );

    let il_r = scene.rect(ID_PL_ITEMS_LIST);
    c.fill_rgba(il_r, WELL, 1.0, 8.0);
    c.border_rgba(il_r, LINE_SOFT, 1.0, 8.0, 1.0);
    c.push_clip(il_r);
    if m.pl_items.is_empty() {
        c.label(
            "Select a library wallpaper and click + Add Selected",
            il_r,
            11.0,
            false,
            MUTED,
            1.0,
            TextAlign::Center,
        );
    } else {
        for (idx, path) in m.pl_items.iter().enumerate() {
            let ry = il_r.y + 6.0 + idx as f32 * 36.0;
            let row = Rect::new(il_r.x + 6.0, ry, il_r.w - 12.0, 30.0);
            let sel = idx == m.selected_pl_item_idx;
            c.fill_rgba(row, if sel { SURFACE_ACTIVE } else { SURFACE }, 1.0, 6.0);
            let fname = Path::new(path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());
            c.label(
                &format!("{}. {}", idx + 1, fname),
                Rect::new(row.x + 10.0, row.y, row.w - 20.0, row.h),
                11.5,
                sel,
                if sel { WHITE } else { TEXT },
                1.0,
                TextAlign::Left,
            );
        }
    }
    c.pop_clip();

    draw_pill(
        c,
        scene.rect(ID_PL_ITEM_UP),
        "Move Up",
        false,
        m.hover_id == Some(ID_PL_ITEM_UP),
        m.pressed_id == Some(ID_PL_ITEM_UP),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PL_ITEM_DOWN),
        "Move Down",
        false,
        m.hover_id == Some(ID_PL_ITEM_DOWN),
        m.pressed_id == Some(ID_PL_ITEM_DOWN),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PL_ITEM_REMOVE),
        "Remove",
        false,
        m.hover_id == Some(ID_PL_ITEM_REMOVE),
        m.pressed_id == Some(ID_PL_ITEM_REMOVE),
        false,
    );
}

fn render_preferences_page(c: &mut Canvas, scene: &Scene, m: &RenderModel) {
    let b = &m.settings.behavior;
    sunlit_card(c, scene.center, "Behavior, Auto-Pause & Auto-Switch");

    let p0 = scene.rect(ID_PREF_PRESET_EFF);
    c.label(
        "PERFORMANCE PRESET",
        Rect::new(p0.x, p0.y - 16.0, 200.0, 15.0),
        9.5,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    draw_pill(
        c,
        p0,
        "Efficiency",
        b.fullscreen == "release" && b.power == "pause",
        m.hover_id == Some(ID_PREF_PRESET_EFF),
        m.pressed_id == Some(ID_PREF_PRESET_EFF),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_PRESET_BAL),
        "Balanced",
        b.fullscreen == "pause" && b.power == "reduce",
        m.hover_id == Some(ID_PREF_PRESET_BAL),
        m.pressed_id == Some(ID_PREF_PRESET_BAL),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_PRESET_ALWAYS),
        "Always On",
        b.fullscreen == "keep" && b.power == "normal",
        m.hover_id == Some(ID_PREF_PRESET_ALWAYS),
        m.pressed_id == Some(ID_PREF_PRESET_ALWAYS),
        false,
    );

    let fs0 = scene.rect(ID_PREF_FS_BASE);
    c.label(
        "FULLSCREEN WINDOW RULE",
        Rect::new(fs0.x, fs0.y - 15.0, 200.0, 14.0),
        9.5,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    for (i, (val, lbl)) in [
        ("pause", "Pause"),
        ("release", "Release"),
        ("keep", "Keep Playing"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = ID_PREF_FS_BASE + i as i32;
        draw_pill(
            c,
            scene.rect(id),
            lbl,
            b.fullscreen == val,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }

    let cov0 = scene.rect(ID_PREF_COV_BASE);
    let foc0 = scene.rect(ID_PREF_FOC_BASE);
    c.label(
        "COVERED WORKSPACE",
        Rect::new(cov0.x, cov0.y - 15.0, 160.0, 14.0),
        9.5,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    c.label(
        "OTHER FOCUSED APP",
        Rect::new(foc0.x, foc0.y - 15.0, 160.0, 14.0),
        9.5,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    for (i, (val, lbl)) in [("pause", "Pause"), ("keep", "Keep")].into_iter().enumerate() {
        draw_pill(
            c,
            scene.rect(ID_PREF_COV_BASE + i as i32),
            lbl,
            b.covered == val,
            m.hover_id == Some(ID_PREF_COV_BASE + i as i32),
            m.pressed_id == Some(ID_PREF_COV_BASE + i as i32),
            false,
        );
    }
    for (i, (val, lbl)) in [("keep", "Keep"), ("pause", "Pause")].into_iter().enumerate() {
        draw_pill(
            c,
            scene.rect(ID_PREF_FOC_BASE + i as i32),
            lbl,
            b.focus == val,
            m.hover_id == Some(ID_PREF_FOC_BASE + i as i32),
            m.pressed_id == Some(ID_PREF_FOC_BASE + i as i32),
            false,
        );
    }

    let pw0 = scene.rect(ID_PREF_PWR_BASE);
    c.label(
        "BATTERY / POWER SAVER & STARTUP",
        Rect::new(pw0.x, pw0.y - 15.0, 240.0, 14.0),
        9.5,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    for (i, (val, lbl)) in [
        ("reduce", "Reduce FPS"),
        ("pause", "Pause"),
        ("normal", "Normal"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = ID_PREF_PWR_BASE + i as i32;
        draw_pill(
            c,
            scene.rect(id),
            lbl,
            b.power == val,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }
    draw_pill(
        c,
        scene.rect(ID_PREF_AUTOSTART),
        if m.autostart {
            "Start at Login: On"
        } else {
            "Start at Login: Off"
        },
        m.autostart,
        m.hover_id == Some(ID_PREF_AUTOSTART),
        m.pressed_id == Some(ID_PREF_AUTOSTART),
        false,
    );

    let ai = scene.rect(ID_PREF_APP_INPUT);
    c.label(
        "PAUSE WHEN APP FOCUSED (ENTER EXECUTABLE OR PROCESS NAME)",
        Rect::new(ai.x, ai.y - 16.0, 400.0, 14.0),
        9.5,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    draw_input(
        c,
        ai,
        &m.pause_app_input,
        "e.g. obs, blender, kdenlive...",
        m.focused_input == Some(ID_PREF_APP_INPUT),
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_APP_ADD),
        "Add",
        false,
        m.hover_id == Some(ID_PREF_APP_ADD),
        m.pressed_id == Some(ID_PREF_APP_ADD),
        false,
    );
    for (i, app_name) in ["vlc", "mpv", "obs", "kdenlive", "steam", "blender"]
        .into_iter()
        .enumerate()
    {
        let id = ID_PREF_APP_QUICK_BASE + i as i32;
        draw_pill(
            c,
            scene.rect(id),
            app_name,
            b.pause_apps
                .iter()
                .any(|p| p.strip_suffix(".exe").unwrap_or(p) == app_name),
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }
    for i in 0..b.pause_apps.len().min(8) {
        let id = ID_PREF_APP_CHIP_BASE + i as i32;
        let display_name = b.pause_apps[i]
            .strip_suffix(".exe")
            .unwrap_or(&b.pause_apps[i]);
        draw_pill(
            c,
            scene.rect(id),
            &format!("{display_name} ×"),
            true,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }

    let ao = scene.rect(ID_PREF_AUTO_OFF);
    c.label(
        "DAY / NIGHT AUTO-SWITCH",
        Rect::new(ao.x, ao.y - 16.0, 260.0, 14.0),
        9.5,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    for (id, mode, lbl) in [
        (ID_PREF_AUTO_OFF, "off", "Off"),
        (ID_PREF_AUTO_THEME, "theme", "KDE Color Theme"),
        (ID_PREF_AUTO_SCHED, "schedule", "24h Schedule"),
    ] {
        draw_pill(
            c,
            scene.rect(id),
            lbl,
            b.auto_switch_mode == mode,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }

    let d_btn = scene.rect(ID_PREF_DAY_USE_SEL);
    let day_name = Path::new(&b.day_path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unset".into());
    c.label(
        &format!("Day: {day_name}"),
        Rect::new(ao.x, d_btn.y, (d_btn.x - ao.x - 8.0).max(40.0), d_btn.h),
        11.0,
        false,
        TEXT,
        1.0,
        TextAlign::Left,
    );
    draw_pill(
        c,
        d_btn,
        "Use Sel",
        false,
        m.hover_id == Some(ID_PREF_DAY_USE_SEL),
        m.pressed_id == Some(ID_PREF_DAY_USE_SEL),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_DAY_BROWSE),
        "Browse",
        false,
        m.hover_id == Some(ID_PREF_DAY_BROWSE),
        m.pressed_id == Some(ID_PREF_DAY_BROWSE),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_DAY_CLEAR),
        "Clear",
        false,
        m.hover_id == Some(ID_PREF_DAY_CLEAR),
        m.pressed_id == Some(ID_PREF_DAY_CLEAR),
        false,
    );

    let n_btn = scene.rect(ID_PREF_NIGHT_USE_SEL);
    let night_name = Path::new(&b.night_path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unset".into());
    c.label(
        &format!("Night: {night_name}"),
        Rect::new(ao.x, n_btn.y, (n_btn.x - ao.x - 8.0).max(40.0), n_btn.h),
        11.0,
        false,
        TEXT,
        1.0,
        TextAlign::Left,
    );
    draw_pill(
        c,
        n_btn,
        "Use Sel",
        false,
        m.hover_id == Some(ID_PREF_NIGHT_USE_SEL),
        m.pressed_id == Some(ID_PREF_NIGHT_USE_SEL),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_NIGHT_BROWSE),
        "Browse",
        false,
        m.hover_id == Some(ID_PREF_NIGHT_BROWSE),
        m.pressed_id == Some(ID_PREF_NIGHT_BROWSE),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_NIGHT_CLEAR),
        "Clear",
        false,
        m.hover_id == Some(ID_PREF_NIGHT_CLEAR),
        m.pressed_id == Some(ID_PREF_NIGHT_CLEAR),
        false,
    );

    let dm = scene.rect(ID_PREF_DAY_HR_MINUS);
    if dm.w > 0.0 {
        c.label(
            "Day Start:",
            Rect::new(ao.x, dm.y, 84.0, dm.h),
            10.5,
            false,
            TEXT2,
            1.0,
            TextAlign::Left,
        );
        draw_pill(
            c,
            dm,
            "-",
            false,
            m.hover_id == Some(ID_PREF_DAY_HR_MINUS),
            false,
            false,
        );
        c.label(
            &format!("{:02}:00", b.day_hour),
            Rect::new(dm.right() + 2.0, dm.y, 36.0, dm.h),
            11.0,
            true,
            WHITE,
            1.0,
            TextAlign::Center,
        );
        draw_pill(
            c,
            scene.rect(ID_PREF_DAY_HR_PLUS),
            "+",
            false,
            m.hover_id == Some(ID_PREF_DAY_HR_PLUS),
            false,
            false,
        );

        let nm = scene.rect(ID_PREF_NIGHT_HR_MINUS);
        c.label(
            "Night:",
            Rect::new(nm.x - 48.0, nm.y, 46.0, nm.h),
            10.5,
            false,
            TEXT2,
            1.0,
            TextAlign::Right,
        );
        draw_pill(
            c,
            nm,
            "-",
            false,
            m.hover_id == Some(ID_PREF_NIGHT_HR_MINUS),
            false,
            false,
        );
        c.label(
            &format!("{:02}:00", b.night_hour),
            Rect::new(nm.right() + 2.0, nm.y, 36.0, nm.h),
            11.0,
            true,
            WHITE,
            1.0,
            TextAlign::Center,
        );
        draw_pill(
            c,
            scene.rect(ID_PREF_NIGHT_HR_PLUS),
            "+",
            false,
            m.hover_id == Some(ID_PREF_NIGHT_HR_PLUS),
            false,
            false,
        );
    }

    // RIGHT PANE: Hotkeys, KDE Integration & Discover / Social
    sunlit_card(c, scene.right, "Global Hotkeys, KDE Plasma & Discover");

    draw_pill(
        c,
        scene.rect(ID_PREF_HK_TOGGLE),
        if b.hotkeys {
            "KGlobalAccel Hotkeys: On"
        } else {
            "KGlobalAccel Hotkeys: Off"
        },
        b.hotkeys,
        m.hover_id == Some(ID_PREF_HK_TOGGLE),
        m.pressed_id == Some(ID_PREF_HK_TOGGLE),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_HK_RESET),
        "Reset Keys",
        false,
        m.hover_id == Some(ID_PREF_HK_RESET),
        m.pressed_id == Some(ID_PREF_HK_RESET),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_HK_SCHEME_DEF),
        "Ctrl+Alt+Shift",
        false,
        m.hover_id == Some(ID_PREF_HK_SCHEME_DEF),
        false,
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_HK_SCHEME_SUPER),
        "Super+Alt",
        false,
        m.hover_id == Some(ID_PREF_HK_SCHEME_SUPER),
        false,
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_HK_SCHEME_FN),
        "Ctrl+Shift+F",
        false,
        m.hover_id == Some(ID_PREF_HK_SCHEME_FN),
        false,
        false,
    );

    let hk_items = [
        ("Pause", &b.hotkey_pause, "Ctrl+Alt+Shift+P"),
        ("Mute", &b.hotkey_mute, "Ctrl+Alt+Shift+M"),
        ("Next", &b.hotkey_next, "Ctrl+Alt+Shift+N"),
        ("Prev", &b.hotkey_prev, "Ctrl+Alt+Shift+B"),
    ];
    for (idx, (lbl, val, def_val)) in hk_items.into_iter().enumerate() {
        let id = ID_PREF_HK_BIND_BASE + idx as i32;
        let shown = if m.capturing_hotkey_idx == Some(idx) {
            format!("{lbl}: Press keys...")
        } else if val.is_empty() {
            format!("{lbl}: {def_val}")
        } else {
            format!("{lbl}: {val}")
        };
        draw_pill(
            c,
            scene.rect(id),
            &shown,
            m.capturing_hotkey_idx == Some(idx),
            m.hover_id == Some(id),
            false,
            false,
        );
    }

    let p_re = scene.rect(ID_PREF_PLASMA_REATTACH);
    c.label(
        &format!("KDE PLASMA STATUS: {}", m.plasma_summary),
        Rect::new(p_re.x, p_re.y - 18.0, scene.right.w - 32.0, 15.0),
        9.5,
        true,
        TEXT2,
        1.0,
        TextAlign::Left,
    );
    draw_pill(
        c,
        p_re,
        "Attach Plasma Desktop",
        false,
        m.hover_id == Some(ID_PREF_PLASMA_REATTACH),
        m.pressed_id == Some(ID_PREF_PLASMA_REATTACH),
        false,
    );
    draw_pill(
        c,
        scene.rect(ID_PREF_PLASMA_RESTORE),
        "Restore Original",
        false,
        m.hover_id == Some(ID_PREF_PLASMA_RESTORE),
        m.pressed_id == Some(ID_PREF_PLASMA_RESTORE),
        false,
    );

    let src0 = scene.rect(ID_SOURCE_LINK_BASE);
    c.label(
        "LIVE WALLPAPER DOWNLOAD SITES",
        Rect::new(src0.x, src0.y - 18.0, 260.0, 15.0),
        9.5,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    for (idx, src) in WallpaperSources::all.iter().enumerate() {
        let id = ID_SOURCE_LINK_BASE + idx as i32;
        let r = scene.rect(id);
        draw_pill(
            c,
            r,
            "",
            false,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
        c.label(
            src.name,
            Rect::new(r.x + 8.0, r.y + 4.0, r.w - 16.0, 16.0),
            11.0,
            true,
            TEXT,
            1.0,
            TextAlign::Center,
        );
        c.label(
            src.subtitle,
            Rect::new(r.x + 8.0, r.y + 19.0, r.w - 16.0, 14.0),
            9.5,
            false,
            MUTED,
            1.0,
            TextAlign::Center,
        );
    }

    let soc0 = scene.rect(ID_SOCIAL_LINK_BASE);
    c.label(
        "CREATOR SOCIAL LINKS (@HM-dev3)",
        Rect::new(soc0.x, soc0.y - 18.0, 260.0, 15.0),
        9.5,
        true,
        MUTED,
        1.0,
        TextAlign::Left,
    );
    for (idx, link) in SocialLinks::all.iter().enumerate() {
        let id = ID_SOCIAL_LINK_BASE + idx as i32;
        draw_pill(
            c,
            scene.rect(id),
            link.name,
            false,
            m.hover_id == Some(id),
            m.pressed_id == Some(id),
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{format_ram_telemetry, PALETTE};

    #[test]
    fn monochrome_palette_has_zero_chroma() {
        for (name, hex) in PALETTE {
            let r = (hex >> 16) & 0xFF;
            let g = (hex >> 8) & 0xFF;
            let b = hex & 0xFF;
            assert_eq!(r, g, "color {name} must have equal R and G");
            assert_eq!(g, b, "color {name} must have equal G and B");
        }
    }

    #[test]
    fn telemetry_label_contains_only_ram_and_never_gpu() {
        let some = format_ram_telemetry(Some(42));
        assert_eq!(some, "RAM 42 MB");
        assert!(!some.to_ascii_lowercase().contains("gpu"));

        let none = format_ram_telemetry(None);
        assert_eq!(none, "RAM --");
        assert!(!none.to_ascii_lowercase().contains("gpu"));
    }
}
