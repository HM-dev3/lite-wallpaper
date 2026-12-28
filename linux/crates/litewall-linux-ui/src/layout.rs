//! Pure DIP layout geometry & control placement IDs for `litewall-linux-ui`.

use crate::canvas::Rect;
use crate::social_links::SocialLinks;

pub const PAGE_WALLPAPER: i32 = 0;
pub const PAGE_PLAYLISTS: i32 = 1;
pub const PAGE_PREFERENCES: i32 = 2;

pub const INSPECTOR_PLAYBACK: i32 = 0;
pub const INSPECTOR_ADJUST: i32 = 1;

// Sidebar controls
pub const ID_NAV_WALLPAPER: i32 = 180;
pub const ID_NAV_PLAYLISTS: i32 = 181;
pub const ID_NAV_PREFERENCES: i32 = 182;
pub const ID_SEARCH_INPUT: i32 = 140;
pub const ID_SORT_BTN: i32 = 141;
pub const ID_FILTER_ALL: i32 = 196;
pub const ID_FILTER_FAV: i32 = 197;
pub const ID_FILTER_RECENT: i32 = 198;
pub const ID_LIBRARY_LIST: i32 = 110;
pub const ID_UTIL_FAV: i32 = 142;
pub const ID_UTIL_PIN: i32 = 143;
pub const ID_UTIL_OPTIMIZE: i32 = 144;
pub const ID_UTIL_REVEAL: i32 = 145;
pub const ID_UTIL_REMOVE: i32 = 111;
pub const ID_ADD_WALLPAPER: i32 = 100;

// Footer controls
pub const ID_APPLY_BTN: i32 = 200;
pub const ID_PAUSE_BTN: i32 = 201;
pub const ID_RESTORE_BTN: i32 = 202;

// Wallpaper page controls
pub const ID_TAB_PLAYBACK: i32 = 400;
pub const ID_TAB_ADJUST: i32 = 401;
pub const ID_MODE_PER_MON: i32 = 410;
pub const ID_MODE_DUP: i32 = 411;
pub const ID_MODE_SPAN: i32 = 412;
pub const ID_TARGET_MONITOR: i32 = 415;
pub const ID_FIT_FILL: i32 = 420;
pub const ID_FIT_FIT: i32 = 421;
pub const ID_FIT_STRETCH: i32 = 422;
pub const ID_FIT_CENTER: i32 = 423;
pub const ID_SPEED_SLIDER: i32 = 430;
pub const ID_FPS_NATIVE: i32 = 440;
pub const ID_FPS_30: i32 = 441;
pub const ID_FPS_24: i32 = 442;
pub const ID_FPS_15: i32 = 443;
pub const ID_MUTE_TOGGLE: i32 = 450;
pub const ID_VOLUME_SLIDER: i32 = 451;
pub const ID_AUTO_MUTE_OTHER: i32 = 452;
pub const ID_AUTO_MUTE_FS: i32 = 453;
pub const ID_PLAY_NEXT: i32 = 460;
pub const ID_PLAY_PREV: i32 = 461;
pub const ID_FILTER_BRIGHTNESS: i32 = 470;
#[allow(dead_code)]
pub const ID_FILTER_CONTRAST: i32 = 471;
#[allow(dead_code)]
pub const ID_FILTER_SATURATION: i32 = 472;
pub const ID_FILTER_HUE: i32 = 473;
pub const ID_FILTER_SHARPNESS: i32 = 474;
pub const ID_FILTER_RESET: i32 = 475;

// Playlists page controls
pub const ID_PL_NEW_INPUT: i32 = 500;
pub const ID_PL_CREATE: i32 = 501;
pub const ID_PL_DELETE: i32 = 502;
pub const ID_PL_LIST: i32 = 505;
pub const ID_PL_LOOP: i32 = 510;
pub const ID_PL_SHUFFLE: i32 = 511;
pub const ID_PL_ROT_BASE: i32 = 520; // 520..=525
pub const ID_PL_ITEMS_LIST: i32 = 530;
pub const ID_PL_ADD_SELECTED: i32 = 531;
pub const ID_PL_APPLY: i32 = 532;
pub const ID_PL_ITEM_REMOVE: i32 = 533;
pub const ID_PL_ITEM_UP: i32 = 534;
pub const ID_PL_ITEM_DOWN: i32 = 535;

