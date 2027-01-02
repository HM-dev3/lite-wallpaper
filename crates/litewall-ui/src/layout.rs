//! Pure DIP geometry for Obsidian Atelier 4.0: no HWND, settings, IPC or library operations.

use crate::social_links::{SocialLinks, WallpaperSources};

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
pub enum Pane {
    Shell,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub id: i32,
    pub pane: Pane,
    pub rect: Rect,
    pub visible: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    pub footer_y: f32,
    pub preview_height: f32,
    pub center_height: f32,
    pub right_height: f32,
    pub library_title_y: f32,
    pub search_y: f32,
    pub list_y: f32,
    pub list_h: f32,
    pub playlist_list_rect: Rect,
    pub rail: Rect,
    pub has_library: bool,
    pub desktop_tabs_bar: Rect,
    pub prefs_tabs_bar: Rect,
    pub desktop_preview: Rect,
    pub widget_preview_stage: Rect,
    pub sidebar: Rect,
    pub center: Rect,
    pub right: Rect,
    pub footer: Rect,
    pub preview: Rect,
    pub information: Rect,
    pub controls: Vec<Placement>,
}

pub const PAGE_WALLPAPER: i32 = 0;
pub const PAGE_PLAYLISTS: i32 = 1;
pub const PAGE_PREFERENCES: i32 = 2;
pub const PAGE_DESKTOP: i32 = 3;
pub const PAGE_WIDGETS: i32 = 4;
pub const INSPECTOR_TAB_PLAYBACK: i32 = 0;
pub const INSPECTOR_TAB_ADJUST: i32 = 1;
pub const DESKTOP_TAB_TASKBAR: i32 = 0;
pub const DESKTOP_TAB_START_MENU: i32 = 1;
pub const DESKTOP_TAB_STATS: i32 = 2;
pub const DESKTOP_TAB_TOP_BAR: i32 = 3;
pub const DESKTOP_TAB_TOP_BAR_BEHAVIOR: i32 = 30;
pub const DESKTOP_TAB_TASKBAR_TWEAKS: i32 = 31;
pub const DESKTOP_TAB_LOCK_SCREEN: i32 = 4;
pub const DESKTOP_TAB_CURSORS: i32 = 5;
pub const DESKTOP_TAB_WHEEL: i32 = 6;
pub const DESKTOP_TAB_SHELL_PANELS: i32 = 7;
pub const DESKTOP_TAB_EXPLORER: i32 = 8;
pub const PREFS_TAB_GENERAL: i32 = 0;
pub const PREFS_TAB_AUTOMATION: i32 = 1;
pub const PREFS_TAB_ABOUT: i32 = 2;
pub const SOCIAL_BUTTON_BASE: i32 = 300;
pub const WALLPAPER_SOURCE_BASE: i32 = 320;
pub const UPDATE_BUTTON: i32 = 295;
pub const SUPPORT_BUTTON: i32 = 296;
pub const WHEEL_BUTTON: i32 = 297;
pub const SNOW_BUTTON: i32 = 761;
pub const BTN_DESKTOP_TAB_WHEEL: i32 = 762;
pub const BTN_PREFS_TAB_GENERAL: i32 = 763;
pub const BTN_PREFS_TAB_AUTOMATION: i32 = 764;
pub const BTN_PREFS_TAB_ABOUT: i32 = 765;
pub const BTN_PREF_PROF_ADAPTIVE: i32 = 766;
pub const BTN_PREF_PROF_ECO: i32 = 767;
pub const BTN_PREF_PROF_CINEMA: i32 = 768;
pub const BTN_LS_SOURCE_CURRENT: i32 = 769;
pub const BTN_LS_CHOOSE_WALLPAPER: i32 = 770;
pub const BTN_TOPBAR_PREVIEW_MODE: i32 = 771;
pub const BTN_FOOTER_AUTO_OPT: i32 = 772;
pub const BTN_GUIDE: i32 = 773;
pub const YT_HELP_BUTTON: i32 = 774;
pub const BTN_TOPBAR_SUBTAB_STYLE: i32 = 782;
pub const BTN_TOPBAR_SUBTAB_BEHAVIOR: i32 = 783;
pub const BTN_TOPBAR_TRIGGER_BASE: i32 = 784;
pub const LBL_TOPBAR_DELAY: i32 = 788;
pub const SLD_TOPBAR_DELAY: i32 = 789;
pub const BTN_TOPBAR_HOTKEY: i32 = 790;
pub const BTN_TOPBAR_HOTKEY_CLEAR: i32 = 791;
pub const BTN_TOPBAR_POS_BASE: i32 = 950;
pub const LBL_TOPBAR_POS_HINT: i32 = 798;
pub const EDT_TOPBAR_HIDE_APPS: i32 = 799;
pub const EDT_TOPBAR_MOVE_APPS: i32 = 800;
pub const BTN_TOPBAR_MOVEPOS_BASE: i32 = 958;
pub const LBL_TOPBAR_APPS_TIP: i32 = 807;
pub const CHK_TOPBAR_REACTIVE_EYES: i32 = 820;
pub const BTN_TOPBAR_POS_RESET: i32 = 822;
pub const BTN_TOPBAR_NOTIF_MODE_BASE: i32 = 966;
pub const CHK_TOPBAR_DOWNLOADS: i32 = 824;
pub const CHK_TOPBAR_LIVE_CALLS: i32 = 825;
pub const BTN_DESKTOP_TAB_PANELS: i32 = 830;
pub const CHK_PNL_ENABLED: i32 = 831;
pub const BTN_PNL_RESTORE: i32 = 832;
pub const LBL_PNL_STATUS: i32 = 833;
pub const LBL_PNL_OPACITY: i32 = 840;
pub const SLD_PNL_OPACITY: i32 = 841;
pub const LBL_PNL_BLUR: i32 = 842;
pub const SLD_PNL_BLUR: i32 = 843;
pub const LBL_PNL_RADIUS: i32 = 844;
pub const SLD_PNL_RADIUS: i32 = 845;
pub const BTN_PNL_TILE_BASE: i32 = 846;
pub const CHK_PNL_NOTIFS: i32 = 853;
pub const CHK_PNL_CC: i32 = 854;
pub const CHK_PNL_TOASTS: i32 = 855;
pub const CHK_PNL_HIDE_FOCUS: i32 = 856;
pub const CHK_PNL_HIDE_SCROLL: i32 = 857;
pub const CHK_PNL_HIDE_PIPS: i32 = 858;
pub const BTN_DESKTOP_TAB_EXPLORER: i32 = 870;
pub const CHK_EXP_ENABLED: i32 = 871;
pub const BTN_EXP_RESTORE: i32 = 872;
pub const LBL_EXP_STATUS: i32 = 873;
pub const LBL_EXP_BLUR: i32 = 874;
pub const SLD_EXP_BLUR: i32 = 875;
pub const LBL_EXP_OPACITY: i32 = 880;
pub const SLD_EXP_OPACITY: i32 = 881;
pub const LBL_EXP_RADIUS: i32 = 882;
pub const SLD_EXP_RADIUS: i32 = 883;
pub const BTN_EXP_DRIVE_BASE: i32 = 884;
pub const BTN_EXP_ICON_BASE: i32 = 894;
pub const CHK_EXP_SCROLL: i32 = 899;
pub const CHK_EXP_DIVIDERS: i32 = 900;
pub const CHK_EXP_COMPACT_TABS: i32 = 901;
pub const BTN_CURSOR_PACK_NATIVE: i32 = 902;
pub const BTN_CURSOR_PACK_CUSTOM: i32 = 903;
pub const BTN_CURSOR_BROWSE: i32 = 904;
pub const LBL_CURSOR_TEXT_SIZE: i32 = 905;
pub const SLD_CURSOR_TEXT_SIZE: i32 = 906;
pub const CHK_REPLACE_UNCOMPRESSED: i32 = 907;
pub const BTN_REMOVE_DUPLICATES: i32 = 908;
pub const CHK_WGT_AUTO_SNAP: i32 = 909;
pub const CHK_TOPBAR_FOCUS: i32 = 910;
pub const BTN_IMPORT_FOLDER: i32 = 911;
pub const BTN_STUDIO_THEME_DARK: i32 = 912;
pub const BTN_STUDIO_THEME_LIGHT: i32 = 913;
pub const BTN_TB_SUBTAB_STYLE: i32 = 914;
pub const BTN_TB_SUBTAB_TWEAKS: i32 = 915;
pub const BTN_TB_COMBINE_BASE: i32 = 920;
pub const CHK_TB_DOCK_ANIM: i32 = 923;
pub const LBL_TB_DOCK_SCALE: i32 = 924;
pub const SLD_TB_DOCK_SCALE: i32 = 925;
pub const LBL_TB_HEIGHT: i32 = 926;
pub const SLD_TB_HEIGHT: i32 = 927;
pub const LBL_TB_ICON_SCALE: i32 = 928;
pub const SLD_TB_ICON_SCALE: i32 = 929;
pub const CHK_TB_HIDE_DESKTOP: i32 = 930;
pub const CHK_TB_HIDE_BELL: i32 = 931;
pub const CHK_TB_HIDE_CLOCK: i32 = 932;
pub const CHK_TB_HIDE_INPUT: i32 = 933;
pub const CHK_TB_HIDE_CHEVRON: i32 = 934;
pub const LBL_TB_TRAY_SPACE: i32 = 935;
pub const SLD_TB_TRAY_SPACE: i32 = 936;
pub const LBL_TB_OVERFLOW_COLS: i32 = 937;
pub const SLD_TB_OVERFLOW_COLS: i32 = 938;
pub const CHK_SM_POWER_BUTTONS: i32 = 939;
pub const EDT_EXP_GLASS_EXE: i32 = 940;
pub const BTN_EXP_GLASS_ADD: i32 = 941;
pub const BTN_EXP_GLASS_DEL: i32 = 942;
pub const BTN_EXP_GLASS_BACKDROP_BASE: i32 = 943;
pub const LBL_EXP_GLASS_OPACITY: i32 = 946;
pub const SLD_EXP_GLASS_OPACITY: i32 = 947;
pub const LST_EXP_GLASS_APPS: i32 = 948;
pub const BTN_WGT_ADD_HTML: i32 = 949;
pub const LIBRARY_ROW_HEIGHT: f32 = 66.0;
pub const PLAYLIST_ROW_HEIGHT: f32 = 36.0;
pub const WGT_CATALOG_ROW_HEIGHT: f32 = 54.0;
pub const WGT_ACTIVE_ROW_HEIGHT: f32 = 46.0;

