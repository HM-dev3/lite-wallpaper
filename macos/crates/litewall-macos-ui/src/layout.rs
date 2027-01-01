//! Pure DIP layout geometry & control IDs for `litewall-macos-ui`.

use crate::canvas::Rect;

pub const PAGE_WALLPAPER: i32 = 0;
pub const PAGE_PLAYLISTS: i32 = 1;
pub const PAGE_PREFERENCES: i32 = 2;
pub const PAGE_DESKTOP: i32 = 3;
pub const PAGE_WIDGETS: i32 = 4;

pub const INSPECTOR_PLAYBACK: i32 = 0;
pub const INSPECTOR_ADJUST: i32 = 1;

pub const PREFS_GENERAL: i32 = 0;
pub const PREFS_AUTOMATION: i32 = 1;
pub const PREFS_ABOUT: i32 = 2;

pub const DESKTOP_HUD: i32 = 0;
pub const DESKTOP_ISLAND: i32 = 1;
pub const DESKTOP_RADIAL: i32 = 2;
pub const DESKTOP_STANDBY: i32 = 3;

// Header & Navigation Rail
pub const ID_NAV_WALLPAPER: i32 = 180;
pub const ID_NAV_PLAYLISTS: i32 = 181;
pub const ID_NAV_PREFERENCES: i32 = 182;
pub const ID_NAV_DESKTOP: i32 = 183;
pub const ID_NAV_WIDGETS: i32 = 184;
pub const ID_SNOW_TOGGLE: i32 = 185;
pub const ID_SUPPORT_BTN: i32 = 190;

// Sidebar Library controls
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
pub const ID_UTIL_DEDUP: i32 = 146;
pub const ID_ADD_WALLPAPER: i32 = 100;
pub const ID_ADD_URL_TOGGLE: i32 = 101;
pub const ID_URL_INPUT: i32 = 102;
pub const ID_URL_SUBMIT: i32 = 103;

// Footer controls
pub const ID_APPLY_BTN: i32 = 200;
pub const ID_PAUSE_BTN: i32 = 201;
pub const ID_RESTORE_BTN: i32 = 202;

// Wallpaper Inspector controls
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
pub const ID_ROT_BASE: i32 = 425; // 425..=428 (0, 90, 180, 270)
pub const ID_SPEED_SLIDER: i32 = 430;
pub const ID_FPS_NATIVE: i32 = 440;
pub const ID_FPS_30: i32 = 441;
pub const ID_FPS_60: i32 = 442;
pub const ID_FPS_120: i32 = 443;
pub const ID_MUTE_TOGGLE: i32 = 450;
pub const ID_VOLUME_SLIDER: i32 = 451;
pub const ID_AUTO_MUTE_OTHER: i32 = 452;
pub const ID_AUTO_MUTE_FS: i32 = 453;
pub const ID_PLAY_PREV: i32 = 460;
pub const ID_PLAY_NEXT: i32 = 461;
pub const ID_FILTER_BRIGHTNESS: i32 = 470;
pub const ID_FILTER_CONTRAST: i32 = 471;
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
pub const ID_PL_MODE_BASE: i32 = 540; // 540..=544

// Preferences page controls
pub const ID_PREF_TAB_GENERAL: i32 = 590;
pub const ID_PREF_TAB_AUTOMATION: i32 = 591;
pub const ID_PREF_TAB_ABOUT: i32 = 592;
pub const ID_PREF_PRESET_EFF: i32 = 600;
pub const ID_PREF_PRESET_BAL: i32 = 601;
pub const ID_PREF_PRESET_ALWAYS: i32 = 602;
pub const ID_PREF_FS_BASE: i32 = 610; // 3
pub const ID_PREF_COV_BASE: i32 = 615; // 2
pub const ID_PREF_FOC_BASE: i32 = 618; // 2
pub const ID_PREF_PWR_BASE: i32 = 621; // 3
pub const ID_PREF_AUTOSTART: i32 = 625;
pub const ID_PREF_APP_INPUT: i32 = 630;
pub const ID_PREF_APP_ADD: i32 = 631;
pub const ID_PREF_APP_QUICK_BASE: i32 = 640; // 5
pub const ID_PREF_APP_CHIP_BASE: i32 = 650; // up to 12