// Preferences page controls
pub const ID_PREF_PRESET_EFF: i32 = 600;
pub const ID_PREF_PRESET_BAL: i32 = 601;
pub const ID_PREF_PRESET_ALWAYS: i32 = 602;
pub const ID_PREF_FS_BASE: i32 = 610; // Pause, Release, Keep (3)
pub const ID_PREF_COV_BASE: i32 = 615; // Pause, Keep (2)
pub const ID_PREF_FOC_BASE: i32 = 618; // Keep, Pause (2)
pub const ID_PREF_PWR_BASE: i32 = 621; // Reduce, Pause, Normal (3)
pub const ID_PREF_AUTOSTART: i32 = 625;
pub const ID_PREF_APP_INPUT: i32 = 630;
pub const ID_PREF_APP_ADD: i32 = 631;
pub const ID_PREF_APP_QUICK_BASE: i32 = 640; // 6 presets
pub const ID_PREF_APP_CHIP_BASE: i32 = 650; // up to 16 chips

pub const ID_PREF_AUTO_OFF: i32 = 700;
pub const ID_PREF_AUTO_THEME: i32 = 701;
pub const ID_PREF_AUTO_SCHED: i32 = 702;
pub const ID_PREF_DAY_USE_SEL: i32 = 705;
pub const ID_PREF_DAY_BROWSE: i32 = 706;
pub const ID_PREF_DAY_CLEAR: i32 = 707;
pub const ID_PREF_NIGHT_USE_SEL: i32 = 708;
pub const ID_PREF_NIGHT_BROWSE: i32 = 709;
pub const ID_PREF_NIGHT_CLEAR: i32 = 710;
pub const ID_PREF_DAY_HR_MINUS: i32 = 712;
pub const ID_PREF_DAY_HR_PLUS: i32 = 713;
pub const ID_PREF_NIGHT_HR_MINUS: i32 = 714;
pub const ID_PREF_NIGHT_HR_PLUS: i32 = 715;

pub const ID_PREF_HK_TOGGLE: i32 = 720;
pub const ID_PREF_HK_SCHEME_DEF: i32 = 721;
pub const ID_PREF_HK_SCHEME_SUPER: i32 = 722;
pub const ID_PREF_HK_SCHEME_FN: i32 = 723;
pub const ID_PREF_HK_RESET: i32 = 724;
pub const ID_PREF_HK_BIND_BASE: i32 = 725; // 4 bindings

pub const ID_PREF_PLASMA_REATTACH: i32 = 735;
pub const ID_PREF_PLASMA_RESTORE: i32 = 736;

pub const ID_SUPPORT_BTN: i32 = 190;
pub const ID_SOURCE_LINK_BASE: i32 = 750;
pub const ID_SOCIAL_LINK_BASE: i32 = 760;

#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub id: i32,
    pub rect: Rect,
}

#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub sidebar: Rect,
    pub center: Rect,
    pub right: Rect,
    pub footer: Rect,
    pub preview: Rect,
    pub info_strip: Rect,
    pub controls: Vec<Placement>,
}

impl Scene {
    pub fn rect(&self, id: i32) -> Rect {
        self.controls
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.rect)
            .unwrap_or_default()
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<i32> {
        self.controls
            .iter()
            .rev()
            .find(|p| p.rect.contains(x, y))
            .map(|p| p.id)
    }

    fn put(&mut self, id: i32, rect: Rect) {
        self.controls.push(Placement { id, rect });
    }
}