pub fn layout(width: f32, height: f32, page: i32, inspector_tab: i32) -> Scene {
    let rail_w = 74.0;
    let footer_h = 68.0;
    let margin = 20.0;
    let col_gap = 18.0;
    let footer_y = height - footer_h;
    let has_library = page == PAGE_WALLPAPER || page == PAGE_PLAYLISTS;
    let lib_w = if has_library {
        (width * 0.175).clamp(228.0, 260.0)
    } else {
        0.0
    };
    let side = rail_w + lib_w;
    let main_x = side + margin;
    let main_w = width - side - 2.0 * margin;

    let content_top = if page == PAGE_DESKTOP || page == PAGE_PREFERENCES {
        104.0
    } else {
        60.0
    };
    let content_h = footer_y - content_top - 12.0;

    let (cw, rw) = if page == PAGE_DESKTOP {
        let left_w = ((main_w - col_gap) * 0.43).clamp(368.0, 540.0);
        (left_w, main_w - col_gap - left_w)
    } else if page == PAGE_WALLPAPER {
        let right_w = (width * 0.24).clamp(306.0, 348.0);
        (main_w - col_gap - right_w, right_w)
    } else if page == PAGE_PLAYLISTS {
        let right_w = (main_w * 0.37).clamp(290.0, 380.0);
        (main_w - col_gap - right_w, right_w)
    } else if page == PAGE_WIDGETS {
        let left_w = ((main_w - col_gap) * 0.56).clamp(430.0, 860.0);
        (left_w, main_w - col_gap - left_w)
    } else if inspector_tab == PREFS_TAB_ABOUT {
        let left_w = ((main_w - col_gap) * 0.46).clamp(320.0, 620.0);
        (left_w, main_w - col_gap - left_w)
    } else if inspector_tab == PREFS_TAB_GENERAL {
        let left_w = ((main_w - col_gap) * 0.52).clamp(380.0, 740.0);
        (left_w, main_w - col_gap - left_w)
    } else {
        let half = (main_w - col_gap) / 2.0;
        (half, main_w - col_gap - half)
    };

    let mut scene = Scene {
        width,
        height,
        footer_y,
        rail: Rect::new(0.0, 0.0, rail_w, footer_y),
        has_library,
        sidebar: Rect::new(0.0, 0.0, side, footer_y),
        center: Rect::new(main_x, content_top, cw, content_h),
        right: Rect::new(main_x + cw + col_gap, content_top, rw, content_h),
        footer: Rect::new(0.0, footer_y, width, footer_h),
        ..Default::default()
    };

    let mut put = |id: i32, pane: Pane, x: f32, y: f32, w: f32, h: f32| {
        scene.controls.push(Placement {
            id,
            pane,
            rect: Rect::new(x, y, w, h),
            visible: id != UPDATE_BUTTON,
        });
    };

    // Sculpted Left Icon Rail (5 vertical icon-over-label tabs)
    for index in 0..5 {
        put(
            180 + index,
            Pane::Shell,
            11.0,
            74.0 + index as f32 * 56.0,
            52.0,
            48.0,
        );
    }

    // Context-aware Library Drawer (ONLY on Stage & Lists so Desktop/Widgets/Prefs breathe!)
    if has_library {
        let lib_x = rail_w + 14.0;
        let inner_lib = lib_w - 28.0;
        scene.library_title_y = 18.0;
        scene.search_y = 44.0;
        let sort_w = (inner_lib * 0.37).clamp(76.0, 94.0);
        let search_w = inner_lib - sort_w - 6.0;
        put(140, Pane::Shell, lib_x, scene.search_y, search_w, 30.0);
        put(
            141,
            Pane::Shell,
            lib_x + search_w + 6.0,
            scene.search_y,
            sort_w,
            30.0,
        );

        let filter_y = scene.search_y + 38.0;
        let filter_w = (inner_lib - 8.0) / 3.0;
        for index in 0..3 {
            put(
                196 + index,
                Pane::Shell,
                lib_x + index as f32 * (filter_w + 4.0),
                filter_y,
                filter_w,
                28.0,
            );
        }

        let list_y = filter_y + 36.0;
        let utility_y = footer_y - 90.0;
        let list_room = (utility_y - 8.0 - list_y).max(68.0);
        let full_rows = (list_room / LIBRARY_ROW_HEIGHT) as i32;
        let list_h = if full_rows > 0 {
            full_rows as f32 * LIBRARY_ROW_HEIGHT
        } else {
            list_room
        };
        scene.list_y = list_y;
        scene.list_h = list_h;
        put(110, Pane::Shell, lib_x, list_y, inner_lib, list_h);

        let util_w = (inner_lib - 25.0) / 6.0;
        for (idx, id) in [142, 143, 144, 145, 111, 671].into_iter().enumerate() {
            put(
                id,
                Pane::Shell,
                lib_x + idx as f32 * (util_w + 5.0),
                utility_y,
                util_w,
                28.0,
            );
        }
        let add_file_w = ((inner_lib - 6.0) * 0.58).round();
        put(100, Pane::Shell, lib_x, footer_y - 52.0, add_file_w, 36.0);
        put(
            BTN_IMPORT_FOLDER,
            Pane::Shell,
            lib_x + add_file_w + 6.0,
            footer_y - 52.0,
            inner_lib - add_file_w - 6.0,
            36.0,
        );
    }

    // Header utility pills (exact positions synced dynamically by sync_update_badge())
    let hr = main_x + main_w;
    put(UPDATE_BUTTON, Pane::Shell, hr - 118.0, 15.0, 118.0, 28.0);
    put(SUPPORT_BUTTON, Pane::Shell, hr - 224.0, 15.0, 98.0, 28.0);
    put(WHEEL_BUTTON, Pane::Shell, hr - 312.0, 15.0, 80.0, 28.0);
    put(SNOW_BUTTON, Pane::Shell, hr - 352.0, 15.0, 32.0, 28.0);
    put(BTN_GUIDE, Pane::Shell, hr - 432.0, 15.0, 72.0, 28.0);
    put(YT_HELP_BUTTON, Pane::Shell, hr - 514.0, 15.0, 74.0, 28.0);

    let panel_h = (content_h - 4.0).max(200.0);
    if page == PAGE_WALLPAPER {
        let info_h = 74.0;
        let gap_v = 12.0;
        let preview_h = (panel_h - info_h - gap_v).max(200.0);
        scene.preview_height = preview_h;
        scene.preview = Rect::new(0.0, 0.0, cw - 2.0, preview_h);
        scene.information = Rect::new(0.0, preview_h + gap_v, cw - 2.0, info_h);
        scene.center_height = content_h;

        // Clean right inspector sheet with Playback / Adjust switcher
        let pad = 16.0;
        let iw = (rw - 2.0) - 2.0 * pad;
        let tab_w = (iw - 8.0) / 2.0;
        put(270, Pane::Right, pad + 2.0, 14.0, tab_w, 28.0);
        put(271, Pane::Right, pad + 6.0 + tab_w, 14.0, tab_w, 28.0);

        if inspector_tab == INSPECTOR_TAB_ADJUST {
            for index in 0..5 {
                let row_y = 94.0 + index as f32 * 34.0;
                put(
                    130 + index,
                    Pane::Right,
                    pad + 80.0,
                    row_y,
                    iw - 128.0,
                    26.0,
                );
                put(
                    225 + index,
                    Pane::Right,
                    pad + iw - 42.0,
                    row_y,
                    42.0,
                    26.0,
                );
            }
            put(135, Pane::Right, pad, 268.0, iw, 30.0);

            put(260, Pane::Right, pad, 348.0, iw, 28.0);
            put(262, Pane::Right, pad + iw - 54.0, 384.0, 54.0, 18.0);
            put(261, Pane::Right, pad, 404.0, iw, 24.0);
            put(263, Pane::Right, pad, 438.0, iw, 28.0);
            put(264, Pane::Right, pad, 472.0, iw, 28.0);
        } else {
            put(104, Pane::Right, pad, 84.0, iw, 26.0);
            put(255, Pane::Right, pad, 129.0, iw, 26.0);
            let fit_w = (iw - 18.0) / 4.0;
            for (index, id) in [245, 246, 247, 254].into_iter().enumerate() {
                put(
                    id,
                    Pane::Right,
                    pad + index as f32 * (fit_w + 6.0),
                    173.0,
                    fit_w,
                    36.0,
                );
            }
            for index in 0..4 {
                put(
                    600 + index,
                    Pane::Right,
                    pad + index as f32 * (fit_w + 6.0),
                    227.0,
                    fit_w,
                    26.0,
                );
            }

            put(272, Pane::Right, pad + iw - 108.0, 282.0, 38.0, 22.0);
            put(249, Pane::Right, pad + iw - 64.0, 282.0, 64.0, 22.0);
            put(248, Pane::Right, pad, 306.0, iw, 24.0);
            let fps_w = (iw - 18.0) / 4.0;
            for index in 0..4 {
                put(
                    256 + index,
                    Pane::Right,
                    pad + index as f32 * (fps_w + 6.0),
                    358.0,
                    fps_w,
                    26.0,
                );
            }
            for index in 0..4 {
                put(
                    273 + index,
                    Pane::Right,
                    pad + index as f32 * (fps_w + 6.0),
                    404.0,
                    fps_w,
                    26.0,
                );
            }
            let dl_w = (iw - 8.0) / 2.0;
            for index in 0..WallpaperSources::all.len() as i32 {
                put(
                    WALLPAPER_SOURCE_BASE + index,
                    Pane::Right,
                    pad + index as f32 * (dl_w + 8.0),
                    466.0,
                    dl_w,
                    30.0,
                );
            }
        }
        scene.right_height = content_h;
    } else if page == PAGE_PLAYLISTS {
        let pad = 20.0;
        let iw = (cw - 2.0) - 2.0 * pad;
        let third = (iw - 16.0) / 3.0;
        put(148, Pane::Center, pad, 62.0, iw * 0.54 - 4.0, 32.0);
        put(
            149,
            Pane::Center,
            pad + iw * 0.54 + 4.0,
            62.0,
            iw * 0.46 - 4.0,
            32.0,
        );
        put(150, Pane::Center, pad, 102.0, third, 32.0);
        put(151, Pane::Center, pad + third + 8.0, 102.0, third, 32.0);
        put(
            152,
            Pane::Center,
            pad + 2.0 * (third + 8.0),
            102.0,
            third,
            32.0,
        );
        let items_btn_y = panel_h - 50.0;
        let list_rect = Rect::new(pad, 146.0, iw, (items_btn_y - 12.0 - 146.0).max(120.0));
        scene.playlist_list_rect = list_rect;
        put(
            153,
            Pane::Center,
            list_rect.x,
            list_rect.y,
            list_rect.w,
            list_rect.h,
        );
        let quarter = (iw - 18.0) / 4.0;
        for (idx, id) in [154, 155, 156, 157].into_iter().enumerate() {
            put(
                id,
                Pane::Center,
                pad + idx as f32 * (quarter + 6.0),
                items_btn_y,
                quarter,
                32.0,
            );
        }
        scene.center_height = content_h;

        let rpad = 20.0;
        let riw = (rw - 2.0) - 2.0 * rpad;
        put(158, Pane::Right, rpad, 168.0, 108.0, 32.0);
        put(159, Pane::Right, rpad + 116.0, 168.0, riw - 116.0, 32.0);
        let q_w = (riw - 16.0) / 5.0;
        for idx in 0..5 {
            put(
                610 + idx,
                Pane::Right,
                rpad + idx as f32 * (q_w + 4.0),
                208.0,
                q_w,
                24.0,
            );
        }
        put(160, Pane::Right, rpad, 240.0, riw, 28.0);
        put(161, Pane::Right, rpad, 274.0, riw, 28.0);
        put(615, Pane::Right, rpad, 320.0, riw, 28.0);

        let prev_next_y = panel_h - 50.0;
        let play_y = prev_next_y - 46.0;
        let half = (riw - 8.0) / 2.0;
        put(162, Pane::Right, rpad, play_y, riw, 38.0);
        put(163, Pane::Right, rpad, prev_next_y, half, 32.0);
        put(164, Pane::Right, rpad + half + 8.0, prev_next_y, half, 32.0);
        scene.right_height = content_h;
    } else if page == PAGE_DESKTOP {
        // Full-width 9-tab segmented pill bar spanning cleanly above both columns
        scene.desktop_tabs_bar = Rect::new(main_x, 60.0, main_w, 34.0);
        let d_ids = [
            460,
            461,
            BTN_DESKTOP_TAB_PANELS,
            BTN_DESKTOP_TAB_EXPLORER,
            480,
            640,
            672,
            700,
            BTN_DESKTOP_TAB_WHEEL,
        ];
        let tab_w = (main_w - 8.0 - 8.0 * 4.0) / 9.0;
        for (idx, id) in d_ids.into_iter().enumerate() {
            put(
                id,
                Pane::Shell,
                main_x + 4.0 + idx as f32 * (tab_w + 4.0),
                63.0,
                tab_w,
                28.0,
            );
        }

        // Left column: Live Interactive Desktop Preview + Frameless Master Toggle & Status
        let c_w = cw - 2.0;
        let preview_h = if inspector_tab == DESKTOP_TAB_LOCK_SCREEN {
            (content_h - 196.0).clamp(185.0, 296.0)
        } else {
            (content_h - 148.0).clamp(210.0, 340.0)
        };
        scene.desktop_preview = Rect::new(0.0, 0.0, c_w, preview_h);
        if inspector_tab == DESKTOP_TAB_LOCK_SCREEN {
            let py = preview_h + 14.0;
            let src_w = (c_w - 40.0) / 2.0;
            put(BTN_LS_SOURCE_CURRENT, Pane::Center, 16.0, py + 16.0, src_w, 28.0);
            put(
                BTN_LS_CHOOSE_WALLPAPER,
                Pane::Center,
                16.0 + src_w + 8.0,
                py + 16.0,
                src_w,
                28.0,
            );
            put(676, Pane::Center, 16.0, py + 52.0, c_w - 166.0, 30.0);
            put(677, Pane::Center, c_w - 138.0, py + 52.0, 122.0, 30.0);
            put(675, Pane::Center, 16.0, py + 88.0, c_w - 32.0, 20.0);
            scene.center_height = (py + 156.0).min(content_h);
        } else if inspector_tab == DESKTOP_TAB_TOP_BAR
            || inspector_tab == DESKTOP_TAB_TOP_BAR_BEHAVIOR
        {
            let py = preview_h + 18.0;
            let prev_w = 122.0;
            let rst_w = 72.0;
            put(641, Pane::Center, 16.0, py, (c_w - prev_w - rst_w - 48.0).max(120.0), 28.0);
            put(
                BTN_TOPBAR_PREVIEW_MODE,
                Pane::Center,
                c_w - rst_w - prev_w - 24.0,
                py,
                prev_w,
                28.0,
            );
            put(642, Pane::Center, c_w - rst_w - 16.0, py, rst_w, 28.0);
            put(643, Pane::Center, 16.0, py + 34.0, c_w - 32.0, 20.0);
            scene.center_height = (py + 104.0).min(content_h);
        } else {
            let py = preview_h + 18.0;
            let (en_id, rst_id, st_id) = match inspector_tab {
                DESKTOP_TAB_START_MENU => (462, 463, 464),
                DESKTOP_TAB_SHELL_PANELS => (CHK_PNL_ENABLED, BTN_PNL_RESTORE, LBL_PNL_STATUS),
                DESKTOP_TAB_EXPLORER => (CHK_EXP_ENABLED, BTN_EXP_RESTORE, LBL_EXP_STATUS),
                DESKTOP_TAB_CURSORS => (701, 702, 703),
                DESKTOP_TAB_STATS => (481, 482, 483),
                DESKTOP_TAB_WHEEL => (430, 431, 446),
                _ => (400, 401, 419),
            };
            let btn_w = if inspector_tab == DESKTOP_TAB_WHEEL {
                106.0
            } else {
                92.0
            };
            put(en_id, Pane::Center, 16.0, py, c_w - btn_w - 40.0, 28.0);
            put(rst_id, Pane::Center, c_w - btn_w - 16.0, py, btn_w, 28.0);
            put(st_id, Pane::Center, 16.0, py + 34.0, c_w - 32.0, 20.0);
            scene.center_height = (py + 104.0).min(content_h);
        }

        // Right column: Clean frameless customization flow (fits 1100x660 with ZERO scroll!)
        let pad = 22.0;
        let riw = (rw - 2.0) - 2.0 * pad;
        let rhalf = (riw - 14.0) / 2.0;

        if inspector_tab == DESKTOP_TAB_CURSORS {
            let pk_w = (riw - 24.0) / 4.0;
            for idx in 0..4 {
                put(704 + idx, Pane::Right, pad + idx as f32 * (pk_w + 8.0), 34.0, pk_w, 46.0);
                put(708 + idx, Pane::Right, pad + idx as f32 * (pk_w + 8.0), 86.0, pk_w, 46.0);
            }
            put(BTN_CURSOR_PACK_NATIVE, Pane::Right, pad, 138.0, rhalf, 28.0);
            put(
                BTN_CURSOR_PACK_CUSTOM,
                Pane::Right,
                pad + rhalf + 14.0,
                138.0,
                rhalf - 72.0,
                28.0,
            );
            put(BTN_CURSOR_BROWSE, Pane::Right, pad + riw - 66.0, 138.0, 66.0, 28.0);
            put(714, Pane::Right, pad, 184.0, rhalf, 16.0);
            put(715, Pane::Right, pad, 202.0, rhalf, 22.0);
            put(LBL_CURSOR_TEXT_SIZE, Pane::Right, pad + rhalf + 14.0, 184.0, rhalf, 16.0);
            put(SLD_CURSOR_TEXT_SIZE, Pane::Right, pad + rhalf + 14.0, 202.0, rhalf, 22.0);
            let sw_w = (riw - 42.0) / 8.0;
            for idx in 0..8 {
                put(718 + idx, Pane::Right, pad + idx as f32 * (sw_w + 6.0), 250.0, sw_w, 28.0);
            }
            put(731, Pane::Right, pad, 290.0, rhalf, 28.0);
            put(732, Pane::Right, pad + rhalf + 14.0, 290.0, rhalf, 28.0);
            scene.right_height = 336.0;
        } else if inspector_tab == DESKTOP_TAB_LOCK_SCREEN {
            // Section 1: Live Lock Overlay
            put(682, Pane::Right, pad, 22.0, riw, 26.0);
            put(678, Pane::Right, pad, 54.0, rhalf, 24.0);
            put(679, Pane::Right, pad + rhalf + 14.0, 54.0, rhalf, 24.0);
            put(687, Pane::Right, pad, 82.0, rhalf, 24.0);
            // Section 2: Windows Win+L Live Engine (Admin)
            put(810, Pane::Right, pad, 134.0, riw - 118.0, 26.0);
            put(811, Pane::Right, pad + riw - 110.0, 134.0, 110.0, 26.0);
            put(812, Pane::Right, pad, 164.0, rhalf, 24.0);
            put(813, Pane::Right, pad + rhalf + 14.0, 164.0, rhalf, 24.0);
            put(673, Pane::Right, pad, 192.0, riw - 108.0, 26.0);
            put(674, Pane::Right, pad + riw - 98.0, 192.0, 98.0, 26.0);
            // Section 3: Clock & Widgets
            let rows: [(i32, i32); 3] = [(680, 681), (686, 683), (684, 685)];
            for (r, (lid, rid)) in rows.into_iter().enumerate() {
                let y = 250.0 + r as f32 * 28.0;
                put(lid, Pane::Right, pad, y, rhalf, 24.0);
                put(rid, Pane::Right, pad + rhalf + 14.0, y, rhalf, 24.0);
            }
            put(689, Pane::Right, pad, 356.0, rhalf, 26.0);
            put(690, Pane::Right, pad + rhalf + 14.0, 356.0, rhalf, 26.0);
            put(688, Pane::Right, pad + riw - 96.0, 396.0, 96.0, 26.0);
            scene.right_height = 436.0;
        } else if inspector_tab == DESKTOP_TAB_TOP_BAR {
            let sub_w = (riw - 6.0) / 2.0;
            put(BTN_TOPBAR_SUBTAB_STYLE, Pane::Right, pad, 4.0, sub_w, 24.0);
            put(
                BTN_TOPBAR_SUBTAB_BEHAVIOR,
                Pane::Right,
                pad + sub_w + 6.0,
                4.0,
                sub_w,
                24.0,
            );
            let mode_w = (riw - 12.0) / 3.0;
            for (idx, id) in [644, 645, 780].into_iter().enumerate() {
                put(id, Pane::Right, pad + idx as f32 * (mode_w + 6.0), 45.0, mode_w, 21.0);
            }
            let mode_w2 = (riw - 6.0) / 2.0;
            for (idx, id) in [781, 646].into_iter().enumerate() {
                put(id, Pane::Right, pad + idx as f32 * (mode_w2 + 6.0), 69.0, mode_w2, 21.0);
            }
            let surf_w = (riw - 24.0) / 5.0;
            for (idx, id) in [647, 648, 649, 650, 734].into_iter().enumerate() {
                put(id, Pane::Right, pad + idx as f32 * (surf_w + 6.0), 107.0, surf_w, 21.0);
            }
            let quad_w = (rhalf - 12.0) / 4.0;
            for idx in 0..4 {
                put(735 + idx, Pane::Right, pad + idx as f32 * (quad_w + 4.0), 145.0, quad_w, 21.0);
                put(
                    739 + idx,
                    Pane::Right,
                    pad + rhalf + 14.0 + idx as f32 * (quad_w + 4.0),
                    145.0,
                    quad_w,
                    21.0,
                );
            }
            let sw_w = (riw - 42.0) / 8.0;
            for idx in 0..8 {
                put(743 + idx, Pane::Right, pad + idx as f32 * (sw_w + 6.0), 183.0, sw_w, 20.0);
            }
            put(651, Pane::Right, pad, 208.0, riw, 13.0);
            put(652, Pane::Right, pad, 221.0, riw, 18.0);
            let rows: [(i32, i32); 6] = [
                (653, 654),
                (655, 656),
                (657, 658),
                (659, 660),
                (751, 752),
                (661, 664),
            ];
            for (r, (left_id, right_id)) in rows.into_iter().enumerate() {
                let y = 260.0 + r as f32 * 24.0;
                if left_id == 657 {
                    let fmt_w = 50.0;
                    put(left_id, Pane::Right, pad, y, rhalf - fmt_w - 4.0, 22.0);
                    put(815, Pane::Right, pad + rhalf - fmt_w, y, fmt_w, 22.0);
                } else {
                    put(left_id, Pane::Right, pad, y, rhalf, 22.0);
                }
                put(right_id, Pane::Right, pad + rhalf + 14.0, y, rhalf, 22.0);
            }
            put(662, Pane::Right, pad, 408.0, riw, 13.0);
            put(663, Pane::Right, pad, 421.0, riw, 18.0);
            put(CHK_TOPBAR_REACTIVE_EYES, Pane::Right, pad, 443.0, rhalf, 22.0);
            put(CHK_TOPBAR_FOCUS, Pane::Right, pad + rhalf + 14.0, 443.0, rhalf, 22.0);
            scene.right_height = 470.0;
        } else if inspector_tab == DESKTOP_TAB_TOP_BAR_BEHAVIOR {
            let sub_w = (riw - 6.0) / 2.0;
            put(BTN_TOPBAR_SUBTAB_STYLE, Pane::Right, pad, 4.0, sub_w, 24.0);
            put(
                BTN_TOPBAR_SUBTAB_BEHAVIOR,
                Pane::Right,
                pad + sub_w + 6.0,
                4.0,
                sub_w,
                24.0,
            );
            let trig_w = (riw - 18.0) / 4.0;
            for idx in 0..4 {
                put(
                    BTN_TOPBAR_TRIGGER_BASE + idx,
                    Pane::Right,
                    pad + idx as f32 * (trig_w + 6.0),
                    46.0,
                    trig_w,
                    22.0,
                );
            }
            put(LBL_TOPBAR_DELAY, Pane::Right, pad, 72.0, riw, 13.0);
            put(SLD_TOPBAR_DELAY, Pane::Right, pad, 85.0, riw, 18.0);
            put(BTN_TOPBAR_HOTKEY, Pane::Right, pad, 122.0, riw - 86.0, 24.0);
            put(
                BTN_TOPBAR_HOTKEY_CLEAR,
                Pane::Right,
                pad + riw - 78.0,
                122.0,
                78.0,
                24.0,
            );
            let pos_w = (riw - 18.0) / 4.0;
            for idx in 0..4 {
                put(
                    BTN_TOPBAR_POS_BASE + idx,
                    Pane::Right,
                    pad + idx as f32 * (pos_w + 6.0),
                    170.0,
                    pos_w,
                    22.0,
                );
                put(
                    BTN_TOPBAR_POS_BASE + 4 + idx,
                    Pane::Right,
                    pad + idx as f32 * (pos_w + 6.0),
                    196.0,
                    pos_w,
                    22.0,
                );
            }
            put(LBL_TOPBAR_POS_HINT, Pane::Right, pad, 220.0, riw, 14.0);
            put(BTN_TOPBAR_POS_RESET, Pane::Right, pad, 236.0, riw, 22.0);
            let notif_w = (riw - 12.0) / 3.0;
            for idx in 0..3 {
                put(
                    BTN_TOPBAR_NOTIF_MODE_BASE + idx,
                    Pane::Right,
                    pad + idx as f32 * (notif_w + 6.0),
                    279.0,
                    notif_w,
                    21.0,
                );
            }
            let half_live = (riw - 8.0) * 0.5;
            put(CHK_TOPBAR_DOWNLOADS, Pane::Right, pad, 303.0, half_live, 19.0);
            put(
                CHK_TOPBAR_LIVE_CALLS,
                Pane::Right,
                pad + half_live + 8.0,
                303.0,
                half_live,
                19.0,
            );
            put(EDT_TOPBAR_HIDE_APPS, Pane::Right, pad, 337.0, riw, 21.0);
            put(EDT_TOPBAR_MOVE_APPS, Pane::Right, pad, 374.0, riw, 21.0);
            for idx in 0..4 {
                put(
                    BTN_TOPBAR_MOVEPOS_BASE + idx,
                    Pane::Right,
                    pad + idx as f32 * (pos_w + 6.0),
                    411.0,
                    pos_w,
                    20.0,
                );
                put(
                    BTN_TOPBAR_MOVEPOS_BASE + 4 + idx,
                    Pane::Right,
                    pad + idx as f32 * (pos_w + 6.0),
                    434.0,
                    pos_w,
                    20.0,
                );
            }
            put(LBL_TOPBAR_APPS_TIP, Pane::Right, pad, 456.0, riw, 13.0);
            scene.right_height = 470.0;
        } else if inspector_tab == DESKTOP_TAB_SHELL_PANELS {
            put(LBL_PNL_BLUR, Pane::Right, pad, 28.0, rhalf, 14.0);
            put(SLD_PNL_BLUR, Pane::Right, pad, 44.0, rhalf, 20.0);
            put(LBL_PNL_OPACITY, Pane::Right, pad + rhalf + 14.0, 28.0, rhalf, 14.0);
            put(SLD_PNL_OPACITY, Pane::Right, pad + rhalf + 14.0, 44.0, rhalf, 20.0);
            put(LBL_PNL_RADIUS, Pane::Right, pad, 76.0, riw, 14.0);
            put(SLD_PNL_RADIUS, Pane::Right, pad, 92.0, riw, 20.0);
            let tile_w = (riw - 12.0) / 3.0;
            for idx in 0..3 {
                put(
                    BTN_PNL_TILE_BASE + idx,
                    Pane::Right,
                    pad + idx as f32 * (tile_w + 6.0),
                    140.0,
                    tile_w,
                    26.0,
                );
            }
            let rows: [(i32, i32); 3] = [
                (CHK_PNL_NOTIFS, CHK_PNL_CC),
                (CHK_PNL_TOASTS, CHK_PNL_HIDE_FOCUS),
                (CHK_PNL_HIDE_SCROLL, CHK_PNL_HIDE_PIPS),
            ];
            for (r, (lid, rid)) in rows.into_iter().enumerate() {
                let y = 184.0 + r as f32 * 28.0;
                put(lid, Pane::Right, pad, y, rhalf, 24.0);
                put(rid, Pane::Right, pad + rhalf + 14.0, y, rhalf, 24.0);
            }
            scene.right_height = 282.0;
        } else if inspector_tab == DESKTOP_TAB_EXPLORER {
            put(LBL_EXP_BLUR, Pane::Right, pad, 28.0, rhalf, 14.0);
            put(SLD_EXP_BLUR, Pane::Right, pad, 44.0, rhalf, 20.0);
            put(LBL_EXP_OPACITY, Pane::Right, pad + rhalf + 14.0, 28.0, rhalf, 14.0);
            put(SLD_EXP_OPACITY, Pane::Right, pad + rhalf + 14.0, 44.0, rhalf, 20.0);
            put(LBL_EXP_RADIUS, Pane::Right, pad, 74.0, riw, 14.0);
            put(SLD_EXP_RADIUS, Pane::Right, pad, 90.0, riw, 20.0);
            let q5 = (riw - 24.0) / 5.0;
            for idx in 0..5 {
                put(
                    BTN_EXP_DRIVE_BASE + idx,
                    Pane::Right,
                    pad + idx as f32 * (q5 + 6.0),
                    132.0,
                    q5,
                    26.0,
                );
            }
            put(BTN_EXP_ICON_BASE, Pane::Right, pad, 182.0, rhalf, 28.0);
            put(
                BTN_EXP_ICON_BASE + 1,
                Pane::Right,
                pad + rhalf + 14.0,
                182.0,
                rhalf,
                28.0,
            );
            put(CHK_EXP_SCROLL, Pane::Right, pad, 246.0, rhalf, 24.0);
            put(CHK_EXP_COMPACT_TABS, Pane::Right, pad + rhalf + 14.0, 246.0, rhalf, 24.0);
            put(CHK_EXP_DIVIDERS, Pane::Right, pad, 276.0, riw, 24.0);
            let add_w = ((riw - 12.0) * 0.22).floor();
            let edt_w = riw - 2.0 * add_w - 12.0;
            put(EDT_EXP_GLASS_EXE, Pane::Right, pad, 324.0, edt_w, 24.0);
            put(BTN_EXP_GLASS_ADD, Pane::Right, pad + edt_w + 6.0, 324.0, add_w, 24.0);
            put(
                BTN_EXP_GLASS_DEL,
                Pane::Right,
                pad + edt_w + add_w + 12.0,
                324.0,
                add_w,
                24.0,
            );
            let b3 = (riw - 12.0) / 3.0;
            for idx in 0..3 {
                put(
                    BTN_EXP_GLASS_BACKDROP_BASE + idx,
                    Pane::Right,
                    pad + idx as f32 * (b3 + 6.0),
                    354.0,
                    b3,
                    22.0,
                );
            }
            put(LBL_EXP_GLASS_OPACITY, Pane::Right, pad, 381.0, riw, 14.0);
            put(SLD_EXP_GLASS_OPACITY, Pane::Right, pad, 396.0, riw, 18.0);
            put(LST_EXP_GLASS_APPS, Pane::Right, pad, 418.0, riw, 48.0);
            scene.right_height = 470.0;
        } else if inspector_tab == DESKTOP_TAB_START_MENU {
            let sm_style_w = (riw - 16.0) / 3.0;
            for index in 0..3 {
                put(465 + index, Pane::Right, pad + index as f32 * (sm_style_w + 8.0), 34.0, sm_style_w, 48.0);
                put(628 + index, Pane::Right, pad + index as f32 * (sm_style_w + 8.0), 90.0, sm_style_w, 48.0);
            }
            put(468, Pane::Right, pad, 158.0, riw, 16.0);
            put(469, Pane::Right, pad, 176.0, riw, 22.0);
            let sm_size_w = (riw - 18.0) / 4.0;
            for index in 0..3 {
                put(470 + index, Pane::Right, pad + index as f32 * (sm_size_w + 6.0), 220.0, sm_size_w, 28.0);
            }
            put(633, Pane::Right, pad + 3.0 * (sm_size_w + 6.0), 220.0, sm_size_w, 28.0);
            put(473, Pane::Right, pad, 266.0, rhalf, 26.0);
            put(474, Pane::Right, pad + rhalf + 14.0, 266.0, rhalf, 26.0);
            put(475, Pane::Right, pad, 298.0, rhalf, 26.0);
            put(476, Pane::Right, pad + rhalf + 14.0, 298.0, rhalf, 26.0);
            put(477, Pane::Right, pad, 344.0, rhalf, 16.0);
            put(478, Pane::Right, pad, 362.0, rhalf, 22.0);
            put(631, Pane::Right, pad + rhalf + 14.0, 344.0, rhalf, 16.0);
            put(632, Pane::Right, pad + rhalf + 14.0, 362.0, rhalf, 22.0);
            put(CHK_SM_POWER_BUTTONS, Pane::Right, pad, 396.0, riw, 24.0);
            scene.right_height = 428.0;
        } else if inspector_tab == DESKTOP_TAB_STATS {
            let chk_w = (riw * 0.50).round();
            let unit_w = riw - chk_w - 12.0;
            for index in 0..5 {
                let y = 30.0 + index as f32 * 30.0;
                put(484 + index, Pane::Right, pad, y, chk_w, 26.0);
                put(489 + index, Pane::Right, pad + chk_w + 12.0, y, unit_w, 26.0);
            }
            // SSD Free Space drive selector (All Drives C:/D: or single drive)
            put(761, Pane::Right, pad + chk_w + 12.0, 180.0, unit_w, 26.0);
            let rate_w = (riw - 12.0) / 3.0;
            for index in 0..3 {
                put(753 + index, Pane::Right, pad + index as f32 * (rate_w + 6.0), 240.0, rate_w, 26.0);
                put(756 + index, Pane::Right, pad + index as f32 * (rate_w + 6.0), 286.0, rate_w, 26.0);
                put(494 + index, Pane::Right, pad + index as f32 * (rate_w + 6.0), 332.0, rate_w, 26.0);
            }
            put(759, Pane::Right, pad, 378.0, rhalf, 26.0);
            put(760, Pane::Right, pad + rhalf + 14.0, 378.0, rhalf, 26.0);
            put(497, Pane::Right, pad, 410.0, rhalf, 26.0);
            put(498, Pane::Right, pad + rhalf + 14.0, 410.0, rhalf, 26.0);
            scene.right_height = 460.0;
        } else if inspector_tab == DESKTOP_TAB_WHEEL {
            let mode_w = (riw - 12.0) / 3.0;
            for index in 0..3 {
                put(432 + index, Pane::Right, pad + index as f32 * (mode_w + 6.0), 26.0, mode_w, 26.0);
            }
            put(435, Pane::Right, pad, 62.0, rhalf, 24.0);
            put(436, Pane::Right, pad + rhalf + 14.0, 62.0, rhalf, 24.0);
            put(452, Pane::Right, pad, 90.0, rhalf, 24.0);
            put(453, Pane::Right, pad + rhalf + 14.0, 90.0, rhalf, 24.0);
            put(437, Pane::Right, pad, 138.0, rhalf, 28.0);
            put(447, Pane::Right, pad + rhalf + 14.0, 138.0, rhalf, 28.0);
            put(438, Pane::Right, pad, 176.0, rhalf, 16.0);
            put(439, Pane::Right, pad, 194.0, rhalf, 22.0);
            put(448, Pane::Right, pad + rhalf + 14.0, 176.0, rhalf, 16.0);
            put(449, Pane::Right, pad + rhalf + 14.0, 194.0, rhalf, 22.0);
            put(440, Pane::Right, pad, 242.0, riw, 136.0);
            let act_w = (riw - 24.0) / 5.0;
            for index in 0..5 {
                put(441 + index, Pane::Right, pad + index as f32 * (act_w + 6.0), 388.0, act_w, 28.0);
            }
            put(451, Pane::Right, pad, 428.0, riw - 134.0, 22.0);
            put(450, Pane::Right, pad + riw - 126.0, 426.0, 126.0, 28.0);
            scene.right_height = 476.0;
        } else if inspector_tab == DESKTOP_TAB_TASKBAR_TWEAKS {
            let sub_w = (riw - 6.0) / 2.0;
            put(BTN_TB_SUBTAB_STYLE, Pane::Right, pad, 4.0, sub_w, 24.0);
            put(BTN_TB_SUBTAB_TWEAKS, Pane::Right, pad + sub_w + 6.0, 4.0, sub_w, 24.0);

            // Section 1: App Button Grouping (visual preview cards)
            let cmb_w = (riw - 12.0) / 3.0;
            for i in 0..3 {
                put(BTN_TB_COMBINE_BASE + i, Pane::Right, pad + i as f32 * (cmb_w + 6.0), 48.0, cmb_w, 52.0);
            }

            // Section 2: Dock Motion & Proportions (with inline mini-diagrams at y=192..222 & y=200..222)
            put(CHK_TB_DOCK_ANIM, Pane::Right, pad, 128.0, rhalf, 24.0);
            put(LBL_TB_DOCK_SCALE, Pane::Right, pad, 156.0, rhalf, 13.0);
            put(SLD_TB_DOCK_SCALE, Pane::Right, pad, 170.0, rhalf, 18.0);
            put(LBL_TB_HEIGHT, Pane::Right, pad + rhalf + 14.0, 128.0, rhalf, 13.0);
            put(SLD_TB_HEIGHT, Pane::Right, pad + rhalf + 14.0, 142.0, rhalf, 18.0);
            put(LBL_TB_ICON_SCALE, Pane::Right, pad + rhalf + 14.0, 166.0, rhalf, 13.0);
            put(SLD_TB_ICON_SCALE, Pane::Right, pad + rhalf + 14.0, 180.0, rhalf, 18.0);

            // Section 3: System Tray Visibility (live tray map strip reserved at y=252..284)
            put(CHK_TB_HIDE_CHEVRON, Pane::Right, pad, 290.0, rhalf, 23.0);
            put(CHK_TB_HIDE_INPUT, Pane::Right, pad + rhalf + 14.0, 290.0, rhalf, 23.0);
            put(CHK_TB_HIDE_CLOCK, Pane::Right, pad, 316.0, rhalf, 23.0);
            put(CHK_TB_HIDE_BELL, Pane::Right, pad + rhalf + 14.0, 316.0, rhalf, 23.0);
            put(CHK_TB_HIDE_DESKTOP, Pane::Right, pad, 342.0, rhalf, 23.0);

            // Section 4: Tray Spacing & Overflow Popup (inline mini-diagrams at y=430..458)
            put(LBL_TB_TRAY_SPACE, Pane::Right, pad, 394.0, rhalf, 13.0);
            put(SLD_TB_TRAY_SPACE, Pane::Right, pad, 408.0, rhalf, 18.0);
            put(LBL_TB_OVERFLOW_COLS, Pane::Right, pad + rhalf + 14.0, 394.0, rhalf, 13.0);
            put(SLD_TB_OVERFLOW_COLS, Pane::Right, pad + rhalf + 14.0, 408.0, rhalf, 18.0);
            scene.right_height = 466.0;
        } else {
            // Taskbar
            let sub_w = (riw - 6.0) / 2.0;
            put(BTN_TB_SUBTAB_STYLE, Pane::Right, pad, 4.0, sub_w, 24.0);
            put(BTN_TB_SUBTAB_TWEAKS, Pane::Right, pad + sub_w + 6.0, 4.0, sub_w, 24.0);
            let style_w = (riw - 16.0) / 3.0;
            for index in 0..3 {
                put(402 + index, Pane::Right, pad + index as f32 * (style_w + 8.0), 48.0, style_w, 46.0);
                put(620 + index, Pane::Right, pad + index as f32 * (style_w + 8.0), 102.0, style_w, 46.0);
            }
            put(407, Pane::Right, pad, 166.0, rhalf, 16.0);
            put(408, Pane::Right, pad, 184.0, rhalf, 22.0);
            put(624, Pane::Right, pad + rhalf + 14.0, 166.0, rhalf, 16.0);
            put(625, Pane::Right, pad + rhalf + 14.0, 184.0, rhalf, 22.0);
            put(416, Pane::Right, pad, 232.0, rhalf, 26.0);
            put(417, Pane::Right, pad + rhalf + 14.0, 232.0, rhalf, 26.0);
            put(420, Pane::Right, pad, 264.0, rhalf, 26.0);
            put(626, Pane::Right, pad + rhalf + 14.0, 264.0, rhalf, 26.0);
            put(627, Pane::Right, pad, 296.0, rhalf, 26.0);
            put(422, Pane::Right, pad, 340.0, riw, 16.0);
            put(423, Pane::Right, pad, 358.0, riw, 22.0);
            scene.right_height = 404.0;
        }
    } else if page == PAGE_WIDGETS {
        // Giant Live Desktop Preview + Frameless Studio Controls
        let c_w = cw - 2.0;
        let pad = 6.0;
        let iw = c_w - 2.0 * pad;
        put(500, Pane::Center, pad, 0.0, iw - 108.0, 26.0);
        put(501, Pane::Center, pad + iw - 96.0, 0.0, 96.0, 26.0);
        put(502, Pane::Center, pad, 28.0, iw, 16.0);

        let stage_h = (content_h * 0.42).clamp(184.0, 326.0);
        scene.widget_preview_stage = Rect::new(pad, 48.0, iw, stage_h);

        let cat_y = 48.0 + stage_h + 12.0;
        let cat_w = (iw - 24.0) / 7.0;
        for (idx, id) in [539, 503, 504, 505, 506, 507, 691].into_iter().enumerate() {
            put(id, Pane::Center, pad + idx as f32 * (cat_w + 4.0), cat_y, cat_w, 24.0);
        }
        let list_y = cat_y + 30.0;
        let list_h = (content_h - list_y - 40.0).max(108.0);
        put(508, Pane::Center, pad, list_y, iw, list_h);

        let btn_y = content_h - 32.0;
        let add_w = ((iw - 12.0) * 0.42).round();
        let html_w = ((iw - 12.0) * 0.29).round();
        put(509, Pane::Center, pad, btn_y, add_w, 30.0);
        put(BTN_WGT_ADD_HTML, Pane::Center, pad + add_w + 6.0, btn_y, html_w, 30.0);
        put(
            510,
            Pane::Center,
            pad + add_w + html_w + 12.0,
            btn_y,
            iw - add_w - html_w - 12.0,
            30.0,
        );
        scene.center_height = content_h;

        let rpad = 16.0;
        let riw = (rw - 2.0) - 2.0 * rpad;
        put(511, Pane::Right, rpad, 18.0, riw, 90.0);
        let act_w = (riw - 20.0) / 5.0;
        for (index, id) in [512, 513, 541, 542, 514].into_iter().enumerate() {
            put(id, Pane::Right, rpad + index as f32 * (act_w + 5.0), 114.0, act_w, 26.0);
        }

        put(515, Pane::Right, rpad, 158.0, riw, 16.0);
        let center_w = 74.0;
        let toggle_w = ((riw - center_w - 16.0) / 2.0).floor();
        put(516, Pane::Right, rpad, 178.0, toggle_w, 24.0);
        put(CHK_WGT_AUTO_SNAP, Pane::Right, rpad + toggle_w + 8.0, 178.0, toggle_w, 24.0);
        put(517, Pane::Right, rpad + riw - center_w, 178.0, center_w, 24.0);

        let surf_w = (riw - 15.0) / 4.0;
        for index in 0..4 {
            put(518 + index, Pane::Right, rpad + index as f32 * (surf_w + 5.0), 224.0, surf_w, 24.0);
        }
        let sw_w = (riw - 25.0) / 6.0;
        for index in 0..6 {
            put(522 + index, Pane::Right, rpad + index as f32 * (sw_w + 5.0), 268.0, sw_w, 24.0);
        }
        let rthird = (riw - 12.0) / 3.0;
        put(528, Pane::Right, rpad, 314.0, rthird, 26.0);
        put(529, Pane::Right, rpad + rthird + 6.0, 314.0, rthird, 26.0);
        put(540, Pane::Right, rpad + (rthird + 6.0) * 2.0, 314.0, rthird, 26.0);
        put(530, Pane::Right, rpad, 348.0, riw, 15.0);
        put(531, Pane::Right, rpad, 364.0, riw, 20.0);
        put(532, Pane::Right, rpad, 390.0, riw, 15.0);
        put(533, Pane::Right, rpad, 406.0, riw, 20.0);

        put(534, Pane::Right, rpad, 434.0, riw, 15.0);
        put(535, Pane::Right, rpad, 452.0, riw, 26.0);
        let opt_w = (riw - 12.0) / 3.0;
        for index in 0..3 {
            put(536 + index, Pane::Right, rpad + index as f32 * (opt_w + 6.0), 484.0, opt_w, 26.0);
        }
        scene.right_height = 516.0;
    } else {
        let _ = PAGE_PREFERENCES;
        scene.prefs_tabs_bar = Rect::new(main_x, 60.0, 396.0_f32.min(main_w), 32.0);
        let p_ids = [
            BTN_PREFS_TAB_GENERAL,
            BTN_PREFS_TAB_AUTOMATION,
            BTN_PREFS_TAB_ABOUT,
        ];
        let pt_w = (scene.prefs_tabs_bar.w - 8.0) / 3.0;
        for (idx, id) in p_ids.into_iter().enumerate() {
            put(
                id,
                Pane::Shell,
                main_x + idx as f32 * (pt_w + 4.0),
                62.0,
                pt_w,
                28.0,
            );
        }

        if inspector_tab == PREFS_TAB_AUTOMATION {
            let pad = 8.0;
            let iw = (cw - 2.0) - 2.0 * pad;
            put(287, Pane::Center, pad, 44.0, iw, 30.0);
            let btn_w = 104.0_f32.min((iw - 8.0) / 2.0);
            put(288, Pane::Center, pad, 82.0, btn_w, 30.0);
            put(281, Pane::Center, pad + btn_w + 8.0, 82.0, btn_w, 30.0);
            scene.center_height = 240.0;

            let rpad = 18.0;
            let riw = (rw - 2.0) - 2.0 * rpad;
            put(282, Pane::Right, rpad, 44.0, riw, 28.0);
            let hr_w = (riw - 12.0) / 2.0;
            put(285, Pane::Right, rpad, 94.0, hr_w, 28.0);
            put(289, Pane::Right, rpad + hr_w + 12.0, 94.0, hr_w, 28.0);
            put(283, Pane::Right, rpad, 148.0, riw - 36.0, 30.0);
            put(290, Pane::Right, rpad + riw - 28.0, 148.0, 28.0, 30.0);
            put(284, Pane::Right, rpad, 192.0, riw - 36.0, 30.0);
            put(291, Pane::Right, rpad + riw - 28.0, 192.0, 28.0, 30.0);
            scene.right_height = 260.0;
        } else if inspector_tab == PREFS_TAB_ABOUT {
            let pad = 8.0;
            let iw = (cw - 2.0) - 2.0 * pad;
            for (index, _) in WallpaperSources::all.iter().enumerate() {
                put(
                    WALLPAPER_SOURCE_BASE + index as i32,
                    Pane::Center,
                    pad,
                    44.0 + index as f32 * 66.0,
                    iw,
                    56.0,
                );
            }
            scene.center_height = 200.0;

            let rpad = 18.0;
            let riw = (rw - 2.0) - 2.0 * rpad;
            let item_w = (riw - 12.0) / 2.0;
            for (index, _) in SocialLinks::all.iter().enumerate() {
                let col = (index % 2) as f32;
                let row = (index / 2) as f32;
                put(
                    SOCIAL_BUTTON_BASE + index as i32,
                    Pane::Right,
                    rpad + col * (item_w + 12.0),
                    44.0 + row * 54.0,
                    item_w,
                    46.0,
                );
            }
            scene.right_height = 220.0;
        } else {
            // PREFS_TAB_GENERAL
            let pad = 8.0;
            let iw = (cw - 2.0) - 2.0 * pad;
            let prof_w = (iw - 16.0) / 3.0;
            for (idx, id) in [
                BTN_PREF_PROF_ADAPTIVE,
                BTN_PREF_PROF_ECO,
                BTN_PREF_PROF_CINEMA,
            ]
            .into_iter()
            .enumerate()
            {
                put(id, Pane::Center, pad + idx as f32 * (prof_w + 8.0), 36.0, prof_w, 62.0);
            }
            put(147, Pane::Center, pad, 114.0, iw, 28.0);
            let hk_w = ((iw - 12.0) * 0.58).round();
            put(280, Pane::Center, pad, 148.0, hk_w, 28.0);
            put(286, Pane::Center, pad + hk_w + 12.0, 148.0, iw - hk_w - 12.0, 28.0);

            let lbl_col = (iw * 0.44).round();
            let dd_w = iw - lbl_col;
            for (idx, id) in [146, 114, 115, 116, 117].into_iter().enumerate() {
                put(
                    id,
                    Pane::Center,
                    pad + lbl_col,
                    204.0 + idx as f32 * 36.0,
                    dd_w,
                    28.0,
                );
            }
            let theme_w = (dd_w - 8.0) / 2.0;
            put(
                BTN_STUDIO_THEME_DARK,
                Pane::Center,
                pad + lbl_col,
                396.0,
                theme_w,
                28.0,
            );
            put(
                BTN_STUDIO_THEME_LIGHT,
                Pane::Center,
                pad + lbl_col + theme_w + 8.0,
                396.0,
                dd_w - theme_w - 8.0,
                28.0,
            );
            scene.center_height = 434.0;

            let rpad = 18.0;
            let riw = (rw - 2.0) - 2.0 * rpad;
            put(190, Pane::Right, rpad, 48.0, riw, 28.0);
            put(191, Pane::Right, rpad, 84.0, riw, 28.0);
            put(168, Pane::Right, rpad, 122.0, riw, 44.0);
            let third = (riw - 16.0) / 3.0;
            for (idx, id) in [165, 166, 170].into_iter().enumerate() {
                put(id, Pane::Right, rpad + idx as f32 * (third + 8.0), 176.0, third, 32.0);
            }
            let quarter = (riw - 18.0) / 4.0;
            for (idx, id) in [171, 172, 173, 174].into_iter().enumerate() {
                put(id, Pane::Right, rpad + idx as f32 * (quarter + 6.0), 218.0, quarter, 28.0);
            }
            put(CHK_REPLACE_UNCOMPRESSED, Pane::Right, rpad, 256.0, riw, 28.0);
            put(BTN_REMOVE_DUPLICATES, Pane::Right, rpad, 292.0, riw, 30.0);
            scene.right_height = 338.0;
        }
    }

    // Bottom Transport Bar (sleek right-to-left controls)
    let foot_btn_y = footer_y + 16.0;
    let refresh_x = width - 20.0 - 36.0;
    let stop_x = refresh_x - 8.0 - 94.0;
    let pause_x = stop_x - 8.0 - 88.0;
    let apply_x = pause_x - 8.0 - 120.0;
    let auto_opt_w = 148.0;
    let auto_opt_x = apply_x - 10.0 - auto_opt_w;
    let status_w = (auto_opt_x - 16.0 - 102.0).max(120.0);

    put(108, Pane::Shell, 102.0, footer_y + 14.0, status_w, 20.0);
    put(109, Pane::Shell, 102.0, footer_y + 35.0, status_w, 20.0);
    put(BTN_FOOTER_AUTO_OPT, Pane::Shell, auto_opt_x, foot_btn_y, auto_opt_w, 36.0);
    put(101, Pane::Shell, apply_x, foot_btn_y, 120.0, 36.0);
    put(102, Pane::Shell, pause_x, foot_btn_y, 88.0, 36.0);
    put(103, Pane::Shell, stop_x, foot_btn_y, 94.0, 36.0);
    put(175, Pane::Shell, refresh_x, foot_btn_y, 36.0, 36.0);

    scene
}