pub const ID_PREF_AUTO_OFF: i32 = 700;
pub const ID_PREF_AUTO_THEME: i32 = 701;
pub const ID_PREF_AUTO_SCHED: i32 = 702;
pub const ID_PREF_DAY_USE_SEL: i32 = 705;
pub const ID_PREF_DAY_CLEAR: i32 = 707;
pub const ID_PREF_NIGHT_USE_SEL: i32 = 708;
pub const ID_PREF_NIGHT_CLEAR: i32 = 710;
pub const ID_PREF_DAY_HR_MINUS: i32 = 712;
pub const ID_PREF_DAY_HR_PLUS: i32 = 713;
pub const ID_PREF_NIGHT_HR_MINUS: i32 = 714;
pub const ID_PREF_NIGHT_HR_PLUS: i32 = 715;

pub const ID_PREF_HK_TOGGLE: i32 = 720;
pub const ID_PREF_HK_RESET: i32 = 724;
pub const ID_PREF_HK_BIND_BASE: i32 = 725; // 4 bindings

pub const ID_SOURCE_LINK_BASE: i32 = 750;
pub const ID_SOCIAL_LINK_BASE: i32 = 760;
pub const ID_YT_LINK: i32 = 769;

// Desktop Tools page controls
pub const ID_DT_TAB_BASE: i32 = 800; // 800..=803
pub const ID_DT_HUD_ENABLE: i32 = 810;
pub const ID_DT_HUD_CPU: i32 = 811;
pub const ID_DT_HUD_RAM: i32 = 812;
pub const ID_DT_HUD_GPU: i32 = 813;
pub const ID_DT_HUD_NET: i32 = 814;
pub const ID_DT_HUD_SSD: i32 = 815;
pub const ID_DT_HUD_RATE_BASE: i32 = 820; // 3
pub const ID_DT_HUD_RAM_UNIT_BASE: i32 = 825; // 3

pub const ID_DT_ISL_ENABLE: i32 = 830;
pub const ID_DT_ISL_MODE_BASE: i32 = 832; // 5
pub const ID_DT_ISL_SURF_BASE: i32 = 840; // 5
pub const ID_DT_ISL_MASCOT_BASE: i32 = 846; // 4
pub const ID_DT_ISL_GLOW_BASE: i32 = 852; // 8
pub const ID_DT_ISL_POS_BASE: i32 = 862; // 4
pub const ID_DT_ISL_24H: i32 = 868;

pub const ID_DT_RAD_ENABLE: i32 = 870;
pub const ID_DT_RAD_TOGGLE_NOW: i32 = 871;
pub const ID_DT_RAD_HOTKEY: i32 = 872;

pub const ID_DT_LS_STANDBY_NOW: i32 = 880;
pub const ID_DT_LS_SYNC_NOW: i32 = 881;
pub const ID_DT_LS_LOCK_WAKE: i32 = 882;
pub const ID_DT_LS_24H: i32 = 883;
pub const ID_DT_LS_STYLE_BASE: i32 = 885; // 3

// Widgets page controls
pub const ID_WGT_ENABLE: i32 = 900;
pub const ID_WGT_LOCK_ALL: i32 = 901;
pub const ID_WGT_STARTER: i32 = 902;
pub const ID_WGT_CLEAR: i32 = 903;
pub const ID_WGT_CAT_BASE: i32 = 910; // 7 categories
pub const ID_WGT_CATALOG_LIST: i32 = 920;
pub const ID_WGT_ACTIVE_LIST: i32 = 921;
pub const ID_WGT_SURF_BASE: i32 = 930; // 5
pub const ID_WGT_ACCENT_BASE: i32 = 940; // 6
pub const ID_WGT_SCALE_MINUS: i32 = 950;
pub const ID_WGT_SCALE_PLUS: i32 = 951;
pub const ID_WGT_REMOVE_SEL: i32 = 952;
pub const ID_WGT_SNAP_BASE: i32 = 960; // 4 quick snaps

#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub id: i32,
    pub rect: Rect,
}