pub fn build_scene(width: f32, height: f32, page: i32, inspector_tab: i32) -> Scene {
    let w = width.max(920.0);
    let h = height.max(600.0);
    let footer_h = 68.0;
    let footer_y = h - footer_h;
    let margin = 18.0;
    let gap = 16.0;
    let side_w = (w * 0.21).clamp(248.0, 286.0);
    let content_top = 48.0;
    let content_h = (footer_y - content_top - 14.0).max(260.0);
    let main_x = side_w + margin;
    let main_w = w - side_w - 2.0 * margin;

    let right_w = match page {
        PAGE_WALLPAPER => (w * 0.27).clamp(320.0, 380.0),
        PAGE_PLAYLISTS => (main_w * 0.50).clamp(310.0, 480.0),
        _ => (main_w - gap) * 0.48,
    };
    let center_w = (main_w - gap - right_w).max(280.0);

    let mut s = Scene {
        sidebar: Rect::new(0.0, 0.0, side_w, footer_y),
        center: Rect::new(main_x, content_top, center_w, content_h),
        right: Rect::new(main_x + center_w + gap, content_top, right_w, content_h),
        footer: Rect::new(0.0, footer_y, w, footer_h),
        ..Default::default()
    };

    // Left Sidebar Navigation
    let nav_w = side_w - 24.0;
    for i in 0..3 {
        s.put(
            ID_NAV_WALLPAPER + i,
            Rect::new(12.0, 62.0 + i as f32 * 38.0, nav_w, 34.0),
        );
    }

    // Search + Sort
    let inner_side = side_w - 28.0;
    let sort_w = (inner_side * 0.34).clamp(78.0, 96.0);
    let search_w = inner_side - sort_w - 6.0;
    let search_y = 206.0;
    s.put(ID_SEARCH_INPUT, Rect::new(14.0, search_y, search_w, 30.0));
    s.put(
        ID_SORT_BTN,
        Rect::new(14.0 + search_w + 6.0, search_y, sort_w, 30.0),
    );

    // 3-way filter pills
    let filter_y = search_y + 36.0;
    let fw = (inner_side - 8.0) / 3.0;
    for i in 0..3 {
        s.put(
            ID_FILTER_ALL + i,
            Rect::new(14.0 + i as f32 * (fw + 4.0), filter_y, fw, 26.0),
        );
    }

    // Library list & bottom utility bar
    let list_y = filter_y + 34.0;
    let util_y = footer_y - 88.0;
    let list_h = (util_y - 8.0 - list_y).max(68.0);
    s.put(ID_LIBRARY_LIST, Rect::new(14.0, list_y, inner_side, list_h));

    let uw = (inner_side - 20.0) / 5.0;
    for (idx, id) in [
        ID_UTIL_FAV,
        ID_UTIL_PIN,
        ID_UTIL_OPTIMIZE,
        ID_UTIL_REVEAL,
        ID_UTIL_REMOVE,
    ]
    .into_iter()
    .enumerate()
    {
        s.put(
            id,
            Rect::new(14.0 + idx as f32 * (uw + 5.0), util_y, uw, 26.0),
        );
    }
    s.put(
        ID_ADD_WALLPAPER,
        Rect::new(14.0, footer_y - 52.0, inner_side, 38.0),
    );

    // Footer buttons (right-aligned)
    let btn_y = footer_y + 15.0;
    let restore_w = 132.0;
    let pause_w = 112.0;
    let apply_w = 116.0;
    let right_edge = w - 20.0;
    s.put(
        ID_RESTORE_BTN,
        Rect::new(right_edge - restore_w, btn_y, restore_w, 38.0),
    );
    s.put(
        ID_PAUSE_BTN,
        Rect::new(right_edge - restore_w - 10.0 - pause_w, btn_y, pause_w, 38.0),
    );
    s.put(
        ID_APPLY_BTN,
        Rect::new(
            right_edge - restore_w - 10.0 - pause_w - 10.0 - apply_w,
            btn_y,
            apply_w,
            38.0,
        ),
    );

    s.put(ID_SUPPORT_BTN, Rect::new(s.right.right() - 114.0, 11.0, 114.0, 28.0));

    // Page-specific layout
    match page {
        PAGE_WALLPAPER => layout_wallpaper_page(&mut s, inspector_tab),
        PAGE_PLAYLISTS => layout_playlists_page(&mut s),
        _ => layout_preferences_page(&mut s),
    }

    s
}