#[cfg(test)]
mod tests {
    use super::{
        layout, Pane, DESKTOP_TAB_CURSORS, DESKTOP_TAB_EXPLORER, DESKTOP_TAB_LOCK_SCREEN,
        DESKTOP_TAB_SHELL_PANELS, DESKTOP_TAB_START_MENU, DESKTOP_TAB_STATS,
        DESKTOP_TAB_TASKBAR, DESKTOP_TAB_TASKBAR_TWEAKS, DESKTOP_TAB_TOP_BAR, DESKTOP_TAB_TOP_BAR_BEHAVIOR,
        DESKTOP_TAB_WHEEL, INSPECTOR_TAB_ADJUST, INSPECTOR_TAB_PLAYBACK, PAGE_DESKTOP,
        PAGE_PREFERENCES, PAGE_WALLPAPER, PREFS_TAB_ABOUT, PREFS_TAB_AUTOMATION, PREFS_TAB_GENERAL,
    };

    #[test]
    fn panes_fit_default_minimum_and_large_windows() {
        for (width, height) in [(1100.0, 660.0), (1580.0, 900.0), (1920.0, 1080.0)] {
            for page in 0..5 {
                let tabs = if page == PAGE_WALLPAPER {
                    &[INSPECTOR_TAB_PLAYBACK, INSPECTOR_TAB_ADJUST][..]
                } else if page == PAGE_DESKTOP {
                    &[
                        DESKTOP_TAB_TASKBAR,
                        DESKTOP_TAB_TASKBAR_TWEAKS,
                        DESKTOP_TAB_START_MENU,
                        DESKTOP_TAB_SHELL_PANELS,
                        DESKTOP_TAB_EXPLORER,
                        DESKTOP_TAB_TOP_BAR,
                        DESKTOP_TAB_TOP_BAR_BEHAVIOR,
                        DESKTOP_TAB_CURSORS,
                        DESKTOP_TAB_LOCK_SCREEN,
                        DESKTOP_TAB_STATS,
                        DESKTOP_TAB_WHEEL,
                    ][..]
                } else if page == PAGE_PREFERENCES {
                    &[PREFS_TAB_GENERAL, PREFS_TAB_AUTOMATION, PREFS_TAB_ABOUT][..]
                } else {
                    &[0][..]
                };
                for &tab in tabs {
                    let scene = layout(width, height, page, tab);
                    assert!(scene.sidebar.right() <= width);
                    assert!(scene.center.x >= scene.sidebar.right());
                    assert!(scene.center.w > 0.0);
                    assert_eq!(scene.center.y, scene.right.y);
                    assert_eq!(scene.center.h, scene.right.h);
                    assert!(scene.right.right() <= width + 0.01);
                    assert!(scene.right.w > 0.0);
                    assert_eq!(scene.footer.bottom(), height);
                    for placement in &scene.controls {
                        if placement.pane == Pane::Shell {
                            assert!(
                                placement.rect.right() <= width + 0.01,
                                "{width}x{height} page {page} tab {tab} id {}",
                                placement.id
                            );
                            assert!(
                                placement.rect.bottom() <= height + 0.01,
                                "{width}x{height} page {page} tab {tab} id {}",
                                placement.id
                            );
                        } else if placement.pane == Pane::Center {
                            assert!(
                                placement.rect.right() <= scene.center.w + 0.01,
                                "{width}x{height} page {page} tab {tab} center id {}",
                                placement.id
                            );
                            assert!(
                                placement.rect.bottom() <= scene.center_height + 0.01,
                                "{width}x{height} page {page} tab {tab} center id {}",
                                placement.id
                            );
                        } else if placement.pane == Pane::Right {
                            assert!(
                                placement.rect.right() <= scene.right.w + 0.01,
                                "{width}x{height} page {page} tab {tab} right id {}",
                                placement.id
                            );
                            assert!(
                                placement.rect.bottom() <= scene.right_height + 0.01,
                                "{width}x{height} page {page} tab {tab} right id {}",
                                placement.id
                            );
                        }
                    }
                    for (i, a) in scene.controls.iter().enumerate() {
                        if !a.visible {
                            continue;
                        }
                        for b in &scene.controls[i + 1..] {
                            if !b.visible || a.pane != b.pane {
                                continue;
                            }
                            let overlap_x =
                                a.rect.x < b.rect.right() - 0.5 && b.rect.x < a.rect.right() - 0.5;
                            let overlap_y =
                                a.rect.y < b.rect.bottom() - 0.5 && b.rect.y < a.rect.bottom() - 0.5;
                            assert!(
                                !(overlap_x && overlap_y),
                                "{width}x{height} page {page} tab {tab} overlap between {} and {}",
                                a.id,
                                b.id
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn all_pages_fit_without_scrolling() {
        for (width, height) in [(1100.0, 660.0), (1580.0, 900.0), (1920.0, 1080.0)] {
            for page in 0..5 {
                let tabs = if page == PAGE_WALLPAPER {
                    &[INSPECTOR_TAB_PLAYBACK, INSPECTOR_TAB_ADJUST][..]
                } else if page == PAGE_DESKTOP {
                    &[
                        DESKTOP_TAB_TASKBAR,
                        DESKTOP_TAB_TASKBAR_TWEAKS,
                        DESKTOP_TAB_START_MENU,
                        DESKTOP_TAB_SHELL_PANELS,
                        DESKTOP_TAB_EXPLORER,
                        DESKTOP_TAB_TOP_BAR,
                        DESKTOP_TAB_TOP_BAR_BEHAVIOR,
                        DESKTOP_TAB_CURSORS,
                        DESKTOP_TAB_LOCK_SCREEN,
                        DESKTOP_TAB_STATS,
                        DESKTOP_TAB_WHEEL,
                    ][..]
                } else if page == PAGE_PREFERENCES {
                    &[PREFS_TAB_GENERAL, PREFS_TAB_AUTOMATION, PREFS_TAB_ABOUT][..]
                } else {
                    &[0][..]
                };
                for &tab in tabs {
                    let scene = layout(width, height, page, tab);
                    assert!(
                        scene.center_height <= scene.center.h + 0.01,
                        "{width}x{height} page {page} tab {tab} overflows center: {} > {}",
                        scene.center_height,
                        scene.center.h
                    );
                    assert!(
                        scene.right_height <= scene.right.h + 0.01,
                        "{width}x{height} page {page} tab {tab} overflows right: {} > {}",
                        scene.right_height,
                        scene.right.h
                    );
                }
            }
        }
    }
}