#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub rail: Rect,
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

    pub fn put(&mut self, id: i32, rect: Rect) {
        self.controls.push(Placement { id, rect });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_scene(
    width: f32,
    height: f32,
    page: i32,
    inspector_tab: i32,
    prefs_tab: i32,
    desktop_tab: i32,
    show_url_bar: bool,
) -> Scene {
    let mut s = Scene::default();
    let w = width.max(1020.0);
    let h = height.max(620.0);

    let rail_w = 84.0;
    let footer_h = 66.0;
    let margin = 16.0;
    let gap = 14.0;
    let top_pad = 36.0; // leave room for native macOS traffic lights + header bar

    s.rail = Rect::new(0.0, 0.0, rail_w, h - footer_h);
    s.footer = Rect::new(0.0, h - footer_h, w, footer_h);

    // Rail navigation buttons (5 pages)
    let nav_ids = [
        ID_NAV_WALLPAPER,
        ID_NAV_PLAYLISTS,
        ID_NAV_PREFERENCES,
        ID_NAV_DESKTOP,
        ID_NAV_WIDGETS,
    ];
    for (idx, &id) in nav_ids.iter().enumerate() {
        s.put(id, Rect::new(10.0, 82.0 + idx as f32 * 64.0, rail_w - 20.0, 52.0));
    }
    s.put(ID_SNOW_TOGGLE, Rect::new(12.0, h - footer_h - 86.0, rail_w - 24.0, 32.0));
    s.put(ID_SUPPORT_BTN, Rect::new(12.0, h - footer_h - 46.0, rail_w - 24.0, 32.0));

    let body_x = rail_w + margin;
    let body_w = w - rail_w - margin * 2.0;
    let body_y = top_pad;
    let body_h = h - footer_h - body_y - 12.0;

    // Footer buttons
    s.put(ID_APPLY_BTN, Rect::new(w - 148.0, h - footer_h + 15.0, 128.0, 36.0));
    s.put(ID_PAUSE_BTN, Rect::new(w - 266.0, h - footer_h + 15.0, 108.0, 36.0));
    s.put(ID_RESTORE_BTN, Rect::new(w - 394.0, h - footer_h + 15.0, 118.0, 36.0));

    if page == PAGE_WALLPAPER {
        let side_w = (body_w * 0.25).clamp(245.0, 290.0);
        let right_w = (body_w * 0.30).clamp(305.0, 355.0);
        let center_w = (body_w - side_w - right_w - gap * 2.0).max(260.0);

        s.sidebar = Rect::new(body_x, body_y, side_w, body_h);
        s.center = Rect::new(body_x + side_w + gap, body_y, center_w, body_h);
        s.right = Rect::new(s.center.right() + gap, body_y, right_w, body_h);

        // Sidebar layout
        let sx = s.sidebar.x + 12.0;
        let sw = s.sidebar.w - 24.0;
        let sy = s.sidebar.y;
        s.put(ID_SEARCH_INPUT, Rect::new(sx, sy + 42.0, sw - 66.0, 28.0));
        s.put(ID_SORT_BTN, Rect::new(sx + sw - 60.0, sy + 42.0, 60.0, 28.0));

        let fw = (sw - 10.0) / 3.0;
        s.put(ID_FILTER_ALL, Rect::new(sx, sy + 76.0, fw, 24.0));
        s.put(ID_FILTER_FAV, Rect::new(sx + fw + 5.0, sy + 76.0, fw, 24.0));
        s.put(ID_FILTER_RECENT, Rect::new(sx + (fw + 5.0) * 2.0, sy + 76.0, fw, 24.0));

        let list_top = sy + 108.0;
        let bottom_reserve = if show_url_bar { 148.0 } else { 110.0 };
        let list_h = (s.sidebar.bottom() - bottom_reserve - list_top).max(120.0);
        s.put(ID_LIBRARY_LIST, Rect::new(sx, list_top, sw, list_h));

        let util_y = list_top + list_h + 8.0;
        let uw = (sw - 25.0) / 6.0;
        for (i, id) in [
            ID_UTIL_FAV,
            ID_UTIL_PIN,
            ID_UTIL_OPTIMIZE,
            ID_UTIL_REVEAL,
            ID_UTIL_REMOVE,
            ID_UTIL_DEDUP,
        ]
        .iter()
        .enumerate()
        {
            s.put(*id, Rect::new(sx + i as f32 * (uw + 5.0), util_y, uw, 26.0));
        }

        let add_y = util_y + 34.0;
        let aw = (sw - 8.0) * 0.54;
        s.put(ID_ADD_WALLPAPER, Rect::new(sx, add_y, aw, 32.0));
        s.put(ID_ADD_URL_TOGGLE, Rect::new(sx + aw + 8.0, add_y, sw - aw - 8.0, 32.0));
        if show_url_bar {
            let url_y = add_y + 38.0;
            s.put(ID_URL_INPUT, Rect::new(sx, url_y, sw - 58.0, 28.0));
            s.put(ID_URL_SUBMIT, Rect::new(sx + sw - 52.0, url_y, 52.0, 28.0));
        }

        // Center preview stage
        s.preview = Rect::new(s.center.x + 14.0, s.center.y + 44.0, s.center.w - 28.0, (s.center.h - 150.0).max(180.0));
        s.info_strip = Rect::new(s.center.x + 14.0, s.preview.bottom() + 12.0, s.center.w - 28.0, 76.0);

        // Right inspector
        let rx = s.right.x + 14.0;
        let rw = s.right.w - 28.0;
        let ry = s.right.y;
        let tw = (rw - 8.0) * 0.5;
        s.put(ID_TAB_PLAYBACK, Rect::new(rx, ry + 12.0, tw, 28.0));
        s.put(ID_TAB_ADJUST, Rect::new(rx + tw + 8.0, ry + 12.0, tw, 28.0));

        if inspector_tab == INSPECTOR_PLAYBACK {
            let mw = (rw - 12.0) / 3.0;
            s.put(ID_MODE_PER_MON, Rect::new(rx, ry + 66.0, mw, 26.0));
            s.put(ID_MODE_DUP, Rect::new(rx + mw + 6.0, ry + 66.0, mw, 26.0));
            s.put(ID_MODE_SPAN, Rect::new(rx + (mw + 6.0) * 2.0, ry + 66.0, mw, 26.0));

            s.put(ID_TARGET_MONITOR, Rect::new(rx, ry + 100.0, rw, 26.0));

            let fw4 = (rw - 15.0) / 4.0;
            for (i, id) in [ID_FIT_FILL, ID_FIT_FIT, ID_FIT_STRETCH, ID_FIT_CENTER].iter().enumerate() {
                s.put(*id, Rect::new(rx + i as f32 * (fw4 + 5.0), ry + 150.0, fw4, 26.0));
            }
            for i in 0..4 {
                s.put(ID_ROT_BASE + i, Rect::new(rx + i as f32 * (fw4 + 5.0), ry + 184.0, fw4, 24.0));
            }

            s.put(ID_SPEED_SLIDER, Rect::new(rx, ry + 234.0, rw, 22.0));
            for (i, id) in [ID_FPS_NATIVE, ID_FPS_30, ID_FPS_60, ID_FPS_120].iter().enumerate() {
                s.put(*id, Rect::new(rx + i as f32 * (fw4 + 5.0), ry + 282.0, fw4, 25.0));
            }

            s.put(ID_MUTE_TOGGLE, Rect::new(rx, ry + 332.0, 82.0, 26.0));
            s.put(ID_VOLUME_SLIDER, Rect::new(rx + 92.0, ry + 334.0, rw - 92.0, 22.0));
            s.put(ID_AUTO_MUTE_FS, Rect::new(rx, ry + 366.0, (rw - 8.0) * 0.5, 25.0));
            s.put(ID_AUTO_MUTE_OTHER, Rect::new(rx + (rw + 8.0) * 0.5, ry + 366.0, (rw - 8.0) * 0.5, 25.0));

            let pw = (rw - 8.0) * 0.5;
            s.put(ID_PLAY_PREV, Rect::new(rx, ry + 404.0, pw, 28.0));
            s.put(ID_PLAY_NEXT, Rect::new(rx + pw + 8.0, ry + 404.0, pw, 28.0));
        } else {
            for (i, id) in [
                ID_FILTER_BRIGHTNESS,
                ID_FILTER_CONTRAST,
                ID_FILTER_SATURATION,
                ID_FILTER_HUE,
                ID_FILTER_SHARPNESS,
            ]
            .iter()
            .enumerate()
            {
                s.put(*id, Rect::new(rx, ry + 78.0 + i as f32 * 52.0, rw, 22.0));
            }
            s.put(ID_FILTER_RESET, Rect::new(rx, ry + 354.0, rw, 30.0));
        }
    } else if page == PAGE_PLAYLISTS {
        let left_w = (body_w * 0.44).clamp(320.0, 460.0);
        let right_w = body_w - left_w - gap;
        s.center = Rect::new(body_x, body_y, left_w, body_h);
        s.right = Rect::new(body_x + left_w + gap, body_y, right_w, body_h);

        let lx = s.center.x + 16.0;
        let lw = s.center.w - 32.0;
        let ly = s.center.y;
        s.put(ID_PL_NEW_INPUT, Rect::new(lx, ly + 44.0, lw - 150.0, 28.0));
        s.put(ID_PL_CREATE, Rect::new(lx + lw - 142.0, ly + 44.0, 68.0, 28.0));
        s.put(ID_PL_DELETE, Rect::new(lx + lw - 68.0, ly + 44.0, 68.0, 28.0));
        s.put(ID_PL_LIST, Rect::new(lx, ly + 82.0, lw, (s.center.h - 102.0).max(160.0)));

        let rx = s.right.x + 16.0;
        let rw = s.right.w - 32.0;
        let ry = s.right.y;
        s.put(ID_PL_LOOP, Rect::new(rx, ry + 44.0, 88.0, 26.0));
        s.put(ID_PL_SHUFFLE, Rect::new(rx + 96.0, ry + 44.0, 88.0, 26.0));
        let mw5 = (rw - 20.0) / 5.0;
        for i in 0..5 {
            s.put(ID_PL_MODE_BASE + i, Rect::new(rx + i as f32 * (mw5 + 5.0), ry + 78.0, mw5, 24.0));
        }
        let rw6 = (rw - 25.0) / 6.0;
        for i in 0..6 {
            s.put(ID_PL_ROT_BASE + i, Rect::new(rx + i as f32 * (rw6 + 5.0), ry + 110.0, rw6, 24.0));
        }
        let items_top = ry + 144.0;
        let items_h = (s.right.bottom() - 88.0 - items_top).max(120.0);
        s.put(ID_PL_ITEMS_LIST, Rect::new(rx, items_top, rw, items_h));

        let by = items_top + items_h + 10.0;
        let bw = (rw - 24.0) / 5.0;
        s.put(ID_PL_ADD_SELECTED, Rect::new(rx, by, bw, 30.0));
        s.put(ID_PL_ITEM_UP, Rect::new(rx + bw + 6.0, by, bw, 30.0));
        s.put(ID_PL_ITEM_DOWN, Rect::new(rx + (bw + 6.0) * 2.0, by, bw, 30.0));
        s.put(ID_PL_ITEM_REMOVE, Rect::new(rx + (bw + 6.0) * 3.0, by, bw, 30.0));
        s.put(ID_PL_APPLY, Rect::new(rx + (bw + 6.0) * 4.0, by, bw, 30.0));
    } else if page == PAGE_PREFERENCES {
        let half_w = (body_w - gap) * 0.5;
        s.center = Rect::new(body_x, body_y, half_w, body_h);
        s.right = Rect::new(body_x + half_w + gap, body_y, half_w, body_h);

        let lx = s.center.x + 16.0;
        let lw = s.center.w - 32.0;
        let ly = s.center.y;
        let tw3 = (lw - 12.0) / 3.0;
        s.put(ID_PREF_TAB_GENERAL, Rect::new(lx, ly + 12.0, tw3, 28.0));
        s.put(ID_PREF_TAB_AUTOMATION, Rect::new(lx + tw3 + 6.0, ly + 12.0, tw3, 28.0));
        s.put(ID_PREF_TAB_ABOUT, Rect::new(lx + (tw3 + 6.0) * 2.0, ly + 12.0, tw3, 28.0));

        let rx = s.right.x + 16.0;
        let rw = s.right.w - 32.0;
        let ry = s.right.y;

        if prefs_tab == PREFS_GENERAL {
            for (i, id) in [ID_PREF_PRESET_EFF, ID_PREF_PRESET_BAL, ID_PREF_PRESET_ALWAYS].iter().enumerate() {
                s.put(*id, Rect::new(lx + i as f32 * (tw3 + 6.0), ly + 72.0, tw3, 28.0));
            }
            let bw3 = (lw - 12.0) / 3.0;
            for i in 0..3 {
                s.put(ID_PREF_FS_BASE + i, Rect::new(lx + i as f32 * (bw3 + 6.0), ly + 132.0, bw3, 26.0));
            }
            let bw2 = (lw - 8.0) * 0.5;
            for i in 0..2 {
                s.put(ID_PREF_COV_BASE + i, Rect::new(lx + i as f32 * (bw2 + 8.0), ly + 188.0, bw2, 26.0));
                s.put(ID_PREF_FOC_BASE + i, Rect::new(lx + i as f32 * (bw2 + 8.0), ly + 244.0, bw2, 26.0));
            }
            for i in 0..3 {
                s.put(ID_PREF_PWR_BASE + i, Rect::new(lx + i as f32 * (bw3 + 6.0), ly + 300.0, bw3, 26.0));
            }
            s.put(ID_PREF_AUTOSTART, Rect::new(lx, ly + 356.0, lw, 30.0));

            // Right card: Hotkeys & Pause Apps
            s.put(ID_PREF_HK_TOGGLE, Rect::new(rx, ry + 48.0, (rw - 8.0) * 0.62, 28.0));
            s.put(ID_PREF_HK_RESET, Rect::new(rx + (rw - 8.0) * 0.62 + 8.0, ry + 48.0, (rw - 8.0) * 0.38, 28.0));
            let hk2 = (rw - 8.0) * 0.5;
            for i in 0..4 {
                let col = (i % 2) as f32;
                let row = (i / 2) as f32;
                s.put(ID_PREF_HK_BIND_BASE + i, Rect::new(rx + col * (hk2 + 8.0), ry + 84.0 + row * 34.0, hk2, 28.0));
            }

            s.put(ID_PREF_APP_INPUT, Rect::new(rx, ry + 188.0, rw - 76.0, 28.0));
            s.put(ID_PREF_APP_ADD, Rect::new(rx + rw - 68.0, ry + 188.0, 68.0, 28.0));
            let qw = (rw - 20.0) / 5.0;
            for i in 0..5 {
                s.put(ID_PREF_APP_QUICK_BASE + i, Rect::new(rx + i as f32 * (qw + 5.0), ry + 224.0, qw, 24.0));
            }
            let cw = (rw - 12.0) / 3.0;
            for i in 0..12 {
                let col = (i % 3) as f32;
                let row = (i / 3) as f32;
                s.put(ID_PREF_APP_CHIP_BASE + i, Rect::new(rx + col * (cw + 6.0), ry + 260.0 + row * 30.0, cw, 24.0));
            }
        } else if prefs_tab == PREFS_AUTOMATION {
            for (i, id) in [ID_PREF_AUTO_OFF, ID_PREF_AUTO_THEME, ID_PREF_AUTO_SCHED].iter().enumerate() {
                s.put(*id, Rect::new(lx + i as f32 * (tw3 + 6.0), ly + 72.0, tw3, 28.0));
            }
            let bw2 = (lw - 8.0) * 0.5;
            s.put(ID_PREF_DAY_USE_SEL, Rect::new(lx, ly + 148.0, bw2, 28.0));
            s.put(ID_PREF_DAY_CLEAR, Rect::new(lx + bw2 + 8.0, ly + 148.0, bw2, 28.0));
            s.put(ID_PREF_NIGHT_USE_SEL, Rect::new(lx, ly + 226.0, bw2, 28.0));
            s.put(ID_PREF_NIGHT_CLEAR, Rect::new(lx + bw2 + 8.0, ly + 226.0, bw2, 28.0));

            s.put(ID_PREF_DAY_HR_MINUS, Rect::new(lx, ly + 300.0, 44.0, 28.0));
            s.put(ID_PREF_DAY_HR_PLUS, Rect::new(lx + 140.0, ly + 300.0, 44.0, 28.0));
            s.put(ID_PREF_NIGHT_HR_MINUS, Rect::new(lx + 210.0, ly + 300.0, 44.0, 28.0));
            s.put(ID_PREF_NIGHT_HR_PLUS, Rect::new(lx + 350.0, ly + 300.0, 44.0, 28.0));
        } else {
            let sw2 = (rw - 8.0) * 0.5;
            s.put(ID_SOURCE_LINK_BASE, Rect::new(rx, ry + 52.0, sw2, 34.0));
            s.put(ID_SOURCE_LINK_BASE + 1, Rect::new(rx + sw2 + 8.0, ry + 52.0, sw2, 34.0));
            s.put(ID_YT_LINK, Rect::new(rx, ry + 96.0, rw, 32.0));
            for i in 0..5 {
                let col = (i % 2) as f32;
                let row = (i / 2) as f32;
                s.put(ID_SOCIAL_LINK_BASE + i, Rect::new(rx + col * (sw2 + 8.0), ry + 150.0 + row * 40.0, sw2, 32.0));
            }
        }
    } else if page == PAGE_DESKTOP {
        let left_w = (body_w * 0.48).clamp(360.0, 500.0);
        let right_w = body_w - left_w - gap;
        s.center = Rect::new(body_x, body_y, left_w, body_h);
        s.right = Rect::new(body_x + left_w + gap, body_y, right_w, body_h);

        let lx = s.center.x + 16.0;
        let lw = s.center.w - 32.0;
        let ly = s.center.y;
        let tw4 = (lw - 15.0) / 4.0;
        for i in 0..4 {
            s.put(ID_DT_TAB_BASE + i, Rect::new(lx + i as f32 * (tw4 + 5.0), ly + 12.0, tw4, 28.0));
        }

        match desktop_tab {
            DESKTOP_HUD => {
                s.put(ID_DT_HUD_ENABLE, Rect::new(lx, ly + 62.0, lw, 30.0));
                let mw5 = (lw - 20.0) / 5.0;
                for (i, id) in [ID_DT_HUD_CPU, ID_DT_HUD_RAM, ID_DT_HUD_GPU, ID_DT_HUD_NET, ID_DT_HUD_SSD].iter().enumerate() {
                    s.put(*id, Rect::new(lx + i as f32 * (mw5 + 5.0), ly + 114.0, mw5, 28.0));
                }
                let tw3 = (lw - 12.0) / 3.0;
                for i in 0..3 {
                    s.put(ID_DT_HUD_RATE_BASE + i, Rect::new(lx + i as f32 * (tw3 + 6.0), ly + 174.0, tw3, 28.0));
                    s.put(ID_DT_HUD_RAM_UNIT_BASE + i, Rect::new(lx + i as f32 * (tw3 + 6.0), ly + 234.0, tw3, 28.0));
                }
            }
            DESKTOP_ISLAND => {
                s.put(ID_DT_ISL_ENABLE, Rect::new(lx, ly + 62.0, (lw - 8.0) * 0.65, 28.0));
                s.put(ID_DT_ISL_24H, Rect::new(lx + (lw - 8.0) * 0.65 + 8.0, ly + 62.0, (lw - 8.0) * 0.35, 28.0));
                let mw5 = (lw - 20.0) / 5.0;
                for i in 0..5 {
                    s.put(ID_DT_ISL_MODE_BASE + i, Rect::new(lx + i as f32 * (mw5 + 5.0), ly + 114.0, mw5, 26.0));
                    s.put(ID_DT_ISL_SURF_BASE + i, Rect::new(lx + i as f32 * (mw5 + 5.0), ly + 168.0, mw5, 26.0));
                }
                let mw4 = (lw - 15.0) / 4.0;
                for i in 0..4 {
                    s.put(ID_DT_ISL_MASCOT_BASE + i, Rect::new(lx + i as f32 * (mw4 + 5.0), ly + 222.0, mw4, 26.0));
                    s.put(ID_DT_ISL_POS_BASE + i, Rect::new(lx + i as f32 * (mw4 + 5.0), ly + 334.0, mw4, 26.0));
                }
                for i in 0..8 {
                    let col = (i % 4) as f32;
                    let row = (i / 4) as f32;
                    s.put(ID_DT_ISL_GLOW_BASE + i, Rect::new(lx + col * (mw4 + 5.0), ly + 272.0 + row * 28.0, mw4, 24.0));
                }
            }
            DESKTOP_RADIAL => {
                s.put(ID_DT_RAD_ENABLE, Rect::new(lx, ly + 62.0, lw, 30.0));
                s.put(ID_DT_RAD_TOGGLE_NOW, Rect::new(lx, ly + 106.0, (lw - 8.0) * 0.5, 32.0));
                s.put(ID_DT_RAD_HOTKEY, Rect::new(lx + (lw - 8.0) * 0.5 + 8.0, ly + 106.0, (lw - 8.0) * 0.5, 32.0));
            }
            _ => {
                let bw2 = (lw - 8.0) * 0.5;
                s.put(ID_DT_LS_STANDBY_NOW, Rect::new(lx, ly + 62.0, bw2, 32.0));
                s.put(ID_DT_LS_SYNC_NOW, Rect::new(lx + bw2 + 8.0, ly + 62.0, bw2, 32.0));
                let tw3 = (lw - 12.0) / 3.0;
                for i in 0..3 {
                    s.put(ID_DT_LS_STYLE_BASE + i, Rect::new(lx + i as f32 * (tw3 + 6.0), ly + 124.0, tw3, 28.0));
                }
                s.put(ID_DT_LS_24H, Rect::new(lx, ly + 172.0, bw2, 28.0));
                s.put(ID_DT_LS_LOCK_WAKE, Rect::new(lx + bw2 + 8.0, ly + 172.0, bw2, 28.0));
            }
        }
    } else if page == PAGE_WIDGETS {
        let left_w = (body_w * 0.54).clamp(400.0, 560.0);
        let right_w = body_w - left_w - gap;
        s.center = Rect::new(body_x, body_y, left_w, body_h);
        s.right = Rect::new(body_x + left_w + gap, body_y, right_w, body_h);

        let lx = s.center.x + 16.0;
        let lw = s.center.w - 32.0;
        let ly = s.center.y;
        let bw4 = (lw - 15.0) / 4.0;
        s.put(ID_WGT_ENABLE, Rect::new(lx, ly + 42.0, bw4, 28.0));
        s.put(ID_WGT_LOCK_ALL, Rect::new(lx + bw4 + 5.0, ly + 42.0, bw4, 28.0));
        s.put(ID_WGT_STARTER, Rect::new(lx + (bw4 + 5.0) * 2.0, ly + 42.0, bw4, 28.0));
        s.put(ID_WGT_CLEAR, Rect::new(lx + (bw4 + 5.0) * 3.0, ly + 42.0, bw4, 28.0));

        let cw7 = (lw - 30.0) / 7.0;
        for i in 0..7 {
            s.put(ID_WGT_CAT_BASE + i, Rect::new(lx + i as f32 * (cw7 + 5.0), ly + 78.0, cw7, 24.0));
        }
        s.put(ID_WGT_CATALOG_LIST, Rect::new(lx, ly + 112.0, lw, (s.center.bottom() - 16.0 - (ly + 112.0)).max(150.0)));

        let rx = s.right.x + 16.0;
        let rw = s.right.w - 32.0;
        let ry = s.right.y;
        let active_h = (s.right.h * 0.42).clamp(130.0, 220.0);
        s.put(ID_WGT_ACTIVE_LIST, Rect::new(rx, ry + 44.0, rw, active_h));

        let iy = ry + 44.0 + active_h + 16.0;
        let sw5 = (rw - 20.0) / 5.0;
        for i in 0..5 {
            s.put(ID_WGT_SURF_BASE + i, Rect::new(rx + i as f32 * (sw5 + 5.0), iy + 18.0, sw5, 26.0));
        }
        let aw6 = (rw - 25.0) / 6.0;
        for i in 0..6 {
            s.put(ID_WGT_ACCENT_BASE + i, Rect::new(rx + i as f32 * (aw6 + 5.0), iy + 68.0, aw6, 24.0));
        }
        s.put(ID_WGT_SCALE_MINUS, Rect::new(rx, iy + 116.0, 52.0, 28.0));
        s.put(ID_WGT_SCALE_PLUS, Rect::new(rx + 148.0, iy + 116.0, 52.0, 28.0));
        s.put(ID_WGT_REMOVE_SEL, Rect::new(rx + rw - 92.0, iy + 116.0, 92.0, 28.0));

        let sn4 = (rw - 15.0) / 4.0;
        for i in 0..4 {
            s.put(ID_WGT_SNAP_BASE + i, Rect::new(rx + i as f32 * (sn4 + 5.0), iy + 168.0, sn4, 26.0));
        }
    }

    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_scenes_keep_controls_in_bounds_across_all_pages() {
        for page in [
            PAGE_WALLPAPER,
            PAGE_PLAYLISTS,
            PAGE_PREFERENCES,
            PAGE_DESKTOP,
            PAGE_WIDGETS,
        ] {
            for sub in 0..4 {
                let s = build_scene(1280.0, 800.0, page, sub % 2, sub % 3, sub, true);
                assert!(!s.controls.is_empty());
                for p in &s.controls {
                    assert!(
                        p.rect.w > 0.0 && p.rect.h > 0.0,
                        "degenerate control {} on page {}",
                        p.id,
                        page
                    );
                    assert!(
                        p.rect.x >= 0.0
                            && p.rect.y >= 0.0
                            && p.rect.right() <= 1280.5
                            && p.rect.bottom() <= 800.5,
                        "out-of-bounds control {} ({:?}) on page {}",
                        p.id,
                        p.rect,
                        page
                    );
                }
            }
        }
    }
}