fn layout_wallpaper_page(s: &mut Scene, inspector_tab: i32) {
    let info_h = 72.0;
    let gap_v = 12.0;
    let preview_h = (s.center.h - info_h - gap_v).max(180.0);
    s.preview = Rect::new(s.center.x, s.center.y, s.center.w, preview_h);
    s.info_strip = Rect::new(s.center.x, s.center.y + preview_h + gap_v, s.center.w, info_h);

    let rx = s.right.x + 16.0;
    let rw = s.right.w - 32.0;
    let mut y = s.right.y + 42.0;

    // Tabs
    let tw = (rw - 6.0) / 2.0;
    s.put(ID_TAB_PLAYBACK, Rect::new(rx, y, tw, 30.0));
    s.put(ID_TAB_ADJUST, Rect::new(rx + tw + 6.0, y, tw, 30.0));
    y += 42.0;

    if inspector_tab == INSPECTOR_PLAYBACK {
        // Monitor mode pills (3)
        y += 18.0;
        let mw = (rw - 12.0) / 3.0;
        for i in 0..3 {
            s.put(ID_MODE_PER_MON + i, Rect::new(rx + i as f32 * (mw + 6.0), y, mw, 28.0));
        }
        y += 38.0;

        // Target output button
        s.put(ID_TARGET_MONITOR, Rect::new(rx, y, rw, 28.0));
        y += 40.0;

        // Fit pills (4)
        y += 18.0;
        let fitw = (rw - 18.0) / 4.0;
        for i in 0..4 {
            s.put(ID_FIT_FILL + i, Rect::new(rx + i as f32 * (fitw + 6.0), y, fitw, 28.0));
        }
        y += 40.0;

        // Speed slider
        y += 18.0;
        s.put(ID_SPEED_SLIDER, Rect::new(rx, y, rw, 24.0));
        y += 34.0;

        // FPS cap pills (4)
        y += 18.0;
        for i in 0..4 {
            s.put(ID_FPS_NATIVE + i, Rect::new(rx + i as f32 * (fitw + 6.0), y, fitw, 28.0));
        }
        y += 40.0;

        // Audio section
        y += 18.0;
        s.put(ID_MUTE_TOGGLE, Rect::new(rx, y, 88.0, 28.0));
        s.put(ID_VOLUME_SLIDER, Rect::new(rx + 96.0, y + 2.0, rw - 96.0, 24.0));
        y += 36.0;

        let half = (rw - 8.0) / 2.0;
        s.put(ID_AUTO_MUTE_OTHER, Rect::new(rx, y, half, 26.0));
        s.put(ID_AUTO_MUTE_FS, Rect::new(rx + half + 8.0, y, half, 26.0));
        y += 36.0;

        if y + 30.0 <= s.right.bottom() - 10.0 {
            s.put(ID_PLAY_PREV, Rect::new(rx, y, half, 28.0));
            s.put(ID_PLAY_NEXT, Rect::new(rx + half + 8.0, y, half, 28.0));
        }
    } else {
        for i in 0..5 {
            y += 18.0;
            s.put(ID_FILTER_BRIGHTNESS + i, Rect::new(rx, y, rw, 24.0));
            y += 36.0;
        }
        y += 8.0;
        s.put(ID_FILTER_RESET, Rect::new(rx, y, rw, 32.0));
    }
}

fn layout_playlists_page(s: &mut Scene) {
    let cx = s.center.x + 16.0;
    let cw = s.center.w - 32.0;
    let mut y = s.center.y + 44.0;

    let btn_w = 78.0;
    s.put(ID_PL_NEW_INPUT, Rect::new(cx, y, cw - btn_w * 2.0 - 12.0, 30.0));
    s.put(ID_PL_CREATE, Rect::new(cx + cw - btn_w * 2.0 - 6.0, y, btn_w, 30.0));
    s.put(ID_PL_DELETE, Rect::new(cx + cw - btn_w, y, btn_w, 30.0));
    y += 42.0;

    let options_h = 112.0;
    let list_h = (s.center.bottom() - y - options_h - 14.0).max(90.0);
    s.put(ID_PL_LIST, Rect::new(cx, y, cw, list_h));
    y += list_h + 12.0;

    let half = (cw - 8.0) / 2.0;
    s.put(ID_PL_LOOP, Rect::new(cx, y, half, 28.0));
    s.put(ID_PL_SHUFFLE, Rect::new(cx + half + 8.0, y, half, 28.0));
    y += 38.0;

    y += 16.0;
    let rw = (cw - 25.0) / 6.0;
    for i in 0..6 {
        s.put(ID_PL_ROT_BASE + i, Rect::new(cx + i as f32 * (rw + 5.0), y, rw, 28.0));
    }

    // Right pane: items in active playlist
    let rx = s.right.x + 16.0;
    let rw_col = s.right.w - 32.0;
    let mut ry = s.right.y + 44.0;

    let act_half = (rw_col - 8.0) / 2.0;
    s.put(ID_PL_ADD_SELECTED, Rect::new(rx, ry, act_half, 30.0));
    s.put(ID_PL_APPLY, Rect::new(rx + act_half + 8.0, ry, act_half, 30.0));
    ry += 40.0;

    let il_h = (s.right.bottom() - ry - 50.0).max(100.0);
    s.put(ID_PL_ITEMS_LIST, Rect::new(rx, ry, rw_col, il_h));
    ry += il_h + 10.0;

    let third = (rw_col - 16.0) / 3.0;
    s.put(ID_PL_ITEM_UP, Rect::new(rx, ry, third, 28.0));
    s.put(ID_PL_ITEM_DOWN, Rect::new(rx + third + 8.0, ry, third, 28.0));
    s.put(ID_PL_ITEM_REMOVE, Rect::new(rx + (third + 8.0) * 2.0, ry, third, 28.0));
}

fn layout_preferences_page(s: &mut Scene) {
    let cx = s.center.x + 16.0;
    let cw = s.center.w - 32.0;
    let mut y = s.center.y + 42.0;

    // Presets (3)
    y += 16.0;
    let pw = (cw - 12.0) / 3.0;
    for i in 0..3 {
        s.put(ID_PREF_PRESET_EFF + i, Rect::new(cx + i as f32 * (pw + 6.0), y, pw, 28.0));
    }
    y += 38.0;

    // Fullscreen (3)
    y += 16.0;
    for i in 0..3 {
        s.put(ID_PREF_FS_BASE + i, Rect::new(cx + i as f32 * (pw + 6.0), y, pw, 26.0));
    }
    y += 34.0;

    // Covered (2) & Focus (2) side by side
    y += 16.0;
    let col_gap = 12.0;
    let sub_w = (cw - col_gap) / 2.0;
    let btn2 = (sub_w - 6.0) / 2.0;
    for i in 0..2 {
        s.put(ID_PREF_COV_BASE + i, Rect::new(cx + i as f32 * (btn2 + 6.0), y, btn2, 26.0));
        s.put(
            ID_PREF_FOC_BASE + i,
            Rect::new(cx + sub_w + col_gap + i as f32 * (btn2 + 6.0), y, btn2, 26.0),
        );
    }
    y += 34.0;

    // Power (3) & Autostart toggle
    y += 16.0;
    let p3w = ((cw - 142.0) - 12.0) / 3.0;
    for i in 0..3 {
        s.put(ID_PREF_PWR_BASE + i, Rect::new(cx + i as f32 * (p3w + 4.0), y, p3w, 26.0));
    }
    s.put(ID_PREF_AUTOSTART, Rect::new(cx + cw - 134.0, y, 134.0, 26.0));
    y += 38.0;

    // Pause on Apps input + Add
    y += 18.0;
    s.put(ID_PREF_APP_INPUT, Rect::new(cx, y, cw - 68.0, 28.0));
    s.put(ID_PREF_APP_ADD, Rect::new(cx + cw - 62.0, y, 62.0, 28.0));
    y += 34.0;

    // Quick add presets (6 small buttons)
    let qw = (cw - 25.0) / 6.0;
    for i in 0..6 {
        s.put(ID_PREF_APP_QUICK_BASE + i, Rect::new(cx + i as f32 * (qw + 5.0), y, qw, 22.0));
    }
    y += 28.0;

    // Removable Pause-App chips row(s)
    let chip_w = (cw - 18.0) / 4.0;
    for i in 0..8 {
        let row = i / 4;
        let col = i % 4;
        s.put(
            ID_PREF_APP_CHIP_BASE + i,
            Rect::new(cx + col as f32 * (chip_w + 6.0), y + row as f32 * 26.0, chip_w, 22.0),
        );
    }
    y += 58.0;

    // Auto-Switch section (Theme / Schedule / Day & Night)
    y += 18.0;
    let aw = (cw - 12.0) / 3.0;
    s.put(ID_PREF_AUTO_OFF, Rect::new(cx, y, aw, 26.0));
    s.put(ID_PREF_AUTO_THEME, Rect::new(cx + aw + 6.0, y, aw, 26.0));
    s.put(ID_PREF_AUTO_SCHED, Rect::new(cx + (aw + 6.0) * 2.0, y, aw, 26.0));
    y += 34.0;

    // Day / Night rows
    let small_w = 72.0;
    s.put(ID_PREF_DAY_USE_SEL, Rect::new(cx + cw - small_w * 3.0 - 8.0, y, small_w + 18.0, 24.0));
    s.put(ID_PREF_DAY_BROWSE, Rect::new(cx + cw - small_w * 2.0 + 14.0, y, small_w - 8.0, 24.0));
    s.put(ID_PREF_DAY_CLEAR, Rect::new(cx + cw - small_w + 10.0, y, small_w - 10.0, 24.0));
    y += 30.0;

    s.put(ID_PREF_NIGHT_USE_SEL, Rect::new(cx + cw - small_w * 3.0 - 8.0, y, small_w + 18.0, 24.0));
    s.put(ID_PREF_NIGHT_BROWSE, Rect::new(cx + cw - small_w * 2.0 + 14.0, y, small_w - 8.0, 24.0));
    s.put(ID_PREF_NIGHT_CLEAR, Rect::new(cx + cw - small_w + 10.0, y, small_w - 10.0, 24.0));
    y += 30.0;

    // Hours row if fits cleanly
    if y + 26.0 <= s.center.bottom() - 6.0 {
        s.put(ID_PREF_DAY_HR_MINUS, Rect::new(cx + 88.0, y, 24.0, 22.0));
        s.put(ID_PREF_DAY_HR_PLUS, Rect::new(cx + 150.0, y, 24.0, 22.0));
        s.put(ID_PREF_NIGHT_HR_MINUS, Rect::new(cx + cw - 118.0, y, 24.0, 22.0));
        s.put(ID_PREF_NIGHT_HR_PLUS, Rect::new(cx + cw - 54.0, y, 24.0, 22.0));
    }

    // RIGHT PANE: Hotkeys, KDE Plasma Status, Discover & Social Links
    let rx = s.right.x + 16.0;
    let rw = s.right.w - 32.0;
    let mut ry = s.right.y + 42.0;

    // Global Hotkeys master + schemes
    s.put(ID_PREF_HK_TOGGLE, Rect::new(rx, ry, rw * 0.52, 26.0));
    s.put(ID_PREF_HK_RESET, Rect::new(rx + rw - 92.0, ry, 92.0, 26.0));
    ry += 32.0;

    let sw = (rw - 12.0) / 3.0;
    s.put(ID_PREF_HK_SCHEME_DEF, Rect::new(rx, ry, sw, 24.0));
    s.put(ID_PREF_HK_SCHEME_SUPER, Rect::new(rx + sw + 6.0, ry, sw, 24.0));
    s.put(ID_PREF_HK_SCHEME_FN, Rect::new(rx + (sw + 6.0) * 2.0, ry, sw, 24.0));
    ry += 32.0;

    let hk_w = (rw - 8.0) / 2.0;
    for i in 0..4 {
        let row = i / 2;
        let col = i % 2;
        s.put(
            ID_PREF_HK_BIND_BASE + i,
            Rect::new(rx + col as f32 * (hk_w + 8.0), ry + row as f32 * 30.0, hk_w, 26.0),
        );
    }
    ry += 68.0;

    // KDE Plasma integration action row
    ry += 22.0;
    let half = (rw - 8.0) / 2.0;
    s.put(ID_PREF_PLASMA_REATTACH, Rect::new(rx, ry, half, 28.0));
    s.put(ID_PREF_PLASMA_RESTORE, Rect::new(rx + half + 8.0, ry, half, 28.0));
    ry += 40.0;

    // Wallpaper Download Sources (2)
    ry += 22.0;
    for i in 0..2 {
        s.put(
            ID_SOURCE_LINK_BASE + i,
            Rect::new(rx + i as f32 * (half + 8.0), ry, half, 38.0),
        );
    }
    ry += 48.0;

    // Official Social Links (in 3-column grid)
    ry += 22.0;
    let social_w = (rw - 12.0) / 3.0;
    for i in 0..SocialLinks::all.len() as i32 {
        let row = i / 3;
        let col = i % 3;
        s.put(
            ID_SOCIAL_LINK_BASE + i,
            Rect::new(rx + col as f32 * (social_w + 6.0), ry + row as f32 * 40.0, social_w, 34.0),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        build_scene, Rect, SocialLinks, ID_SOCIAL_LINK_BASE, ID_SUPPORT_BTN, INSPECTOR_PLAYBACK,
        PAGE_PLAYLISTS, PAGE_PREFERENCES, PAGE_WALLPAPER,
    };

    fn overlaps(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    #[test]
    fn support_button_is_visible_in_header_on_all_pages_and_separate_from_social_links() {
        for page in [PAGE_WALLPAPER, PAGE_PLAYLISTS, PAGE_PREFERENCES] {
            let scene = build_scene(1100.0, 680.0, page, INSPECTOR_PLAYBACK);
            let sup = scene.rect(ID_SUPPORT_BTN);
            assert!(sup.w > 0.0 && sup.h > 0.0, "page {page} missing support button");
            assert!(sup.bottom() <= 48.0, "support button outside top header on page {page}");
            if page == PAGE_PREFERENCES {
                for i in 0..SocialLinks::all.len() as i32 {
                    let soc = scene.rect(ID_SOCIAL_LINK_BASE + i);
                    assert!(
                        !overlaps(sup, soc),
                        "support button overlapped social link {i}"
                    );
                }
            }
        }
    }
}
